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
fn tiny_terminal_does_not_panic() {
    let mut app = demo_app();
    for (w, h) in [(1, 1), (20, 5), (99, 8), (100, 6)] {
        render(&mut app, w, h);
    }
}
