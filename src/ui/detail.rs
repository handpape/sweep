//! 오른쪽 상세 패널 (SPEC 6.4).

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Padding, Paragraph, Wrap};
use ratatui::Frame;
use unicode_width::UnicodeWidthStr;

use super::{age_long, bar, fit_back, split_path, status_color, table, theme};
use crate::app::{App, Focus};
use crate::model::Status;
use crate::scan::size::human;

const LABEL_W: usize = 12;
const PART_BAR_W: usize = 10;
const PART_SIZE_W: usize = 8;

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let focused = app.focus == Focus::Detail;
    let mut block = table::block("상세".into()).padding(Padding::horizontal(1));
    if focused {
        block = block.border_style(Style::new().fg(theme::ACCENT));
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(a) = app.current() else { return };

    let dim = Style::new().fg(theme::TEXT_DIM);
    let label = |s: &str| {
        let pad = LABEL_W.saturating_sub(s.width());
        Span::styled(format!("{s}{}", " ".repeat(pad)), dim)
    };
    let (dir, name) = split_path(&a.path, app.home.as_deref());

    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                human(a.bytes),
                Style::new()
                    .fg(theme::TEXT_BRIGHT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(a.kind.label(), Style::new().fg(theme::kind_color(a.kind))),
        ]),
        Line::default(),
        Line::from(vec![
            Span::styled(dir, dim),
            Span::styled(name, Style::new().fg(theme::TEXT)),
        ]),
        Line::default(),
        Line::from(vec![
            label("수정"),
            Span::styled(
                age_long(app.now, a.project_modified, a.status),
                Style::new().fg(status_color(a.status)),
            ),
        ]),
        Line::from(vec![
            label("다시 만들기"),
            Span::styled(a.rebuild.clone(), Style::new().fg(theme::OK)),
        ]),
    ];
    if a.status == Status::Active {
        lines.push(Line::default());
        lines.push(Line::styled(
            format!(
                "⚠ 최근 {}일 안에 작업한 프로젝트예요. 지우면 다음 빌드가 오래 걸려요.",
                app.active_days
            ),
            Style::new().fg(theme::ACCENT),
        ));
    }
    if !a.top_children.is_empty() {
        lines.push(Line::default());
        lines.push(Line::styled(
            if focused {
                "안쪽 크기 · o Finder에서 열기"
            } else {
                "안쪽 크기 · Enter로 고르기"
            },
            dim,
        ));
        let name_w = (inner.width as usize).saturating_sub(PART_BAR_W + PART_SIZE_W + 2);
        for (i, c) in a.top_children.iter().enumerate() {
            let (full, empty) = bar(c.bytes, a.bytes, PART_BAR_W);
            let name = fit_back(&c.name, name_w);
            let pad = name_w.saturating_sub(name.width());
            let mut row = Line::from(vec![
                Span::raw(format!("{name}{} ", " ".repeat(pad))),
                Span::styled(full, Style::new().fg(theme::ACCENT)),
                Span::styled(empty, Style::new().fg(theme::PANEL_BORDER)),
                Span::raw(format!(" {:>w$}", human(c.bytes), w = PART_SIZE_W)),
            ]);
            if app.focused_child() == Some(i) {
                row = row.style(Style::new().bg(theme::CURSOR_BG).fg(theme::TEXT_BRIGHT));
            }
            lines.push(row);
        }
    }

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}
