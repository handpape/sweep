//! 종류별 탭 한 줄 (SPEC 6.2). 4단계에서는 표시만 한다.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::theme;
use crate::app::App;
use crate::model::Kind;
use crate::scan::size::human;

/// 탭 순서: `All` 다음 종류들.
pub fn tab_list() -> Vec<Option<Kind>> {
    std::iter::once(None).chain(Kind::ALL.map(Some)).collect()
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let mut spans = Vec::new();
    for tab in tab_list() {
        let label = tab.map_or("All", Kind::label);
        let text = format!(" {label} {} ", human(app.total(tab)));
        let style = if tab == app.tab {
            Style::new().bg(theme::ACCENT).fg(theme::BG)
        } else {
            Style::new().fg(theme::TEXT_DIM)
        };
        spans.push(Span::styled(text, style));
        spans.push(Span::raw(" "));
    }

    let key = Style::new().fg(theme::TITLE);
    let right = Line::from(vec![
        Span::styled("[a]", key),
        Span::styled(" 30일 넘은 것 선택  ", Style::new().fg(theme::TEXT)),
        Span::styled("[x]", key),
        Span::styled(" 해제 ", Style::new().fg(theme::TEXT_DIM)),
    ]);
    let tabs = Line::from(spans);
    // 좁으면 오른쪽 안내를 빼고 탭을 모두 보여준다 (같은 키가 하단 줄에도 있다).
    if tabs.width() + right.width() > area.width as usize {
        frame.render_widget(Paragraph::new(tabs), area);
        return;
    }
    let [l, r] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(right.width() as u16),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(tabs), l);
    frame.render_widget(Paragraph::new(right), r);
}
