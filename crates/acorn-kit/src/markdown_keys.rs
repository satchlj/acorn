//! ⌘B / ⌘I (Ctrl elsewhere) in fields whose text is Markdown: toggle `**bold**` / `*italic*`
//! around the selection, or at the caret insert the pair with the caret between (pressing
//! again right away removes it). [`crate::init`] binds the keys; a field opts in by
//! wrapping its `Textarea` in [`keys`], so plain-text fields ignore them.

use gpui_kit::{component::input::TextareaState, *};

actions!(acorn_kit, [Bold, Italic]);

pub(crate) fn bind(cx: &mut App) {
    // `KeyBinding::new` parses without knowing the platform, so it can't read `secondary`.
    let (b, i) = if cfg!(target_os = "macos") { ("cmd-b", "cmd-i") } else { ("ctrl-b", "ctrl-i") };
    cx.bind_keys([KeyBinding::new(b, Bold, Some("Input")), KeyBinding::new(i, Italic, Some("Input"))]);
}

/// Give `field` (the element for `state`) the Markdown formatting keys.
pub fn keys(field: impl IntoElement, state: &Entity<TextareaState>) -> Div {
    let (b, i) = (state.clone(), state.clone());
    div()
        .on_action(move |_: &Bold, window, cx| b.update(cx, |s, cx| toggle(s, Style::Bold, window, cx)))
        .on_action(move |_: &Italic, window, cx| i.update(cx, |s, cx| toggle(s, Style::Italic, window, cx)))
        .child(field)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Style {
    Bold,
    Italic,
}

fn toggle(s: &mut TextareaState, style: Style, window: &mut Window, cx: &mut Context<TextareaState>) {
    let text = s.value().to_string();
    let (outer, replacement, core) = edit(&text, s.selected_range(), style);
    s.set_selected_range(outer, cx);
    s.replace(replacement, window, cx);
    s.set_selected_range(core, cx);
}

/// The edit for toggling `style` on `sel` in `text`: the range to replace, its new text,
/// and the selection afterwards (the formatted text, or the caret between the markers).
fn edit(text: &str, sel: std::ops::Range<usize>, style: Style) -> (std::ops::Range<usize>, String, std::ops::Range<usize>) {
    let (mut start, mut end) = (sel.start.min(text.len()), sel.end.min(text.len()));
    // Leave surrounding spaces outside (a double-clicked word can carry one), and treat
    // markers inside the selection like markers just outside it.
    let inner = &text[start..end];
    let trimmed = inner.trim();
    if !trimmed.is_empty() {
        start += inner.len() - inner.trim_start().len();
        end = start + trimmed.len();
        let bare = trimmed.trim_matches('*');
        if !bare.is_empty() {
            start += trimmed.len() - trimmed.trim_start_matches('*').len();
            end = start + bare.len();
        }
    }
    let left = text[..start].chars().rev().take_while(|&c| c == '*').count();
    let right = text[end..].chars().take_while(|&c| c == '*').count();
    // `*x*` italic, `**x**` bold, `***x***` both.
    let n = left.min(right).min(3);
    let (bold, italic) = (n >= 2, n % 2 == 1);
    let (on, width) = match style {
        Style::Bold => (bold, 2),
        Style::Italic => (italic, 1),
    };
    let core = &text[start..end];
    if on {
        let outer = start - width..end + width;
        (outer, core.to_string(), start - width..end - width)
    } else {
        let m = "*".repeat(width);
        (start..end, format!("{m}{core}{m}"), start + width..end + width)
    }
}

#[cfg(test)]
mod tests {
    use super::{Style::{self, *}, edit};

    fn apply(text: &str, sel: std::ops::Range<usize>, style: Style) -> (String, String) {
        let (outer, rep, core) = edit(text, sel, style);
        let mut t = text.to_string();
        t.replace_range(outer, &rep);
        let picked = t[core].to_string();
        (t, picked)
    }

    #[test]
    fn wraps_and_unwraps() {
        assert_eq!(apply("say hi now", 4..6, Bold), ("say **hi** now".into(), "hi".into()));
        assert_eq!(apply("say **hi** now", 6..8, Bold), ("say hi now".into(), "hi".into()));
        assert_eq!(apply("say **hi** now", 4..10, Bold), ("say hi now".into(), "hi".into()));
        assert_eq!(apply("say hi now", 4..6, Italic), ("say *hi* now".into(), "hi".into()));
        assert_eq!(apply("say *hi* now", 5..7, Italic), ("say hi now".into(), "hi".into()));
    }

    #[test]
    fn combines() {
        assert_eq!(apply("**hi**", 2..4, Italic), ("***hi***".into(), "hi".into()));
        assert_eq!(apply("***hi***", 3..5, Italic), ("**hi**".into(), "hi".into()));
        assert_eq!(apply("***hi***", 3..5, Bold), ("*hi*".into(), "hi".into()));
        assert_eq!(apply("*hi*", 1..3, Bold), ("***hi***".into(), "hi".into()));
    }

    #[test]
    fn caret_and_spaces() {
        let (outer, rep, core) = edit("a  b", 2..2, Bold);
        assert_eq!((outer, rep.as_str(), core), (2..2, "****", 4..4));
        assert_eq!(apply("a **** b", 4..4, Bold).0, "a  b");
        assert_eq!(apply("say hi ", 4..7, Bold), ("say **hi** ".into(), "hi".into()));
    }
}
