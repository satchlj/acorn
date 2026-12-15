//! ↑ on a text field's first line goes to the start of its text, ↓ on its last line to the
//! end (as in macOS text fields). The field's own ↑/↓ only move between lines (gpui-kit reaches
//! the ends itself on macOS alone), so when one of them leaves the cursor where it was, the
//! cursor goes to that end instead.
//!
//! Works in every window with nothing to wire up: the cursor is noted before a plain ↑/↓ is
//! dispatched and checked after, and only when the field's own move handled the key (a list
//! that takes the arrows first, such as a suggestion popup, is left alone). Every field is
//! tracked here as it's made, since a keystroke doesn't say which entity has focus.

use gpui_kit::{
    component::input::{InputState, MoveDown, MoveToEnd, MoveToStart, MoveUp, TextareaState},
    *,
};

#[derive(Clone)]
enum Field {
    Input(WeakEntity<InputState>),
    Area(WeakEntity<TextareaState>),
}

impl Field {
    /// The cursor and selection, or None once the field is gone.
    fn state(&self, cx: &App) -> Option<(usize, std::ops::Range<usize>)> {
        match self {
            Field::Input(w) => w.upgrade().map(|e| (e.read(cx).cursor(), e.read(cx).selected_range())),
            Field::Area(w) => w.upgrade().map(|e| (e.read(cx).cursor(), e.read(cx).selected_range())),
        }
    }

    fn focused(&self, window: &Window, cx: &App) -> bool {
        match self {
            Field::Input(w) => w.upgrade().is_some_and(|e| e.read(cx).focus_handle(cx).is_focused(window)),
            Field::Area(w) => w.upgrade().is_some_and(|e| e.read(cx).focus_handle(cx).is_focused(window)),
        }
    }
}

#[derive(Default)]
struct Fields {
    all: Vec<Field>,
    /// The focused field and its cursor, noted as a plain ↑/↓ arrives.
    before: Option<(Field, usize)>,
}

impl Global for Fields {}

pub fn bind_keys(cx: &mut App) {
    cx.set_global(Fields::default());
    cx.observe_new::<InputState>(|_, _, cx| {
        let w = cx.entity().downgrade();
        cx.update_global::<Fields, _>(|f, _| f.all.push(Field::Input(w)));
    })
    .detach();
    cx.observe_new::<TextareaState>(|_, _, cx| {
        let w = cx.entity().downgrade();
        cx.update_global::<Fields, _>(|f, _| f.all.push(Field::Area(w)));
    })
    .detach();
    cx.intercept_keystrokes(|e, window, cx| {
        let k = &e.keystroke;
        let arrow = (k.key == "up" || k.key == "down") && !k.modifiers.modified();
        let before = arrow
            .then(|| {
                let field = cx.global::<Fields>().all.iter().find(|f| f.focused(window, cx)).cloned()?;
                let (cursor, sel) = field.state(cx)?;
                sel.is_empty().then_some((field, cursor))
            })
            .flatten();
        cx.update_global::<Fields, _>(|f, cx| {
            f.all.retain(|x| x.state(cx).is_some());
            f.before = before;
        });
    })
    .detach();
    cx.observe_keystrokes(|e, window, cx| {
        let Some((field, before)) = cx.update_global::<Fields, _>(|f, _| f.before.take()) else { return };
        let Some(action) = e.action.as_ref() else { return };
        let target: Box<dyn Action> = if action.partial_eq(&MoveUp) {
            Box::new(MoveToStart)
        } else if action.partial_eq(&MoveDown) {
            Box::new(MoveToEnd)
        } else {
            return;
        };
        if field.state(cx).is_some_and(|(after, _)| after == before) {
            window.dispatch_action(target, cx);
        }
    })
    .detach();
}
