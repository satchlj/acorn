# gpui_renderer_wgpu 0.3.0, patched for Acorn apps

GPUI's wgpu renderer and Linux text system from crates.io (Apache-2.0, see `LICENSE-APACHE`),
with two changes:

1. **Glyphs are drawn where layout put them** (`src/cosmic_text_system.rs`).
   `Window::paint_glyph` places each glyph on a whole device pixel and picks a quarter-pixel
   variant for the rest, measured in device pixels. Swash draws at device size, so the variant
   is the offset as it stands. Upstream divided it by the scale factor as well, as the Core Text
   backend must because its canvas is scaled, which at 2x put every glyph up to 3/8 px from its
   place: letter spacing went uneven and stems straddled pixel columns.

2. **Emoji are drawn as emoji** (`src/cosmic_text_system.rs`). cosmic-text falls back to the
   first font that has a character and tries the symbol fonts before the emoji font, so an emoji
   both have (😐, ☺️) was drawn as an outline among coloured ones. Characters that are emoji by
   default, or followed by U+FE0F, now go to Noto Color Emoji; symbols that are only sometimes
   emoji (↔, ▶) still don't.

Applied with `[patch.crates-io]` in the workspace `Cargo.toml`. To update GPUI, copy the new
release over this folder (without benches) and reapply the changes (search for `Acorn:`).
