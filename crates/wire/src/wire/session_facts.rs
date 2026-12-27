//! A model session's facts as Occipital serves them (`session.details`): the
//! model it runs on and the tokens it has spent. Delegated work's dialogs
//! show them beside a worker's transcript.
//!
//! The token counts are the runner's own totals for the whole session: every
//! model step it took, for every message it was given, and they never go
//! down. A count the reply leaves out means no step reported it, which is
//! unknown, not zero.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;
use subc_client_rs::CallError;

use super::conn::Conn;
#[cfg(test)]
use super::request;
use super::transcript::{Key, ReadError, Unlocking};
use super::{Op, call_options};

/// The model a session runs on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionModel {
    pub provider: Option<String>,
    pub model: String,
    /// The effort, such as `xhigh`, when the runner was given one.
    pub variant: Option<String>,
    /// The effort the runner sends when none was given, from the vendor's
    /// documented default; present only without `variant`.
    pub default_variant: Option<String>,
}

/// The tokens a session spent, each `None` when no step reported it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionUsage {
    /// Input the provider read anew, not from its prompt cache.
    pub input: Option<u64>,
    pub cached_input: Option<u64>,
    pub cache_write: Option<u64>,
    pub output: Option<u64>,
    /// The part of `output` the model spent reasoning, for providers that
    /// say so.
    pub reasoning: Option<u64>,
    pub steps: Option<u64>,
    /// Steps that reported no token counts at all, so the totals leave them
    /// out.
    pub unreported_steps: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionFacts {
    pub model: Option<SessionModel>,
    /// `None` when the reply carries no `usage`: the runner leaves it out
    /// until the session has counts to report.
    pub usage: Option<SessionUsage>,
}

/// The request for `key`'s facts. It names the harness, as every read of an
/// Occipital chat does: without one, Occipital looks for the session on
/// Broca and refuses any other runner's.
pub fn params(key: &Key) -> Value {
    serde_json::json!({"harness": key.0, "session": key.1})
}

/// The facts in Occipital's wrapped `session.details` reply. Members this
/// app doesn't use, such as the run and the sender, are left alone, and a
/// count that isn't a whole number of at least zero reads as unknown.
pub fn facts(body: &[u8]) -> Result<SessionFacts, String> {
    let reply: Value = super::decode(body)
        .map_err(|error| format!("session details this app cannot read: {error}"))?;
    let text = |value: &Value, name: &str| {
        value
            .get(name)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let model = reply.get("model").and_then(|model| {
        Some(SessionModel {
            model: text(model, "model")?,
            provider: text(model, "provider"),
            variant: text(model, "variant"),
            default_variant: text(model, "defaultVariant"),
        })
    });
    let usage = reply
        .get("usage")
        .filter(|usage| usage.is_object())
        .map(|usage| {
            let count = |name: &str| usage.get(name).and_then(Value::as_u64);
            SessionUsage {
                input: count("input_tokens"),
                cached_input: count("cached_input_tokens"),
                cache_write: count("cache_write_tokens"),
                output: count("output_tokens"),
                reasoning: count("reasoning_tokens"),
                steps: count("steps"),
                unreported_steps: count("unreported_steps"),
            }
        });
    Ok(SessionFacts { model, usage })
}

#[derive(Debug)]
pub enum Failure {
    Unlocking { cause: Unlocking, message: String },
    Other(String),
}

impl Failure {
    fn words(&self) -> &str {
        match self {
            Self::Unlocking { cause, .. } => cause.words(),
            Self::Other(reason) => reason,
        }
    }
}

impl From<&str> for Failure {
    fn from(reason: &str) -> Self {
        Self::Other(reason.into())
    }
}

pub async fn read(conn: &Conn, key: &Key) -> Result<SessionFacts, ReadError<Failure>> {
    let op = Op::OccipitalSessionDetails;
    match conn.call(op, &params(key), call_options()).await {
        Ok(bytes) => facts(&bytes).map_err(|reason| ReadError::Failed(Failure::Other(reason))),
        Err(error) => Err(super::transcript::read_error(op, &error, || match &error {
            CallError::Module(refusal) => match Unlocking::from_refusal(refusal) {
                Some(cause) => Failure::Unlocking {
                    cause,
                    message: refusal.message.clone(),
                },
                None => Failure::Other(super::read_refusal(
                    "occipital",
                    "this chat",
                    &refusal.code,
                    &refusal.message,
                    true,
                    Some(super::transcript::CHAT_NO_LONGER_KEPT),
                )),
            },
            other => Failure::Other(super::out_of_reach("occipital", other)),
        })),
    }
}

/// While a session is in a turn, how long after one read of its facts the
/// next may go out, however often its chat changes meanwhile.
pub const RUNNING_EVERY: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Held {
    good: Option<SessionFacts>,
    failed: Option<Failure>,
    /// The chat's revision when the last read went out, and when.
    asked: Option<(u64, Instant)>,
    reading: bool,
    failures: u32,
}

/// The facts read for each session a dialog shows. A failed read keeps the
/// last good facts, and is tried again after [`super::retry_wait`].
#[derive(Default)]
pub struct SessionFactsReads {
    by_session: HashMap<Key, Held>,
}

impl SessionFactsReads {
    /// Drops the facts, failure and read bookkeeping for a session that
    /// will now be read from another computer.
    pub fn forget(&mut self, key: &Key) {
        self.by_session.remove(key);
    }

    /// The session has another link to the same computer: its facts are read
    /// again over it, and those held stand until then.
    pub fn read_over(&mut self, key: &Key) {
        if let Some(held) = self.by_session.get_mut(key) {
            held.reading = false;
            held.asked = None;
        }
    }

    /// Whether facts, a failure or a read are held for the session.
    pub fn holds(&self, key: &Key) -> bool {
        self.by_session.contains_key(key)
    }

    /// The last good facts, or why there are none yet: `Err(None)` while the
    /// first read is under way.
    pub fn of(&self, key: &Key) -> Result<&SessionFacts, Option<&str>> {
        match self.by_session.get(key) {
            Some(Held {
                good: Some(good), ..
            }) => Ok(good),
            Some(held) => Err(held.failed.as_ref().map(Failure::words)),
            None => Err(None),
        }
    }

    /// Whether `key`'s facts should be read now, with its chat at
    /// `revision`. Facts never read are read; a finished session's are read
    /// once. While the session is `running`, a chat that changed since the
    /// last read reads them again, at most every [`RUNNING_EVERY`].
    pub fn due(&self, key: &Key, revision: u64, running: bool, now: Instant) -> bool {
        self.due_in(key, revision, running, now) == Some(Duration::ZERO)
    }

    /// Time until the next read can start, or none until the chat or facts change.
    pub fn due_in(
        &self,
        key: &Key,
        revision: u64,
        running: bool,
        now: Instant,
    ) -> Option<Duration> {
        let Some(held) = self.by_session.get(key) else {
            return Some(Duration::ZERO);
        };
        if held.reading {
            return None;
        }
        let Some((asked_at, when)) = held.asked else {
            return Some(Duration::ZERO);
        };
        let since = now.saturating_duration_since(when);
        if held.failed.is_some() && held.good.is_none() {
            return Some(super::retry_wait(held.failures).saturating_sub(since));
        }
        (running && revision != asked_at).then(|| RUNNING_EVERY.saturating_sub(since))
    }

    pub fn begin(&mut self, key: &Key, revision: u64, now: Instant) {
        let held = self.by_session.entry(key.clone()).or_default();
        held.asked = Some((revision, now));
        held.reading = true;
    }

    pub fn apply(&mut self, key: &Key, result: Result<SessionFacts, Failure>) {
        let held = self.by_session.entry(key.clone()).or_default();
        held.reading = false;
        match result {
            Ok(facts) => {
                held.good = Some(facts);
                held.failed = None;
                held.failures = 0;
            }
            Err(reason) => {
                if let Failure::Unlocking { cause, message } = &reason
                    && !matches!(&held.failed, Some(Failure::Unlocking { cause: was, .. }) if was == cause)
                {
                    log_line!(
                        "session details: {}: provider_unavailable: {message}",
                        key.1
                    );
                }
                held.failed = Some(reason);
                held.failures += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_session_facts_v4_keeps_usage_absence_distinct_from_zero() {
        for (raw, usage, unknown_sender) in [
            (
                fixture!("phone-session-facts-v4/details-usage.json"),
                true,
                false,
            ),
            (
                fixture!("phone-session-facts-v4/details-no-usage.json"),
                false,
                true,
            ),
            (
                fixture!("phone-session-facts-v4/details-no-grant.json"),
                false,
                false,
            ),
            (
                fixture!("phone-session-facts-v4/details-sender-refused.json"),
                false,
                false,
            ),
        ] {
            let body = format!(r#"{{"result":{raw}}}"#);
            let read = facts(body.as_bytes()).unwrap();
            let model = read.model.unwrap();
            assert_eq!(model.model, "claude-opus-4-1");
            assert_eq!(model.variant.as_deref(), Some("thinking"));
            let raw: Value = super::super::decode(body.as_bytes()).unwrap();
            // `facts` exposes model and usage only; sending is granted by the transcript.
            assert_eq!(raw["incarnation"], "6a6ce2eb-b065-4df0-806e-44bcf531e128");
            assert_eq!(
                raw.get("senderUnknown").and_then(Value::as_bool),
                unknown_sender.then_some(true)
            );
            assert_eq!(raw.get("sender").is_some(), usage);
            if usage {
                assert_eq!(
                    read.usage,
                    Some(SessionUsage {
                        input: Some(5120),
                        cached_input: Some(4096),
                        output: Some(812),
                        steps: Some(3),
                        unreported_steps: Some(0),
                        ..SessionUsage::default()
                    })
                );
            } else {
                assert_eq!(read.usage, None);
            }
        }
    }

    /// Occipital names the effort a runner falls back to only when none was
    /// chosen, and never both.
    #[test]
    fn session_facts_read_a_default_effort_apart_from_a_chosen_one() {
        let read = |body: &str| facts(body.as_bytes()).unwrap().model.unwrap();
        let fallback = read(fixture!(
            "phone-session-default-effort-v1/01-details-default-effort.json"
        ));
        assert_eq!(fallback.variant, None);
        assert_eq!(fallback.default_variant.as_deref(), Some("xhigh"));
        let chosen = read(fixture!(
            "phone-session-default-effort-v1/03-details-chosen-effort.json"
        ));
        assert_eq!(chosen.variant.as_deref(), Some("high"));
        assert_eq!(chosen.default_variant, None);
    }

    #[test]
    fn session_facts_read_a_workers_model_and_whole_session_tokens() {
        let key = (
            "broca".to_string(),
            "alfonso:bg_00000064bddfded5".to_string(),
        );
        let (_, _, body) = request(Op::OccipitalSessionDetails, &params(&key));
        let sent: Value = serde_json::from_slice::<Value>(&body).unwrap()["params"].clone();
        let recorded: Value = serde_json::from_str(fixture!(
            "phone-reader-broca-completion-v1/01-old-session-details.request.json"
        ))
        .unwrap();
        // The phone adds members of its own to every request.
        for name in ["harness", "session"] {
            assert_eq!(sent[name], recorded[name], "{name}");
        }
        assert_eq!(
            sent.as_object().unwrap().len(),
            2,
            "only harness and session"
        );

        let read = facts(
            fixture!("phone-reader-broca-completion-v1/01-old-session-details.json").as_bytes(),
        )
        .unwrap();
        assert_eq!(
            read.model,
            Some(SessionModel {
                provider: Some("openai".into()),
                model: "gpt-6.1-sol".into(),
                variant: Some("xhigh".into()),
                default_variant: None,
            })
        );
        assert_eq!(
            read.usage,
            Some(SessionUsage {
                input: Some(19282),
                cached_input: Some(54272),
                cache_write: Some(0),
                output: Some(1135),
                reasoning: Some(429),
                steps: Some(4),
                unreported_steps: Some(0),
            })
        );
    }

    #[test]
    fn session_facts_leave_unreported_counts_unknown() {
        // The command examples omit usage. Exercise partial counts on
        // the same reply shape without recording anyone's actual usage.
        let with_counts = |raw: &str, usage: Value| {
            let mut sample: Value = serde_json::from_str(raw).unwrap();
            sample["result"]["usage"] = usage;
            facts(&serde_json::to_vec(&sample).unwrap()).unwrap()
        };
        let read = with_counts(
            fixture!("phone-commands-v4/01-details-broca.json"),
            serde_json::json!({"output_tokens": 240, "steps": 3}),
        );
        let usage = read.usage.unwrap();
        assert_eq!(usage.reasoning, None, "no step reported reasoning");
        assert_eq!(usage.output, Some(240));
        assert_eq!(usage.steps, Some(3));
        // An Alfonso on Pi runs with no variant.
        let pi = with_counts(
            fixture!("phone-commands-v4/03-details-pi.json"),
            serde_json::json!({"unreported_steps": 2}),
        );
        assert_eq!(pi.model.unwrap().variant, None);
        assert_eq!(pi.usage.unwrap().unreported_steps, Some(2));
        // Before a session has counts, the reply has no usage; a count that
        // isn't a whole number reads as unknown rather than failing the rest.
        let early = facts(br#"{"result":{"model":{"model":"m","provider":""},"usage":{"input_tokens":-1,"steps":2}}}"#).unwrap();
        assert_eq!(early.model.as_ref().unwrap().provider, None);
        assert_eq!(early.usage.as_ref().unwrap().input, None);
        assert_eq!(early.usage.unwrap().steps, Some(2));
        assert_eq!(facts(br#"{"result":{}}"#).unwrap(), SessionFacts::default());
        assert!(
            facts(br#"{"model":{"model":"bare"}}"#).is_err(),
            "Occipital wraps its replies"
        );
    }

    #[test]
    fn forgetting_facts_makes_a_fresh_read_due_without_the_old_facts_or_failure() {
        let [key, other] = ["alfonso:bg_1", "alfonso:bg_2"].map(|id| ("broca".into(), id.into()));
        let mut reads = SessionFactsReads::default();
        let now = Instant::now();
        let good = SessionFacts::default();
        for session in [&key, &other] {
            reads.begin(session, 1, now);
            reads.apply(session, Ok(good.clone()));
            reads.begin(session, 2, now);
            reads.apply(session, Err("gone".into()));
            reads.begin(session, 3, now);
        }
        reads.forget(&key);

        assert!(!reads.by_session.contains_key(&key));
        assert_eq!(reads.of(&key), Err(None));
        assert!(reads.due(&key, 3, true, now));
        assert_eq!(reads.of(&other), Ok(&good));
        assert_eq!(reads.due_in(&other, 3, true, now), None);
        let held = &reads.by_session[&other];
        assert_eq!(held.failed.as_ref().map(Failure::words), Some("gone"));
        assert_eq!(held.failures, 1);
        assert_eq!(held.asked, Some((3, now)));
        assert!(held.reading);
    }

    #[test]
    fn session_facts_are_read_once_and_again_only_while_the_session_runs() {
        let key = ("broca".to_string(), "alfonso:bg_1".to_string());
        let mut reads = SessionFactsReads::default();
        let start = Instant::now();
        assert!(reads.due(&key, 1, false, start), "never read");
        assert_eq!(reads.due_in(&key, 1, false, start), Some(Duration::ZERO));
        reads.begin(&key, 1, start);
        assert!(
            !reads.due(&key, 2, true, start + RUNNING_EVERY),
            "one read at a time"
        );
        reads.apply(&key, Ok(SessionFacts::default()));
        assert!(reads.of(&key).is_ok());
        let later = start + RUNNING_EVERY;
        assert!(
            !reads.due(&key, 2, false, later),
            "a finished session reads once"
        );
        assert!(!reads.due(&key, 1, true, later), "nothing new in the chat");
        assert_eq!(reads.due_in(&key, 1, true, later), None);
        assert!(
            !reads.due(&key, 2, true, start + Duration::from_secs(3)),
            "too soon"
        );
        assert_eq!(
            reads.due_in(&key, 2, true, start + Duration::from_secs(3)),
            Some(RUNNING_EVERY - Duration::from_secs(3)),
        );
        assert!(
            reads.due(&key, 2, true, later),
            "a running session's chat moved"
        );
        // A failed read keeps the last good facts.
        reads.begin(&key, 2, later);
        reads.apply(&key, Err("gone".into()));
        assert!(reads.of(&key).is_ok());
        // With none to keep, it says why, and waits before reading again.
        let other = ("broca".to_string(), "alfonso:bg_2".to_string());
        reads.begin(&other, 1, start);
        reads.apply(&other, Err("Occipital refused".into()));
        assert_eq!(reads.of(&other).err(), Some(Some("Occipital refused")));
        assert!(!reads.due(&other, 1, false, start + Duration::from_secs(5)));
        assert!(reads.due(&other, 1, false, start + super::super::RETRY_AFTER));
    }
}
