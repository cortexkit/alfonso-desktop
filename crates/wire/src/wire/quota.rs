//! Provider quotas from insula: each account's limits, credit and saved
//! resets, as `ck quota` shows them.
//!
//! The app holds insula's `usage.watch` open. Its first notice says to read
//! now, and each later one names an account whose reading changed; notices
//! carry no data, so every notice is answered with one whole `usage.get`.
//! insula answers that from memory and never waits on a provider. An insula
//! without the watch is read every [`POLL`] instead. The rules this follows
//! are Usage Limits' [consumer-contract.md](https://github.com/cortexkit/insula):
//! the module id is pinned rather
//! than found by capability, a refused call says nothing about any account,
//! and a named account a reply leaves out stays until insula says its
//! provider's list is complete (see [`merge`]).

use std::{
    collections::HashSet,
    ops::{Deref, DerefMut},
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use cortexkit_provider_usage::ProviderUsage;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};
use tokio::sync::mpsc;

use super::{Op, call_options, request};

pub(super) mod explanation;

/// How often an insula without `usage.watch` is read.
const POLL: Duration = Duration::from_secs(60);

/// What the window shows of the quotas.
#[derive(Default)]
pub struct Quotas {
    /// The accounts held, in the order insula last served them, then those a
    /// later reply left out.
    pub entries: Vec<Entry>,
    pub state: QuotaState,
}

impl Quotas {
    /// Applies what the follower ([`follower`]) learned. Returns whether the
    /// quota entries or the state of the read changed.
    pub fn apply(&mut self, event: Event) -> bool {
        let before = (self.state.clone(), counts(&self.entries));
        let (entries_changed, state) = match event {
            Event::Read(reply) => {
                for line in &reply.skipped {
                    crate::log_line!("quotas: skipped {line}");
                }
                (merge(&mut self.entries, reply), QuotaState::Live)
            }
            Event::Failed(reason) => {
                let state = match self.state {
                    QuotaState::Live | QuotaState::Behind(_) => QuotaState::Behind(reason),
                    _ => QuotaState::Unavailable(reason),
                };
                (false, state)
            }
        };
        let state_changed = self.state != state;
        if state_changed {
            self.state = state;
        }
        let (accounts, rows) = counts(&self.entries);
        if (self.state.clone(), (accounts, rows)) != before {
            // Also on stderr, so changes in the quotas' state and in what is
            // held can be followed without the window.
            crate::log_line!(
                "quotas: {:?}, {accounts} accounts and {rows} provider rows without an account held",
                self.state
            );
        }
        entries_changed || state_changed
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum QuotaState {
    #[default]
    Reading,
    Live,
    /// The latest read failed, and why; what was read before is still shown.
    Behind(String),
    /// No read has worked yet, and why.
    Unavailable(String),
}

/// One account's reading as the app holds it: insula's entry, and the pools
/// on it the provider doesn't measure (`usage.unmeteredPools`), which the
/// shared `ProviderUsage` type has no field for yet. It reads as the entry
/// it wraps, so the rules that read windows, credit and identities read it
/// unchanged.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub reading: ProviderUsage,
    /// Two different failures can have the same error class. Keep the
    /// explanation even when there are no figures for this account.
    explanation: Option<Box<cause_words::Told>>,
    /// The person's name for a stored key, not an account identifier.
    pub key_label: Option<String>,
    /// The last inventory was incomplete for this key's provider. Keep the
    /// preceding figures, without claiming that the provider refreshed them.
    pub earlier_key: bool,
    /// In the order insula served them. Empty when it served none.
    pub unmetered: Vec<UnmeteredPool>,
}

impl Deref for Entry {
    type Target = ProviderUsage;

    fn deref(&self) -> &ProviderUsage {
        &self.reading
    }
}

impl DerefMut for Entry {
    fn deref_mut(&mut self) -> &mut ProviderUsage {
        &mut self.reading
    }
}

impl From<ProviderUsage> for Entry {
    fn from(reading: ProviderUsage) -> Self {
        Self {
            reading,
            explanation: None,
            key_label: None,
            earlier_key: false,
            unmetered: Vec::new(),
        }
    }
}

impl Entry {
    /// The reason for this reading, not an instruction to retry the read.
    pub fn explanation(
        &self,
        now: i64,
        zone: crate::clock::Zone,
        detailed: bool,
    ) -> Option<String> {
        explanation::reading(self.explanation.as_deref()?, now, zone, detailed)
    }

    /// Reads one entry of a `usage.get` reply. An entry `ProviderUsage`
    /// cannot read is an error; an unmetered pool this app cannot read is
    /// left out, with a line saying so for the log.
    pub fn read(value: Value) -> Result<(Self, Vec<String>), serde_json::Error> {
        let (unmetered, skipped) = unmetered_pools(&value);
        // The label follows the key's visibility. A reply with the key
        // reference withheld must not reveal it through a display name.
        let label = value
            .get("label")
            .and_then(Value::as_str)
            .filter(|s| s.len() <= 512)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains(char::is_control))
            .map(str::to_owned);
        let explanation = explanation::of(&value, false).map(Box::new);
        let reading: ProviderUsage = serde_json::from_value(value)?;
        let key_label = label.filter(|_| {
            reading.account.is_none()
                && reading
                    .credential_ref
                    .as_deref()
                    .is_some_and(|id| !id.is_empty())
        });
        Ok((
            Self {
                reading,
                explanation,
                key_label,
                earlier_key: false,
                unmetered,
            },
            skipped,
        ))
    }
}

/// For readings built outside a `usage.get` reply, as tests and scenes do:
/// a pool it leaves out is logged at once.
impl<'de> Deserialize<'de> for Entry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (entry, skipped) =
            Self::read(Value::deserialize(deserializer)?).map_err(serde::de::Error::custom)?;
        for line in skipped {
            crate::log_line!("quotas: skipped {line}");
        }
        Ok(entry)
    }
}

/// A pool a provider has but doesn't report usage for, such as the Gemini
/// models of a Google Workspace Antigravity login. It has no figure: it is
/// never 0% used and never 100%, so nothing that adds up or ranks usage
/// counts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnmeteredPool {
    /// insula's stable name for the pool, such as `gemini`. The pool's name
    /// when it has no title.
    pub id: String,
    /// The provider's display name, such as "Gemini Models".
    pub title: Option<String>,
    pub charge: Charge,
    /// `all` or `subset` of the provider's models, as on a window.
    pub model_scope: Option<String>,
}

/// What using an unmetered pool costs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Charge {
    /// The plan includes an allowance, of which the provider says nothing.
    Included,
    /// Every request is billed beyond the plan.
    PayAsYouGo,
    /// A charge this app doesn't know, as insula sent it (JSON text, or
    /// `absent`). The list is open; an unknown charge is read as
    /// [`Charge::PayAsYouGo`], the side that can't cost the person money
    /// they didn't expect.
    Unknown(String),
}

impl Charge {
    /// Whether the person pays for each use: true for pay as you go and for
    /// any charge this app doesn't know.
    pub fn billed(&self) -> bool {
        !matches!(self, Self::Included)
    }
}

/// The unknown charges already logged, so a value insula keeps sending is
/// logged once, not on every read.
static UNKNOWN_CHARGES: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// The entry's `usage.unmeteredPools`, each read on its own, and a line for
/// each one left out. Absent, or not a list, is no pools.
fn unmetered_pools(entry: &Value) -> (Vec<UnmeteredPool>, Vec<String>) {
    let mut skipped = Vec::new();
    let listed = match entry.get("usage").and_then(|u| u.get("unmeteredPools")) {
        None | Some(Value::Null) => return (Vec::new(), skipped),
        Some(Value::Array(listed)) => listed,
        Some(other) => {
            skipped.push(format!("unmetered pools that are not a list: {other}"));
            return (Vec::new(), skipped);
        }
    };
    let mut pools = Vec::new();
    for value in listed {
        match unmetered_pool(value) {
            Some(pool) => pools.push(pool),
            None => skipped.push(format!("an unmetered pool this app cannot read: {value}")),
        }
    }
    (pools, skipped)
}

/// One unmetered pool, field by field. Only `id` is needed: it names the
/// pool when there's no title, so without it the pool is left out. A title
/// or model scope that isn't text is taken as absent, since neither changes
/// what the pool is. A charge that is absent or unknown reads as pay as you
/// go (see [`Charge::Unknown`]).
fn unmetered_pool(value: &Value) -> Option<UnmeteredPool> {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let id = text("id")?;
    let charge = match value.get("charge") {
        Some(Value::String(charge)) if charge == "included" => Charge::Included,
        Some(Value::String(charge)) if charge == "pay_as_you_go" => Charge::PayAsYouGo,
        Some(Value::String(charge)) => Charge::Unknown(charge.clone()),
        Some(other) => Charge::Unknown(other.to_string()),
        None => Charge::Unknown("absent".into()),
    };
    if let Charge::Unknown(charge) = &charge
        && UNKNOWN_CHARGES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(charge.clone())
    {
        crate::log_line!(
            "quotas: unmetered pool charge {charge:?} is unknown; shown as pay as you go"
        );
    }
    Some(UnmeteredPool {
        id,
        title: text("title"),
        charge,
        model_scope: text("modelScope"),
    })
}

/// One `usage.get` reply.
#[derive(Debug, Default)]
pub struct Reply {
    entries: Vec<Entry>,
    /// The providers whose whole account set this reply holds.
    complete: Vec<String>,
    /// A line for each entry this app cannot read.
    skipped: Vec<String>,
    /// Only direct reads can retire an expired saved reset. Keep those rows
    /// as sent to distinguish an omitted balance or malformed duplicate.
    direct_rows: Vec<Value>,
}

impl Reply {
    pub(super) fn confirms_reset_balance(
        &self,
        target: &super::saved_reset::Target,
        earliest_ms: Option<i64>,
    ) -> bool {
        if !self.complete.contains(&target.provider) {
            return false;
        }
        let person = target.person.as_deref();
        let account = Some(target.account.as_str());
        let mut exact = self.direct_rows.iter().filter(|row| {
            row["provider"].as_str() == Some(target.provider.as_str())
                && row["account"].as_str() == account
                && row["personId"].as_str() == person
        });
        let Some(row) = exact.next() else {
            return false;
        };
        exact.next().is_none()
            && (person.is_some() || row["personId"].is_null())
            && self.entries.iter().any(|entry| {
                entry.provider == target.provider
                    && entry.account.as_deref() == account
                    && entry.person_id.as_deref() == person
            })
            && ["stale", "error", "errorClass"]
                .iter()
                .all(|field| row[*field].is_null())
            && row["savedResets"]["availableCount"]
                .as_u64()
                .is_some_and(|count| u32::try_from(count).is_ok())
            && row["fetchedAt"]
                .as_str()
                .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                .is_some_and(|at| earliest_ms.is_none_or(|first| at.timestamp_millis() >= first))
    }
}

/// The bytes of a `usage.get` reply: `{completeProviders, result: [entry]}`,
/// sent bare. Each entry is read on its own, so one this build cannot read
/// leaves the rest.
pub fn reply(bytes: &[u8]) -> Result<Reply, String> {
    decode_reply(bytes, false)
}

fn decode_reply(bytes: &[u8], direct: bool) -> Result<Reply, String> {
    let mut value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("a quota reply this app cannot read: {error}"))?;
    let Some(Value::Array(listed)) = value.get_mut("result").map(Value::take) else {
        return Err("a quota reply without its accounts".into());
    };
    let mut reply = Reply::default();
    for entry in &listed {
        match Entry::read(entry.clone()) {
            Ok((read, skipped)) => {
                let account = read.account.as_deref().unwrap_or("no account");
                for line in skipped {
                    reply
                        .skipped
                        .push(format!("{} {account}: {line}", read.provider));
                }
                reply.entries.push(read);
            }
            Err(error) => reply.skipped.push(format!(
                "an account this app cannot read ({error}): {entry}"
            )),
        }
    }
    // Absent, it names no provider complete: nothing may be removed.
    reply.complete = value
        .get("completeProviders")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if direct {
        reply.direct_rows = listed;
    }
    Ok(reply)
}

/// Updates the held entries the way Insula, the quota module, means a reply
/// to be read, and says whether any entry changed. An account the reply names
/// takes its new entry. A named account the reply leaves out stays, aging on
/// its own `fetchedAt`, unless the reply lists its provider as complete,
/// which says the provider's whole set is in this reply. On this computer a
/// stored key can also be followed by its reference. A provider row with
/// neither identity goes away as soon as the reply leaves it out.
///
/// A workspace whose people insula knows is one entry per person: the same
/// account, each with its own `personId`, and each its own allowance. A
/// reply naming one seat replaces that seat alone. A workspace entry without
/// `personId` is the whole workspace served as one row, which insula does
/// only while not every sign-in has a person, so it and the seats never
/// stand together: either form in a reply replaces the other.
fn merge(held: &mut Vec<Entry>, reply: Reply) -> bool {
    let named: HashSet<(&str, &str, Option<&str>)> = reply
        .entries
        .iter()
        .filter_map(|e| {
            Some((
                e.provider.as_str(),
                e.account.as_deref()?,
                e.person_id.as_deref(),
            ))
        })
        .collect();
    let replaced = |old: &Entry, account: &str| {
        let provider = old.provider.as_str();
        match old.person_id.as_deref() {
            Some(person) => {
                named.contains(&(provider, account, Some(person)))
                    || named.contains(&(provider, account, None))
            }
            None => named.iter().any(|&(p, a, _)| p == provider && a == account),
        }
    };
    let keys: HashSet<_> = reply
        .entries
        .iter()
        .filter_map(|entry| Some((entry.provider.as_str(), entry.credential_ref.as_deref()?)))
        .collect();
    let kept = || {
        held.iter().filter(|old| {
            !reply.complete.contains(&old.provider)
                && match old.account.as_deref() {
                    Some(account) => !replaced(old, account),
                    None => old.credential_ref.as_deref().is_some_and(|id| {
                        !id.is_empty() && !keys.contains(&(old.provider.as_str(), id))
                    }),
                }
        })
    };
    if held.iter().eq(reply.entries.iter().chain(kept()))
        && kept().all(|entry| entry.account.is_some() || entry.earlier_key)
    {
        return false;
    }
    let kept: Vec<_> = kept()
        .cloned()
        .map(|mut entry| {
            entry.earlier_key = entry.account.is_none();
            entry
        })
        .collect();
    let mut entries = reply.entries;
    entries.extend(kept);
    *held = entries;
    true
}

/// What the follower learned: a reply, or why a read failed.
pub enum Event {
    Read(Reply),
    Failed(String),
}

/// How many entries name an account, and how many stand for a provider with
/// no account named, such as one not set up, which a later reply that
/// leaves it out drops.
fn counts(entries: &[Entry]) -> (usize, usize) {
    let accounts = entries.iter().filter(|e| e.account.is_some()).count();
    (accounts, entries.len() - accounts)
}

/// Why a stretch of following stopped.
enum Stop {
    RouteDead,
    /// This insula has no watch: read on a timer instead.
    NoWatch,
    /// Trying again later may work.
    Retry(String),
    /// The window is gone.
    Closed,
}

/// Follows the quotas over `consumer`, sending what it learns to `tx` until
/// its receiver is gone.
pub async fn follower(consumer: Arc<SubcConsumer>, tx: mpsc::UnboundedSender<Event>) {
    let mut delay = Duration::from_secs(1);
    while !tx.is_closed() {
        let stop = match follow_once(&consumer, &tx).await {
            // Insula ended the watch cleanly, as when it restarts: open it
            // again shortly.
            Ok(()) => {
                delay = Duration::from_secs(1);
                tokio::time::sleep(super::REOPEN_AFTER).await;
                continue;
            }
            Err(stop) => stop,
        };
        match stop {
            Stop::Closed => return,
            Stop::NoWatch => return poll(&consumer, &tx).await,
            Stop::RouteDead => {}
            Stop::Retry(reason) => {
                if tx.send(Event::Failed(reason)).is_err() {
                    return;
                }
            }
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(30));
    }
}

/// One watch's life: open it, then read on each notice until it ends.
async fn follow_once(
    consumer: &SubcConsumer,
    tx: &mpsc::UnboundedSender<Event>,
) -> Result<(), Stop> {
    let options = SubscribeOptions {
        event_buffer: 32,
        ..Default::default()
    };
    let (target, identity, body) = request(Op::InsulaUsageWatch, &serde_json::json!({}));
    let mut watch = match consumer.subscribe(target, identity, body, options).await {
        Ok(watch) => watch,
        Err(CallError::Module(refusal)) if super::not_offered(&refusal.code) => {
            return Err(Stop::NoWatch);
        }
        Err(error) if super::watch_route_dead("insula", &error) => return Err(Stop::RouteDead),
        Err(error) => return Err(stop_for(error)),
    };
    while watch.events().recv().await.is_some() {
        // One read answers every notice already waiting.
        while watch.events().try_recv().is_ok() {}
        read(consumer, tx).await?;
    }
    // An insula without the watch refuses it here, not when subscribing.
    match super::ended(&mut watch).await {
        Err(error) if super::watch_route_dead("insula", &error) => Err(Stop::RouteDead),
        Err(CallError::Module(refusal)) if super::not_offered(&refusal.code) => Err(Stop::NoWatch),
        ended => ended.map_err(stop_for),
    }
}

/// Reads on a timer, for an insula without the watch.
async fn poll(consumer: &SubcConsumer, tx: &mpsc::UnboundedSender<Event>) {
    loop {
        match read(consumer, tx).await {
            Err(Stop::Closed) => return,
            Err(Stop::Retry(reason)) => {
                if tx.send(Event::Failed(reason)).is_err() {
                    return;
                }
            }
            _ => {}
        }
        tokio::time::sleep(POLL).await;
    }
}

async fn read(consumer: &SubcConsumer, tx: &mpsc::UnboundedSender<Event>) -> Result<(), Stop> {
    let (target, identity, body) = request(Op::InsulaUsageGet, &serde_json::json!({}));
    let bytes = super::call(consumer, target, identity, body, call_options())
        .await
        .map_err(stop_for)?;
    let reply = reply(&bytes).map_err(Stop::Retry)?;
    tx.send(Event::Read(reply)).map_err(|_| Stop::Closed)
}

/// Reads the quotas once, besides the watch, when an answer says the rows
/// held are out of date (a saved reset refused for naming no person). The
/// result applies like any read: a failure keeps what was read before.
pub async fn read_once(consumer: &SubcConsumer) -> Event {
    read_once_using(async |op, params| {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, call_options()).await
    })
    .await
}

/// [`read_once`] with a supplied sender.
pub async fn read_once_using(
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Event {
    match call(Op::InsulaUsageGet, serde_json::json!({})).await {
        Ok(bytes) => decode_reply(&bytes, true).map_or_else(Event::Failed, Event::Read),
        Err(error) => Event::Failed(failure(error)),
    }
}

fn stop_for(error: CallError) -> Stop {
    Stop::Retry(failure(error))
}

fn failure(error: CallError) -> String {
    match error {
        CallError::Module(refusal) => super::read_refusal(
            "insula",
            "the quotas",
            &refusal.code,
            &refusal.message,
            true,
            None,
        ),
        other => super::out_of_reach("insula", &other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Reply {
        reply(fixture_bytes!("quota-wire-v1/usage-get.json")).unwrap()
    }

    fn accounts(entries: &[Entry]) -> Vec<(String, Option<String>)> {
        entries
            .iter()
            .map(|e| (e.provider.clone(), e.account.clone()))
            .collect()
    }

    #[test]
    fn the_reply_reads_every_account_and_the_complete_providers() {
        let reply = sample();
        assert!(reply.skipped.is_empty(), "{:?}", reply.skipped);
        assert_eq!(reply.entries.len(), 6);
        assert_eq!(
            reply.complete,
            ["codex", "claude", "deepseek", "antigravity"]
        );
        let unread = reply
            .entries
            .iter()
            .find(|e| e.account.as_deref() == Some("unread@example.com"))
            .unwrap();
        assert_eq!(unread.error_class.as_deref(), Some("credential_rejected"));
    }

    #[test]
    fn an_account_this_app_cannot_read_leaves_the_rest() {
        let mut value: Value =
            serde_json::from_slice(fixture_bytes!("quota-wire-v1/usage-get.json")).unwrap();
        value["result"][1]["provider"] = Value::Null;
        let reply = reply(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!((reply.entries.len(), reply.skipped.len()), (5, 1));
    }

    fn entry(provider: &str, account: Option<&str>) -> Entry {
        let mut value = serde_json::json!({ "provider": provider });
        if let Some(account) = account {
            value["account"] = account.into();
        }
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn an_account_left_out_stays_until_its_provider_is_complete() {
        let mut held = vec![
            entry("codex", Some("a")),
            entry("codex", Some("b")),
            entry("claude", None),
        ];
        // A reply naming only a: b stays, since codex is not complete; the
        // entry without an account is not kept.
        let partial = Reply {
            entries: vec![entry("codex", Some("a"))],
            ..Reply::default()
        };
        assert!(merge(&mut held, partial));
        assert_eq!(
            accounts(&held),
            [
                ("codex".into(), Some("a".into())),
                ("codex".into(), Some("b".into()))
            ]
        );
        // Once codex is complete without b, b is gone.
        let complete = Reply {
            entries: vec![entry("codex", Some("a"))],
            complete: vec!["codex".into()],
            ..Reply::default()
        };
        assert!(merge(&mut held, complete));
        assert_eq!(accounts(&held), [("codex".into(), Some("a".into()))]);
    }

    #[test]
    fn applying_quotas_reports_changes_to_entries_or_read_status() {
        let mut quotas = Quotas::default();
        let failed = || Event::Failed("The quota read timed out.".into());
        assert!(quotas.apply(failed()), "first failure before a read");
        assert!(!quotas.apply(failed()), "same unavailable status");
        assert!(quotas.apply(Event::Read(sample())), "first good read");
        assert!(!quotas.apply(Event::Read(sample())), "equal good read");
        assert!(quotas.apply(failed()), "failure after success");
        assert_eq!(quotas.entries.len(), 6, "failure keeps the quotas");
        assert!(!quotas.apply(failed()), "same failure after success");
        assert!(
            quotas.apply(Event::Read(sample())),
            "success clears failure"
        );

        let mut changed = sample();
        changed.entries[0].account = Some("other@example.com".into());
        assert!(quotas.apply(Event::Read(changed)), "changed account");
        let emptied = || {
            Event::Read(Reply {
                complete: sample().complete,
                ..Reply::default()
            })
        };
        assert!(quotas.apply(emptied()), "complete empty list");
        assert!(quotas.entries.is_empty());
        assert!(!quotas.apply(emptied()), "equal empty list");

        let mut quotas = Quotas::default();
        assert!(
            quotas.apply(emptied()),
            "first empty read is still new data"
        );
    }

    /// The v4 samples' two seats of one workspace, and the same workspace
    /// served as one row while a sign-in has no person yet.
    fn seats() -> Reply {
        reply(fixture_bytes!("quota-wire-v4/usage-get-seats.json")).unwrap()
    }

    fn merged() -> Reply {
        reply(fixture_bytes!("quota-wire-v4/usage-get-merged.json")).unwrap()
    }

    /// Each held row as (account, sign-in, percent used).
    fn readings(entries: &[Entry]) -> Vec<(String, String, f64)> {
        entries
            .iter()
            .map(|e| {
                (
                    e.account.clone().unwrap_or_default(),
                    e.credential_ref.clone().unwrap_or_default(),
                    e.usage
                        .as_ref()
                        .and_then(|u| u.primary.as_ref())
                        .map_or(-1., |w| w.used_percent),
                )
            })
            .collect()
    }

    fn reading(account: &str, sign_in: &str, used: f64) -> (String, String, f64) {
        (account.into(), sign_in.into(), used)
    }

    /// `reply` without its complete providers: it says nothing about rows it
    /// leaves out.
    fn partial(mut reply: Reply) -> Reply {
        reply.complete.clear();
        reply
    }

    const WORKSPACE: &str = "workspace-synthetic-shared";
    const FIRST: &str = "chatgpt:openai:first";
    const SECOND: &str = "chatgpt:openai:second";

    #[test]
    fn an_incomplete_update_keeps_the_last_good_row_of_the_seat_it_leaves_out() {
        let mut held = Vec::new();
        merge(&mut held, seats());
        let mut update = partial(seats());
        update
            .entries
            .retain(|e| e.credential_ref.as_deref() == Some(FIRST));
        update.entries[0]
            .usage
            .as_mut()
            .unwrap()
            .primary
            .as_mut()
            .unwrap()
            .used_percent = 90.;
        assert!(merge(&mut held, update));
        assert_eq!(
            readings(&held),
            [
                reading(WORKSPACE, FIRST, 90.),
                reading(WORKSPACE, SECOND, 75.)
            ],
            "an update for one seat replaced its sibling"
        );
        // Once insula says the Codex list is whole, a seat it leaves out is gone.
        let mut complete = seats();
        complete
            .entries
            .retain(|e| e.credential_ref.as_deref() == Some(FIRST));
        assert!(merge(&mut held, complete));
        assert_eq!(readings(&held), [reading(WORKSPACE, FIRST, 40.)]);
    }

    #[test]
    fn one_merged_row_becoming_two_seats_and_back_never_keeps_both_forms() {
        let forms: [fn(Reply) -> Reply; 2] = [partial, |reply| reply];
        for read in forms {
            let mut held = Vec::new();
            merge(&mut held, read(merged()));
            assert_eq!(readings(&held), [reading(WORKSPACE, FIRST, 40.)]);
            assert!(merge(&mut held, read(seats())));
            assert_eq!(
                readings(&held),
                [
                    reading(WORKSPACE, FIRST, 40.),
                    reading(WORKSPACE, SECOND, 75.)
                ],
                "the merged row stayed beside the seats"
            );
            assert!(merge(&mut held, read(merged())));
            assert_eq!(
                readings(&held),
                [reading(WORKSPACE, FIRST, 40.)],
                "a seat stayed beside the merged row"
            );
        }
    }

    #[test]
    fn a_seat_moving_to_another_workspace_is_read_as_its_own_row() {
        let moved = |complete: bool| {
            let mut reply = seats();
            reply.entries[0].account = Some("workspace-synthetic-other".into());
            if !complete {
                reply.complete.clear();
                reply.entries.truncate(1);
            }
            reply
        };
        // insula names only the moved seat: the rows it leaves out stay, the
        // first seat's old one included, until the list is whole.
        let mut held = Vec::new();
        merge(&mut held, seats());
        assert!(merge(&mut held, moved(false)));
        assert_eq!(
            readings(&held),
            [
                reading("workspace-synthetic-other", FIRST, 40.),
                reading(WORKSPACE, FIRST, 40.),
                reading(WORKSPACE, SECOND, 75.)
            ]
        );
        assert!(merge(&mut held, moved(true)));
        assert_eq!(
            readings(&held),
            [
                reading("workspace-synthetic-other", FIRST, 40.),
                reading(WORKSPACE, SECOND, 75.)
            ]
        );
    }

    #[test]
    fn an_accountless_key_keeps_its_last_reading_only_until_a_complete_inventory() {
        let both = || reply(fixture_bytes!("quota-wire-v6/usage-get-two-keys.json")).unwrap();
        let one = || {
            let mut list = both();
            list.entries.pop();
            list
        };
        let mut held = both().entries;
        assert!(merge(&mut held, partial(one())));
        assert_eq!(held.len(), 2);
        assert!(!held[0].earlier_key && held[1].earlier_key);
        assert!(!merge(&mut held, partial(one())));
        assert!(merge(&mut held, both()));
        assert!(!held[1].earlier_key);
        assert!(merge(&mut held, one()));
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].credential_ref.as_deref(), Some("apikey:deepseek"));
    }

    #[test]
    fn a_notice_carries_no_quota_data() {
        // Every notice is answered with a whole read, so the app reads none
        // of a notice's fields; the samples hold only these.
        for bytes in [
            &fixture_bytes!("quota-wire-v1/usage-watch-read-now.json")[..],
            &fixture_bytes!("quota-wire-v1/usage-watch-row-change.json")[..],
        ] {
            let notice: Value = serde_json::from_slice(bytes).unwrap();
            let keys: HashSet<&str> = notice
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            assert!(
                keys.is_subset(&HashSet::from([
                    "kind", "epoch", "seq", "provider", "account"
                ])),
                "{keys:?}"
            );
        }
    }

    fn unmetered_sample(name: &str) -> Value {
        let bytes: &[u8] = match name {
            "unmetered" => {
                fixture_bytes!("insula-unmetered-v1-pretag/usage-get-unmetered.json")
            }
            _ => fixture_bytes!("insula-unmetered-v1-pretag/usage-get-unknown-charge.json"),
        };
        serde_json::from_slice(bytes).unwrap()
    }

    fn read(value: &Value) -> Reply {
        reply(&serde_json::to_vec(value).unwrap()).unwrap()
    }

    #[test]
    fn an_account_with_only_unmetered_pools_is_a_serving_row_with_both_pools() {
        let reply = read(&unmetered_sample("unmetered"));
        assert!(reply.skipped.is_empty(), "{:?}", reply.skipped);
        assert_eq!(reply.complete, ["antigravity"]);
        let [member, personal] = &reply.entries[..] else {
            panic!("two accounts: {:?}", reply.entries);
        };
        assert_eq!(member.account.as_deref(), Some("member@example.com"));
        assert_eq!(member.error_class, None);
        assert!(member.fetched_at.is_some());
        let pool = |id: &str, title: &str, charge| UnmeteredPool {
            id: id.into(),
            title: Some(title.into()),
            charge,
            model_scope: Some("subset".into()),
        };
        assert_eq!(
            member.unmetered,
            [
                pool("gemini", "Gemini Models", Charge::Included),
                pool("3p", "Third-Party Models", Charge::PayAsYouGo)
            ]
        );
        assert!(personal.unmetered.is_empty());
        assert!(!Charge::Included.billed() && Charge::PayAsYouGo.billed());
    }

    #[test]
    fn an_unknown_charge_reads_intact_and_is_billed() {
        let reply = read(&unmetered_sample("unknown-charge"));
        assert!(reply.skipped.is_empty(), "{:?}", reply.skipped);
        let pools = &reply.entries[0].unmetered;
        assert_eq!(pools.len(), 1);
        assert_eq!(pools[0].charge, Charge::Unknown("future_kind".into()));
        assert!(pools[0].charge.billed());
        assert_eq!(pools[0].model_scope, None);
    }

    #[test]
    fn each_unmetered_pool_is_read_field_by_field() {
        let mut value = unmetered_sample("unmetered");
        value["result"][0]["usage"]["unmeteredPools"] = serde_json::json!([
            {"title": "No id", "charge": "included"},
            "not a pool",
            {"id": "gemini", "title": 7, "modelScope": ["all"]},
            {"id": "3p", "title": "  ", "charge": 2},
        ]);
        let reply = read(&value);
        assert_eq!(reply.skipped.len(), 2, "{:?}", reply.skipped);
        assert!(
            reply.skipped[0].starts_with("antigravity member@example.com: "),
            "{:?}",
            reply.skipped
        );
        assert_eq!(
            reply.entries[0].unmetered,
            [
                UnmeteredPool {
                    id: "gemini".into(),
                    title: None,
                    charge: Charge::Unknown("absent".into()),
                    model_scope: None,
                },
                UnmeteredPool {
                    id: "3p".into(),
                    title: None,
                    charge: Charge::Unknown("2".into()),
                    model_scope: None,
                }
            ]
        );
        // A pool list that isn't a list leaves the account as it was read.
        value["result"][0]["usage"]["unmeteredPools"] = serde_json::json!({"id": "gemini"});
        let reply = read(&value);
        assert_eq!(reply.entries.len(), 2);
        assert!(reply.entries[0].unmetered.is_empty());
        assert_eq!(reply.skipped.len(), 1, "{:?}", reply.skipped);
    }

    #[test]
    fn a_reading_whose_pools_alone_change_is_a_change() {
        let mut held = Vec::new();
        assert!(merge(&mut held, read(&unmetered_sample("unmetered"))));
        assert!(!merge(&mut held, read(&unmetered_sample("unmetered"))));
        let mut value = unmetered_sample("unmetered");
        value["result"][0]["usage"]["unmeteredPools"][1]["charge"] = "included".into();
        assert!(merge(&mut held, read(&value)));
        assert_eq!(held[0].unmetered[1].charge, Charge::Included);
    }
}
