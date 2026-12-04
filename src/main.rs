use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;

use sweep::config::{self, CliOverrides, Config, FileConfig};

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
        anyhow::bail!("--json 은 아직 구현되지 않았어요 (TASKS 3단계)");
    }
    eprintln!("TUI는 아직 구현되지 않았어요 (TASKS 4단계). 설정: {config:#?}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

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
