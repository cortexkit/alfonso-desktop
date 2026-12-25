//! Whether a typed confirmation's summary may be put in front of the person.

/// The refusal code a typed confirmation arrives under, which its summary
/// must not merely repeat.
pub(super) const TYPED_CONFIRMATION_CODE: &str = "fed_operator_typed_confirmation_required";

/// Whether `summary`, which arrived with refusal `code`, can be shown whole
/// for the person to confirm. A rejected summary either says nothing (empty,
/// only spaces, or the refusal code itself), could hide or reorder what it
/// shows (control characters other than line breaks, and the characters that
/// override the direction of text), or reads as a key or token rather than a
/// description of the change (a run of 32 or more hex digits). A summary that
/// fails is treated as a refused set-up and is never shown beside a Confirm.
pub(crate) fn summary_is_showable(summary: &str, code: &str) -> bool {
    let text = summary.trim();
    !text.is_empty()
        && text != code
        && !summary
            .chars()
            .any(|c| (c.is_control() && !matches!(c, '\n' | '\r')) || overrides_direction(c))
        && longest_hex_run(summary) < 32
}

/// The characters that embed, override or isolate the direction of a run of
/// text, which can show text in another order than the order it is stored in.
fn overrides_direction(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn longest_hex_run(text: &str) -> usize {
    text.chars()
        .fold((0, 0), |(run, longest), c| {
            let run = if c.is_ascii_hexdigit() { run + 1 } else { 0 };
            (run, longest.max(run))
        })
        .1
}
