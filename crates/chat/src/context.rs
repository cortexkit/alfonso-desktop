//! What Magic Context says of each message of a chat: whether it is still in
//! the context the model is sent, which of its parts were stamped or
//! dropped, and what each part costs.
//!
//! The reads and watches that bring it are `alfonso-wire`'s, which passes
//! this module on under its own.

use std::sync::Once;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

mod part_marks;
pub use part_marks::{CallMark, CallName, DroppedReasoning, TokenCount, find_call};

/// The session a read is about, as Magic Context names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, Deserialize)]
pub struct SessionRef {
    pub harness: String,
    pub runner: String,
    pub session: String,
}

impl SessionRef {
    /// Chat Views looks up a harness within its runner. Several harnesses
    /// can share a runner, so the module name cannot stand in for it.
    pub fn chat_key(&self) -> crate::transcript::Key {
        (self.harness.clone(), self.session.clone())
    }

    pub fn registered(row: &Value) -> Option<Self> {
        let field = |key| {
            row.get(key)?
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
        };
        Some(Self {
            harness: field("harness")?,
            runner: field("runner")?,
            session: field("session")?,
        })
    }
}

/// The reply or notice inside a body from `mc-app-read`, which wraps each in
/// `{"result": …}` (`mc-app-read-samples-v6`), as other modules do. A bare
/// body, as Magic Context sent before it moved to llm-runner 0.8, is not
/// read.
pub fn result_of(body: &[u8]) -> Result<Vec<u8>, String> {
    #[derive(serde::Deserialize)]
    struct Wrapped {
        result: Value,
    }
    serde_json::from_slice::<Wrapped>(body)
        .and_then(|wrapped| serde_json::to_vec(&wrapped.result))
        .map_err(|error| {
            format!(
                "a {module} reply this app cannot read: {error}",
                module = crate::module_names::MAGIC_CONTEXT
            )
        })
}

/// What a message is in the context now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// In the context as written, apart from any dropped parts.
    Raw,
    /// Dropped from the context whole.
    Dropped,
    /// Replaced by a compartment's summary.
    Summarized,
    /// Outside what Magic Context manages; `outside_reason` says why.
    Outside,
    /// A state this app does not recognize.
    Other(String),
}

impl<'de> Deserialize<'de> for State {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "raw" => State::Raw,
            "dropped" => State::Dropped,
            "summarized" => State::Summarized,
            "outside" => State::Outside,
            other => State::Other(other.to_string()),
        })
    }
}

/// Where a part sits in its message. Harnesses address parts differently:
/// OpenCode by stored index, older Pi sessions by text position or by an
/// opaque content key, and runner-managed sessions by part key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartRef {
    Index(u64),
    TextOrdinal(u64),
    PartKey(String),
    /// Never parsed: it names a part this app cannot place.
    ContentKey(String),
    /// An address this app does not recognize.
    Other,
}

impl<'de> Deserialize<'de> for PartRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(d)?;
        let number = |key: &str| value.get(key).and_then(Value::as_u64);
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        Ok(if let Some(index) = number("part_index") {
            PartRef::Index(index)
        } else if let Some(ordinal) = number("text_ordinal") {
            PartRef::TextOrdinal(ordinal)
        } else if let Some(key) = text("part_key") {
            PartRef::PartKey(key)
        } else if let Some(key) = text("content_key") {
            PartRef::ContentKey(key)
        } else {
            PartRef::Other
        })
    }
}

/// A part's size, as far as it is known.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Size {
    pub bytes: Option<u64>,
    pub tokens: Option<u64>,
}

/// A part stamped for dropping, which leaves the context at the next drop.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Stamped {
    /// Such as "text", "tool" or "file".
    pub kind: String,
    pub part_ref: PartRef,
    pub size: Size,
    /// "queued" until the drop is decided.
    pub stage: String,
    pub stamped_at_ms: Option<i64>,
}

/// A part already dropped from the context.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Dropped {
    pub kind: String,
    pub part_ref: PartRef,
    pub size: Size,
    pub dropped_at_ms: Option<i64>,
}

/// Where a compartment's summary cuts through a message: the message is
/// summarized from its start `through` a part, `from` a part to its end, or
/// between the two.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Split {
    pub compartment_id: String,
    /// "end", "start" or "middle"; open, so a new side reaches the app.
    pub side: String,
    pub from: Option<PartRef>,
    pub through: Option<PartRef>,
}

/// What one message is in the context.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct MessageState {
    pub message_id: String,
    pub state: State,
    /// The compartment that summarizes it, when it is summarized.
    pub compartment_id: Option<String>,
    /// Why it is outside, such as `before_first_compartment`.
    pub outside_reason: Option<String>,
    pub split: Option<Split>,
    pub stamped_parts: Vec<Stamped>,
    pub dropped_parts: Vec<Dropped>,
    /// Every part of the message as the model sees it now, in stored order,
    /// with what it costs. None when Magic Context doesn't list them, as its
    /// builds before `mc-app-read-samples-v6` didn't.
    pub items: Option<Vec<Item>>,
}

/// One part of a message as the model sees it now.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Item {
    pub part_ref: PartRef,
    /// `text`, `reasoning`, `tool`, `file` or `opaque`; open, so a new kind
    /// reaches the app.
    pub kind: String,
    /// Who supplied user text. Older builds and non-user parts omit it.
    #[serde(default)]
    pub origin: Option<Origin>,
    /// The tool's name, on a tool part.
    pub tool: Option<String>,
    /// What the part costs in the model's view now, in the model's
    /// tokenizer: a tool part's result, or the placeholder once dropped.
    /// None when not known.
    pub tokens: Option<u64>,
    /// What the model wrote to make the call costs, on a tool part. None when
    /// Magic Context doesn't say. Its older builds don't.
    #[serde(default)]
    pub call_tokens: Option<u64>,
    /// Who counted them: `runner`, `counted` or `estimate`.
    pub source: String,
    /// `live`, `stamped` or `dropped`.
    pub state: String,
    /// The host stored this part but never sent it to the model: a tool call
    /// that never ran, or the words after it, in a reply that was cut. Such
    /// a part costs nothing. Magic Context sends the member only when it is
    /// true, and its builds before `mc-app-read-samples-v24` never send it,
    /// so absent means sent.
    #[serde(default)]
    pub not_sent: bool,
}

/// The source of user text, independent of how the transcript stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Person,
    Notice {
        sender: String,
    },
    /// Another agent's words carried with no notice mark, such as a lead
    /// agent's brief to its worker: never the person's, though in a user
    /// message. Its name is the registry name the runner knew when sending.
    Agent {
        agent_id: String,
        name: Option<String>,
    },
    /// An origin from a newer producer, kept without losing the message.
    Other(String),
}

impl<'de> Deserialize<'de> for Origin {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            kind: String,
            /// Only known notices require a string sender. Other origins may
            /// omit it or give it a shape this build does not know.
            sender: Option<Value>,
            /// Only an agent's words name their agent.
            agent_id: Option<String>,
            /// An agent's registry name, absent on words sent before the
            /// runner carried names.
            name: Option<String>,
        }
        let raw = Raw::deserialize(d)?;
        Ok(match raw.kind.as_str() {
            "person" => Self::Person,
            "notice" => Self::Notice {
                sender: raw
                    .sender
                    .and_then(|sender| sender.as_str().map(str::to_string))
                    .ok_or_else(|| {
                        serde::de::Error::custom("a notice origin without a string sender")
                    })?,
            },
            "agent" => Self::Agent {
                agent_id: raw.agent_id.ok_or_else(|| {
                    serde::de::Error::custom("an agent origin without its agent_id")
                })?,
                name: raw.name,
            },
            other => {
                static LOGGED: Once = Once::new();
                LOGGED.call_once(|| log_line!("context: an unknown user text origin: {other}"));
                Self::Other(other.to_string())
            }
        })
    }
}

/// A compartment's place in the history, by its first and last messages.
/// Either bound is absent when the service cannot name that message.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Span {
    pub compartment_id: String,
    pub ordinal: u64,
    pub first_message_id: Option<String>,
    pub last_message_id: Option<String>,
}

/// A `context.states` reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum States {
    /// Nothing changed since the version the request named.
    Unchanged { version: String },
    Ready {
        version: String,
        compartments: Vec<Span>,
        messages: Vec<MessageState>,
        /// Lines about rows this app could not read and skipped.
        unreadable: Vec<String>,
    },
}

#[derive(Deserialize)]
struct RawStates {
    state: String,
    version: String,
    #[serde(default)]
    compartments: Vec<Span>,
    #[serde(default)]
    messages: Vec<Value>,
}

/// The states in a `context.states` reply.
pub fn states(body: &[u8]) -> Result<States, String> {
    let raw: RawStates = serde_json::from_slice(body)
        .map_err(|error| format!("states this app cannot read: {error}"))?;
    match raw.state.as_str() {
        "unchanged" => Ok(States::Unchanged {
            version: raw.version,
        }),
        "ready" => {
            let mut messages = Vec::new();
            let mut unreadable = Vec::new();
            for row in raw.messages {
                match serde_json::from_value::<MessageState>(row.clone()) {
                    Ok(message) => messages.push(message),
                    Err(error) => {
                        let id = row.get("message_id").and_then(Value::as_str).unwrap_or("?");
                        unreadable.push(format!("{id}: {error}"));
                    }
                }
            }
            Ok(States::Ready {
                version: raw.version,
                compartments: raw.compartments,
                messages,
                unreadable,
            })
        }
        other => Err(format!("states in a state this app does not know: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sample's reply body, as the service served it.
    fn served(sample: &str) -> Vec<u8> {
        let value: Value = serde_json::from_str(sample).unwrap();
        serde_json::to_vec(&value["response"]).unwrap()
    }

    #[test]
    fn states_read_every_state_and_both_part_lists() {
        let States::Ready {
            compartments,
            messages,
            unreadable,
            ..
        } = states(&served(fixture!(
            "mc-app-read/context.states/matrix-standalone.json"
        )))
        .unwrap()
        else {
            panic!("ready")
        };
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            compartments[0].last_message_id.as_deref(),
            Some("summarized")
        );
        let by_id = |id: &str| messages.iter().find(|m| m.message_id == id).unwrap();
        assert_eq!(by_id("raw").state, State::Raw);
        assert_eq!(
            (
                by_id("summarized").state.clone(),
                by_id("summarized").compartment_id.as_deref()
            ),
            (State::Summarized, Some("1"))
        );
        assert_eq!(
            (
                by_id("before").state.clone(),
                by_id("before").outside_reason.as_deref()
            ),
            (State::Outside, Some("before_first_compartment"))
        );
        let stamp = &by_id("stamp").stamped_parts[0];
        assert_eq!(
            (
                stamp.part_ref.clone(),
                stamp.size.tokens,
                stamp.stage.as_str()
            ),
            (PartRef::Index(2), Some(16), "queued")
        );
        let partial = &by_id("partial").dropped_parts[0];
        assert_eq!(
            (partial.part_ref.clone(), partial.size.tokens),
            (PartRef::Index(4), None)
        );
    }

    #[test]
    fn every_part_address_and_split_side_is_read() {
        let States::Ready { messages, .. } = states(&served(fixture!(
            "mc-app-read/context.states/part-refs-pi.json"
        )))
        .unwrap() else {
            panic!("ready")
        };
        let refs: Vec<_> = messages
            .iter()
            .flat_map(|m| m.dropped_parts.iter().map(|d| d.part_ref.clone()))
            .collect();
        assert!(refs.iter().any(|r| matches!(r, PartRef::TextOrdinal(_))));
        assert!(refs.iter().any(|r| matches!(r, PartRef::ContentKey(_))));
        assert!(refs.iter().any(|r| matches!(r, PartRef::Index(_))));

        let States::Ready { messages, .. } = states(&served(fixture!(
            "mc-app-read/context.states/part-refs-mode3.json"
        )))
        .unwrap() else {
            panic!("ready")
        };
        assert!(messages.iter().any(|m| {
            m.stamped_parts
                .iter()
                .any(|s| s.part_ref == PartRef::PartKey("prt_3a".into()))
        }));

        let States::Ready {
            messages,
            compartments,
            ..
        } = states(&served(fixture!(
            "mc-app-read/context.states/split-sides.json"
        )))
        .unwrap()
        else {
            panic!("ready")
        };
        // A span may leave a bound unnamed.
        assert_eq!(compartments[0].first_message_id, None);
        let sides: Vec<_> = messages
            .iter()
            .filter_map(|m| m.split.as_ref().map(|s| s.side.as_str()))
            .collect();
        assert_eq!(sides, ["end", "start", "middle"]);
        let middle = messages
            .iter()
            .find_map(|m| m.split.clone().filter(|s| s.side == "middle"))
            .unwrap();
        assert_eq!(
            (middle.from, middle.through),
            (Some(PartRef::Index(2)), Some(PartRef::Index(3)))
        );
    }

    #[test]
    fn an_unchanged_reply_has_no_rows_and_one_bad_row_does_not_lose_the_others() {
        let unchanged = states(&served(fixture!(
            "mc-app-read/context.states/unchanged.json"
        )))
        .unwrap();
        assert!(matches!(unchanged, States::Unchanged { .. }));

        let mut sample: Value = serde_json::from_str(fixture!(
            "mc-app-read/context.states/matrix-standalone.json"
        ))
        .unwrap();
        let total = sample["response"]["messages"].as_array().unwrap().len();
        sample["response"]["messages"][0]["state"] = Value::from(7);
        let States::Ready {
            messages,
            unreadable,
            ..
        } = states(&serde_json::to_vec(&sample["response"]).unwrap()).unwrap()
        else {
            panic!("ready")
        };
        assert_eq!((messages.len(), unreadable.len()), (total - 1, 1));
    }

    /// From `mc-app-read-samples-v23` on, a `context.states` reply no longer
    /// carries `session_kind`. The reader never took that member: both of the
    /// set's states samples, the local one and the one a paired computer
    /// serves, read whole.
    #[test]
    fn states_read_without_the_session_kind_member() {
        for raw in [
            fixture!("mc-app-read-samples-v26/states.json"),
            fixture!("mc-app-read-samples-v26/fed-app-context-states.json"),
        ] {
            let sample: Value = serde_json::from_str(raw).unwrap();
            assert!(
                sample["response"]["result"].get("session_kind").is_none(),
                "the sample still carries the member"
            );
            let body = result_of(&serde_json::to_vec(&sample["response"]).unwrap()).unwrap();
            let States::Ready {
                messages,
                unreadable,
                ..
            } = states(&body).unwrap()
            else {
                panic!("ready states");
            };
            assert!(unreadable.is_empty(), "{unreadable:?}");
            let sent = sample["response"]["result"]["messages"]
                .as_array()
                .unwrap()
                .len();
            assert!(sent > 0, "the sample holds messages");
            assert_eq!(messages.len(), sent);
        }
    }

    /// `mc-app-read-samples-v24` adds the mark of a part the host stored
    /// but the model never received. The tagged states sample reads whole,
    /// with the mark on the call that never ran and on the words after it,
    /// and on nothing in the reply that completed.
    #[test]
    fn the_tagged_states_sample_marks_the_parts_the_model_never_received() {
        let sample: Value =
            serde_json::from_str(fixture!("mc-app-read-samples-v26/states-not-sent.json")).unwrap();
        let body = result_of(&serde_json::to_vec(&sample["response"]).unwrap()).unwrap();
        let States::Ready {
            messages,
            unreadable,
            ..
        } = states(&body).unwrap()
        else {
            panic!("ready states");
        };
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let marks = |id: &str| -> Vec<(String, bool, Option<u64>)> {
            messages
                .iter()
                .find(|m| m.message_id == id)
                .and_then(|m| m.items.clone())
                .unwrap_or_else(|| panic!("no items for {id}"))
                .into_iter()
                .map(|item| (item.kind, item.not_sent, item.tokens))
                .collect()
        };
        assert_eq!(marks("completed-reply"), [("text".into(), false, Some(6))]);
        assert_eq!(
            marks("cut-reply"),
            [
                ("tool".into(), true, Some(0)),
                ("text".into(), true, Some(0))
            ]
        );
    }

    #[test]
    fn state_items_keep_user_text_origins() {
        let mut sample: Value =
            serde_json::from_str(fixture!("mc-app-read-samples-v18/states.json")).unwrap();
        let read = |sample: &Value| {
            let body = result_of(&serde_json::to_vec(&sample["response"]).unwrap()).unwrap();
            let States::Ready {
                messages,
                unreadable,
                ..
            } = states(&body).unwrap()
            else {
                panic!("ready states");
            };
            assert!(unreadable.is_empty(), "{unreadable:?}");
            messages
        };
        let messages = read(&sample);
        let item = |id: &str| {
            let message = messages.iter().find(|m| m.message_id == id).unwrap();
            message
                .items
                .as_ref()
                .unwrap()
                .iter()
                .find(|item| item.part_ref == PartRef::PartKey("p".into()))
                .unwrap()
        };
        assert_eq!(item("m1").origin, Some(Origin::Person));
        assert_eq!(
            item("m3").origin,
            Some(Origin::Notice {
                sender: "prefrontal".into()
            })
        );
        assert_eq!(item("m2").origin, None, "non-user parts have no origin");
        // Another agent's words, with no notice mark: a lead agent's brief.
        assert_eq!(
            item("m4").origin,
            Some(Origin::Agent {
                agent_id: "agent_brief".into(),
                name: Some("BROCA".into())
            })
        );
        // A notice relaying an agent's post stays a notice from its module.
        assert_eq!(
            item("m5").origin,
            Some(Origin::Notice {
                sender: "prefrontal".into()
            })
        );

        sample["response"]["result"]["messages"][0]["items"][0]["origin"] =
            serde_json::json!({ "kind": "future_origin", "sender": { "module": "future" } });
        let messages = read(&sample);
        assert_eq!(messages.len(), 6, "an unknown origin must not hide a row");
        assert_eq!(
            messages[0].items.as_ref().unwrap()[0].origin,
            Some(Origin::Other("future_origin".into()))
        );
        sample["response"]["result"]["messages"][0]["items"][0]
            .as_object_mut()
            .unwrap()
            .remove("origin");
        assert_eq!(
            read(&sample)[0].items.as_ref().unwrap()[0].origin,
            None,
            "older builds omit origin even on user text"
        );
    }
}
