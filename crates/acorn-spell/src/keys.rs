//! Which letters sit on neighbouring keys of the keyboard layout in use, so autocorrect can
//! tell a slip of the finger (tesr → test) from a different word (zulip → tulip).
//!
//! On Linux the keys are read from the xkb keymap the display server sent GPUI (Acorn's
//! patched gpui_platform_linux hands it over): what each physical key of the three letter rows
//! types on the layout in effect. Elsewhere, or before a keymap arrives, nothing is known and
//! autocorrect leaves wrong letters alone.

/// A layout's letter rows, top first: `rows[r][c]` is what the key `c` from the left types.
type Rows = Vec<Vec<Option<char>>>;

#[cfg(test)]
thread_local! {
    static TEST_ROWS: std::cell::RefCell<Option<Rows>> = const { std::cell::RefCell::new(None) };
}

/// Whether `a` and `b` are on touching keys (same row, or the row above or below).
pub fn near(a: char, b: char) -> bool {
    let Some(rows) = rows() else { return false };
    let low = |c: char| c.to_lowercase().next().unwrap_or(c);
    let pos = |ch: char| {
        rows.iter().enumerate().find_map(|(r, row)| row.iter().position(|k| k.is_some_and(|k| low(k) == ch)).map(|c| (r as i32, c as i32)))
    };
    let (Some((ra, ca)), Some((rb, cb))) = (pos(low(a)), pos(low(b))) else { return false };
    // Rows are staggered: each key touches the one below it and the one below-left.
    match rb - ra {
        0 => (ca - cb).abs() == 1,
        1 => cb == ca || cb == ca - 1,
        -1 => ca == cb || ca == cb - 1,
        _ => false,
    }
}

#[cfg(test)]
fn rows() -> Option<Rows> {
    TEST_ROWS.with(|r| r.borrow().clone())
}

#[cfg(test)]
pub(crate) fn set_test_rows(rows: &[&str]) {
    TEST_ROWS.with(|r| *r.borrow_mut() = Some(rows.iter().map(|r| r.chars().map(Some).collect()).collect()));
}

#[cfg(all(not(test), target_os = "linux"))]
fn rows() -> Option<Rows> {
    gpui_platform_linux::with_xkb_keymap(read_rows)
}

/// What the letter rows type on a keymap's layout `layout`.
#[cfg(target_os = "linux")]
fn read_rows(keymap: &gpui_platform_linux::xkbcommon::xkb::Keymap, layout: u32) -> Rows {
    use gpui_platform_linux::xkbcommon::xkb;
    // evdev codes of each row from its left letter key (Q on QWERTY) to the right end; xkb's
    // codes are 8 higher.
    [16..=27u32, 30..=40, 44..=53]
        .into_iter()
        .map(|row| {
            row.map(|code| {
                let syms = keymap.key_get_syms_by_level(xkb::Keycode::new(code + 8), layout, 0);
                syms.first().and_then(|s| char::from_u32(xkb::keysym_to_utf32(*s))).filter(|c| c.is_alphabetic())
            })
            .collect()
        })
        .collect()
}

#[cfg(all(not(test), not(target_os = "linux")))]
fn rows() -> Option<Rows> {
    None
}

#[cfg(test)]
mod tests {
    use super::{near, set_test_rows};

    #[test]
    fn neighbours_follow_the_layout() {
        assert!(!near('t', 'r')); // no layout yet
        set_test_rows(&["qwertyuiop", "asdfghjkl", "zxcvbnm"]);
        assert!(near('t', 'r') && near('q', 'a') && near('w', 'a') && near('a', 'z') && near('S', 'z'));
        assert!(!near('z', 't') && !near('q', 's') && !near('a', 'p'));
        // Dvorak: the key right of a is o.
        set_test_rows(&["',.pyfgcrl", "aoeuidhtns", ";qjkxbmwvz"]);
        assert!(near('a', 'o') && !near('a', 's'));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_xkb_layouts() {
        use gpui_platform_linux::xkbcommon::xkb;
        let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let rows = |layout: &str, variant: &str| {
            let km = xkb::Keymap::new_from_names(&ctx, "evdev", "", layout, variant, None, xkb::KEYMAP_COMPILE_NO_FLAGS).unwrap();
            super::read_rows(&km, 0)
        };
        let us = rows("us", "");
        assert_eq!(us[0][0..3], [Some('q'), Some('w'), Some('e')]);
        assert_eq!(us[1][9], None); // ;
        assert_eq!(rows("us", "dvorak")[1][0..3], [Some('a'), Some('o'), Some('e')]);
        assert_eq!(rows("de", "")[0][5], Some('z'));
        // Two layouts: the second one's keys.
        let km = xkb::Keymap::new_from_names(&ctx, "evdev", "", "us,fr", "", None, xkb::KEYMAP_COMPILE_NO_FLAGS).unwrap();
        assert_eq!(super::read_rows(&km, 1)[0][0], Some('a'));
    }
}
