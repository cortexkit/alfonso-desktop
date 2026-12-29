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
//! An unanswered request keeps its id and the first submission time on
//! disk. A later hold can reuse the id only before 24 hours have elapsed.
//! After that, or when the time is unknown, the hold only reads the limits.
//! A successful read retires the old id; only another hold can spend a reset.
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
    collections::{HashMap, HashSet},
    hash::{BuildHasher as _, Hasher as _},
    time::Duration,
};

use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::quota::{self, explanation};
use super::{Op, call_options, request};

mod journal;
pub use journal::{PreparedReset, ResetFiles, ResetRequest, reads as reads_journal};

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
    /// is the one earlier builds wrote, so their ids can still be found.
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

/// The attempts this app has made while it runs, shared across its windows.
#[derive(Default)]
pub struct SavedResets {
    /// Reads prompted by expired ids don't send a reset, but still reserve
    /// the allowance until their answer is handled.
    refreshing: HashSet<String>,
    /// Each account's latest attempt, by [`Target::key`], while the app runs.
    pub attempts: HashMap<String, Attempt>,
}

impl SavedResets {
    /// Whether an attempt that holds `target` back is under way
    /// ([`Target::held_by`]). insula refuses a second reset on an allowance
    /// within 30 minutes, so while one kind is resetting another isn't asked
    /// for.
    pub fn account_busy(&self, target: &Target) -> bool {
        self.attempts
            .iter()
            .any(|(key, attempt)| attempt == &Attempt::Resetting && target.held_by(key))
            || self.refreshing.iter().any(|key| target.held_by(key))
    }

    /// Records the attempt on `key` as under way.
    pub fn start(&mut self, key: String) {
        self.attempts.insert(key, Attempt::Resetting);
    }

    pub fn start_refresh(&mut self, key: String) {
        self.refreshing.insert(key.clone());
        self.record_settled(
            key,
            settled(
                "The earlier reset couldn’t be confirmed. Checking the current limits. No new reset was sent.",
                Tone::Warning,
            ),
        );
    }

    /// A fresh reply must itself supply this account or seat's limits. Held
    /// readings can survive a partial reply and must not unlock a new reset.
    pub fn finish_refresh(
        &mut self,
        files: &ResetFiles,
        target: &Target,
        expired: ResetRequest,
        event: Option<&quota::Event>,
    ) -> bool {
        let key = target.key();
        if !self.refreshing.remove(&key) {
            return false;
        }
        let current = matches!(event, Some(quota::Event::Read(reply))
            if reply.confirms_reset_balance(target, expired.earliest_read_ms()));
        if current && files.retire(&key, expired) {
            self.record_settled(
                key,
                settled(
                    "The current limits are shown. Hold again only if you want to use a new reset.",
                    Tone::Nothing,
                ),
            );
        } else {
            self.fail(
                key,
                "Couldn’t confirm the current limits. Try again to refresh them. No new reset was sent.".into(),
            );
        }
        current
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

    /// Records the words of an outcome without changing the journal.
    pub fn record_settled(&mut self, key: String, settled: Settled) {
        self.attempts.insert(
            key,
            Attempt::Ended {
                text: settled.text,
                tone: settled.tone,
            },
        );
    }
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
const LOST: &str =
    "The reply was lost, so the reset may have gone through. Hold again to check what happened.";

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
                    reply
                        .as_ref()
                        .and_then(|row| {
                            explanation::reset(row, &["no_reset_left"], pressed_ms, zone)
                        })
                        .unwrap_or_else(|| {
                            "Nothing to reset: no limit was reached, so no saved reset was used."
                                .into()
                        }),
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
        // Every other failure happens before the request leaves. Keep the
        // same id for a later press, subject to the usual time limit.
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
    let explain =
        |codes: &[&str]| explanation::reset(refusal.detail.as_ref()?, codes, pressed_ms, zone);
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
        "provider_refused" if let Some(text) = explain(&["reset_refused", "reset_not_on_plan"]) => {
            settled(text, Tone::Failed)
        }
        "invalid_request" if let Some(text) = explain(&["kind_needed"]) => {
            settled(text, Tone::Failed)
        }
        // Older replies have only the provider's excerpt, sometimes raw
        // JSON. When causes are present, quote only values.said, if supplied.
        "provider_refused"
            if let Some(excerpt) = detail("excerpt").filter(|text| {
                refusal
                    .detail
                    .as_ref()
                    .is_none_or(|d| d.get("causes").is_none())
                    && !text.trim().is_empty()
                    && !text.trim_start().starts_with(['{', '['])
            }) =>
        {
            settled(
                format!("{company} refused the reset: \u{201c}{excerpt}\u{201d}"),
                Tone::Failed,
            )
        }
        "provider_unavailable" => Settled {
            text: format!(
                "No clear answer came from {company}. Hold again to check what happened."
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
/// `id`, and says how it settled. A lost reply keeps the id open; deciding
/// whether it may be sent again belongs to the journal.
pub async fn send(consumer: &SubcConsumer, target: &Target, id: &str, pressed_ms: i64) -> Settled {
    send_using(target, id, pressed_ms, |op, params| async move {
        let (route, identity, body) = request(op, &params);
        super::call(consumer, route, identity, body, call_options()).await
    })
    .await
}

/// Runs the same request and decoder with a supplied sender.
pub async fn send_using(
    target: &Target,
    id: &str,
    pressed_ms: i64,
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Settled {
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
        // builds wrote so that unanswered ids can still be found.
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
    fn an_empty_reset_balance_is_not_a_limit_that_was_never_reached() {
        let mut reply = vector(fixture_bytes!("quota-wire-v7/nothing-to-reset.json"));
        let read = |v: &Value| {
            outcome(
                &claude_session(),
                Ok(serde_json::to_vec(v).unwrap()),
                PRESSED,
                Zone::Utc,
            )
        };
        let empty = read(&reply);
        assert_eq!(empty.text, "This Claude account has no saved reset left.");
        assert!(!empty.keep_id);
        reply["result"].as_object_mut().unwrap().remove("causes");
        let no_limit = read(&reply);
        assert!(no_limit.text.contains("no limit was reached"));
        assert_eq!(empty.tone, no_limit.tone);
    }

    #[test]
    fn a_refusal_quotes_the_provider_sentence_and_never_the_json_excerpt() {
        let read = |v: &Value| refused_for(&claude_session(), &serde_json::to_vec(v).unwrap());
        let mut refused = vector(fixture_bytes!("quota-wire-v7/error-reset_refused.json"));
        let why = read(&refused);
        assert_eq!(
            why.text,
            "Anthropic refused to use the reset.\n“Saved resets are paused for this account.”"
        );
        assert!(!why.keep_id);
        refused["detail"]["causes"][0]["values"]
            .as_object_mut()
            .unwrap()
            .remove("said");
        assert_eq!(read(&refused).text, "Anthropic refused to use the reset.");
        refused["detail"].as_object_mut().unwrap().remove("causes");
        assert_eq!(read(&refused).text, "Anthropic refused the reset.");
        let plan = read(&vector(fixture_bytes!(
            "quota-wire-v7/error-reset_not_on_plan.json"
        )));
        assert_eq!(
            plan.text,
            "Anthropic doesn’t allow a saved reset with this account’s plan. Nothing was used."
        );
        assert!(!plan.keep_id);
        let unknown = read(&vector(fixture_bytes!(
            "quota-wire-v7/error-reset_answer_missing.json"
        )));
        assert!(
            unknown.keep_id
                && unknown
                    .text
                    .starts_with("No clear answer came from Anthropic. "),
            "{}",
            unknown.text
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

    #[tokio::test]
    async fn a_refresh_requires_a_complete_healthy_reading_and_an_explicit_balance() {
        use serde_json::json;

        let mut healthy = vector(fixture_bytes!("quota-wire-v2/usage-get-row-before.json"));
        healthy["savedResets"]["availableCount"] = json!(0);
        let confirms = async |complete: Value, rows: Vec<Value>, earliest_ms| {
            let event = quota::read_once_using(async |_, _| {
                Ok(
                    serde_json::to_vec(&json!({"completeProviders": complete, "result": rows}))
                        .unwrap(),
                )
            })
            .await;
            matches!(event, quota::Event::Read(reply) if reply.confirms_reset_balance(&codex(), earliest_ms))
        };
        let complete = json!(["codex"]);
        let fetched_ms = 1_784_030_400_000;
        assert!(confirms(complete.clone(), vec![healthy.clone()], Some(fetched_ms)).await);
        assert!(
            !confirms(
                complete.clone(),
                vec![healthy.clone()],
                Some(fetched_ms + 1)
            )
            .await
        );
        assert!(!confirms(json!(["claude"]), vec![healthy.clone()], None).await);
        for (field, value) in [
            ("fetchedAt", json!("not a date")),
            ("savedResets", json!({"credits": []})),
            ("stale", json!({"since": "2026-07-14T12:00:00Z"})),
            ("error", json!("could not fetch")),
            ("errorClass", json!("unknown")),
            ("account", json!("another-account")),
            ("personId", json!("a-seat-of-the-account")),
        ] {
            let mut changed = healthy.clone();
            changed[field] = value;
            assert!(
                !confirms(complete.clone(), vec![changed], None).await,
                "accepted {field}"
            );
        }
        let mut malformed_duplicate = healthy.clone();
        malformed_duplicate["fetchedAt"] = json!(42);
        assert!(!confirms(complete, vec![healthy, malformed_duplicate], None).await);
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
