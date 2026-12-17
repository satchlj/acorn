//! The paragraph element: paints a [`Paragraph`] with its pills, highlights, selection and
//! atoms, and handles selection drags, link hovers and clicks, and badge clicks.

use std::{
    cell::RefCell,
    collections::BTreeMap,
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

/// What a drag extends a selection by: letters, or after a double or triple click, whole
/// words or paragraphs.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Unit {
    #[default]
    Char,
    Word,
    Para,
}

/// Where a right-click on text landed: its position, and the link under it.
#[derive(Clone, Debug)]
pub struct ContextHit {
    pub pos: Pos,
    pub link: Option<Arc<str>>,
}

/// Painted paragraphs a selection keeps for copying, past which it forgets those outside it.
const KEEP_PARAS: usize = 4096;

/// A selection across paragraphs, shared by every paragraph of a list.
///
/// A drag selects letters, a double click a word and a triple click a paragraph (a drag
/// after either goes on by words or paragraphs), Shift-click extends. The paragraphs painted
/// with it are kept, so [`Selection::text`] copies a selection that runs off screen.
#[derive(Default)]
pub struct Selection {
    pub anchor: Option<Pos>,
    pub head: Option<Pos>,
    pub dragging: bool,
    unit: Unit,
    /// The word or paragraph a double or triple click selected, which a drag keeps.
    origin: Option<(Pos, Pos)>,
    paras: BTreeMap<(u64, usize), Rc<Paragraph>>,
    /// The last right-click on text: for a context menu to [`take`](Option::take) as it opens.
    pub context: Option<ContextHit>,
}

impl Selection {
    /// A selection from `anchor` to `head`.
    pub fn between(anchor: Pos, head: Pos) -> Self {
        Self { anchor: Some(anchor), head: Some(head), ..Default::default() }
    }

    pub fn ordered(&self) -> Option<(Pos, Pos)> {
        let (a, h) = (self.anchor?, self.head?);
        Some(if a <= h { (a, h) } else { (h, a) })
    }

    pub fn is_empty(&self) -> bool {
        self.ordered().is_none_or(|(a, b)| a == b)
    }

    /// Selects nothing.
    pub fn clear(&mut self) {
        self.anchor = None;
        self.head = None;
        self.dragging = false;
        self.unit = Unit::Char;
        self.origin = None;
    }

    /// Selects nothing and forgets the paragraphs painted so far: for when the list shows
    /// other items (another chat), whose keys would mean something else.
    pub fn reset(&mut self) {
        self.clear();
        self.paras.clear();
        self.context = None;
    }

    /// Whether `p` lies inside the selection.
    pub fn contains(&self, p: Pos) -> bool {
        self.ordered().is_some_and(|(a, b)| a != b && a <= p && p <= b)
    }

    /// Whether the selection covers any text of item `msg`.
    pub fn touches(&self, msg: u64) -> bool {
        self.ordered().is_some_and(|(a, b)| a != b && a.msg <= msg && msg <= b.msg)
    }

    /// Selects all the text of item `msg`, as far as it has been painted. False if none has.
    pub fn select_item(&mut self, msg: u64) -> bool {
        let of = || self.paras.range((msg, 0)..=(msg, usize::MAX));
        let (Some(first), Some((last, len))) = (of().next().map(|(k, _)| k.1), of().next_back().map(|(k, p)| (k.1, p.text.len())))
        else {
            return false;
        };
        self.clear();
        self.anchor = Some(Pos { msg, para: first, byte: 0 });
        self.head = Some(Pos { msg, para: last, byte: len });
        true
    }

    /// The selected text as it should be copied (atoms as their copy text, paragraphs on
    /// lines of their own), or `None` when nothing is selected.
    pub fn text(&self) -> Option<String> {
        let (a, b) = self.ordered().filter(|(a, b)| a != b)?;
        let mut out: Vec<String> = Vec::new();
        for (&(msg, para), p) in self.paras.range((a.msg, a.para)..=(b.msg, b.para)) {
            if let Some(r) = self.range_in(msg, para, p.text.len()) {
                out.push(crate::paragraph::copy_text(p, r));
            }
        }
        let text = out.join("\n");
        (!text.trim().is_empty()).then_some(text)
    }

    fn remember(&mut self, msg: u64, para: usize, p: &Rc<Paragraph>) {
        match self.paras.get(&(msg, para)) {
            Some(q) if Rc::ptr_eq(q, p) => return,
            _ => {}
        }
        if self.paras.len() >= KEEP_PARAS {
            let sel = self.ordered();
            self.paras.retain(|&(m, _), _| sel.is_some_and(|(a, b)| a.msg <= m && m <= b.msg));
        }
        self.paras.insert((msg, para), p.clone());
    }

    /// A press at `p` in `para`: `clicks` 2 selects the word there, 3 the paragraph.
    fn press(&mut self, p: Pos, para: &Paragraph, clicks: usize, shift: bool) {
        let unit = match clicks {
            2 => Unit::Word,
            n if n >= 3 => Unit::Para,
            _ => Unit::Char,
        };
        self.dragging = true;
        if unit == Unit::Char {
            if !shift || self.anchor.is_none() {
                self.anchor = Some(p);
                self.unit = Unit::Char;
                self.origin = None;
            }
            self.extend(p, para);
            return;
        }
        let r = unit_at(unit, para, p.byte);
        let (s, e) = (Pos { byte: r.start, ..p }, Pos { byte: r.end, ..p });
        self.unit = unit;
        self.origin = Some((s, e));
        self.anchor = Some(s);
        self.head = Some(e);
    }

    /// Moves the head to `p` in `para`, by the unit the press chose.
    fn extend(&mut self, p: Pos, para: &Paragraph) {
        match (self.unit, self.origin) {
            (Unit::Char, _) | (_, None) => self.head = Some(p),
            (unit, Some((s, e))) => {
                let r = unit_at(unit, para, p.byte);
                if p < s {
                    self.anchor = Some(e);
                    self.head = Some(Pos { byte: r.start, ..p });
                } else {
                    self.anchor = Some(s);
                    self.head = Some(Pos { byte: r.end.max(p.byte), ..p });
                }
            }
        }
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

/// What a double (`Word`) or triple (`Para`) click at byte `ix` selects. An atom (a formula,
/// an emoji) is a word of its own; a word runs over letters, digits and `_'’`.
fn unit_at(unit: Unit, para: &Paragraph, ix: usize) -> Range<usize> {
    let text = para.text.as_ref();
    let len = text.len();
    if unit == Unit::Para {
        return 0..len;
    }
    let ix = ix.min(len);
    if let Some(a) = para.atoms.iter().find(|a| a.range.contains(&ix) && !matches!(a.kind, AtomKind::Pad)) {
        return a.range.clone();
    }
    let in_atom = |i: usize| para.atoms.iter().any(|a| a.range.contains(&i));
    #[derive(PartialEq)]
    enum Class {
        Word,
        Space,
        Other(char),
    }
    let class = |c: char| {
        if c.is_alphanumeric() || matches!(c, '_' | '\'' | '’') {
            Class::Word
        } else if c.is_whitespace() || c == '\u{2060}' {
            Class::Space
        } else {
            Class::Other(c)
        }
    };
    // The letter under the pointer: the one before it at the end of the text.
    let (at, c) = match text[ix..].chars().next() {
        Some(c) => (ix, c),
        None => match text[..ix].char_indices().next_back() {
            Some(x) => x,
            None => return ix..ix,
        },
    };
    let k = class(c);
    let mut start = at;
    for (i, c) in text[..at].char_indices().rev() {
        if class(c) != k || in_atom(i) {
            break;
        }
        start = i;
    }
    let after = at + c.len_utf8();
    let mut end = after;
    for (i, c) in text[after..].char_indices() {
        if class(c) != k || in_atom(after + i) {
            break;
        }
        end = after + i + c.len_utf8();
    }
    start..end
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
        selection.borrow_mut().remember(msg, para_ix, &para);
        {
            let selection = selection.clone();
            let layout = layout.clone();
            let hitbox = hitbox.clone();
            let para = para.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                if !hitbox.is_hovered(window) {
                    return;
                }
                let p = Pos { msg, para: para_ix, byte: hit(&layout, e.position) };
                match (phase, e.button) {
                    (DispatchPhase::Bubble, MouseButton::Left) => {
                        selection.borrow_mut().press(p, &para, e.click_count, e.modifiers.shift);
                        window.refresh();
                    }
                    // Before the menu the app opens on the way back out.
                    (DispatchPhase::Capture, MouseButton::Right) => {
                        selection.borrow_mut().context = Some(ContextHit { pos: p, link: link_at(&para, &layout, e.position) });
                    }
                    _ => {}
                }
            });
        }
        {
            let selection = selection.clone();
            let layout = layout.clone();
            let para = para.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble || !selection.borrow().dragging {
                    return;
                }
                // Accept moves anywhere in this paragraph's horizontal band, so dragging
                // through gutters and gaps still extends the selection.
                if e.position.y >= bounds.top() && e.position.y < bounds.bottom() {
                    let p = Pos { msg, para: para_ix, byte: hit(&layout, e.position) };
                    selection.borrow_mut().extend(p, &para);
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

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui_kit::{black, font};

    use super::{Pos, Selection, Unit, unit_at};
    use crate::paragraph::{Builder, Paragraph, run};

    fn para(text: &str) -> Paragraph {
        let mut b = Builder::new(14.);
        b.push(text, run(font("Figtree"), black()));
        b.finish(20.)
    }

    fn word(text: &str, ix: usize) -> &str {
        &text[unit_at(Unit::Word, &para(text), ix)]
    }

    #[test]
    fn double_click_takes_the_word_or_the_gap() {
        let t = "it's a well-made día, ok…";
        assert_eq!(word(t, 1), "it's");
        assert_eq!(word(t, 4), " ");
        assert_eq!(word(t, 8), "well");
        assert_eq!(word(t, 11), "-");
        assert_eq!(word(t, 17), "día");
        assert_eq!(word(t, t.len()), "…");
    }

    #[test]
    fn copies_across_items_and_paragraphs() {
        let mut s = Selection::default();
        let (a, b, c) = (Rc::new(para("one two")), Rc::new(para("three")), Rc::new(para("four five")));
        s.remember(1, 0, &a);
        s.remember(1, 1, &b);
        s.remember(2, 0, &c);
        s.anchor = Some(Pos { msg: 1, para: 0, byte: 4 });
        s.head = Some(Pos { msg: 2, para: 0, byte: 4 });
        assert_eq!(s.text().as_deref(), Some("two\nthree\nfour"));
        assert!(s.select_item(1));
        assert_eq!(s.text().as_deref(), Some("one two\nthree"));
        assert!(s.touches(1) && !s.touches(2));
        s.clear();
        assert_eq!(s.text(), None);
    }

    #[test]
    fn a_drag_after_a_double_click_goes_by_words() {
        let p = para("alpha beta gamma");
        let mut s = Selection::default();
        let at = |byte| Pos { msg: 0, para: 0, byte };
        s.press(at(7), &p, 2, false);
        assert_eq!(s.ordered(), Some((at(6), at(10))));
        s.extend(at(12), &p);
        assert_eq!(s.ordered(), Some((at(6), at(16))));
        s.extend(at(1), &p);
        assert_eq!(s.ordered(), Some((at(0), at(10))));
    }
}

#[cfg(test)]
mod gesture_tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui::{Context, IntoElement, Modifiers, MouseButton, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, point, px};
    use gpui_kit::{black, font};

    use super::{RichColors, RichText, Selection};
    use crate::paragraph::{Builder, run};

    struct View(Rc<RefCell<Selection>>);

    impl Render for View {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let mut b = Builder::new(14.);
            b.push("alpha beta gamma", run(font("Figtree"), black()));
            let colors = RichColors {
                fg: black(),
                link: black(),
                selection: black(),
                passage: black(),
                border: black(),
                badge_bg: black(),
                badge_mine_bg: black(),
                badge_mine_border: black(),
                badge_font: "Figtree".into(),
            };
            div().w(px(400.)).h(px(40.)).child(RichText::new(Rc::new(b.finish(20.)), Rc::new(colors)).selection(self.0.clone(), 7, 0))
        }
    }

    #[gpui::test]
    fn double_click_selects_a_word_and_right_click_records_where(cx: &mut TestAppContext) {
        let sel = Rc::new(RefCell::new(Selection::default()));
        let s2 = sel.clone();
        let (_, cx) = cx.add_window_view(move |_, _| View(s2.clone()));
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        let at = point(px(2.), px(10.));
        cx.simulate_click(at, Modifiers::default());
        assert!(sel.borrow().is_empty());
        cx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 2, first_mouse: false });
        cx.simulate_event(gpui::MouseUpEvent { position: at, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 2 });
        assert_eq!(sel.borrow().text().as_deref(), Some("alpha"));
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        let hit = sel.borrow_mut().context.take().expect("a right-click on text is recorded");
        assert_eq!((hit.pos.msg, hit.pos.para), (7, 0));
        assert!(hit.link.is_none());
        // The selection survives the right-click, for the menu's Copy.
        assert_eq!(sel.borrow().text().as_deref(), Some("alpha"));
    }
}
