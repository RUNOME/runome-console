//! Shows a terminal and turns pointer and keys into input for it.

use std::time::Duration;

use alacritty_terminal::{
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point as Place, Side},
    selection::{Selection, SelectionRange, SelectionType},
    term::{
        TermMode,
        cell::{Cell, Flags},
        color::Colors,
        viewport_to_point,
    },
    vte::ansi::{CursorShape, NamedColor},
};
use rlibadwaita::widgets::{ScrollArea, Style, is_blink_on};
use rtk::{
    Color, Point, Rect, Size, TextStyle, Weight,
    reader::{Caret, PartKind, ReadableText},
    window::{Copied, CursorIcon, DropKind, Event, Id, PointerButton, Request, TextEvent, Ui},
};

use crate::{
    colors::{self, ColorSet},
    keys::{key_text, pasted_text, quoted_paths},
    settings::{Settings, share},
    terminal::{GridSize, Terminal},
};

const LINE_HEIGHT_RATIO: f32 = 1.3;
const SELECTION_COLOR: Color = Color::from_rgb(0x7a_3c_1c);
const SCREEN: &str = "screen";
const THIN_CURSOR_WIDTH: f32 = 2.0;
/// How often the text moves while the pointer selects beyond the edge.
const EDGE_SCROLL_TIME: Duration = Duration::from_millis(40);

/// What to do after the user used the terminal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ViewEvent {
    OpenMenu(Point),
}

/// How the terminal is drawn.
#[derive(Clone, Copy)]
pub struct Appearance<'a> {
    pub settings: &'a Settings,
    pub colors: &'a ColorSet,
    pub font_size: f32,
}

#[derive(Default)]
pub struct View {
    scroll: ScrollArea,
    /// How many lines of history were shown after the last drawing.
    shown_history: usize,
    is_selecting: bool,
    /// The button a program in the terminal hears about, with the last reported cell.
    reported: Option<(PointerButton, Place<usize>)>,
    /// Scrolling that is not a whole line yet.
    rest_lines: f32,
}

/// Where each letter goes.
#[derive(Clone, Copy)]
struct Layout {
    origin: Point,
    cell: Size,
    grid: GridSize,
    font_size: f32,
}

impl Layout {
    fn new(ui: &mut Ui, area: Rect, appearance: Appearance) -> Self {
        const SAMPLE: &str = "MMMMMMMMMM";
        let Appearance {
            settings, font_size, ..
        } = appearance;
        let style = TextStyle::new(font_size, Color::WHITE).monospace();
        let scale = ui.canvas.scale();
        let whole = |length: f32| (length * scale).round().max(1.0) / scale;
        let sample_width = ui.text.caret_stops(SAMPLE, style).last().map_or(1.0, |(_, x)| *x);
        let cell = Size::new(
            whole(sample_width / SAMPLE.len() as f32 * share(settings.letter_spacing_percent)),
            whole(font_size * LINE_HEIGHT_RATIO * share(settings.line_spacing_percent)),
        );
        let inside = area.inset(settings.padding as f32);
        let count = |space: f32, length: f32| ((space / length) as usize).max(2);
        Self {
            origin: inside.origin(),
            cell,
            grid: GridSize {
                columns: count(inside.width, cell.width),
                lines: count(inside.height, cell.height),
            },
            font_size,
        }
    }

    fn rect(&self, line: usize, column: usize, columns: usize) -> Rect {
        Rect::new(
            self.origin.x + column as f32 * self.cell.width,
            self.origin.y + line as f32 * self.cell.height,
            columns as f32 * self.cell.width,
            self.cell.height,
        )
    }

    /// Returns the cell at a position, or the nearest one, and which half of it was hit.
    fn place_at(&self, point: Point) -> (Place<usize>, Side) {
        let x = ((point.x - self.origin.x) / self.cell.width).max(0.0);
        let y = ((point.y - self.origin.y) / self.cell.height).max(0.0);
        let is_beyond = x >= self.grid.columns as f32;
        let column = (x as usize).min(self.grid.columns - 1);
        let line = (y as usize).min(self.grid.lines - 1);
        let is_right_half = is_beyond || x.fract() > 0.5;
        let side = if is_right_half { Side::Right } else { Side::Left };
        (Place::new(line, Column(column)), side)
    }
}

/// Types dropped text and the paths of dropped files.
fn follow_drops(ui: &mut Ui, area: Rect, terminal: &Terminal) {
    let text = match ui.drop_area(area, &[DropKind::Files, DropKind::Text]).dropped {
        Some(Copied::Files(copied)) => quoted_paths(&copied.files),
        Some(Copied::Text(text)) => text,
        None => return,
    };
    focus(ui);
    terminal.type_text(pasted_text(&text, terminal.mode()));
}

impl View {
    /// Draws the terminal and returns what the window has to do.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        style: &Style,
        area: Rect,
        terminal: &mut Terminal,
        appearance: Appearance,
    ) -> Option<ViewEvent> {
        let layout = Layout::new(ui, area, appearance);
        let scale = ui.canvas.scale();
        let cell_px = ((layout.cell.width * scale) as u16, (layout.cell.height * scale) as u16);
        terminal.resize(layout.grid, cell_px);
        self.follow_keys(ui, terminal);
        follow_drops(ui, area, terminal);
        let event = self.follow_pointer(ui, area, &layout, terminal, appearance.settings.has_copy_on_select);
        self.show_scrolled(ui, style, area, terminal, (&layout, appearance));
        event
    }

    fn follow_keys(&mut self, ui: &mut Ui, terminal: &Terminal) {
        while ui.has_focus(Id::new(SCREEN))
            && let Some(event) = ui.take_text_event()
        {
            let mode = terminal.mode();
            let text = match event {
                TextEvent::Key(press) => key_text(&press, mode),
                TextEvent::Pasted(text) => Some(pasted_text(&text, mode)),
            };
            if let Some(text) = text {
                terminal.type_text(text);
            }
        }
    }

    fn follow_pointer(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        layout: &Layout,
        terminal: &Terminal,
        has_copy_on_select: bool,
    ) -> Option<ViewEvent> {
        if ui.is_covered() {
            // The button came up over a menu or a question, which this view does not hear of.
            self.is_selecting = false;
            self.reported = None;
            return None;
        }
        let mode = terminal.mode();
        // Shift lets the user select text even if a program follows the pointer.
        let is_reported = mode.intersects(TermMode::MOUSE_MODE) && !ui.input.modifiers.is_shift;
        let mut event = None;
        if ui.pointer_in(area).is_some() {
            if !is_reported {
                ui.set_cursor(CursorIcon::Text);
            }
            while let Some((button, at, clicks)) = ui.take(|event| match event {
                Event::Press { button, at, clicks } if area.contains(*at) => Some((*button, *at, *clicks)),
                _ => None,
            }) {
                focus(ui);
                let (place, side) = layout.place_at(at);
                match button {
                    _ if is_reported => {
                        self.reported = Some((button, place));
                        report(terminal, mode, button_code(button), place, true);
                    }
                    PointerButton::Left => self.start_selection(ui, terminal, place, side, clicks),
                    PointerButton::Right => event = Some(ViewEvent::OpenMenu(at)),
                    PointerButton::Middle => ui.request(Request::PasteMarked),
                }
            }
            if is_reported || mode.contains(TermMode::ALT_SCREEN) {
                self.pass_scrolling(ui, area, layout, terminal);
            }
        }
        if let Some(pointer) = ui.input.pointer {
            self.follow_drag(ui, pointer, layout, terminal);
        }
        if ui
            .take(|event| matches!(event, Event::Release { .. }).then_some(()))
            .is_some()
        {
            if std::mem::take(&mut self.is_selecting)
                && let Some(text) = selected_text(terminal)
            {
                if has_copy_on_select {
                    ui.request(Request::Copy(text.clone()));
                }
                ui.request(Request::OfferMarked(text));
            }
            if let Some((button, place)) = self.reported.take() {
                report(terminal, mode, button_code(button), place, false);
            }
        }
        event
    }

    fn start_selection(&mut self, ui: &Ui, terminal: &Terminal, place: Place<usize>, side: Side, clicks: u32) {
        const KINDS: [SelectionType; 3] = [SelectionType::Simple, SelectionType::Semantic, SelectionType::Lines];
        let mut screen = terminal.screen.lock();
        let place = viewport_to_point(screen.grid().display_offset(), place);
        self.is_selecting = true;
        if let Some(selection) = screen.selection.as_mut().filter(|_| ui.input.modifiers.is_shift) {
            selection.update(place, side);
            return;
        }
        let kind = KINDS[(clicks.max(1) as usize - 1) % KINDS.len()];
        screen.selection = Some(Selection::new(kind, place, side));
    }

    fn follow_drag(&mut self, ui: &mut Ui, pointer: Point, layout: &Layout, terminal: &Terminal) {
        const DRAG_CODE: u32 = 32;
        let (place, side) = layout.place_at(pointer);
        if self.is_selecting {
            let mut screen = terminal.screen.lock();
            let bottom = layout.origin.y + layout.grid.lines as f32 * layout.cell.height;
            let beyond = if pointer.y < layout.origin.y {
                1
            } else {
                -i32::from(pointer.y > bottom)
            };
            if beyond != 0 {
                screen.scroll_display(Scroll::Delta(beyond));
                ui.redraw_after(EDGE_SCROLL_TIME);
            }
            let place = viewport_to_point(screen.grid().display_offset(), place);
            if let Some(selection) = &mut screen.selection {
                selection.update(place, side);
            }
        }
        let mode = terminal.mode();
        if let Some((button, last)) = &mut self.reported
            && *last != place
            && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
        {
            *last = place;
            report(terminal, mode, button_code(*button) + DRAG_CODE, place, true);
        }
    }

    /// Gives scrolling to a program that fills the whole screen.
    fn pass_scrolling(&mut self, ui: &mut Ui, area: Rect, layout: &Layout, terminal: &Terminal) {
        const WHEEL_UP: u32 = 64;
        const WHEEL_DOWN: u32 = 65;
        let (Some(step), Some(pointer)) = (ui.take_scroll(area), ui.input.pointer) else {
            return;
        };
        self.rest_lines += step.y / layout.cell.height;
        let lines = self.rest_lines.trunc();
        self.rest_lines -= lines;
        let mode = terminal.mode();
        let count = lines.abs() as usize;
        if mode.intersects(TermMode::MOUSE_MODE) {
            let (place, _) = layout.place_at(pointer);
            let code = if lines < 0.0 { WHEEL_UP } else { WHEEL_DOWN };
            for _ in 0..count {
                report(terminal, mode, code, place, true);
            }
        } else if mode.contains(TermMode::ALTERNATE_SCROLL) {
            let arrow = if lines < 0.0 { "\u{1b}OA" } else { "\u{1b}OB" };
            terminal.write(arrow.repeat(count).into_bytes());
        }
    }

    fn show_scrolled(
        &mut self,
        ui: &mut Ui,
        style: &Style,
        area: Rect,
        terminal: &Terminal,
        (layout, appearance): (&Layout, Appearance),
    ) {
        let mut screen = terminal.screen.lock();
        let history = screen.grid().history_size();
        let shown = screen.grid().display_offset();
        let line_height = layout.cell.height;
        if shown != self.shown_history || shown == 0 {
            self.scroll.scroll_to((history - shown) as f32 * line_height);
        }
        let content_height = area.height + history as f32 * line_height;
        self.scroll.show(ui, style, area, content_height, |ui, content| {
            let hidden = ((area.y - content.y) / line_height).round() as usize;
            let wanted = history.saturating_sub(hidden);
            screen.scroll_display(Scroll::Delta(wanted as i32 - shown as i32));
            draw_screen(ui, layout, appearance, &screen);
        });
        self.shown_history = screen.grid().display_offset();
    }
}

fn button_code(button: PointerButton) -> u32 {
    match button {
        PointerButton::Left => 0,
        PointerButton::Middle => 1,
        PointerButton::Right => 2,
    }
}

/// Tells a program about the pointer in the form it asked for.
fn report(terminal: &Terminal, mode: TermMode, code: u32, place: Place<usize>, is_press: bool) {
    let (column, line) = (place.column.0 + 1, place.line + 1);
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if is_press { 'M' } else { 'm' };
        terminal.write(format!("\u{1b}[<{code};{column};{line}{end}").into_bytes());
        return;
    }
    const RELEASE_CODE: u32 = 3;
    const FIRST_LETTER: usize = 32;
    let code = if is_press { code } else { RELEASE_CODE };
    // The old form has one byte for each number and no way to write larger ones.
    let bytes: Option<Vec<u8>> = [code as usize, column, line]
        .into_iter()
        .map(|number| u8::try_from(number + FIRST_LETTER).ok())
        .collect();
    if let Some(bytes) = bytes {
        terminal.write([b"\x1b[M".to_vec(), bytes].concat());
    }
}

/// How the letters of a cell look.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    text: Color,
    background: Color,
    is_bold: bool,
    is_italic: bool,
    lines: Flags,
}

impl Look {
    fn new(cell: &Cell, is_selected: bool, appearance: Appearance, changed: &Colors) -> Self {
        let Appearance { settings, colors, .. } = appearance;
        let is_brighter = settings.is_bold_bright && cell.flags.contains(Flags::BOLD);
        let text = if is_brighter {
            colors::brighter(cell.fg)
        } else {
            cell.fg
        };
        let mut text = colors.resolve(text, changed);
        let mut background = colors.resolve(cell.bg, changed);
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut text, &mut background);
        }
        if cell.flags.contains(Flags::DIM) {
            text = colors::dimmed(text);
        }
        if cell.flags.contains(Flags::HIDDEN) {
            text = Color::TRANSPARENT;
        }
        if is_selected {
            (text, background) = (Color::WHITE, SELECTION_COLOR);
        }
        Self {
            text,
            background,
            is_bold: cell.flags.contains(Flags::BOLD),
            is_italic: cell.flags.contains(Flags::ITALIC),
            lines: cell.flags & (Flags::ALL_UNDERLINES | Flags::STRIKEOUT),
        }
    }
}

/// Letters next to each other that look the same.
struct Run {
    look: Look,
    line: usize,
    start: usize,
    columns: usize,
    text: String,
}

impl Run {
    fn draw_background(&self, ui: &mut Ui, layout: &Layout, usual: Color) {
        if self.look.background != usual {
            let rect = layout.rect(self.line, self.start, self.columns);
            ui.canvas.fill(rect, self.look.background);
        }
    }

    fn draw_text(&self, ui: &mut Ui, layout: &Layout) {
        let rect = layout.rect(self.line, self.start, self.columns);
        if !self.text.trim().is_empty() {
            let weight = if self.look.is_bold {
                Weight::Bold
            } else {
                Weight::Regular
            };
            let style = TextStyle {
                is_italic: self.look.is_italic,
                ..TextStyle::new(layout.font_size, self.look.text)
                    .monospace()
                    .weight(weight)
            };
            ui.text
                .draw_cells(ui.canvas, &self.text, rect.origin(), layout.cell, style);
        }
        let mut line_at = |share: f32| {
            let y = rect.y + (rect.height * share).floor();
            ui.canvas.fill(Rect::new(rect.x, y, rect.width, 1.0), self.look.text);
        };
        const UNDERLINE_SHARE: f32 = 0.9;
        const STRIKE_SHARE: f32 = 0.55;
        if self.look.lines.intersects(Flags::ALL_UNDERLINES) {
            line_at(UNDERLINE_SHARE);
        }
        if self.look.lines.contains(Flags::STRIKEOUT) {
            line_at(STRIKE_SHARE);
        }
    }
}

fn draw_screen<T>(ui: &mut Ui, layout: &Layout, appearance: Appearance, screen: &alacritty_terminal::Term<T>)
where
    T: alacritty_terminal::event::EventListener,
{
    let content = screen.renderable_content();
    let offset = content.display_offset as i32;
    let selection: Option<SelectionRange> = content.selection;
    let mut runs: Vec<Run> = Vec::new();
    for cell in content.display_iter {
        let Ok(line) = usize::try_from(cell.point.line.0 + offset) else {
            continue;
        };
        let column = cell.point.column.0;
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            if let Some(run) = runs.last_mut() {
                run.columns += 1;
            }
            continue;
        }
        let is_selected = selection.is_some_and(|range| range.contains(cell.point));
        let look = Look::new(cell.cell, is_selected, appearance, content.colors);
        let letter = if cell.c == '\t' { ' ' } else { cell.c };
        let extra = cell.zerowidth().unwrap_or_default();
        match runs.last_mut() {
            Some(run) if run.look == look && run.line == line => {
                run.text.push(letter);
                run.text.extend(extra);
                run.columns += 1;
            }
            _ => runs.push(Run {
                look,
                line,
                start: column,
                columns: 1,
                text: std::iter::once(letter).chain(extra.iter().copied()).collect(),
            }),
        }
    }
    for run in &runs {
        run.draw_background(ui, layout, appearance.colors.background);
    }
    for run in &runs {
        run.draw_text(ui, layout);
    }
    let cursor = content.cursor;
    let line = cursor.point.line + offset;
    if ui.has_reader() {
        let place = (usize::try_from(line.0).unwrap_or_default(), cursor.point.column.0);
        describe(ui, layout, &runs, place);
    }
    let is_blinking = screen.cursor_style().blinking && ui.input.has_focus;
    let is_visible = cursor.shape != CursorShape::Hidden && line < Line(layout.grid.lines as i32);
    if is_visible {
        let cell = &screen.grid()[cursor.point];
        let columns = if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
        let rect = layout.rect(line.0 as usize, cursor.point.column.0, columns);
        let ColorSet { text, background, .. } = *appearance.colors;
        let cursor_color = content.colors[NamedColor::Cursor].map_or(appearance.colors.cursor, colors::from_rgb);
        if !is_blinking || is_blink_on(ui) {
            draw_cursor(ui, layout, (cursor.shape, rect), cell.c, (cursor_color, background));
        }
        let style = TextStyle::new(layout.font_size, text).monospace();
        ui.type_at(Id::new(SCREEN), rect, style, background);
    }
}

/// Hands the letters on the screen to screen readers.
fn describe(ui: &mut Ui, layout: &Layout, runs: &[Run], (line, column): (usize, usize)) {
    let mut lines = vec![String::new(); layout.grid.lines];
    for run in runs {
        if let Some(line) = lines.get_mut(run.line) {
            let is_hidden = run.look.text == Color::TRANSPARENT;
            line.push_str(&if is_hidden {
                " ".repeat(run.columns)
            } else {
                run.text.clone()
            });
        }
    }
    let line = line.min(lines.len().saturating_sub(1));
    for (number, text) in lines.iter_mut().enumerate() {
        let needed = if number == line { column } else { 0 };
        let shown = text.trim_end().chars().count().max(needed);
        *text = text.chars().take(shown).collect();
    }
    let caret = Caret { line, letter: column };
    let text = ReadableText {
        lines,
        caret,
        anchor: caret,
    };
    let area = Rect::new(
        layout.origin.x,
        layout.origin.y,
        layout.cell.width * layout.grid.columns as f32,
        layout.cell.height * layout.grid.lines as f32,
    );
    ui.describe(Id::new(SCREEN), area, PartKind::Terminal(text), "Terminal");
}

fn draw_cursor(
    ui: &mut Ui,
    layout: &Layout,
    (shape, rect): (CursorShape, Rect),
    letter: char,
    (color, letter_color): (Color, Color),
) {
    match shape {
        CursorShape::Beam => {
            let (bar, _) = rect.split_left(THIN_CURSOR_WIDTH);
            ui.canvas.fill(bar, color);
        }
        CursorShape::Underline => {
            let bar = Rect::new(rect.x, rect.bottom() - THIN_CURSOR_WIDTH, rect.width, THIN_CURSOR_WIDTH);
            ui.canvas.fill(bar, color);
        }
        _ if !ui.input.has_focus => ui.canvas.stroke_rounded(rect, 0.0, 1.0, color),
        _ => {
            ui.canvas.fill(rect, color);
            let style = TextStyle::new(layout.font_size, letter_color).monospace();
            ui.text
                .draw_cells(ui.canvas, &letter.to_string(), rect.origin(), layout.cell, style);
        }
    }
}

/// Gives the screen the keyboard.
pub fn focus(ui: &mut Ui) {
    ui.focus(Id::new(SCREEN));
}

/// Copies the selected text.
pub fn copy_selection(ui: &mut Ui, terminal: &Terminal) {
    if let Some(text) = selected_text(terminal) {
        ui.request(Request::Copy(text));
    }
}

pub fn selected_text(terminal: &Terminal) -> Option<String> {
    let text = terminal.screen.lock().selection_to_string();
    text.filter(|text| !text.is_empty())
}

pub fn select_all(terminal: &Terminal) {
    let mut screen = terminal.screen.lock();
    let start = Place::new(screen.topmost_line(), Column(0));
    let end = Place::new(screen.bottommost_line(), screen.last_column());
    let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
    selection.update(end, Side::Right);
    screen.selection = Some(selection);
}
