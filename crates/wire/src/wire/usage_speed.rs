//! How fast one computer's models write, from its Spending Tracker's
//! `usage.speed.read`: the averages over the last minute, five minutes and
//! hour, with what each window is made of. The read takes no parameters.
//!
//! Members this app doesn't know are ignored, and a number that is absent is
//! unknown, never zero. A reply without one of the three windows, or with a
//! speed that is no speed, is unreadable as a whole, so a figure is never
//! drawn from half an answer.

use serde::Deserialize;
use serde_json::{Map, Value};
use subc_client_rs::CallError;

use super::conn::{Conn, ReadNotShared};
use super::{Op, call_options, decode, not_offered, out_of_reach, read_refusal};

const MODULE: &str = "astrocyte";
/// What the read asks for, as a refusal names it to the person.
const WHAT: &str = "these figures";

/// The three windows, by the length the reply names each with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Span {
    #[default]
    Minute,
    FiveMinutes,
    Hour,
}

impl Span {
    pub const ALL: [Self; 3] = [Self::Minute, Self::FiveMinutes, Self::Hour];

    pub fn window_ms(self) -> u64 {
        match self {
            Self::Minute => 60_000,
            Self::FiveMinutes => 300_000,
            Self::Hour => 3_600_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Reply {
    /// Whether the Spending Tracker follows its steps now. While it
    /// doesn't, its windows say nothing about this moment.
    pub live: bool,
    #[serde(default)]
    windows: Vec<Window>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Window {
    window_ms: u64,
    /// How much of the window the Spending Tracker has seen: less than the
    /// whole of it right after a start.
    pub covered_ms: u64,
    /// Absent while nothing of the window is covered.
    pub tokens_per_second: Option<f64>,
    pub steps: Option<u64>,
    /// The steps whose answer came without a count of its tokens.
    pub steps_without_output: Option<u64>,
    pub input_tokens: Option<u64>,
    pub cached_input_tokens: Option<u64>,
    #[serde(default)]
    pub models: Vec<Model>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Model {
    pub provider: Option<String>,
    pub model: Option<String>,
    /// The service level, given for any but the standard one.
    pub service_tier: Option<String>,
    /// How much of the window's output it wrote a second.
    pub tokens_per_second: Option<f64>,
    /// How fast it writes one answer, from the request to the answer's last
    /// piece. Absent with too few measured answers.
    pub answer_tokens_per_second: Option<f64>,
}

impl Reply {
    pub fn window(&self, span: Span) -> Option<&Window> {
        self.windows
            .iter()
            .find(|window| window.window_ms == span.window_ms())
    }

    /// Why the averages can't be worked out from this reply, if they can't.
    fn fault(&self) -> Option<String> {
        if !self.live {
            return None;
        }
        let wrong = |speed: Option<f64>| speed.filter(|it| !it.is_finite() || *it < 0.);
        Span::ALL.into_iter().find_map(|span| {
            let ms = span.window_ms();
            let Some(window) = self.window(span) else {
                return Some(format!("no window of {ms} ms"));
            };
            let models = window.models.iter().map(|model| model.tokens_per_second);
            std::iter::once(window.tokens_per_second)
                .chain(models)
                .find_map(wrong)
                .map(|speed| format!("a speed of {speed} over {ms} ms"))
        })
    }
}

/// Why a computer gave no speeds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// Its Spending Tracker, or its link, doesn't know the read, so asking
    /// again before the connection is replaced can't help.
    pub not_offered: bool,
    /// The cause for the log.
    pub cause: String,
    /// The cause for the person, only where the computer asked is this one:
    /// a paired computer is only ever named as one that doesn't answer.
    pub words: Option<String>,
}

pub fn reply(body: &[u8]) -> Result<Reply, Failure> {
    let unreadable = |cause: String| Failure {
        not_offered: false,
        cause: format!("an answer this app can’t read: {cause}"),
        words: Some(format!(
            "{} sent figures this app can\u{2019}t read.",
            crate::module_names::ASTROCYTE
        )),
    };
    let reply: Reply = decode(body).map_err(|error| unreadable(error.to_string()))?;
    match reply.fault() {
        Some(fault) => Err(unreadable(fault)),
        None => Ok(reply),
    }
}

/// Asks the computer `conn` reaches.
pub async fn read(conn: &Conn) -> Result<Reply, Failure> {
    let here = matches!(conn, Conn::Here(_));
    let params = Value::Object(Map::new());
    match conn.call(Op::UsageSpeedRead, &params, call_options()).await {
        Ok(body) => reply(&body),
        Err(error) => Err(failure(&error, here)),
    }
}

/// The failure of a call that brought no reply. Only this computer's is put
/// in words: those words' own log keeps one failure for each module, which
/// several computers failing in different ways would write again and again.
pub fn failure(error: &CallError, here: bool) -> Failure {
    match error {
        CallError::Module(refusal) => Failure {
            not_offered: not_offered(&refusal.code),
            cause: format!("refused: {} ({})", refusal.code, refusal.message),
            words: here
                .then(|| read_refusal(MODULE, WHAT, &refusal.code, &refusal.message, true, None)),
        },
        _ => Failure {
            not_offered: ReadNotShared::from_call(error).is_some(),
            cause: error.to_string(),
            words: here.then(|| out_of_reach(MODULE, error)),
        },
    }
}

/// What is said while this computer has no connection to its services.
pub fn no_connection() -> String {
    out_of_reach(MODULE, &super::no_link())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The checksum of the list of the samples' checksums.
    const SUMS: &str = "31ebcb27563ca64d6ed69f0e34651b7e33494a167116f97794da412655e49df6";

    /// The Spending Tracker's sample of a busy hour, changed by `edit`.
    fn body(edit: impl FnOnce(&mut Value)) -> Vec<u8> {
        let mut sample: Value =
            serde_json::from_str(fixture!("usage-speed-v1/reply-busy-hour.json")).unwrap();
        edit(&mut sample["result"]);
        serde_json::to_vec(&sample).unwrap()
    }

    #[test]
    fn the_samples_are_the_producers_bytes() {
        use sha2::{Digest, Sha256};
        let manifest = fixture!("usage-speed-v1/SHA256SUMS");
        assert_eq!(hex::encode(Sha256::digest(manifest)), SUMS);
        let files = [
            (
                "reply-busy-hour.json",
                fixture!("usage-speed-v1/reply-busy-hour.json"),
            ),
            (
                "reply-quiet-minute.json",
                fixture!("usage-speed-v1/reply-quiet-minute.json"),
            ),
            (
                "reply-just-started.json",
                fixture!("usage-speed-v1/reply-just-started.json"),
            ),
            (
                "reply-not-live.json",
                fixture!("usage-speed-v1/reply-not-live.json"),
            ),
        ];
        assert_eq!(manifest.lines().count(), files.len());
        for (name, bytes) in files {
            let line = format!("{}  {name}", hex::encode(Sha256::digest(bytes)));
            assert!(manifest.lines().any(|held| held == line), "{name}");
            let read = reply(bytes.as_bytes()).unwrap_or_else(|why| panic!("{name}: {why:?}"));
            assert_eq!(read.live, name != "reply-not-live.json");
        }
    }

    #[test]
    fn windows_are_found_by_length_and_unknown_members_are_ignored() {
        let read = reply(&body(|reply| {
            reply["a_later_member"] = json!([1]);
            let windows = reply["windows"].as_array_mut().unwrap();
            windows.reverse();
            windows[0]["tokens_per_second"] = json!(3.);
            windows[2]["models"][0]["a_later_member"] = json!({});
            windows.insert(0, json!({"window_ms": 5, "covered_ms": 5}));
        }))
        .unwrap();
        let sample = reply(&body(|_| {})).unwrap();
        let speed = |reply: &Reply, span| reply.window(span).unwrap().tokens_per_second;
        assert_eq!(speed(&read, Span::Hour), Some(3.));
        assert!(speed(&read, Span::Minute).is_some());
        assert_eq!(speed(&read, Span::Minute), speed(&sample, Span::Minute));
    }

    #[test]
    fn a_reply_without_what_the_averages_need_is_unreadable() {
        let edits: [fn(&mut Value); 5] = [
            |reply| {
                reply.as_object_mut().unwrap().remove("live");
            },
            |reply| {
                reply["windows"].as_array_mut().unwrap().pop();
            },
            |reply| reply["windows"][1]["tokens_per_second"] = json!("fast"),
            |reply| reply["windows"][1]["tokens_per_second"] = json!(-1),
            |reply| reply["windows"][1]["models"][0]["tokens_per_second"] = json!(-1),
        ];
        for (at, edit) in edits.into_iter().enumerate() {
            let failure = reply(&body(edit)).expect_err(&format!("edit {at}"));
            assert!(!failure.not_offered && failure.words.is_some());
        }
    }

    /// Every member that may be absent is unknown then, and never zero.
    #[test]
    fn an_absent_number_is_read_as_unknown() {
        let read = reply(&body(|reply| {
            let window = reply["windows"][0].as_object_mut().unwrap();
            window.remove("tokens_per_second");
            let model = window["models"][0].as_object_mut().unwrap();
            for member in ["provider", "model", "tokens_per_second"] {
                model.remove(member);
            }
        }))
        .unwrap();
        let window = read.window(Span::Minute).unwrap();
        assert_eq!(window.tokens_per_second, None);
        let model = &window.models[0];
        assert_eq!((&model.provider, &model.model), (&None, &None));
        assert_eq!(model.tokens_per_second, None);
    }

    #[test]
    fn only_an_unknown_operation_waits_for_another_connection() {
        let refused = |code: &str| {
            let error = CallError::Module(subc_protocol::ErrorBody {
                code: code.into(),
                message: String::new(),
                detail: None,
            });
            failure(&error, false)
        };
        assert!(refused("unknown_op").not_offered);
        assert!(!refused("busy").not_offered);
        assert_eq!(refused("busy").words, None, "a paired computer's own cause");
        assert!(!failure(&super::super::no_link(), true).not_offered);
    }
}
