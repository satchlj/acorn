# gpui_renderer_wgpu 0.3.0, patched for Acorn apps

GPUI's wgpu renderer and Linux text system from crates.io (Apache-2.0, see `LICENSE-APACHE`),
with one change:

1. **Glyphs are drawn where layout put them** (`src/cosmic_text_system.rs`).
   `Window::paint_glyph` places each glyph on a whole device pixel and picks a quarter-pixel
   variant for the rest, measured in device pixels. Swash draws at device size, so the variant
   is the offset as it stands. Upstream divided it by the scale factor as well, as the Core Text
   backend must because its canvas is scaled, which at 2x put every glyph up to 3/8 px from its
   place: letter spacing went uneven and stems straddled pixel columns.

Applied with `[patch.crates-io]` in the workspace `Cargo.toml`. To update GPUI, copy the new
release over this folder (without benches) and reapply the change (search for `Acorn:`).
