# gpui-pre-macos 0.3.15, patched for Acorn apps (first made for Puzil)

GPUI's macOS platform crate from crates.io (Apache-2.0, see `LICENSE-APACHE`), with one change:

1. **The keyboard layout is looked up when first asked for** (`src/keyboard.rs`, `src/platform.rs`),
   not when the platform starts: the first input-source lookup costs ~11 ms of launch. Puzil asks
   for it right after its first frame.

Until 0.3.14 this crate also paused the `CVDisplayLink` path while a window was idle. 0.3.15 paces
windows on macOS 14+ with the view's `CADisplayLink`, which pauses itself after a tick in which GPUI
neither presented nor asked for a frame, so that patch is gone.

Applied with `[patch.crates-io]` in the workspace `Cargo.toml`. To update GPUI, copy the new
release over this folder and reapply the changes (search for `Acorn:`).
