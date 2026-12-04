#!/usr/bin/env bash
# Rust 앱 릴리스: 태그 push → GitHub Actions 가 실행 파일 빌드·릴리스 업로드 → sha256 → tap formula 갱신·push.
#   사용: packaging/release.sh <homebrew-tap 로컬 clone 경로>
#   전제: origin 이 GitHub 공개 저장소, 기본 브랜치가 push 돼 있음, gh 로그인.
#   Cargo.toml 의 version 을 올리고 커밋한 뒤 실행한다.
#   앱 이름은 Cargo.toml, 저장소는 gh 에서 읽는다 — 앱마다 고칠 곳 없음. (rust-brew-release 스킬)
#   tap 은 여러 앱이 같이 쓰므로 README 를 덮어쓰지 않고 이 앱 줄만 추가한다.
set -euo pipefail

TAP_DIR="${1:?usage: packaging/release.sh <path to homebrew-tap clone>}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

APP="$(sed -n 's/^name = "\(.*\)"/\1/p' Cargo.toml | head -1)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
TAG="v$VERSION"
REPO="$(gh repo view --json nameWithOwner -q .nameWithOwner)"
BRANCH="$(gh repo view --json defaultBranchRef -q .defaultBranchRef.name)"
FORMULA="packaging/homebrew-tap/Formula/$APP.rb"

[[ -z "$(git status --porcelain)" ]] || { echo "작업 트리에 커밋 안 한 변경이 있음"; exit 1; }
[[ "$(git rev-parse --abbrev-ref HEAD)" == "$BRANCH" ]] || { echo "$BRANCH 에서 실행"; exit 1; }
git rev-parse -q --verify "refs/tags/$TAG" >/dev/null && { echo "$TAG 태그가 이미 있음"; exit 1; }
[[ -d "$TAP_DIR/.git" ]] || { echo "$TAP_DIR 는 tap clone 이 아님"; exit 1; }
[[ -f "$FORMULA" ]] || { echo "$FORMULA 없음 (scaffold 를 먼저)"; exit 1; }

echo "== 검사"
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --quiet
cargo run --quiet -- --version | grep -q "$VERSION" || { echo "--version 출력에 $VERSION 이 없음"; exit 1; }

echo "== $TAG 태그 push"
git tag -a "$TAG" -m "$APP $VERSION"
git push origin "$BRANCH" "$TAG"

echo "== 실행 파일 빌드 기다리기 (GitHub Actions: release)"
RUN_ID=""
for _ in $(seq 1 12); do
  RUN_ID="$(gh run list --repo "$REPO" --workflow release.yml --branch "$TAG" --limit 1 --json databaseId -q '.[0].databaseId' 2>/dev/null || true)"
  [[ -n "$RUN_ID" ]] && break
  sleep 5
done
if [[ -z "$RUN_ID" ]]; then
  # 태그 push 가 workflow 를 깨우지 못하는 경우가 있다 → 수동 실행
  echo "태그 push 로 시작된 빌드가 없어 수동으로 시작"
  gh workflow run release.yml --repo "$REPO" --ref "$BRANCH" -f tag="$TAG"
  sleep 10
  RUN_ID="$(gh run list --repo "$REPO" --workflow release.yml --event workflow_dispatch --limit 1 --json databaseId -q '.[0].databaseId' 2>/dev/null || true)"
fi
[[ -n "$RUN_ID" ]] || { echo "release workflow 실행을 찾지 못함"; exit 1; }
gh run watch "$RUN_ID" --repo "$REPO" --exit-status

echo "== sha256"
TMP="$(mktemp -d)"
gh release download "$TAG" --repo "$REPO" -p '*.sha256' -D "$TMP"
ARM_SHA="$(cut -d' ' -f1 "$TMP/$APP-$TAG-aarch64-apple-darwin.tar.gz.sha256")"
INTEL_SHA="$(cut -d' ' -f1 "$TMP/$APP-$TAG-x86_64-apple-darwin.tar.gz.sha256")"
echo "arm64  $ARM_SHA"; echo "x86_64 $INTEL_SHA"

echo "== tap formula 갱신"
git -C "$TAP_DIR" pull --ff-only
mkdir -p "$TAP_DIR/Formula"
sed -e "s|__VERSION__|$VERSION|g" -e "s|__ARM_SHA256__|$ARM_SHA|" -e "s|__INTEL_SHA256__|$INTEL_SHA|" \
    "$FORMULA" > "$TAP_DIR/Formula/$APP.rb"
# tap README 표에 이 앱 줄이 없으면 추가 (다른 앱 줄은 그대로). 설명은 packaging/tap-row.txt 가 있으면 그것, 없으면 Cargo description.
DESC="$(cat packaging/tap-row.txt 2>/dev/null || sed -n 's/^description = "\(.*\)"/\1/p' Cargo.toml | head -1)"
if [[ -f "$TAP_DIR/README.md" ]] && ! grep -q "github.com/$REPO)" "$TAP_DIR/README.md"; then
  [[ -z "$(tail -c1 "$TAP_DIR/README.md")" ]] || echo >> "$TAP_DIR/README.md"
  printf '| [%s](https://github.com/%s) | %s |\n' "$APP" "$REPO" "$DESC" >> "$TAP_DIR/README.md"
fi
git -C "$TAP_DIR" add "Formula/$APP.rb" README.md
git -C "$TAP_DIR" commit -m "$APP $VERSION"
git -C "$TAP_DIR" push -u origin HEAD

echo "== 완료. 확인: brew update && brew upgrade $APP (처음이면 brew tap … && brew trust … && brew install $APP)"
