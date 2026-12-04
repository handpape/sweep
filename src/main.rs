use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use clap::Parser;
use crossterm::event::{self, Event};
use ratatui::layout::Rect;
use serde::Serialize;

use sweep::app::{App, StatusMessage};
use sweep::config::{self, CliOverrides, Config, FileConfig};
use sweep::delete::{self, DeleteEvent};
use sweep::model::{self, Artifact, Child, Kind, Status};
use sweep::scan::{self, ScanOptions};
use sweep::ui;

/// 메인 루프가 이벤트를 기다리는 최대 시간.
const TICK: Duration = Duration::from_millis(100);
/// 한 번 그릴 때 반영할 스캔 이벤트 최대 수.
const MAX_EVENTS_PER_TICK: usize = 2_000;

/// 여러 프로젝트에 흩어진 빌드 산출물·의존성 폴더를 찾아 크기순으로 보여주고 정리합니다.
#[derive(Debug, Parser)]
#[command(name = "sweep", version, about)]
struct Cli {
    /// 스캔할 폴더들 (기본: 설정 파일의 roots, 없으면 ~/dev)
    #[arg(value_name = "ROOTS")]
    roots: Vec<PathBuf>,

    /// TUI 없이 스캔 결과를 JSON 배열로 출력하고 종료
    #[arg(long)]
    json: bool,

    /// 삭제를 실제로 하지 않고 상태줄과 로그에만 표시
    #[arg(long)]
    dry_run: bool,

    /// 이보다 작은 항목은 숨김 (예: 50MB, 1GB) [기본: 10MB]
    #[arg(long, value_name = "SIZE", value_parser = parse_size_arg)]
    min_size: Option<u64>,

    /// Xcode DerivedData를 스캔하지 않음
    #[arg(long)]
    no_derived_data: bool,
}

fn parse_size_arg(s: &str) -> Result<u64, String> {
    config::parse_size(s).map_err(|e| e.to_string())
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    let file = match config::default_config_path() {
        Some(path) => FileConfig::load(&path)?,
        None => FileConfig::default(),
    };
    let overrides = CliOverrides {
        roots: cli.roots,
        min_size: cli.min_size,
        no_derived_data: cli.no_derived_data,
        dry_run: cli.dry_run,
    };
    let home = dirs::home_dir();
    let config =
        Config::resolve(file, overrides, home.as_deref()).context("설정을 읽지 못했어요")?;

    if cli.json {
        return print_json(&config, home.as_deref());
    }
    run_tui(&config, home)
}

/// TUI를 띄우고 스캔은 백그라운드 스레드에서 돌린다. 찾는 대로 목록에 더한다.
fn run_tui(config: &Config, home: Option<PathBuf>) -> Result<()> {
    let opts = ScanOptions::from_config(config, home.as_deref());
    let mut app = App::new(
        SystemTime::now(),
        home,
        config.active_days,
        config.stale_days,
        config.min_size,
    );

    // 패닉 때도 터미널을 되돌리는 훅을 ratatui가 설치한다.
    let mut terminal = ratatui::try_init().context("터미널을 준비하지 못했어요")?;
    app.dry_run = config.dry_run;
    let outcome = event_loop(&mut terminal, &mut app, &opts, config.dry_run);
    ratatui::restore();
    outcome
}

fn event_loop(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    opts: &ScanOptions,
    dry_run: bool,
) -> Result<()> {
    let roots = opts.all_roots().len();
    app.start_scan(roots, SystemTime::now());
    let mut scan = scan::spawn(opts.clone());
    let mut deleter: Option<Receiver<DeleteEvent>> = None;

    while !app.should_quit {
        if app.rescan_requested {
            // 이전 Receiver를 버리면 이전 스캔 스레드는 다음 이벤트를 보내려다 멈춘다.
            app.start_scan(roots, SystemTime::now());
            scan = scan::spawn(opts.clone());
        }
        // 쌓인 이벤트를 비운다. 너무 많으면 다음 차례로 넘겨 키 입력이 밀리지 않게 한다.
        for event in scan.try_iter().take(MAX_EVENTS_PER_TICK) {
            app.apply(event);
        }

        if let Some(action) = app.delete_request.take() {
            let job = delete::Job {
                targets: app.delete_targets(),
                action,
                roots: opts.all_roots(),
                found: app.found.clone(),
                dry_run,
            };
            deleter = Some(delete::spawn(job));
        }
        if let Some(rx) = &deleter {
            if drain_deleter(rx, app) {
                deleter = None;
            }
        }

        if let Some(path) = app.reveal_request.take() {
            if let Err(e) = reveal_in_finder(&path) {
                app.message = Some(StatusMessage::warn(format!(
                    "⚠ Finder에서 열지 못했어요: {e}"
                )));
            }
        }

        let size = terminal.size()?;
        app.set_viewport(ui::list_rows(Rect::new(0, 0, size.width, size.height)));
        app.set_detail_visible(size.width >= ui::DETAIL_MIN_WIDTH);
        terminal.draw(|frame| ui::draw(frame, app))?;
        app.tick = app.tick.wrapping_add(1);

        if event::poll(TICK)? {
            // 쌓인 키 입력도 한 번에 처리한다.
            loop {
                if let Event::Key(key) = event::read()? {
                    app.handle_key(key);
                }
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// 삭제 스레드 이벤트를 비운다. 삭제가 끝났으면 `true`.
fn drain_deleter(rx: &Receiver<DeleteEvent>, app: &mut App) -> bool {
    loop {
        match rx.try_recv() {
            Ok(DeleteEvent::Done(report)) => {
                app.apply_delete(DeleteEvent::Done(report));
                return true;
            }
            Ok(event) => app.apply_delete(event),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                // 결과 없이 스레드가 끝났다 (패닉 등). 화면이 삭제 중에 멈춰 있지 않게 실패로 마무리한다.
                let failed = app
                    .delete_targets()
                    .into_iter()
                    .map(|t| (t.path, "삭제 스레드가 중간에 멈췄어요".to_string()))
                    .collect();
                app.apply_delete(DeleteEvent::Done(delete::Report {
                    dry_run: app.dry_run,
                    done: Vec::new(),
                    failed,
                }));
                return true;
            }
        }
    }
}

/// Finder에서 경로를 선택한 상태로 보여준다 (`open -R`). macOS 전용.
#[cfg(target_os = "macos")]
fn reveal_in_finder(path: &std::path::Path) -> Result<()> {
    let status = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    anyhow::ensure!(status.success(), "open -R 실패 ({status})");
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn reveal_in_finder(_path: &std::path::Path) -> Result<()> {
    anyhow::bail!("Finder 열기는 macOS에서만 돼요")
}

/// `--json`: 스캔만 하고 SPEC 11장 형식으로 출력한다. 읽지 못한 폴더는 stderr에 알린다.
fn print_json(config: &Config, home: Option<&std::path::Path>) -> Result<()> {
    let result = scan::collect(&ScanOptions::from_config(config, home));
    let rows: Vec<JsonArtifact> = result
        .artifacts
        .iter()
        .filter(|a| a.bytes >= config.min_size)
        .map(JsonArtifact::from)
        .collect();

    let mut out = std::io::stdout().lock();
    serde_json::to_writer_pretty(&mut out, &rows)?;
    writeln!(out)?;

    if !result.errors.is_empty() {
        eprintln!("⚠ {}개 폴더를 읽지 못했어요:", result.errors.len());
        for (path, message) in result.errors.iter().take(10) {
            eprintln!("  {}: {message}", path.display());
        }
        if result.errors.len() > 10 {
            eprintln!("  … 외 {}개", result.errors.len() - 10);
        }
    }
    Ok(())
}

/// SPEC 11장의 JSON 한 항목.
#[derive(Debug, Serialize)]
struct JsonArtifact<'a> {
    path: String,
    kind: Kind,
    bytes: u64,
    project_modified: Option<String>,
    status: Status,
    rebuild: &'a str,
    top_children: &'a [Child],
}

impl<'a> From<&'a Artifact> for JsonArtifact<'a> {
    fn from(a: &'a Artifact) -> Self {
        Self {
            path: a.path.to_string_lossy().into_owned(),
            kind: a.kind,
            bytes: a.bytes,
            project_modified: a.project_modified.map(model::rfc3339),
            status: a.status,
            rebuild: &a.rebuild,
            top_children: &a.top_children,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn json_shape_matches_spec() {
        use std::time::{Duration, SystemTime};
        let a = Artifact {
            path: PathBuf::from("/Users/me/dev/gitglance/target"),
            kind: Kind::Target,
            bytes: 19_756_849_152,
            top_children: vec![Child {
                name: "debug".into(),
                bytes: 15_998_753_587,
                path: Some(PathBuf::from("/Users/me/dev/gitglance/target/debug")),
            }],
            project_modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_207_460)),
            status: Status::Active,
            rebuild: "cargo build".into(),
        };
        let v = serde_json::to_value(JsonArtifact::from(&a)).unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "path": "/Users/me/dev/gitglance/target",
                "kind": "target",
                "bytes": 19756849152u64,
                "project_modified": "2026-12-02T10:31:00Z",
                "status": "active",
                "rebuild": "cargo build",
                "top_children": [{"name": "debug", "bytes": 15998753587u64}]
            })
        );
    }

    #[test]
    fn cli_is_well_formed() {
        Cli::command().debug_assert();
    }

    #[test]
    fn cli_parses_options() {
        let cli = Cli::try_parse_from([
            "sweep",
            "/a",
            "/b",
            "--json",
            "--dry-run",
            "--min-size",
            "1GB",
            "--no-derived-data",
        ])
        .unwrap();
        assert_eq!(cli.roots, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
        assert!(cli.json && cli.dry_run && cli.no_derived_data);
        assert_eq!(cli.min_size, Some(1_000_000_000));
    }

    #[test]
    fn cli_rejects_bad_size() {
        assert!(Cli::try_parse_from(["sweep", "--min-size", "huge"]).is_err());
    }
}
