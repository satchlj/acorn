use gpui::{PlatformKeyboardLayout, SharedString};

// Acorn: the keymap the compositor (Wayland) or X server sent, and the layout in effect, so an
// app can ask what each physical key types (Acorn's spellchecker does, to tell slips of the
// finger from other words). Kept on the main thread, where both clients run.
#[cfg(any(feature = "wayland", feature = "x11"))]
thread_local! {
    static XKB_KEYMAP: std::cell::RefCell<Option<(xkbcommon::xkb::Keymap, u32)>> = const { std::cell::RefCell::new(None) };
}

/// Acorn: calls `f` with the current xkb keymap and the index of the layout in effect, once
/// the display server has sent one. Main thread only.
#[cfg(any(feature = "wayland", feature = "x11"))]
pub fn with_xkb_keymap<R>(f: impl FnOnce(&xkbcommon::xkb::Keymap, u32) -> R) -> Option<R> {
    XKB_KEYMAP.with(|k| k.borrow().as_ref().map(|(keymap, layout)| f(keymap, *layout)))
}

#[cfg(any(feature = "wayland", feature = "x11"))]
pub(crate) fn set_xkb_keymap(keymap: xkbcommon::xkb::Keymap, layout: u32) {
    XKB_KEYMAP.with(|k| *k.borrow_mut() = Some((keymap, layout)));
}

#[derive(Clone)]
pub(crate) struct LinuxKeyboardLayout {
    name: SharedString,
}

impl PlatformKeyboardLayout for LinuxKeyboardLayout {
    fn id(&self) -> &str {
        &self.name
    }

    fn name(&self) -> &str {
        &self.name
    }
}

impl LinuxKeyboardLayout {
    pub(crate) fn new(name: SharedString) -> Self {
        Self { name }
    }
}
