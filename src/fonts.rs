//! The type set for an ask's question, and the bundled face behind it on
//! Windows and Linux.

use rune::Family;

/// Whether this platform compiles Source Serif 4 in and registers it. macOS
/// has a serif of its own for every question and carries no extra font bytes.
#[cfg(test)]
pub(crate) const EMBEDS_SERIF: bool = cfg!(any(windows, target_os = "linux"));

#[cfg(any(windows, target_os = "linux"))]
const SOURCE_SERIF_4: &[u8] = include_bytes!("../assets/fonts/source_serif.ttf");

/// The type an ask's question is set in, on its card in the Asks pane, in the
/// ask dialog and wherever the chat repeats it.
///
/// A Mac has New York under a private name only (`.New York`), so by this list
/// its questions are in Iowan Old Style, unless somebody installed Apple's
/// download of New York. On Windows and Linux Source Serif 4 comes first
/// (registered by [`register_question_serif`]), with the system serifs that
/// used to be listed after it for any character Source Serif 4 lacks. Where a
/// system has none of these, text is in the window's font.
#[cfg(target_os = "macos")]
pub(crate) const SERIF: Family = Family::Named(
    "New York, Iowan Old Style, Sitka Text, Georgia, Cambria, Noto Serif, DejaVu Serif, Liberation Serif",
);

#[cfg(not(target_os = "macos"))]
pub(crate) const SERIF: Family = Family::Named(
    "Source Serif 4, New York, Sitka Text, Iowan Old Style, Georgia, Cambria, Noto Serif, DejaVu Serif, Liberation Serif",
);

/// Registers the bundled Source Serif 4 once for the process, on Windows and
/// Linux only. Call before the first frame is measured so text never moves
/// from a fallback face into Source Serif 4 after the first frame.
///
/// On macOS this is a no-op: nothing is registered and no font bytes are in
/// the program.
pub(crate) fn register_question_serif() {
    #[cfg(any(windows, target_os = "linux"))]
    {
        static REGISTERED: std::sync::Once = std::sync::Once::new();
        REGISTERED.call_once(|| {
            // `rune::text::add_font` is `rune_text::add_font` re-exported, so
            // the app needs no direct dependency on `rune-text`. It adds the
            // face to the process-wide font collection that every window,
            // headless picture and `measure` call on every thread reads.
            let _ = rune::text::add_font(SOURCE_SERIF_4);
        });
    }
}

#[cfg(test)]
mod tests;
