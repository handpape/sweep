//! 120×40 화면 스냅샷. 실제 파일 시스템은 건드리지 않고 가짜 항목으로 그린다.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use ratatui::backend::TestBackend;
use ratatui::Terminal;

use sweep::app::{App, ScanInfo};
use sweep::model::{Artifact, Child, Kind, Status};
use sweep::ui;

const DAY: u64 = 86_400;
const GB: u64 = 1_000_000_000;
const MB: u64 = 1_000_000;

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(20_000 * DAY)
}

fn item(path: &str, kind: Kind, bytes: u64, age_days: u64, children: &[(&str, u64)]) -> Artifact {
    let status = match age_days {
        0..=3 => Status::Active,
        4..=30 => Status::Normal,
        _ => Status::Stale,
    };
    let rebuild = match kind {
        Kind::Target => "cargo build",
        Kind::NodeModules => "npm install",
        Kind::Venv => "pip install -r requirements.txt",
        Kind::DerivedData => "Xcode가 다음 빌드 때 자동 생성",
        Kind::Next => "next build",
    };
    Artifact {
        path: PathBuf::from(path),
        kind,
        bytes,
        top_children: children
            .iter()
            .map(|(n, b)| Child {
                name: n.to_string(),
                bytes: *b,
                path: (*n != "기타").then(|| PathBuf::from(path).join(n)),
            })
            .collect(),
        project_modified: Some(now() - Duration::from_secs(age_days * DAY)),
        status,
        rebuild: rebuild.into(),
    }
}

fn demo_app() -> App {
    let dd = "/Users/me/Library/Developer/Xcode/DerivedData";
    let mut app = App::new(now(), Some(PathBuf::from("/Users/me")), 3, 30, 10 * MB);
    app.scan = ScanInfo {
        roots: 2,
        dirs: 1284,
        elapsed: Some(Duration::from_millis(3100)),
        ..ScanInfo::default()
    };
    app.set_items(vec![
        item(
            "/Users/me/dev/gitglance/target",
            Kind::Target,
            18_400 * MB,
            2,
            &[
                ("debug", 14_900 * MB),
                ("release", 3_100 * MB),
                ("기타", 400 * MB),
            ],
        ),
        item(
            "/Users/me/dev/virtual-tryon/.venv",
            Kind::Venv,
            11_200 * MB,
            41,
            &[
                ("torch", 6_800 * MB),
                ("xformers", 1_900 * MB),
                ("기타", 2_500 * MB),
            ],
        ),
        item(
            &format!("{dd}/DailyChinese-ab12"),
            Kind::DerivedData,
            7_900 * MB,
            9,
            &[
                ("Build", 5_600 * MB),
                ("Index.noindex", 2_100 * MB),
                ("기타", 200 * MB),
            ],
        ),
        item(
            "/Users/me/dev/keybar/target",
            Kind::Target,
            6_700 * MB,
            12,
            &[],
        ),
        item(
            "/Users/me/dev/team-tasks/node_modules",
            Kind::NodeModules,
            1_600 * MB,
            19,
            &[],
        ),
        item(
            "/Users/me/dev/idea-inbox/web/node_modules",
            Kind::NodeModules,
            600 * MB,
            48,
            &[],
        ),
        item(
            "/Users/me/dev/team-tasks/.next",
            Kind::Next,
            400 * MB,
            19,
            &[],
        ),
        item(
            "/Users/me/dev/tiny/node_modules",
            Kind::NodeModules,
            MB,
            1,
            &[],
        ),
    ]);
    app.selected
        .insert(PathBuf::from("/Users/me/dev/virtual-tryon/.venv"));
    app.selected
        .insert(PathBuf::from("/Users/me/dev/idea-inbox/web/node_modules"));
    app.freed = GB / 2;
    app
}

fn render(app: &mut App, w: u16, h: u16) -> Terminal<TestBackend> {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    app.set_viewport(ui::list_rows(ratatui::layout::Rect::new(0, 0, w, h)));
    app.set_detail_visible(w >= ui::DETAIL_MIN_WIDTH);
    terminal.draw(|f| ui::draw(f, app)).unwrap();
    terminal
}

#[test]
fn main_screen_120x40() {
    let mut app = demo_app();
    let terminal = render(&mut app, 120, 40);
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn narrow_screen_hides_detail() {
    let mut app = demo_app();
    let terminal = render(&mut app, 90, 20);
    let text = terminal.backend().to_string();
    assert!(!text.contains("상세"));
    assert!(text.contains("크기순 · 7개"));
}

#[test]
fn cursor_row_follows_keys() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = demo_app();
    render(&mut app, 120, 40);
    app.handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
    let terminal = render(&mut app, 120, 40);
    let text = terminal.backend().to_string();
    // 상세 패널이 두 번째 항목을 보여준다.
    assert!(text.contains("41일 전 · 오래됨"), "{text}");
}

#[test]
fn scanning_header_shows_spinner_and_counts() {
    let mut app = demo_app();
    app.scan.elapsed = None;
    app.scan.errors = 3;
    let terminal = render(&mut app, 120, 40);
    let text = terminal.backend().to_string();
    assert!(
        text.contains("⠋ scanning… 1,284 dirs · 7개 찾음 · ⚠ 3개 못 읽음"),
        "{text}"
    );
}

#[test]
fn tab_and_sort_change_title() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = demo_app();
    app.handle_key(KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
    let text = render(&mut app, 120, 40).backend().to_string();
    assert!(text.contains("오래된 순 · 2개"), "{text}");
    assert!(!text.contains("gitglance"), "{text}");
}

#[test]
fn detail_focus_highlights_and_hints() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = demo_app();
    render(&mut app, 120, 40);
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let terminal = render(&mut app, 120, 40);
    let text = terminal.backend().to_string();
    assert!(text.contains("안쪽 크기 · o Finder에서 열기"), "{text}");
    assert!(text.contains("Enter/Esc 목록으로"), "{text}");
    // 두 번째 하위 폴더(release) 줄에 커서 배경이 칠해진다.
    let buf = terminal.backend().buffer();
    let row = (0..40)
        .find(|&y| {
            (0..120)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
                .contains("release")
        })
        .unwrap();
    assert_eq!(buf[(100, row)].bg, sweep::ui::theme::CURSOR_BG);
}

#[test]
fn resizing_keeps_layout_sane() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = demo_app();
    render(&mut app, 120, 40);
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    // 넓게 → 좁게 → 다시 넓게. 좁아지면 상세가 사라지고 포커스는 목록으로.
    for (w, h) in [
        (200, 60),
        (100, 30),
        (99, 30),
        (60, 12),
        (140, 45),
        (120, 40),
    ] {
        let terminal = render(&mut app, w, h);
        let text = terminal.backend().to_string();
        assert_eq!(text.contains("상세"), w >= 100, "{w}x{h}\n{text}");
        assert!(text.contains("크기순"), "{w}x{h}\n{text}");
        if w < 100 {
            assert_eq!(app.focus, sweep::app::Focus::List);
        }
    }
}

#[test]
fn confirm_dialog_120x40() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = demo_app();
    // 작업 중 항목도 하나 선택해서 경고 문구가 보이게 한다.
    app.selected
        .insert(PathBuf::from("/Users/me/dev/gitglance/target"));
    app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
    assert!(app.confirm_open);
    let terminal = render(&mut app, 120, 40);
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn deleting_status_line() {
    let mut app = demo_app();
    app.deleting = Some(sweep::app::DeleteProgress {
        index: 1,
        total: 4,
        path: PathBuf::from("/Users/me/dev/keybar/target"),
    });
    let text = render(&mut app, 120, 40).backend().to_string();
    assert!(
        text.contains("deleting 2/4 · ~/dev/keybar/target"),
        "{text}"
    );
}

#[test]
fn help_popup_with_failures_120x40() {
    let mut app = demo_app();
    app.last_failures = vec![
        (
            PathBuf::from("/Users/me/dev/keybar/target"),
            "더 이상 target 판정 규칙에 맞지 않아요".into(),
        ),
        (
            PathBuf::from("/Users/me/dev/team-tasks/.next"),
            "심볼릭 링크예요".into(),
        ),
    ];
    app.help_open = true;
    let terminal = render(&mut app, 120, 40);
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn empty_state_message() {
    let mut app = App::new(now(), None, 3, 30, 10 * MB);
    app.scan.elapsed = Some(Duration::from_secs(1));
    // min_size보다 작은 항목만 있으면 빈 상태다.
    app.set_items(vec![item(
        "/x/tiny/node_modules",
        Kind::NodeModules,
        MB,
        40,
        &[],
    )]);
    let text = render(&mut app, 120, 40).backend().to_string();
    assert!(text.contains("깨끗해요. 지울 게 없어요."), "{text}");
    assert!(text.contains("크기순 · 0개"), "{text}");
}

#[test]
fn tiny_terminal_does_not_panic() {
    let mut app = demo_app();
    for (w, h) in [(1, 1), (20, 5), (99, 8), (100, 6)] {
        render(&mut app, w, h);
    }
    app.confirm_open = true;
    for (w, h) in [(1, 1), (20, 5), (40, 4), (99, 8)] {
        render(&mut app, w, h);
    }
    app.confirm_open = false;
    app.help_open = true;
    app.last_failures = vec![(PathBuf::from("/a/b"), "x".into()); 30];
    for (w, h) in [(1, 1), (20, 5), (40, 4), (99, 8), (120, 40)] {
        render(&mut app, w, h);
    }
}
