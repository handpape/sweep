//! 확인 창 (SPEC 6.6)과 `?` 도움말 팝업. 화면 가운데에 `Clear` 위에 그린다.

use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Wrap};
use ratatui::Frame;

use super::{fit_front, split_path, theme};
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

/// 도움말에 보여줄 단축키 (SPEC 7장).
const HELP_KEYS: [(&str, &str); 16] = [
    ("↑ ↓ / k j", "커서 이동"),
    ("PgUp PgDn", "한 화면씩 이동"),
    ("g / G", "처음 / 끝"),
    ("Space", "커서 행 선택 토글"),
    ("a", "오래된 항목 모두 선택 (현재 탭)"),
    ("x", "선택 모두 해제"),
    ("Tab / Shift+Tab, 1~6", "탭 이동"),
    ("s", "정렬: 크기 → 오래된 순 → 경로"),
    ("Enter", "상세의 안쪽 크기로 / 목록으로"),
    ("o", "Finder에서 보기"),
    ("d", "선택 항목 지우기 (확인 창)"),
    ("  t / Enter", "휴지통으로 (되돌릴 수 있음)"),
    ("  D", "영구 삭제"),
    ("  n / Esc", "취소"),
    ("R", "다시 스캔"),
    ("q / Ctrl+C", "종료 (삭제 중이면 끝난 뒤)"),
];
const HELP_WIDTH: u16 = 76;
const KEY_COL: usize = 22;

pub fn draw_help(frame: &mut Frame, area: Rect, app: &App) {
    let width = HELP_WIDTH.min(area.width);
    let inner_w = width.saturating_sub(4) as usize;
    let key_style = Style::new().fg(theme::TITLE);

    let mut lines: Vec<Line> = HELP_KEYS
        .iter()
        .map(|(k, what)| {
            Line::from(vec![
                Span::styled(format!("{k:<KEY_COL$}"), key_style),
                Span::raw(*what),
            ])
        })
        .collect();

    if !app.last_failures.is_empty() {
        lines.push(Line::default());
        lines.push(Line::styled(
            format!("마지막 삭제에서 {}개 실패", app.last_failures.len()),
            Style::new().fg(theme::ACCENT).add_modifier(Modifier::BOLD),
        ));
        // 팝업이 화면을 넘지 않게 들어갈 만큼만 보여준다 (실패 한 개에 두 줄).
        let room = (area.height as usize).saturating_sub(lines.len() + 4) / 2;
        let shown = app.last_failures.len().min(room.max(1));
        for (path, reason) in app.last_failures.iter().take(shown) {
            let (dir, name) = split_path(path, app.home.as_deref());
            lines.push(Line::styled(
                fit_front(&format!("{dir}{name}"), inner_w),
                Style::new().fg(theme::TEXT),
            ));
            lines.push(Line::styled(
                format!("  {reason}"),
                Style::new().fg(theme::TEXT_DIM),
            ));
        }
        if shown < app.last_failures.len() {
            lines.push(Line::styled(
                format!("… 외 {}개", app.last_failures.len() - shown),
                Style::new().fg(theme::TEXT_DIM),
            ));
        }
    }

    let height = (lines.len() as u16 + 2).min(area.height);
    let popup = centered(area, width, height);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme::TITLE))
        .padding(Padding::horizontal(1))
        .style(Style::new().bg(theme::BG).fg(theme::TEXT))
        .title(Line::from(Span::styled(
            " 도움말 · 아무 키나 누르면 닫혀요 ",
            Style::new().fg(theme::TITLE).add_modifier(Modifier::BOLD),
        )));
    frame.render_widget(Clear, popup);
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}
