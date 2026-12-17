# gpui 0.3.0, patched for Acorn apps (first made for Puzil)

GPUI's core crate from crates.io (Apache-2.0, see `LICENSE-APACHE`), `src` only (no examples,
benches or tests), with four changes:

1. **Window zoom: `Window::zoom` and `Window::set_zoom`** (`src/window.rs`, `src/platform.rs`).
   A zoomed window renders at `zoom` times the display's scale factor over a logical size
   `zoom` times smaller, so everything it draws (text, spacing, images) is magnified and stays
   sharp, as zooming a web page does. Pointer positions and pixel scroll distances from the
   platform are divided by `zoom` before dispatch; what the window hands back to the platform
   (IME rectangles, the window menu position, client insets, `resize`) is multiplied by it.
   Native chrome (macOS traffic lights) doesn't zoom; the app moves it if it needs to.
   (Upstream's `Window::zoom_window` is the macOS title-bar zoom, unrelated.)

2. **Activating a window with a handed-over token: `Window::activate_window_with_token`**
   (`src/window.rs`, `src/platform.rs`). A second launch of a single-instance app gets the
   launcher's `XDG_ACTIVATION_TOKEN`; the running instance needs that token to be given focus
   on Wayland. `PlatformWindow::activate_with_token` defaults to `activate`; the Wayland window
   in gpui_platform_linux implements it. acorn-app's `instance::serve` uses it. (Upstream now
   takes the token a window was itself launched with from the environment, but has no way to
   pass one in from another process.)

3. **An image takes its picture's shape only for a size left `auto`** (`src/elements/img.rs`).
   Upstream gives every `img` the picture's aspect ratio. With both sizes set as percentages
   (`size_full`) and a parent still being measured, the percentages can't resolve and the
   aspect ratio decides the height instead, so a portrait picture in a square `object_fit`
   box (a round avatar) grew out of it into a pill.

4. **Text tells layout where its baseline is** (`src/taffy.rs`, `src/elements/text.rs`,
   `src/window.rs`). Taffy aligns `items_baseline` rows by each item's first baseline, but
   GPUI never gave it one, so every text box counted as having its baseline at its bottom and
   a smaller label beside a title sat low. A text element now records where its first line's
   baseline falls (its glyphs' ascent and descent centred in the line height, as
   `Line::paint` draws them) and the layout engine hands that to Taffy for the node.

5. **A pointer that has left the window hovers nothing** (`src/window.rs`,
   `src/elements/div.rs`). On `MouseExited` upstream clears `on_hover`, but keeps the last
   pointer position, and the next frame's hit test used it, so the element under it was
   hovered again and stayed hovered after the pointer went to another window (a hover
   toolbar stuck on, on Hyprland, whenever the pointer left fast enough that the last motion
   event was still over it). `Window::mouse_in_window` is now false from `MouseExited` until
   the next pointer event; while it is false hit tests are empty and tooltips don't open.

Until gpui-kit 1.0 this was the `gpui-pre` 0.3.15 snapshot (vendor/gpui-pre); the first three
changes carried over to the official `gpui` 0.3.0.

Applied with `[patch.crates-io]` in the workspace `Cargo.toml`. To update GPUI, copy the new
release's `src` over this folder and reapply the changes (search for `Acorn:`).
