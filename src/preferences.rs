//! The window where the user changes how all terminals look and behave.

use std::{io, ops::RangeInclusive};

use rlibadwaita::{
    ColorScheme,
    widgets::{
        Answer, ButtonKind, Chooser, ChooserEvent, ColorEvent, ColorPicker, FieldEvent, HeaderBar, Page, Question,
        RowButton, RowContent, ScrollArea, Style, TextField,
    },
};
use rtk::{
    Align, Color, Point, Rect, Size, TextStyle, Weight,
    reader::PartKind,
    window::{App, Id, Ui, Waker},
};

use crate::{
    colors::{BASIC_COUNT, ColorSet},
    profiles::{FIRST_NAME, Profiles},
    schemes::SCHEMES,
    settings::{
        Bell, CursorShape, FONT_SIZES, LETTER_SPACINGS, LINE_SPACINGS, OPACITIES, PADDINGS, Settings, SettingsFile,
        share,
    },
};

const RADIUS: f32 = 10.0;
const GAP: f32 = 10.0;
const USUAL_FONT: &str = "Default";
const HISTORY_LINES: [usize; 6] = [0, 1_000, 10_000, 50_000, 200_000, 1_000_000];
const BASIC_NAMES: [&str; BASIC_COUNT / 2] = ["Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White"];
const CURSOR_SHAPES: [(CursorShape, &str); 3] = [
    (CursorShape::Block, "Block"),
    (CursorShape::Bar, "Bar"),
    (CursorShape::Underline, "Underline"),
];
const BELLS: [(Bell, &str); 3] = [
    (Bell::Sound, "Play a Sound"),
    (Bell::Flash, "Flash the Window"),
    (Bell::Nothing, "Do Nothing"),
];

/// Which of the own colors is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Text,
    Background,
    Cursor,
    Basic(usize),
}

impl Part {
    fn name(self) -> String {
        match self {
            Part::Text => "Text".to_owned(),
            Part::Background => "Background".to_owned(),
            Part::Cursor => "Cursor".to_owned(),
            Part::Basic(index) if index < BASIC_NAMES.len() => BASIC_NAMES[index].to_owned(),
            Part::Basic(index) => format!("Bright {}", BASIC_NAMES[index % BASIC_NAMES.len()]),
        }
    }

    fn color(self, colors: &mut ColorSet) -> &mut Color {
        match self {
            Part::Text => &mut colors.text,
            Part::Background => &mut colors.background,
            Part::Cursor => &mut colors.cursor,
            Part::Basic(index) => &mut colors.basic[index],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Font,
    History,
    Bell,
    Profile,
}

enum Dialog {
    RemoveProfile,
    /// Says why something did not work.
    Problem(String),
    Color(Part, ColorPicker),
    Choice(Choice, Chooser),
}

/// What a click asks for that needs a dialog.
enum Ask {
    Color(Part),
    Choice(Choice),
    RemoveProfile,
    Problem(String),
}

pub struct Preferences {
    waker: Waker,
    profiles: Profiles,
    profile_names: Vec<String>,
    profile: String,
    is_usual: bool,
    /// The name while the user changes it.
    name: TextField,
    settings: SettingsFile,
    scroll: ScrollArea,
    page_height: f32,
    command: TextField,
    dialog: Option<Dialog>,
}

fn row(title: &str) -> RowContent<'_> {
    RowContent {
        title,
        ..RowContent::default()
    }
}

fn history_text(lines: usize) -> String {
    if lines == 0 {
        return "None".to_owned();
    }
    let digits = lines.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text + " Lines"
}

/// Draws a row with a slider for a whole number and returns the number the user chose.
fn number(page: &mut Page, title: &str, unit: &str, range: RangeInclusive<u32>, value: u32) -> Option<u32> {
    let (start, end) = (*range.start(), *range.end());
    let content = RowContent {
        subtitle: &format!("{value}{unit}"),
        ..row(title)
    };
    let position = (value - start) as f32 / (end - start) as f32;
    let chosen = page.slider(content, position)?;
    let number = start + (chosen * (end - start) as f32).round() as u32;
    (number != value).then_some(number)
}

impl Preferences {
    pub fn new(waker: Waker, profiles: Profiles, profile: String) -> io::Result<Self> {
        let settings = SettingsFile::open(waker.clone(), profiles.file(&profile))?;
        Ok(Self {
            waker,
            profile_names: profiles.names()?,
            is_usual: profiles.usual()? == profile,
            profiles,
            name: TextField::new(profile.clone()),
            profile,
            command: TextField::new(settings.get().command.clone()),
            settings,
            scroll: ScrollArea::default(),
            page_height: 0.0,
            dialog: None,
        })
    }

    /// Shows another profile.
    fn use_profile(&mut self, name: String) -> io::Result<()> {
        let settings = SettingsFile::open(self.waker.clone(), self.profiles.file(&name))?;
        self.profile_names = self.profiles.names()?;
        self.is_usual = self.profiles.usual()? == name;
        self.command.set_text(settings.get().command.clone());
        self.name.set_text(name.clone());
        self.settings = settings;
        self.profile = name;
        Ok(())
    }

    fn show_profile(&mut self, page: &mut Page) -> Option<Ask> {
        let is_first = self.profile == FIRST_NAME;
        page.group("Profile", if is_first { 3 } else { 4 });
        let used = RowContent {
            subtitle: "Everything below belongs to this profile",
            ..row("Profile")
        };
        if page.drop_down(used, &self.profile) {
            return Some(Ask::Choice(Choice::Profile));
        }
        let mut result = Ok(());
        if !is_first && page.field(row("Name"), &mut self.name, "") == Some(FieldEvent::Submitted) {
            let name = self.name.text().trim().to_owned();
            if name != self.profile {
                let renamed = self.profiles.rename(&self.profile, &name);
                result = renamed.and_then(|()| self.use_profile(name));
                page.ui.refresh();
            }
        }
        if page.switch(row("Use for New Windows"), self.is_usual) {
            // Something has to stay in use, so switching it off returns to the first profile.
            let name = if self.is_usual { FIRST_NAME } else { &self.profile };
            result = self
                .profiles
                .set_usual(name)
                .and_then(|()| self.profiles.usual())
                .map(|usual| {
                    self.is_usual = usual == self.profile;
                });
        }
        let button = |label, kind| RowButton {
            label,
            kind,
            width: 90.0,
        };
        let buttons = [
            button("Copy", ButtonKind::Normal),
            button("Remove…", ButtonKind::Destructive),
        ];
        let shown = if is_first { &buttons[..1] } else { &buttons[..] };
        let more = RowContent {
            subtitle: "A copy can be changed on its own",
            ..row("More Profiles")
        };
        match page.buttons("profile", more, shown) {
            Some(0) => {
                let copied = self.profiles.copy(&self.profile, self.settings.get());
                result = copied.and_then(|name| self.use_profile(name));
            }
            Some(_) => return Some(Ask::RemoveProfile),
            None => {}
        }
        result
            .err()
            .map(|error| Ask::Problem(format!("This did not work: {error}.")))
    }

    fn show_page(&mut self, page: &mut Page) -> Option<Ask> {
        draw_sample(page, self.settings.get());
        let profile = self.show_profile(page);
        let colors = self.show_colors(page);
        let text = self.show_text(page);
        self.show_cursor(page);
        let behavior = self.show_behavior(page);
        profile.or(colors).or(text).or(behavior)
    }

    fn show_colors(&mut self, page: &mut Page) -> Option<Ask> {
        let settings = self.settings.get().clone();
        page.title("Colors");
        if let Some(index) = scheme_cards(page, &settings) {
            self.settings.change(|settings| {
                settings.has_own_colors = false;
                SCHEMES[index].name.clone_into(&mut settings.scheme);
            });
        }
        let mut ask = None;
        page.group("", 2);
        let own = RowContent {
            subtitle: "Start with the colors above and change each one",
            ..row("Own Colors")
        };
        if page.switch(own, settings.has_own_colors) {
            self.settings.change(|settings| {
                settings.has_own_colors = !settings.has_own_colors;
                let start = settings.scheme().colors;
                settings.own_colors.get_or_insert(start);
            });
        }
        if let Some(percent) = number(page, "Background Opacity", "%", OPACITIES, settings.opacity_percent) {
            self.settings.change(|settings| settings.opacity_percent = percent);
        }
        if settings.has_own_colors {
            let main = [Part::Text, Part::Background, Part::Cursor];
            let basic: Vec<Part> = (0..BASIC_COUNT).map(Part::Basic).collect();
            let colors = settings.colors();
            ask = swatches(page, "main", &main, colors);
            for half in basic.chunks(BASIC_COUNT / 2) {
                ask = swatches(page, &half[0].name(), half, colors).or(ask);
            }
            page.group("", 1);
            let again = RowContent {
                subtitle: settings.scheme().name,
                ..row("Start Again From")
            };
            let copy = RowButton {
                label: "Copy Colors",
                kind: ButtonKind::Normal,
                width: 120.0,
            };
            if page.buttons("copy colors", again, &[copy]).is_some() {
                self.settings
                    .change(|settings| settings.own_colors = Some(settings.scheme().colors));
            }
        }
        ask.map(Ask::Color)
    }

    fn show_text(&mut self, page: &mut Page) -> Option<Ask> {
        let settings = self.settings.get().clone();
        page.group("Text", 6);
        let font = if settings.font.is_empty() {
            USUAL_FONT
        } else {
            &settings.font
        };
        let is_font_asked = page.choice(row("Font"), font);
        if let Some(size) = number(page, "Size", "", FONT_SIZES, settings.font_size) {
            self.settings.change(|settings| settings.font_size = size);
        }
        if let Some(percent) = number(page, "Line Spacing", "%", LINE_SPACINGS, settings.line_spacing_percent) {
            self.settings.change(|settings| settings.line_spacing_percent = percent);
        }
        if let Some(percent) = number(
            page,
            "Letter Spacing",
            "%",
            LETTER_SPACINGS,
            settings.letter_spacing_percent,
        ) {
            self.settings
                .change(|settings| settings.letter_spacing_percent = percent);
        }
        if let Some(padding) = number(page, "Space Around the Text", " px", PADDINGS, settings.padding) {
            self.settings.change(|settings| settings.padding = padding);
        }
        if page.switch(row("Bold Text in Bright Colors"), settings.is_bold_bright) {
            self.settings
                .change(|settings| settings.is_bold_bright = !settings.is_bold_bright);
        }
        is_font_asked.then_some(Ask::Choice(Choice::Font))
    }

    fn show_cursor(&mut self, page: &mut Page) {
        let settings = self.settings.get().clone();
        page.group("Cursor", CURSOR_SHAPES.len() + 1);
        for (shape, name) in CURSOR_SHAPES {
            if page.option(row(name), settings.cursor_shape == shape) {
                self.settings.change(|settings| settings.cursor_shape = shape);
            }
        }
        if page.switch(row("Blinking"), settings.is_cursor_blinking) {
            self.settings
                .change(|settings| settings.is_cursor_blinking = !settings.is_cursor_blinking);
        }
    }

    fn show_behavior(&mut self, page: &mut Page) -> Option<Ask> {
        let settings = self.settings.get().clone();
        page.group("Behavior", 3);
        let mut ask = None;
        if page.drop_down(row("History"), &history_text(settings.history_lines)) {
            ask = Some(Ask::Choice(Choice::History));
        }
        let bell = BELLS.iter().find(|(bell, _)| *bell == settings.bell);
        if page.drop_down(row("Bell"), bell.map_or("", |(_, name)| name)) {
            ask = Some(Ask::Choice(Choice::Bell));
        }
        let copying = RowContent {
            subtitle: "Selected text can be pasted right away",
            ..row("Copy on Select")
        };
        if page.switch(copying, settings.has_copy_on_select) {
            self.settings
                .change(|settings| settings.has_copy_on_select = !settings.has_copy_on_select);
        }
        page.group("New Tabs", 2);
        let command = RowContent {
            subtitle: "Runs in new tabs in place of your shell",
            ..row("Command")
        };
        if page.field(command, &mut self.command, "Your Shell") == Some(FieldEvent::Changed) {
            let text = self.command.text().trim().to_owned();
            self.settings.change(|settings| settings.command = text);
        }
        let login = RowContent {
            subtitle: "The shell also reads the files for a new session",
            ..row("Login Shell")
        };
        if page.switch(login, settings.is_login_shell) {
            self.settings
                .change(|settings| settings.is_login_shell = !settings.is_login_shell);
        }
        page.group("", 1);
        let reset = RowButton {
            label: "Reset",
            kind: ButtonKind::Destructive,
            width: 90.0,
        };
        let content = RowContent {
            subtitle: "Your own colors are kept",
            ..row("Reset Preferences")
        };
        if page.buttons("reset", content, &[reset]).is_some() {
            self.command.set_text("");
            self.settings.change(|settings| {
                *settings = Settings {
                    own_colors: settings.own_colors,
                    ..Settings::default()
                }
            });
        }
        ask
    }

    fn open(&mut self, ask: Ask, ui: &Ui) -> Dialog {
        let settings = self.settings.get();
        match ask {
            Ask::RemoveProfile => Dialog::RemoveProfile,
            Ask::Problem(text) => Dialog::Problem(text),
            Ask::Color(part) => {
                let color = *part.color(&mut settings.colors());
                Dialog::Color(part, ColorPicker::new(part.name(), color))
            }
            Ask::Choice(choice) => {
                let (title, items, used) = match choice {
                    Choice::Profile => {
                        let used = self.profile_names.iter().position(|name| *name == self.profile);
                        ("Profile", self.profile_names.clone(), used)
                    }
                    Choice::Font => {
                        let fonts = std::iter::once(USUAL_FONT.to_owned()).chain(ui.text.monospace_fonts());
                        let fonts: Vec<String> = fonts.collect();
                        let used = fonts.iter().position(|font| *font == settings.font);
                        ("Font", fonts, used.or(Some(0)))
                    }
                    Choice::History => {
                        let used = HISTORY_LINES.iter().position(|lines| *lines == settings.history_lines);
                        ("History", HISTORY_LINES.map(history_text).to_vec(), used)
                    }
                    Choice::Bell => {
                        let used = BELLS.iter().position(|(bell, _)| *bell == settings.bell);
                        ("Bell", BELLS.map(|(_, name)| name.to_owned()).to_vec(), used)
                    }
                };
                let chooser = Chooser::new(title, items, used);
                // The fonts are many, so they are searched in a dialog.
                let is_searched = matches!(choice, Choice::Font);
                let chooser = if is_searched { chooser } else { chooser.at_control(ui) };
                Dialog::Choice(choice, chooser)
            }
        }
    }

    fn show_dialog(&mut self, ui: &mut Ui, style: &Style) {
        let is_done = match &mut self.dialog {
            None => return,
            Some(Dialog::Problem(text)) => {
                let ok = Answer {
                    label: "OK",
                    kind: ButtonKind::Suggested,
                    action: (),
                };
                let question = Question {
                    title: "Profile",
                    body: text,
                    answers: &[ok],
                };
                question.show(ui, style).is_some()
            }
            Some(Dialog::RemoveProfile) => {
                let answer = ask_to_remove(ui, style, &self.profile);
                if answer == Some(true) {
                    let removed = self.profiles.remove(&self.profile);
                    if let Err(error) = removed.and_then(|()| self.use_profile(FIRST_NAME.to_owned())) {
                        self.dialog = Some(Dialog::Problem(format!("The profile stays: {error}.")));
                        ui.refresh();
                        return;
                    }
                }
                answer.is_some()
            }
            Some(Dialog::Choice(Choice::Profile, chooser)) => {
                let event = chooser.show(ui, style);
                if let Some(ChooserEvent::Chosen(index)) = event {
                    let name = self.profile_names[index].clone();
                    if let Err(error) = self.use_profile(name) {
                        self.dialog = Some(Dialog::Problem(format!("The profile cannot be opened: {error}.")));
                        ui.refresh();
                        return;
                    }
                }
                event.is_some()
            }
            Some(Dialog::Color(part, picker)) => {
                let (event, part) = (picker.show(ui, style), *part);
                if let Some(ColorEvent::Chosen(color)) = event {
                    self.settings.change(|settings| {
                        let mut colors = settings.colors();
                        *part.color(&mut colors) = color;
                        settings.own_colors = Some(colors);
                    });
                }
                event.is_some()
            }
            Some(Dialog::Choice(choice, chooser)) => {
                let (event, choice) = (chooser.show(ui, style), *choice);
                if let Some(ChooserEvent::Chosen(index)) = event {
                    let fonts = ui.text.monospace_fonts();
                    self.settings.change(|settings| match choice {
                        Choice::Font => {
                            let font = index.checked_sub(1).and_then(|index| fonts.get(index));
                            settings.font = font.cloned().unwrap_or_default();
                        }
                        Choice::History => settings.history_lines = HISTORY_LINES[index],
                        Choice::Bell => settings.bell = BELLS[index].0,
                        Choice::Profile => {}
                    });
                }
                event.is_some()
            }
        };
        if is_done {
            self.dialog = None;
            ui.refresh();
        }
    }
}

fn ask_to_remove(ui: &mut Ui, style: &Style, name: &str) -> Option<bool> {
    let title = format!("Remove the Profile “{name}”?");
    let answer = |label, kind, action| Answer { label, kind, action };
    let question = Question {
        title: &title,
        body: "Windows that use it keep their look until they close.",
        answers: &[
            answer("Cancel", ButtonKind::Normal, false),
            answer("Remove", ButtonKind::Destructive, true),
        ],
    };
    question.show(ui, style)
}

/// Shows a few lines the way a terminal would.
fn draw_sample(page: &mut Page, settings: &Settings) {
    const HEIGHT: f32 = 150.0;
    const LINE_HEIGHT_RATIO: f32 = 1.3;
    /// Parts of the text with the number of their basic color, or none for the color of the text.
    const LINES: [&[(&str, Option<usize>)]; 4] = [
        &[
            ("ferris@rust", Some(10)),
            (":", None),
            ("~/projects", Some(12)),
            ("$ cargo test", None),
        ],
        &[("   Compiling", Some(2)), (" desktop v0.1.0", None)],
        &[("warning", Some(3)), (": unused variable ", None), ("`x`", Some(6))],
        &[("error", Some(1)), (": 1 test failed ", None), ("(see above)", Some(5))],
    ];
    let place = page.space(HEIGHT);
    let colors = settings.colors();
    let ui = &mut *page.ui;
    ui.canvas.fill_rounded(place, RADIUS, colors.background);
    ui.canvas
        .stroke_rounded(place, RADIUS, 1.0, page.style.palette.popover_border);
    let style = TextStyle::new(settings.font_size as f32, colors.text).monospace();
    let letter = ui.text.measure("M", style).width * share(settings.letter_spacing_percent);
    let line_height = style.size * LINE_HEIGHT_RATIO * share(settings.line_spacing_percent);
    let cell = Size::new(letter, line_height);
    let inside = place.inset(settings.padding as f32 + GAP / 2.0);
    ui.clipped(inside, |ui| {
        for (index, parts) in LINES.iter().enumerate() {
            let mut at = Point::new(inside.x, inside.y + index as f32 * line_height);
            for (text, color) in *parts {
                let color = color.map_or(colors.text, |index| colors.basic[index]);
                ui.text
                    .draw_cells(ui.canvas, text, at, cell, TextStyle { color, ..style });
                at.x += text.len() as f32 * letter;
            }
            if index == LINES.len() - 1 {
                draw_cursor(ui, settings, Rect::new(at.x, at.y, letter, line_height), colors.cursor);
            }
        }
    });
}

fn draw_cursor(ui: &mut Ui, settings: &Settings, cell: Rect, color: Color) {
    const THIN: f32 = 2.0;
    let shape = match settings.cursor_shape {
        CursorShape::Block => cell,
        CursorShape::Bar => cell.split_left(THIN).0,
        CursorShape::Underline => cell.split_top(cell.height - THIN).1,
    };
    ui.canvas.fill(shape, color);
}

/// Shows every scheme in its own colors and returns the one the user picked.
fn scheme_cards(page: &mut Page, settings: &Settings) -> Option<usize> {
    const COLUMNS: usize = 4;
    const HEIGHT: f32 = 62.0;
    const DOT_RADIUS: f32 = 4.5;
    const DOT_DISTANCE: f32 = 13.0;
    const CHOSEN_WIDTH: f32 = 2.0;
    const DOTS: std::ops::Range<usize> = 1..7;
    let rows = SCHEMES.len().div_ceil(COLUMNS) as f32;
    let place = page.space(rows * HEIGHT + (rows - 1.0) * GAP);
    let width = (place.width - GAP * (COLUMNS as f32 - 1.0)) / COLUMNS as f32;
    let mut picked = None;
    for (index, scheme) in SCHEMES.iter().enumerate() {
        let (column, line) = ((index % COLUMNS) as f32, (index / COLUMNS) as f32);
        let card = Rect::new(
            place.x + column * (width + GAP),
            place.y + line * (HEIGHT + GAP),
            width,
            HEIGHT,
        );
        let ui = &mut *page.ui;
        let id = Id::new(("scheme", scheme.name));
        let response = ui.control(id, card);
        let is_used = !settings.has_own_colors && settings.scheme().name == scheme.name;
        ui.describe(id, card, PartKind::Choice(is_used), scheme.name);
        ui.canvas.fill_rounded(card, RADIUS, scheme.colors.background);
        let palette = page.style.palette;
        let (border, border_width) = if is_used {
            (palette.accent, CHOSEN_WIDTH)
        } else if response.is_hovered {
            (palette.dim_text, 1.0)
        } else {
            (palette.popover_border, 1.0)
        };
        ui.canvas.stroke_rounded(card, RADIUS, border_width, border);
        page.style.focus_ring(ui, response, card, RADIUS);
        let (name, dots) = card.inset(GAP).split_top((HEIGHT - GAP * 2.0) / 2.0);
        let text = TextStyle {
            color: scheme.colors.text,
            ..page.style.bold()
        };
        ui.text.draw(ui.canvas, scheme.name, name, text);
        for (position, color) in scheme.colors.basic[DOTS].iter().enumerate() {
            let x = dots.x + DOT_RADIUS + position as f32 * DOT_DISTANCE;
            ui.canvas
                .fill_circle(Point::new(x, dots.center().y), DOT_RADIUS, *color);
        }
        if response.is_clicked {
            picked = Some(index);
        }
    }
    picked
}

/// Shows some of the own colors next to each other and returns the one the user wants to change.
fn swatches(page: &mut Page, name: &str, parts: &[Part], mut colors: ColorSet) -> Option<Part> {
    const HEIGHT: f32 = 44.0;
    const LABEL_HEIGHT: f32 = 18.0;
    let place = page.space(HEIGHT + LABEL_HEIGHT);
    let count = parts.len() as f32;
    let width = (place.width - GAP * (count - 1.0)) / count;
    let ui = &mut *page.ui;
    let mut picked = None;
    for (index, part) in parts.iter().enumerate() {
        let x = place.x + index as f32 * (width + GAP);
        let (swatch, label) = Rect::new(x, place.y, width, place.height).split_top(HEIGHT);
        let id = Id::new(("swatch", name, index));
        let response = ui.control(id, swatch);
        ui.describe(id, swatch, PartKind::Button, &part.name());
        ui.canvas.fill_rounded(swatch, RADIUS, *part.color(&mut colors));
        let palette = page.style.palette;
        let border = if response.is_hovered {
            palette.text
        } else {
            palette.popover_border
        };
        ui.canvas.stroke_rounded(swatch, RADIUS, 1.0, border);
        page.style.focus_ring(ui, response, swatch, RADIUS);
        let text = page.style.small().align(Align::Center).weight(Weight::Regular);
        let short = part.name().replace("Bright ", "");
        ui.text.draw(ui.canvas, &short, label, text);
        if response.is_clicked {
            picked = Some(*part);
        }
    }
    picked
}

impl App for Preferences {
    fn title(&self) -> String {
        "Console Preferences".to_owned()
    }

    fn background(&self) -> Color {
        Style::new(ColorScheme::Dark).palette.window
    }

    fn show(&mut self, ui: &mut Ui) {
        let style = Style::new(ColorScheme::Dark);
        ui.text.set_monospace(&self.settings.get().font);
        let mut ask = None;
        ui.covered(self.dialog.is_some(), |ui| {
            let area = ui.area;
            let (header, rest) = HeaderBar::new(ui, &style, area, true);
            header.finish(ui, &style, "Preferences", None);
            let mut scroll = std::mem::take(&mut self.scroll);
            let height = scroll.show(ui, &style, rest, self.page_height, |ui, content| {
                let mut page = Page::new(ui, &style, content);
                ask = self.show_page(&mut page);
                page.height()
            });
            self.scroll = scroll;
            if height != self.page_height {
                self.page_height = height;
                ui.refresh();
            }
        });
        if let Some(ask) = ask {
            self.dialog = Some(self.open(ask, ui));
            ui.refresh();
        }
        self.show_dialog(ui, &style);
    }

    fn is_running(&mut self) -> bool {
        if self.settings.follow() && self.command.text().trim() != self.settings.get().command {
            self.command.set_text(self.settings.get().command.clone());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_histories_are_easy_to_read() {
        assert_eq!(history_text(0), "None");
        assert_eq!(history_text(500), "500 Lines");
        assert_eq!(history_text(1_000_000), "1,000,000 Lines");
    }

    #[test]
    fn every_basic_color_has_a_name() {
        assert_eq!(Part::Basic(1).name(), "Red");
        assert_eq!(Part::Basic(9).name(), "Bright Red");
    }
}
