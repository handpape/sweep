//! `~/.config/sweep/config.toml` 로드와 기본값 (SPEC 9장).
//!
//! 우선순위: CLI 인자 > 설정 파일 > 기본값. 설정 파일이 없으면 기본값으로 동작하고,
//! 앱이 파일을 만들지는 않는다.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

pub const DEFAULT_MIN_SIZE: u64 = 10 * MB;
pub const DEFAULT_ACTIVE_DAYS: u32 = 3;
pub const DEFAULT_STALE_DAYS: u32 = 30;

const KB: u64 = 1000;
const MB: u64 = 1000 * KB;
const GB: u64 = 1000 * MB;
const TB: u64 = 1000 * GB;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("설정 파일을 읽지 못했어요: {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("설정 파일 형식이 잘못됐어요: {path}: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("크기 형식이 잘못됐어요: {0:?} (예: 50MB, 1GB)")]
    Size(String),
    #[error("active_days({active})는 stale_days({stale})보다 작아야 해요")]
    Days { active: u32, stale: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DefaultAction {
    #[default]
    Trash,
    Delete,
}

/// 설정 파일 그대로의 모양. 빠진 값은 `None`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileConfig {
    pub roots: Option<Vec<String>>,
    pub exclude: Option<Vec<String>>,
    pub min_size: Option<String>,
    pub active_days: Option<u32>,
    pub stale_days: Option<u32>,
    pub derived_data: Option<bool>,
    pub default_action: Option<DefaultAction>,
}

impl FileConfig {
    pub fn parse(text: &str, path: &Path) -> Result<Self, ConfigError> {
        toml::from_str(text).map_err(|source| ConfigError::Parse {
            path: path.to_path_buf(),
            source,
        })
    }

    /// 파일이 없으면 빈 설정을 돌려준다.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text, path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Read {
                path: path.to_path_buf(),
                source,
            }),
        }
    }
}

/// CLI에서 받은, 설정보다 우선하는 값.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CliOverrides {
    pub roots: Vec<PathBuf>,
    pub min_size: Option<u64>,
    pub no_derived_data: bool,
    pub dry_run: bool,
}

/// 최종 설정.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub roots: Vec<PathBuf>,
    pub exclude: Vec<PathBuf>,
    pub min_size: u64,
    pub active_days: u32,
    pub stale_days: u32,
    pub derived_data: bool,
    pub default_action: DefaultAction,
    pub dry_run: bool,
}

impl Config {
    /// `home`은 `~` 펼치기에 쓴다. 테스트에서는 임시 폴더를 넘긴다.
    pub fn resolve(
        file: FileConfig,
        cli: CliOverrides,
        home: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let roots = if !cli.roots.is_empty() {
            cli.roots
                .iter()
                .map(|p| expand_tilde(&p.to_string_lossy(), home))
                .collect()
        } else if let Some(roots) = file.roots.filter(|r| !r.is_empty()) {
            roots.iter().map(|s| expand_tilde(s, home)).collect()
        } else {
            vec![expand_tilde("~/dev", home)]
        };

        let exclude = file
            .exclude
            .unwrap_or_default()
            .iter()
            .map(|s| expand_tilde(s, home))
            .collect();

        let min_size = match (cli.min_size, file.min_size) {
            (Some(n), _) => n,
            (None, Some(s)) => parse_size(&s)?,
            (None, None) => DEFAULT_MIN_SIZE,
        };

        let active_days = file.active_days.unwrap_or(DEFAULT_ACTIVE_DAYS);
        let stale_days = file.stale_days.unwrap_or(DEFAULT_STALE_DAYS);
        if active_days >= stale_days {
            return Err(ConfigError::Days {
                active: active_days,
                stale: stale_days,
            });
        }

        Ok(Self {
            roots,
            exclude,
            min_size,
            active_days,
            stale_days,
            derived_data: !cli.no_derived_data && file.derived_data.unwrap_or(true),
            default_action: file.default_action.unwrap_or_default(),
            dry_run: cli.dry_run,
        })
    }
}

/// `~/.config/sweep/config.toml`. macOS에서도 `~/.config`를 쓴다 (SPEC 9장).
pub fn default_config_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".config").join("sweep").join("config.toml"))
}

/// `~` 또는 `~/...`만 펼친다. `home`을 모르면 그대로 둔다.
pub fn expand_tilde(s: &str, home: Option<&Path>) -> PathBuf {
    match (s.strip_prefix('~'), home) {
        (Some(""), Some(h)) => h.to_path_buf(),
        (Some(rest), Some(h)) if rest.starts_with('/') => h.join(&rest[1..]),
        _ => PathBuf::from(s),
    }
}

/// `50MB`, `1GB`, `1.5 GB`, `500kb`, `1024` 같은 크기를 바이트로. 단위는 10진(1MB = 1,000,000B).
pub fn parse_size(s: &str) -> Result<u64, ConfigError> {
    let err = || ConfigError::Size(s.to_string());
    let t = s.trim();
    let split = t
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(t.len());
    let (num, unit) = t.split_at(split);
    if num.is_empty() {
        return Err(err());
    }
    let mult = match unit.trim().to_ascii_uppercase().as_str() {
        "" | "B" => 1,
        "K" | "KB" => KB,
        "M" | "MB" => MB,
        "G" | "GB" => GB,
        "T" | "TB" => TB,
        _ => return Err(err()),
    };
    let value: f64 = num.parse().map_err(|_| err())?;
    let bytes = value * mult as f64;
    if !bytes.is_finite() || bytes < 0.0 || bytes > u64::MAX as f64 {
        return Err(err());
    }
    Ok(bytes.round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn home() -> PathBuf {
        PathBuf::from("/home/test")
    }

    #[test]
    fn defaults_when_nothing_given() {
        let c = Config::resolve(
            FileConfig::default(),
            CliOverrides::default(),
            Some(&home()),
        )
        .unwrap();
        assert_eq!(c.roots, vec![home().join("dev")]);
        assert!(c.exclude.is_empty());
        assert_eq!(c.min_size, 10_000_000);
        assert_eq!(c.active_days, 3);
        assert_eq!(c.stale_days, 30);
        assert!(c.derived_data);
        assert_eq!(c.default_action, DefaultAction::Trash);
        assert!(!c.dry_run);
    }

    #[test]
    fn parses_full_file() {
        let text = r#"
            roots = ["~/dev", "~/work"]
            exclude = ["~/dev/keep-this-one"]
            min_size = "50MB"
            active_days = 2
            stale_days = 60
            derived_data = false
            default_action = "delete"
        "#;
        let f = FileConfig::parse(text, Path::new("config.toml")).unwrap();
        let c = Config::resolve(f, CliOverrides::default(), Some(&home())).unwrap();
        assert_eq!(c.roots, vec![home().join("dev"), home().join("work")]);
        assert_eq!(c.exclude, vec![home().join("dev/keep-this-one")]);
        assert_eq!(c.min_size, 50_000_000);
        assert_eq!(c.active_days, 2);
        assert_eq!(c.stale_days, 60);
        assert!(!c.derived_data);
        assert_eq!(c.default_action, DefaultAction::Delete);
    }

    #[test]
    fn cli_overrides_file() {
        let f = FileConfig {
            roots: Some(vec!["~/work".into()]),
            min_size: Some("1GB".into()),
            derived_data: Some(true),
            ..Default::default()
        };
        let cli = CliOverrides {
            roots: vec![PathBuf::from("/tmp/a"), PathBuf::from("~/b")],
            min_size: Some(5),
            no_derived_data: true,
            dry_run: true,
        };
        let c = Config::resolve(f, cli, Some(&home())).unwrap();
        assert_eq!(c.roots, vec![PathBuf::from("/tmp/a"), home().join("b")]);
        assert_eq!(c.min_size, 5);
        assert!(!c.derived_data);
        assert!(c.dry_run);
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let f = FileConfig::parse("stale_days = 90", Path::new("c.toml")).unwrap();
        let c = Config::resolve(f, CliOverrides::default(), Some(&home())).unwrap();
        assert_eq!(c.stale_days, 90);
        assert_eq!(c.active_days, 3);
        assert_eq!(c.roots, vec![home().join("dev")]);
    }

    #[test]
    fn rejects_bad_file() {
        assert!(matches!(
            FileConfig::parse("roots = 3", Path::new("c.toml")),
            Err(ConfigError::Parse { .. })
        ));
        assert!(matches!(
            FileConfig::parse("unknown_key = 1", Path::new("c.toml")),
            Err(ConfigError::Parse { .. })
        ));
        assert!(matches!(
            FileConfig::parse("default_action = \"shred\"", Path::new("c.toml")),
            Err(ConfigError::Parse { .. })
        ));
        let f = FileConfig::parse("min_size = \"lots\"", Path::new("c.toml")).unwrap();
        assert!(matches!(
            Config::resolve(f, CliOverrides::default(), None),
            Err(ConfigError::Size(_))
        ));
        let f = FileConfig::parse("active_days = 30", Path::new("c.toml")).unwrap();
        assert!(matches!(
            Config::resolve(f, CliOverrides::default(), None),
            Err(ConfigError::Days { .. })
        ));
    }

    #[test]
    fn load_missing_file_is_default() {
        let dir = TempDir::new().unwrap();
        let f = FileConfig::load(&dir.path().join("nope.toml")).unwrap();
        assert_eq!(f, FileConfig::default());
    }

    #[test]
    fn load_reads_file() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "min_size = \"1GB\"\n").unwrap();
        let f = FileConfig::load(&path).unwrap();
        assert_eq!(f.min_size.as_deref(), Some("1GB"));
    }

    #[test]
    fn size_formats() {
        assert_eq!(parse_size("10MB").unwrap(), 10_000_000);
        assert_eq!(parse_size("1GB").unwrap(), 1_000_000_000);
        assert_eq!(parse_size("1.5 gb").unwrap(), 1_500_000_000);
        assert_eq!(parse_size("500k").unwrap(), 500_000);
        assert_eq!(parse_size("1024").unwrap(), 1024);
        assert_eq!(parse_size("0").unwrap(), 0);
        for bad in ["", "MB", "10XB", "-1MB", "1.2.3GB", "abc"] {
            assert!(parse_size(bad).is_err(), "{bad:?} should fail");
        }
    }

    #[test]
    fn tilde_expansion() {
        let h = home();
        assert_eq!(expand_tilde("~", Some(&h)), h);
        assert_eq!(expand_tilde("~/dev", Some(&h)), h.join("dev"));
        assert_eq!(
            expand_tilde("~other/x", Some(&h)),
            PathBuf::from("~other/x")
        );
        assert_eq!(expand_tilde("/abs", Some(&h)), PathBuf::from("/abs"));
        assert_eq!(expand_tilde("~/dev", None), PathBuf::from("~/dev"));
    }
}
