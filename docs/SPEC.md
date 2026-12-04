# sweep 명세

디자인 시안: https://claude.ai/artifact/EanQaEWvh2CKzWNzNwS2sC

## 1. 목적

개발하다 보면 Rust `target/`, `node_modules/`, Python `.venv/`, Xcode `DerivedData`가 프로젝트마다 쌓여 수십 GB를 차지한다. sweep은 이를 한 번에 찾아 크기순으로 보여주고, 안전하게 골라서 지우게 해준다.

대상 OS: macOS (Apple Silicon). Linux에서도 컴파일은 되게 하되, `DerivedData`와 Finder 열기는 macOS 전용으로 처리한다.

## 2. 실행 방법

```
sweep [ROOTS...] [OPTIONS]
```

| 인자 / 옵션 | 설명 | 기본값 |
|---|---|---|
| `ROOTS` | 스캔할 폴더들 | 설정 파일의 `roots`, 없으면 `~/dev` |
| `--json` | TUI 없이 스캔 결과를 JSON 배열로 stdout에 출력하고 종료 | off |
| `--dry-run` | 삭제를 실제로 하지 않고 상태줄과 로그에만 표시 | off |
| `--min-size <SIZE>` | 이보다 작은 항목은 숨김 (`50MB`, `1GB` 형식) | `10MB` |
| `--no-derived-data` | Xcode DerivedData 스캔 안 함 | off |

Xcode DerivedData(`~/Library/Developer/Xcode/DerivedData`)는 ROOTS와 별개로 항상 추가 스캔한다 (macOS, 폴더가 있을 때만).

## 3. 찾는 대상 (판정 규칙)

폴더를 하나 찾으면 **그 안으로는 더 내려가지 않는다** (예: `node_modules` 안의 `node_modules`는 따로 세지 않음).

| Kind | 폴더 이름 | 판정 조건 | 다시 만드는 명령 |
|---|---|---|---|
| `target` | `target` | 부모 폴더에 `Cargo.toml`이 있고, 폴더 안에 `CACHEDIR.TAG` 또는 `.rustc_info.json`이 있음 | `cargo build` |
| `node_modules` | `node_modules` | 부모 폴더에 `package.json`이 있음 | `npm install` (부모에 `pnpm-lock.yaml`이 있으면 `pnpm install`, `yarn.lock`이면 `yarn`) |
| `.venv` | `.venv`, `venv`, `env` | 폴더 안에 `pyvenv.cfg`가 있음 | `pip install -r requirements.txt` (부모에 `pyproject.toml`과 `uv.lock`이 있으면 `uv sync`) |
| `.next` | `.next` | 부모 폴더에 `package.json`이 있음 | `next build` |
| `DerivedData` | DerivedData 폴더의 직속 하위 폴더 각각 | 위치로 판정 | Xcode가 다음 빌드 때 자동 생성 |

탐색할 때 건너뛸 폴더: `.git`, `~/Library`(DerivedData 루트는 따로 스캔), `/System`, `.Trash`.

판정 규칙은 `scan/detect.rs`에 `fn detect(path: &Path) -> Option<Kind>` 같은 순수 함수로 두고, 규칙마다 단위 테스트를 단다.

## 4. 크기 계산

- 파일 크기가 아니라 **실제 디스크 사용량**으로 계산한다: `MetadataExt::blocks() * 512`.
- 같은 inode(하드링크)는 한 번만 센다. pnpm처럼 하드링크를 많이 쓰는 경우 중복으로 부풀지 않게, 스캔 전체에서 `(dev, ino)` 집합을 공유한다.
- 각 항목의 **안쪽 크기 상위 3개**도 함께 계산한다 (직속 하위 폴더 기준, 나머지는 "기타"로 합침). 상세 패널의 "안쪽 크기"에 쓴다.
  - `target`: `debug/`, `release/`, `doc/` 등
  - `node_modules`, `.venv`: 가장 큰 패키지 폴더들 (`.venv`는 `lib/python*/site-packages/` 아래 기준)
  - `DerivedData`: `Build/`, `Index.noindex/`, `Logs/` 등

## 5. 프로젝트 작업 시각 (MODIFIED 열)

산출물 폴더 자체의 수정 시각이 아니라 **그 프로젝트를 마지막으로 만진 시각**을 보여준다. 다음 중 가장 최근 값을 쓴다.

1. 프로젝트 루트(산출물의 부모)의 `.git/index`, `.git/HEAD` 수정 시각
2. 프로젝트 루트 바로 아래 파일들, 그리고 `src/` 바로 아래 파일들의 수정 시각 (산출물 폴더와 숨김 폴더는 제외, 하위로 깊게 내려가지 않음)

DerivedData는 원래 프로젝트 경로를 알기 어려우므로 해당 폴더의 `info.plist` 수정 시각을 쓰고, 없으면 폴더 자체의 수정 시각을 쓴다.

분류 (설정으로 조정 가능):
- **작업 중**: 3일 이내 → 주황색, 삭제 시 경고
- **오래됨**: 30일 초과 → 초록색, 앱 시작 시 미리 선택됨
- 그 사이: 회색

## 6. 화면

크기 1280×800 기준 시안을 따른다. 터미널 크기에 맞춰 늘어나고 줄어들어야 하며, 가로 100칸 미만이면 상세 패널을 숨긴다.

### 6.1 헤더 (1줄)
- `sweep` 라벨 (주황 배경)
- 스캔 상태: 진행 중이면 스피너와 "scanning… 1,284 dirs", 끝나면 `✓ scan done · 2 roots · 1,284 dirs · 3.1s`
- 오른쪽: `reclaimable <남은 합계>`, `freed this session <이번 세션에서 확보한 합계>`

### 6.2 종류별 탭 (1줄)
`All`, `target`, `node_modules`, `.venv`, `DerivedData`, `.next` — 각 탭에 합계 용량 표시. 선택한 탭은 주황 배경. 오른쪽에 `[a] 30일 넘은 것 선택`, `[x] 해제`.

### 6.3 목록 (왼쪽, 남은 공간 전부)
테두리 제목: `크기순 · N개` (정렬 기준이 바뀌면 제목도 바뀜).

열: 체크박스 `[x]`/`[ ]` · 크기 막대(14칸, 가장 큰 항목 기준, `█`와 `░`) · 크기 · 종류(종류별 색) · 경로(앞부분 회색, 마지막 이름 흰색, 길면 앞을 `…`로 줄임) · 작업 시각(`2d ago`, 분류별 색).

현재 커서 행은 배경색으로 강조한다. 스캔 중에는 찾는 대로 행이 추가되고, 정렬은 계속 유지된다.

### 6.4 상세 (오른쪽, 폭 약 42칸)
- 크기(크게), 종류
- 전체 경로
- 수정: `2일 전 · 작업 중` / `41일 전 · 오래됨`
- 다시 만들기: 3장 표의 명령
- 작업 중이면 경고 문구: `⚠ 최근 3일 안에 작업한 프로젝트예요. 지우면 다음 빌드가 오래 걸려요.`
- 안쪽 크기: 상위 3개 + 기타, 각각 막대(10칸)와 크기

### 6.5 상태줄 (1줄)
- 왼쪽: 마지막 동작 결과 (`✓ 4개 · 18.6 GB 휴지통으로 이동`) 또는 안내 문구
- 오른쪽: `선택 N개 · <합계>`, `[d] 지우기` (선택이 없으면 흐리게)

### 6.6 확인 창 (가운데 팝업, `Clear` 위젯 위에 그림)
- 제목: `N개 · <합계> 지울까요?`
- 본문: `휴지통으로 옮기면 Finder에서 되돌릴 수 있어요.`
- 선택에 작업 중 항목이 있으면: `⚠ 이 중 K개는 최근 3일 안에 작업한 프로젝트예요.`
- 버튼: `[n] 취소` · `[D] 영구 삭제` · `[t] 휴지통으로` (기본, Enter도 같은 동작)

### 6.7 하단 단축키 줄
`↑↓ 이동 · Space 선택 · a 오래된 것 선택 · Enter 하위 폴더 · s 정렬 · o Finder에서 열기 · d 지우기 · R 다시 스캔 · q 종료`

## 7. 키 입력

| 키 | 동작 |
|---|---|
| `↑` `↓` / `k` `j` | 커서 이동 |
| `PgUp` `PgDn` / `g` `G` | 페이지 이동 / 처음·끝 |
| `Space` | 커서 행 선택 토글 |
| `a` | 오래된 항목(30일 초과) 모두 선택 (현재 탭 기준) |
| `x` | 선택 모두 해제 |
| `Tab` / `Shift+Tab`, `1`~`6` | 탭 이동 |
| `s` | 정렬 순환: 크기 ↓ → 작업 시각 오래된 순 → 경로 |
| `Enter` | 상세 패널의 "안쪽 크기"에 포커스 (다시 누르면 목록으로) |
| `o` | Finder에서 보기 (`open -R <path>`) |
| `d` | 선택이 있으면 확인 창 열기 |
| 확인 창에서 `t` / `Enter` | 휴지통으로 이동 |
| 확인 창에서 `D` | 영구 삭제 |
| 확인 창에서 `n` / `Esc` | 취소 |
| `R` | 다시 스캔 (기존 결과 지우고 처음부터) |
| `?` | 도움말 팝업 (단축키 전체) |
| `q` / `Ctrl+C` | 종료 (삭제 진행 중이면 끝날 때까지 기다린다고 표시) |

## 8. 삭제

1. 확인 창에서 실행하면 선택 항목을 백그라운드 스레드에 넘긴다.
2. 항목마다 지우기 직전에 재검증한다 (CLAUDE.md의 안전 규칙). 실패한 항목은 건너뛰고 이유를 모은다.
3. 휴지통: `trash::delete_all`. 영구 삭제: `std::fs::remove_dir_all`.
4. 진행 중에는 상태줄에 `deleting 2/4 · ~/dev/keybar/target`처럼 표시한다.
5. 끝나면 지운 항목을 목록에서 빼고, `freed this session`에 더하고, 상태줄에 결과를 표시한다. 실패가 있으면 `⚠ 1개 실패 — 자세히 보려면 ?` 형태로 알리고 도움말 팝업 아래쪽에 실패 사유를 보여준다.
6. `--dry-run`이면 2번까지만 하고 `(dry-run) 지웠을 항목: …`으로 표시한다.

## 9. 설정 파일

`~/.config/sweep/config.toml` (없으면 기본값으로 동작, 앱이 파일을 만들지는 않음)

```toml
roots = ["~/dev", "~/work"]
exclude = ["~/dev/keep-this-one"]   # 이 경로 아래는 스캔하지 않음
min_size = "10MB"
active_days = 3
stale_days = 30
derived_data = true
default_action = "trash"            # "trash" | "delete"
```

## 10. 색

시안의 색을 `ui/theme.rs`에 상수로 둔다. 트루컬러(`Color::Rgb`)를 쓴다.

| 이름 | 값 | 쓰는 곳 |
|---|---|---|
| `BG` | `#0B0E14` | 배경 (터미널 배경을 덮어쓰지 않으려면 `Color::Reset`도 고려) |
| `PANEL_BORDER` | `#2A3140` | 패널 테두리 |
| `TEXT` | `#C9D1D9` | 기본 글자 |
| `TEXT_BRIGHT` | `#FFFFFF` | 크기, 강조 |
| `TEXT_DIM` | `#8B95A5` | 보조 글자 |
| `ACCENT` | `#FFB454` | sweep 라벨, 선택, 작업 중 경고, 주 버튼 |
| `OK` | `#95E6CB` | 완료 메시지, 오래됨 |
| `DANGER` | `#FF6A5C` | 영구 삭제 |
| `TITLE` | `#5CCFE6` | 패널 제목, 단축키 |
| `CURSOR_BG` | `#1F1B12` | 커서 행 배경 |
| Kind 색 | `target #FF8F40` · `node_modules #95E6CB` · `.venv #5CCFE6` · `DerivedData #D2A6FF` · `.next #C9D1D9` | 종류 글자와 크기 막대 |

패널 테두리는 `BorderType::Rounded`, 제목은 테두리 위 왼쪽에 둔다.

## 11. JSON 출력 (`--json`)

TUI 없이 스캔만 하고 아래 형식으로 출력한다. 테스트와 디버깅에 쓴다.

```json
[
  {
    "path": "/Users/me/dev/gitglance/target",
    "kind": "target",
    "bytes": 19756849152,
    "project_modified": "2026-12-02T10:31:00Z",
    "status": "active",
    "rebuild": "cargo build",
    "top_children": [{"name": "debug", "bytes": 15998753587}]
  }
]
```

## 12. 범위 밖 (이번 버전에서 하지 않음)

- 자동 주기 실행, 백그라운드 데몬
- 원격 서버나 Docker 볼륨 정리
- `build/`, `dist/`, `.gradle`, `Pods` 등 추가 종류 (나중에 판정 규칙만 추가하면 되도록 구조를 열어둔다)
