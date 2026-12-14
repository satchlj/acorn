//! The Markdown chat networks use, to [`Block`]s: **bold**, *italic*, ~~strike~~, `code`,
//! [links](url), bare URLs, fenced code, `>` quotes, bullet and numbered lists, and
//! headings. Markers that don't close stay as typed; single newlines are line breaks.

use std::sync::Arc;

use crate::doc::{Block, Inline, Style};

/// Parses a message.
pub fn parse(src: &str) -> Vec<Block> {
    let lines: Vec<&str> = src.lines().collect();
    blocks(&lines)
}

/// A message as one line of plain text, markup removed: for previews and notifications.
pub fn plain(src: &str) -> String {
    let mut out = String::new();
    for line in src.lines().filter(|l| !l.trim_start().starts_with("```")) {
        let (_, rest) = line_kind(line);
        if !out.is_empty() {
            out.push(' ');
        }
        crate::doc::inlines_text(&inline(rest), &mut out);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

enum Kind {
    Text,
    Bullet,
    Number(u32),
    Heading(u8),
    Quote,
}

/// What a line is, and its content without the marker.
fn line_kind(line: &str) -> (Kind, &str) {
    let rest = line.trim_start();
    for bullet in ["* ", "- ", "+ ", "• "] {
        if let Some(r) = rest.strip_prefix(bullet) {
            return (Kind::Bullet, r);
        }
    }
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if (1..=9).contains(&digits)
        && let Some(r) = rest[digits..].strip_prefix(". ").or_else(|| rest[digits..].strip_prefix(") "))
    {
        return (Kind::Number(rest[..digits].parse().unwrap_or(1)), r);
    }
    let hashes = rest.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && rest[hashes..].starts_with(' ') {
        return (Kind::Heading(hashes as u8), rest[hashes + 1..].trim());
    }
    if let Some(r) = rest.strip_prefix('>') {
        return (Kind::Quote, r.strip_prefix(' ').unwrap_or(r));
    }
    (Kind::Text, line)
}

fn blocks(lines: &[&str]) -> Vec<Block> {
    let mut out = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    let flush = |para: &mut Vec<&str>, out: &mut Vec<Block>| {
        while para.last().is_some_and(|l| l.trim().is_empty()) {
            para.pop();
        }
        if !para.is_empty() {
            out.push(Block::Para(paragraph(para)));
        }
        para.clear();
    };
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if let Some(info) = trimmed.strip_prefix("```") {
            flush(&mut para, &mut out);
            let lang = Some(info.trim().to_string()).filter(|l| !l.is_empty());
            let end = (i + 1..lines.len()).find(|&j| lines[j].trim_start().starts_with("```"));
            let body = &lines[i + 1..end.unwrap_or(lines.len())];
            out.push(Block::Code { lang, lines: body.iter().map(|l| vec![(String::new(), l.to_string())]).collect() });
            i = end.map_or(lines.len(), |e| e + 1);
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut para, &mut out);
            i += 1;
            continue;
        }
        match line_kind(line) {
            (Kind::Text, _) => {
                para.push(line);
                i += 1;
            }
            (Kind::Heading(level), rest) => {
                flush(&mut para, &mut out);
                out.push(Block::Heading(level, inline(rest)));
                i += 1;
            }
            (Kind::Quote, _) => {
                flush(&mut para, &mut out);
                let mut inner = Vec::new();
                while i < lines.len()
                    && let (Kind::Quote, rest) = line_kind(lines[i])
                {
                    inner.push(rest);
                    i += 1;
                }
                out.push(Block::Quote(blocks(&inner)));
            }
            (Kind::Bullet | Kind::Number(_), _) => {
                flush(&mut para, &mut out);
                let (ordered, start) = match line_kind(line).0 {
                    Kind::Number(n) => (true, n),
                    _ => (false, 1),
                };
                let mut items: Vec<Vec<Block>> = Vec::new();
                while i < lines.len() {
                    let (kind, rest) = line_kind(lines[i]);
                    let same = match kind {
                        Kind::Bullet => !ordered,
                        Kind::Number(_) => ordered,
                        _ => false,
                    };
                    if same {
                        items.push(vec![Block::Para(inline(rest))]);
                    } else if matches!(kind, Kind::Text) && !lines[i].trim().is_empty() && lines[i].starts_with([' ', '\t']) {
                        // An indented continuation of the item above.
                        if let Some(Block::Para(v)) = items.last_mut().and_then(|it| it.last_mut()) {
                            v.push(Inline::Break);
                            v.extend(inline(lines[i].trim()));
                        }
                    } else {
                        break;
                    }
                    i += 1;
                }
                out.push(Block::List { ordered, start, items });
            }
        }
    }
    flush(&mut para, &mut out);
    out
}

/// Lines of one paragraph, joined by line breaks.
fn paragraph(lines: &[&str]) -> Vec<Inline> {
    let mut v = Vec::new();
    for (k, l) in lines.iter().enumerate() {
        if k > 0 {
            v.push(Inline::Break);
        }
        v.extend(inline(l));
    }
    v
}

/// Inline markup within one line.
pub fn inline(src: &str) -> Vec<Inline> {
    let chars: Vec<(usize, char)> = src.char_indices().collect();
    let at = |i: usize, pat: &str| -> bool { chars.get(i).is_some_and(|(b, _)| src[*b..].starts_with(pat)) };
    let byte = |i: usize| chars.get(i).map_or(src.len(), |(b, _)| *b);

    let mut out: Vec<Inline> = Vec::new();
    let push = |out: &mut Vec<Inline>, s: &str, style: Style| {
        if s.is_empty() {
            return;
        }
        if let Some(Inline::Text { text, style: st }) = out.last_mut()
            && *st == style
        {
            text.push_str(s);
            return;
        }
        out.push(Inline::Text { text: s.to_string(), style });
    };
    let mut cur = Style::default();

    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        let prev = if i == 0 { ' ' } else { chars[i - 1].1 };

        // `code`: literal until the closing backtick.
        if c == '`'
            && let Some(end) = (i + 1..chars.len()).find(|&j| chars[j].1 == '`')
            && end > i + 1
        {
            push(&mut out, &src[byte(i + 1)..byte(end)], Style { code: true, ..cur.clone() });
            i = end + 1;
            continue;
        }

        // [label](url)
        if c == '['
            && let Some(close) = (i + 1..chars.len()).find(|&j| chars[j].1 == ']')
            && at(close + 1, "(")
            && let Some(paren) = (close + 2..chars.len()).find(|&j| chars[j].1 == ')')
        {
            let url = src[byte(close + 2)..byte(paren)].trim();
            if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
                push(&mut out, &src[byte(i + 1)..byte(close)], Style { link: Some(Arc::from(url)), ..cur.clone() });
                i = paren + 1;
                continue;
            }
        }

        // Bare URLs.
        if (at(i, "https://") || at(i, "http://")) && !prev.is_alphanumeric() {
            let mut end = (i..chars.len()).find(|&j| chars[j].1.is_whitespace()).unwrap_or(chars.len());
            while end > i && matches!(chars[end - 1].1, '.' | ',' | ';' | ':' | '!' | '?' | ')' | '\'' | '"') {
                end -= 1;
            }
            let url = &src[byte(i)..byte(end)];
            push(&mut out, url, Style { link: Some(Arc::from(url)), ..cur.clone() });
            i = end;
            continue;
        }

        // Emphasis toggles, opening only where a matching close exists.
        type Toggle = (&'static str, fn(&mut Style) -> &mut bool);
        let toggles: [Toggle; 5] = [
            ("**", |s| &mut s.bold),
            ("__", |s| &mut s.bold),
            ("~~", |s| &mut s.strike),
            ("*", |s| &mut s.italic),
            ("_", |s| &mut s.italic),
        ];
        let mut toggled = false;
        for (mark, field) in toggles {
            if !at(i, mark) {
                continue;
            }
            let n = mark.chars().count();
            let next = chars.get(i + n).map_or(' ', |c| c.1);
            let on = *field(&mut cur);
            let word_mark = mark.starts_with('_');
            let opens = !on
                && !next.is_whitespace()
                && (!word_mark || !prev.is_alphanumeric())
                && closes_later(&chars, src, i + n, mark, word_mark);
            let closes = on && !prev.is_whitespace() && (!word_mark || !next.is_alphanumeric());
            if opens || closes {
                *field(&mut cur) = !on;
                i += n;
                toggled = true;
                break;
            }
        }
        if toggled {
            continue;
        }

        let mut buf = [0u8; 4];
        push(&mut out, c.encode_utf8(&mut buf), cur.clone());
        i += 1;
    }
    out
}

/// Whether `mark` occurs again after `from`, closing a span (not right after whitespace).
fn closes_later(chars: &[(usize, char)], src: &str, from: usize, mark: &str, word_mark: bool) -> bool {
    let n = mark.chars().count();
    (from + 1..chars.len()).any(|j| {
        src[chars[j].0..].starts_with(mark)
            && !chars[j - 1].1.is_whitespace()
            && (!word_mark || chars.get(j + n).is_none_or(|c| !c.1.is_alphanumeric()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Inline {
        Inline::Text { text: s.into(), style: Style::default() }
    }

    fn styled(s: &str, f: impl FnOnce(&mut Style)) -> Inline {
        let mut style = Style::default();
        f(&mut style);
        Inline::Text { text: s.into(), style }
    }

    #[test]
    fn emphasis_and_code() {
        assert_eq!(
            inline("Run **hermes model** then `/model`, *maybe*."),
            [
                t("Run "),
                styled("hermes model", |s| s.bold = true),
                t(" then "),
                styled("/model", |s| s.code = true),
                t(", "),
                styled("maybe", |s| s.italic = true),
                t("."),
            ]
        );
    }

    #[test]
    fn unmatched_and_intraword_markers_stay() {
        assert_eq!(inline("2 * 3 = 6"), [t("2 * 3 = 6")]);
        assert_eq!(inline("snake_case_name"), [t("snake_case_name")]);
        assert_eq!(inline("**open"), [t("**open")]);
    }

    #[test]
    fn links() {
        let v = inline("see [docs](https://x.com/a) or https://y.org/b.");
        let links: Vec<_> = v
            .iter()
            .filter_map(|i| match i {
                Inline::Text { style, .. } => style.link.as_deref().map(str::to_string),
                _ => None,
            })
            .collect();
        assert_eq!(links, ["https://x.com/a", "https://y.org/b"]);
        assert_eq!(plain("see [docs](https://x.com/a)"), "see docs");
    }

    #[test]
    fn blocks() {
        let b = parse("Put it here:\nnow\n\n```sh\n~/x/.arl\n```\n- one\n- two\n## Head\n> quoted");
        assert_eq!(b[0], Block::Para(vec![t("Put it here:"), Inline::Break, t("now")]));
        assert_eq!(b[1], Block::Code { lang: Some("sh".into()), lines: vec![vec![(String::new(), "~/x/.arl".into())]] });
        assert!(matches!(&b[2], Block::List { ordered: false, items, .. } if items.len() == 2));
        assert_eq!(b[3], Block::Heading(2, vec![t("Head")]));
        assert_eq!(b[4], Block::Quote(vec![Block::Para(vec![t("quoted")])]));
    }
}
