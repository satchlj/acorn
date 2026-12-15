# gpui_platform_linux 0.3.0, patched for Acorn apps (first made for Puzil)

GPUI's Linux platform crate from crates.io (Apache-2.0, see `LICENSE-APACHE`), with two changes:

1. **The xkb keymap is handed to apps** (`src/linux/keyboard.rs`, `src/gpui_platform_linux.rs`,
   `src/linux.rs`, and one line in each of `src/linux/wayland/client.rs` and
   `src/linux/x11/client.rs`). GPUI keeps the keymap the compositor or X server sends but only
   says the layout's name. `gpui_platform_linux::with_xkb_keymap(|keymap, layout| …)` gives
   the keymap and the layout in effect, and `gpui_platform_linux::xkbcommon` is the xkbcommon
   it's from. acorn-spell uses it to know which letters sit on neighbouring keys, so
   autocorrect only swaps a letter for one a finger could have slipped to.

2. **A window can be activated with another process's token** (`src/linux/wayland/window.rs`):
   `activate_with_token` passes a token handed over by a second launch (its
   `XDG_ACTIVATION_TOKEN`) to `xdg_activation_v1.activate`, so the compositor focuses the
   running window. See gpui's `Window::activate_window_with_token`.

Until gpui-kit 1.0 this was `gpui-pre-linux` 0.3.15 (vendor/gpui-pre-linux), whose library was
named `gpui_linux`.

Applied with `[patch.crates-io]` in the workspace `Cargo.toml`. To update GPUI, copy the new
release over this folder (without examples, benches or tests) and reapply the changes (search
for `Acorn:`).
