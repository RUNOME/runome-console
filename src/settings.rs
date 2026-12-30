//! What the user can change about the terminal, and the file it is kept in.

use std::{
    env, fs, io,
    ops::RangeInclusive,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
    thread,
};

use alacritty_terminal::vte::ansi;
use rtk::window::Waker;
use rustix::fs::inotify::{self, CreateFlags, Reader, WatchFlags};
use serde::{Deserialize, Serialize};
use tracing::{error, warn};

use crate::{
    colors::ColorSet,
    schemes::{SCHEMES, Scheme},
};

pub const FONT_SIZES: RangeInclusive<u32> = 6..=40;
pub const LINE_SPACINGS: RangeInclusive<u32> = 80..=200;
pub const LETTER_SPACINGS: RangeInclusive<u32> = 80..=200;
pub const PADDINGS: RangeInclusive<u32> = 0..=48;
/// Less than this would make the text hard to read.
pub const OPACITIES: RangeInclusive<u32> = 30..=100;
pub const MAX_HISTORY_LINES: usize = 1_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CursorShape {
    #[default]
    Block,
    Bar,
    Underline,
}

/// What happens when a program wants attention.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Bell {
    #[default]
    Sound,
    /// The window lights up for a moment.
    Flash,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The name of a color scheme, unless the user has own colors.
    pub scheme: String,
    pub has_own_colors: bool,
    /// How much of the background covers what is behind the window.
    pub opacity_percent: u32,
    /// The name of a font, or nothing for the usual one.
    pub font: String,
    pub font_size: u32,
    pub line_spacing_percent: u32,
    pub letter_spacing_percent: u32,
    /// Space between the text and the edge of the window.
    pub padding: u32,
    /// Whether bold text has the bright version of its color.
    pub is_bold_bright: bool,
    pub cursor_shape: CursorShape,
    pub is_cursor_blinking: bool,
    pub bell: Bell,
    pub history_lines: usize,
    /// Whether selected text is copied without asking for it.
    pub has_copy_on_select: bool,
    /// What new tabs run instead of the shell of the user.
    pub command: String,
    pub is_login_shell: bool,
    /// Comes last because the file format wants tables there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_colors: Option<ColorSet>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            scheme: SCHEMES[0].name.to_owned(),
            has_own_colors: false,
            opacity_percent: 100,
            font: String::new(),
            font_size: 15,
            line_spacing_percent: 100,
            letter_spacing_percent: 100,
            padding: 6,
            is_bold_bright: false,
            cursor_shape: CursorShape::default(),
            is_cursor_blinking: false,
            bell: Bell::default(),
            history_lines: 10_000,
            has_copy_on_select: false,
            command: String::new(),
            is_login_shell: false,
            own_colors: None,
        }
    }
}

/// Returns a percentage as a share, where 100 is 1.
pub fn share(percent: u32) -> f32 {
    const WHOLE_PERCENT: f32 = 100.0;
    percent as f32 / WHOLE_PERCENT
}

impl Settings {
    /// Returns the chosen scheme, or the first one if there is none with that name.
    pub fn scheme(&self) -> &'static Scheme {
        SCHEMES
            .iter()
            .find(|scheme| scheme.name == self.scheme)
            .unwrap_or(&SCHEMES[0])
    }

    pub fn colors(&self) -> ColorSet {
        self.own_colors
            .filter(|_| self.has_own_colors)
            .unwrap_or(self.scheme().colors)
    }

    pub fn cursor_style(&self) -> ansi::CursorStyle {
        let shape = match self.cursor_shape {
            CursorShape::Block => ansi::CursorShape::Block,
            CursorShape::Bar => ansi::CursorShape::Beam,
            CursorShape::Underline => ansi::CursorShape::Underline,
        };
        ansi::CursorStyle {
            shape,
            blinking: self.is_cursor_blinking,
        }
    }

    /// Reads settings, where missing lines have their defaults and numbers are brought into their range.
    fn from_text(text: &str) -> Result<Self, toml::de::Error> {
        let mut settings: Self = toml::from_str(text)?;
        let limit = |value: &mut u32, range: RangeInclusive<u32>| *value = (*value).clamp(*range.start(), *range.end());
        limit(&mut settings.opacity_percent, OPACITIES);
        limit(&mut settings.font_size, FONT_SIZES);
        limit(&mut settings.line_spacing_percent, LINE_SPACINGS);
        limit(&mut settings.letter_spacing_percent, LETTER_SPACINGS);
        limit(&mut settings.padding, PADDINGS);
        settings.history_lines = settings.history_lines.min(MAX_HISTORY_LINES);
        Ok(settings)
    }

    /// Reads the file, or returns the defaults when there is none yet.
    fn load(file: &Path) -> io::Result<Self> {
        match fs::read_to_string(file) {
            Ok(text) => Self::from_text(&text).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    /// Replaces the file in one step, so a crash never leaves half of it.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        let new_file = file.with_extension("toml.new");
        fs::write(&new_file, text)?;
        fs::rename(new_file, file)
    }
}

/// Returns the folder for the settings of the user who runs this program.
pub fn settings_folder() -> io::Result<PathBuf> {
    let own = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute());
    let folder = own.or_else(|| env::home_dir().map(|home| home.join(".config")));
    folder
        .map(|folder| folder.join("runome"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the user has no home folder"))
}

/// The settings with a thread that notices when another window changes them.
pub struct SettingsFile {
    file: PathBuf,
    current: Settings,
    changes: Receiver<Settings>,
}

impl SettingsFile {
    /// Opens the preferences in a file, which does not have to exist yet.
    pub fn open(waker: Waker, file: PathBuf) -> io::Result<Self> {
        let folder = file.parent().map(Path::to_owned).unwrap_or_default();
        fs::create_dir_all(&folder)?;
        let current = Settings::load(&file).unwrap_or_else(|error| {
            warn!(%error, file = %file.display(), "The settings cannot be read, so the usual ones are used");
            Settings::default()
        });
        let changes = watch(&folder, file.clone(), waker).unwrap_or_else(|error| {
            warn!(%error, "Changes of the settings show only in new windows");
            channel().1
        });
        Ok(Self { file, current, changes })
    }

    pub fn get(&self) -> &Settings {
        &self.current
    }

    /// Takes in what other windows changed and returns whether there was anything.
    pub fn follow(&mut self) -> bool {
        let newest = self.changes.try_iter().last();
        let Some(settings) = newest.filter(|settings| *settings != self.current) else {
            return false;
        };
        self.current = settings;
        true
    }

    /// Changes the settings here and in all other windows.
    pub fn change(&mut self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.current);
        if let Err(error) = self.current.save(&self.file) {
            error!(%error, file = %self.file.display(), "The settings cannot be saved, check that the folder is writable");
        }
    }
}

/// Reads the file again each time something replaces it.
fn watch(folder: &Path, file: PathBuf, waker: Waker) -> io::Result<Receiver<Settings>> {
    let queue = inotify::init(CreateFlags::CLOEXEC)?;
    inotify::add_watch(&queue, folder, WatchFlags::CLOSE_WRITE | WatchFlags::MOVED_TO)?;
    let own_name = file
        .file_name()
        .map(|name| name.as_bytes().to_vec())
        .unwrap_or_default();
    let (sender, changes) = channel();
    let work = move || {
        const BUFFER_BYTES: usize = 4096;
        let mut buffer = [std::mem::MaybeUninit::uninit(); BUFFER_BYTES];
        let mut events = Reader::new(&queue, &mut buffer);
        loop {
            match events.next() {
                Ok(event) if event.file_name().is_some_and(|name| name.to_bytes() == own_name) => {}
                Ok(_) => continue,
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => {
                    warn!(%error, "Changes of the settings are no longer noticed");
                    return;
                }
            }
            match Settings::load(&file) {
                Ok(settings) => {
                    // The window is gone when nobody listens any more.
                    if sender.send(settings).is_err() {
                        return;
                    }
                    waker.wake();
                }
                Err(error) => warn!(%error, "The changed settings cannot be read, so the old ones stay"),
            }
        }
    };
    thread::Builder::new().name("settings".to_owned()).spawn(work)?;
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_from_their_text() {
        let settings = Settings {
            scheme: "Nord".to_owned(),
            cursor_shape: CursorShape::Bar,
            bell: Bell::Flash,
            command: "fish --private".to_owned(),
            has_own_colors: true,
            own_colors: Some(SCHEMES[1].colors),
            ..Settings::default()
        };
        let text = toml::to_string(&settings).expect("settings can be written");
        assert_eq!(Settings::from_text(&text).expect("the text is valid"), settings);
        assert_eq!(settings.colors(), SCHEMES[1].colors);
    }

    #[test]
    fn strange_values_do_no_harm() {
        let settings = Settings::from_text("font_size = 900\nopacity_percent = 0\nscheme = \"Gone\"\nold_setting = 1");
        let settings = settings.expect("the text is valid");
        assert_eq!(settings.font_size, *FONT_SIZES.end());
        assert_eq!(settings.opacity_percent, *OPACITIES.start());
        assert_eq!(settings.colors(), SCHEMES[0].colors);
        assert!(Settings::from_text("[own_colors]\ntext = \"red\"").is_err());
    }

    #[test]
    fn own_colors_are_kept_while_a_scheme_is_used() {
        let settings = Settings {
            own_colors: Some(SCHEMES[1].colors),
            ..Settings::default()
        };
        assert_eq!(settings.colors(), SCHEMES[0].colors);
    }
}
