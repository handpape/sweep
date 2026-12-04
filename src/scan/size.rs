//! 디스크 사용량 계산 (SPEC 4장).
//!
//! - 파일 크기가 아니라 실제 디스크 사용량(`blocks * 512`)을 센다.
//! - 하드링크는 스캔 전체에서 `(dev, ino)` 한 번만 센다.
//! - 직속 하위 폴더 중 큰 3개와 나머지(`기타`)를 함께 돌려준다.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use jwalk::WalkDir;

use crate::model::{Child, Kind};

/// 상세 패널에 보여줄 상위 하위 폴더 수.
pub const TOP_N: usize = 3;
/// 상위 3개에 들지 못한 나머지를 합친 항목 이름.
pub const OTHER: &str = "기타";

/// 스캔 전체에서 공유하는 하드링크 집합. 링크 수가 2 이상인 파일만 넣는다.
#[derive(Debug, Default)]
pub struct InodeSet(Mutex<HashSet<(u64, u64)>>);

impl InodeSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// 처음 보는 inode면 `true`.
    fn first_time(&self, dev: u64, ino: u64) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((dev, ino))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SizeReport {
    pub bytes: u64,
    pub top_children: Vec<Child>,
}

/// `path` 아래 전체의 디스크 사용량. 심볼릭 링크는 따라가지 않고 링크 자체만 센다.
/// 읽지 못한 항목은 건너뛴다.
pub fn measure(path: &Path, kind: Kind, seen: &InodeSet) -> SizeReport {
    let mut total = 0u64;
    let mut groups: HashMap<String, u64> = HashMap::new();
    // 그룹 이름 → 그 폴더 경로. 폴더가 아닌 그룹(직속 파일)은 여기에 없다.
    let mut group_dir: HashMap<String, PathBuf> = HashMap::new();

    let walk = WalkDir::new(path)
        .follow_links(false)
        .skip_hidden(false)
        .sort(false);
    for entry in walk.into_iter().flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        let bytes = disk_bytes(&meta, seen);
        total += bytes;
        if entry.depth == 0 {
            continue;
        }
        let full = entry.path();
        let Ok(rel) = full.strip_prefix(path) else {
            continue;
        };
        let Some((name, depth)) = group_of(kind, rel) else {
            continue;
        };
        if entry.depth == depth && entry.file_type.is_dir() {
            group_dir
                .entry(name.clone())
                .or_insert_with(|| full.clone());
        }
        *groups.entry(name).or_default() += bytes;
    }

    // 폴더가 아닌 그룹(직속 파일)은 기타로 간다.
    let mut dirs: Vec<Child> = groups
        .into_iter()
        .filter(|(_, bytes)| *bytes > 0)
        .filter_map(|(name, bytes)| {
            let path = group_dir.get(&name)?.clone();
            Some(Child {
                name,
                bytes,
                path: Some(path),
            })
        })
        .collect();
    dirs.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    dirs.truncate(TOP_N);
    let shown: u64 = dirs.iter().map(|c| c.bytes).sum();
    let other = total.saturating_sub(shown);
    if other > 0 {
        dirs.push(Child {
            name: OTHER.to_string(),
            bytes: other,
            path: None,
        });
    }

    SizeReport {
        bytes: total,
        top_children: dirs,
    }
}

/// 실제 디스크 사용량. 이미 센 하드링크면 0.
#[cfg(unix)]
fn disk_bytes(meta: &std::fs::Metadata, seen: &InodeSet) -> u64 {
    use std::os::unix::fs::MetadataExt;
    if !meta.is_dir() && meta.nlink() > 1 && !seen.first_time(meta.dev(), meta.ino()) {
        return 0;
    }
    meta.blocks() * 512
}

#[cfg(not(unix))]
fn disk_bytes(meta: &std::fs::Metadata, _seen: &InodeSet) -> u64 {
    meta.len()
}

/// 상대 경로가 속하는 그룹 이름과 그 그룹 폴더의 깊이.
///
/// `.venv`는 `lib/python*/site-packages/<패키지>`가 그룹이고, 나머지 종류는 직속 하위 항목이 그룹이다.
fn group_of(kind: Kind, rel: &Path) -> Option<(String, usize)> {
    let mut comps = rel.components().filter_map(|c| match c {
        Component::Normal(s) => Some(s),
        _ => None,
    });
    match kind {
        Kind::Venv => {
            let lib = comps.next()?;
            let py = comps.next()?;
            let sp = comps.next()?;
            let pkg = comps.next()?;
            let is_site_packages = lib == OsStr::new("lib")
                && py.to_str().is_some_and(|s| s.starts_with("python"))
                && sp == OsStr::new("site-packages");
            is_site_packages.then(|| (pkg.to_string_lossy().into_owned(), 4))
        }
        _ => comps.next().map(|s| (s.to_string_lossy().into_owned(), 1)),
    }
}

/// 사람이 읽는 크기 (`18.6 GB`). 10진 단위.
pub fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 999.95 && i < UNITS.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    format!("{v:.1} {}", UNITS[i])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write(path: &Path, len: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![7u8; len]).unwrap();
    }

    fn du(path: &Path) -> u64 {
        measure(path, Kind::Target, &InodeSet::new()).bytes
    }

    #[test]
    fn counts_blocks_not_length() {
        let d = TempDir::new().unwrap();
        let t = d.path().join("t");
        write(&t.join("one-byte"), 1);
        let r = du(&t);
        // 1바이트 파일도 최소 한 블록을 차지한다.
        assert!(r >= 512, "{r}");
    }

    #[cfg(unix)]
    #[test]
    fn hardlink_counted_once() {
        let d = TempDir::new().unwrap();
        let t = d.path().join("t");
        write(&t.join("a/file"), 100_000);
        let single = du(&t);
        fs::create_dir_all(t.join("b")).unwrap();
        fs::hard_link(t.join("a/file"), t.join("b/file")).unwrap();
        let linked = du(&t);
        // 폴더 b의 블록만큼만 늘어나고 파일은 다시 세지 않는다.
        let dir_b = fs::symlink_metadata(t.join("b")).unwrap();
        use std::os::unix::fs::MetadataExt;
        assert_eq!(linked, single + dir_b.blocks() * 512);
    }

    #[cfg(unix)]
    #[test]
    fn hardlink_shared_across_artifacts() {
        let d = TempDir::new().unwrap();
        write(&d.path().join("store/pkg"), 200_000);
        fs::create_dir_all(d.path().join("p1/node_modules")).unwrap();
        fs::create_dir_all(d.path().join("p2/node_modules")).unwrap();
        fs::hard_link(
            d.path().join("store/pkg"),
            d.path().join("p1/node_modules/pkg"),
        )
        .unwrap();
        fs::hard_link(
            d.path().join("store/pkg"),
            d.path().join("p2/node_modules/pkg"),
        )
        .unwrap();
        let seen = InodeSet::new();
        let a = measure(&d.path().join("p1/node_modules"), Kind::NodeModules, &seen).bytes;
        let b = measure(&d.path().join("p2/node_modules"), Kind::NodeModules, &seen).bytes;
        assert!(a >= 200_000, "{a}");
        assert!(
            b < 200_000,
            "두 번째 항목에서 같은 inode를 다시 셌어요: {b}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_not_followed() {
        let d = TempDir::new().unwrap();
        write(&d.path().join("big/file"), 1_000_000);
        let t = d.path().join("t");
        fs::create_dir_all(&t).unwrap();
        std::os::unix::fs::symlink(d.path().join("big"), t.join("link")).unwrap();
        assert!(du(&t) < 1_000_000);
    }

    #[test]
    fn top_children_and_other() {
        let d = TempDir::new().unwrap();
        let t = d.path().join("target");
        write(&t.join("debug/x"), 400_000);
        write(&t.join("release/x"), 300_000);
        write(&t.join("doc/x"), 200_000);
        write(&t.join("tmp/x"), 100_000);
        write(&t.join("CACHEDIR.TAG"), 50_000);
        let r = measure(&t, Kind::Target, &InodeSet::new());
        let names: Vec<&str> = r.top_children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["debug", "release", "doc", OTHER]);
        let sum: u64 = r.top_children.iter().map(|c| c.bytes).sum();
        assert_eq!(sum, r.bytes);
        // 기타에는 tmp 폴더와 직속 파일이 들어간다.
        assert!(r.top_children[3].bytes >= 150_000);
    }

    #[test]
    fn empty_dirs_not_in_top_children() {
        let d = TempDir::new().unwrap();
        let t = d.path().join("target");
        write(&t.join("debug/x"), 400_000);
        fs::create_dir_all(t.join("tmp")).unwrap();
        let r = measure(&t, Kind::Target, &InodeSet::new());
        assert!(
            r.top_children.iter().all(|c| c.bytes > 0),
            "{:?}",
            r.top_children
        );
    }

    #[test]
    fn venv_groups_by_site_packages() {
        let d = TempDir::new().unwrap();
        let v = d.path().join(".venv");
        write(&v.join("pyvenv.cfg"), 10);
        write(&v.join("bin/python"), 50_000);
        let sp = v.join("lib/python3.12/site-packages");
        write(&sp.join("torch/a"), 500_000);
        write(&sp.join("numpy/a"), 200_000);
        write(&sp.join("six.py"), 10_000);
        let r = measure(&v, Kind::Venv, &InodeSet::new());
        let names: Vec<&str> = r.top_children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["torch", "numpy", OTHER]);
        assert_eq!(
            r.top_children[0].path.as_deref(),
            Some(sp.join("torch").as_path())
        );
        assert_eq!(r.top_children[2].path, None);
        let sum: u64 = r.top_children.iter().map(|c| c.bytes).sum();
        assert_eq!(sum, r.bytes);
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human(0), "0 B");
        assert_eq!(human(999), "999 B");
        assert_eq!(human(1_000), "1.0 KB");
        assert_eq!(human(18_600_000_000), "18.6 GB");
        assert_eq!(human(999_960_000), "1.0 GB");
    }
}
