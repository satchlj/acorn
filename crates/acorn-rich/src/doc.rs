//! A message as blocks of inlines: what an app's parser produces and [`crate::build`] lays out.

use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Para(Vec<Inline>),
    Heading(u8, Vec<Inline>),
    Quote(Vec<Block>),
    /// Code: lines of `(highlight class, text)` spans. The class is empty for unhighlighted
    /// text; its meaning is the parser's (Zulip sends Pygments classes).
    Code { lang: Option<String>, lines: Vec<Vec<(String, String)>> },
    /// Display math: the TeX and, when the source had it, a MathML `<math>` element.
    Math { tex: String, mathml: Option<String> },
    List { ordered: bool, start: u32, items: Vec<Vec<Block>> },
    Table { rows: Vec<Row> },
    /// A collapsed section. `tint` is a marker character the app may draw (Iliad marks
    /// AI-written text with a coloured circle at the start of the header).
    Spoiler { header: Vec<Block>, body: Vec<Block>, tint: Option<char> },
    Media(Media),
    Rule,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub header: bool,
    pub cells: Vec<Vec<Inline>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MediaKind {
    Image,
    Video,
    YouTube,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub kind: MediaKind,
    /// Where clicking goes (the full file or the video page).
    pub href: Option<String>,
    /// The thumbnail or image source.
    pub src: Option<String>,
    pub title: Option<String>,
    /// Original dimensions, so a list can reserve the height up front.
    pub dims: Option<(u32, u32)>,
    /// An animated image (GIF, animated WebP).
    pub animated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<Arc<str>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MentionKind {
    User,
    Group,
    /// `@all`, `@everyone`, `@room`, …
    Wildcard,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    Text { text: String, style: Style },
    Break,
    /// `user` is the network's id for the person (a Zulip user id, a Matrix user id).
    Mention { text: String, kind: MentionKind, silent: bool, user: Option<String> },
    /// A link to a channel, room or topic, drawn as a pill.
    ChannelLink { text: String, href: String },
    /// Unicode emoji: the glyph to draw and its short name.
    Emoji { glyph: String, name: String },
    /// A custom (server) emoji image.
    CustomEmoji { name: String, src: String },
    Math { tex: String, mathml: Option<String> },
    /// A point in time: Unix seconds, and the sender's text for it.
    Time { ts: Option<i64>, text: String },
    /// An image in running text.
    Image(Media),
}

/// Every formula: `(tex, mathml, display)`, in document order.
pub fn math(blocks: &[Block]) -> Vec<(&str, Option<&str>, bool)> {
    fn inl<'a>(v: &'a [Inline], out: &mut Vec<(&'a str, Option<&'a str>, bool)>) {
        for i in v {
            if let Inline::Math { tex, mathml } = i {
                out.push((tex, mathml.as_deref(), false));
            }
        }
    }
    fn walk<'a>(bs: &'a [Block], out: &mut Vec<(&'a str, Option<&'a str>, bool)>) {
        for b in bs {
            match b {
                Block::Math { tex, mathml } => out.push((tex, mathml.as_deref(), true)),
                Block::Para(v) | Block::Heading(_, v) => inl(v, out),
                Block::Quote(bs) => walk(bs, out),
                Block::List { items, .. } => items.iter().for_each(|i| walk(i, out)),
                Block::Spoiler { header, body, .. } => {
                    walk(header, out);
                    walk(body, out);
                }
                Block::Table { rows } => rows.iter().flat_map(|r| &r.cells).for_each(|c| inl(c, out)),
                Block::Code { .. } | Block::Media(_) | Block::Rule => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(blocks, &mut out);
    out
}

/// Every media block, in document order.
pub fn media(blocks: &[Block]) -> Vec<&Media> {
    fn walk<'a>(bs: &'a [Block], out: &mut Vec<&'a Media>) {
        for b in bs {
            match b {
                Block::Media(m) => out.push(m),
                Block::Quote(bs) => walk(bs, out),
                Block::List { items, .. } => items.iter().for_each(|i| walk(i, out)),
                Block::Spoiler { header, body, .. } => {
                    walk(header, out);
                    walk(body, out);
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(blocks, &mut out);
    out
}

/// Plain text, for previews and notifications.
pub fn plain_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    for b in blocks {
        block_text(b, &mut out);
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    out.trim_end().to_string()
}

/// Plain text of a run of inlines.
pub fn inlines_text(v: &[Inline], out: &mut String) {
    for i in v {
        match i {
            Inline::Text { text, .. } | Inline::Mention { text, .. } | Inline::ChannelLink { text, .. } => out.push_str(text),
            Inline::Time { text, .. } => out.push_str(text),
            Inline::Image(m) => out.push_str(m.title.as_deref().unwrap_or("(image)")),
            Inline::Break => out.push('\n'),
            Inline::Emoji { glyph, .. } => out.push_str(glyph),
            Inline::CustomEmoji { name, .. } => {
                out.push(':');
                out.push_str(name);
                out.push(':');
            }
            Inline::Math { tex, .. } => {
                out.push_str("$$");
                out.push_str(tex);
                out.push_str("$$");
            }
        }
    }
}

fn block_text(b: &Block, out: &mut String) {
    match b {
        Block::Para(v) | Block::Heading(_, v) => inlines_text(v, out),
        Block::Quote(bs) => bs.iter().for_each(|b| block_text(b, out)),
        Block::Code { lines, .. } => {
            for l in lines {
                l.iter().for_each(|(_, t)| out.push_str(t));
                out.push('\n');
            }
        }
        Block::Math { tex, .. } => {
            out.push_str("$$");
            out.push_str(tex);
            out.push_str("$$");
        }
        Block::List { items, .. } => {
            for it in items {
                it.iter().for_each(|b| block_text(b, out));
                out.push('\n');
            }
        }
        Block::Table { rows } => {
            for r in rows {
                for (i, c) in r.cells.iter().enumerate() {
                    if i > 0 {
                        out.push_str(" | ");
                    }
                    inlines_text(c, out);
                }
                out.push('\n');
            }
        }
        Block::Spoiler { header, .. } => header.iter().for_each(|b| block_text(b, out)),
        Block::Media(m) => out.push_str(m.title.as_deref().unwrap_or("(media)")),
        Block::Rule => out.push_str("---"),
    }
}
