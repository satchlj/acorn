//! Document inlines to [`Paragraph`]s, in the app's colours and fonts.

use std::sync::Arc;

#[cfg(feature = "math")]
use acorn_math::{Engine, MathSource};
use gpui_kit::*;

use crate::{
    doc::{Inline, MentionKind, Style},
    element::USER_LINK,
    paragraph::{AtomKind, Builder, Paragraph, run},
};

/// Math is drawn larger than the text around it, as KaTeX does (`.katex { font-size: 1.21em }`).
#[cfg(feature = "math")]
const MATH_SCALE: f32 = 1.21;

/// The colours inline content is drawn in.
#[derive(Clone, Copy, Debug)]
pub struct InlineColors {
    pub fg: Hsla,
    pub muted: Hsla,
    pub link: Hsla,
    /// Underline links all the time, in this colour (where link and text colours are close);
    /// otherwise the element underlines a link only under the pointer.
    pub link_underline: Option<Hsla>,
    /// Behind inline code, untypeset TeX and times.
    pub code_bg: Hsla,
    pub mention_fg: Hsla,
    pub mention_bg: Hsla,
    /// A mention of the reader (or of everyone).
    pub mention_me_fg: Hsla,
    pub mention_me_bg: Hsla,
}

impl InlineColors {
    pub fn of(t: &acorn_theme::Theme) -> Self {
        Self {
            fg: t.fg,
            muted: t.muted,
            link: t.link,
            link_underline: None,
            code_bg: t.code_bg,
            mention_fg: t.mention_fg,
            mention_bg: t.mention_bg,
            mention_me_fg: t.mention_me_fg,
            mention_me_bg: t.mention_me_bg,
        }
    }
}

/// Looks up an image that is already in memory.
pub type ImageLookup<'a> = &'a dyn Fn(&str) -> Option<Arc<RenderImage>>;

pub struct BuildCtx<'a> {
    pub colors: InlineColors,
    /// The proportional font family.
    pub font: SharedString,
    /// The family for inline code: usually [`crate::INLINE_MONO_FAMILY`], which matches
    /// proportional text in size.
    pub code_font: SharedString,
    /// The text size the paragraph is drawn at.
    pub font_size: f32,
    /// The minimum line height.
    pub line_height: f32,
    /// The reader's id, to pick out mentions of them.
    pub me: Option<&'a str>,
    /// Everything bold (headings, table headers).
    pub bold: bool,
    /// Text colour in place of `colors.fg`.
    pub color: Option<Hsla>,
    /// Typesets formulas; without it they show as their TeX.
    #[cfg(feature = "math")]
    pub math: Option<&'a Engine>,
    pub images: Option<ImageLookup<'a>>,
    /// Formats a [`Inline::Time`]; without it the sender's text is shown.
    pub time: Option<&'a dyn Fn(i64) -> String>,
}

impl BuildCtx<'_> {
    fn fg(&self) -> Hsla {
        self.color.unwrap_or(self.colors.fg)
    }

    fn font(&self) -> Font {
        font(self.font.clone())
    }

    /// The font for text in `s`.
    pub fn styled_font(&self, s: &Style) -> Font {
        let mut f = if s.code { font(self.code_font.clone()) } else { self.font() };
        if s.bold || self.bold {
            f.weight = FontWeight::BOLD;
        }
        if s.italic {
            f.style = FontStyle::Italic;
        }
        f
    }
}

/// One paragraph of inlines.
pub fn build(inlines: &[Inline], cx: &BuildCtx) -> Paragraph {
    let mut b = Builder::new(cx.font_size);
    push_inlines(&mut b, inlines, cx);
    b.finish(cx.line_height)
}

/// Appends inlines to a paragraph being built (so the caller can add atoms of its own).
pub fn push_inlines(b: &mut Builder, inlines: &[Inline], cx: &BuildCtx) {
    let c = &cx.colors;
    let fg = cx.fg();
    for i in inlines {
        match i {
            Inline::Text { text, style } => {
                let start = b.text.len();
                let color = if style.link.is_some() { c.link } else { fg };
                let mut r = run(cx.styled_font(style), color);
                if style.code {
                    r.background_color = Some(c.code_bg);
                }
                if let (Some(_), Some(u)) = (&style.link, c.link_underline) {
                    r.underline = Some(UnderlineStyle { thickness: px(1.), color: Some(u), wavy: false });
                }
                if style.strike {
                    r.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: Some(color) });
                }
                b.push(text, r);
                if let Some(l) = &style.link {
                    b.link(start..b.text.len(), l.clone());
                }
            }
            Inline::Break => b.push("\n", run(cx.font(), fg)),
            Inline::Mention { text, kind, silent, user } => {
                let me = *kind == MentionKind::Wildcard || (user.is_some() && user.as_deref() == cx.me);
                let (pfg, pbg) = if me && !silent { (c.mention_me_fg, c.mention_me_bg) } else { (c.mention_fg, c.mention_bg) };
                let label = if text.starts_with('@') { text.clone() } else { format!("@{text}") };
                let mut f = cx.font();
                f.weight = FontWeight::MEDIUM;
                let start = b.text.len();
                b.pill(&label, text, f, pfg, pbg);
                // A person's mention opens their card (see `USER_LINK`).
                if let (Some(id), MentionKind::User) = (user, kind) {
                    b.link(start..b.text.len(), Arc::from(format!("{USER_LINK}{id}").as_str()));
                }
            }
            Inline::ChannelLink { text, href } => {
                let start = b.text.len();
                let mut f = cx.font();
                f.weight = FontWeight::MEDIUM;
                b.pill(text, text, f, c.mention_fg, c.mention_bg);
                b.link(start..b.text.len(), Arc::from(href.as_str()));
            }
            Inline::Emoji { glyph, name } => b.push_as(glyph, run(cx.font(), fg), &format!(":{name}:")),
            Inline::CustomEmoji { name, src } => match cx.images.and_then(|f| f(src)) {
                Some(img) => {
                    let s = cx.font_size * 1.3;
                    b.atom(AtomKind::Image(img), s, s, s * 0.82, format!(":{name}:"), "", fg);
                }
                None => {
                    b.pending_images.push(src.clone());
                    b.push_as(&format!(":{name}:"), run(cx.font(), c.muted), "");
                }
            },
            Inline::Image(m) => b.push_as(m.title.as_deref().unwrap_or("image"), run(cx.font(), c.muted), ""),
            Inline::Math { tex, mathml } => math(b, tex, mathml.as_deref(), false, cx),
            Inline::Time { text, ts } => {
                let label = match (ts, cx.time) {
                    (Some(ts), Some(f)) => f(*ts),
                    _ => text.clone(),
                };
                let mut r = run(cx.font(), fg);
                r.background_color = Some(c.code_bg);
                b.push_as(&label, r, text);
            }
        }
    }
}

/// Typeset math if it's ready, else its TeX as code (and a note to rebuild later).
#[cfg_attr(not(feature = "math"), allow(unused_variables))]
fn math(b: &mut Builder, tex: &str, mathml: Option<&str>, display: bool, cx: &BuildCtx) {
    let fg = cx.fg();
    #[cfg(feature = "math")]
    {
        let src = MathSource { tex: tex.to_string(), mathml: mathml.map(str::to_string), display };
        let key = src.key();
        match cx.math.map(|e| e.get_or_request(&src)) {
            Some(Some(Ok(r))) => {
                let em = cx.font_size * MATH_SCALE;
                b.atom(
                    AtomKind::Svg { key: format!("math://{}", key.hex()).into(), data: r.svg.clone(), tint: fg },
                    r.width * em,
                    r.height * em,
                    r.ascent * em,
                    format!("$${tex}$$"),
                    tex,
                    fg,
                );
                return;
            }
            Some(None) => b.pending.push(key),
            _ => {}
        }
    }
    let mut r = run(font(cx.code_font.clone()), fg);
    r.background_color = Some(cx.colors.code_bg);
    b.push(tex, r);
}

/// Display math on a line of its own. The flag says whether it is typeset (else it is the
/// TeX, to be shown as code).
pub fn build_display_math(tex: &str, mathml: Option<&str>, cx: &BuildCtx) -> (Paragraph, bool) {
    let mut b = Builder::new(cx.font_size);
    math(&mut b, tex, mathml, true, cx);
    let typeset = !b.atoms.is_empty();
    (b.finish(if typeset { 0. } else { cx.line_height }), typeset)
}

/// Monospace text with per-span colours (code blocks): `color` maps a highlight class.
pub fn build_code(
    lines: &[Vec<(String, String)>],
    mono: &str,
    font_size: f32,
    line_height: f32,
    color: &dyn Fn(&str) -> Hsla,
) -> Paragraph {
    let mut b = Builder::new(font_size);
    let plain = color("");
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            b.push("\n", run(font(mono.to_string()), plain));
        }
        for (class, text) in line {
            b.push(text, run(font(mono.to_string()), color(class)));
        }
    }
    if b.text.is_empty() {
        b.push_as(" ", run(font(mono.to_string()), plain), "");
    }
    b.finish(line_height)
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that brings in gpui's own `test` attribute.
    use super::{BuildCtx, InlineColors, build};
    use crate::{AtomKind, Inline, Paragraph, Style};

    fn para(inl: Vec<Inline>) -> Paragraph {
        let t = acorn_theme::Theme::light();
        let cx = BuildCtx {
            colors: InlineColors::of(&t),
            font: acorn_theme::UI_FONT.into(),
            code_font: crate::INLINE_MONO_FAMILY.into(),
            font_size: 16.,
            line_height: 22.,
            me: Some("1"),
            bold: false,
            color: None,
            #[cfg(feature = "math")]
            math: None,
            images: None,
            time: None,
        };
        build(&inl, &cx)
    }

    #[test]
    fn index_text_and_mapping() {
        let p = para(vec![
            Inline::Text { text: "hi ".into(), style: Style::default() },
            Inline::Emoji { glyph: "🎉".into(), name: "tada".into() },
            Inline::Text { text: " ok".into(), style: Style::default() },
        ]);
        assert_eq!(p.index_text, "hi :tada: ok");
        assert_eq!(p.display_to_index(1, false), 1);
        // The emoji is atomic: its start maps to the start of `:tada:`, its end to the end.
        let e = p.text.find('🎉').unwrap();
        assert_eq!(p.display_to_index(e, false), 3);
        assert_eq!(p.display_to_index(e + '🎉'.len_utf8(), true), 9);
        assert_eq!(p.index_to_display(10, false), e + '🎉'.len_utf8() + 1);
    }

    #[test]
    fn marks_insert_badges_and_shift_ranges() {
        let p = para(vec![Inline::Text { text: "hello world".into(), style: Style::default() }]);
        let m = p.with_marks(&[(0..5, vec![("👍 2".into(), true)], 0)]);
        assert!(m.text.starts_with("hello"));
        assert!(m.text.ends_with(" world"));
        assert_eq!(m.highlights, vec![0..5]);
        assert!(m.atoms.iter().any(|a| matches!(a.kind, AtomKind::Badge { mine: true, id: 0, .. })));
        // Text after the badge keeps its index mapping.
        let w = m.text.find(" world").unwrap();
        assert_eq!(m.display_to_index(w + 1, false), 6);
    }

    #[test]
    fn atoms_scale_with_font_size() {
        // The same slot is fewer spacer units at a larger size.
        let mut a = crate::Builder::new(13.);
        a.pad(40., Default::default());
        let mut b = crate::Builder::new(26.);
        b.pad(40., Default::default());
        let units = |p: Paragraph| p.text.chars().map(|c| 1u32 << (c as u32 - 0xE000)).sum::<u32>();
        assert!(units(a.finish(0.)).abs_diff(2 * units(b.finish(0.))) <= 2);
    }

    #[test]
    fn wide_atoms_keep_their_width() {
        // Past 2^16 units (16 em) the largest spacer repeats rather than the slot being cut short.
        let mut b = crate::Builder::new(16.);
        b.pad(700., Default::default());
        let units: u32 = b.finish(0.).text.chars().map(|c| 1u32 << (c as u32 - 0xE000)).sum();
        assert_eq!(units, (700. * 4096. / 16.) as u32);
    }
}
