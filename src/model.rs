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
