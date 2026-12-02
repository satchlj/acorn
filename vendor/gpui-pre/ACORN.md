# gpui-pre 0.3.15, patched for Acorn apps (first made for Puzil)

GPUI's core crate from crates.io (Apache-2.0, see `LICENSE-APACHE`), `src` only (no examples,
benches or tests), with one change:

1. **Window zoom: `Window::zoom` and `Window::set_zoom`** (`src/window.rs`, `src/platform.rs`).
   A zoomed window renders at `zoom` times the display's scale factor over a logical size
   `zoom` times smaller, so everything it draws (text, spacing, images) is magnified and stays
   sharp, as zooming a web page does. Pointer positions and pixel scroll distances from the
   platform are divided by `zoom` before dispatch; what the window hands back to the platform
   (IME rectangles, the window menu position, client insets, `resize`) is multiplied by it.
   Native chrome (macOS traffic lights) doesn't zoom; the app moves it if it needs to.

Applied with `[patch.crates-io]` in the workspace `Cargo.toml`. To update GPUI, copy the new
release's `src` over this folder and reapply the change (search for `Acorn:`).
