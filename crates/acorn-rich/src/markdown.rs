//! The Markdown chat networks use, to [`Block`]s: **bold**, *italic*, ~~strike~~, `code`,
//! [links](url), bare URLs, fenced code, `>` quotes, bullet and numbered lists, and
//! headings, Zulip's `spoiler` and `quote` fences, whose bodies are Markdown too, and its math:
//! `$$x^2$$` inline and `math` fences on lines of their own. Markers that don't close stay as
//! typed; single newlines are line breaks.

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
    for line in src.lines() {
        let rest = match fence(line) {
            Some((_, info)) => match info.strip_prefix("spoiler") {
                Some(title) if title.is_empty() || title.starts_with(char::is_whitespace) => title.trim(),
                _ => continue,
            },
            None => line_kind(line).1,
        };
        if rest.is_empty() || is_rule(line) {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        crate::doc::inlines_text(&inline(rest), &mut out);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a line is only drawn: three or more dashes (or `*`, `_`) and nothing else.
fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.len() >= 3 && ['-', '*', '_'].iter().any(|m| line.chars().all(|c| c == *m))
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

/// Marks a spoiler's title may start with, which the app may draw as a tint.
const TINTS: &[char] = &['🔴', '🟠', '🟡', '🟢', '🔵', '🟣', '⚫', '⚪', '🟤'];

/// A fence line (three or more backticks): its length and info string.
fn fence(line: &str) -> Option<(usize, &str)> {
    let t = line.trim_start();
    let n = t.bytes().take_while(|b| *b == b'`').count();
    (n >= 3 && !t[n..].contains('`')).then(|| (n, t[n..].trim()))
}

/// Whether a fence's body is Markdown (Zulip's `spoiler` and `quote`), not code.
fn container(word: &str) -> bool {
    matches!(word, "spoiler" | "quote")
}

/// The line closing a fence `len` long whose body starts at `from`: a bare fence at least as
/// long. In a code block every other line is text; in a container fences nest, as in Zulip.
fn close(lines: &[&str], from: usize, len: usize, nests: bool) -> Option<usize> {
    let mut j = from;
    while j < lines.len() {
        if let Some((n, info)) = fence(lines[j]) {
            if info.is_empty() && n >= len {
                return Some(j);
            }
            if nests {
                let word = info.split_whitespace().next().unwrap_or("");
                j = close(lines, j + 1, n, container(word))?;
            }
        }
        j += 1;
    }
    None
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
        if let Some((len, info)) = fence(line) {
            flush(&mut para, &mut out);
            let (word, rest) = info.split_once(char::is_whitespace).map_or((info, ""), |(w, r)| (w, r.trim()));
            let end = close(lines, i + 1, len, container(word));
            let body = &lines[i + 1..end.unwrap_or(lines.len())];
            if matches!(word, "math" | "tex" | "latex") {
                // Display math: one formula per run of lines, blank lines between, as in Zulip.
                let text = body.join("\n");
                for tex in text.split("\n\n").map(str::trim).filter(|t| !t.is_empty()) {
                    out.push(Block::Math { tex: tex.to_string(), mathml: None });
                }
                i = end.map_or(lines.len(), |e| e + 1);
                continue;
            }
            out.push(match word {
                "spoiler" => Block::Spoiler {
                    header: if rest.is_empty() { vec![] } else { vec![Block::Para(inline(rest))] },
                    body: blocks(body),
                    tint: rest.chars().next().filter(|c| TINTS.contains(c)),
                },
                "quote" => Block::Quote(blocks(body)),
                _ => Block::Code {
                    lang: Some(info.to_string()).filter(|l| !l.is_empty()),
                    lines: body.iter().map(|l| vec![(String::new(), l.to_string())]).collect(),
                },
            });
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

        // $$TeX$$: inline math, as Zulip writes it.
        if at(i, "$$")
            && let Some(end) = (i + 2..chars.len()).find(|&j| at(j, "$$"))
            && end > i + 2
        {
            let tex = src[byte(i + 2)..byte(end)].trim();
            if !tex.is_empty() {
                out.push(Inline::Math { tex: tex.to_string(), mathml: None });
                i = end + 2;
                continue;
            }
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

        // <url>, as Slack writes them: the brackets are only its ends.
        if c == '<'
            && ["https://", "http://", "mailto:"].iter().any(|p| at(i + 1, p))
            && let Some(end) = (i + 1..chars.len()).find(|&j| chars[j].1 == '>' || chars[j].1.is_whitespace())
            && chars[end].1 == '>'
        {
            let url = &src[byte(i + 1)..byte(end)];
            push(&mut out, url.trim_start_matches("mailto:"), Style { link: Some(Arc::from(url)), ..cur.clone() });
            i = end + 1;
            continue;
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
    fn bracketed_links_lose_their_brackets() {
        let v = inline("see <https://x.com/a_b> now");
        assert!(matches!(&v[1], Inline::Text { text, style } if text == "https://x.com/a_b" && style.link.as_deref() == Some("https://x.com/a_b")));
        assert_eq!(plain("see <https://x.com/a_b> now"), "see https://x.com/a_b now");
        assert_eq!(plain("a <b> c"), "a <b> c");
        assert_eq!(plain("<https://x.com and more>"), "<https://x.com and more>");
    }

    #[test]
    fn a_line_of_dashes_says_nothing() {
        assert_eq!(plain("Done\n-------------\nAll good"), "Done All good");
        assert_eq!(plain("--"), "--");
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

    #[test]
    fn spoilers_fold_markdown_and_nest_fences() {
        let b = parse("```spoiler 🟢 Muse | Why\n**Bold** answer\n```python\nx = 1\n```\nafter\n```\nnext");
        let Block::Spoiler { header, body, tint } = &b[0] else { panic!("{b:?}") };
        assert_eq!(header, &[Block::Para(vec![t("🟢 Muse | Why")])]);
        assert_eq!(*tint, Some('🟢'));
        assert_eq!(body[0], Block::Para(vec![styled("Bold", |s| s.bold = true), t(" answer")]));
        assert!(matches!(&body[1], Block::Code { lang: Some(l), lines } if l == "python" && lines.len() == 1));
        assert_eq!(body[2], Block::Para(vec![t("after")]));
        assert_eq!(b[1], Block::Para(vec![t("next")]));
        assert_eq!(plain("```spoiler Why\nbecause\n```"), "Why because");
    }

    #[test]
    fn code_closes_only_on_a_bare_fence_as_long() {
        let b = parse("````\n```py\n```\n````\nend");
        assert!(matches!(&b[0], Block::Code { lang: None, lines } if lines.len() == 2));
        assert_eq!(b[1], Block::Para(vec![t("end")]));
        let Block::Spoiler { header, .. } = &parse("```spoiler\nx\n```")[0] else { panic!() };
        assert!(header.is_empty());
    }

    #[test]
    fn math_inline_and_display() {
        let math = |tex: &str| Inline::Math { tex: tex.into(), mathml: None };
        assert_eq!(inline("so $$x^2$$ grows, $$ $$ stays"), [t("so "), math("x^2"), t(" grows, $$ $$ stays")]);
        let b = parse("```math\na = b\n\nc = d\n```\n```latex\n\\int f\n```");
        assert_eq!(
            b,
            [
                Block::Math { tex: "a = b".into(), mathml: None },
                Block::Math { tex: "c = d".into(), mathml: None },
                Block::Math { tex: "\\int f".into(), mathml: None },
            ]
        );
    }
}
