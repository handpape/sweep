use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use serde::Serialize;

use sweep::config::{self, CliOverrides, Config, FileConfig};
use sweep::model::{self, Artifact, Child, Kind, Status};
use sweep::scan::{self, ScanOptions};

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
    eprintln!("TUI는 아직 구현되지 않았어요 (TASKS 4단계). 설정: {config:#?}");
    Ok(())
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
