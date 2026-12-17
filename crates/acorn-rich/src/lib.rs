//! Rich message text for GPUI apps. First made for Puzil.
//!
//! - [`doc`]: the block/inline document a message is parsed into (by an app's own parser,
//!   e.g. Zulip HTML, or by [`markdown`] for the Markdown chat networks use).
//! - [`paragraph`]: one paragraph as a single GPUI text layout plus inline *atoms* (typeset
//!   math, custom emoji, pill padding, badges, or a plain reserved slot) painted into
//!   exact-width runs of spacer glyphs, so they wrap like letters.
//! - [`build`]: document inlines to paragraphs, in the app's colours and fonts.
//! - [`element`]: the paragraph element, with links, badge clicks, and a [`Selection`] shared
//!   by a list's paragraphs (drag, double and triple click, Shift-click, copy, and the link
//!   under a right-click for the app's context menu).
//!
//! Register [`fonts`] once at startup. Without the `ui` feature (default on) only [`doc`]
//! and [`markdown`] are built, with no GPUI.

#[cfg(feature = "ui")]
pub mod build;
pub mod doc;
#[cfg(feature = "ui")]
pub mod element;
pub mod markdown;
#[cfg(feature = "ui")]
pub mod paragraph;

#[cfg(feature = "ui")]
pub use build::{BuildCtx, ImageLookup, InlineColors, build, build_code, build_display_math, push_inlines};
pub use doc::{Block, Inline, Media, MediaKind, MentionKind, Row, Style};
#[cfg(feature = "ui")]
pub use element::{BadgeHandler, ContextHit, LinkHandler, Pos, RichColors, RichText, Selection, USER_LINK, animation_frame};
#[cfg(feature = "ui")]
pub use paragraph::{Atom, AtomKind, Builder, Mark, Paragraph, Seg, copy_text};

/// The spacer font: U+E000+k advances 2^k units, so a run of them reserves any width.
pub const ATOM_FAMILY: &str = "AcornAtoms";
/// JetBrains Mono at 0.875 of the size asked, for code inside a line of text (a run can't
/// change its line's size, and full-size mono looks too big next to proportional text).
pub const INLINE_MONO_FAMILY: &str = "Acorn Inline Mono";

/// The fonts paragraphs need ([`ATOM_FAMILY`], [`INLINE_MONO_FAMILY`]; SIL Open Font License
/// for the mono), for `cx.text_system().add_fonts`.
#[cfg(feature = "ui")]
pub fn fonts() -> Vec<std::borrow::Cow<'static, [u8]>> {
    vec![
        std::borrow::Cow::Borrowed(include_bytes!("../fonts/AcornAtoms.ttf")),
        std::borrow::Cow::Borrowed(include_bytes!("../fonts/AcornInlineMono-Regular.ttf")),
        std::borrow::Cow::Borrowed(include_bytes!("../fonts/AcornInlineMono-Bold.ttf")),
    ]
}
