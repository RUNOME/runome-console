//! Turns keys into what programs in a terminal expect.

use std::path::PathBuf;

use alacritty_terminal::term::TermMode;
use rtk::window::{KeyPress, Keysym, Modifiers};

const ESCAPE: char = '\u{1b}';

/// How a key without text is written, as terminals have done since the VT220.
enum Code {
    /// Ends with a letter, such as the arrow keys.
    Letter(char),
    /// Ends with a number and a tilde, such as Page Up.
    Number(u32),
}

fn special_code(key: Keysym) -> Option<Code> {
    Some(match key {
        Keysym::Up | Keysym::KP_Up => Code::Letter('A'),
        Keysym::Down | Keysym::KP_Down => Code::Letter('B'),
        Keysym::Right | Keysym::KP_Right => Code::Letter('C'),
        Keysym::Left | Keysym::KP_Left => Code::Letter('D'),
        Keysym::End | Keysym::KP_End => Code::Letter('F'),
        Keysym::Home | Keysym::KP_Home => Code::Letter('H'),
        Keysym::F1 => Code::Letter('P'),
        Keysym::F2 => Code::Letter('Q'),
        Keysym::F3 => Code::Letter('R'),
        Keysym::F4 => Code::Letter('S'),
        Keysym::Insert | Keysym::KP_Insert => Code::Number(2),
        Keysym::Delete | Keysym::KP_Delete => Code::Number(3),
        Keysym::Page_Up | Keysym::KP_Page_Up => Code::Number(5),
        Keysym::Page_Down | Keysym::KP_Page_Down => Code::Number(6),
        Keysym::F5 => Code::Number(15),
        Keysym::F6 => Code::Number(17),
        Keysym::F7 => Code::Number(18),
        Keysym::F8 => Code::Number(19),
        Keysym::F9 => Code::Number(20),
        Keysym::F10 => Code::Number(21),
        Keysym::F11 => Code::Number(23),
        Keysym::F12 => Code::Number(24),
        _ => return None,
    })
}

/// Returns the number that stands for the held modifiers, where 1 means none.
fn modifier_number(modifiers: Modifiers) -> u32 {
    const SHIFT: u32 = 1;
    const ALT: u32 = 2;
    const CTRL: u32 = 4;
    let add = |is_held: bool, value: u32| if is_held { value } else { 0 };
    1 + add(modifiers.is_shift, SHIFT) + add(modifiers.is_alt, ALT) + add(modifiers.is_ctrl, CTRL)
}

/// Returns what a program reads when a key is pressed, or nothing for keys like Shift.
pub fn key_text(press: &KeyPress, mode: TermMode) -> Option<String> {
    let modifiers = press.modifiers;
    if let Some(code) = special_code(press.key) {
        let number = modifier_number(modifiers);
        let is_function_key = [Keysym::F1, Keysym::F2, Keysym::F3, Keysym::F4].contains(&press.key);
        return Some(match code {
            Code::Letter(letter) if number > 1 => format!("{ESCAPE}[1;{number}{letter}"),
            Code::Letter(letter) if is_function_key || mode.contains(TermMode::APP_CURSOR) => {
                format!("{ESCAPE}O{letter}")
            }
            Code::Letter(letter) => format!("{ESCAPE}[{letter}"),
            Code::Number(key) if number > 1 => format!("{ESCAPE}[{key};{number}~"),
            Code::Number(key) => format!("{ESCAPE}[{key}~"),
        });
    }
    let text = match press.key {
        Keysym::BackSpace if modifiers.is_ctrl => "\u{8}",
        Keysym::BackSpace => "\u{7f}",
        Keysym::ISO_Left_Tab => return Some(format!("{ESCAPE}[Z")),
        Keysym::Return | Keysym::KP_Enter => "\r",
        _ => press.text.as_deref().filter(|text| !text.is_empty())?,
    };
    if modifiers.is_alt {
        return Some(format!("{ESCAPE}{text}"));
    }
    Some(text.to_owned())
}

/// Returns paths the way a shell reads them as one word each, with a space after every one.
pub fn quoted_paths(files: &[PathBuf]) -> String {
    let quoted = |file: &PathBuf| format!("'{}' ", file.to_string_lossy().replace('\'', "'\\''"));
    files.iter().map(quoted).collect()
}

/// Returns pasted text in a form that cannot press keys on its own.
pub fn pasted_text(text: &str, mode: TermMode) -> String {
    let is_marked = mode.contains(TermMode::BRACKETED_PASTE);
    let is_harmless = |letter: &char| !letter.is_control() || ['\n', '\t'].contains(letter);
    let text: String = text.replace("\r\n", "\n").chars().filter(is_harmless).collect();
    if is_marked {
        format!("{ESCAPE}[200~{text}{ESCAPE}[201~")
    } else {
        text.replace('\n', "\r")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(key: Keysym, written: &str, modifiers: Modifiers, mode: TermMode) -> Option<String> {
        let text = (!written.is_empty()).then(|| written.to_owned());
        key_text(&KeyPress { key, text, modifiers }, mode)
    }

    #[test]
    fn arrow_keys_follow_the_mode_and_the_modifiers() {
        let up = |modifiers, mode| text(Keysym::Up, "", modifiers, mode);
        assert_eq!(up(Modifiers::NONE, TermMode::NONE).as_deref(), Some("\u{1b}[A"));
        assert_eq!(up(Modifiers::NONE, TermMode::APP_CURSOR).as_deref(), Some("\u{1b}OA"));
        assert_eq!(
            up(Modifiers::CTRL, TermMode::APP_CURSOR).as_deref(),
            Some("\u{1b}[1;5A")
        );
    }

    #[test]
    fn other_special_keys_have_numbers() {
        let plain = |key| text(key, "", Modifiers::NONE, TermMode::NONE);
        assert_eq!(plain(Keysym::Delete).as_deref(), Some("\u{1b}[3~"));
        assert_eq!(plain(Keysym::F1).as_deref(), Some("\u{1b}OP"));
        assert_eq!(plain(Keysym::F5).as_deref(), Some("\u{1b}[15~"));
        assert_eq!(plain(Keysym::Shift_L), None);
    }

    #[test]
    fn alt_puts_an_escape_before_the_text() {
        assert_eq!(
            text(Keysym::b, "b", Modifiers::ALT, TermMode::NONE).as_deref(),
            Some("\u{1b}b")
        );
        assert_eq!(
            text(Keysym::BackSpace, "\u{8}", Modifiers::NONE, TermMode::NONE).as_deref(),
            Some("\u{7f}")
        );
        assert_eq!(
            text(Keysym::c, "\u{3}", Modifiers::CTRL, TermMode::NONE).as_deref(),
            Some("\u{3}")
        );
    }

    #[test]
    fn a_path_cannot_run_anything_in_a_shell() {
        let files = ["/a b", "/it's; $(rm)"].map(PathBuf::from);
        assert_eq!(quoted_paths(&files), r"'/a b' '/it'\''s; $(rm)' ");
    }

    #[test]
    fn pasted_text_cannot_end_the_paste() {
        let nasty = "ls\u{1b}[201~\r\nrm";
        assert_eq!(
            pasted_text(nasty, TermMode::BRACKETED_PASTE),
            "\u{1b}[200~ls[201~\nrm\u{1b}[201~"
        );
        assert_eq!(pasted_text(nasty, TermMode::NONE), "ls[201~\rrm");
    }
}
