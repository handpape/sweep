# sweep

여러 개발 프로젝트에 흩어진 빌드 산출물·의존성 폴더(`target/`, `node_modules/`, `.venv/`, Xcode `DerivedData`, `.next/`)를 찾아 크기순으로 보여주고, 골라서 휴지통으로 보내거나 지우는 macOS용 터미널 앱(TUI).

- 상세 명세: `docs/SPEC.md`
- 구현 순서와 완료 기준: `docs/TASKS.md`
- 디자인 시안: https://claude.ai/artifact/EanQaEWvh2CKzWNzNwS2sC (화면 배치, 색, 문구의 기준)

## 기술 스택

- Rust (edition 2021, stable)
- TUI: `ratatui` + `crossterm`
- 폴더 탐색: `jwalk` (병렬)
- 휴지통: `trash`
- CLI: `clap` (derive)
- 설정: `serde` + `toml`, 경로는 `dirs`
- 에러: `anyhow` (앱), `thiserror` (라이브러리 모듈)
- 테스트: `tempfile`, `insta` (UI 스냅샷)

crate 버전은 고정하지 말고 `cargo add <crate>`로 최신을 받는다. API가 문서와 다르면 해당 crate의 최신 docs.rs를 따른다.

## 명령어

```sh
cargo run -- ~/dev                 # TUI 실행
cargo run -- ~/dev --json          # TUI 없이 스캔 결과를 JSON으로 출력
cargo run -- ~/dev --dry-run       # 삭제 동작을 로그로만 남김
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
```

작업을 끝내기 전에 항상 `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`를 통과시킨다.

## 모듈 구조

```
src/
  main.rs          # clap 파싱, --json 모드 분기, TUI 시작
  config.rs        # ~/.config/sweep/config.toml 로드, 기본값
  model.rs         # Artifact, Kind, ScanEvent 등 공용 타입
  scan/
    mod.rs         # 스캔 스레드 시작, ScanEvent 채널로 결과 전송
    detect.rs      # 폴더가 어떤 Kind인지 판정하는 규칙 (순수 함수)
    size.rs        # 디스크 사용량 계산 (블록 기준, 하드링크 중복 제거)
    activity.rs    # 프로젝트 마지막 작업 시각 추정
  delete.rs        # 재검증 후 휴지통 이동 / 영구 삭제
  app.rs           # 앱 상태와 키 입력 처리 (렌더링 코드 없음)
  ui/
    mod.rs         # 전체 레이아웃
    theme.rs       # 색 상수
    header.rs tabs.rs table.rs detail.rs modal.rs footer.rs
```

- `app.rs`는 상태 변경만, `ui/`는 그리기만 한다. `ui/`에서 상태를 바꾸지 않는다.
- 스캔과 삭제는 백그라운드 스레드에서 돌리고 `std::sync::mpsc`로 메인 루프에 이벤트를 보낸다. 메인 루프는 약 100ms마다 이벤트를 비우고 다시 그린다. UI 스레드에서 파일 시스템을 오래 막는 작업을 하지 않는다.

## 안전 규칙 (반드시 지킬 것)

- 테스트와 예제에서 실제 홈 폴더를 스캔하거나 지우지 않는다. 항상 `tempfile::TempDir` 안에서 가짜 프로젝트를 만들어 테스트한다.
- 삭제 직전에 대상 경로를 다시 검사한다: 이번 스캔에서 찾은 경로인지, 스캔 루트 안에 있는지, 심볼릭 링크가 아닌지, 판정 규칙에 여전히 맞는지. 하나라도 어긋나면 지우지 않고 에러로 보고한다.
- 심볼릭 링크는 따라가지 않는다.
- 기본 삭제 동작은 휴지통 이동이다. 영구 삭제는 확인 창에서 별도 키(`D`)로만 실행한다.
- `--dry-run`이면 어떤 파일도 바꾸지 않는다.
