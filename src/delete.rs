//! 재검증 후 휴지통 이동 / 영구 삭제 (SPEC 8장, CLAUDE.md 안전 규칙).
//!
//! 항목마다 지우기 직전에 다시 검사한다. 하나라도 어긋나면 그 항목은 지우지 않고 이유를 모은다.
//! - 이번 스캔에서 찾은 경로인가
//! - 스캔 루트 안에 있는가 (부모 폴더의 실제 경로 기준)
//! - 심볼릭 링크가 아닌 진짜 폴더인가
//! - 판정 규칙에 여전히 맞는가 (같은 종류인가)

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};

use thiserror::Error;

use crate::model::Kind;
use crate::scan::detect;

/// 삭제 방법.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// 휴지통으로 이동 (Finder에서 되돌릴 수 있음). 기본.
    Trash,
    /// 영구 삭제. 확인 창의 `D`로만 실행한다.
    Delete,
}

/// 지울 항목 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    pub kind: Kind,
    pub bytes: u64,
}

/// 삭제 스레드에 넘기는 일.
#[derive(Debug, Clone)]
pub struct Job {
    pub targets: Vec<Target>,
    pub action: Action,
    /// 스캔 루트들 (DerivedData 루트 포함).
    pub roots: Vec<PathBuf>,
    /// 이번 스캔에서 찾은 경로 전체.
    pub found: HashSet<PathBuf>,
    /// 켜져 있으면 재검증까지만 하고 아무것도 바꾸지 않는다.
    pub dry_run: bool,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RejectReason {
    #[error("이번 스캔에서 찾은 경로가 아니에요")]
    NotScanned,
    #[error("절대 경로가 아니거나 `..`이 들어 있어요")]
    BadPath,
    #[error("스캔 루트 밖에 있어요")]
    OutsideRoots,
    #[error("심볼릭 링크예요")]
    Symlink,
    #[error("폴더가 아니거나 이미 없어요")]
    NotDir,
    #[error("더 이상 {0} 판정 규칙에 맞지 않아요")]
    KindChanged(&'static str),
}

/// 삭제 스레드가 보내는 이벤트.
#[derive(Debug, Clone, PartialEq)]
pub enum DeleteEvent {
    /// `index`번째(0부터) 항목을 처리하기 시작함.
    Progress {
        index: usize,
        total: usize,
        path: PathBuf,
    },
    Done(Report),
}

/// 삭제 결과.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    pub dry_run: bool,
    /// 지운 항목 (dry-run이면 지웠을 항목).
    pub done: Vec<Target>,
    /// 지우지 못한 항목과 이유.
    pub failed: Vec<(PathBuf, String)>,
}

impl Report {
    pub fn freed(&self) -> u64 {
        self.done.iter().map(|t| t.bytes).sum()
    }
}

/// 지우기 직전 재검증. 통과하면 `Ok`.
pub fn verify(
    target: &Target,
    roots: &[PathBuf],
    found: &HashSet<PathBuf>,
) -> Result<(), RejectReason> {
    let path = &target.path;
    if !found.contains(path) {
        return Err(RejectReason::NotScanned);
    }
    let lexically_clean = path.is_absolute()
        && path
            .components()
            .all(|c| !matches!(c, Component::ParentDir | Component::CurDir));
    if !lexically_clean {
        return Err(RejectReason::BadPath);
    }

    let meta = fs::symlink_metadata(path).map_err(|_| RejectReason::NotDir)?;
    if meta.file_type().is_symlink() {
        return Err(RejectReason::Symlink);
    }
    if !meta.is_dir() {
        return Err(RejectReason::NotDir);
    }

    // 부모 경로 중간이 심볼릭 링크로 바뀌었을 수도 있으니 실제 경로로 루트 안인지 본다.
    if !inside_roots(path, roots) {
        return Err(RejectReason::OutsideRoots);
    }

    match detect::detect(path) {
        Some(kind) if kind == target.kind => Ok(()),
        _ => Err(RejectReason::KindChanged(target.kind.label())),
    }
}

fn inside_roots(path: &Path, roots: &[PathBuf]) -> bool {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    let Ok(real) = fs::canonicalize(parent).map(|p| p.join(name)) else {
        return false;
    };
    roots.iter().any(|root| {
        fs::canonicalize(root).is_ok_and(|r| real.starts_with(&r)) && path.starts_with(root)
    })
}

/// 일을 처리하며 이벤트를 보낸다. 마지막에 항상 `Done`을 보낸다.
pub fn run(job: &Job, tx: &Sender<DeleteEvent>) {
    let total = job.targets.len();
    let mut report = Report {
        dry_run: job.dry_run,
        ..Report::default()
    };
    for (index, target) in job.targets.iter().enumerate() {
        let _ = tx.send(DeleteEvent::Progress {
            index,
            total,
            path: target.path.clone(),
        });
        if let Err(reason) = verify(target, &job.roots, &job.found) {
            report
                .failed
                .push((target.path.clone(), reason.to_string()));
            continue;
        }
        if job.dry_run {
            report.done.push(target.clone());
            continue;
        }
        let result = match job.action {
            Action::Trash => trash::delete(&target.path).map_err(|e| e.to_string()),
            // std의 remove_dir_all은 안쪽의 심볼릭 링크를 따라가지 않는다.
            Action::Delete => fs::remove_dir_all(&target.path).map_err(|e| e.to_string()),
        };
        match result {
            Ok(()) => report.done.push(target.clone()),
            Err(e) => report.failed.push((target.path.clone(), e)),
        }
    }
    let _ = tx.send(DeleteEvent::Done(report));
}

/// 백그라운드 스레드에서 지운다.
pub fn spawn(job: Job) -> Receiver<DeleteEvent> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("sweep-delete".into())
        .spawn(move || run(&job, &tx))
        .expect("삭제 스레드를 만들지 못했어요");
    rx
}

/// 끝까지 기다려 결과를 돌려준다 (테스트용).
pub fn run_blocking(job: &Job) -> Report {
    let (tx, rx) = std::sync::mpsc::channel();
    run(job, &tx);
    drop(tx);
    rx.into_iter()
        .find_map(|e| match e {
            DeleteEvent::Done(r) => Some(r),
            _ => None,
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    /// 임시 폴더 안의 가짜 Rust 프로젝트. 실제 경로(`/private/var/...`)로 돌려준다.
    fn project() -> (TempDir, PathBuf, PathBuf) {
        let d = TempDir::new().unwrap();
        let root = fs::canonicalize(d.path()).unwrap().join("dev");
        write(&root.join("app/Cargo.toml"));
        write(&root.join("app/target/CACHEDIR.TAG"));
        write(&root.join("app/target/debug/bin"));
        let target = root.join("app/target");
        (d, root, target)
    }

    fn job(target: &Path, root: &Path, action: Action, dry_run: bool) -> Job {
        Job {
            targets: vec![Target {
                path: target.to_path_buf(),
                kind: Kind::Target,
                bytes: 100,
            }],
            action,
            roots: vec![root.to_path_buf()],
            found: HashSet::from([target.to_path_buf()]),
            dry_run,
        }
    }

    fn t(path: &Path) -> Target {
        Target {
            path: path.to_path_buf(),
            kind: Kind::Target,
            bytes: 1,
        }
    }

    #[test]
    fn verify_accepts_real_artifact() {
        let (_d, root, target) = project();
        let found = HashSet::from([target.clone()]);
        assert_eq!(verify(&t(&target), &[root], &found), Ok(()));
    }

    #[test]
    fn verify_rejects_unscanned_path() {
        let (_d, root, target) = project();
        assert_eq!(
            verify(&t(&target), &[root], &HashSet::new()),
            Err(RejectReason::NotScanned)
        );
    }

    #[test]
    fn verify_rejects_outside_roots() {
        let (_d, root, target) = project();
        let found = HashSet::from([target.clone()]);
        let other_root = root.join("somewhere-else");
        fs::create_dir_all(&other_root).unwrap();
        assert_eq!(
            verify(&t(&target), &[other_root], &found),
            Err(RejectReason::OutsideRoots)
        );
    }

    #[test]
    fn verify_rejects_dotdot_paths() {
        let (_d, root, target) = project();
        let sneaky = root.join("app/src/../target");
        fs::create_dir_all(root.join("app/src")).unwrap();
        let found = HashSet::from([sneaky.clone(), target]);
        assert_eq!(
            verify(&t(&sneaky), &[root], &found),
            Err(RejectReason::BadPath)
        );
    }

    #[cfg(unix)]
    #[test]
    fn verify_rejects_symlink() {
        let (_d, root, target) = project();
        write(&root.join("other/Cargo.toml"));
        let link = root.join("other/target");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let found = HashSet::from([link.clone()]);
        assert_eq!(
            verify(&t(&link), &[root], &found),
            Err(RejectReason::Symlink)
        );
    }

    #[cfg(unix)]
    #[test]
    fn verify_rejects_symlinked_parent_leading_outside() {
        // 스캔 뒤에 루트 안의 폴더가 루트 밖을 가리키는 링크로 바뀐 경우.
        let (d, root, _target) = project();
        let outside = fs::canonicalize(d.path()).unwrap().join("outside");
        write(&outside.join("victim/Cargo.toml"));
        write(&outside.join("victim/target/CACHEDIR.TAG"));
        std::os::unix::fs::symlink(&outside, root.join("moved")).unwrap();
        let path = root.join("moved/victim/target");
        let found = HashSet::from([path.clone()]);
        assert_eq!(
            verify(&t(&path), &[root], &found),
            Err(RejectReason::OutsideRoots)
        );
        assert!(outside.join("victim/target").exists());
    }

    #[test]
    fn verify_rejects_changed_kind_and_missing() {
        let (_d, root, target) = project();
        let found = HashSet::from([target.clone()]);
        fs::remove_file(root.join("app/Cargo.toml")).unwrap();
        assert_eq!(
            verify(&t(&target), std::slice::from_ref(&root), &found),
            Err(RejectReason::KindChanged("target"))
        );
        fs::remove_dir_all(&target).unwrap();
        assert_eq!(
            verify(&t(&target), &[root], &found),
            Err(RejectReason::NotDir)
        );
    }

    #[test]
    fn dry_run_changes_nothing() {
        let (_d, root, target) = project();
        for action in [Action::Trash, Action::Delete] {
            let report = run_blocking(&job(&target, &root, action, true));
            assert!(report.dry_run);
            assert_eq!(report.done.len(), 1);
            assert!(report.failed.is_empty());
            assert!(target.join("debug/bin").exists());
        }
    }

    #[test]
    fn permanent_delete_removes_folder() {
        let (_d, root, target) = project();
        let report = run_blocking(&job(&target, &root, Action::Delete, false));
        assert_eq!(report.done.len(), 1);
        assert_eq!(report.freed(), 100);
        assert!(!target.exists());
        // 프로젝트의 다른 파일은 그대로.
        assert!(root.join("app/Cargo.toml").exists());
    }

    #[cfg(unix)]
    #[test]
    fn permanent_delete_does_not_follow_inner_symlinks() {
        let (d, root, target) = project();
        let keep = fs::canonicalize(d.path())
            .unwrap()
            .join("keep/precious.txt");
        write(&keep);
        std::os::unix::fs::symlink(keep.parent().unwrap(), target.join("link")).unwrap();
        run_blocking(&job(&target, &root, Action::Delete, false));
        assert!(!target.exists());
        assert!(keep.exists());
    }

    #[test]
    fn rejected_items_are_reported_and_kept() {
        let (_d, root, target) = project();
        let mut j = job(&target, &root, Action::Delete, false);
        j.found.clear();
        let report = run_blocking(&j);
        assert!(report.done.is_empty());
        assert_eq!(report.failed.len(), 1);
        assert!(report.failed[0].1.contains("이번 스캔"));
        assert!(target.exists());
    }

    #[test]
    fn progress_events_then_done() {
        let (_d, root, target) = project();
        let rx = spawn(job(&target, &root, Action::Delete, true));
        let events: Vec<_> = rx.into_iter().collect();
        assert!(matches!(
            events[0],
            DeleteEvent::Progress {
                index: 0,
                total: 1,
                ..
            }
        ));
        assert!(matches!(events.last(), Some(DeleteEvent::Done(_))));
    }

    /// 실제 휴지통(~/.Trash)에 임시 폴더를 넣으므로 기본으로는 돌리지 않는다.
    /// `cargo test -- --ignored trash_moves_folder`로 직접 확인한다.
    #[test]
    #[ignore = "실제 휴지통을 바꾼다"]
    fn trash_moves_folder() {
        let (_d, root, target) = project();
        let report = run_blocking(&job(&target, &root, Action::Trash, false));
        assert_eq!(report.done.len(), 1, "{:?}", report.failed);
        assert!(!target.exists());
    }
}
