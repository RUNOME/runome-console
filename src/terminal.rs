//! One shell with the screen it writes to.

use std::{
    borrow::Cow,
    collections::HashMap,
    fs, io,
    os::fd::{AsFd, OwnedFd},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
};

use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::{Dimensions, Scroll},
    sync::FairMutex,
    term::{Config, Osc52, Term, TermMode},
    tty::{self, Options, Shell},
};
use rtk::window::Waker;
use tracing::{debug, warn};

use crate::colors;

const DEFAULT_TITLE: &str = "Console";
const HISTORY_LINES: usize = 10_000;

/// Passes on what the shell does and wakes the window.
#[derive(Clone)]
pub struct Listener {
    events: Sender<Event>,
    waker: Waker,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        // Drawing causes this event, so waking the window for it would draw without end.
        if matches!(event, Event::MouseCursorDirty) {
            return;
        }
        // The window is about to close when nobody listens any more.
        if self.events.send(event).is_ok() {
            self.waker.wake();
        }
    }
}

/// The size of the screen in letters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub columns: usize,
    pub lines: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

/// What to start and where.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Start {
    /// A program with its arguments, or nothing for the shell of the user.
    pub command: Vec<String>,
    pub folder: Option<PathBuf>,
}

pub struct Terminal {
    pub screen: Arc<FairMutex<Term<Listener>>>,
    input: EventLoopSender,
    events: Receiver<Event>,
    title: String,
    size: WindowSize,
    shell_id: u32,
    /// The terminal device, which knows what runs in it.
    device: OwnedFd,
    is_running: bool,
}

impl Terminal {
    pub fn start(start: Start, waker: Waker) -> io::Result<Self> {
        const FIRST_SIZE: GridSize = GridSize { columns: 80, lines: 24 };
        let size = WindowSize {
            num_lines: FIRST_SIZE.lines as u16,
            num_cols: FIRST_SIZE.columns as u16,
            cell_width: 1,
            cell_height: 1,
        };
        let (events, received) = channel();
        let listener = Listener { events, waker };
        let config = Config {
            scrolling_history: HISTORY_LINES,
            // Programs must not change what the user copied.
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        let screen = Term::new(config, &FIRST_SIZE, listener.clone());
        let screen = Arc::new(FairMutex::new(screen));
        let mut command = start.command.into_iter();
        let shell = command.next().map(|program| Shell::new(program, command.collect()));
        let options = Options {
            shell,
            working_directory: start.folder,
            drain_on_exit: true,
            env: HashMap::from([
                ("TERM".to_owned(), "xterm-256color".to_owned()),
                ("COLORTERM".to_owned(), "truecolor".to_owned()),
            ]),
        };
        let pty = tty::new(&options, size, 0)?;
        let shell_id = pty.child().id();
        let device = pty.file().as_fd().try_clone_to_owned()?;
        let event_loop = EventLoop::new(screen.clone(), listener, pty, options.drain_on_exit, false)?;
        let input = event_loop.channel();
        event_loop.spawn();
        Ok(Self {
            screen,
            input,
            events: received,
            title: DEFAULT_TITLE.to_owned(),
            size,
            shell_id,
            device,
            is_running: true,
        })
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn is_running(&self) -> bool {
        self.is_running
    }

    fn send(&self, message: Msg) {
        if let Err(error) = self.input.send(message) {
            debug!(%error, "The shell ended before it could be told something");
        }
    }

    pub fn write(&self, text: impl Into<Cow<'static, [u8]>>) {
        self.send(Msg::Input(text.into()));
    }

    /// Writes what the user typed, which also shows the last lines again.
    pub fn type_text(&self, text: String) {
        let mut screen = self.screen.lock();
        screen.selection = None;
        screen.scroll_display(Scroll::Bottom);
        drop(screen);
        self.write(text.into_bytes());
    }

    pub fn mode(&self) -> TermMode {
        *self.screen.lock().mode()
    }

    /// Tells the screen and the shell how much space there is.
    pub fn resize(&mut self, grid: GridSize, cell_px: (u16, u16)) {
        let size = WindowSize {
            num_lines: grid.lines as u16,
            num_cols: grid.columns as u16,
            cell_width: cell_px.0,
            cell_height: cell_px.1,
        };
        let is_same = |a: WindowSize, b: WindowSize| {
            (a.num_lines, a.num_cols, a.cell_width, a.cell_height)
                == (b.num_lines, b.num_cols, b.cell_width, b.cell_height)
        };
        if !is_same(size, self.size) {
            self.size = size;
            self.screen.lock().resize(grid);
            self.send(Msg::Resize(size));
        }
    }

    /// Takes in what the shell did since the last call.
    pub fn follow(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Title(title) => self.title = title,
                Event::ResetTitle => DEFAULT_TITLE.clone_into(&mut self.title),
                Event::PtyWrite(text) => self.write(text.into_bytes()),
                Event::ColorRequest(index, answer) => {
                    let color = colors::by_index(index, self.screen.lock().colors());
                    self.write(answer(colors::to_rgb(color)).into_bytes());
                }
                Event::TextAreaSizeRequest(answer) => self.write(answer(self.size).into_bytes()),
                Event::Exit | Event::ChildExit(_) => self.is_running = false,
                Event::Wakeup
                | Event::Bell
                | Event::MouseCursorDirty
                | Event::CursorBlinkingChange
                | Event::ClipboardStore(..)
                | Event::ClipboardLoad(..) => {}
            }
        }
    }

    /// Returns the folder the shell is in.
    pub fn folder(&self) -> Option<PathBuf> {
        fs::read_link(format!("/proc/{}/cwd", self.shell_id)).ok()
    }

    /// Returns the name of the program that runs in the shell, if any.
    pub fn running_program(&self) -> Option<String> {
        let group = match rustix::termios::tcgetpgrp(&self.device) {
            Ok(group) => group.as_raw_nonzero().get(),
            Err(error) => {
                warn!(%error, "Could not find out what runs in the terminal");
                return None;
            }
        };
        if u32::try_from(group).ok()? == self.shell_id {
            return None;
        }
        let name = fs::read_to_string(format!("/proc/{group}/comm")).ok()?;
        Some(name.trim().to_owned())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.send(Msg::Shutdown);
    }
}
