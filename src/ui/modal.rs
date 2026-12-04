//! 확인 창 (SPEC 6.6). 화면 가운데에 `Clear` 위에 그린다.

use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Wrap};
use ratatui::Frame;

use super::theme;
use crate::app::App;
use crate::scan::size::human;

const WIDTH: u16 = 64;

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let (count, bytes, active) = app.selection_summary();

    let mut lines = vec![Line::raw("휴지통으로 옮기면 Finder에서 되돌릴 수 있어요.")];
    if active > 0 {
        lines.push(Line::styled(
            format!(
                "⚠ 이 중 {active}개는 최근 {}일 안에 작업한 프로젝트예요.",
                app.active_days
            ),
            Style::new().fg(theme::ACCENT),
        ));
    }
    if app.dry_run {
        lines.push(Line::styled(
            "(dry-run) 실제로는 아무것도 지우지 않아요.",
            Style::new().fg(theme::TEXT_DIM),
        ));
    }
    lines.push(Line::default());
    lines.push(
        Line::from(vec![
            Span::styled(" [n] 취소 ", Style::new().fg(theme::TEXT)),
            Span::raw("  "),
            Span::styled(" [D] 영구 삭제 ", Style::new().fg(theme::DANGER)),
            Span::raw("  "),
            Span::styled(
                " [t] 휴지통으로 ",
                Style::new()
                    .bg(theme::ACCENT)
                    .fg(theme::BG)
                    .add_modifier(Modifier::BOLD),
            ),
        ])
        .right_aligned(),
    );

    let width = WIDTH.min(area.width);
    let inner_width = width.saturating_sub(4).max(1) as usize;
    // 줄바꿈될 문구를 대충 세어 높이를 잡는다.
    let body: u16 = lines
        .iter()
        .map(|l| (l.width().max(1).div_ceil(inner_width)) as u16)
        .sum();
    let height = (body + 2).min(area.height);
    let popup = centered(area, width, height);

    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme::ACCENT))
        .padding(Padding::horizontal(1))
        .style(Style::new().bg(theme::BG).fg(theme::TEXT))
        .title(Line::from(Span::styled(
            format!(" {count}개 · {} 지울까요? ", human(bytes)),
            Style::new().fg(theme::ACCENT).add_modifier(Modifier::BOLD),
        )));
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block),
        popup,
    );
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let [row] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(area);
    let [cell] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(row);
    cell
}
