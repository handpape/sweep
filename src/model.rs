//! 여러 모듈이 함께 쓰는 타입.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

/// 산출물 폴더의 종류. 새 종류는 여기와 `scan/detect.rs`에 규칙만 추가하면 된다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "target")]
    Target,
    #[serde(rename = "node_modules")]
    NodeModules,
    #[serde(rename = ".venv")]
    Venv,
    #[serde(rename = "DerivedData")]
    DerivedData,
    #[serde(rename = ".next")]
    Next,
}

impl Kind {
    /// 탭 순서와 같다 (`All` 탭 다음).
    pub const ALL: [Kind; 5] = [
        Kind::Target,
        Kind::NodeModules,
        Kind::Venv,
        Kind::DerivedData,
        Kind::Next,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Target => "target",
            Kind::NodeModules => "node_modules",
            Kind::Venv => ".venv",
            Kind::DerivedData => "DerivedData",
            Kind::Next => ".next",
        }
    }
}

/// 프로젝트 작업 시각에 따른 분류 (SPEC 5장).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// `active_days` 이내에 작업함. 삭제 시 경고.
    Active,
    /// 그 사이.
    Normal,
    /// `stale_days`보다 오래됨. 시작 시 미리 선택.
    Stale,
}

/// 안쪽 크기 상위 항목 하나. 나머지는 이름이 `기타`인 항목으로 합친다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Child {
    pub name: String,
    pub bytes: u64,
    /// 그 하위 폴더의 전체 경로 (Finder에서 열기용). `기타`는 `None`. JSON에는 넣지 않는다.
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

/// 찾은 산출물 폴더 하나.
#[derive(Debug, Clone, PartialEq)]
pub struct Artifact {
    pub path: PathBuf,
    pub kind: Kind,
    /// 실제 디스크 사용량 (블록 기준, 하드링크 중복 제거).
    pub bytes: u64,
    pub top_children: Vec<Child>,
    /// 프로젝트를 마지막으로 만진 시각. 알 수 없으면 `None`.
    pub project_modified: Option<SystemTime>,
    pub status: Status,
    /// 다시 만드는 명령 (SPEC 3장 표).
    pub rebuild: String,
}

/// 스캔 스레드가 메인 루프로 보내는 이벤트.
#[derive(Debug, Clone, PartialEq)]
pub enum ScanEvent {
    Found(Artifact),
    Progress { dirs: u64 },
    Done { dirs: u64, elapsed: Duration },
    Error { path: PathBuf, message: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_serializes_to_spec_names() {
        let names: Vec<String> = Kind::ALL
            .iter()
            .map(|k| serde_json::to_string(k).unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "\"target\"",
                "\"node_modules\"",
                "\".venv\"",
                "\"DerivedData\"",
                "\".next\""
            ]
        );
        for k in Kind::ALL {
            assert_eq!(
                serde_json::to_string(&k).unwrap(),
                format!("\"{}\"", k.label())
            );
        }
    }

    #[test]
    fn status_serializes_lowercase() {
        assert_eq!(
            serde_json::to_string(&Status::Active).unwrap(),
            "\"active\""
        );
        assert_eq!(serde_json::to_string(&Status::Stale).unwrap(), "\"stale\"");
    }
}

/// UTC RFC 3339 문자열 (`2026-12-02T10:31:00Z`, 초 단위).
pub fn rfc3339(t: SystemTime) -> String {
    let secs = match t.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs_f64().ceil() as i64),
    };
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// 1970-01-01부터 지난 일 수 → (년, 월, 일). Howard Hinnant의 알고리즘.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod time_tests {
    use super::*;

    #[test]
    fn formats_rfc3339() {
        let at = |s: u64| rfc3339(SystemTime::UNIX_EPOCH + Duration::from_secs(s));
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(at(1_796_207_460), "2026-12-02T10:31:00Z");
        assert_eq!(
            rfc3339(SystemTime::UNIX_EPOCH - Duration::from_secs(1)),
            "1969-12-31T23:59:59Z"
        );
    }
}
