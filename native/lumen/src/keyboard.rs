// The on-screen keyboard's keys and moves, shared by Settings' text pages (settings_screen.rs) and the Films search (films/search.rs).
// Each screen draws it in its own look and decides what its action keys do (the bottom row: ABC, Delete, Clear, Save in Settings;
// Space, Delete, Clear in the search). The arrows move across rows of different widths by keeping the key's place along the row.
use crate::home::Key;

#[derive(Clone, Debug, PartialEq)]
pub struct Keyboard {
    pub typed: String,
    pub caps: bool,
    /// (row, column); the row after the last of `rows` is the action row
    pub at: (usize, usize),
    rows: &'static [&'static str],
    actions: usize,
}

/// What a key did
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    /// nothing (an arrow against an edge it does not leave by)
    None,
    Moved,
    /// a letter or a digit was added to `typed`
    Typed,
    /// OK on the action row: the action's place
    Action(usize),
    /// Up from the first row
    OffTop,
    /// Down from the action row
    OffBottom,
}

impl Keyboard {
    pub fn new(rows: &'static [&'static str], actions: usize) -> Keyboard {
        Keyboard { typed: String::new(), caps: false, at: (1, 0), rows, actions }
    }

    /// Starts again on `text`, on the second row's first key, lower case
    pub fn reset(&mut self, text: &str) {
        self.typed = text.to_string();
        self.at = (1, 0);
        self.caps = false;
    }

    pub fn action_row(&self) -> usize {
        self.rows.len()
    }

    pub fn actions(&self) -> usize {
        self.actions
    }

    pub fn width(&self, row: usize) -> usize {
        if row < self.rows.len() {
            self.rows[row].chars().count()
        } else {
            self.actions
        }
    }

    /// The letter on a key (upper case with ABC), none on the action row
    pub fn letter(&self, row: usize, col: usize) -> Option<String> {
        let c = self.rows.get(row)?.chars().nth(col)?;
        Some(if self.caps { c.to_uppercase().collect() } else { c.to_string() })
    }

    pub fn delete(&mut self) {
        self.typed.pop();
    }

    pub fn key(&mut self, key: Key) -> Pressed {
        let (row, col) = self.at;
        let across = |me: &Self, from: usize, to: usize| (((col as f32 + 0.5) * me.width(to) as f32 / me.width(from) as f32) as usize).min(me.width(to) - 1);
        match key {
            Key::Left if col > 0 => self.at.1 -= 1,
            Key::Right if col + 1 < self.width(row) => self.at.1 += 1,
            Key::Up if row == 0 => return Pressed::OffTop,
            Key::Up => self.at = (row - 1, across(self, row, row - 1)),
            Key::Down if row < self.rows.len() => self.at = (row + 1, across(self, row, row + 1)),
            Key::Down => return Pressed::OffBottom,
            Key::Digit(n) => {
                self.typed.push_str(&n.to_string());
                return Pressed::Typed;
            }
            Key::Ok => {
                return match self.letter(row, col) {
                    Some(l) => {
                        self.typed.push_str(&l);
                        Pressed::Typed
                    }
                    None => Pressed::Action(col),
                }
            }
            _ => return Pressed::None,
        }
        Pressed::Moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: [&str; 2] = ["1234567890", "abcdé"];

    #[test]
    fn the_arrows_keep_the_place_along_rows_of_other_widths() {
        let mut k = Keyboard::new(&ROWS, 2);
        k.at = (0, 9);
        assert_eq!(k.key(Key::Down), Pressed::Moved);
        assert_eq!(k.at, (1, 4));
        assert_eq!(k.key(Key::Down), Pressed::Moved);
        assert_eq!(k.at, (2, 1));
        assert_eq!(k.key(Key::Down), Pressed::OffBottom);
        assert_eq!(k.key(Key::Right), Pressed::None);
        k.at = (0, 0);
        assert_eq!(k.key(Key::Up), Pressed::OffTop);
    }

    #[test]
    fn ok_types_the_letter_or_names_the_action() {
        let mut k = Keyboard::new(&ROWS, 2);
        k.at = (1, 4);
        assert_eq!(k.key(Key::Ok), Pressed::Typed);
        k.caps = true;
        k.at = (1, 0);
        k.key(Key::Ok);
        k.key(Key::Digit(7));
        assert_eq!(k.typed, "éA7");
        k.at = (2, 1);
        assert_eq!(k.key(Key::Ok), Pressed::Action(1));
        k.delete();
        assert_eq!(k.typed, "éA");
    }
}
