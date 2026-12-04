//! 헤더 한 줄: `sweep` 라벨, 스캔 상태, 남은 합계와 이번 세션에서 확보한 합계 (SPEC 6.1).

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::{theme, thousands};
use crate::app::App;
use crate::scan::size::human;

/// 100ms마다 한 칸씩 돈다.
const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let mut left = vec![
        Span::styled(
            " sweep ",
            Style::new()
                .bg(theme::ACCENT)
                .fg(theme::BG)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
    ];
    let dim = Style::new().fg(theme::TEXT_DIM);
    match app.scan.elapsed {
        Some(elapsed) => {
            left.push(Span::styled("✓ scan done", Style::new().fg(theme::OK)));
            left.push(Span::styled(
                format!(
                    " · {} roots · {} dirs · {:.1}s",
                    app.scan.roots,
                    thousands(app.scan.dirs),
                    elapsed.as_secs_f64()
                ),
                dim,
            ));
        }
        None => {
            let spin = SPINNER[(app.tick % SPINNER.len() as u64) as usize];
            left.push(Span::styled(
                format!("{spin} scanning… "),
                Style::new().fg(theme::ACCENT),
            ));
            left.push(Span::styled(
                format!(
                    "{} dirs · {}개 찾음",
                    thousands(app.scan.dirs),
                    app.items.len()
                ),
                dim,
            ));
        }
    }
    if app.scan.errors > 0 {
        left.push(Span::styled(
            format!(" · ⚠ {}개 못 읽음", thousands(app.scan.errors as u64)),
            Style::new().fg(theme::ACCENT),
        ));
    }

    let bold = Modifier::BOLD;
    let right = Line::from(vec![
        Span::styled("reclaimable ", dim),
        Span::styled(
            human(app.total(None)),
            Style::new().fg(theme::ACCENT).add_modifier(bold),
        ),
        Span::styled(" · freed this session ", dim),
        Span::styled(
            human(app.freed),
            Style::new().fg(theme::OK).add_modifier(bold),
        ),
        Span::raw(" "),
    ]);

    let [l, r] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(right.width() as u16),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(Line::from(left)), l);
    frame.render_widget(Paragraph::new(right), r);
}
