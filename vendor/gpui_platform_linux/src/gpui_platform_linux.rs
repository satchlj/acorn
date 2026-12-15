#![cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux;

pub use linux::{current_platform, linux_platform};
// Acorn: the keymap, for apps (see `linux/keyboard.rs`), and the xkbcommon it's from.
#[cfg(any(feature = "wayland", feature = "x11"))]
pub use linux::with_xkb_keymap;
#[cfg(any(feature = "wayland", feature = "x11"))]
pub use xkbcommon;
