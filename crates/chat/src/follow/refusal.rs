//! Why a request or a watch failed, what that means for the chat, and in
//! which words the person reads it.

use crate::{
    log,
    transcript::{ClaimError, NotReadable, Unlocking, Update, archived_chat_id},
};
use subc_protocol::ErrorBody;

/// Why a request or a watch failed, as far as these rules tell failures
/// apart. The app makes it from its connection's own error.
#[derive(Clone, Debug)]
pub enum Refusal {
    /// The service's own answer.
    Module(ErrorBody),
    /// The way to the service went away. For a page, the person reads these
    /// words; for a watch, only the log gets them.
    RouteDead(String),
    /// Anything else, in words for the person, though some failures are only
    /// logged with them.
    Other(String),
}

/// The service that serves chats, by the name the person knows, and by its id
/// in the log.
const READER: &str = "Chat Views";
const READER_ID: &str = "occipital";

pub const CHAT_NO_LONGER_KEPT: &str = "This chat is no longer kept.";

/// What a failed read or watch says about a chat that no app may read. `op`
/// is what was asked, by its name on the wire.
pub fn not_readable(op: &'static str, refusal: &Refusal) -> Option<NotReadable> {
    let Refusal::Module(refusal) = refusal else {
        return None;
    };
    if let Some(archive) = archived_chat_id(refusal) {
        return Some(NotReadable {
            op,
            message: refusal.message.clone(),
            archive: Some(archive.into()),
        });
    }
    NotReadable::from_code(op, &refusal.code, &refusal.message)
}

/// Whether a read was refused because the chat's agent lives on another
/// computer now (`phone-reader-read-moved-v1`): the runner here let the chat
/// go, so reading it here fails the same way until the agent moves back.
pub fn moved_away(refusal: &Refusal) -> bool {
    matches!(refusal, Refusal::Module(refusal) if refusal.code == "session_held_elsewhere")
}

/// The refusal a failed request carried, when it is one the reader takes back
/// by itself: the same claim may be asked again.
pub fn claim_error(refusal: &Refusal) -> Option<ClaimError> {
    let Refusal::Module(refusal) = refusal else {
        return None;
    };
    (refusal.code == "observation_unstable").then(|| ClaimError {
        code: refusal.code.clone(),
        message: refusal.message.clone(),
        terminal: false,
    })
}

/// Whether the reader, or the paired computer's link to it, had no room for
/// one more watch.
pub fn watch_capacity(refusal: &Refusal) -> bool {
    matches!(refusal, Refusal::Module(refusal) if matches!(refusal.code.as_str(), "watch_capacity" | "fed_subscription_limit"))
}

/// What the chat is told of a failed read. `what` says which one in the
/// diagnostic; `lines` takes what belongs in the log.
pub fn read_failure(
    refusal: &Refusal,
    session: &str,
    what: &str,
    lines: &mut Vec<String>,
) -> Update {
    if let Refusal::Module(refusal) = refusal
        && let Some(cause) = Unlocking::from_refusal(refusal)
    {
        return Update::Unlocking {
            cause,
            diagnostic: format!(
                "transcript: {session}: {what}: {} ({})",
                refusal.message, refusal.code
            ),
        };
    }
    Update::Failed(describe(refusal, true, lines))
}

/// Why the chat could not be read, in words for the person; `retries` says
/// whether the app asks again without a press. The service's own words go to
/// `lines`, for the log, when they differ from the last ones there.
pub fn describe(refusal: &Refusal, retries: bool, lines: &mut Vec<String>) -> String {
    match refusal {
        refusal if moved_away(refusal) => "This Fonso now lives on another computer, and this app \
             can\u{2019}t read its chat there yet."
            .into(),
        Refusal::Module(refusal) => {
            let ErrorBody { code, message, .. } = refusal;
            let who = format!("{READER_ID}: read this chat");
            log_news(
                &who,
                format!("refused: code={code:?} message={message:?}"),
                lines,
            );
            read_refusal(
                READER_ID,
                READER,
                "this chat",
                code,
                retries,
                Some(CHAT_NO_LONGER_KEPT),
            )
            .unwrap_or_else(|| format!("{READER} isn\u{2019}t running right now."))
        }
        Refusal::RouteDead(words) | Refusal::Other(words) => words.clone(),
    }
}

/// Logs that a watch lost its way to the service, once until something else
/// goes wrong there. A lost route needs a new watch, not a warning before one
/// was tried.
pub(super) fn log_route_dead(words: &str, lines: &mut Vec<String>) {
    log_news(READER_ID, words.to_owned(), lines);
}

fn log_news(who: &str, detail: String, lines: &mut Vec<String>) {
    if log::is_news(who, &detail) {
        lines.push(format!("{who}: {detail}"));
    }
}

/// Whether a module's refusal `code` says it doesn't offer the operation at
/// all: an older module than the app's call needs, rather than a refusal of
/// what the call asked for.
pub fn not_offered(code: &str) -> bool {
    matches!(
        code,
        "unknown_method"
            | "unknown_operation"
            | "unknown_op"
            | "method_not_found"
            | "not_implemented"
    )
}

/// Words for a read of `what` that the module `module_id`, called `who` in
/// front of the person, answered with the refusal `code`. Only promise
/// another attempt if the caller will make one without a press: `retries`.
/// `gone` replaces the sentence for something the module no longer has.
///
/// `None` when the module is restarting, which an app may know more about.
pub fn read_refusal(
    module_id: &str,
    who: &str,
    what: &str,
    code: &str,
    retries: bool,
    gone: Option<&str>,
) -> Option<String> {
    Some(match code {
        // The daemon can also refuse an existing route while its module restarts.
        "module_reloading" | "module_warming" => return None,
        // These replies say the app lacks admission, permission or a required identity.
        _ if matches!(
            code,
            "forbidden"
                | "not_admitted"
                | "permission_denied"
                | "unauthorized"
                | "operator_carrier_required"
        ) || code.ends_with("_required")
            || code.ends_with("_not_admitted") =>
        {
            format!("This computer didn’t let this app read {what}.")
        }
        // Check operation names before `unknown_`: the call isn't offered,
        // rather than the item it asks for being gone.
        _ if not_offered(code) => {
            format!("{who} on this computer doesn’t give {what} yet.")
        }
        // The module understood the read but no longer recognises the item.
        _ if matches!(
            code,
            "not_found" | "unknown_session" | "session_unknown" | "session_released"
        ) || code.starts_with("unknown_")
            || code.ends_with("_unknown")
            || code.ends_with("_not_found") =>
        {
            gone.map_or_else(
                || format!("{who} doesn’t have {what} anymore."),
                str::to_owned,
            )
        }
        // A temporary refusal can clear. Prefrontal's store is already retried
        // within the call's deadline, before it hands back a refusal.
        "busy"
        | "transient"
        | "provider_unavailable"
        | "unavailable"
        | "rate_limited"
        | "store_busy"
            if retries
                && (code != "store_busy"
                    || !matches!(module_id, "prefrontal" | "prefrontal-core")) =>
        {
            format!("{who} is busy right now. The app tries again.")
        }
        _ => format!("{who} couldn’t give {what}."),
    })
}
