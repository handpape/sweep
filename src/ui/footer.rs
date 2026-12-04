//! 상태줄 (SPEC 6.5)과 하단 단축키 줄 (SPEC 6.7).

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::theme;
use crate::app::{App, Focus};
use crate::scan::size::human;

pub fn draw_status(frame: &mut Frame, area: Rect, app: &App) {
    let left = match &app.message {
        Some(m) => Span::styled(
            m.text.clone(),
            Style::new().fg(if m.warn { theme::ACCENT } else { theme::OK }),
        ),
        None if app.focus == Focus::Detail => Span::styled(
            "↑↓ 하위 폴더 고르기 · o Finder에서 열기 · Enter/Esc 목록으로",
            Style::new().fg(theme::TEXT_DIM),
        ),
        None => Span::styled(
            format!(
                "Space로 선택 · {}일 넘게 안 건드린 폴더는 미리 골라뒀어요",
                app.stale_days
            ),
            Style::new().fg(theme::TEXT_DIM),
        ),
    };

    let (count, bytes) = app
        .selected_items()
        .fold((0usize, 0u64), |(n, b), a| (n + 1, b + a.bytes));
    let delete = if count > 0 {
        Style::new()
            .bg(theme::ACCENT)
            .fg(theme::BG)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().bg(theme::PANEL_BORDER).fg(theme::TEXT_DIM)
    };
    let right = Line::from(vec![
        Span::styled("선택 ", Style::new().fg(theme::TEXT_DIM)),
        Span::styled(
            format!("{count}개 · {}", human(bytes)),
            Style::new()
                .fg(theme::TEXT_BRIGHT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(" [d] 지우기 ", delete),
        Span::raw(" "),
    ]);

    let [l, r] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(right.width() as u16),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(Line::from(vec![Span::raw(" "), left])), l);
    frame.render_widget(Paragraph::new(right), r);
}

/// (키, 설명). `d`만 강조색.
const KEYS: [(&str, &str); 9] = [
    ("↑↓", "이동"),
    ("Space", "선택"),
    ("a", "오래된 것 선택"),
    ("Enter", "하위 폴더"),
    ("s", "정렬"),
    ("o", "Finder에서 열기"),
    ("d", "지우기"),
    ("R", "다시 스캔"),
    ("q", "종료"),
];

pub fn draw_keys(frame: &mut Frame, area: Rect) {
    let mut spans = vec![Span::raw(" ")];
    for (i, (key, what)) in KEYS.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        let color = if *key == "d" {
            theme::ACCENT
        } else {
            theme::TITLE
        };
        spans.push(Span::styled(*key, Style::new().fg(color)));
        spans.push(Span::styled(
            format!(" {what}"),
            Style::new().fg(theme::TEXT_DIM),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}
