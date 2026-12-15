# gpui_platform_macos 0.3.0, patched for Acorn apps (first made for Puzil)

GPUI's macOS platform crate from crates.io (Apache-2.0, see `LICENSE-APACHE`), with one change:

1. **The keyboard layout is looked up when first asked for** (`src/keyboard.rs`, `src/platform.rs`),
   not when the platform starts: the first input-source lookup costs ~11 ms of launch. Puzil asks
   for it right after its first frame. Upstream 0.3.0 still looks it up at startup.

Until gpui-kit 1.0 this was `gpui-pre-macos` 0.3.15 (vendor/gpui-pre-macos). Before 0.3.15 it
also paused the `CVDisplayLink` path while a window was idle; GPUI now paces windows with the
view's `CADisplayLink`, which pauses itself, so that patch is long gone.

Applied with `[patch.crates-io]` in the workspace `Cargo.toml`. To update GPUI, copy the new
release over this folder (without examples, benches or tests) and reapply the change (search
for `Acorn:`).
