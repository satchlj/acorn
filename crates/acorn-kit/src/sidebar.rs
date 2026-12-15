//! A sidebar beside the window's main column: dragging its right edge resizes it (a
//! double-click puts the default width back), dragging past its minimum hides it (and back
//! out in the same drag keeps it), and a window too narrow for it hides it until it's toggled
//! open over the content. First made for Puzil.
//!
//! The app owns a [`SidebarWidth`] and, if it wants the narrow-window behaviour, a
//! [`SidebarShown`]. It puts [`resize_edge`] on the sidebar's right edge and follows the drag
//! from an element that outlives the sidebar (the window's root), since the drag can hide it:
//!
//! ```ignore
//! root.on_drag_move::<sidebar::Resize>(cx.listener(|this, e: &DragMoveEvent<sidebar::Resize>, _, cx| {
//!     let hide = this.width.drag_to(f32::from(e.event.position.x) - left_of_sidebar);
//!     this.shown.set_hidden(hide);
//!     cx.notify();
//! }))
//! ```
//!
//! and calls [`SidebarWidth::end_drag`] when no drag is active to learn when to save.

use gpui_kit::*;

/// The drag that resizes the sidebar.
pub struct Resize;

/// What a drag ghost shows for [`Resize`]: nothing (the sidebar's edge is what moves).
struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The sidebar's sizes.
#[derive(Clone, Copy, Debug)]
pub struct Widths {
    pub default: f32,
    pub min: f32,
    pub max: f32,
    /// Let go narrower than this and the sidebar hides.
    pub hide_below: f32,
}

/// The sidebar's width, and where a drag of its edge began.
#[derive(Clone, Debug)]
pub struct SidebarWidth {
    widths: Widths,
    width: f32,
    /// The width when the current edge drag began, to come back to if it hides the sidebar.
    drag_from: Option<f32>,
}

impl SidebarWidth {
    /// At a saved width (none: the default), kept within the sizes.
    pub fn new(widths: Widths, saved: Option<f32>) -> Self {
        let width = saved.unwrap_or(widths.default).clamp(widths.min, widths.max);
        Self { widths, width, drag_from: None }
    }

    pub fn get(&self) -> f32 {
        self.width
    }

    /// The width to save: none while it's the default.
    pub fn saved(&self) -> Option<f32> {
        (self.width != self.widths.default).then_some(self.width)
    }

    /// Follows a drag of the edge to `width` (the pointer's distance from the sidebar's left
    /// edge). Returns whether the sidebar should be hidden: past the hiding point it goes, at
    /// the width the drag began with, and dragging back out brings it back.
    pub fn drag_to(&mut self, width: f32) -> bool {
        let from = *self.drag_from.get_or_insert(self.width);
        if width < self.widths.hide_below {
            self.width = from;
            return true;
        }
        self.width = width.clamp(self.widths.min, self.widths.max).round();
        false
    }

    /// Call when no drag is active (in `render`, with `!cx.has_active_drag()`): whether a drag
    /// just ended, so the width and visibility are worth saving.
    pub fn end_drag(&mut self) -> bool {
        self.drag_from.take().is_some()
    }

    /// Back to the default width (the edge's double-click).
    pub fn reset(&mut self) {
        self.width = self.widths.default;
    }
}

/// Whether the sidebar shows: the user's choice, except that a window narrower than
/// `narrow_below` hides it, and toggling it then opens it over the content until the window
/// widens or it's toggled again.
#[derive(Clone, Debug)]
pub struct SidebarShown {
    hidden: bool,
    narrow_below: Option<f32>,
    narrow: bool,
    peek: bool,
}

impl SidebarShown {
    pub fn new(hidden: bool, narrow_below: Option<f32>) -> Self {
        Self { hidden, narrow_below, narrow: false, peek: false }
    }

    /// Call with the window's width on each render.
    pub fn fit(&mut self, window_width: f32) {
        let narrow = self.narrow_below.is_some_and(|w| window_width < w);
        if narrow != self.narrow {
            self.narrow = narrow;
            self.peek = false;
        }
    }

    pub fn shown(&self) -> bool {
        if self.narrow { self.peek } else { !self.hidden }
    }

    /// Whether it's open over the content in a narrow window (not beside it).
    pub fn peeking(&self) -> bool {
        self.narrow && self.peek
    }

    /// The user's own choice, to save.
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// Shows or hides it. Returns whether the user's choice changed (and is worth saving).
    pub fn toggle(&mut self) -> bool {
        let hide = self.shown();
        self.set_hidden(hide)
    }

    /// Shows or hides it (as a drag of its edge does). Returns whether the user's choice
    /// changed.
    pub fn set_hidden(&mut self, hide: bool) -> bool {
        if self.narrow {
            self.peek = !hide;
            return false;
        }
        let changed = self.hidden != hide;
        self.hidden = hide;
        changed
    }
}

/// The sidebar's draggable right edge, for a `relative` sidebar. Chain `on_mouse_down` for the
/// double-click that resets the width.
pub fn resize_edge(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(5.))
        .occlude()
        .cursor_col_resize()
        .on_drag(Resize, |_, _, _, cx| cx.new(|_| NoGhost))
}

#[cfg(test)]
mod tests {
    use super::{SidebarShown, SidebarWidth, Widths};

    const W: Widths = Widths { default: 240., min: 200., max: 420., hide_below: 120. };

    #[test]
    fn dragging_past_the_minimum_hides_and_back_out_keeps_it() {
        let mut w = SidebarWidth::new(W, Some(300.));
        assert!(!w.drag_to(250.));
        assert_eq!(w.get(), 250.);
        assert!(!w.drag_to(150.));
        assert_eq!(w.get(), 200.);
        assert!(w.drag_to(100.));
        assert_eq!(w.get(), 300., "hidden at the width the drag began with");
        assert!(!w.drag_to(260.));
        assert!(w.end_drag());
        assert!(!w.end_drag());
        assert_eq!(w.saved(), Some(260.));
        w.reset();
        assert_eq!(w.saved(), None);
    }

    #[test]
    fn a_narrow_window_hides_it_until_toggled() {
        let mut s = SidebarShown::new(false, Some(640.));
        s.fit(800.);
        assert!(s.shown());
        s.fit(500.);
        assert!(!s.shown());
        assert!(!s.toggle(), "peeking isn't the user's choice");
        assert!(s.shown() && s.peeking());
        s.fit(800.);
        assert!(s.shown() && !s.peeking());
        assert!(s.toggle());
        assert!(s.hidden());
    }
}
