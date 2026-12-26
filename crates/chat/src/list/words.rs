//! What the person reads when a chat's list can't be read.
//!
//! The follower knows only the [`Failure`]. The sentences are the ones every
//! read of a chat had before chats came as one list, and one of its own: what
//! to do when the computer's Chat Views is too old to serve a chat this way.

use super::follow::Failure;
use crate::module_names::{made_of_id, plain};
use crate::refusal::{CHAT_NO_LONGER_KEPT, Refusal, moved_away, not_offered, read_refusal};
use crate::transcript::{NotReadable, Unlocking, archived_chat_id, archived_words};
use occipital_chat_list::Entry;
use subc_protocol::ErrorBody;

/// What the sentences call those they speak about.
#[derive(Clone, Copy, Debug)]
pub struct Names<'a> {
    /// The Fonso whose chat it is.
    pub fonso: &'a str,
    /// The computer that serves the chat, as it stands inside a sentence.
    pub computer: &'a str,
}

/// Stands over a chat whose rows are there while nothing new comes to it.
pub const STANDS_STILL: &str =
    "New messages aren\u{2019}t coming in right now. The app tries again.";

/// The sentence for `failure`. Its code and the service's own words are for
/// the log, and the app writes them there.
pub fn words(failure: &Failure, names: Names<'_>) -> String {
    let Failure::Refused {
        code,
        message,
        detail,
    } = failure
    else {
        return "Chat Views can’t be reached right now.".into();
    };
    let refusal = ErrorBody {
        code: code.clone(),
        message: message.clone(),
        detail: detail.clone(),
    };
    // An archived chat is refused with the code of one that moved away.
    if archived_chat_id(&refusal).is_some() {
        return archived_words(names.fonso);
    }
    if code == NotReadable::CODE {
        return NotReadable::WORDS.into();
    }
    if let Some(unlocking) = Unlocking::from_refusal(&refusal) {
        return unlocking.words().into();
    }
    if let Some(program) = away(&refusal) {
        return not_running(program);
    }
    if moved_away(&Refusal::Module(refusal)) {
        return "This Fonso now lives on another computer, and this app can’t read its chat \
                there yet."
            .into();
    }
    if not_offered(code) {
        return format!("Update CortexKit on {} to read this chat.", names.computer);
    }
    read_refusal(
        "occipital",
        "Chat Views",
        "this chat",
        code,
        true,
        Some(CHAT_NO_LONGER_KEPT),
    )
    .unwrap_or_else(|| "Chat Views isn’t running right now.".into())
}

/// The program that runs the chat, where Chat Views says that it isn't running
/// or isn't ready yet. Chat Views itself is fine then.
fn away(refusal: &ErrorBody) -> Option<&str> {
    let detail = refusal.detail.as_ref()?;
    let is_away = detail.get("cause")?.as_str()? == "runner_away";
    detail.get("runner")?.as_str().filter(|_| is_away)
}

/// What stands over the rows of a chat to which nothing new comes: which
/// program isn't running, where the chat's own entry or the `failure` of its
/// watch says so, and otherwise [`STANDS_STILL`].
pub fn over_rows(chat: Option<&Entry>, failure: Option<&Failure>) -> String {
    let said = |refusal: ErrorBody| {
        let unlocking = Unlocking::from_refusal(&refusal).map(|it| it.words().to_owned());
        unlocking.or_else(|| away(&refusal).map(not_running))
    };
    chat.and_then(trouble)
        .and_then(said)
        .or_else(|| failure.and_then(refusal).and_then(said))
        .unwrap_or_else(|| STANDS_STILL.into())
}

fn refusal(failure: &Failure) -> Option<ErrorBody> {
    let Failure::Refused {
        code,
        message,
        detail,
    } = failure
    else {
        return None;
    };
    Some(ErrorBody {
        code: code.clone(),
        message: message.clone(),
        detail: detail.clone(),
    })
}

/// Why nothing comes from the program that runs the chat, as the chat's own
/// entry says it. The detail has the content that a refusal's would have, and
/// is there once Chat Views knows more than that it hears nothing.
pub fn trouble(chat: &Entry) -> Option<ErrorBody> {
    Some(ErrorBody {
        code: chat.content.get("trouble")?.as_str()?.into(),
        message: String::new(),
        detail: chat.content.get("troubleDetail").cloned(),
    })
}

fn not_running(program: &str) -> String {
    let program = plain(program).map_or_else(|| made_of_id(program), str::to_owned);
    format!("{program} isn’t running right now. The chat goes on when it’s back.")
}

/// Whether the service said that the chat itself is gone, so that a copy an
/// app kept of it is of no use any more.
pub fn is_gone(failure: &Failure) -> bool {
    matches!(failure, Failure::Refused { code, .. } if matches!(
        code.as_str(),
        "not_found" | "unknown_session" | "session_unknown" | "session_released"
    ))
}

/// Whether the chat is still being unlocked, after its computer or its runner has
/// started again. It is read as soon as that is done.
pub fn is_unlocking(failure: &Failure) -> bool {
    let Failure::Refused {
        code,
        message,
        detail,
    } = failure
    else {
        return false;
    };
    let refusal = ErrorBody {
        code: code.clone(),
        message: message.clone(),
        detail: detail.clone(),
    };
    Unlocking::from_refusal(&refusal).is_some()
}

/// Whether the service doesn't know this way of reading a chat: it is an older
/// one.
pub fn is_too_old(failure: &Failure) -> bool {
    matches!(failure, Failure::Refused { code, .. } if not_offered(code))
}

/// Whether the chat's owner lets no app read it. A copy an app kept of it has
/// to go as well.
pub fn is_forbidden(failure: &Failure) -> bool {
    matches!(failure, Failure::Refused { code, .. } if code == NotReadable::CODE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn refused(code: &str, detail: Option<Value>) -> Failure {
        Failure::Refused {
            code: code.into(),
            message: "the service's own words".into(),
            detail,
        }
    }

    fn said(failure: &Failure) -> String {
        words(
            failure,
            Names {
                fonso: "Sam",
                computer: "Workshop",
            },
        )
    }

    #[test]
    fn every_failure_has_a_sentence_without_the_services_own_words() {
        let archive = || Some(json!({"archive": "arc_1"}));
        for (failure, sentence) in [
            (
                refused("chat_not_readable", None),
                "This chat can't be shown in the app.",
            ),
            (
                refused("session_held_elsewhere", archive()),
                "Sam is archived.",
            ),
            (
                refused("session_held_elsewhere", None),
                "This Fonso now lives on another computer, and this app can’t read its chat \
                 there yet.",
            ),
            (
                refused(
                    "provider_unavailable",
                    Some(json!({"cause": "key_unavailable"})),
                ),
                "This chat is still unlocking after a restart. It tries again by itself.",
            ),
            (
                refused("provider_unavailable", None),
                "Chat Views is busy right now. The app tries again.",
            ),
            (
                refused(
                    "provider_unavailable",
                    Some(json!({"cause": "runner_away", "runner": "thalamus-harness"})),
                ),
                "Third-Party Harnesses isn’t running right now. The chat goes on when it’s back.",
            ),
            (
                refused(
                    "provider_unavailable",
                    Some(json!({"cause": "runner_away", "runner": "broca"})),
                ),
                "Model Runner isn’t running right now. The chat goes on when it’s back.",
            ),
            (
                refused("unknown_session", None),
                "This chat is no longer kept.",
            ),
            (
                refused("not_admitted", None),
                "This computer didn’t let this app read this chat.",
            ),
            (
                refused("module_reloading", None),
                "Chat Views isn’t running right now.",
            ),
            (
                refused("store_error", None),
                "Chat Views couldn’t give this chat.",
            ),
            (Failure::RouteDead, "Chat Views can’t be reached right now."),
            (
                Failure::Other("socket closed".into()),
                "Chat Views can’t be reached right now.",
            ),
        ] {
            assert_eq!(said(&failure), sentence, "{failure:?}");
        }
    }

    #[test]
    fn an_older_chat_views_says_which_computer_to_update() {
        for code in ["unknown_method", "unknown_operation", "unsupported_op"] {
            assert_eq!(
                said(&refused(code, None)),
                "Update CortexKit on Workshop to read this chat."
            );
        }
    }

    #[test]
    fn only_a_chat_that_is_gone_or_closed_to_apps_loses_its_copy() {
        assert!(is_gone(&refused("unknown_session", None)));
        assert!(is_forbidden(&refused("chat_not_readable", None)));
        // An older Chat Views knows the chat, only not this way to read it.
        for passing in ["unknown_operation", "session_held_elsewhere", "busy"] {
            let passing = refused(passing, None);
            assert!(!is_gone(&passing) && !is_forbidden(&passing), "{passing:?}");
        }
        assert!(!is_gone(&Failure::RouteDead));
    }
}
