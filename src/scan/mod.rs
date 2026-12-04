//! 스캔: ROOTS를 탐색해 산출물 폴더를 찾고 크기와 작업 시각을 계산한다.
//!
//! 결과는 `ScanEvent`로 채널에 보낸다. TUI는 `spawn`으로 백그라운드 스레드에서 돌리고,
//! `--json`과 테스트는 `collect`로 끝까지 기다린다.

pub mod activity;
pub mod detect;
pub mod size;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use jwalk::{ClientState, WalkDirGeneric};

use crate::config::Config;
use crate::model::{Artifact, Kind, ScanEvent};

/// 이 이름의 폴더 안으로는 들어가지 않는다.
const SKIP_NAMES: [&str; 2] = [".git", ".Trash"];
/// 진행 이벤트를 보내는 간격 (폴더 수).
const PROGRESS_EVERY: u64 = 500;

#[derive(Debug, Clone, PartialEq)]
pub struct ScanOptions {
    pub roots: Vec<PathBuf>,
    /// 이 경로 아래는 스캔하지 않는다.
    pub exclude: Vec<PathBuf>,
    /// 이 경로들로는 들어가지 않는다 (`~/Library`, `/System`).
    pub skip_paths: Vec<PathBuf>,
    /// Xcode DerivedData 루트. 있으면 ROOTS와 별개로 스캔한다.
    pub derived_data_root: Option<PathBuf>,
    pub active_days: u32,
    pub stale_days: u32,
}

impl ScanOptions {
    pub fn from_config(config: &Config, home: Option<&Path>) -> Self {
        let mut skip_paths = vec![PathBuf::from("/System")];
        if let Some(h) = home {
            skip_paths.push(h.join("Library"));
        }
        let derived_data_root = home
            .filter(|_| cfg!(target_os = "macos") && config.derived_data)
            .map(|h| h.join("Library/Developer/Xcode/DerivedData"))
            .filter(|p| p.is_dir());
        Self {
            roots: config.roots.clone(),
            exclude: config.exclude.clone(),
            skip_paths,
            derived_data_root,
            active_days: config.active_days,
            stale_days: config.stale_days,
        }
    }

    /// 탐색할 루트들: ROOTS 다음에 DerivedData 루트.
    pub fn all_roots(&self) -> Vec<PathBuf> {
        let mut roots = self.roots.clone();
        roots.extend(self.derived_data_root.clone());
        roots
    }

    fn is_skipped(&self, path: &Path) -> bool {
        let name_skipped = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| SKIP_NAMES.contains(&n));
        name_skipped
            || self.skip_paths.iter().any(|p| p == path)
            || self.exclude.iter().any(|e| path.starts_with(e))
    }
}

/// jwalk가 항목마다 들고 다니는 판정 결과.
#[derive(Debug, Default)]
struct Detected;

impl ClientState for Detected {
    type ReadDirState = ();
    type DirEntryState = Option<Kind>;
}

/// 스캔을 끝까지 돌리며 이벤트를 보낸다. 받는 쪽이 사라지면 일찍 멈춘다.
pub fn run(opts: &ScanOptions, tx: &Sender<ScanEvent>) {
    let started = Instant::now();
    let now = SystemTime::now();
    let seen = size::InodeSet::new();
    let mut found: HashSet<PathBuf> = HashSet::new();
    let mut dirs = 0u64;

    let mut report = |path: PathBuf, kind: Kind| -> bool {
        if !found.insert(path.clone()) {
            return true; // 루트가 겹쳐 이미 찾은 항목
        }
        let measured = size::measure(&path, kind, &seen);
        let project_modified = activity::project_modified(&path, kind);
        let artifact = Artifact {
            rebuild: detect::rebuild_command(kind, &path).to_string(),
            status: activity::classify(project_modified, now, opts.active_days, opts.stale_days),
            path,
            kind,
            bytes: measured.bytes,
            top_children: measured.top_children,
            project_modified,
        };
        tx.send(ScanEvent::Found(artifact)).is_ok()
    };

    for root in opts.all_roots() {
        if opts.exclude.iter().any(|e| root.starts_with(e)) {
            continue;
        }
        if !root.is_dir() {
            let message = "폴더가 없어요".to_string();
            if tx
                .send(ScanEvent::Error {
                    path: root,
                    message,
                })
                .is_err()
            {
                return;
            }
            continue;
        }
        // 루트 자체가 산출물이면 그 안을 탐색하지 않는다.
        if let Some(kind) = detect::detect(&root) {
            if !report(root, kind) {
                return;
            }
            continue;
        }

        let filter = Arc::new(opts.clone());
        let walk = WalkDirGeneric::<Detected>::new(&root)
            .follow_links(false)
            .skip_hidden(false)
            .sort(false)
            .process_read_dir(move |_depth, dir, _state, children| {
                children.retain_mut(|child| {
                    let Ok(entry) = child else { return true }; // 에러는 그대로 넘긴다
                    if !entry.file_type.is_dir() {
                        return false; // 파일과 심볼릭 링크는 필요 없다
                    }
                    let path = dir.join(&entry.file_name);
                    if filter.is_skipped(&path) {
                        return false;
                    }
                    if let Some(kind) = detect::detect(&path) {
                        entry.client_state = Some(kind);
                        entry.read_children = None; // 찾은 폴더 안으로는 내려가지 않는다
                    }
                    true
                });
            });

        for entry in walk {
            match entry {
                Ok(entry) => {
                    dirs += 1;
                    if dirs.is_multiple_of(PROGRESS_EVERY)
                        && tx.send(ScanEvent::Progress { dirs }).is_err()
                    {
                        return;
                    }
                    if let Some(kind) = entry.client_state {
                        if !report(entry.path(), kind) {
                            return;
                        }
                    }
                }
                Err(e) => {
                    let path = e
                        .path()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| root.clone());
                    let message = e
                        .io_error()
                        .map(|io| io.to_string())
                        .unwrap_or_else(|| e.to_string());
                    if tx.send(ScanEvent::Error { path, message }).is_err() {
                        return;
                    }
                }
            }
        }
    }

    let _ = tx.send(ScanEvent::Done {
        dirs,
        elapsed: started.elapsed(),
    });
}

/// 백그라운드 스레드에서 스캔을 시작한다. 돌려받은 `Receiver`를 버리면 스레드는 다음 이벤트를
/// 보내려다 멈춘다 (다시 스캔할 때 이전 스캔을 버리는 방법).
pub fn spawn(opts: ScanOptions) -> Receiver<ScanEvent> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("sweep-scan".into())
        .spawn(move || run(&opts, &tx))
        .expect("스캔 스레드를 만들지 못했어요");
    rx
}

/// 결과를 모아 돌려준다 (`--json`과 테스트용).
pub fn collect(opts: &ScanOptions) -> ScanResult {
    let (tx, rx) = std::sync::mpsc::channel();
    run(opts, &tx);
    drop(tx);
    let mut result = ScanResult::default();
    for ev in rx {
        match ev {
            ScanEvent::Found(a) => result.artifacts.push(a),
            ScanEvent::Error { path, message } => result.errors.push((path, message)),
            ScanEvent::Done { dirs, elapsed } => {
                result.dirs = dirs;
                result.elapsed = elapsed;
            }
            ScanEvent::Progress { .. } => {}
        }
    }
    result
        .artifacts
        .sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    result
}

#[derive(Debug, Default)]
pub struct ScanResult {
    /// 크기 큰 순.
    pub artifacts: Vec<Artifact>,
    pub errors: Vec<(PathBuf, String)>,
    pub dirs: u64,
    pub elapsed: std::time::Duration,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write(path: &Path, len: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![1u8; len]).unwrap();
    }

    fn opts(roots: &[&Path]) -> ScanOptions {
        ScanOptions {
            roots: roots.iter().map(|p| p.to_path_buf()).collect(),
            exclude: vec![],
            skip_paths: vec![],
            derived_data_root: None,
            active_days: 3,
            stale_days: 30,
        }
    }

    fn rel_paths(d: &TempDir, r: &ScanResult) -> Vec<String> {
        let mut v: Vec<String> = r
            .artifacts
            .iter()
            .map(|a| {
                a.path
                    .strip_prefix(d.path())
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        v.sort();
        v
    }

    /// 여러 종류가 섞인 가짜 작업 폴더.
    fn fake_dev() -> TempDir {
        let d = TempDir::new().unwrap();
        let p = d.path();
        write(&p.join("dev/rusty/Cargo.toml"), 10);
        write(&p.join("dev/rusty/target/CACHEDIR.TAG"), 10);
        write(&p.join("dev/rusty/target/debug/big"), 300_000);
        write(&p.join("dev/web/package.json"), 10);
        write(&p.join("dev/web/node_modules/react/index.js"), 100_000);
        // 중첩된 node_modules는 따로 잡히지 않아야 한다.
        write(&p.join("dev/web/node_modules/react/package.json"), 10);
        write(
            &p.join("dev/web/node_modules/react/node_modules/x/i.js"),
            50_000,
        );
        write(&p.join("dev/web/.next/cache/x"), 20_000);
        write(&p.join("dev/py/.venv/pyvenv.cfg"), 10);
        // 조건에 안 맞는 폴더들
        write(&p.join("dev/notrust/target/x"), 10);
        write(&p.join("dev/web/.git/node_modules/x"), 10);
        d
    }

    #[test]
    fn finds_each_kind_once() {
        let d = fake_dev();
        let r = collect(&opts(&[&d.path().join("dev")]));
        assert_eq!(
            rel_paths(&d, &r),
            [
                "dev/py/.venv",
                "dev/rusty/target",
                "dev/web/.next",
                "dev/web/node_modules"
            ]
        );
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        // 크기 큰 순.
        assert_eq!(r.artifacts[0].kind, Kind::Target);
        assert!(r.artifacts.windows(2).all(|w| w[0].bytes >= w[1].bytes));
    }

    #[test]
    fn nested_node_modules_counted_inside_parent() {
        let d = fake_dev();
        let r = collect(&opts(&[&d.path().join("dev")]));
        let nm = r
            .artifacts
            .iter()
            .find(|a| a.kind == Kind::NodeModules)
            .unwrap();
        assert!(nm.bytes >= 150_000, "{}", nm.bytes);
        assert_eq!(nm.rebuild, "npm install");
    }

    #[test]
    fn exclude_and_skip_paths() {
        let d = fake_dev();
        let mut o = opts(&[&d.path().join("dev")]);
        o.exclude = vec![d.path().join("dev/web")];
        o.skip_paths = vec![d.path().join("dev/py")];
        let r = collect(&o);
        assert_eq!(rel_paths(&d, &r), ["dev/rusty/target"]);
    }

    #[test]
    fn overlapping_roots_report_once() {
        let d = fake_dev();
        let r = collect(&opts(&[&d.path().join("dev"), &d.path().join("dev/web")]));
        assert_eq!(r.artifacts.len(), 4);
    }

    #[test]
    fn root_that_is_artifact() {
        let d = fake_dev();
        let r = collect(&opts(&[&d.path().join("dev/rusty/target")]));
        assert_eq!(rel_paths(&d, &r), ["dev/rusty/target"]);
    }

    #[test]
    fn missing_root_is_error() {
        let d = TempDir::new().unwrap();
        let r = collect(&opts(&[&d.path().join("nope")]));
        assert!(r.artifacts.is_empty());
        assert_eq!(r.errors.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_dirs_not_followed() {
        let d = fake_dev();
        fs::create_dir_all(d.path().join("other")).unwrap();
        std::os::unix::fs::symlink(d.path().join("dev"), d.path().join("other/link")).unwrap();
        let r = collect(&opts(&[&d.path().join("other")]));
        assert!(r.artifacts.is_empty());
    }

    #[test]
    fn derived_data_root_children() {
        let d = fake_dev();
        let dd = d.path().join("Library/Developer/Xcode/DerivedData");
        write(&dd.join("App-abc/Build/x"), 40_000);
        write(&dd.join("App-abc/info.plist"), 10);
        write(&dd.join("Lib-def/Index.noindex/x"), 10_000);
        let mut o = opts(&[&d.path().join("dev")]);
        o.derived_data_root = Some(dd);
        let r = collect(&o);
        let derived: Vec<_> = r
            .artifacts
            .iter()
            .filter(|a| a.kind == Kind::DerivedData)
            .collect();
        assert_eq!(derived.len(), 2);
        let app = derived
            .iter()
            .find(|a| a.path.ends_with("App-abc"))
            .unwrap();
        assert_eq!(app.top_children[0].name, "Build");
    }

    #[test]
    fn spawn_runs_in_background() {
        let d = fake_dev();
        let rx = spawn(opts(&[&d.path().join("dev")]));
        let events: Vec<_> = rx.into_iter().collect();
        let found = events
            .iter()
            .filter(|e| matches!(e, ScanEvent::Found(_)))
            .count();
        assert_eq!(found, 4);
        assert!(matches!(events.last(), Some(ScanEvent::Done { .. })));
    }

    #[test]
    fn reports_progress_and_done() {
        let d = fake_dev();
        let (tx, rx) = std::sync::mpsc::channel();
        run(&opts(&[&d.path().join("dev")]), &tx);
        drop(tx);
        let events: Vec<_> = rx.into_iter().collect();
        assert!(matches!(events.last(), Some(ScanEvent::Done { dirs, .. }) if *dirs > 0));
    }
}
