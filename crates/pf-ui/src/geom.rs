//! Rectangles and layout helpers, in logical pixels.

use glam::{Vec2, vec2};

/// Axis-aligned rectangle with the origin at the top-left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Shorthand for [`Rect::new`].
pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

/// A point of a rectangle that something is aligned to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    /// Position as a fraction of the rectangle's width and height.
    pub const fn factor(self) -> Vec2 {
        let (x, y) = match self {
            Anchor::TopLeft => (0.0, 0.0),
            Anchor::Top => (0.5, 0.0),
            Anchor::TopRight => (1.0, 0.0),
            Anchor::Left => (0.0, 0.5),
            Anchor::Center => (0.5, 0.5),
            Anchor::Right => (1.0, 0.5),
            Anchor::BottomLeft => (0.0, 1.0),
            Anchor::Bottom => (0.5, 1.0),
            Anchor::BottomRight => (1.0, 1.0),
        };
        Vec2::new(x, y)
    }
}

/// Scrolling or stacking direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    #[default]
    Vertical,
}

impl Axis {
    pub fn of(self, v: Vec2) -> f32 {
        match self {
            Axis::Horizontal => v.x,
            Axis::Vertical => v.y,
        }
    }

    pub fn cross(self) -> Axis {
        match self {
            Axis::Horizontal => Axis::Vertical,
            Axis::Vertical => Axis::Horizontal,
        }
    }
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn from_min_max(min: Vec2, max: Vec2) -> Self {
        Self::new(
            min.x,
            min.y,
            (max.x - min.x).max(0.0),
            (max.y - min.y).max(0.0),
        )
    }

    pub fn from_center(center: Vec2, size: Vec2) -> Self {
        Self::new(
            center.x - size.x * 0.5,
            center.y - size.y * 0.5,
            size.x,
            size.y,
        )
    }

    pub fn min(self) -> Vec2 {
        vec2(self.x, self.y)
    }

    pub fn max(self) -> Vec2 {
        vec2(self.right(), self.bottom())
    }

    pub fn size(self) -> Vec2 {
        vec2(self.w, self.h)
    }

    pub fn center(self) -> Vec2 {
        vec2(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn is_empty(self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    pub fn contains(self, p: Vec2) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.right() && p.y < self.bottom()
    }

    pub fn intersects(self, other: Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    /// Common area; empty when the rectangles do not overlap.
    pub fn intersect(self, other: Rect) -> Rect {
        Self::from_min_max(self.min().max(other.min()), self.max().min(other.max()))
    }

    /// Smallest rectangle containing both.
    pub fn union(self, other: Rect) -> Rect {
        Self::from_min_max(self.min().min(other.min()), self.max().max(other.max()))
    }

    /// Distance from a point to the rectangle; zero inside.
    pub fn distance(self, p: Vec2) -> f32 {
        (p - p.clamp(self.min(), self.max())).length()
    }

    pub fn translate(self, by: Vec2) -> Rect {
        Self {
            x: self.x + by.x,
            y: self.y + by.y,
            ..self
        }
    }

    /// Shrinks every side. The result never has a negative size.
    pub fn inset(self, d: f32) -> Rect {
        self.inset_xy(d, d)
    }

    pub fn inset_xy(self, dx: f32, dy: f32) -> Rect {
        self.inset_ltrb(dx, dy, dx, dy)
    }

    pub fn inset_ltrb(self, left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        let w = self.w - left - right;
        let h = self.h - top - bottom;
        // A side that is over-consumed collapses to its middle.
        let x = if w < 0.0 {
            self.x + (left + self.w - right) * 0.5
        } else {
            self.x + left
        };
        let y = if h < 0.0 {
            self.y + (top + self.h - bottom) * 0.5
        } else {
            self.y + top
        };
        Rect::new(x, y, w.max(0.0), h.max(0.0))
    }

    pub fn expand(self, d: f32) -> Rect {
        Rect::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }

    /// Grows around the centre until both sides reach `min`.
    pub fn at_least(self, min: f32) -> Rect {
        Rect::from_center(self.center(), self.size().max(Vec2::splat(min)))
    }

    /// Places a box of `size` against an anchor point of this rectangle.
    pub fn place(self, anchor: Anchor, size: Vec2) -> Rect {
        let pos = self.min() + (self.size() - size) * anchor.factor();
        Rect::new(pos.x, pos.y, size.x, size.y)
    }

    /// Centres a box, shrinking it when it does not fit.
    pub fn center_fit(self, size: Vec2) -> Rect {
        self.place(Anchor::Center, size.min(self.size()))
    }

    /// Largest centred square.
    pub fn square(self) -> Rect {
        self.place(Anchor::Center, Vec2::splat(self.w.min(self.h)))
    }

    /// Moves the rectangle the least needed to lie inside `bounds`.
    pub fn clamp_into(self, bounds: Rect) -> Rect {
        let x = self.x.min(bounds.right() - self.w).max(bounds.x);
        let y = self.y.min(bounds.bottom() - self.h).max(bounds.y);
        Rect { x, y, ..self }
    }

    /// Removes a strip from the left and returns it.
    pub fn cut_left(&mut self, w: f32) -> Rect {
        let w = w.clamp(0.0, self.w.max(0.0));
        let cut = Rect { w, ..*self };
        self.x += w;
        self.w -= w;
        cut
    }

    /// Removes a strip from the right and returns it.
    pub fn cut_right(&mut self, w: f32) -> Rect {
        let w = w.clamp(0.0, self.w.max(0.0));
        self.w -= w;
        Rect {
            x: self.right(),
            w,
            ..*self
        }
    }

    /// Removes a strip from the top and returns it.
    pub fn cut_top(&mut self, h: f32) -> Rect {
        let h = h.clamp(0.0, self.h.max(0.0));
        let cut = Rect { h, ..*self };
        self.y += h;
        self.h -= h;
        cut
    }

    /// Removes a strip from the bottom and returns it.
    pub fn cut_bottom(&mut self, h: f32) -> Rect {
        let h = h.clamp(0.0, self.h.max(0.0));
        self.h -= h;
        Rect {
            y: self.bottom(),
            h,
            ..*self
        }
    }

    /// Splits into `n` equal columns.
    pub fn columns(self, n: usize, gap: f32) -> impl Iterator<Item = Rect> {
        let w = ((self.w - gap * n.saturating_sub(1) as f32) / n.max(1) as f32).max(0.0);
        (0..n).map(move |i| Rect::new(self.x + i as f32 * (w + gap), self.y, w, self.h))
    }

    /// Splits into `n` equal rows.
    pub fn rows(self, n: usize, gap: f32) -> impl Iterator<Item = Rect> {
        let h = ((self.h - gap * n.saturating_sub(1) as f32) / n.max(1) as f32).max(0.0);
        (0..n).map(move |i| Rect::new(self.x, self.y + i as f32 * (h + gap), self.w, h))
    }

    /// Splits horizontally in proportion to `weights`.
    pub fn columns_weighted(self, weights: &[f32], gap: f32) -> Vec<Rect> {
        let total: f32 = weights.iter().sum();
        let space = (self.w - gap * weights.len().saturating_sub(1) as f32).max(0.0);
        let mut x = self.x;
        weights
            .iter()
            .map(|weight| {
                let w = if total > 0.0 {
                    space * weight / total
                } else {
                    0.0
                };
                let cell = Rect::new(x, self.y, w, self.h);
                x += w + gap;
                cell
            })
            .collect()
    }

    /// Lays out boxes of known sizes one after another from the left.
    pub fn row(self, gap: f32) -> Stack {
        Stack {
            rest: self,
            gap,
            axis: Axis::Horizontal,
        }
    }

    /// Lays out boxes of known sizes one after another from the top.
    pub fn column(self, gap: f32) -> Stack {
        Stack {
            rest: self,
            gap,
            axis: Axis::Vertical,
        }
    }

    /// Grid with a fixed number of columns.
    pub fn grid(self, columns: usize, cell_h: f32, gap: f32) -> Grid {
        let columns = columns.max(1);
        let cell_w = ((self.w - gap * (columns - 1) as f32) / columns as f32).max(0.0);
        Grid {
            origin: self.min(),
            columns,
            cell: vec2(cell_w, cell_h),
            gap,
        }
    }

    /// Grid with as many columns at least `min_w` wide as fit. `aspect` is the
    /// cell height divided by its width.
    pub fn grid_auto(self, min_w: f32, aspect: f32, gap: f32) -> Grid {
        let columns = ((self.w + gap) / (min_w + gap).max(1.0)).floor().max(1.0) as usize;
        let mut grid = self.grid(columns, 0.0, gap);
        grid.cell.y = grid.cell.x * aspect;
        grid
    }
}

/// Cursor that hands out consecutive boxes. See [`Rect::row`].
#[derive(Clone, Copy, Debug)]
pub struct Stack {
    rest: Rect,
    gap: f32,
    axis: Axis,
}

impl Stack {
    /// Next box, `len` long along the stacking direction.
    pub fn next(&mut self, len: f32) -> Rect {
        match self.axis {
            Axis::Horizontal => {
                let cell = self.rest.cut_left(len);
                self.rest.cut_left(self.gap);
                cell
            }
            Axis::Vertical => {
                let cell = self.rest.cut_top(len);
                self.rest.cut_top(self.gap);
                cell
            }
        }
    }

    /// Next box taken from the far end.
    pub fn next_back(&mut self, len: f32) -> Rect {
        match self.axis {
            Axis::Horizontal => {
                let cell = self.rest.cut_right(len);
                self.rest.cut_right(self.gap);
                cell
            }
            Axis::Vertical => {
                let cell = self.rest.cut_bottom(len);
                self.rest.cut_bottom(self.gap);
                cell
            }
        }
    }

    pub fn space(&mut self, len: f32) {
        match self.axis {
            Axis::Horizontal => self.rest.cut_left(len),
            Axis::Vertical => self.rest.cut_top(len),
        };
    }

    /// Everything not handed out yet.
    pub fn rest(&self) -> Rect {
        self.rest
    }
}

/// Uniform grid filled row by row.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    origin: Vec2,
    pub columns: usize,
    pub cell: Vec2,
    pub gap: f32,
}

impl Grid {
    pub fn cell(&self, index: usize) -> Rect {
        let col = (index % self.columns) as f32;
        let row = (index / self.columns) as f32;
        let pos = self.origin + vec2(col, row) * (self.cell + Vec2::splat(self.gap));
        Rect::new(pos.x, pos.y, self.cell.x, self.cell.y)
    }

    /// Height needed for `count` cells.
    pub fn height(&self, count: usize) -> f32 {
        let rows = count.div_ceil(self.columns) as f32;
        (rows * (self.cell.y + self.gap) - self.gap).max(0.0)
    }
}

/// Distances from the screen edges, for display cut-outs and rounded corners.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutting_partitions_the_rect() {
        let mut r = rect(10.0, 20.0, 100.0, 50.0);
        assert_eq!(r.cut_left(30.0), rect(10.0, 20.0, 30.0, 50.0));
        assert_eq!(r.cut_right(20.0), rect(90.0, 20.0, 20.0, 50.0));
        assert_eq!(r.cut_top(10.0), rect(40.0, 20.0, 50.0, 10.0));
        assert_eq!(r.cut_bottom(15.0), rect(40.0, 55.0, 50.0, 15.0));
        assert_eq!(r, rect(40.0, 30.0, 50.0, 25.0));
        // Cutting more than there is takes what is left.
        assert_eq!(r.cut_left(500.0).w, 50.0);
        assert!(r.is_empty());
    }

    #[test]
    fn inset_never_goes_negative() {
        let r = rect(0.0, 0.0, 10.0, 40.0).inset(8.0);
        assert_eq!(r, rect(5.0, 8.0, 0.0, 24.0));
    }

    #[test]
    fn columns_and_rows_fill_exactly() {
        let r = rect(0.0, 0.0, 110.0, 50.0);
        let cols: Vec<_> = r.columns(3, 10.0).collect();
        assert_eq!(cols.len(), 3);
        assert!((cols[2].right() - 110.0).abs() < 1e-4);
        assert!((cols[1].x - cols[0].right() - 10.0).abs() < 1e-4);
        assert_eq!(r.rows(2, 10.0).nth(1), Some(rect(0.0, 30.0, 110.0, 20.0)));
        assert_eq!(r.columns(0, 10.0).count(), 0);
        let weighted = r.columns_weighted(&[1.0, 3.0], 10.0);
        assert_eq!(
            weighted,
            [rect(0.0, 0.0, 25.0, 50.0), rect(35.0, 0.0, 75.0, 50.0)]
        );
    }

    #[test]
    fn placing() {
        let r = rect(0.0, 0.0, 100.0, 100.0);
        assert_eq!(
            r.place(Anchor::BottomRight, vec2(20.0, 10.0)),
            rect(80.0, 90.0, 20.0, 10.0)
        );
        assert_eq!(
            r.place(Anchor::Top, vec2(20.0, 10.0)),
            rect(40.0, 0.0, 20.0, 10.0)
        );
        assert_eq!(
            r.center_fit(vec2(200.0, 10.0)),
            rect(0.0, 45.0, 100.0, 10.0)
        );
        let outside = rect(95.0, -5.0, 20.0, 20.0);
        assert_eq!(outside.clamp_into(r), rect(80.0, 0.0, 20.0, 20.0));
    }

    #[test]
    fn nothing_can_be_cut_from_less_than_nothing() {
        // A margin may be wider than a window that is being closed.
        let mut r = rect(0.0, 0.0, 1.0, 1.0).inset(12.0);
        for cut in [
            r.cut_left(5.0),
            r.cut_right(5.0),
            r.cut_top(5.0),
            r.cut_bottom(5.0),
        ] {
            assert!(cut.w <= 0.0 || cut.h <= 0.0);
        }
    }

    #[test]
    fn grid_wraps() {
        let grid = rect(0.0, 0.0, 320.0, 0.0).grid_auto(90.0, 1.0, 10.0);
        assert_eq!(grid.columns, 3);
        assert_eq!(grid.cell(4), rect(110.0, 110.0, 100.0, 100.0));
        assert_eq!(grid.height(4), 210.0);
        assert_eq!(grid.height(0), 0.0);
    }

    #[test]
    fn stack_uses_both_ends() {
        let mut row = rect(0.0, 0.0, 100.0, 20.0).row(5.0);
        assert_eq!(row.next(20.0).x, 0.0);
        assert_eq!(row.next_back(10.0).x, 90.0);
        assert_eq!(row.rest(), rect(25.0, 0.0, 60.0, 20.0));
    }

    #[test]
    fn disjoint_intersection_is_empty() {
        let a = rect(0.0, 0.0, 10.0, 10.0);
        let b = rect(20.0, 20.0, 5.0, 5.0);
        assert!(a.intersect(b).is_empty());
        assert!(!a.intersects(b));
        assert_eq!(a.union(b), rect(0.0, 0.0, 25.0, 25.0));
    }
}
