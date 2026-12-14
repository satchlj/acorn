//! The paragraph element: paints a [`Paragraph`] with its pills, highlights, selection and
//! atoms, and handles selection drags, link hovers and clicks, and badge clicks.

use std::{
    cell::RefCell,
    ops::Range,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use gpui_kit::*;

use crate::paragraph::{AtomKind, Paragraph};

/// Link target of a user mention: this prefix, then the user's id. Not a real URL; the
/// app's link handler opens the person for it.
pub const USER_LINK: &str = "acorn-user:";

/// Position inside a whole list of paragraphs: (item, paragraph index, byte offset). `msg`
/// is any key that orders the list's items (a message id, a row number).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Pos {
    pub msg: u64,
    pub para: usize,
    pub byte: usize,
}

/// A selection across paragraphs, shared by every paragraph of a list.
#[derive(Default)]
pub struct Selection {
    pub anchor: Option<Pos>,
    pub head: Option<Pos>,
    pub dragging: bool,
}

impl Selection {
    pub fn ordered(&self) -> Option<(Pos, Pos)> {
        let (a, h) = (self.anchor?, self.head?);
        Some(if a <= h { (a, h) } else { (h, a) })
    }

    pub fn is_empty(&self) -> bool {
        self.ordered().is_none_or(|(a, b)| a == b)
    }

    /// The selected byte range within one paragraph, if any.
    pub fn range_in(&self, msg: u64, para: usize, len: usize) -> Option<Range<usize>> {
        let (s, e) = self.ordered()?;
        let here_start = Pos { msg, para, byte: 0 };
        let here_end = Pos { msg, para, byte: len };
        if e < here_start || s > here_end {
            return None;
        }
        let a = if s < here_start { 0 } else { s.byte };
        let b = if e > here_end { len } else { e.byte };
        (a < b).then_some(a..b)
    }
}

/// The colours (and badge font) the element paints with.
#[derive(Clone, Debug)]
pub struct RichColors {
    pub fg: Hsla,
    pub link: Hsla,
    pub selection: Hsla,
    /// Highlighted passages.
    pub passage: Hsla,
    pub border: Hsla,
    pub badge_bg: Hsla,
    pub badge_mine_bg: Hsla,
    pub badge_mine_border: Hsla,
    pub badge_font: SharedString,
}

impl RichColors {
    pub fn of(t: &acorn_theme::Theme) -> Self {
        Self {
            fg: t.fg,
            link: t.link,
            selection: t.selection,
            passage: t.passage,
            border: t.border,
            badge_bg: t.reaction_bg,
            badge_mine_bg: t.reaction_mine_bg,
            badge_mine_border: t.reaction_mine_border,
            badge_font: acorn_theme::UI_FONT.into(),
        }
    }
}

pub type LinkHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Called with a badge's id when it is clicked.
pub type BadgeHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

pub struct RichText {
    para: Rc<Paragraph>,
    styled: StyledText,
    msg: u64,
    para_ix: usize,
    selection: Option<Rc<RefCell<Selection>>>,
    colors: Rc<RichColors>,
    on_link: Option<LinkHandler>,
    on_badge: Option<BadgeHandler>,
}

impl RichText {
    pub fn new(para: Rc<Paragraph>, colors: Rc<RichColors>) -> Self {
        let styled = StyledText::new(para.text.clone()).with_runs(para.runs.clone());
        Self { para, styled, msg: 0, para_ix: 0, selection: None, colors, on_link: None, on_badge: None }
    }

    /// Takes part in a list-wide selection, as paragraph `para_ix` of item `msg`.
    pub fn selection(mut self, selection: Rc<RefCell<Selection>>, msg: u64, para_ix: usize) -> Self {
        self.selection = Some(selection);
        self.msg = msg;
        self.para_ix = para_ix;
        self
    }

    pub fn on_link(mut self, h: Option<LinkHandler>) -> Self {
        self.on_link = h;
        self
    }

    pub fn on_badge(mut self, h: Option<BadgeHandler>) -> Self {
        self.on_badge = h;
        self
    }
}

/// Position of `ix` with downstream affinity: at a soft-wrap boundary GPUI reports the
/// end of the previous visual line, but content starting at `ix` is drawn at the start
/// of the next one.
fn pos_downstream(layout: &TextLayout, text: &str, bounds: Bounds<Pixels>, ix: usize) -> Option<Point<Pixels>> {
    let p = layout.position_for_index(ix)?;
    let next = text[ix..].chars().next().map(|c| ix + c.len_utf8())?;
    match layout.position_for_index(next) {
        Some(q) if q.y > p.y => Some(point(bounds.left(), q.y)),
        _ => Some(p),
    }
}

/// Rectangles covering `range` across wrapped visual lines.
fn range_rects(layout: &TextLayout, text: &str, bounds: Bounds<Pixels>, range: Range<usize>) -> Vec<Bounds<Pixels>> {
    let lh = layout.line_height();
    let (Some(p0), Some(p1)) = (pos_downstream(layout, text, bounds, range.start), layout.position_for_index(range.end)) else {
        return vec![];
    };
    if p0.y == p1.y {
        return vec![Bounds::from_corners(p0, point(p1.x, p1.y + lh))];
    }
    let mut out = vec![Bounds::from_corners(p0, point(bounds.right(), p0.y + lh))];
    let mut y = p0.y + lh;
    while y < p1.y {
        out.push(Bounds::from_corners(point(bounds.left(), y), point(bounds.right(), y + lh)));
        y += lh;
    }
    out.push(Bounds::from_corners(point(bounds.left(), p1.y), point(p1.x, p1.y + lh)));
    out
}

fn hit(layout: &TextLayout, p: Point<Pixels>) -> usize {
    match layout.index_for_position(p) {
        Ok(i) | Err(i) => i,
    }
}

fn link_at(para: &Paragraph, layout: &TextLayout, p: Point<Pixels>) -> Option<Arc<str>> {
    link_ix(para, layout, p).map(|i| para.links[i].1.clone())
}

/// Which of the paragraph's links is under `p`.
fn link_ix(para: &Paragraph, layout: &TextLayout, p: Point<Pixels>) -> Option<usize> {
    // Only an exact hit counts: `Err` means the point is past the end of a line.
    let i = layout.index_for_position(p).ok()?;
    para.links.iter().position(|(r, _)| r.contains(&i))
}

/// Whether the text at byte `ix` is drawn underlined already.
fn underlined(para: &Paragraph, ix: usize) -> bool {
    let mut pos = 0;
    for r in &para.runs {
        if ix < pos + r.len {
            return r.underline.is_some();
        }
        pos += r.len;
    }
    false
}

/// The current frame of a manually painted `RenderImage`. Requests the next animation
/// frame while the window is active and motion isn't reduced.
pub fn animation_frame(img: &RenderImage, window: &Window, cx: &App) -> usize {
    let n = img.frame_count();
    if n <= 1 || cx.reduce_motion() {
        return 0;
    }
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let epoch = *EPOCH.get_or_init(Instant::now);
    let total_ms: u128 = (0..n).map(|i| Duration::from(img.delay(i)).as_millis().max(20)).sum();
    if total_ms == 0 {
        return 0;
    }
    let mut t = epoch.elapsed().as_millis() % total_ms;
    let mut frame = 0;
    for i in 0..n {
        let d = Duration::from(img.delay(i)).as_millis().max(20);
        if t < d {
            frame = i;
            break;
        }
        t -= d;
    }
    if window.is_window_active() {
        window.request_animation_frame();
    }
    frame
}
impl Element for RichText {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.styled.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.styled.prepaint(id, inspector_id, bounds, state, window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled.layout().clone();
        let para = self.para.clone();

        for (r, bg) in &para.pills {
            for b in range_rects(&layout, &para.text, bounds, r.clone()) {
                let b = Bounds::from_corners(point(b.left(), b.top() + px(1.)), point(b.right(), b.bottom() - px(1.)));
                window.paint_quad(fill(b, *bg).corner_radii(px(4.)));
            }
        }
        for r in &para.highlights {
            for b in range_rects(&layout, &para.text, bounds, r.clone()) {
                window.paint_quad(fill(b, self.colors.passage).corner_radii(px(2.)));
            }
        }
        if let Some(sel) = self.selection.as_ref().and_then(|s| s.borrow().range_in(self.msg, self.para_ix, para.text.len())) {
            for b in range_rects(&layout, &para.text, bounds, sel) {
                window.paint_quad(fill(b, self.colors.selection));
            }
        }

        self.styled.paint(id, inspector_id, bounds, state, &mut (), window, cx);

        let lh = layout.line_height();
        let mut badges: Vec<(Bounds<Pixels>, usize)> = Vec::new();
        for atom in &para.atoms {
            if matches!(atom.kind, AtomKind::Pad) {
                continue;
            }
            let Some(pos) = pos_downstream(&layout, &para.text, bounds, atom.range.start) else { continue };
            let Some(line) = layout.line_layout_for_index(atom.range.start) else { continue };
            let l = &line.unwrapped_layout;
            let baseline_y = pos.y + (lh - l.ascent - l.descent) / 2. + l.ascent;
            let b = Bounds::new(point(pos.x, baseline_y - px(atom.ascent)), size(px(atom.width), px(atom.height)));
            match &atom.kind {
                AtomKind::Svg { key, data, tint } => {
                    window.paint_svg(b, key.clone(), Some(data), TransformationMatrix::unit(), *tint, cx).ok();
                }
                AtomKind::Image(img) => {
                    let frame = animation_frame(img, window, cx);
                    window.paint_image(b, b, Corners::default(), img.clone(), frame, false).ok();
                }
                AtomKind::Badge { label, mine, id } => {
                    let t = &self.colors;
                    let border = if *mine { t.badge_mine_border } else { t.border };
                    let bg = if *mine { t.badge_mine_bg } else { t.badge_bg };
                    window.paint_quad(quad(b, px(atom.height / 2.), bg, px(1.), border, BorderStyle::Solid));
                    let run = TextRun { len: label.len(), font: font(t.badge_font.clone()), color: t.fg, background_color: None, underline: None, strikethrough: None };
                    let shaped = window.text_system().shape_line(label.clone(), px(12.), &[run], None);
                    let origin = point(b.left() + (b.size.width - shaped.width) / 2., b.top());
                    shaped.paint(origin, b.size.height, TextAlign::Left, None, window, cx).ok();
                    badges.push((b, *id));
                }
                AtomKind::Pad => {}
            }
        }

        let hovered = if hitbox.is_hovered(window) { link_ix(&para, &layout, window.mouse_position()) } else { None };
        let over_link = hovered.is_some();
        if hitbox.is_hovered(window) {
            window.set_cursor_style(if over_link { CursorStyle::PointingHand } else { CursorStyle::IBeam }, hitbox);
        }
        // The link under the pointer is underlined (not mentions: they're pills). Under its
        // glyphs on each line it covers, in the link colour.
        if let Some((r, target)) = hovered.and_then(|i| para.links.get(i))
            && !target.starts_with(USER_LINK)
            && !underlined(&para, r.start)
        {
            for b in range_rects(&layout, &para.text, bounds, r.clone()) {
                let Some(line) = layout.line_layout_for_index(hit(&layout, b.center())) else { continue };
                let l = &line.unwrapped_layout;
                let baseline = b.top() + (lh - l.ascent - l.descent) / 2. + l.ascent;
                let y = baseline + (l.descent * 0.45).max(px(1.));
                window.paint_quad(fill(Bounds::new(point(b.left(), y), size(b.size.width, px(1.))), self.colors.link));
            }
        }
        // The cursor and underline are chosen at paint, and moving within the paragraph doesn't
        // repaint: ask for a frame when the pointer crosses onto, off or between links.
        if !para.links.is_empty() {
            let (layout, para, hitbox) = (layout.clone(), para.clone(), hitbox.clone());
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let now = if hitbox.is_hovered(window) { link_ix(&para, &layout, e.position) } else { None };
                if now != hovered {
                    window.refresh();
                }
            });
        }

        // Selection anchors live in the shared model, so they survive this element unmounting.
        let (msg, para_ix) = (self.msg, self.para_ix);
        let selection = self.selection.clone().unwrap_or_default();
        {
            let selection = selection.clone();
            let layout = layout.clone();
            let hitbox = hitbox.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && hitbox.is_hovered(window) {
                    let p = Pos { msg, para: para_ix, byte: hit(&layout, e.position) };
                    let mut s = selection.borrow_mut();
                    if !e.modifiers.shift || s.anchor.is_none() {
                        s.anchor = Some(p);
                    }
                    s.head = Some(p);
                    s.dragging = true;
                    window.refresh();
                }
            });
        }
        {
            let selection = selection.clone();
            let layout = layout.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble || !selection.borrow().dragging {
                    return;
                }
                // Accept moves anywhere in this paragraph's horizontal band, so dragging
                // through gutters and gaps still extends the selection.
                if e.position.y >= bounds.top() && e.position.y < bounds.bottom() {
                    let p = Pos { msg, para: para_ix, byte: hit(&layout, e.position) };
                    selection.borrow_mut().head = Some(p);
                    window.refresh();
                }
            });
        }
        {
            let hitbox = hitbox.clone();
            let on_link = self.on_link.clone();
            let on_badge = self.on_badge.clone();
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                    return;
                }
                let clicked = {
                    let mut s = selection.borrow_mut();
                    s.dragging = false;
                    hitbox.is_hovered(window) && s.is_empty()
                };
                if !clicked {
                    return;
                }
                if let (Some(h), Some((_, id))) = (&on_badge, badges.iter().find(|(b, _)| b.contains(&e.position))) {
                    h(*id, window, cx);
                } else if let (Some(h), Some(l)) = (&on_link, link_at(&para, &layout, e.position)) {
                    h(&l, window, cx);
                }
            });
        }
    }
}
