# gpui_platform_apple 0.3.0, patched for Acorn apps (first made for Puzil)

GPUI's Metal renderer and CoreText text system for macOS from crates.io (Apache-2.0, see
`LICENSE-APACHE`), with two changes:

1. **`src/metal_renderer.rs`: `maximumDrawableCount` is 2, not 3.** Each drawable is window-sized
   (~17 MB at 1280×860 on a 2× display), and Puzil's frames take a few milliseconds of a 16.7 ms
   budget, so a third buffer only costs memory. Upstream 0.3.0 still asks for 3.
2. **`src/text_system.rs`: the installed font families are listed on a background thread** from
   the moment the text system is created, and the first `all_font_names` call takes that list.
   gpui-component's theme asks for it during `init`, on the main thread, where it cost ~20 ms
   of launch. Later calls list the fonts again, as before. Upstream 0.3.0 still lists them on
   the caller's thread.

Until gpui-kit 1.0 this was `gpui-pre-apple` 0.3.15 (vendor/gpui-pre-apple). Before 0.3.15 it
also paced frames with `CVDisplayLink` instead of `CAMetalDisplayLink`; GPUI now paces with
`CADisplayLink`, so that patch is long gone.

Applied with `[patch.crates-io]` in the workspace `Cargo.toml`. To update GPUI, copy the new
release over this folder (without examples, benches or tests) and reapply the changes (search
for `Acorn:`).
