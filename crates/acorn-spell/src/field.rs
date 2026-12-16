//! Spellchecking for a text field: misspelled words get a wavy underline, autocorrect fixes
//! a word as it's finished (Backspace straight after puts back what you typed), ⌘; (Ctrl+;
//! off macOS) jumps to a misspelled word and lists its suggestions (↑↓, Enter or Tab to
//! replace, ⌘; again for the next one, Esc to close), and right-clicking a word offers the
//! checker's guesses and Learn Spelling through the input's native context menu.
//!
//! A view owns a [`Spell`] per field and wraps the field's element with [`Spell::wrap`].
//! The words themselves come from [`crate::check`].

use std::{collections::HashSet, ops::Range, rc::Rc};

use gpui_kit::{
    component::input::{Enter, InputEvent, SpellChecker, TextareaState},
    prelude::FluentBuilder as _,
    *,
};

use acorn_kit::keys::{FieldDown, FieldEscape, FieldTab, FieldUp};
use acorn_theme::Theme;

use crate::check as spell;

actions!(spell_field, [SpellNext]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(acorn_app::chord!(";"), SpellNext, Some("Input"))]);
}

/// Where a view keeps a field's [`Spell`], for the listeners.
pub type Getter<V> = fn(&mut V) -> &mut Spell;

struct Checker;

impl SpellChecker for Checker {
    fn misspelled_words(&self, text: &str, _: &App) -> Vec<Range<usize>> {
        spell::mistakes(text)
    }

    fn guesses(&self, word: &str, _: &App) -> Vec<SharedString> {
        spell::suggestions(word).into_iter().map(SharedString::from).collect()
    }

    fn learn(&self, word: &str, _: &mut App) {
        spell::learn(word);
    }
}

#[derive(Clone)]
enum Choice {
    Replace(String),
    Learn,
    Ignore,
}

impl Choice {
    fn label(&self, word: &str) -> String {
        match self {
            Choice::Replace(s) => s.clone(),
            Choice::Learn => format!("Learn “{word}”"),
            Choice::Ignore => "Ignore".into(),
        }
    }
}

struct Popup {
    word: (Range<usize>, String),
    items: Vec<Choice>,
    sel: usize,
    /// Where the cursor was before ⌘; selected the word, to put it back.
    restore: usize,
}

/// An autocorrection just made, so Backspace can take it back.
struct Fix {
    start: usize,
    corrected: String,
    original: String,
    /// The text as it will be once Backspace deletes the separator typed after it.
    after_backspace: String,
}

pub struct Spell {
    field: Entity<TextareaState>,
    popup: Option<Popup>,
    fix: Option<Fix>,
    /// Words autocorrect was told (by Backspace) to leave alone.
    keep: HashSet<String>,
    /// The text as last seen, to tell typing from other changes.
    prev: String,
    /// Off for fields whose text isn't prose (none yet), and while a value is set from code.
    pub enabled: bool,
    checker_enabled: bool,
    _sub: Subscription,
}

impl Spell {
    pub fn new<V: 'static>(field: &Entity<TextareaState>, get: Getter<V>, _theme: &Theme, window: &mut Window, cx: &mut Context<V>) -> Self {
        let sub = cx.subscribe_in(field, window, move |v, _, e: &InputEvent, window, cx| {
            if let InputEvent::Change = e {
                get(v).changed(window, cx);
                cx.notify();
            }
        });
        let prev = field.read(cx).value().to_string();
        let mut this = Self {
            field: field.clone(),
            popup: None,
            fix: None,
            keep: HashSet::new(),
            prev,
            enabled: true,
            checker_enabled: true,
            _sub: sub,
        };
        this.sync_checker(cx);
        this
    }

    fn text(&self, cx: &App) -> String {
        self.field.read(cx).value().to_string()
    }

    /// Install or clear gpui-kit's spell checker (which draws the wavy underlines and feeds
    /// the right-click context menu). Calling it again also drops the field's cached ranges
    /// after Learn or Ignore.
    fn sync_checker(&mut self, cx: &mut App) {
        self.checker_enabled = self.enabled;
        let checker: Option<Rc<dyn SpellChecker>> = self.enabled.then(|| Rc::new(Checker) as Rc<dyn SpellChecker>);
        self.field.update(cx, |f, cx| f.set_spell_checker(checker, cx));
    }

    /// After the text changed: undo an autocorrection (Backspace) or make one (a word just
    /// finished).
    fn changed(&mut self, window: &mut Window, cx: &mut App) {
        let text = self.text(cx);
        if text == self.prev {
            return;
        }
        self.popup = None;
        let cursor = self.field.read(cx).cursor();
        if !self.enabled {
            self.prev = text;
            return;
        }
        if let Some(fix) = self.fix.take()
            && text == fix.after_backspace
            && cursor == fix.start + fix.corrected.len()
        {
            // Backspace right after a correction: what was typed comes back, and stays.
            let range = fix.start..fix.start + fix.corrected.len();
            self.replace(range, &fix.original, window, cx);
            self.keep.insert(fix.original.clone());
            let end = fix.start + fix.original.len();
            self.field.update(cx, |f, cx| f.set_selected_range(end..end, cx));
        } else {
            self.autocorrect(&text, cursor, window, cx);
        }
        self.prev = self.text(cx);
    }

    /// If one character was just typed and it ends a word (a space or punctuation), and
    /// that word is misspelled and the checker is sure of the fix, make it.
    fn autocorrect(&mut self, text: &str, cursor: usize, window: &mut Window, cx: &mut App) {
        let Some(sep) = text[..cursor.min(text.len())].chars().next_back() else { return };
        if !(sep.is_whitespace() || ".,!?;:)".contains(sep)) {
            return;
        }
        let at = cursor - sep.len_utf8();
        // Only typing: the text is the old text with this one character added.
        if text.len() != self.prev.len() + sep.len_utf8() || format!("{}{}", &text[..at], &text[cursor..]) != self.prev {
            return;
        }
        let Some(r) = spell::words(text).into_iter().find(|r| r.end == at) else { return };
        let word = text[r.clone()].to_string();
        if self.keep.contains(&word) {
            return;
        }
        let Some(fixed) = spell::correction(&word) else { return };
        self.replace(r.clone(), &fixed, window, cx);
        let shift = fixed.len() as isize - word.len() as isize;
        let new_cursor = (cursor as isize + shift) as usize;
        self.field.update(cx, |f, cx| f.set_selected_range(new_cursor..new_cursor, cx));
        let now = self.text(cx);
        let after_backspace = format!("{}{}", &now[..r.start + fixed.len()], &now[r.start + fixed.len() + sep.len_utf8()..]);
        self.fix = Some(Fix { start: r.start, corrected: fixed, original: word, after_backspace });
    }

    fn replace(&mut self, range: Range<usize>, with: &str, window: &mut Window, cx: &mut App) {
        let with = with.to_string();
        self.field.update(cx, |f, cx| {
            f.set_selected_range(range, cx);
            f.replace(with, window, cx);
        });
    }

    /// ⌘;: the misspelled word at or before the cursor (the next one when the list is
    /// already open), selected, with its suggestions.
    fn next(&mut self, window: &mut Window, cx: &mut App) {
        if !self.enabled {
            return self.close(window, cx);
        }
        let text = self.text(cx);
        let all = spell::mistakes(&text);
        if all.is_empty() {
            return self.close(window, cx);
        }
        let (cursor, restore) = match &self.popup {
            Some(Popup { word: (r, _), restore, .. }) => (r.end, *restore),
            None => {
                let c = self.field.read(cx).cursor();
                (c, c)
            }
        };
        let r = if self.popup.is_some() {
            all.iter().find(|r| r.start >= cursor).or(all.first()).cloned()
        } else {
            all.iter().rev().find(|r| r.start <= cursor).or(all.first()).cloned()
        };
        let Some(r) = r else { return };
        let word = text[r.clone()].to_string();
        let mut items: Vec<Choice> = spell::suggestions(&word).into_iter().map(Choice::Replace).collect();
        items.extend([Choice::Learn, Choice::Ignore]);
        self.field.update(cx, |f, cx| f.set_selected_range(r.clone(), cx));
        self.popup = Some(Popup { word: (r, word), items, sel: 0, restore });
    }

    fn close(&mut self, _: &mut Window, cx: &mut App) {
        if let Some(Popup { restore, .. }) = self.popup.take() {
            self.field.update(cx, |f, cx| f.set_selected_range(restore..restore, cx));
        }
    }

    fn choose(&mut self, i: usize, window: &mut Window, cx: &mut App) {
        let Some(p) = self.popup.take() else { return };
        let Some(choice) = p.items.get(i).cloned() else { return };
        let (r, w) = p.word.clone();
        let restore = p.restore;
        match choice {
            Choice::Replace(s) => {
                self.replace(r.clone(), &s, window, cx);
                let shift = s.len() as isize - w.len() as isize;
                let c = if restore >= r.end {
                    (restore as isize + shift) as usize
                } else if restore <= r.start {
                    restore
                } else {
                    r.start + s.len()
                };
                self.field.update(cx, |f, cx| f.set_selected_range(c..c, cx));
                self.prev = self.text(cx);
            }
            Choice::Learn => {
                spell::learn(&w);
                self.popup = Some(p);
                self.close(window, cx);
                self.sync_checker(cx);
            }
            Choice::Ignore => {
                spell::ignore(&w);
                self.popup = Some(p);
                self.close(window, cx);
                self.sync_checker(cx);
            }
        }
    }

    fn step(&mut self, by: isize) {
        if let Some(p) = &mut self.popup {
            let n = p.items.len() as isize;
            p.sel = (p.sel as isize + by).rem_euclid(n.max(1)) as usize;
        }
    }

    /// The field's element, with the keys and the suggestion list around it.
    pub fn wrap<V: 'static>(&mut self, field: impl IntoElement, get: Getter<V>, theme: &Rc<Theme>, window: &Window, cx: &mut Context<V>) -> Div {
        if self.enabled != self.checker_enabled {
            self.sync_checker(cx);
        }
        // Text set from code (`set_value` reports no change): a cleared composer, a chosen
        // suggestion. Typing is left to the change events, which autocorrect needs.
        let text = self.field.read(cx).value();
        if text != self.prev.as_str() && (text.is_empty() || !self.field.read(cx).focus_handle(cx).is_focused(window)) {
            self.reset(cx);
        }
        let t = theme.clone();
        let popup = self.popup.as_ref().map(|p| {
            let (_, word) = &p.word;
            let mut rows: Vec<AnyElement> = Vec::new();
            for (i, c) in p.items.iter().enumerate() {
                let gap = i > 0 && matches!(c, Choice::Learn) && !matches!(p.items[i - 1], Choice::Ignore | Choice::Learn);
                if gap {
                    rows.push(div().h(px(1.)).mx_2().my_1().bg(t.border).into_any_element());
                }
                let bold = matches!(c, Choice::Replace(_));
                rows.push(
                    div()
                        .id(("spell", i))
                        .h(px(30.))
                        .px_2()
                        .mx_1()
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .cursor_pointer()
                        .text_color(t.fg_strong)
                        .when(bold, |d| d.font_weight(FontWeight::MEDIUM))
                        .when(i == p.sel, |d| d.bg(t.bg_selected))
                        .hover(|d| d.bg(t.bg_selected.opacity(0.6)))
                        .child(c.label(word))
                        .on_click(cx.listener(move |v, _, window, cx| {
                            get(v).choose(i, window, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            if p.items.iter().all(|c| !matches!(c, Choice::Replace(_))) {
                rows.insert(0, div().px_3().py_1().text_size(px(13.)).text_color(t.faint).child("No suggestions").into_any_element());
            }
            let card = div()
                .id("spell-card")
                .min_w(px(200.))
                .max_w(px(320.))
                .py_1()
                .flex()
                .flex_col()
                .rounded(px(8.))
                .border_1()
                .border_color(t.border)
                .bg(t.popover)
                .shadow_lg()
                .text_size(px(14.))
                .occlude()
                .children(rows)
                .child(div().px_3().pt_1().pb(px(2.)).text_size(px(12.)).text_color(t.faint).child(format!(
                    "↑↓ choose · Enter replaces · {} next · Esc",
                    if cfg!(target_os = "macos") { "⌘;" } else { "Ctrl+;" }
                )))
                // A click elsewhere closes it and leaves the cursor where that click puts it.
                .on_mouse_down_out(cx.listener(move |v, _, _, cx| {
                    get(v).popup = None;
                    cx.notify();
                }));
            div().absolute().bottom_full().left_0().mb_1().child(card).into_any_element()
        });
        div()
            .relative()
            .capture_action(cx.listener(move |v, _: &Enter, window, cx| {
                let s = get(v);
                if let Some(p) = &s.popup {
                    cx.stop_propagation();
                    let sel = p.sel;
                    s.choose(sel, window, cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(move |v, _: &FieldTab, window, cx| {
                let s = get(v);
                if let Some(p) = &s.popup {
                    let sel = p.sel;
                    s.choose(sel, window, cx);
                    cx.notify();
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(move |v, _: &FieldUp, _, cx| {
                let s = get(v);
                if s.popup.is_some() {
                    s.step(-1);
                    cx.notify();
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(move |v, _: &FieldDown, _, cx| {
                let s = get(v);
                if s.popup.is_some() {
                    s.step(1);
                    cx.notify();
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(move |v, _: &FieldEscape, window, cx| {
                let s = get(v);
                if s.popup.is_some() {
                    s.close(window, cx);
                    cx.notify();
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(move |v, _: &SpellNext, window, cx| {
                get(v).next(window, cx);
                cx.notify();
            }))
            .child(field)
            .children(popup)
    }

    /// Set the field's text from code (a draft, an edit): no autocorrect, fresh underlines.
    pub fn reset(&mut self, cx: &mut App) {
        self.prev = self.text(cx);
        self.fix = None;
        self.popup = None;
        self.sync_checker(cx);
    }
}
