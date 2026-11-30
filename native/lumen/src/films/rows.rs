// The rows of posters under the title sheet (docs/plans/native-films.md, U1), placed as the web's Media.tsx and theme/media.css place
// them: the focused row at the top of the rows' area, the next one showing under it; in a row, the focused poster sits at most FOCUS_COL
// posters from the left before the row scrolls. Each row keeps its own column, so coming back to a row finds the same poster.
//
// Only what is on screen is drawn and asked for: the focused row and the one under it, and in each the posters inside the screen's width
// (`window`). The others never reach images.rs.
use super::library::Shelf;
use crate::anim::{Anim, EASE_SCROLL};
use std::collections::HashMap;
use std::ops::Range;

pub const EDGE: f32 = 120.0;
pub const ROWS_TOP: f32 = 600.0;
pub const ROW_STEP: f32 = 420.0;
pub const LABEL_PX: f32 = 26.0;
/// the posters' top under the row's label
pub const POSTERS_DOWN: f32 = 58.0;
pub const POSTER_W: f32 = 200.0;
pub const POSTER_H: f32 = 300.0;
pub const POSTER_STEP: f32 = 228.0;
pub const FOCUS_COL: usize = 2;
pub const FOCUS_SCALE: f32 = 1.08;
pub const SCREEN_W: f32 = 1920.0;
const SCROLL_MS: f32 = 320.0;

/// How far a row is scrolled when `at` is focused, in posters
pub fn first_col(at: usize) -> usize {
    at.saturating_sub(FOCUS_COL)
}

/// The posters of a row of `count` that show on screen when `at` is focused, with the row scrolled by `offset` posters (it may be
/// between two while it moves): those whose box (grown when focused) touches the screen.
pub fn window(count: usize, offset: f32) -> Range<usize> {
    let grow = POSTER_W * (FOCUS_SCALE - 1.0) / 2.0;
    let x_of = |k: f32| EDGE + (k - offset) * POSTER_STEP;
    let first = ((offset - (EDGE + POSTER_W + grow) / POSTER_STEP).floor() + 1.0).max(0.0) as usize;
    let first = first.min(count);
    let mut last = first;
    while last < count && x_of(last as f32) - grow < SCREEN_W {
        last += 1;
    }
    first..last
}

/// What a move did
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// the focus moved (or stayed against an end)
    Within,
    /// Up from the first row: the focus leaves the rows for the sheet's buttons, or the tabs
    OffTop,
}

/// Which row and which poster in each row are focused, and the scrolling between them.
pub struct Grid {
    pub row: usize,
    cols: HashMap<String, usize>,
    row_y: Anim,
    col_x: Anim,
}

impl Default for Grid {
    fn default() -> Self {
        Grid::new()
    }
}

impl Grid {
    pub fn new() -> Grid {
        Grid { row: 0, cols: HashMap::new(), row_y: Anim::still(0.0), col_x: Anim::still(0.0) }
    }

    /// the column of a row (its own memory, kept inside its length)
    pub fn col(&self, shelves: &[Shelf], row: usize) -> usize {
        let Some(sh) = shelves.get(row) else { return 0 };
        self.cols.get(&sh.id).copied().unwrap_or(0).min(sh.cards.len().saturating_sub(1))
    }

    /// The focused row and poster, when there is one
    pub fn focus(&self, shelves: &[Shelf]) -> Option<(usize, usize)> {
        let row = self.row.min(shelves.len().checked_sub(1)?);
        Some((row, self.col(shelves, row)))
    }

    /// The rows changed (they came in, a tab switched): the focus is kept inside them, the scrolling stops.
    pub fn settle(&mut self, shelves: &[Shelf]) {
        self.row = self.row.min(shelves.len().saturating_sub(1));
        self.row_y = Anim::still(self.row as f32);
        self.col_x = Anim::still(first_col(self.col(shelves, self.row)) as f32);
    }

    pub fn reset(&mut self) {
        *self = Grid::new();
    }

    pub fn up_down(&mut self, shelves: &[Shelf], down: bool, now: u32) -> Moved {
        if shelves.is_empty() {
            return if down { Moved::Within } else { Moved::OffTop };
        }
        let row = self.row.min(shelves.len() - 1);
        let next = match (down, row) {
            (false, 0) => return Moved::OffTop,
            (false, r) => r - 1,
            (true, r) => (r + 1).min(shelves.len() - 1),
        };
        if next != self.row {
            self.row = next;
            self.row_y.go(next as f32, SCROLL_MS, &EASE_SCROLL, now);
            self.col_x = Anim::still(first_col(self.col(shelves, next)) as f32);
        }
        Moved::Within
    }

    pub fn left_right(&mut self, shelves: &[Shelf], right: bool, now: u32) -> Moved {
        let Some((row, col)) = self.focus(shelves) else { return Moved::Within };
        let count = shelves[row].cards.len();
        let next = if right { (col + 1).min(count.saturating_sub(1)) } else { col.saturating_sub(1) };
        if next != col {
            self.cols.insert(shelves[row].id.clone(), next);
            let (from, to) = (first_col(col), first_col(next));
            if from != to {
                self.col_x.go(to as f32, SCROLL_MS, &EASE_SCROLL, now);
            }
        }
        Moved::Within
    }

    /// the rows' scroll, in rows (0: the first row at the top of the area)
    pub fn row_offset(&self, now: u32) -> f32 {
        self.row_y.at(now)
    }

    /// a row's scroll, in posters: the focused row's moves, the others sit where their column left them
    pub fn col_offset(&self, shelves: &[Shelf], row: usize, now: u32) -> f32 {
        if row == self.row {
            self.col_x.at(now)
        } else {
            first_col(self.col(shelves, row)) as f32
        }
    }

    pub fn moving(&self, now: u32) -> bool {
        self.row_y.busy(now) || self.col_x.busy(now)
    }

    /// The rows drawn: those whose area touches the rows' area (the focused one and the one under it, and the one above while it scrolls)
    pub fn rows_drawn(&self, count: usize, now: u32) -> Range<usize> {
        let at = self.row_offset(now);
        let first = at.floor().max(0.0) as usize;
        let last = ((at + (crate::gfx::DESIGN_H - ROWS_TOP) / ROW_STEP).ceil() as usize).min(count);
        first.min(last)..last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::films::library::{Card, Shelf};

    fn shelf(id: &str, n: usize) -> Shelf {
        Shelf { id: id.into(), label: id.into(), cards: (0..n).map(|k| Card { key: format!("{id}{k}"), ..Card::default() }).collect() }
    }

    #[test]
    fn only_the_posters_on_screen_are_drawn() {
        // a short row: all of it
        assert_eq!(window(3, 0.0), 0..3);
        // unscrolled: the posters inside 1920 px (120 + 8 × 228 = 1944 > 1920, so the ninth's edge is off screen)
        assert_eq!(window(60, 0.0), 0..8);
        // scrolled by 10: the poster cut at the left edge is kept, the screen's width after it
        let w = window(60, 10.0);
        assert_eq!(w.start, 9);
        assert_eq!(w.end, 18);
        // at the end of a row
        assert_eq!(window(12, 10.0).end, 12);
        assert!(window(0, 0.0).is_empty());
    }

    #[test]
    fn the_row_scrolls_once_the_focus_is_past_the_third_poster() {
        assert_eq!((first_col(0), first_col(2), first_col(3), first_col(10)), (0, 0, 1, 8));
    }

    #[test]
    fn each_row_keeps_its_own_poster_and_up_from_the_first_row_leaves_it() {
        let shelves = vec![shelf("a", 5), shelf("b", 2), shelf("c", 9)];
        let mut g = Grid::new();
        assert_eq!(g.focus(&shelves), Some((0, 0)));
        for _ in 0..3 {
            g.left_right(&shelves, true, 0);
        }
        assert_eq!(g.focus(&shelves), Some((0, 3)));
        g.up_down(&shelves, true, 0);
        assert_eq!(g.focus(&shelves), Some((1, 0)));
        // against the end of the row, the focus stays
        for _ in 0..4 {
            g.left_right(&shelves, true, 0);
        }
        assert_eq!(g.focus(&shelves), Some((1, 1)));
        g.up_down(&shelves, true, 0);
        g.up_down(&shelves, true, 0);
        assert_eq!(g.focus(&shelves), Some((2, 0)));
        g.up_down(&shelves, false, 0);
        g.up_down(&shelves, false, 0);
        assert_eq!(g.focus(&shelves), Some((0, 3)));
        assert_eq!(g.up_down(&shelves, false, 0), Moved::OffTop);
        assert_eq!(g.focus(&shelves), Some((0, 3)));
        g.left_right(&shelves, false, 0);
        assert_eq!(g.focus(&shelves), Some((0, 2)));
    }

    #[test]
    fn rows_that_shrink_keep_the_focus_inside_them() {
        let mut g = Grid::new();
        let many = vec![shelf("a", 9), shelf("b", 9), shelf("c", 9)];
        g.up_down(&many, true, 0);
        g.up_down(&many, true, 0);
        for _ in 0..6 {
            g.left_right(&many, true, 0);
        }
        let fewer = vec![shelf("a", 9), shelf("c", 2)];
        g.settle(&fewer);
        assert_eq!(g.focus(&fewer), Some((1, 1)));
        assert_eq!(g.focus(&[]), None);
    }

    #[test]
    fn the_rows_drawn_are_the_focused_one_and_the_one_under_it() {
        let mut g = Grid::new();
        assert_eq!(g.rows_drawn(6, 0), 0..2);
        let shelves: Vec<Shelf> = (0..6).map(|k| shelf(&k.to_string(), 3)).collect();
        g.up_down(&shelves, true, 0);
        g.up_down(&shelves, true, 0);
        assert_eq!(g.rows_drawn(6, 100_000), 2..4);
        assert_eq!(g.rows_drawn(3, 100_000), 2..3);
    }
}
