//! Omarchy's desktop theme. Omarchy keeps the active theme's palette in
//! `~/.local/state/omarchy/current/theme/colors.toml`: a `mode` (dark or light) and named
//! colours (four backgrounds, four foregrounds, `accent`, `selection`, `muted` and the
//! terminal colours). [`Palette::Omarchy`](crate::Palette::Omarchy) is built from it, and
//! [`watch`] follows `omarchy theme set`, which swaps the theme folder in and then rewrites
//! `theme.generation` and `theme.name` beside it.

use std::{cell::RefCell, collections::HashMap, path::PathBuf};

use gpui_kit::*;

use crate::{Spec, Theme, c};

thread_local! {
    /// The theme read last; kept when the file goes missing or breaks mid-switch.
    static CURRENT: RefCell<Option<Theme>> = const { RefCell::new(None) };
}

/// `~/.local/state/omarchy/current`, where Omarchy keeps the active theme. Omarchy writes
/// this path under the home folder whatever `XDG_STATE_HOME` says.
fn state_dir() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state/omarchy/current"))
}

fn colors_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("theme/colors.toml"))
}

/// Whether Omarchy's theme is there to follow (read at [`load`]).
pub fn available() -> bool {
    CURRENT.with(|c| c.borrow().is_some())
}

/// The Omarchy theme, if one has been read.
pub fn theme() -> Option<Theme> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Reads the current theme file. Returns whether the theme changed; an unreadable file
/// changes nothing.
pub fn load() -> bool {
    let Some(next) = colors_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| parse(&s)) else {
        return false;
    };
    CURRENT.with(|c| {
        let mut c = c.borrow_mut();
        if c.as_ref() == Some(&next) {
            return false;
        }
        *c = Some(next);
        true
    })
}

/// Reads the theme now and calls `changed` each time Omarchy switches theme afterwards. Does
/// nothing where there's no Omarchy theme.
pub fn watch(cx: &mut App, changed: impl Fn(&mut App) + 'static) {
    load();
    #[cfg(target_os = "linux")]
    if available()
        && let Some(dir) = state_dir()
    {
        let (tx, rx) = async_channel::unbounded::<()>();
        let spawned = std::thread::Builder::new().name("omarchy-theme".into()).spawn(move || {
            use inotify::{Inotify, WatchMask};
            let Ok(mut ino) = Inotify::init() else { return };
            // The theme folder is renamed into place, then the two files rewritten.
            if ino.watches().add(&dir, WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO | WatchMask::CREATE).is_err() {
                return;
            }
            let mut buf = [0u8; 4096];
            while let Ok(events) = ino.read_events_blocking(&mut buf) {
                let relevant = events.into_iter().any(|e| e.name.is_some_and(|n| n == "theme" || n == "theme.name" || n == "theme.generation"));
                if relevant && tx.send_blocking(()).is_err() {
                    return;
                }
            }
        });
        if spawned.is_err() {
            return;
        }
        cx.spawn(async move |cx| {
            while rx.recv().await.is_ok() {
                while rx.try_recv().is_ok() {}
                if cx.update(|_| load()) {
                    cx.update(|cx| changed(cx));
                }
            }
        })
        .detach();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (cx, changed);
}

fn hex(s: &str) -> Option<u32> {
    let h = s.trim().strip_prefix('#')?;
    let h = if h.len() == 8 { &h[..6] } else { h };
    (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten()
}

/// `a` moved `t` of the way to `b`, per sRGB channel.
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 0xff) as f32, ((b >> s) & 0xff) as f32);
        ((x + (y - x) * t).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

/// The theme a `colors.toml` describes, or `None` when it lacks the basics.
pub fn parse(src: &str) -> Option<Theme> {
    let mut v: HashMap<&str, &str> = HashMap::new();
    for line in src.lines() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        if let Some((k, val)) = line.split_once('=') {
            let val = val.trim();
            // Colours are quoted ("#rrggbb"), so a '#' outside quotes starts a comment.
            let val = match val.strip_prefix('"') {
                Some(s) => s.split('"').next().unwrap_or(""),
                None => val.split_whitespace().next().unwrap_or(""),
            };
            v.insert(k.trim(), val);
        }
    }
    let col = |k: &str| v.get(k).and_then(|s| hex(s));
    let bg = col("background")?;
    let fg = col("foreground")?;
    let lum = |x: u32| (0.299 * ((x >> 16) & 0xff) as f32 + 0.587 * ((x >> 8) & 0xff) as f32 + 0.114 * (x & 0xff) as f32) / 255.;
    let dark = match v.get("mode") {
        Some(&"light") => false,
        Some(&"dark") => true,
        _ => lum(bg) < 0.5,
    };
    let or = |k: &str, d: u32| col(k).unwrap_or(d);
    // Many themes' dark_foreground and muted are too dim for secondary text, so those are
    // mixed from the foreground instead.
    let muted = mix(bg, fg, 0.65);
    let faint = mix(bg, fg, 0.45);
    let accent = or("accent", or("blue", fg));
    let red = or("red", accent);
    let spec = Spec {
        dark,
        rail: or("darker_background", mix(bg, if dark { 0 } else { 0xffffff }, 0.3)),
        sidebar: or("dark_background", mix(bg, if dark { 0 } else { 0xffffff }, 0.15)),
        bg,
        hover: mix(bg, fg, 0.05),
        selected: or("selection", mix(bg, fg, 0.14)),
        panel: or("lighter_background", mix(bg, fg, 0.04)),
        border: mix(bg, fg, 0.12),
        fg,
        fg_strong: or("bright_foreground", fg),
        muted,
        faint,
        accent,
        link: or("blue", accent),
        mention: red,
        code_bg: or("dark_background", mix(bg, fg, 0.04)),
    };
    let yellow = c(or("yellow", accent));
    Some(Theme {
        selection: c(or("selection", mix(bg, accent, 0.3))),
        passage: yellow.opacity(if dark { 0.25 } else { 0.3 }),
        mention_me_bg: yellow.opacity(if dark { 0.22 } else { 0.25 }),
        mention_me_fg: if dark { yellow } else { c(mix(or("yellow", accent), fg, 0.35)) },
        code_kw: c(or("magenta", accent)),
        code_str: c(or("green", fg)),
        code_comment: c(or("muted", faint)),
        code_num: c(or("orange", or("yellow", fg))),
        code_fn: c(or("blue", accent)),
        ..spec.theme()
    })
}

#[cfg(test)]
mod tests {
    use super::{mix, parse};
    use crate::c;

    const MEADOW_NIGHT: &str = r##"
mode = "dark"

accent = "#f0897c"
selection = "#2f403a"
muted = "#566860"

background = "#141c19"
dark_background = "#0f1613"
darker_background = "#0a0f0d"
lighter_background = "#1e2925"

foreground = "#d6dfd9" # a comment
bright_foreground = "#f4f8f5"
red = "#e8646a"
blue = "#6ea6c8"
"##;

    #[test]
    fn reads_meadow_night() {
        let t = parse(MEADOW_NIGHT).unwrap();
        assert!(t.dark);
        assert_eq!(t.bg, c(0x141c19));
        assert_eq!(t.sidebar, c(0x0f1613));
        assert_eq!(t.rail, c(0x0a0f0d));
        assert_eq!(t.accent, c(0xf0897c));
        assert_eq!(t.link, c(0x6ea6c8));
        assert_eq!(t.danger, c(0xe8646a));
    }

    #[test]
    fn needs_background_and_foreground() {
        assert!(parse("mode = \"dark\"\naccent = \"#ffffff\"").is_none());
        let t = parse("background = \"#ffffff\"\nforeground = \"#000000\"").unwrap();
        assert!(!t.dark);
    }

    #[test]
    fn mixes() {
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x808080);
        assert_eq!(mix(0x102030, 0x102030, 0.3), 0x102030);
    }
}
