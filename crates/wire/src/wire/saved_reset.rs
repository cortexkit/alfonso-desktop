//! Using one of a Codex or Claude account's saved resets, through insula's
//! `usage.use_saved_reset`. When insula answers that it reset, the account's
//! usage limit starts over and one saved reset is spent; it may instead
//! answer that there was no saved reset left or nothing to reset. The person
//! asks for it by holding a control in the Quotas view for [`HOLD`].
//!
//! A Claude account holds resets of several kinds, each restoring a
//! different limit (insula's `savedResets.kinds`), so a Claude reset names
//! its kind ([`Target`]). A Codex account has one kind and names none.
//!
//! A ChatGPT Business workspace holds several people, each with their own
//! Codex allowance and saved resets. Once insula knows every sign-in's
//! person, it serves the workspace as one row per person, each with the same
//! `account` and its own `personId`, and a reset of one seat names its
//! person as `person_id`. While any sign-in has no person yet, the workspace
//! is one row without `personId`, and its reset names none, as before.
//!
//! Each attempt carries a request id. insula answers a repeat of the same id
//! with the first attempt's outcome, or resumes an attempt still under way,
//! so a repeat can never spend a second reset; a new id within 30 minutes of
//! a reservation on the same account is refused. The id stays open until an
//! outcome settles it: a lost reply, a request that may not have left, and
//! insula saying OpenAI is not answering all keep it, and the next hold
//! sends the same id again. Open ids are written to Alfonso's configuration
//! folder before the request leaves, so a repeat after a restart sends the
//! same id. Without a configuration folder, open ids are kept in memory only.
//! The app never sends again by itself. A repeat answered with a reset that
//! insula decided well before the press (its `redeemed_at`) says an earlier
//! reset finished and nothing was spent now.
//!
//! insula wraps a success in `{"result": …}`, like its other replies; a bare
//! body reads as an unreadable reply. The contract is Usage Limits'
//! [consumer-contract.md](https://github.com/cortexkit/insula)
//! (usage.use_saved_reset), pinned by its
//! `test-vectors/quota-wire-v2` (Codex) and `test-vectors/quota-wire-v3`
//! (Claude), both at the tag `quota-phone-v3`, and `test-vectors/quota-wire-v4`
//! (seats) at the tag `quota-wire-v4`.

use crate::clock::Zone;
use std::{
    collections::HashMap,
    hash::{BuildHasher as _, Hasher as _},
    path::PathBuf,
    time::Duration,
};

use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, request};

mod journal;
pub use journal::{ResetFiles, ResetRequest, reads as reads_journal};

/// How long the person holds the control before the reset is asked for.
pub const HOLD: Duration = crate::hold::DURATION;

/// The providers whose saved resets insula can use.
pub const CODEX: &str = "codex";
pub const CLAUDE: &str = "claude";

/// A reset the person can ask for: one of `account`'s saved resets at
/// `provider`, of `person`'s seat where insula serves the account one row
/// per person, of `kind` where the provider has more than one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub provider: String,
    pub account: String,
    /// The seat's person, the row's `personId`; `None` for an account
    /// served as one row.
    pub person: Option<String>,
    /// Claude's kind, such as `session` or `weekly`; `None` for Codex.
    pub kind: Option<String>,
}

/// The key of one allowance among the attempts and the open ids: an account,
/// or one person's seat of it. A seat's key adds `#` and the person, so it
/// never reads as the account's key followed by `/`, which is how a kind's
/// key extends an allowance's.
pub fn allowance_key(provider: &str, account: &str, person: Option<&str>) -> String {
    match person {
        Some(person) => format!("{provider}/{account}#{person}"),
        None => format!("{provider}/{account}"),
    }
}

impl Target {
    /// Its key among the attempts and the open ids. A Codex account's key
    /// is the one earlier builds wrote, so an id they kept open is still
    /// sent again.
    pub fn key(&self) -> String {
        let allowance = allowance_key(&self.provider, &self.account, self.person.as_deref());
        match &self.kind {
            Some(kind) => format!("{allowance}/{kind}"),
            None => allowance,
        }
    }

    /// Whether an attempt under way on `key` holds this reset back. insula
    /// takes one reset per allowance at a time, and each seat of a workspace
    /// is its own allowance. A reset made while the workspace was one row may
    /// have used any seat's sign-in, so it holds every seat, and any seat's
    /// holds the one-row form.
    pub fn held_by(&self, key: &str) -> bool {
        let within = |base: &str| key == base || key.starts_with(&format!("{base}/"));
        let account = allowance_key(&self.provider, &self.account, None);
        match &self.person {
            Some(person) => {
                within(&allowance_key(&self.provider, &self.account, Some(person)))
                    || within(&account)
            }
            None => within(&account) || key.starts_with(&format!("{account}#")),
        }
    }

    /// The hold's key, distinct from the keys used by other held controls.
    pub fn hold_key(&self) -> String {
        format!("reset:{}", self.key())
    }

    /// What the person authorizes when pressing this reset control.
    pub fn operation(&self) -> crate::gate::Operation {
        crate::gate::Operation {
            kind: "usage.use_saved_reset",
            target: self.key(),
            choice: String::new(),
        }
    }

    /// The provider's name, for the words that say who answered.
    fn company(&self) -> &'static str {
        match self.provider.as_str() {
            CLAUDE => "Anthropic",
            _ => "OpenAI",
        }
    }

    /// What it restores, in words, and whether that is more than one limit:
    /// for Claude by kind, for Codex the account's usage limit.
    pub fn restores(&self) -> (String, bool) {
        match self.kind.as_deref() {
            None => ("usage limit".into(), false),
            Some("full") => ("5-hour and weekly limits".into(), true),
            Some(kind) => (format!("{} limit", kind_words(kind)), false),
        }
    }
}

/// The Claude reset kinds this app can say the effect of before the person
/// spends one, as insula's contract names them.
const KNOWN_KINDS: [&str; 4] = ["session", "weekly", "full", "model_weekly"];

/// A Claude reset kind in words. The list is open, so a kind this app
/// doesn't know reads as insula names it.
pub fn kind_words(kind: &str) -> String {
    match kind {
        "session" => "5-hour".into(),
        "weekly" => "weekly".into(),
        "full" => "5-hour and weekly".into(),
        "model_weekly" => "model weekly".into(),
        other => other.replace('_', " "),
    }
}

/// The resets of `account` at `provider` the person can ask for, from the
/// account's `savedResets`: one per Claude kind it holds any of, or one for
/// a Codex account that holds any. A kind this app doesn't know is counted
/// but offers no reset, since the app couldn't say which limit it spends a
/// real reset on. A Claude account whose kinds insula doesn't state offers
/// none, since a Claude reset must name its kind.
pub fn targets(
    provider: &str,
    account: &str,
    person: Option<&str>,
    saved: &cortexkit_provider_usage::SavedResets,
) -> Vec<Target> {
    let target = |kind: Option<&str>| Target {
        provider: provider.into(),
        account: account.into(),
        person: person.map(str::to_string),
        kind: kind.map(str::to_string),
    };
    match provider {
        CODEX if saved.available_count > 0 => vec![target(None)],
        CLAUDE => saved
            .kinds
            .iter()
            .filter(|kind| kind.available_count > 0 && KNOWN_KINDS.contains(&kind.kind.as_str()))
            .map(|kind| target(Some(&kind.kind)))
            .collect(),
        _ => Vec::new(),
    }
}

/// How an outcome reads: a reset that went through, one that used nothing,
/// or one that failed or may not have happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Done,
    Nothing,
    Warning,
    Failed,
}

/// Where an account's latest attempt stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attempt {
    Resetting,
    Ended { text: String, tone: Tone },
}

/// The attempts this app has made, and the ids still open.
#[derive(Default)]
pub struct SavedResets {
    /// Each account's open request id, by [`key`]; read from the file on
    /// first use.
    open: Option<HashMap<String, String>>,
    /// Each account's latest attempt, by [`key`], while the app runs.
    pub attempts: HashMap<String, Attempt>,
}

impl SavedResets {
    /// Whether an attempt on `key` is under way.
    pub fn resetting(&self, key: &str) -> bool {
        self.attempts.get(key) == Some(&Attempt::Resetting)
    }

    /// The request id to send for `key`: the one kept open from an earlier
    /// attempt, in this run or one before (read from `file` on first use),
    /// or a new one, written to `file` first. When that write fails nothing
    /// may be sent: the attempt ends saying so, and there is no id.
    pub fn id_to_send(&mut self, key: &str, file: Option<&PathBuf>) -> Option<String> {
        let open = self.open.get_or_insert_with(|| read_open(file));
        if let Some(id) = open.get(key) {
            return Some(id.clone());
        }
        let id = new_id();
        open.insert(key.to_string(), id.clone());
        if let Err(error) = write_open(file, open) {
            open.remove(key);
            self.could_not_save(key, &error);
            return None;
        }
        Some(id)
    }

    /// Whether an attempt that holds `target` back is under way
    /// ([`Target::held_by`]). insula refuses a second reset on an allowance
    /// within 30 minutes, so while one kind is resetting another isn't asked
    /// for.
    pub fn account_busy(&self, target: &Target) -> bool {
        self.attempts
            .iter()
            .any(|(key, attempt)| attempt == &Attempt::Resetting && target.held_by(key))
    }

    /// Records the attempt on `key` as under way.
    pub fn start(&mut self, key: String) {
        self.attempts.insert(key, Attempt::Resetting);
    }

    /// Ends the attempt on `key`, as failed, with `text`.
    pub fn fail(&mut self, key: String, text: String) {
        self.attempts.insert(
            key,
            Attempt::Ended {
                text,
                tone: Tone::Failed,
            },
        );
    }

    fn could_not_save(&mut self, key: &str, error: &str) {
        log_line!("saved resets: could not keep the request id: {error}");
        self.fail(
            key.to_string(),
            format!("The app couldn\u{2019}t save the request ({error}), so nothing was sent."),
        );
    }

    /// Applies how the attempt with `id` on `key` settled: unless it may have
    /// happened, its id stops being open, in `file` too; the attempt ends
    /// with its words.
    pub fn settle(&mut self, key: String, id: &str, settled: Settled, file: Option<&PathBuf>) {
        log_line!("saved resets: {key}: {}", settled.text);
        let open = self.open.get_or_insert_with(HashMap::new);
        if !settled.keep_id && open.get(&key).map(String::as_str) == Some(id) {
            open.remove(&key);
            if let Err(error) = write_open(file, open) {
                log_line!("saved resets: could not forget the settled request id: {error}");
            }
        }
        self.record_settled(key, settled);
    }

    fn record_settled(&mut self, key: String, settled: Settled) {
        self.attempts.insert(
            key,
            Attempt::Ended {
                text: settled.text,
                tone: settled.tone,
            },
        );
    }

    /// The id kept open for `key`, if any.
    #[cfg(any(test, feature = "test-support"))]
    pub fn open_id(&self, key: &str) -> Option<String> {
        self.open.as_ref().and_then(|open| open.get(key).cloned())
    }
}

/// The open ids in `file`; none when it is missing or unreadable.
fn read_open(file: Option<&PathBuf>) -> HashMap<String, String> {
    file.and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Writes `open` to `file`, when there is one.
fn write_open(file: Option<&PathBuf>, open: &HashMap<String, String>) -> Result<(), String> {
    let Some(file) = file else { return Ok(()) };
    let bytes = serde_json::to_vec_pretty(open).map_err(|error| error.to_string())?;
    std::fs::write(file, bytes).map_err(|error| error.to_string())
}

/// A new request id: `desk-` and 32 hex digits, within insula's 8 to 128
/// letters, digits and hyphens.
fn new_id() -> String {
    let random = || {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    };
    let mut first = std::collections::hash_map::RandomState::new().build_hasher();
    first.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    format!("desk-{:016x}{:016x}", first.finish(), random())
}

pub fn params(target: &Target, id: &str) -> Value {
    let mut params = serde_json::json!({
        "account": target.account, "provider": target.provider, "request_id": id,
    });
    if let Some(person) = &target.person {
        params["person_id"] = person.as_str().into();
    }
    if let Some(kind) = &target.kind {
        params["kind"] = kind.as_str().into();
    }
    params
}

/// What an attempt's result means: its words, its tone, whether its id
/// stays open for the next hold, and whether the quotas held are out of date.
#[derive(Debug, PartialEq, Eq)]
pub struct Settled {
    pub text: String,
    pub tone: Tone,
    pub keep_id: bool,
    reread: bool,
}

impl Settled {
    /// Whether the answer says the rows the reset was drawn from are out of
    /// date, so the app reads the quotas once more. Never a reason to send
    /// the reset again.
    pub fn reread(&self) -> bool {
        self.reread
    }
}

fn settled(text: impl Into<String>, tone: Tone) -> Settled {
    Settled {
        text: text.into(),
        tone,
        keep_id: false,
        reread: false,
    }
}

/// The words for a lost or unreadable reply, after which the reset may have
/// gone through.
const LOST: &str = "The reply was lost, so the reset may have gone through. Hold again to find out: a repeat can\u{2019}t use a second reset.";

/// The words for insula refusing a reset that names no person, because the
/// workspace the app showed as one row is now served one row per person.
pub const SEATS_SPLIT: &str = "This workspace now has a row for each person. No saved reset was used. Use the reset on your own row.";

/// How far before the press a reset's `redeemed_at` must be to read as an
/// earlier reset finishing rather than this one: it covers clock skew between
/// this computer and the one insula runs on, and a lost reply of this same
/// press sent again.
const EARLIER_BY_MS: i64 = 2 * 60 * 1000;

/// Decodes the answer to a saved reset of `target` asked for at `pressed_ms`.
pub fn outcome(
    target: &Target,
    result: Result<Vec<u8>, CallError>,
    pressed_ms: i64,
    zone: Zone,
) -> Settled {
    let company = target.company();
    let refusal = match result {
        Ok(bytes) => {
            let reply = super::decode::<Value>(&bytes).ok();
            let Some(outcome) = reply.as_ref().and_then(|reply| {
                reply
                    .get("outcome")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            }) else {
                return Settled {
                    text: LOST.into(),
                    tone: Tone::Failed,
                    keep_id: true,
                    reread: false,
                };
            };
            // insula answers a repeat of a request it already decided with
            // that first outcome and the time it decided it. A reset decided
            // well before this press is an earlier one finishing: nothing was
            // spent now. A reply without a readable time reads as this reset.
            let redeemed_ms = reply
                .as_ref()
                .and_then(|reply| reply.get("redeemed_at"))
                .and_then(Value::as_str)
                .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                .map(|at| at.timestamp_millis());
            if matches!(outcome.as_str(), "reset" | "already_redeemed")
                && let Some(redeemed_ms) = redeemed_ms
                && redeemed_ms < pressed_ms - EARLIER_BY_MS
            {
                return settled(
                    format!(
                        "An earlier reset from {} finished. No saved reset was used now. Hold again to use one.",
                        day_words(redeemed_ms)
                    ),
                    Tone::Nothing,
                );
            }
            return match outcome.as_str() {
                // A repeat of an attempt that had already reset answers this.
                "reset" | "already_redeemed" => settled(
                    match &target.kind {
                        None => "Reset. This account\u{2019}s usage starts over now.".to_string(),
                        Some(_) => {
                            let (limits, plural) = target.restores();
                            let verb = if plural { "start" } else { "starts" };
                            format!("Reset. This account\u{2019}s {limits} {verb} over now.")
                        }
                    },
                    Tone::Done,
                ),
                "no_credit" => settled(
                    "This account had no saved reset left, so nothing was used.",
                    Tone::Nothing,
                ),
                "nothing_to_reset" => settled(
                    "Nothing to reset: no limit was reached, so no saved reset was used.",
                    Tone::Nothing,
                ),
                other => {
                    crate::log_line!(
                        "insula {}: unknown outcome={other:?}",
                        Op::InsulaUseSavedReset.name()
                    );
                    settled(
                        "The answer could not be read. Check this account’s saved resets.",
                        Tone::Failed,
                    )
                }
            };
        }
        Err(CallError::Module(refusal)) => refusal,
        Err(error) if super::maybe_sent(&error) => {
            return lost(error);
        }
        // Every other failure happens before the request leaves. The id
        // stays open all the same: sending it again is always safe.
        Err(error) => {
            crate::log_line!("insula {}: {error}", Op::InsulaUseSavedReset.name());
            return Settled {
                text: concat!(
                    "Couldn’t reach ",
                    crate::module_name!(INSULA),
                    ". No saved reset was used."
                )
                .into(),
                tone: Tone::Failed,
                keep_id: true,
                reread: false,
            };
        }
    };
    super::log_write_refusal("insula", Op::InsulaUseSavedReset.name(), &refusal);
    let detail = |key: &str| {
        refusal
            .detail
            .as_ref()
            .and_then(|d| d.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let moment = |key: &str| {
        detail(key)
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(&at).ok())
            .map(|at| at.timestamp_millis())
    };
    match refusal.code.as_str() {
        // Anthropic's own cooldown, which it names, comes before insula's
        // 30 minutes.
        "recently_reset" if let Some(until) = moment("cooldown_until") => settled(
            format!(
                "{company} is holding this account\u{2019}s saved resets until {}. Try again then.",
                crate::model::clock(until, zone)
            ),
            Tone::Failed,
        ),
        "recently_reset" => {
            let at = detail("last_reset_at")
                .and_then(|at| chrono::DateTime::parse_from_rfc3339(&at).ok())
                .map(|at| at.timestamp_millis());
            settled(
                match at {
                    Some(at) => format!(
                        "This account was reset at {}. Try again after {}.",
                        crate::model::clock(at, zone),
                        crate::model::clock(at + 30 * 60_000, zone)
                    ),
                    None => {
                        "This account was reset less than 30 minutes ago. Try again later.".into()
                    }
                },
                Tone::Failed,
            )
        }
        "provider_refused" if let Some(excerpt) = detail("excerpt") => settled(
            format!("{company} refused the reset: \u{201c}{excerpt}\u{201d}"),
            Tone::Failed,
        ),
        "provider_unavailable" => Settled {
            text: format!(
                "{company} isn\u{2019}t answering right now. Hold again to retry: a repeat can\u{2019}t use a second reset."
            ),
            tone: Tone::Failed,
            keep_id: true,
            reread: false,
        },
        // insula serves saved resets only to the iPhone app and to the signed
        // Alfonso app the daemon recognises; the pane offers the control only
        // to the latter, so this is a daemon that stopped recognising it.
        "forbidden" => settled(
            "Saved resets can\u{2019}t be used from this app yet. Use one from the Alfonso iPhone app.",
            Tone::Nothing,
        ),
        "unknown_account" => settled(
            format!(
                "This computer no longer has a {} login for this account.",
                if target.provider == CLAUDE {
                    "Claude"
                } else {
                    "Codex"
                }
            ),
            Tone::Failed,
        ),
        "unsupported_provider" => settled(
            concat!(
                crate::module_name!(INSULA),
                " can\u{2019}t use this account\u{2019}s saved resets."
            ),
            Tone::Failed,
        ),
        // Nothing was spent, and the rows this reset was drawn from are out
        // of date: the app reads them again, and the person picks their own.
        "person_required" => Settled {
            reread: true,
            ..settled(SEATS_SPLIT, Tone::Failed)
        },
        _ if super::transient_refusal(refusal.detail.as_ref()) => {
            settled(super::BUSY_WRITE, Tone::Warning)
        }
        _ => settled(format!("{company} refused the reset."), Tone::Failed),
    }
}

/// Asks insula to use one of the saved resets `target` names with request
/// `id`, and says how it settled. The press is this send: a lost reply
/// keeps the id open and the next hold sends it again, as a new press.
pub async fn send(consumer: &SubcConsumer, target: &Target, id: &str) -> Settled {
    send_using(target, id, |op, params| async move {
        let (route, identity, body) = request(op, &params);
        super::call(consumer, route, identity, body, call_options()).await
    })
    .await
}

/// Runs the same request and decoder with a supplied sender.
pub async fn send_using(
    target: &Target,
    id: &str,
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Settled {
    let pressed_ms = chrono::Utc::now().timestamp_millis();
    outcome(
        target,
        call(Op::InsulaUseSavedReset, params(target, id)).await,
        pressed_ms,
        Zone::Local,
    )
}

/// "6 Nov", on this computer's calendar.
fn day_words(at_ms: i64) -> String {
    use chrono::TimeZone as _;
    chrono::Local
        .timestamp_millis_opt(at_ms)
        .single()
        .map(|at| at.format("%-d %b").to_string())
        .unwrap_or_default()
}

/// How an attempt settles when its send stopped before an answer, as
/// `error` says: it may have happened, so its id stays open.
pub fn lost(error: impl std::fmt::Display) -> Settled {
    crate::log_line!("insula {}: {error}", Op::InsulaUseSavedReset.name());
    Settled {
        text: LOST.into(),
        tone: Tone::Failed,
        keep_id: true,
        reread: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A press 30 s after the Claude sample's reset was decided
    /// (2026-07-14T12:00:30Z).
    const PRESSED: i64 = 1784030430000;

    fn vector(bytes: &[u8]) -> Value {
        serde_json::from_slice(bytes).unwrap()
    }

    /// The samples' Codex account, which names no kind.
    fn codex() -> Target {
        Target {
            provider: CODEX.into(),
            account: "synthetic-codex-id".into(),
            person: None,
            kind: None,
        }
    }

    /// The v3 samples' Claude account's 5-hour reset.
    fn claude_session() -> Target {
        Target {
            provider: CLAUDE.into(),
            account: "synthetic-claude-account".into(),
            person: None,
            kind: Some("session".into()),
        }
    }

    /// The result of an error vector for `target`, as the client delivers a
    /// refusal.
    fn refused_for(target: &Target, bytes: &[u8]) -> Settled {
        outcome(
            target,
            Err(CallError::Module(serde_json::from_slice(bytes).unwrap())),
            PRESSED,
            crate::clock::Zone::Local,
        )
    }

    fn refused(bytes: &[u8]) -> Settled {
        refused_for(&codex(), bytes)
    }

    #[test]
    fn the_request_is_the_one_insula_recorded() {
        let recorded = vector(fixture_bytes!("quota-wire-v2/use-saved-reset-request.json"));
        assert_eq!(recorded["method"], Op::InsulaUseSavedReset.name());
        assert_eq!(params(&codex(), "phone-request-0001"), recorded["params"]);
        let claude = vector(fixture_bytes!("quota-wire-v3/use-saved-reset-request.json"));
        assert_eq!(claude["method"], Op::InsulaUseSavedReset.name());
        assert_eq!(
            params(&claude_session(), "phone-claude-0001"),
            claude["params"],
            "a Claude reset names its kind"
        );
    }

    /// A Claude account offers one reset per kind it holds, and a Codex
    /// account one with no kind; a Claude account whose kinds aren't stated
    /// offers none, since its reset must name one.
    #[test]
    fn a_claude_account_offers_a_reset_per_kind_it_holds() {
        let saved: cortexkit_provider_usage::SavedResets = serde_json::from_slice(fixture_bytes!(
            "quota-wire-v3/usage-get-row-saved-resets.json"
        ))
        .unwrap();
        let kinds: Vec<_> = targets(CLAUDE, "synthetic-claude-account", None, &saved)
            .into_iter()
            .map(|target| target.kind)
            .collect();
        assert_eq!(
            kinds,
            [Some("session"), Some("weekly"), Some("model_weekly")]
                .map(|kind| kind.map(str::to_string))
        );
        assert_eq!(
            targets(CODEX, "synthetic-codex-id", None, &saved),
            vec![codex()]
        );
        let mut unknown = saved.clone();
        unknown.kinds[1].kind = "daily_extra".into();
        assert_eq!(
            targets(CLAUDE, "synthetic-claude-account", None, &unknown).len(),
            2,
            "a kind this app can't word offered a reset"
        );
        let unstated = cortexkit_provider_usage::SavedResets {
            kinds: Vec::new(),
            ..saved
        };
        assert!(targets(CLAUDE, "synthetic-claude-account", None, &unstated).is_empty());
        // Each kind keeps its own attempt and id; Codex keeps the key earlier
        // builds wrote, so an id they left open is sent again.
        assert_eq!(codex().key(), "codex/synthetic-codex-id");
        assert_eq!(
            claude_session().key(),
            "claude/synthetic-claude-account/session"
        );
        assert_eq!(kind_words("full"), "5-hour and weekly");
        let full = Target {
            kind: Some("full".into()),
            ..claude_session()
        };
        assert_eq!(full.restores(), ("5-hour and weekly limits".into(), true));
        assert_eq!(kind_words("daily_extra"), "daily extra");
    }

    /// Claude's answers, as insula recorded them: a reset that names the
    /// limit it restored, Anthropic's cooldown until the time it named, and
    /// Anthropic's refusal with its short codes.
    #[test]
    fn claudes_answers_read_with_their_kind_and_detail() {
        let target = claude_session();
        let reset = outcome(
            &target,
            Ok(fixture_bytes!("quota-wire-v3/success-reset.json").to_vec()),
            PRESSED,
            crate::clock::Zone::Local,
        );
        assert_eq!(
            (reset.text.as_str(), reset.tone),
            (
                "Reset. This account\u{2019}s 5-hour limit starts over now.",
                Tone::Done
            )
        );
        // A repeat of an id insula decided on 1 Jul answers with that first
        // reset and its time: an earlier reset finishing, which spent nothing
        // now and closes the id, so the next hold resets for real.
        let replay = outcome(
            &target,
            Ok(fixture_bytes!("quota-wire-v3/success-replay.json").to_vec()),
            PRESSED,
            crate::clock::Zone::Local,
        );
        assert_eq!(
            (replay.text.as_str(), replay.tone, replay.keep_id),
            (
                format!(
                    "An earlier reset from {} finished. No saved reset was used now. Hold again to use one.",
                    day_words(1_782_907_205_000)
                )
                .as_str(),
                Tone::Nothing,
                false
            )
        );
        // Within two minutes of the press, the same reply reads as this
        // press's reset: clocks differ, and a lost reply is sent again.
        let close = outcome(
            &target,
            Ok(fixture_bytes!("quota-wire-v3/success-replay.json").to_vec()),
            1_782_907_205_000 + 100_000,
            crate::clock::Zone::Local,
        );
        assert_eq!(close.tone, Tone::Done, "{}", close.text);
        let cooldown = refused_for(
            &target,
            fixture_bytes!("quota-wire-v3/error-recently_reset.json"),
        );
        assert!(
            cooldown
                .text
                .starts_with("Anthropic is holding this account\u{2019}s saved resets until "),
            "{}",
            cooldown.text
        );
        assert!(!cooldown.keep_id);
        assert_eq!(
            refused_for(
                &target,
                fixture_bytes!("quota-wire-v3/error-provider_refused.json")
            )
            .text,
            "Anthropic refused the reset."
        );
        assert_eq!(
            refused_for(
                &target,
                fixture_bytes!("quota-wire-v3/error-invalid_request.json")
            )
            .text,
            "Anthropic refused the reset."
        );
    }

    #[test]
    fn a_new_id_fits_insulas_rule() {
        let (one, two) = (new_id(), new_id());
        assert_ne!(one, two);
        assert!((8..=128).contains(&one.len()));
        assert!(
            one.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "{one}"
        );
    }

    #[test]
    fn each_outcome_reads_as_on_the_phone_and_settles_its_id() {
        let ok = |bytes: &[u8]| {
            outcome(
                &codex(),
                Ok(bytes.to_vec()),
                PRESSED,
                crate::clock::Zone::Local,
            )
        };
        let reset = ok(fixture_bytes!("quota-wire-v2/success-reset.json"));
        assert_eq!((reset.tone, reset.keep_id), (Tone::Done, false));
        assert_eq!(
            ok(fixture_bytes!(
                "quota-wire-v2/success-already_redeemed.json"
            ))
            .text,
            reset.text
        );
        let none = ok(fixture_bytes!("quota-wire-v2/success-no_credit.json"));
        assert_eq!((none.tone, none.keep_id), (Tone::Nothing, false));
        assert!(
            ok(fixture_bytes!(
                "quota-wire-v2/success-nothing_to_reset.json"
            ))
            .text
            .starts_with("Nothing to reset")
        );
        let unknown = ok(br#"{"result":{"outcome":"partly","request_id":"x"}}"#);
        assert_eq!(
            unknown.text,
            "The answer could not be read. Check this account’s saved resets."
        );
        assert!(!unknown.keep_id);
    }

    #[test]
    fn each_refusal_reads_with_its_detail() {
        let recent = refused(fixture_bytes!("quota-wire-v2/error-recently_reset.json"));
        assert!(
            recent.text.starts_with("This account was reset at ")
                && recent.text.contains("Try again after"),
            "{}",
            recent.text
        );
        assert!(!recent.keep_id);
        let refusal = refused(fixture_bytes!("quota-wire-v2/error-provider_refused.json"));
        assert_eq!(
            refusal.text,
            "OpenAI refused the reset: \u{201c}synthetic provider refusal\u{201d}"
        );
        for (bytes, start) in [
            (
                &fixture_bytes!("quota-wire-v2/error-forbidden.json")[..],
                "Saved resets can\u{2019}t be used from this app yet",
            ),
            (
                &fixture_bytes!("quota-wire-v2/error-unknown_account.json")[..],
                "This computer no longer",
            ),
            (
                &fixture_bytes!("quota-wire-v2/error-unsupported_provider.json")[..],
                "Usage Limits can\u{2019}t use this account",
            ),
            (
                &fixture_bytes!("quota-wire-v2/error-invalid_request.json")[..],
                "OpenAI refused the reset.",
            ),
        ] {
            let settled = refused(bytes);
            assert!(
                settled.text.starts_with(start) && !settled.keep_id,
                "{}",
                settled.text
            );
        }
    }

    #[test]
    fn an_attempt_that_may_have_happened_keeps_its_id_for_the_repeat() {
        let unavailable = refused(fixture_bytes!(
            "quota-wire-v2/error-provider_unavailable.json"
        ));
        assert!(
            unavailable.keep_id,
            "OpenAI not answering is retried with the same id"
        );
        for error in [
            CallError::OutcomeUnknown("the connection dropped".into()),
            super::super::route_dead_for_test(),
        ] {
            let lost = outcome(&codex(), Err(error), PRESSED, crate::clock::Zone::Local);
            assert!(lost.keep_id && lost.text == LOST);
        }
        let unreadable = outcome(
            &codex(),
            Ok(b"not json".to_vec()),
            PRESSED,
            crate::clock::Zone::Local,
        );
        assert!(
            unreadable.keep_id,
            "an unreadable reply came after insula handled the request"
        );
        // insula wraps its success, so a bare one is no answer to trust: it
        // keeps the id rather than reading as a reset.
        let bare = outcome(
            &codex(),
            Ok(br#"{"outcome":"reset","request_id":"phone-request-0001"}"#.to_vec()),
            PRESSED,
            crate::clock::Zone::Local,
        );
        assert!(bare.keep_id && bare.tone == Tone::Failed, "{}", bare.text);
    }

    #[test]
    fn a_settled_attempt_closes_its_id_and_one_that_may_have_happened_keeps_it() {
        let mut resets = SavedResets::default();
        let account = codex().key();
        let id = resets.id_to_send(&account, None).expect("an id");
        assert_eq!(
            resets.id_to_send(&account, None),
            Some(id.clone()),
            "a second attempt took a new id"
        );
        resets.start(account.clone());
        assert!(resets.resetting(&account));
        resets.settle(account.clone(), &id, lost("the connection dropped"), None);
        assert_eq!(
            resets.open_id(&account),
            Some(id.clone()),
            "a lost reply closed its id"
        );
        let reset = outcome(
            &codex(),
            Ok(fixture_bytes!("quota-wire-v2/success-reset.json").to_vec()),
            PRESSED,
            crate::clock::Zone::Local,
        );
        resets.settle(account.clone(), &id, reset, None);
        assert_eq!(
            resets.open_id(&account),
            None,
            "a reset that went through kept its id open"
        );
        assert!(matches!(
            resets.attempts.get(&account),
            Some(Attempt::Ended {
                tone: Tone::Done,
                ..
            })
        ));
    }

    #[test]
    fn the_samples_account_has_saved_resets() {
        let row: cortexkit_provider_usage::ProviderUsage =
            serde_json::from_slice(fixture_bytes!("quota-wire-v2/usage-get-row-before.json"))
                .unwrap();
        assert_eq!(
            (row.provider.as_str(), row.account.as_deref()),
            (CODEX, Some("synthetic-codex-id"))
        );
        assert_eq!(row.saved_resets.map(|s| s.available_count), Some(2));
    }
}
