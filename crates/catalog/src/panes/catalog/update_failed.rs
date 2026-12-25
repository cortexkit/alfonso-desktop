//! The words for a computer whose last attempt to build its set of packages
//! failed (the `pending_error` of its installed list). A version waiting
//! there reads "Couldn’t update" instead of "Not ready yet", with a quiet line
//! saying why and that the computer tries again on its own. Entorhinal's
//! published meaning of each code is put in the person's words; a code it
//! may add later is shown as it is.

use crate::wire::commands::module_name;
use crate::wire::projects::review::PendingError;

/// The status of a version that can't become ready until the computer's
/// next build succeeds.
pub const COULDNT_UPDATE: &str = "Couldn\u{2019}t update";

/// Said after every reason: the computer retries without anyone acting.
const RETRIES: &str = "It tries again by itself.";

/// Why the update failed, then that it is retried: "Recall refused the new
/// package set. It tries again by itself." A code that names a module says
/// which one when the computer reports it, and "A module" when it doesn't.
pub fn line(error: &PendingError) -> String {
    format!("{} {RETRIES}", reason(error))
}

fn reason(error: &PendingError) -> String {
    let module = error.module_id.as_deref().map(module_name);
    match (error.code.as_str(), module) {
        ("consumer_unavailable", Some(name)) => {
            format!("{name}, which uses these packages, didn\u{2019}t answer its check.")
        }
        ("consumer_unavailable", None) => {
            "A module that uses these packages didn\u{2019}t answer its check.".into()
        }
        ("consumer_refused", Some(name)) => format!("{name} refused the new package set."),
        ("consumer_refused", None) => "A module refused the new package set.".into(),
        ("consumer_contract_violation", Some(name)) => {
            format!("{name} answered its check with a reply this computer couldn\u{2019}t use.")
        }
        ("consumer_contract_violation", None) => {
            "A module answered its check with a reply this computer couldn\u{2019}t use.".into()
        }
        ("registry_timeout", _) => "The package server didn\u{2019}t answer in time.".into(),
        ("publisher_trust_required", _) => {
            "This computer hasn\u{2019}t approved the publisher of a third-party package yet."
                .into()
        }
        ("plan_stale", _) => "The package set changed while this computer was preparing it; \
             the next attempt uses the new set."
            .into(),
        // A code with no published meaning stays out of the sentence: the
        // person can't act on a wire word, and the log keeps it.
        _ => "The update stopped for a reason this app doesn’t know yet.".into(),
    }
}

#[cfg(test)]
mod tests;
