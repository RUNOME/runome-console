//! The colors programs can write with.

use alacritty_terminal::{
    term::color::Colors,
    vte::ansi::{Color as TermColor, NamedColor, Rgb},
};
use rlibadwaita::ColorScheme;
use rtk::Color;

/// The eight basic colors and their bright versions.
const BASIC: [u32; 16] = [
    0x24_1f_31, 0xc0_1c_28, 0x2e_c2_7e, 0xf5_c2_11, 0x1e_78_e4, 0x98_41_bb, 0x0a_b9_dc, 0xc0_bf_bc, 0x5e_5c_65,
    0xed_33_3b, 0x57_e3_89, 0xf8_e4_5c, 0x51_a1_ff, 0xc0_61_cb, 0x4f_d2_fd, 0xf6_f5_f4,
];
const DARK: Color = Color::from_rgb(0x1d_1d_20);
const DIM_OPACITY: f32 = 0.6;
const FIRST_CUBE_COLOR: usize = 16;
const FIRST_GRAY: usize = 232;
const COLOR_COUNT: usize = 256;

pub fn background(scheme: ColorScheme) -> Color {
    match scheme {
        ColorScheme::Light => Color::WHITE,
        ColorScheme::Dark => DARK,
    }
}

pub fn foreground(scheme: ColorScheme) -> Color {
    match scheme {
        ColorScheme::Light => DARK,
        ColorScheme::Dark => Color::WHITE,
    }
}

/// Returns one of the 256 colors every terminal has, the last of which are a cube and grays.
fn numbered(index: usize) -> Color {
    const CUBE_SIDE: usize = 6;
    const CUBE_START: usize = 55;
    const CUBE_STEP: usize = 40;
    const GRAY_START: usize = 8;
    const GRAY_STEP: usize = 10;
    if let Some(color) = BASIC.get(index) {
        return Color::from_rgb(*color);
    }
    if index >= FIRST_GRAY {
        let gray = (GRAY_START + (index - FIRST_GRAY) * GRAY_STEP) as u8;
        return Color::from_channels(gray, gray, gray, u8::MAX);
    }
    let place = index - FIRST_CUBE_COLOR;
    let channel = |step: usize| {
        if step == 0 {
            0
        } else {
            (CUBE_START + step * CUBE_STEP) as u8
        }
    };
    Color::from_channels(
        channel(place / (CUBE_SIDE * CUBE_SIDE)),
        channel(place / CUBE_SIDE % CUBE_SIDE),
        channel(place % CUBE_SIDE),
        u8::MAX,
    )
}

fn from_rgb(color: Rgb) -> Color {
    Color::from_channels(color.r, color.g, color.b, u8::MAX)
}

/// Returns a color by its number, where programs can have changed it.
pub fn by_index(index: usize, changed: &Colors, scheme: ColorScheme) -> Color {
    if let Some(color) = changed[index] {
        return from_rgb(color);
    }
    let is_dim = |color: usize| (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&color);
    match index {
        _ if index < COLOR_COUNT => numbered(index),
        _ if index == NamedColor::Background as usize => background(scheme),
        _ if index == NamedColor::DimForeground as usize => foreground(scheme).with_opacity(DIM_OPACITY),
        _ if is_dim(index) => numbered(index - NamedColor::DimBlack as usize).with_opacity(DIM_OPACITY),
        _ => foreground(scheme),
    }
}

pub fn resolve(color: TermColor, changed: &Colors, scheme: ColorScheme) -> Color {
    match color {
        TermColor::Named(name) => by_index(name as usize, changed, scheme),
        TermColor::Indexed(index) => by_index(usize::from(index), changed, scheme),
        TermColor::Spec(color) => from_rgb(color),
    }
}

pub fn dimmed(color: Color) -> Color {
    color.with_opacity(DIM_OPACITY)
}

pub fn to_rgb(color: Color) -> Rgb {
    Rgb {
        r: color.red,
        g: color.green,
        b: color.blue,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cube_and_the_grays_match_other_terminals() {
        assert_eq!(numbered(16), Color::BLACK);
        assert_eq!(numbered(231), Color::WHITE);
        assert_eq!(numbered(208), Color::from_rgb(0xff_87_00));
        assert_eq!(numbered(232), Color::from_rgb(0x08_08_08));
        assert_eq!(numbered(255), Color::from_rgb(0xee_ee_ee));
    }

    #[test]
    fn text_and_background_follow_the_style() {
        let color = |name, scheme| resolve(TermColor::Named(name), &Colors::default(), scheme);
        assert_eq!(color(NamedColor::Background, ColorScheme::Light), Color::WHITE);
        assert_eq!(color(NamedColor::Foreground, ColorScheme::Dark), Color::WHITE);
        assert_eq!(color(NamedColor::Cursor, ColorScheme::Light), DARK);
    }
}
