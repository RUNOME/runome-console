//! The window with its tabs, menus and shortcuts.

use std::{
    env, io,
    process::Command,
    time::{Duration, Instant},
};

use rlibadwaita::{
    ColorScheme,
    widgets::{
        About, AboutSheet, Answer, ButtonKind, FindEvent, FindField, HeaderBar, Menu, MenuItem, Question,
        ShortcutGroup, ShortcutSheet, Style, TabAction, symbol_button, tab_bar,
    },
};
use rtk::{
    Color, Rect, apps,
    folders::shared_file,
    window::{App, Id, Keysym, Modifiers, Request, Ui, Waker},
};
use tracing::error;

use crate::{
    PREFERENCES_ARGUMENT, PROFILE_ARGUMENT,
    profiles::Profiles,
    search::{Search, find},
    settings::{Bell, SettingsFile, share},
    terminal::{Start, Terminal},
    view::{self, Appearance, View, ViewEvent, copy_selection, select_all, selected_text},
};

const ZOOM_STEP: f32 = 1.1;
const PERCENT: f32 = 100.0;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 4.0;
/// Colors that are brighter get dark text in the bars of the window.
const LIGHT_BACKGROUND: f32 = 0.5;
const FLASH_TIME: Duration = Duration::from_millis(150);
/// A program that rings all the time is not heard more often than this.
const BELL_GAP: Duration = Duration::from_millis(300);
const BELL_SOUND: &str = "sounds/freedesktop/stereo/bell.oga";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuKind {
    Main,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    NewTab,
    NewWindow,
    CloseTab,
    NextTab,
    PreviousTab,
    MoveTabRight,
    MoveTabLeft,
    CloseWindow,
    Copy,
    Paste,
    SelectAll,
    Find,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Fullscreen,
    Preferences,
    Shortcuts,
    About,
    ShowMenu,
    /// Uses the profile at this place of the list.
    UseProfile(usize),
}

const SHORTCUTS: [(Modifiers, Keysym, Action); 21] = [
    (Modifiers::CTRL_SHIFT, Keysym::t, Action::NewTab),
    (Modifiers::CTRL_SHIFT, Keysym::n, Action::NewWindow),
    (Modifiers::CTRL_SHIFT, Keysym::w, Action::CloseTab),
    (Modifiers::CTRL_SHIFT, Keysym::c, Action::Copy),
    (Modifiers::CTRL_SHIFT, Keysym::v, Action::Paste),
    (Modifiers::CTRL_SHIFT, Keysym::a, Action::SelectAll),
    (Modifiers::CTRL_SHIFT, Keysym::f, Action::Find),
    (Modifiers::CTRL, Keysym::Page_Down, Action::NextTab),
    (Modifiers::CTRL, Keysym::Page_Up, Action::PreviousTab),
    (Modifiers::CTRL_SHIFT, Keysym::Page_Down, Action::MoveTabRight),
    (Modifiers::CTRL_SHIFT, Keysym::Page_Up, Action::MoveTabLeft),
    (Modifiers::CTRL_SHIFT, Keysym::q, Action::CloseWindow),
    (Modifiers::CTRL, Keysym::equal, Action::ZoomIn),
    (Modifiers::CTRL_SHIFT, Keysym::plus, Action::ZoomIn),
    (Modifiers::CTRL, Keysym::minus, Action::ZoomOut),
    (Modifiers::CTRL, Keysym::_0, Action::ZoomReset),
    (Modifiers::NONE, Keysym::F11, Action::Fullscreen),
    (Modifiers::SHIFT, Keysym::Insert, Action::Paste),
    (Modifiers::CTRL, Keysym::comma, Action::Preferences),
    (Modifiers::CTRL_SHIFT, Keysym::question, Action::Shortcuts),
    (Modifiers::SHIFT, Keysym::F10, Action::ShowMenu),
];

/// The shortcuts as the user reads them.
const SHORTCUT_GROUPS: &[ShortcutGroup] = &[
    (
        "Text",
        &[
            ("Copy", "Ctrl+Shift+C"),
            ("Paste", "Ctrl+Shift+V"),
            ("Select All", "Ctrl+Shift+A"),
            ("Find", "Ctrl+Shift+F"),
        ],
    ),
    (
        "Tabs",
        &[
            ("New Tab", "Ctrl+Shift+T"),
            ("Close Tab", "Ctrl+Shift+W"),
            ("Next Tab", "Ctrl+Page Down"),
            ("Previous Tab", "Ctrl+Page Up"),
            ("Go to Tab 1–9", "Alt+1–9"),
            ("Move Tab", "Ctrl+Shift+Page Up/Down"),
        ],
    ),
    (
        "Window",
        &[
            ("New Window", "Ctrl+Shift+N"),
            ("Close Window", "Ctrl+Shift+Q"),
            ("Zoom In", "Ctrl++"),
            ("Zoom Out", "Ctrl+-"),
            ("Reset Zoom", "Ctrl+0"),
            ("Full Screen", "F11"),
            ("Main Menu", "Shift+F10"),
            ("Preferences", "Ctrl+,"),
            ("Keyboard Shortcuts", "Ctrl+Shift+?"),
        ],
    ),
];

/// A dialog that only has to be closed.
enum Sheet {
    Shortcuts(ShortcutSheet),
    About(AboutSheet),
}

/// What the user wanted to close while a program still ran in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Closing {
    Tab(usize),
    Window,
}

struct Tab {
    terminal: Terminal,
    view: View,
}

pub struct Console {
    waker: Waker,
    settings: SettingsFile,
    profiles: Profiles,
    /// The name of the profile in use.
    profile: String,
    /// The names in the menu while it is open.
    profile_names: Vec<String>,
    /// Where the button of the main menu is.
    main_button: Rect,
    rung_at: Option<Instant>,
    tabs: Vec<Tab>,
    selected: usize,
    zoom: f32,
    menu: Menu<MenuKind>,
    sheet: Option<Sheet>,
    closing: Option<Closing>,
    finder: FindField,
    is_finding: bool,
}

impl Console {
    pub fn new(waker: Waker, start: Start, profiles: Profiles, profile: String) -> io::Result<Self> {
        let mut console = Self {
            settings: SettingsFile::open(waker.clone(), profiles.file(&profile))?,
            profiles,
            profile,
            profile_names: Vec::new(),
            main_button: Rect::default(),
            sheet: None,
            rung_at: None,
            waker,
            tabs: Vec::new(),
            selected: 0,
            zoom: 1.0,
            menu: Menu::default(),
            closing: None,
            finder: FindField::backward(),
            is_finding: false,
        };
        console.open_tab(start)?;
        Ok(console)
    }

    fn open_tab(&mut self, start: Start) -> io::Result<()> {
        let terminal = Terminal::start(start, self.settings.get(), self.waker.clone())?;
        self.tabs.push(Tab {
            terminal,
            view: View::default(),
        });
        self.selected = self.tabs.len() - 1;
        Ok(())
    }

    fn close_tab(&mut self, index: usize) {
        self.tabs.remove(index);
        if self.selected > index || self.selected == self.tabs.len() {
            self.selected = self.selected.saturating_sub(1);
        }
    }

    fn move_tab(&mut self, place: usize) {
        self.tabs.swap(self.selected, place);
        self.selected = place;
    }

    /// Closes something, or asks first if that ends a program.
    fn try_close(&mut self, closing: Closing) -> bool {
        let is_busy = |tab: &Tab| tab.terminal.running_program().is_some();
        let is_blocked = match closing {
            Closing::Tab(index) => is_busy(&self.tabs[index]),
            Closing::Window => self.tabs.iter().any(is_busy),
        };
        if is_blocked {
            // An open menu would take the first click on the question.
            self.menu.close();
            self.closing = Some(closing);
        } else {
            self.close(closing);
        }
        !is_blocked
    }

    fn close(&mut self, closing: Closing) {
        match closing {
            Closing::Tab(index) => self.close_tab(index),
            Closing::Window => self.tabs.clear(),
        }
    }

    fn new_window(&self) {
        let folder = self.tabs[self.selected].terminal.folder();
        open_window(|command| {
            command.args([PROFILE_ARGUMENT, &self.profile]);
            if let Some(folder) = folder {
                command.current_dir(folder);
            }
        });
    }

    /// Makes a program that wants attention heard or seen, as the user likes it.
    fn ring(&mut self) {
        let now = Instant::now();
        let is_recent = self.rung_at.is_some_and(|rung_at| now - rung_at < BELL_GAP);
        if is_recent || self.settings.get().bell == Bell::Nothing {
            return;
        }
        self.rung_at = Some(now);
        if self.settings.get().bell == Bell::Sound
            && let Some(sound) = shared_file(BELL_SOUND)
        {
            start_program(Command::new("pw-play").arg(sound));
        }
    }

    /// Lights up the window for a moment after the bell.
    fn flash(&self, ui: &mut Ui) {
        const FLASH_OPACITY: f32 = 0.25;
        let is_wanted = self.settings.get().bell == Bell::Flash;
        let Some(rung_at) = self.rung_at.filter(|_| is_wanted) else {
            return;
        };
        let age = ui.input.now.saturating_duration_since(rung_at);
        if age < FLASH_TIME {
            ui.canvas.fill(ui.area, Color::WHITE.with_opacity(FLASH_OPACITY));
            ui.redraw_after(FLASH_TIME - age);
        }
    }

    /// Returns light text for dark colors and dark text for light ones.
    fn style(&self) -> Style {
        let is_light = self.settings.get().colors().background.brightness() > LIGHT_BACKGROUND;
        let scheme = if is_light {
            ColorScheme::Light
        } else {
            ColorScheme::Dark
        };
        Style::new(scheme)
    }

    fn act(&mut self, action: Action, ui: &mut Ui) {
        let count = self.tabs.len();
        let terminal = &self.tabs[self.selected].terminal;
        match action {
            Action::NewTab => {
                let start = Start {
                    folder: terminal.folder(),
                    ..Start::default()
                };
                if let Err(error) = self.open_tab(start) {
                    error!(%error, "Could not open a new tab");
                }
            }
            Action::NewWindow => self.new_window(),
            Action::CloseTab => {
                self.try_close(Closing::Tab(self.selected));
            }
            Action::NextTab => self.selected = (self.selected + 1) % count,
            Action::PreviousTab => self.selected = (self.selected + count - 1) % count,
            Action::MoveTabRight => self.move_tab((self.selected + 1).min(count - 1)),
            Action::MoveTabLeft => self.move_tab(self.selected.saturating_sub(1)),
            Action::CloseWindow => {
                self.try_close(Closing::Window);
            }
            Action::Copy => copy_selection(ui, terminal),
            Action::Paste => ui.request(Request::Paste),
            Action::SelectAll => select_all(terminal),
            Action::Find => {
                self.is_finding = true;
                self.finder.open(ui, selected_text(terminal));
            }
            Action::ZoomIn => self.zoom = (self.zoom * ZOOM_STEP).min(MAX_ZOOM),
            Action::ZoomOut => self.zoom = (self.zoom / ZOOM_STEP).max(MIN_ZOOM),
            Action::ZoomReset => self.zoom = 1.0,
            Action::Fullscreen => ui.request(Request::ToggleFullscreen),
            Action::Preferences => open_window(|command| {
                command.args([PREFERENCES_ARGUMENT, PROFILE_ARGUMENT, &self.profile]);
            }),
            Action::Shortcuts => self.sheet = Some(Sheet::Shortcuts(ShortcutSheet::default())),
            Action::About => self.sheet = Some(Sheet::About(AboutSheet::default())),
            Action::ShowMenu => {
                self.list_profiles();
                self.menu.toggle_below(MenuKind::Main, self.main_button);
            }
            Action::UseProfile(index) => self.use_profile(index),
        }
        ui.refresh();
    }

    /// Reads the names of the profiles for the menu that opens.
    fn list_profiles(&mut self) {
        match self.profiles.names() {
            Ok(names) => self.profile_names = names,
            Err(error) => error!(%error, "The profiles cannot be listed"),
        }
    }

    /// Gives all tabs of the window other preferences.
    fn use_profile(&mut self, index: usize) {
        let Some(name) = self.profile_names.get(index) else {
            return;
        };
        match SettingsFile::open(self.waker.clone(), self.profiles.file(name)) {
            Ok(settings) => {
                self.settings = settings;
                self.profile.clone_from(name);
                for tab in &self.tabs {
                    tab.terminal.use_settings(self.settings.get());
                }
            }
            Err(error) => error!(%error, name, "The profile cannot be used"),
        }
    }

    fn header(&mut self, ui: &mut Ui, style: &Style) -> Rect {
        let area = ui.area;
        let (mut header, rest) = HeaderBar::new(ui, style, area, true);
        if header.start_button(ui, style, "new-tab", "tab-new-symbolic").is_clicked {
            self.act(Action::NewTab, ui);
        }
        self.main_button = header.place_end(HeaderBar::BUTTON_SIZE);
        let symbol = "open-menu-symbolic";
        if symbol_button(ui, style, Id::new("menu"), self.main_button, symbol, false).is_clicked {
            self.act(Action::ShowMenu, ui);
        }
        let finder = header.end_button(ui, style, "find", "edit-find-symbolic");
        if finder.is_clicked && self.is_finding {
            self.close_finder(ui);
        } else if finder.is_clicked {
            self.act(Action::Find, ui);
        }
        let title = self.tabs[self.selected].terminal.title();
        header.finish(ui, style, title, None);
        rest
    }

    fn close_finder(&mut self, ui: &mut Ui) {
        self.is_finding = false;
        view::focus(ui);
        ui.refresh();
    }

    /// Draws the search at the top of an area and returns the rest.
    fn find_bar(&mut self, ui: &mut Ui, style: &Style, area: Rect) -> Rect {
        if !self.is_finding {
            return area;
        }
        let (mut left, rest) = FindField::bar(area);
        let search = match self.finder.show(ui, style, &mut left) {
            Some(FindEvent::Find { is_backward }) => Some(Search::Next { is_backward }),
            Some(FindEvent::Changed) => Some(Search::Newest),
            Some(FindEvent::Dismissed) => {
                self.close_finder(ui);
                None
            }
            None => None,
        };
        if let Some(search) = search {
            let mut screen = self.tabs[self.selected].terminal.screen.lock();
            self.finder.is_missing = !find(&mut screen, self.finder.text(), search);
        }
        self.finder.show_result(ui, style, left);
        rest
    }

    fn content(&mut self, ui: &mut Ui, style: &Style) {
        // Programs get Alt and a digit when there is only one tab.
        if self.tabs.len() > 1
            && let Some(place) = ui.tab_shortcut().filter(|place| *place < self.tabs.len())
        {
            self.selected = place;
        }
        for (modifiers, key, action) in SHORTCUTS {
            while ui.shortcut(modifiers, key) {
                self.act(action, ui);
                if self.tabs.is_empty() {
                    return;
                }
            }
        }
        let mut rest = ui.area;
        if !ui.window.is_fullscreen {
            rest = self.header(ui, style);
        }
        if self.tabs.len() > 1 {
            let titles: Vec<String> = self.tabs.iter().map(|tab| tab.terminal.title().to_owned()).collect();
            let (below, action) = tab_bar(ui, style, rest, &titles, self.selected);
            rest = below;
            match action {
                Some(TabAction::Select(index)) => self.selected = index,
                Some(TabAction::Close(index)) => {
                    self.try_close(Closing::Tab(index));
                }
                None => {}
            }
        }
        rest = self.find_bar(ui, style, rest);
        let Tab { terminal, view } = &mut self.tabs[self.selected];
        let settings = self.settings.get();
        let appearance = Appearance {
            settings,
            colors: &settings.colors(),
            font_size: settings.font_size as f32 * self.zoom,
        };
        let event = view.show(ui, style, rest, terminal, appearance);
        if let Some(ViewEvent::OpenMenu(at)) = event {
            self.list_profiles();
            self.menu.open(MenuKind::Text, at);
            ui.refresh();
        }
    }

    fn show_menu(&mut self, ui: &mut Ui, style: &Style) {
        let Some(kind) = self.menu.kind() else {
            return;
        };
        let has_selection = self.tabs[self.selected].terminal.screen.lock().selection.is_some();
        let profile = |(index, name): (usize, &String)| {
            MenuItem::new(name.clone(), "", Action::UseProfile(index)).choice(*name == self.profile)
        };
        let profiles = MenuItem::More {
            label: "Profiles",
            items: self.profile_names.iter().enumerate().map(profile).collect(),
        };
        let items = match kind {
            MenuKind::Main => vec![
                MenuItem::Zoom {
                    percent: (self.zoom * PERCENT).round() as u32,
                    actions: [Action::ZoomOut, Action::ZoomReset, Action::ZoomIn],
                },
                MenuItem::Line,
                MenuItem::new("New Window", "Ctrl+Shift+N", Action::NewWindow),
                MenuItem::new("New Tab", "Ctrl+Shift+T", Action::NewTab),
                MenuItem::new("Full Screen", "F11", Action::Fullscreen),
                MenuItem::Line,
                profiles,
                MenuItem::new("Preferences", "Ctrl+,", Action::Preferences),
                MenuItem::new("Keyboard Shortcuts", "Ctrl+Shift+?", Action::Shortcuts),
                MenuItem::new("About Console", "", Action::About),
            ],
            MenuKind::Text => vec![
                MenuItem::new("Copy", "Ctrl+Shift+C", Action::Copy).enabled_if(has_selection),
                MenuItem::new("Paste", "Ctrl+Shift+V", Action::Paste),
                MenuItem::new("Select All", "Ctrl+Shift+A", Action::SelectAll),
                MenuItem::Line,
                MenuItem::new("Find", "Ctrl+Shift+F", Action::Find),
                MenuItem::Line,
                profiles,
                MenuItem::new("Preferences", "Ctrl+,", Action::Preferences),
            ],
        };
        if let Some(action) = self.menu.show(ui, style, &items) {
            self.act(action, ui);
        }
    }

    fn show_sheet(&mut self, ui: &mut Ui, style: &Style) {
        let is_closed = match &mut self.sheet {
            None => return,
            Some(Sheet::Shortcuts(sheet)) => sheet.show(ui, style, SHORTCUT_GROUPS),
            Some(Sheet::About(sheet)) => {
                let about = About {
                    name: "Console",
                    icon: "org.runome.Console",
                    version: env!("CARGO_PKG_VERSION"),
                    summary: "Runs commands and text programs.",
                };
                sheet.show(ui, style, about)
            }
        };
        if is_closed {
            self.sheet = None;
            ui.refresh();
        }
    }

    fn ask(&mut self, ui: &mut Ui, style: &Style, closing: Closing) {
        let programs: Vec<String> = match closing {
            Closing::Tab(index) => self.tabs[index].terminal.running_program().into_iter().collect(),
            Closing::Window => self
                .tabs
                .iter()
                .filter_map(|tab| tab.terminal.running_program())
                .collect(),
        };
        let body = format!("Closing it ends: {}", programs.join(", "));
        let title = match closing {
            Closing::Tab(_) => "Close This Tab?",
            Closing::Window => "Close This Window?",
        };
        let answers = [
            ("Cancel", ButtonKind::Normal, false),
            ("Close", ButtonKind::Destructive, true),
        ];
        let question = Question {
            title,
            body: &body,
            answers: &answers.map(|(label, kind, action)| Answer { label, kind, action }),
        };
        if let Some(is_sure) = question.show(ui, style) {
            self.closing = None;
            if is_sure {
                self.close(closing);
            }
        }
    }
}

/// Starts a program and forgets it.
fn start_program(command: &mut Command) {
    if let Err(error) = apps::start(command) {
        error!(%error, program = ?command.get_program(), "Could not start a program");
    }
}

/// Opens another window of this program.
fn open_window(prepare: impl FnOnce(&mut Command)) {
    match env::current_exe().map(Command::new) {
        Ok(mut command) => {
            prepare(&mut command);
            start_program(&mut command);
        }
        Err(error) => error!(%error, "Could not find this program to open a new window"),
    }
}

impl App for Console {
    fn title(&self) -> String {
        let tab = self.tabs.get(self.selected);
        tab.map_or_else(String::new, |tab| tab.terminal.title().to_owned())
    }

    fn background(&self) -> Color {
        let settings = self.settings.get();
        settings
            .colors()
            .background
            .with_opacity(share(settings.opacity_percent))
    }

    fn show(&mut self, ui: &mut Ui) {
        if self.tabs.is_empty() {
            return;
        }
        let style = self.style();
        ui.text.set_monospace(&self.settings.get().font);
        let is_covered = self.menu.is_open() || self.sheet.is_some() || self.closing.is_some();
        // Header buttons do not keep the keyboard, because Enter and Space belong to the shell.
        if !is_covered && !self.finder.has_focus(ui) {
            view::focus(ui);
        }
        ui.covered(is_covered, |ui| self.content(ui, &style));
        if !self.tabs.is_empty() {
            self.show_menu(ui, &style);
            self.show_sheet(ui, &style);
        }
        self.flash(ui);
        if let Some(closing) = self.closing {
            self.ask(ui, &style, closing);
        }
        if self.tabs.is_empty() {
            self.waker.wake();
        }
    }

    fn is_running(&mut self) -> bool {
        if self.settings.follow() {
            for tab in &self.tabs {
                tab.terminal.use_settings(self.settings.get());
            }
        }
        let colors = self.settings.get().colors();
        let mut has_rung = false;
        for index in (0..self.tabs.len()).rev() {
            let terminal = &mut self.tabs[index].terminal;
            has_rung |= terminal.follow(&colors);
            if !terminal.is_running() {
                // The number of the tab in the question may mean another tab now.
                self.closing = None;
                self.close_tab(index);
            }
        }
        if has_rung {
            self.ring();
        }
        !self.tabs.is_empty()
    }

    fn may_close(&mut self) -> bool {
        self.closing.is_none() && self.try_close(Closing::Window)
    }
}
