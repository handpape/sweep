//! 프로젝트 마지막 작업 시각 추정과 상태 분류 (SPEC 5장).

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::model::{Kind, Status};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// 산출물 `artifact`가 속한 프로젝트를 마지막으로 만진 시각. 알 수 없으면 `None`.
pub fn project_modified(artifact: &Path, kind: Kind) -> Option<SystemTime> {
    if kind == Kind::DerivedData {
        return mtime(&artifact.join("info.plist")).or_else(|| mtime(artifact));
    }
    let root = artifact.parent()?;
    let git = [root.join(".git/index"), root.join(".git/HEAD")];
    let git_times = git.iter().filter_map(|p| mtime(p));
    let file_times = [root.to_path_buf(), root.join("src")]
        .into_iter()
        .flat_map(|dir| direct_file_times(&dir, artifact));
    git_times.chain(file_times).max()
}

/// `dir` 바로 아래 파일들의 수정 시각. 폴더, 숨김 항목, 심볼릭 링크, 산출물은 뺀다.
fn direct_file_times(dir: &Path, artifact: &Path) -> Vec<SystemTime> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    read.flatten()
        .filter(|e| e.path() != artifact)
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| {
            let meta = e.metadata().ok()?; // DirEntry::metadata는 링크를 따라가지 않는다.
            meta.file_type().is_file().then(|| meta.modified().ok())?
        })
        .collect()
}

fn mtime(path: &Path) -> Option<SystemTime> {
    fs::symlink_metadata(path).ok()?.modified().ok()
}

/// 작업 시각으로 상태를 정한다. 시각을 모르면 `Normal` (미리 선택하지도, 경고하지도 않음).
pub fn classify(
    modified: Option<SystemTime>,
    now: SystemTime,
    active_days: u32,
    stale_days: u32,
) -> Status {
    let Some(t) = modified else {
        return Status::Normal;
    };
    let age = now.duration_since(t).unwrap_or(Duration::ZERO);
    if age <= DAY * active_days {
        Status::Active
    } else if age > DAY * stale_days {
        Status::Stale
    } else {
        Status::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use tempfile::TempDir;

    fn days_ago(now: SystemTime, d: u64) -> SystemTime {
        now - DAY * d as u32
    }

    fn touch(path: &Path, t: SystemTime) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let f = File::create(path).unwrap();
        f.set_modified(t).unwrap();
    }

    fn set_dir_mtime(path: &Path, t: SystemTime) {
        File::open(path).unwrap().set_modified(t).unwrap();
    }

    #[test]
    fn uses_latest_of_git_root_files_and_src() {
        let now = SystemTime::now();
        let d = TempDir::new().unwrap();
        let p = d.path().join("p");
        touch(&p.join("Cargo.toml"), days_ago(now, 40));
        touch(&p.join(".git/HEAD"), days_ago(now, 20));
        touch(&p.join("src/main.rs"), days_ago(now, 10));
        touch(&p.join("target/debug/x"), days_ago(now, 1));
        let t = project_modified(&p.join("target"), Kind::Target).unwrap();
        assert_eq!(t, days_ago(now, 10));
    }

    #[test]
    fn ignores_artifact_hidden_and_deep_files() {
        let now = SystemTime::now();
        let d = TempDir::new().unwrap();
        let p = d.path().join("p");
        touch(&p.join("package.json"), days_ago(now, 50));
        touch(&p.join(".DS_Store"), days_ago(now, 0));
        touch(&p.join(".cache/x"), days_ago(now, 0));
        touch(&p.join("src/deep/a.ts"), days_ago(now, 0));
        touch(&p.join("node_modules/x/index.js"), days_ago(now, 0));
        // 폴더 자체의 수정 시각도 세지 않는다.
        for dir in ["src/deep", "src", ".cache", "node_modules"] {
            set_dir_mtime(&p.join(dir), days_ago(now, 0));
        }
        let t = project_modified(&p.join("node_modules"), Kind::NodeModules).unwrap();
        assert_eq!(t, days_ago(now, 50));
    }

    #[test]
    fn git_index_counts() {
        let now = SystemTime::now();
        let d = TempDir::new().unwrap();
        let p = d.path().join("p");
        touch(&p.join("package.json"), days_ago(now, 50));
        touch(&p.join(".git/index"), days_ago(now, 2));
        fs::create_dir_all(p.join(".next")).unwrap();
        assert_eq!(
            project_modified(&p.join(".next"), Kind::Next),
            Some(days_ago(now, 2))
        );
    }

    #[test]
    fn derived_data_uses_info_plist_then_dir() {
        let now = SystemTime::now();
        let d = TempDir::new().unwrap();
        let a = d.path().join("App-abc");
        touch(&a.join("info.plist"), days_ago(now, 7));
        touch(&a.join("Build/x"), days_ago(now, 0));
        assert_eq!(
            project_modified(&a, Kind::DerivedData),
            Some(days_ago(now, 7))
        );

        let b = d.path().join("Other-def");
        fs::create_dir_all(&b).unwrap();
        set_dir_mtime(&b, days_ago(now, 9));
        assert_eq!(
            project_modified(&b, Kind::DerivedData),
            Some(days_ago(now, 9))
        );
    }

    #[test]
    fn empty_project_is_unknown() {
        let d = TempDir::new().unwrap();
        let p = d.path().join("p/.venv");
        fs::create_dir_all(&p).unwrap();
        assert_eq!(project_modified(&p, Kind::Venv), None);
    }

    #[test]
    fn classify_boundaries() {
        let now = SystemTime::now();
        let c = |d: u64| classify(Some(days_ago(now, d)), now, 3, 30);
        assert_eq!(c(0), Status::Active);
        assert_eq!(c(3), Status::Active);
        assert_eq!(c(4), Status::Normal);
        assert_eq!(c(30), Status::Normal);
        assert_eq!(c(31), Status::Stale);
        assert_eq!(classify(None, now, 3, 30), Status::Normal);
        // 미래 시각은 방금 작업한 것으로 본다.
        assert_eq!(classify(Some(now + DAY), now, 3, 30), Status::Active);
    }
}
