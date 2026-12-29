//! Finds text on the screen and in the history of a terminal.

use alacritty_terminal::{
    event::EventListener,
    grid::Dimensions,
    index::{Boundary, Column, Direction, Point as Place, Side},
    selection::{Selection, SelectionType},
    term::{Term, search::RegexSearch},
};
use tracing::warn;

/// Where to look for text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    /// From the end, as for a text that was just typed.
    Newest,
    /// From the selected place.
    Next { is_backward: bool },
}

/// Selects the next place with a text and scrolls there, or returns false if there is none.
pub fn find<T: EventListener>(screen: &mut Term<T>, wanted: &str, search: Search) -> bool {
    if wanted.is_empty() {
        screen.selection = None;
        return true;
    }
    let mut pattern = match RegexSearch::new(&regex_syntax::escape(wanted)) {
        Ok(pattern) => pattern,
        Err(error) => {
            warn!(%error, "Could not search for a text");
            return false;
        }
    };
    let selected = screen
        .selection
        .as_ref()
        .and_then(|selection| selection.to_range(screen));
    let oldest = Place::new(screen.topmost_line(), Column(0));
    let newest = Place::new(screen.bottommost_line(), screen.last_column());
    let (origin, direction) = match (search, selected) {
        (Search::Next { is_backward: false }, Some(range)) => {
            (range.end.add(screen, Boundary::None, 1), Direction::Right)
        }
        (Search::Next { is_backward: false }, None) => (oldest, Direction::Right),
        (Search::Next { is_backward: true }, Some(range)) => {
            (range.start.sub(screen, Boundary::None, 1), Direction::Left)
        }
        (Search::Next { is_backward: true }, None) | (Search::Newest, _) => (newest, Direction::Left),
    };
    let side = match direction {
        Direction::Left => Side::Right,
        Direction::Right => Side::Left,
    };
    let Some(found) = screen.search_next(&mut pattern, origin, direction, side, None) else {
        screen.selection = None;
        return false;
    };
    let mut selection = Selection::new(SelectionType::Simple, *found.start(), Side::Left);
    selection.update(*found.end(), Side::Right);
    screen.selection = Some(selection);
    screen.scroll_to_point(*found.start());
    true
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::{
        event::VoidListener,
        term::Config,
        vte::ansi::{Processor, StdSyncHandler},
    };

    use super::*;
    use crate::terminal::GridSize;

    const BACK: Search = Search::Next { is_backward: true };
    const FORWARD: Search = Search::Next { is_backward: false };

    fn screen_with(text: &str) -> Term<VoidListener> {
        let size = GridSize { columns: 20, lines: 3 };
        let mut screen = Term::new(Config::default(), &size, VoidListener);
        Processor::<StdSyncHandler>::new().advance(&mut screen, text.as_bytes());
        screen
    }

    /// Returns the selected text and the line it is on, counted from the oldest line.
    fn found(screen: &Term<VoidListener>) -> Option<(i32, String)> {
        let range = screen.selection.as_ref()?.to_range(screen)?;
        let line = (range.start.line - screen.topmost_line()).0;
        Some((line, screen.selection_to_string()?))
    }

    #[test]
    fn searching_goes_through_all_places_and_starts_again() {
        let mut screen = screen_with("one\r\ntwo\r\nOne more\r\nthree\r\nfour\r\nlast one");
        let at = |line: i32, text: &str| Some((line, text.to_owned()));
        assert!(find(&mut screen, "one", Search::Newest));
        assert_eq!(found(&screen), at(5, "one"));
        let expected = [
            (BACK, 2, "One"),
            (BACK, 0, "one"),
            (BACK, 5, "one"),
            (FORWARD, 0, "one"),
        ];
        for (search, line, text) in expected {
            assert!(find(&mut screen, "one", search));
            assert_eq!(found(&screen), at(line, text));
        }
        assert_eq!(screen.grid().display_offset(), 3);
    }

    #[test]
    fn several_places_in_one_line_are_found() {
        let mut screen = screen_with("ab ab ab");
        let column = |screen: &Term<VoidListener>| {
            let range = screen
                .selection
                .as_ref()
                .and_then(|selection| selection.to_range(screen));
            range.map(|range| range.start.column.0)
        };
        for (search, start) in [
            (Search::Newest, 6),
            (BACK, 3),
            (BACK, 0),
            (BACK, 6),
            (FORWARD, 0),
            (FORWARD, 3),
        ] {
            assert!(find(&mut screen, "ab", search));
            assert_eq!(column(&screen), Some(start));
        }
    }

    #[test]
    fn special_letters_mean_themselves() {
        let mut screen = screen_with("a.c abc (x");
        assert!(find(&mut screen, "a.c", Search::Newest));
        assert_eq!(found(&screen), Some((0, "a.c".to_owned())));
        assert!(find(&mut screen, "(x", Search::Newest));
        assert!(!find(&mut screen, "missing", Search::Newest));
        assert_eq!(found(&screen), None);
    }
}
