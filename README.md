# sweep

여러 개발 프로젝트에 흩어진 빌드 산출물·의존성 폴더를 찾아 크기순으로 보여주고, 골라서 휴지통으로 보내거나 지우는 macOS용 터미널 앱입니다.

찾는 대상:

| 종류 | 폴더 | 조건 | 다시 만드는 명령 |
|---|---|---|---|
| `target` | `target/` | 부모에 `Cargo.toml`, 안에 `CACHEDIR.TAG` 또는 `.rustc_info.json` | `cargo build` |
| `node_modules` | `node_modules/` | 부모에 `package.json` | `npm install` / `pnpm install` / `yarn` |
| `.venv` | `.venv/`, `venv/`, `env/` | 안에 `pyvenv.cfg` | `pip install -r requirements.txt` / `uv sync` |
| `.next` | `.next/` | 부모에 `package.json` | `next build` |
| `DerivedData` | `~/Library/Developer/Xcode/DerivedData/*` | 위치 | Xcode가 다음 빌드 때 다시 만듦 |

## 설치

```bash
brew tap handpape/tap
brew trust handpape/tap      # 최근 Homebrew 는 외부 tap 을 신뢰해야 설치된다
brew install sweep
```

업데이트는 `brew update && brew upgrade sweep`, 삭제는 `brew uninstall sweep`.

소스에서 직접 설치하려면 Rust(stable)가 필요합니다.

```sh
cargo install --path .
```

## 사용법

```sh
sweep                      # 설정 파일의 roots, 없으면 ~/dev 를 스캔
sweep ~/dev ~/work         # 스캔할 폴더 지정
sweep --min-size 1GB       # 1GB보다 작은 항목은 숨김 (기본 10MB)
sweep --no-derived-data    # Xcode DerivedData 는 스캔하지 않음
sweep --dry-run            # 지우는 동작을 해도 실제로는 아무것도 바꾸지 않음
sweep ~/dev --json         # 화면 없이 스캔 결과를 JSON 으로 출력
```

화면을 띄우면 바로 스캔을 시작하고, 찾는 대로 목록에 크기순으로 추가합니다. 30일 넘게 손대지 않은 프로젝트의 산출물은 미리 선택해 둡니다.

### 단축키

| 키 | 동작 |
|---|---|
| `↑` `↓` / `k` `j` | 커서 이동 |
| `PgUp` `PgDn` / `g` `G` | 한 화면씩 / 처음·끝 |
| `Space` | 커서 행 선택 토글 |
| `a` | 오래된 항목 모두 선택 (현재 탭) |
| `x` | 선택 모두 해제 |
| `Tab` / `Shift+Tab`, `1`~`6` | 종류별 탭 이동 |
| `s` | 정렬: 크기 → 오래된 순 → 경로 |
| `Enter` | 상세 패널의 "안쪽 크기"로 포커스 (다시 누르면 목록으로) |
| `o` | Finder에서 보기 |
| `d` | 선택 항목 지우기 → 확인 창 |
| 확인 창 `t` / `Enter` | 휴지통으로 (Finder에서 되돌릴 수 있음) |
| 확인 창 `D` | 영구 삭제 |
| 확인 창 `n` / `Esc` | 취소 |
| `R` | 다시 스캔 |
| `?` | 도움말 (마지막 삭제 실패 사유 포함) |
| `q` / `Ctrl+C` | 종료 (삭제 중이면 끝난 뒤) |

가로 100칸보다 좁은 터미널에서는 오른쪽 상세 패널을 숨깁니다.

## 설정

`~/.config/sweep/config.toml` (없으면 기본값으로 동작하고, 앱이 파일을 만들지는 않습니다). CLI 인자가 설정보다 우선합니다.

```toml
roots = ["~/dev", "~/work"]          # 스캔할 폴더 (기본 ["~/dev"])
exclude = ["~/dev/keep-this-one"]    # 이 경로 아래는 스캔하지 않음
min_size = "10MB"                    # 이보다 작은 항목은 숨김 (KB/MB/GB/TB, 10진 단위)
active_days = 3                      # 이 기간 안에 작업한 프로젝트는 "작업 중" (삭제 시 경고)
stale_days = 30                      # 이 기간보다 오래된 프로젝트는 "오래됨" (미리 선택)
derived_data = true                  # Xcode DerivedData 스캔
```

## 안전장치

- 기본 동작은 휴지통 이동입니다. 영구 삭제는 확인 창의 `D`로만 실행합니다.
- 지우기 직전에 항목마다 다시 확인하고, 하나라도 어긋나면 그 항목은 지우지 않고 이유를 `?` 도움말에 남깁니다.
  - 이번 스캔에서 찾은 경로인지
  - 스캔 루트 안에 있는지 (실제 경로 기준)
  - 심볼릭 링크가 아닌지
  - 판정 규칙에 여전히 맞는지
- 심볼릭 링크는 따라가지 않습니다. `.git`, `.Trash`, `~/Library`(DerivedData 제외), `/System`은 탐색하지 않습니다.
- 크기는 실제 디스크 사용량(블록 기준)으로 계산하고, 하드링크는 한 번만 셉니다.

## 개발

```sh
cargo run -- ~/dev
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
```

실제 휴지통을 쓰는 테스트는 기본으로 건너뜁니다. 확인하려면 `cargo test -- --ignored trash_moves_folder`를 실행하세요 (임시 폴더 하나가 휴지통에 들어갑니다).

명세는 `docs/SPEC.md`, 구현 순서는 `docs/TASKS.md`에 있습니다.
