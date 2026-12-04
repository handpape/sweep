//! 왼쪽 목록 (SPEC 6.3).

use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Cell, Padding, Paragraph, Row, Table};
use ratatui::Frame;

use super::{age_short, bar, fit_back, fit_front, split_path, status_color, theme};
use crate::app::App;
use crate::scan::size::human;

const CHECK_W: u16 = 3;
const BAR_W: u16 = 14;
const SIZE_W: u16 = 8;
const KIND_W: u16 = 12;
const AGE_W: u16 = 8;
const SPACING: u16 = 1;
/// 체크박스 글자가 꺼져 있을 때 색.
const UNCHECKED: Color = Color::Rgb(0x4D, 0x55, 0x66);

pub fn block(title: String) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme::PANEL_BORDER))
        .title(Line::from(Span::styled(
            format!(" {title} "),
            Style::new().fg(theme::TITLE).add_modifier(Modifier::BOLD),
        )))
}

/// 목록 패널 안에서 행이 들어갈 높이 (테두리 2줄, 열 제목 1줄 제외).
pub fn body_height(area: Rect) -> u16 {
    area.height.saturating_sub(3)
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let visible = app.visible();
    let block = block(format!("{} · {}개", app.sort.label(), visible.len()))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if visible.is_empty() {
        let text = if app.scan.elapsed.is_some() {
            "깨끗해요. 지울 게 없어요."
        } else {
            "찾는 중…"
        };
        frame.render_widget(
            Paragraph::new(Span::styled(text, Style::new().fg(theme::OK))),
            inner,
        );
        return;
    }

    let fixed = CHECK_W + BAR_W + SIZE_W + KIND_W + AGE_W + SPACING * 5;
    let path_w = inner.width.saturating_sub(fixed) as usize;
    let max = visible
        .iter()
        .map(|&i| app.items[i].bytes)
        .max()
        .unwrap_or(0);
    let dim = Style::new().fg(theme::TEXT_DIM);

    let rows = visible
        .iter()
        .enumerate()
        .skip(app.offset)
        .take(app.viewport)
        .map(|(row, &i)| {
            let a = &app.items[i];
            let checked = app.selected.contains(&a.path);
            let kind_color = theme::kind_color(a.kind);
            let (full, empty) = bar(a.bytes, max, BAR_W as usize);
            let (dir, name) = split_path(&a.path, app.home.as_deref());
            let name = fit_back(&name, path_w);
            let dir = fit_front(&dir, path_w.saturating_sub(name.chars().count()));

            let cells = vec![
                Cell::from(Span::styled(
                    if checked { "[x]" } else { "[ ]" },
                    Style::new().fg(if checked { theme::ACCENT } else { UNCHECKED }),
                )),
                Cell::from(Line::from(vec![
                    Span::styled(full, Style::new().fg(kind_color)),
                    Span::styled(empty, Style::new().fg(theme::PANEL_BORDER)),
                ])),
                Cell::from(
                    Line::from(Span::styled(
                        human(a.bytes),
                        Style::new().fg(theme::TEXT_BRIGHT),
                    ))
                    .right_aligned(),
                ),
                Cell::from(Span::styled(a.kind.label(), Style::new().fg(kind_color))),
                Cell::from(Line::from(vec![
                    Span::styled(dir, dim),
                    Span::styled(name, Style::new().fg(theme::TEXT_BRIGHT)),
                ])),
                Cell::from(Span::styled(
                    age_short(app.now, a.project_modified),
                    Style::new().fg(status_color(a.status)),
                )),
            ];
            let mut r = Row::new(cells);
            if row == app.cursor {
                r = r.style(Style::new().bg(theme::CURSOR_BG));
            }
            r
        });

    let header = Row::new(["", "SIZE", "", "KIND", "PATH", "MODIFIED"])
        .style(dim.add_modifier(Modifier::BOLD));
    let widths = [
        Constraint::Length(CHECK_W),
        Constraint::Length(BAR_W),
        Constraint::Length(SIZE_W),
        Constraint::Length(KIND_W),
        Constraint::Fill(1),
        Constraint::Length(AGE_W),
    ];
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(SPACING);
    frame.render_widget(table, inner);
}
