//! Immutable records of what Prefrontal sent in a wake, read before its chat
//! row becomes visible. Missing records are answers too: a plain row
//! never swaps.

use std::{collections::HashMap, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{notices::NoticeRecord, transcript::Key};

pub const BATCH: usize = 100;
pub const DEADLINE: Duration = Duration::from_secs(5);
pub const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Party {
    pub agent_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct WakeRecord {
    pub items: Vec<WakeItem>,
    #[serde(rename = "omittedItems", skip_serializing_if = "Option::is_none")]
    pub omitted_items: Option<u64>,
    /// The module's own notice this wake delivers, when it delivers one.
    /// Absent on a wake written before pointers existed and on one that
    /// delivers no module's notice, so absence is not an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice_record: Option<Box<NoticePointer>>,
}

/// Which notice a wake delivers: the module that wrote it and that module's
/// id for it. Occipital uses the id to find the notice's card; the apps use
/// the writer to accept that card on the wake's row.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct NoticePointer {
    /// The module that wrote the notice, as it names itself: `aft`.
    pub writer: String,
    /// The writer's id for the notice. Kept as sent and never compared here.
    pub id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct WakeItem {
    #[serde(flatten)]
    pub refs: WakeRefs,
    pub from: Option<Party>,
    pub to: Option<Party>,
    pub at: i64,
    pub excerpt: String,
}

/// Known kinds have typed references. An unfamiliar kind retains its spelling
/// and references, so a newer producer cannot hide the other items in a wake.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WakeRefs {
    PeerMessage {
        id: String,
    },
    RoomPost {
        room: String,
        first_seq: u64,
        last_seq: u64,
    },
    WorkerQuestion {
        ask: String,
        task: String,
    },
    WorkResult {
        task: String,
        run: Option<String>,
        item: Option<String>,
    },
    SidekickAnswer {
        id: String,
    },
    ApprovalCard {
        id: String,
    },
    Notice {
        family: String,
        title: String,
    },
    /// The person's answer to an ask, or the default that applied when
    /// nobody answered (`phone-reader-wake-ask-answer-v1`).
    AskAnswer {
        ask: String,
        /// The question, or a form's title.
        question: String,
        answer: Answer,
        /// The person answered (`true`), or the ask's default applied.
        by_person: bool,
        /// A form's follow-up round, 2 or more.
        round: Option<u64>,
    },
    Unknown {
        kind: String,
        refs: Value,
    },
}

/// What an ask was answered with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The chosen option's label.
    Option(String),
    /// The person's own words.
    Text(String),
    /// How many of a form's questions were answered.
    Form { answered: u64, total: u64 },
}

/// An `ask_answer` item's references, read strictly: an answer of no known
/// shape, an ask id that isn't one, an empty question or an unknown `by`
/// makes the item unreadable, and it is kept as an unfamiliar kind, which
/// draws prefrontal's own excerpt rather than a wrong answer.
fn ask_answer(refs: &Value) -> Result<WakeRefs, String> {
    let text = |key: &str| refs.get(key).and_then(Value::as_str);
    let ask = text("ask")
        .filter(|ask| ask.starts_with("ask_"))
        .ok_or("an ask answer with no ask id")?;
    let question = text("question")
        .filter(|question| !question.trim().is_empty())
        .ok_or("an ask answer with no question")?;
    let by_person = match text("by") {
        Some("person") => true,
        Some("default") => false,
        _ => return Err("an ask answer by no one this app knows".into()),
    };
    let answer = match refs.get("answer").and_then(Value::as_object) {
        Some(answer) if answer.len() == 1 => {
            let (key, value) = answer.iter().next().expect("one member");
            match (key.as_str(), value) {
                ("option", Value::String(label)) => Answer::Option(label.clone()),
                ("text", Value::String(words)) => Answer::Text(words.clone()),
                ("form", form) => match (
                    form.get("answered").and_then(Value::as_u64),
                    form.get("total").and_then(Value::as_u64),
                ) {
                    (Some(answered), Some(total)) if answered <= total => {
                        Answer::Form { answered, total }
                    }
                    _ => return Err("an ask answer with an unreadable form count".into()),
                },
                _ => return Err("an ask answer of no known shape".into()),
            }
        }
        _ => return Err("an ask answer of no known shape".into()),
    };
    let round = match refs.get("round") {
        None | Some(Value::Null) => None,
        Some(round) => Some(
            round
                .as_u64()
                .filter(|round| *round >= 2)
                .ok_or("an ask answer with an unreadable round")?,
        ),
    };
    Ok(WakeRefs::AskAnswer {
        ask: ask.into(),
        question: question.into(),
        answer,
        by_person,
        round,
    })
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", content = "refs", rename_all = "snake_case")]
enum KnownRefs {
    PeerMessage {
        id: String,
    },
    RoomPost {
        room: String,
        first_seq: u64,
        last_seq: u64,
    },
    WorkerQuestion {
        ask: String,
        task: String,
    },
    WorkResult {
        task: String,
        run: Option<String>,
        item: Option<String>,
    },
    SidekickAnswer {
        id: String,
    },
    ApprovalCard {
        id: String,
    },
    Notice {
        family: String,
        title: String,
    },
}

impl<'de> Deserialize<'de> for WakeRefs {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            kind: String,
            refs: Value,
        }
        let raw = Raw::deserialize(d)?;
        if raw.kind == "ask_answer" {
            return Ok(ask_answer(&raw.refs).unwrap_or(Self::Unknown {
                kind: raw.kind,
                refs: raw.refs,
            }));
        }
        if !matches!(
            raw.kind.as_str(),
            "peer_message"
                | "room_post"
                | "worker_question"
                | "work_result"
                | "sidekick_answer"
                | "approval_card"
                | "notice"
        ) {
            return Ok(Self::Unknown {
                kind: raw.kind,
                refs: raw.refs,
            });
        }
        let known: KnownRefs = serde_json::from_value(json!({"kind": raw.kind, "refs": raw.refs}))
            .map_err(serde::de::Error::custom)?;
        Ok(match known {
            KnownRefs::PeerMessage { id } => Self::PeerMessage { id },
            KnownRefs::RoomPost {
                room,
                first_seq,
                last_seq,
            } => Self::RoomPost {
                room,
                first_seq,
                last_seq,
            },
            KnownRefs::WorkerQuestion { ask, task } => Self::WorkerQuestion { ask, task },
            KnownRefs::WorkResult { task, run, item } => Self::WorkResult { task, run, item },
            KnownRefs::SidekickAnswer { id } => Self::SidekickAnswer { id },
            KnownRefs::ApprovalCard { id } => Self::ApprovalCard { id },
            KnownRefs::Notice { family, title } => Self::Notice { family, title },
        })
    }
}

impl Serialize for WakeRefs {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::PeerMessage { id } => KnownRefs::PeerMessage { id: id.clone() }.serialize(s),
            Self::RoomPost {
                room,
                first_seq,
                last_seq,
            } => KnownRefs::RoomPost {
                room: room.clone(),
                first_seq: *first_seq,
                last_seq: *last_seq,
            }
            .serialize(s),
            Self::WorkerQuestion { ask, task } => KnownRefs::WorkerQuestion {
                ask: ask.clone(),
                task: task.clone(),
            }
            .serialize(s),
            Self::WorkResult { task, run, item } => KnownRefs::WorkResult {
                task: task.clone(),
                run: run.clone(),
                item: item.clone(),
            }
            .serialize(s),
            Self::SidekickAnswer { id } => {
                KnownRefs::SidekickAnswer { id: id.clone() }.serialize(s)
            }
            Self::ApprovalCard { id } => KnownRefs::ApprovalCard { id: id.clone() }.serialize(s),
            Self::Notice { family, title } => KnownRefs::Notice {
                family: family.clone(),
                title: title.clone(),
            }
            .serialize(s),
            Self::AskAnswer {
                ask,
                question,
                answer,
                by_person,
                round,
            } => {
                let answer = match answer {
                    Answer::Option(label) => json!({"option": label}),
                    Answer::Text(words) => json!({"text": words}),
                    Answer::Form { answered, total } => {
                        json!({"form": {"answered": answered, "total": total}})
                    }
                };
                let mut refs = json!({
                    "ask": ask,
                    "question": question,
                    "answer": answer,
                    "by": if *by_person { "person" } else { "default" },
                });
                if let Some(round) = round {
                    refs["round"] = json!(round);
                }
                json!({"kind": "ask_answer", "refs": refs}).serialize(s)
            }
            Self::Unknown { kind, refs } => json!({"kind": kind, "refs": refs}).serialize(s),
        }
    }
}

pub fn params(key: &Key, message_ids: &[String], accept_notice_records: bool) -> Value {
    let mut params = json!({"harness": key.0, "messageIds": message_ids, "session": key.1});
    super::notices::opt_in(&mut params, accept_notice_records);
    params
}

#[derive(Debug, Default)]
pub struct Records {
    pub messages: HashMap<String, WakeRecord>,
    /// `None` means the reader did not answer for notice records. An empty
    /// map is an answer: none of the requested messages has a record.
    pub notices: Option<HashMap<String, NoticeRecord>>,
}

/// Decodes just the wake records for callers that don't draw notice cards.
pub fn decode(body: &[u8]) -> Result<HashMap<String, WakeRecord>, String> {
    Ok(decode_records(body)?.messages)
}

/// The wake records in a reply, by message. Each record is read on its own:
/// one this app can't read is left out and logged, so its message keeps its
/// plain row while the others draw their records.
pub fn decode_records(body: &[u8]) -> Result<Records, String> {
    #[derive(Deserialize)]
    struct Raw {
        messages: HashMap<String, Value>,
        notices: Option<HashMap<String, Value>>,
    }
    let records: Raw = super::decode(body).map_err(|error| error.to_string())?;
    Ok(Records {
        messages: decode_each("wake", records.messages),
        notices: records
            .notices
            .map(|notices| decode_each("notice", notices)),
    })
}

fn decode_each<T: serde::de::DeserializeOwned>(
    kind: &str,
    records: HashMap<String, Value>,
) -> HashMap<String, T> {
    records
        .into_iter()
        .filter_map(|(message, record)| match serde_json::from_value(record) {
            Ok(record) => Some((message, record)),
            Err(error) => {
                crate::log_line!("{kind} record of {message} left out: {error}");
                None
            }
        })
        .collect()
}

#[derive(Debug)]
pub enum ReadError {
    NotServed(String),
    Failed(String),
}

pub fn not_served(code: &str) -> bool {
    // These codes say the operation is absent or this app may not use it,
    // rather than reporting a temporary outage. Modules and the daemon use
    // different spellings for a denied request.
    matches!(
        code,
        "unknown_method"
            | "method_not_found"
            | "not_admitted"
            | "forbidden"
            | "not_permitted"
            | "op_not_permitted"
            | "capability_forbidden"
    )
}

/// A recorded wake reply, for the tests of whoever reads or shows one.
#[cfg(any(test, feature = "test-support"))]
pub fn sample(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../fixtures/phone-reader-wake-records-v1/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_records_decode_the_pinned_reply() {
        let records = decode(&sample("02-wake-records.json")).unwrap();
        assert_eq!(records.len(), 3);
        assert!(!records.contains_key("msg_4"));
        assert!(!records.contains_key("msg_5"));
        let items = &records["msg_1"].items;
        assert_eq!(items.len(), 7);
        assert_eq!(
            items[0].refs,
            WakeRefs::PeerMessage {
                id: "pm_0123456789abcdef".into()
            }
        );
        assert_eq!(
            items[1].refs,
            WakeRefs::RoomPost {
                room: "rm_example".into(),
                first_seq: 40,
                last_seq: 44
            }
        );
        assert_eq!(
            items[2].refs,
            WakeRefs::WorkerQuestion {
                ask: "ask_example".into(),
                task: "bg_example".into()
            }
        );
        assert_eq!(
            items[3].refs,
            WakeRefs::WorkResult {
                task: "bg_example".into(),
                run: Some("run_example".into()),
                item: Some("wi_example".into())
            }
        );
        assert_eq!(
            items[4].refs,
            WakeRefs::SidekickAnswer {
                id: "sk_example".into()
            }
        );
        assert_eq!(
            items[5].refs,
            WakeRefs::ApprovalCard {
                id: "acc_example".into()
            }
        );
        assert_eq!(
            items[6].refs,
            WakeRefs::Notice {
                family: "consult_result".into(),
                title: "Design review finished".into()
            }
        );
        assert_eq!(items[0].at, 1793599990000);
        assert_eq!(
            items[0].from.as_ref().unwrap().agent_id,
            "agent_7b6a5f4e3d2c1b0a"
        );
        assert_eq!(
            items[0].to.as_ref().unwrap().display_name.as_deref(),
            Some("Example head")
        );
        assert_eq!(records["msg_3"].omitted_items, Some(38));
        assert_eq!(records["msg_6"].items.len(), 1);
        assert_eq!(
            records["msg_6"].items[0].refs,
            WakeRefs::SidekickAnswer {
                id: "sk_moved".into()
            }
        );
        let encoded = serde_json::to_vec(&json!({"result":{"messages": records}})).unwrap();
        assert_eq!(decode(&encoded).unwrap(), records);
    }

    /// The person's answers to asks (`phone-reader-wake-ask-answer-v1`):
    /// a default that applied, the person's own words, a form, and a form's
    /// second round. One that can't be read is kept as an unfamiliar kind,
    /// beside the answers that can.
    #[test]
    fn ask_answers_read_and_an_unreadable_one_stays_beside_them() {
        let body = std::fs::read(format!(
            "{}/../../fixtures/phone-reader-wake-ask-answer-v1/02-wake-records.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let records = decode(&body).unwrap();
        let refs: Vec<_> = records["msg_1"].items.iter().map(|i| &i.refs).collect();
        assert_eq!(
            refs,
            [
                &WakeRefs::AskAnswer {
                    ask: "ask_review".into(),
                    question: "Should the optional review run?".into(),
                    answer: Answer::Option("Skip the optional review".into()),
                    by_person: false,
                    round: None,
                },
                &WakeRefs::AskAnswer {
                    ask: "ask_heading".into(),
                    question: "What heading should the report use?".into(),
                    answer: Answer::Text("June highlights".into()),
                    by_person: true,
                    round: None,
                },
                &WakeRefs::AskAnswer {
                    ask: "ask_preferences".into(),
                    question: "Report preferences".into(),
                    answer: Answer::Form {
                        answered: 1,
                        total: 2
                    },
                    by_person: true,
                    round: None,
                },
                &WakeRefs::AskAnswer {
                    ask: "ask_preferences".into(),
                    question: "Report preferences".into(),
                    answer: Answer::Form {
                        answered: 2,
                        total: 2
                    },
                    by_person: true,
                    round: Some(2),
                },
            ]
        );
        // What the app saves reads back the same.
        let encoded = serde_json::to_vec(&json!({"result":{"messages": records}})).unwrap();
        assert_eq!(decode(&encoded).unwrap(), records);
        let value: Value = serde_json::from_slice(&body).unwrap();
        for (key, bad) in [
            ("by", json!("robot")),
            ("ask", json!("review")),
            ("question", json!(" ")),
            ("answer", json!({"option": "A", "text": "B"})),
        ] {
            let mut broken = value.clone();
            broken["result"]["messages"]["msg_1"]["items"][1]["refs"][key] = bad;
            let read = decode(&serde_json::to_vec(&broken).unwrap()).unwrap();
            let items = &read["msg_1"].items;
            assert!(
                matches!(&items[1].refs, WakeRefs::Unknown { kind, .. } if kind == "ask_answer"),
                "{key}: an unreadable answer drew as one"
            );
            assert!(
                matches!(items[2].refs, WakeRefs::AskAnswer { .. }),
                "{key}: its neighbour was lost"
            );
        }
    }

    /// One wake record this app can't read is left out, so its message
    /// keeps its plain row, and the reply's other records still draw.
    #[test]
    fn an_unreadable_wake_record_leaves_only_itself_out() {
        let mut value: Value = serde_json::from_slice(&sample("02-wake-records.json")).unwrap();
        value["result"]["messages"]["msg_3"]["items"] = json!("not a list");
        let records = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(!records.contains_key("msg_3"));
        assert_eq!(records["msg_1"].items.len(), 7);
    }

    #[test]
    fn wake_unknown_kind_keeps_raw_refs_and_siblings() {
        let mut value: Value = serde_json::from_slice(&sample("02-wake-records.json")).unwrap();
        value["result"]["messages"]["msg_1"]["items"][0]["kind"] = json!("future_kind");
        let records = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(records["msg_1"].items.len(), 7);
        assert_eq!(
            records["msg_1"].items[0].refs,
            WakeRefs::Unknown {
                kind: "future_kind".into(),
                refs: json!({"id":"pm_0123456789abcdef"})
            }
        );
        assert!(matches!(
            records["msg_1"].items[1].refs,
            WakeRefs::RoomPost { .. }
        ));
        assert_eq!(records.len(), 3);
        assert_eq!(
            decode(&serde_json::to_vec(&json!({"result":{"messages":records}})).unwrap()).unwrap(),
            records
        );
    }

    #[test]
    fn wake_riding_notice_keeps_its_record() {
        let calls = super::super::notices::decode(&sample("03-notices-riding-wake.json")).unwrap();
        let record = calls["ck_one"][0].wake.as_ref().unwrap();
        assert_eq!(record.items.len(), 1);
        assert_eq!(
            record.items[0].refs,
            WakeRefs::WorkResult {
                task: "bg_example".into(),
                run: None,
                item: None
            }
        );
    }
}
