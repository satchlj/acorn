//! A paragraph: one GPUI text layout plus inline atoms painted into reserved slots.
//!
//! An atom is a run of [`ATOM_FAMILY`](crate::ATOM_FAMILY) spacer glyphs whose advances add
//! up to an exact width; GPUI lays them out and wraps them like letters, and the element
//! paints the real content at the laid-out position.
//!
//! Each paragraph also records its *index text*, the text some other system addresses it by
//! (emoji as `:name:`, math as its TeX, nothing for padding), with a map between display
//! bytes and index-text bytes. Puzil places Overlay's inline reactions with it.

use std::{ops::Range, sync::Arc};

#[cfg(feature = "math")]
use acorn_math::Key;
use gpui_kit::*;

use crate::ATOM_FAMILY;

/// Units per em of the spacer font.
const ATOM_UPEM: f32 = 4096.;
/// Zero-width word joiner: glues pill padding to its label so they wrap together.
const WJ: &str = "\u{2060}";

pub enum AtomKind {
    /// A reserved slot that paints nothing (pill sides, room for something the app draws).
    Pad,
    /// A monochrome SVG tinted at paint time (typeset math). `key` is the atlas cache key.
    Svg { key: SharedString, data: Arc<[u8]>, tint: Hsla },
    /// A raster image (custom emoji); animated images play.
    Image(Arc<RenderImage>),
    /// A badge (an inline reaction after a passage); `id` is reported when it's clicked.
    Badge { label: SharedString, mine: bool, id: usize },
}

impl Clone for AtomKind {
    fn clone(&self) -> Self {
        match self {
            AtomKind::Pad => AtomKind::Pad,
            AtomKind::Svg { key, data, tint } => AtomKind::Svg { key: key.clone(), data: data.clone(), tint: *tint },
            AtomKind::Image(i) => AtomKind::Image(i.clone()),
            AtomKind::Badge { label, mine, id } => AtomKind::Badge { label: label.clone(), mine: *mine, id: *id },
        }
    }
}

/// Something painted into a reserved slot of the text.
#[derive(Clone)]
pub struct Atom {
    pub range: Range<usize>,
    pub kind: AtomKind,
    pub width: f32,
    pub height: f32,
    /// Distance from the atom's top to its baseline.
    pub ascent: f32,
    /// What copy puts on the clipboard for this slot.
    pub copy: String,
}

/// A piece of the paragraph: `display` bytes of `text` and `index` bytes of `index_text`.
/// Identical strings map byte for byte; anything else (an emoji glyph shown for `:name:`,
/// a formula) maps only as a whole.
#[derive(Clone, Debug)]
pub struct Seg {
    pub display: Range<usize>,
    pub index: Range<usize>,
    pub identity: bool,
}

/// A highlighted passage of a paragraph: its display range, the badges after it as
/// `(label, mine)`, and the id of the first badge (the rest count up from it).
pub type Mark = (Range<usize>, Vec<(SharedString, bool)>, usize);

pub struct Paragraph {
    pub text: SharedString,
    pub runs: Vec<TextRun>,
    pub atoms: Vec<Atom>,
    pub pills: Vec<(Range<usize>, Hsla)>,
    pub links: Vec<(Range<usize>, Arc<str>)>,
    /// Highlighted passages.
    pub highlights: Vec<Range<usize>>,
    /// The text size it was built for (atom widths are encoded at it).
    pub font_size: f32,
    pub line_height: f32,
    /// Formulas still being typeset; shown as TeX until they are ready.
    #[cfg(feature = "math")]
    pub pending: Vec<Key>,
    /// Images still loading (custom emoji); shown as `:name:` until they arrive.
    pub pending_images: Vec<String>,
    pub index_text: String,
    pub segs: Vec<Seg>,
}

/// A text run of `font` in `color`, with nothing else set.
pub fn run(font: Font, color: Hsla) -> TextRun {
    TextRun { len: 0, font, color, background_color: None, underline: None, strikethrough: None }
}

/// Builds a [`Paragraph`] piece by piece.
pub struct Builder {
    pub text: String,
    pub runs: Vec<TextRun>,
    pub atoms: Vec<Atom>,
    pub pills: Vec<(Range<usize>, Hsla)>,
    pub links: Vec<(Range<usize>, Arc<str>)>,
    #[cfg(feature = "math")]
    pub pending: Vec<Key>,
    pub pending_images: Vec<String>,
    font_size: f32,
    tallest: f32,
    index_text: String,
    segs: Vec<Seg>,
}

impl Builder {
    /// `font_size` is the text size the paragraph will be drawn at.
    pub fn new(font_size: f32) -> Self {
        Self {
            text: String::new(),
            runs: vec![],
            atoms: vec![],
            pills: vec![],
            links: vec![],
            #[cfg(feature = "math")]
            pending: vec![],
            pending_images: vec![],
            font_size,
            tallest: 0.,
            index_text: String::new(),
            segs: vec![],
        }
    }

    pub fn font_size(&self) -> f32 {
        self.font_size
    }

    /// Text shown as is; the index has the same text.
    pub fn push(&mut self, s: &str, r: TextRun) {
        self.push_as(s, r, s);
    }

    /// Text shown as `s` whose index text is `index`.
    pub fn push_as(&mut self, s: &str, r: TextRun, index: &str) {
        if s.is_empty() && index.is_empty() {
            return;
        }
        let d0 = self.text.len();
        let i0 = self.index_text.len();
        if !s.is_empty() {
            self.text.push_str(s);
            self.runs.push(TextRun { len: s.len(), ..r });
        }
        self.index_text.push_str(index);
        self.segs.push(Seg { display: d0..self.text.len(), index: i0..self.index_text.len(), identity: s == index });
    }

    /// Text that links to `target` (a URL, or an app scheme such as [`crate::element::USER_LINK`]).
    pub fn link(&mut self, range: Range<usize>, target: Arc<str>) {
        self.links.push((range, target));
    }

    /// Spacer code points for a width in px: its binary expansion in font units, with the
    /// largest glyph (2^15 units, 8 em) repeated for whatever is wider than that.
    fn spacer(&self, width_px: f32) -> String {
        let units = (width_px * ATOM_UPEM / self.font_size).round().max(1.) as u32;
        let top = char::from_u32(0xE000 + 15).unwrap();
        let rest = units % (1 << 15);
        std::iter::repeat_n(top, (units >> 15) as usize)
            .chain((0..15).filter(|k| rest & (1 << k) != 0).map(|k| char::from_u32(0xE000 + k).unwrap()))
            .collect()
    }

    /// A slot `width` px wide holding `kind`. `height` and `ascent` place it on the line
    /// (tall atoms raise the paragraph's line height); `copy` is its clipboard text and
    /// `index` its index text.
    #[allow(clippy::too_many_arguments)]
    pub fn atom(&mut self, kind: AtomKind, width: f32, height: f32, ascent: f32, copy: String, index: &str, fg: Hsla) {
        let s = self.spacer(width);
        let start = self.text.len();
        self.push_as(&s, run(font(ATOM_FAMILY), fg), index);
        self.tallest = self.tallest.max(height);
        self.atoms.push(Atom { range: start..self.text.len(), kind, width, height, ascent, copy });
    }

    /// An empty slot `w` px wide.
    pub fn pad(&mut self, w: f32, fg: Hsla) {
        self.atom(AtomKind::Pad, w, 0., 0., String::new(), "", fg);
    }

    /// A label on a rounded background that wraps as one piece.
    pub fn pill(&mut self, label: &str, index: &str, f: Font, fg: Hsla, bg: Hsla) {
        let start = self.text.len();
        self.pad(3., fg);
        self.push_as(WJ, run(font(ATOM_FAMILY), fg), "");
        self.push_as(label, run(f, fg), index);
        self.push_as(WJ, run(font(ATOM_FAMILY), fg), "");
        self.pad(3., fg);
        self.pills.push((start..self.text.len(), bg));
    }

    /// The paragraph, at least `line_height` px per line.
    pub fn finish(self, line_height: f32) -> Paragraph {
        // Tall inline atoms raise this paragraph's (uniform) line height.
        let line_height = line_height.max((self.tallest + 4.).round());
        Paragraph {
            text: self.text.into(),
            runs: self.runs,
            atoms: self.atoms,
            pills: self.pills,
            links: self.links,
            highlights: vec![],
            font_size: self.font_size,
            line_height,
            #[cfg(feature = "math")]
            pending: self.pending,
            pending_images: self.pending_images,
            index_text: self.index_text,
            segs: self.segs,
        }
    }
}

impl Paragraph {
    /// Index-text byte for a display byte. Inside a piece that maps only as a whole (an
    /// emoji, a formula), `end` picks its end rather than its start.
    pub fn display_to_index(&self, d: usize, end: bool) -> usize {
        for s in &self.segs {
            if d <= s.display.start {
                return s.index.start;
            }
            if d < s.display.end {
                return if s.identity { s.index.start + (d - s.display.start) } else if end { s.index.end } else { s.index.start };
            }
        }
        self.index_text.len()
    }

    /// Display byte for an index-text byte.
    pub fn index_to_display(&self, i: usize, end: bool) -> usize {
        for s in &self.segs {
            if i <= s.index.start {
                return s.display.start;
            }
            if i < s.index.end {
                return if s.identity { s.display.start + (i - s.index.start) } else if end { s.display.end } else { s.display.start };
            }
        }
        self.text.len()
    }

    /// A copy with passages highlighted and, after each passage that has any, a row of
    /// badges: `(display range, [(label, mine)], id of the first badge)`.
    pub fn with_marks(&self, marks: &[Mark]) -> Paragraph {
        let fg = self.runs.first().map(|r| r.color).unwrap_or_default();
        type Badges = Vec<(SharedString, bool, usize)>;
        let mut inserts: Vec<(usize, Badges)> = marks
            .iter()
            .filter(|(_, b, _)| !b.is_empty())
            .map(|(r, b, first)| (r.end, b.iter().enumerate().map(|(k, (l, m))| (l.clone(), *m, first + k)).collect()))
            .collect();
        inserts.sort_by_key(|(p, _)| *p);
        let mut ins = inserts.into_iter().peekable();
        let text = self.text.to_string();
        let mut out = Builder::new(self.font_size);
        let mut added: Vec<(usize, usize)> = Vec::new(); // (original position, bytes inserted)
        let insert = |out: &mut Builder, at: usize, badges: Badges, added: &mut Vec<(usize, usize)>| {
            let before = out.text.len();
            out.pad(4., fg);
            for (label, mine, id) in badges {
                let digits = label.chars().filter(char::is_ascii_digit).count() as f32;
                out.atom(AtomKind::Badge { label, mine, id }, 30. + 8. * digits, 18., 14., String::new(), "", fg);
                out.pad(2., fg);
            }
            added.push((at, out.text.len() - before));
        };
        let mut pos = 0;
        for r in &self.runs {
            let end = pos + r.len;
            while let Some((p, _)) = ins.peek()
                && *p < end
            {
                let (p, badges) = ins.next().unwrap();
                let p = p.max(pos);
                if p > pos {
                    out.text.push_str(&text[pos..p]);
                    out.runs.push(TextRun { len: p - pos, ..r.clone() });
                    pos = p;
                }
                insert(&mut out, p, badges, &mut added);
            }
            if end > pos {
                out.text.push_str(&text[pos..end]);
                out.runs.push(TextRun { len: end - pos, ..r.clone() });
            }
            pos = end;
        }
        for (p, badges) in ins {
            insert(&mut out, p.min(pos), badges, &mut added);
        }
        // Positions at an insertion point: a range starting there moves past the badges,
        // one ending there stays before them.
        let shift = |p: usize, after: bool| -> usize {
            p + added.iter().filter(|(q, _)| if after { *q <= p } else { *q < p }).map(|(_, n)| n).sum::<usize>()
        };
        let range = |r: &Range<usize>| shift(r.start, true)..shift(r.end, false).max(shift(r.start, true));
        for a in &self.atoms {
            out.atoms.push(Atom { range: range(&a.range), ..a.clone() });
        }
        out.atoms.sort_by_key(|a| a.range.start);
        out.pills = self.pills.iter().map(|(r, c)| (range(r), *c)).collect();
        out.links = self.links.iter().map(|(r, l)| (range(r), l.clone())).collect();
        #[cfg(feature = "math")]
        {
            out.pending = self.pending.clone();
        }
        out.pending_images = self.pending_images.clone();
        out.index_text = self.index_text.clone();
        // Split pieces at insertion points first, so text after a badge keeps its mapping.
        let cuts: Vec<usize> = added.iter().map(|(p, _)| *p).collect();
        let mut pieces: Vec<Seg> = Vec::with_capacity(self.segs.len() + cuts.len());
        for seg in &self.segs {
            let mut cur = seg.clone();
            for &p in &cuts {
                if cur.identity && p > cur.display.start && p < cur.display.end {
                    let k = p - cur.display.start;
                    pieces.push(Seg { display: cur.display.start..p, index: cur.index.start..cur.index.start + k, identity: true });
                    cur = Seg { display: p..cur.display.end, index: cur.index.start + k..cur.index.end, identity: true };
                }
            }
            pieces.push(cur);
        }
        out.segs = pieces.iter().map(|s| Seg { display: range(&s.display), index: s.index.clone(), identity: s.identity }).collect();
        out.tallest = 0.;
        let mut p = out.finish(self.line_height);
        p.highlights = marks.iter().map(|(r, _, _)| range(r)).collect();
        p
    }
}

/// Text copied for `range` of a paragraph, with atoms replaced by their copy text.
pub fn copy_text(para: &Paragraph, range: Range<usize>) -> String {
    let mut out = String::new();
    let mut i = range.start;
    for atom in &para.atoms {
        if atom.range.end <= i || atom.range.start >= range.end {
            continue;
        }
        out.push_str(&para.text[i..atom.range.start.max(i)]);
        out.push_str(&atom.copy);
        i = atom.range.end;
    }
    if i < range.end {
        out.push_str(&para.text[i..range.end]);
    }
    out.retain(|c| c != '\u{2060}');
    out
}
