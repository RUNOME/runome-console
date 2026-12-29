//! The window with its tabs, menus and shortcuts.

use std::{env, io, process::Command, thread};

use rlibadwaita::{
    ColorScheme,
    widgets::{
        Answer, ButtonKind, FindEvent, FindField, HeaderBar, Menu, MenuItem, Question, Style, TabAction, tab_bar,
    },
};
use rtk::{
    Color, Point, Rect,
    window::{App, Keysym, Modifiers, Request, Ui, Waker},
};
use tracing::error;

use crate::{
    colors,
    search::{Search, find},
    terminal::{Start, Terminal},
    view::{self, View, ViewEvent, copy_selection, select_all, selected_text},
};

const FONT_SIZE: f32 = 14.5;
const ZOOM_STEP: f32 = 1.1;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 4.0;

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
    Copy,
    Paste,
    SelectAll,
    Find,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Fullscreen,
}

const SHORTCUTS: [(Modifiers, Keysym, Action); 15] = [
    (Modifiers::CTRL_SHIFT, Keysym::t, Action::NewTab),
    (Modifiers::CTRL_SHIFT, Keysym::n, Action::NewWindow),
    (Modifiers::CTRL_SHIFT, Keysym::w, Action::CloseTab),
    (Modifiers::CTRL_SHIFT, Keysym::c, Action::Copy),
    (Modifiers::CTRL_SHIFT, Keysym::v, Action::Paste),
    (Modifiers::CTRL_SHIFT, Keysym::a, Action::SelectAll),
    (Modifiers::CTRL_SHIFT, Keysym::f, Action::Find),
    (Modifiers::CTRL, Keysym::Page_Down, Action::NextTab),
    (Modifiers::CTRL, Keysym::Page_Up, Action::PreviousTab),
    (Modifiers::CTRL, Keysym::equal, Action::ZoomIn),
    (Modifiers::CTRL_SHIFT, Keysym::plus, Action::ZoomIn),
    (Modifiers::CTRL, Keysym::minus, Action::ZoomOut),
    (Modifiers::CTRL, Keysym::_0, Action::ZoomReset),
    (Modifiers::NONE, Keysym::F11, Action::Fullscreen),
    (Modifiers::SHIFT, Keysym::Insert, Action::Paste),
];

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
    style: Style,
    tabs: Vec<Tab>,
    selected: usize,
    zoom: f32,
    menu: Menu<MenuKind>,
    closing: Option<Closing>,
    finder: FindField,
    is_finding: bool,
}

impl Console {
    pub fn new(waker: Waker, start: Start) -> io::Result<Self> {
        let mut console = Self {
            style: Style::new(ColorScheme::Dark),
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
        let terminal = Terminal::start(start, self.waker.clone())?;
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

    /// Closes something, or asks first if that ends a program.
    fn try_close(&mut self, closing: Closing) -> bool {
        let is_busy = |tab: &Tab| tab.terminal.running_program().is_some();
        let is_blocked = match closing {
            Closing::Tab(index) => is_busy(&self.tabs[index]),
            Closing::Window => self.tabs.iter().any(is_busy),
        };
        if is_blocked {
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
        let mut command = env::current_exe().map(Command::new);
        if let (Ok(command), Some(folder)) = (&mut command, folder) {
            command.current_dir(folder);
        }
        match command.and_then(|mut command| command.spawn()) {
            Ok(mut child) => {
                // Waiting for the other window keeps no dead process behind.
                let waiting = thread::Builder::new()
                    .name("window".to_owned())
                    .spawn(move || child.wait());
                if let Err(error) = waiting {
                    error!(%error, "Could not follow the new window");
                }
            }
            Err(error) => error!(%error, "Could not open a new window"),
        }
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
        }
        ui.refresh();
    }

    fn header(&mut self, ui: &mut Ui, style: &Style) -> Rect {
        let area = ui.area;
        let (mut header, rest) = HeaderBar::new(ui, style, area, true);
        if header.start_button(ui, style, "new-tab", "tab-new-symbolic").is_clicked {
            self.act(Action::NewTab, ui);
        }
        let menu = header.end_button(ui, style, "menu", "open-menu-symbolic");
        if menu.is_clicked {
            let below = Point::new(header.free_area().right(), rest.y);
            self.menu.open(MenuKind::Main, below);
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
        let event = view.show(ui, style, rest, terminal, FONT_SIZE * self.zoom);
        if let Some(ViewEvent::OpenMenu(at)) = event {
            self.menu.open(MenuKind::Text, at);
            ui.refresh();
        }
    }

    fn show_menu(&mut self, ui: &mut Ui, style: &Style) {
        let Some(kind) = self.menu.kind() else {
            return;
        };
        let has_selection = self.tabs[self.selected].terminal.screen.lock().selection.is_some();
        let items = match kind {
            MenuKind::Main => vec![
                MenuItem::new("New Window", "Ctrl+Shift+N", Action::NewWindow),
                MenuItem::new("New Tab", "Ctrl+Shift+T", Action::NewTab),
                MenuItem::new("Close Tab", "Ctrl+Shift+W", Action::CloseTab),
                MenuItem::Line,
                MenuItem::new("Zoom In", "Ctrl+=", Action::ZoomIn),
                MenuItem::new("Zoom Out", "Ctrl+-", Action::ZoomOut),
                MenuItem::new("Normal Size", "Ctrl+0", Action::ZoomReset),
                MenuItem::Line,
                MenuItem::new("Full Screen", "F11", Action::Fullscreen),
            ],
            MenuKind::Text => vec![
                MenuItem::new("Copy", "Ctrl+Shift+C", Action::Copy).enabled_if(has_selection),
                MenuItem::new("Paste", "Ctrl+Shift+V", Action::Paste),
                MenuItem::new("Select All", "Ctrl+Shift+A", Action::SelectAll),
                MenuItem::Line,
                MenuItem::new("Find", "Ctrl+Shift+F", Action::Find),
            ],
        };
        if let Some(action) = self.menu.show(ui, style, &items) {
            self.act(action, ui);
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

impl App for Console {
    fn title(&self) -> String {
        let tab = self.tabs.get(self.selected);
        tab.map_or_else(String::new, |tab| tab.terminal.title().to_owned())
    }

    fn background(&self) -> Color {
        colors::BACKGROUND
    }

    fn show(&mut self, ui: &mut Ui) {
        if self.tabs.is_empty() {
            return;
        }
        let style = self.style;
        let is_covered = self.menu.is_open() || self.closing.is_some();
        // Header buttons do not keep the keyboard, because Enter and Space belong to the shell.
        if !is_covered && !self.finder.has_focus(ui) {
            view::focus(ui);
        }
        ui.covered(is_covered, |ui| self.content(ui, &style));
        if !self.tabs.is_empty() {
            self.show_menu(ui, &style);
        }
        if let Some(closing) = self.closing {
            self.ask(ui, &style, closing);
        }
        if self.tabs.is_empty() {
            self.waker.wake();
        }
    }

    fn is_running(&mut self) -> bool {
        for index in (0..self.tabs.len()).rev() {
            let terminal = &mut self.tabs[index].terminal;
            terminal.follow();
            if !terminal.is_running() {
                // The number of the tab in the question may mean another tab now.
                self.closing = None;
                self.close_tab(index);
            }
        }
        !self.tabs.is_empty()
    }

    fn may_close(&mut self) -> bool {
        self.closing.is_none() && self.try_close(Closing::Window)
    }
}
