//! Words about an Alfonso's flows that the Flows tab of the page showing
//! what it is made of (the app's `dialog::persona_config`) says: what a
//! list says while its reads are on their way or once they found nothing,
//! the persona flow switch's labels, and why the persona's own list of
//! flows is missing. The details dialog itself no longer lists flows; that
//! tab is the one list of an Alfonso's flows, and it names these words from
//! here.

use crate::panes::flows as place;

pub const NONE: &str = "None";
pub const READING: &str = "Reading…";
pub const TURN_OFF: &str = "Turn off";
pub const TURN_ON: &str = "Turn on";
pub use place::SWITCH_REFUSED;

/// The words a persona flow's switch is read out with: what it does to
/// which flow, as "Turn off Tidy the board".
pub fn switch_label(label: &str, title: &str) -> String {
    format!("{label} {title}")
}

/// Why the flows the persona turned off can't be listed: Prefrontal's
/// list couldn't be read. The failure itself is logged where it arrives.
pub fn persona_failure(name: &str) -> String {
    format!(
        "{module} couldn\u{2019}t list the automations {name}\u{2019}s persona gives it.",
        module = crate::module_names::PREFRONTAL
    )
}

#[cfg(test)]
mod tests;
