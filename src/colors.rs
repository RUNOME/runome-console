//! The colors programs can write with.

use alacritty_terminal::{
    term::color::Colors,
    vte::ansi::{Color as TermColor, NamedColor, Rgb},
};
use rtk::Color;
use serde::{Deserialize, Serialize};

/// How many colors have a name, half of which are the bright versions of the others.
pub const BASIC_COUNT: usize = 16;
const DIM_OPACITY: f32 = 0.6;
const FIRST_GRAY: usize = 232;
const COLOR_COUNT: usize = 256;

/// Everything about a terminal that can have its own color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Codes", into = "Codes")]
pub struct ColorSet {
    pub text: Color,
    pub background: Color,
    pub cursor: Color,
    /// The eight basic colors and their bright versions.
    pub basic: [Color; BASIC_COUNT],
}

/// Colors as they are written in the settings.
#[derive(Serialize, Deserialize)]
struct Codes {
    text: String,
    background: String,
    cursor: String,
    basic: Vec<String>,
}

impl From<ColorSet> for Codes {
    fn from(colors: ColorSet) -> Self {
        Self {
            text: colors.text.to_hex(),
            background: colors.background.to_hex(),
            cursor: colors.cursor.to_hex(),
            basic: colors.basic.map(Color::to_hex).to_vec(),
        }
    }
}

impl TryFrom<Codes> for ColorSet {
    type Error = String;

    fn try_from(codes: Codes) -> Result<Self, String> {
        let read = |code: &String| Color::from_hex(code).ok_or_else(|| format!("{code} is not a color like #B7410E"));
        let basic: Vec<Color> = codes.basic.iter().map(read).collect::<Result<_, _>>()?;
        Ok(Self {
            text: read(&codes.text)?,
            background: read(&codes.background)?,
            cursor: read(&codes.cursor)?,
            basic: basic
                .try_into()
                .map_err(|_| format!("there must be {BASIC_COUNT} basic colors"))?,
        })
    }
}

impl ColorSet {
    /// Returns one of the 256 colors every terminal has, the last of which are a cube and grays.
    fn numbered(&self, index: usize) -> Color {
        const CUBE_SIDE: usize = 6;
        const CUBE_START: usize = 55;
        const CUBE_STEP: usize = 40;
        const GRAY_START: usize = 8;
        const GRAY_STEP: usize = 10;
        if let Some(color) = self.basic.get(index) {
            return *color;
        }
        if index >= FIRST_GRAY {
            let gray = (GRAY_START + (index - FIRST_GRAY) * GRAY_STEP) as u8;
            return Color::from_channels(gray, gray, gray, u8::MAX);
        }
        let place = index - BASIC_COUNT;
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

    /// Returns a color by its number, where programs can have changed it.
    pub fn by_index(&self, index: usize, changed: &Colors) -> Color {
        if let Some(color) = changed[index] {
            return from_rgb(color);
        }
        let is_dim = |color: usize| (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&color);
        match index {
            _ if index < COLOR_COUNT => self.numbered(index),
            _ if index == NamedColor::Background as usize => self.background,
            _ if index == NamedColor::Cursor as usize => self.cursor,
            _ if index == NamedColor::DimForeground as usize => dimmed(self.text),
            _ if is_dim(index) => dimmed(self.numbered(index - NamedColor::DimBlack as usize)),
            _ => self.text,
        }
    }

    pub fn resolve(&self, color: TermColor, changed: &Colors) -> Color {
        match color {
            TermColor::Named(name) => self.by_index(name as usize, changed),
            TermColor::Indexed(index) => self.by_index(usize::from(index), changed),
            TermColor::Spec(color) => from_rgb(color),
        }
    }
}

/// Returns the bright version of a basic color, and other colors as they are.
pub fn brighter(color: TermColor) -> TermColor {
    const BRIGHT_STEP: u8 = 8;
    match color {
        TermColor::Named(name) => TermColor::Named(name.to_bright()),
        TermColor::Indexed(index) if index < BRIGHT_STEP => TermColor::Indexed(index + BRIGHT_STEP),
        _ => color,
    }
}

pub fn from_rgb(color: Rgb) -> Color {
    Color::from_channels(color.r, color.g, color.b, u8::MAX)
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
    use crate::schemes::SCHEMES;

    #[test]
    fn the_cube_and_the_grays_match_other_terminals() {
        let colors = SCHEMES[0].colors;
        assert_eq!(colors.numbered(16), Color::BLACK);
        assert_eq!(colors.numbered(231), Color::WHITE);
        assert_eq!(colors.numbered(208), Color::from_rgb(0xff_87_00));
        assert_eq!(colors.numbered(232), Color::from_rgb(0x08_08_08));
        assert_eq!(colors.numbered(255), Color::from_rgb(0xee_ee_ee));
    }

    #[test]
    fn names_stand_for_the_colors_of_the_set() {
        let colors = SCHEMES[1].colors;
        let color = |name| colors.resolve(TermColor::Named(name), &Colors::default());
        assert_eq!(color(NamedColor::Background), colors.background);
        assert_eq!(color(NamedColor::Foreground), colors.text);
        assert_eq!(color(NamedColor::Cursor), colors.cursor);
        assert_eq!(color(NamedColor::Red), colors.basic[1]);
        let bright = colors.resolve(brighter(TermColor::Indexed(1)), &Colors::default());
        assert_eq!(bright, colors.basic[9]);
    }
}
