//! 폴더가 어떤 `Kind`인지 판정하는 규칙 (SPEC 3장).
//!
//! 파일 시스템을 읽기만 하고 아무것도 바꾸지 않는다. 삭제 직전 재검증에도 같은 함수를 쓴다.

use std::fs;
use std::path::Path;

use crate::model::Kind;

/// Xcode DerivedData 루트의 끝부분. 그 직속 하위 폴더가 `Kind::DerivedData`다.
const DERIVED_DATA_SUFFIX: &str = "Library/Developer/Xcode/DerivedData";

/// `path`가 산출물 폴더이면 그 종류를 돌려준다.
///
/// 심볼릭 링크나 폴더가 아닌 것은 대상이 아니다.
pub fn detect(path: &Path) -> Option<Kind> {
    // 탐색 중 모든 폴더에 불리므로, 파일 시스템을 읽기 전에 이름과 위치로 먼저 거른다.
    let name = path.file_name()?.to_str()?;
    let parent = path.parent()?;
    let candidate = match name {
        _ if is_derived_data_root(parent) => Kind::DerivedData,
        "target" => Kind::Target,
        "node_modules" => Kind::NodeModules,
        ".venv" | "venv" | "env" => Kind::Venv,
        ".next" => Kind::Next,
        _ => return None,
    };
    if !is_real_dir(path) {
        return None;
    }

    let ok = match candidate {
        Kind::Target => {
            parent.join("Cargo.toml").is_file()
                && (path.join("CACHEDIR.TAG").is_file() || path.join(".rustc_info.json").is_file())
        }
        Kind::NodeModules | Kind::Next => parent.join("package.json").is_file(),
        Kind::Venv => path.join("pyvenv.cfg").is_file(),
        Kind::DerivedData => true,
    };
    ok.then_some(candidate)
}

/// `path`가 `.../Library/Developer/Xcode/DerivedData`인지.
pub fn is_derived_data_root(path: &Path) -> bool {
    path.ends_with(DERIVED_DATA_SUFFIX)
}

/// 다시 만드는 명령 (SPEC 3장 표). `path`는 산출물 폴더.
pub fn rebuild_command(kind: Kind, path: &Path) -> &'static str {
    let parent = path.parent().unwrap_or(path);
    let has = |f: &str| parent.join(f).is_file();
    match kind {
        Kind::Target => "cargo build",
        Kind::NodeModules if has("pnpm-lock.yaml") => "pnpm install",
        Kind::NodeModules if has("yarn.lock") => "yarn",
        Kind::NodeModules => "npm install",
        Kind::Venv if has("pyproject.toml") && has("uv.lock") => "uv sync",
        Kind::Venv => "pip install -r requirements.txt",
        Kind::Next => "next build",
        Kind::DerivedData => "Xcode가 다음 빌드 때 자동 생성",
    }
}

/// 심볼릭 링크를 따라가지 않고 진짜 폴더인지 본다.
fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_dir())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tempfile::TempDir;

    /// 임시 폴더 안에 파일과 폴더를 만든다. 끝이 `/`면 폴더.
    fn tree(entries: &[&str]) -> TempDir {
        let dir = TempDir::new().unwrap();
        for e in entries {
            let p = dir.path().join(e.trim_end_matches('/'));
            if e.ends_with('/') {
                fs::create_dir_all(&p).unwrap();
            } else {
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(&p, "").unwrap();
            }
        }
        dir
    }

    fn at(dir: &TempDir, rel: &str) -> PathBuf {
        dir.path().join(rel)
    }

    // --- target ---

    #[test]
    fn target_with_cachedir_tag() {
        let d = tree(&["p/Cargo.toml", "p/target/CACHEDIR.TAG"]);
        assert_eq!(detect(&at(&d, "p/target")), Some(Kind::Target));
    }

    #[test]
    fn target_with_rustc_info() {
        let d = tree(&["p/Cargo.toml", "p/target/.rustc_info.json"]);
        assert_eq!(detect(&at(&d, "p/target")), Some(Kind::Target));
    }

    #[test]
    fn target_without_cargo_toml_is_not_artifact() {
        let d = tree(&["p/target/CACHEDIR.TAG"]);
        assert_eq!(detect(&at(&d, "p/target")), None);
    }

    #[test]
    fn target_without_marker_is_not_artifact() {
        // 예: Maven 프로젝트에 Cargo.toml만 같이 있는 경우나 손으로 만든 target 폴더.
        let d = tree(&["p/Cargo.toml", "p/target/debug/"]);
        assert_eq!(detect(&at(&d, "p/target")), None);
    }

    // --- node_modules ---

    #[test]
    fn node_modules_with_package_json() {
        let d = tree(&["p/package.json", "p/node_modules/"]);
        assert_eq!(detect(&at(&d, "p/node_modules")), Some(Kind::NodeModules));
    }

    #[test]
    fn node_modules_without_package_json_is_not_artifact() {
        let d = tree(&["p/node_modules/"]);
        assert_eq!(detect(&at(&d, "p/node_modules")), None);
    }

    // --- .venv ---

    #[test]
    fn venv_names_with_pyvenv_cfg() {
        for name in [".venv", "venv", "env"] {
            let d = tree(&[&format!("p/{name}/pyvenv.cfg")]);
            assert_eq!(
                detect(&at(&d, &format!("p/{name}"))),
                Some(Kind::Venv),
                "{name}"
            );
        }
    }

    #[test]
    fn venv_without_pyvenv_cfg_is_not_artifact() {
        let d = tree(&["p/.venv/lib/", "p/env/"]);
        assert_eq!(detect(&at(&d, "p/.venv")), None);
        assert_eq!(detect(&at(&d, "p/env")), None);
    }

    #[test]
    fn other_name_with_pyvenv_cfg_is_not_artifact() {
        let d = tree(&["p/pyenv/pyvenv.cfg"]);
        assert_eq!(detect(&at(&d, "p/pyenv")), None);
    }

    // --- .next ---

    #[test]
    fn next_with_package_json() {
        let d = tree(&["p/package.json", "p/.next/"]);
        assert_eq!(detect(&at(&d, "p/.next")), Some(Kind::Next));
    }

    #[test]
    fn next_without_package_json_is_not_artifact() {
        let d = tree(&["p/.next/"]);
        assert_eq!(detect(&at(&d, "p/.next")), None);
    }

    // --- DerivedData ---

    #[test]
    fn derived_data_children() {
        let d = tree(&[
            "Library/Developer/Xcode/DerivedData/App-abcdef/",
            "Library/Developer/Xcode/DerivedData/ModuleCache.noindex/",
        ]);
        let root = at(&d, "Library/Developer/Xcode/DerivedData");
        assert!(is_derived_data_root(&root));
        assert_eq!(detect(&root.join("App-abcdef")), Some(Kind::DerivedData));
        assert_eq!(
            detect(&root.join("ModuleCache.noindex")),
            Some(Kind::DerivedData)
        );
        // 루트 자체와 더 깊은 폴더는 대상이 아니다.
        assert_eq!(detect(&root), None);
    }

    #[test]
    fn derived_data_deeper_or_elsewhere_is_not_artifact() {
        let d = tree(&[
            "Library/Developer/Xcode/DerivedData/App-abcdef/Build/",
            "other/DerivedData/App/",
        ]);
        assert_eq!(
            detect(&at(
                &d,
                "Library/Developer/Xcode/DerivedData/App-abcdef/Build"
            )),
            None
        );
        assert_eq!(detect(&at(&d, "other/DerivedData/App")), None);
    }

    // --- 공통 ---

    #[test]
    fn files_and_missing_paths_are_not_artifacts() {
        let d = tree(&["p/package.json", "p/node_modules"]); // 폴더가 아니라 파일
        assert_eq!(detect(&at(&d, "p/node_modules")), None);
        assert_eq!(detect(&at(&d, "p/missing")), None);
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_dir_is_not_artifact() {
        let d = tree(&[
            "real/Cargo.toml",
            "real/target/CACHEDIR.TAG",
            "p/Cargo.toml",
        ]);
        std::os::unix::fs::symlink(at(&d, "real/target"), at(&d, "p/target")).unwrap();
        assert_eq!(detect(&at(&d, "real/target")), Some(Kind::Target));
        assert_eq!(detect(&at(&d, "p/target")), None);
    }

    #[test]
    fn unrelated_dirs_are_not_artifacts() {
        let d = tree(&["p/package.json", "p/Cargo.toml", "p/src/", "p/build/"]);
        assert_eq!(detect(&at(&d, "p/src")), None);
        assert_eq!(detect(&at(&d, "p/build")), None);
    }

    // --- 다시 만드는 명령 ---

    #[test]
    fn rebuild_node_package_managers() {
        let d = tree(&[
            "npm/package.json",
            "npm/node_modules/",
            "pnpm/package.json",
            "pnpm/pnpm-lock.yaml",
            "pnpm/node_modules/",
            "yarn/package.json",
            "yarn/yarn.lock",
            "yarn/node_modules/",
        ]);
        let cmd = |p: &str| rebuild_command(Kind::NodeModules, &at(&d, p));
        assert_eq!(cmd("npm/node_modules"), "npm install");
        assert_eq!(cmd("pnpm/node_modules"), "pnpm install");
        assert_eq!(cmd("yarn/node_modules"), "yarn");
    }

    #[test]
    fn rebuild_python() {
        let d = tree(&[
            "pip/.venv/pyvenv.cfg",
            "uv/pyproject.toml",
            "uv/uv.lock",
            "uv/.venv/pyvenv.cfg",
            "pyproj/pyproject.toml",
            "pyproj/.venv/pyvenv.cfg",
        ]);
        let cmd = |p: &str| rebuild_command(Kind::Venv, &at(&d, p));
        assert_eq!(cmd("pip/.venv"), "pip install -r requirements.txt");
        assert_eq!(cmd("uv/.venv"), "uv sync");
        // uv.lock 없이 pyproject.toml만 있으면 pip.
        assert_eq!(cmd("pyproj/.venv"), "pip install -r requirements.txt");
    }

    #[test]
    fn rebuild_fixed_commands() {
        let p = Path::new("/x/y");
        assert_eq!(rebuild_command(Kind::Target, p), "cargo build");
        assert_eq!(rebuild_command(Kind::Next, p), "next build");
        assert_eq!(
            rebuild_command(Kind::DerivedData, p),
            "Xcode가 다음 빌드 때 자동 생성"
        );
    }
}
