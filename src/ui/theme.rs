//! 시안의 색 (SPEC 10장). 트루컬러를 쓴다.

use ratatui::style::Color;

use crate::model::Kind;

pub const BG: Color = Color::Rgb(0x0B, 0x0E, 0x14);
pub const PANEL_BORDER: Color = Color::Rgb(0x2A, 0x31, 0x40);
pub const TEXT: Color = Color::Rgb(0xC9, 0xD1, 0xD9);
pub const TEXT_BRIGHT: Color = Color::Rgb(0xFF, 0xFF, 0xFF);
pub const TEXT_DIM: Color = Color::Rgb(0x8B, 0x95, 0xA5);
pub const ACCENT: Color = Color::Rgb(0xFF, 0xB4, 0x54);
pub const OK: Color = Color::Rgb(0x95, 0xE6, 0xCB);
pub const DANGER: Color = Color::Rgb(0xFF, 0x6A, 0x5C);
pub const TITLE: Color = Color::Rgb(0x5C, 0xCF, 0xE6);
pub const CURSOR_BG: Color = Color::Rgb(0x1F, 0x1B, 0x12);

/// 종류 글자와 크기 막대 색.
pub fn kind_color(kind: Kind) -> Color {
    match kind {
        Kind::Target => Color::Rgb(0xFF, 0x8F, 0x40),
        Kind::NodeModules => Color::Rgb(0x95, 0xE6, 0xCB),
        Kind::Venv => Color::Rgb(0x5C, 0xCF, 0xE6),
        Kind::DerivedData => Color::Rgb(0xD2, 0xA6, 0xFF),
        Kind::Next => Color::Rgb(0xC9, 0xD1, 0xD9),
    }
}
