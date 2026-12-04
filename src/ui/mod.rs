//! 전체 레이아웃. `ui/`는 `App`을 읽어서 그리기만 하고 상태를 바꾸지 않는다.

pub mod detail;
pub mod footer;
pub mod header;
pub mod modal;
pub mod table;
pub mod tabs;
pub mod theme;

use std::path::Path;
use std::time::SystemTime;

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::widgets::Block;
use ratatui::Frame;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::App;
use crate::model::Status;

/// 이보다 좁으면 상세 패널을 숨긴다.
pub const DETAIL_MIN_WIDTH: u16 = 100;
/// 상세 패널 폭.
pub const DETAIL_WIDTH: u16 = 42;

/// 화면을 나눈 영역들.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Areas {
    pub header: Rect,
    pub tabs: Rect,
    pub list: Rect,
    pub detail: Option<Rect>,
    pub status: Rect,
    pub footer: Rect,
}

pub fn areas(area: Rect) -> Areas {
    let [header, tabs, body, status, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let (list, detail) = if area.width >= DETAIL_MIN_WIDTH {
        let [list, detail] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(DETAIL_WIDTH)])
                .spacing(1)
                .areas(body);
        (list, Some(detail))
    } else {
        (body, None)
    };
    Areas {
        header,
        tabs,
        list,
        detail,
        status,
        footer,
    }
}

/// 목록에 한 번에 보이는 행 수 (테두리와 열 제목 제외). 메인 루프가 `App::set_viewport`에 넘긴다.
pub fn list_rows(area: Rect) -> usize {
    table::body_height(areas(area).list) as usize
}

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::BG).fg(theme::TEXT)),
        area,
    );
    let a = areas(area);
    header::draw(frame, a.header, app);
    tabs::draw(frame, a.tabs, app);
    table::draw(frame, a.list, app);
    if let Some(d) = a.detail {
        detail::draw(frame, d, app);
    }
    footer::draw_status(frame, a.status, app);
    footer::draw_keys(frame, a.footer);
    if app.confirm_open {
        modal::draw(frame, area, app);
    }
    if app.help_open {
        modal::draw_help(frame, area, app);
    }
}

// ---- 공용 문자열 도우미 ----

/// 화면 폭 기준으로 앞을 `…`로 줄인다.
pub fn fit_front(s: &str, width: usize) -> String {
    if s.width() <= width {
        return s.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut kept: Vec<char> = Vec::new();
    let mut w = 1; // '…'
    for c in s.chars().rev() {
        let cw = c.width().unwrap_or(0);
        if w + cw > width {
            break;
        }
        w += cw;
        kept.push(c);
    }
    std::iter::once('…').chain(kept.into_iter().rev()).collect()
}

/// 화면 폭 기준으로 뒤를 `…`로 줄인다.
pub fn fit_back(s: &str, width: usize) -> String {
    if s.width() <= width {
        return s.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 1;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if w + cw > width {
            break;
        }
        w += cw;
        out.push(c);
    }
    out.push('…');
    out
}

/// `█`와 `░`로 된 막대. 값이 0보다 크면 최소 한 칸.
pub fn bar(value: u64, max: u64, width: usize) -> (String, String) {
    let filled = if max == 0 || value == 0 {
        0
    } else {
        (((value as f64 / max as f64) * width as f64).round() as usize).clamp(1, width)
    };
    ("█".repeat(filled), "░".repeat(width - filled))
}

/// 홈 폴더를 `~`로 줄이고 (앞부분, 마지막 이름)으로 나눈다. 앞부분은 `/`로 끝난다.
pub fn split_path(path: &Path, home: Option<&Path>) -> (String, String) {
    let shown = match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) => Path::new("~").join(rest),
        None => path.to_path_buf(),
    };
    let name = shown
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = shown
        .parent()
        .map(|p| format!("{}/", p.display()))
        .unwrap_or_default();
    (dir, name)
}

fn days_since(now: SystemTime, t: Option<SystemTime>) -> Option<u64> {
    let t = t?;
    Some(
        now.duration_since(t)
            .map(|d| d.as_secs() / 86_400)
            .unwrap_or(0),
    )
}

/// 목록의 작업 시각 (`2d ago`).
pub fn age_short(now: SystemTime, t: Option<SystemTime>) -> String {
    match days_since(now, t) {
        None => "-".into(),
        Some(0) => "today".into(),
        Some(d) => format!("{d}d ago"),
    }
}

/// 상세의 작업 시각 (`2일 전 · 작업 중`).
pub fn age_long(now: SystemTime, t: Option<SystemTime>, status: Status) -> String {
    let when = match days_since(now, t) {
        None => return "알 수 없음".into(),
        Some(0) => "오늘".to_string(),
        Some(d) => format!("{d}일 전"),
    };
    match status {
        Status::Active => format!("{when} · 작업 중"),
        Status::Stale => format!("{when} · 오래됨"),
        Status::Normal => when,
    }
}

pub fn status_color(status: Status) -> Color {
    match status {
        Status::Active => theme::ACCENT,
        Status::Stale => theme::OK,
        Status::Normal => theme::TEXT_DIM,
    }
}

/// `1,284`처럼 세 자리마다 쉼표.
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    #[test]
    fn fitting() {
        assert_eq!(fit_front("~/dev/abc/target", 100), "~/dev/abc/target");
        assert_eq!(fit_front("~/dev/abc/target", 8), "…/target");
        assert_eq!(fit_back("node_modules", 6), "node_…");
        assert_eq!(fit_back("한글폴더이름", 5), "한글…");
        assert_eq!(fit_front("abc", 0), "");
    }

    #[test]
    fn bars() {
        assert_eq!(bar(10, 10, 4), ("████".into(), "".into()));
        assert_eq!(bar(1, 1000, 4), ("█".into(), "░░░".into()));
        assert_eq!(bar(0, 1000, 4), ("".into(), "░░░░".into()));
        assert_eq!(bar(5, 10, 4), ("██".into(), "░░".into()));
    }

    #[test]
    fn paths() {
        let home = PathBuf::from("/Users/me");
        assert_eq!(
            split_path(Path::new("/Users/me/dev/a/target"), Some(&home)),
            ("~/dev/a/".into(), "target".into())
        );
        assert_eq!(
            split_path(Path::new("/opt/x/node_modules"), Some(&home)),
            ("/opt/x/".into(), "node_modules".into())
        );
    }

    #[test]
    fn ages() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86_400);
        let ago = |d: u64| Some(now - Duration::from_secs(d * 86_400));
        assert_eq!(age_short(now, ago(2)), "2d ago");
        assert_eq!(age_short(now, ago(0)), "today");
        assert_eq!(age_short(now, None), "-");
        assert_eq!(age_long(now, ago(2), Status::Active), "2일 전 · 작업 중");
        assert_eq!(age_long(now, ago(41), Status::Stale), "41일 전 · 오래됨");
        assert_eq!(age_long(now, ago(9), Status::Normal), "9일 전");
    }

    #[test]
    fn thousands_sep() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1284), "1,284");
        assert_eq!(thousands(1234567), "1,234,567");
    }
}
