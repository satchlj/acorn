# gpui-pre-apple 0.3.15, patched for Acorn apps (first made for Puzil)

GPUI's macOS renderer from crates.io (Apache-2.0, see `LICENSE-APACHE`), with two changes:

1. **`src/metal_renderer.rs`: `maximumDrawableCount` is 2, not 3.** Each drawable is window-sized
   (~17 MB at 1280×860 on a 2× display), and Puzil's frames take a few milliseconds of a 16.7 ms
   budget, so a third buffer only costs memory.
2. **`src/text_system.rs`: the installed font families are listed on a background thread** from
   the moment the text system is created, and the first `all_font_names` call takes that list.
   gpui-component's theme asks for it during `init`, on the main thread, where it cost ~20 ms
   of launch. Later calls list the fonts again, as before.

Until 0.3.14 this crate also paced frames with `CVDisplayLink` instead of `CAMetalDisplayLink`,
which kept four drawables in flight whatever the layer asked for. 0.3.15 replaced
`CAMetalDisplayLink` with `CADisplayLink`, which only paces frames: the renderer takes drawables
from the layer and presents them at once, so that patch is gone.

Applied with `[patch.crates-io]` in the workspace `Cargo.toml`. To update GPUI, copy the new
release over this folder and reapply the changes (search for `Acorn:`).
