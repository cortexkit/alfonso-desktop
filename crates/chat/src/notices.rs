//! The notices that rode a chat's tool calls. A notice is a module's message
//! to the agent, such as a Magic Context reminder or Prefrontal's status line.
//! A runner can deliver one with the next tool result instead of as a message
//! of its own; it then makes no transcript entry, and usually lands after its
//! call's page was read. So the app reads notices beside the page, never on
//! it: `session.notices {harness, session, callKeys}` for the calls it holds,
//! and `session.notices_watch {harness, session}` to learn when one arrives.
//! Occipital serves both, for the chats a runner hosts; the samples are
//! Occipital's `phone-reader-notices-v1`.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use super::transcript::{Key, Message, Part};

/// The most calls one read asks about.
pub const BATCH: usize = 100;

const MAX_NOTICE_DATA: usize = 16 * 1024;

/// The attested sender, qualified view pin, and input for a module's notice.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct NoticeRecord {
    pub sender: String,
    pub view: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(deserialize_with = "notice_data")]
    pub data: Value,
}

impl NoticeRecord {
    /// Occipital qualifies each pin with its writer. A different writer's
    /// template must not receive this record's data.
    pub fn pin(&self) -> Option<&str> {
        (view_writer(&self.view)? == self.sender).then_some(&self.view)
    }
}

pub fn view_writer(pin: &str) -> Option<&str> {
    pin.strip_prefix("nv1:")?
        .split_once(':')
        .map(|(writer, _)| writer)
}

fn notice_data<'de, D: Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
    use serde::de::Error as _;
    let data = Value::deserialize(d)?;
    let canonical = occipital_registry::canon::canonicalize(
        &serde_json::to_vec(&data).map_err(D::Error::custom)?,
    )
    .map_err(D::Error::custom)?;
    if !data.is_object() || canonical.len() > MAX_NOTICE_DATA {
        return Err(D::Error::custom(
            "notice data must be an object of at most 16 KiB",
        ));
    }
    Ok(data)
}

fn riding_record<'de, D: Deserializer<'de>>(d: D) -> Result<Option<NoticeRecord>, D::Error> {
    Ok(
        Option::<Value>::deserialize(d)?.and_then(|record| match serde_json::from_value(record) {
            Ok(record) => Some(record),
            Err(error) => {
                crate::log_line!("riding notice record left out: {error}");
                None
            }
        }),
    )
}

/// A module's message to the agent, recorded on the tool call it follows.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Notice {
    /// What Prefrontal sent when this notice rode a tool result, when recorded.
    pub wake: Option<super::wake::WakeRecord>,
    #[serde(rename = "noticeRecord", default, deserialize_with = "riding_record")]
    pub notice_record: Option<NoticeRecord>,
    /// The sending module's id, as the daemon attested it.
    pub sender: String,
    pub text: String,
    /// How the runner delivered it, such as `tool_result`; none when the
    /// reader doesn't say.
    #[serde(rename = "deliveredAs")]
    pub delivered_as: Option<String>,
    /// The agent whose words it carries, as a peer's message that rode a
    /// call; none for the module's own notice.
    #[serde(rename = "speaksFor")]
    pub speaks_for: Option<super::transcript::SpeaksFor>,
}

impl Notice {
    /// Only the runner's known turn-scoped system form draws beside the
    /// call. Missing and unfamiliar forms keep the tool-result presentation.
    pub fn is_turn_note(&self) -> bool {
        self.delivered_as.as_deref() == Some("turn_system_cleared")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Location<'a> {
    Message(&'a str),
    Riding { call: &'a str, index: usize },
}

/// Whether the row at `location`, sent by `sender`, may show `record` as
/// its card. A row shows its own sender's card. It shows another module's
/// card only when its own wake record points to that module as the notice's
/// writer: Prefrontal delivers a module's notice as a wake, and the module's
/// card says more than the wake does. Occipital resolves the pointer's id
/// and serves the card without it, so the writer is all there is to check.
///
/// The card stands in for the whole wake where it is drawn. So a wake that
/// carries more than the one notice keeps no other module's card: its other
/// items would go unshown.
pub fn card_belongs_to_row(
    location: Location<'_>,
    sender: &str,
    wake: Option<&super::wake::WakeRecord>,
    record: &NoticeRecord,
) -> bool {
    if record.sender == sender {
        return true;
    }
    let pointed = wake.and_then(|wake| Some((wake, wake.notice_record.as_ref()?)));
    let writer = pointed.map(|(_, pointer)| pointer.writer.as_str());
    let only_notice =
        pointed.is_some_and(|(wake, _)| wake.items.len() <= 1 && wake.omitted_items.is_none());
    if writer == Some(record.sender.as_str()) && only_notice {
        return true;
    }
    crate::log_line!(
        "notice record for {location:?} left out: row sender {sender:?}, pointed writer {writer:?}, card sender {:?}, the wake holds only that notice: {only_notice}",
        record.sender
    );
    false
}

/// Marks superseded notices in one chat. Messages are oldest first, and the
/// notices on each tool result are in delivery order. Walk backward so the
/// last notice stays where it arrived rather than taking the first one's place.
pub fn hidden<'a>(
    messages: impl DoubleEndedIterator<Item = &'a Message>,
    records: &'a HashMap<String, Option<NoticeRecord>>,
    riding: &'a HashMap<String, Vec<Notice>>,
) -> HashSet<Location<'a>> {
    let mut seen = HashSet::new();
    let mut hidden = HashSet::new();
    let mut mark = |location, record: Option<&'a NoticeRecord>| {
        if let Some(record) = record
            && let Some(key) = record.key.as_deref()
            && !seen.insert((record.sender.as_str(), key))
        {
            hidden.insert(location);
        }
    };
    // Simple history and full history may contain the same message after
    // paging back in both. Count that notice only once.
    let mut visited = HashSet::new();
    let mut visited_calls = HashSet::new();
    for message in messages.rev() {
        if !visited.insert(message.message_id.as_str()) {
            continue;
        }
        for part in message.parts.iter().rev() {
            if let Part::Tool {
                call_key: Some(call),
                ..
            } = part
                && visited_calls.insert(call.as_str())
                && let Some(notices) = riding.get(call)
            {
                for (index, notice) in notices.iter().enumerate().rev() {
                    mark(
                        Location::Riding { call, index },
                        notice.notice_record.as_ref(),
                    );
                }
            }
        }
        // Only a notice folds under a later one with its key. A voice call's
        // hand-off has a record too, and each one always shows.
        if message.marks.notice.is_some() {
            mark(
                Location::Message(&message.message_id),
                records.get(&message.message_id).and_then(Option::as_ref),
            );
        }
    }
    hidden
}

#[derive(Deserialize)]
struct Calls {
    calls: HashMap<String, Vec<Notice>>,
}

#[derive(Deserialize)]
struct Hint {
    #[serde(rename = "callKeys")]
    call_keys: Vec<String>,
}

/// The request for the notices of `call_keys` in chat `key`.
pub fn params(key: &Key, call_keys: &[String], accept_notice_records: bool) -> Value {
    let mut params = json!({ "harness": key.0, "session": key.1, "callKeys": call_keys });
    opt_in(&mut params, accept_notice_records);
    params
}

pub fn opt_in(params: &mut Value, accept_notice_records: bool) {
    if accept_notice_records {
        params["acceptNoticeRecords"] = Value::Bool(true);
    }
}

/// The request that opens chat `key`'s notices watch.
pub fn watch_params(key: &Key) -> Value {
    json!({ "harness": key.0, "session": key.1 })
}

/// A notices reply's body, `{"result": {calls: {<call key>: [notice]}}}`,
/// in delivery order per call. A call no notice rode is left out.
pub fn decode(body: &[u8]) -> Result<HashMap<String, Vec<Notice>>, String> {
    let mut calls: Calls = super::decode(body).map_err(|error| error.to_string())?;
    for (call, notices) in &mut calls.calls {
        for (index, notice) in notices.iter_mut().enumerate() {
            notice.notice_record = notice.notice_record.take().filter(|record| {
                card_belongs_to_row(
                    Location::Riding { call, index },
                    &notice.sender,
                    notice.wake.as_ref(),
                    record,
                )
            });
        }
    }
    Ok(calls.calls)
}

/// A notice of the watch, `{callKeys: [...]}`, bare: the calls a new notice
/// rode. The watch's first notice names none and says it listens, so a read
/// after it misses nothing.
pub fn hint(body: &[u8]) -> Result<Vec<String>, String> {
    serde_json::from_slice::<Hint>(body)
        .map(|hint| hint.call_keys)
        .map_err(|error| format!("a notices watch notice this app cannot read: {error}"))
}

/// A notice's words as the person reads them: without the tag a module
/// wraps its message in for the agent, such as Magic Context's
/// `<system-reminder>`, when that tag wraps the whole of it. Anything else is
/// left as sent.
pub fn shown_text(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix('<') else {
        return text;
    };
    let Some((open, inner)) = rest.split_once('>') else {
        return text;
    };
    // The tag's name, before any attributes it carries.
    let name = open.split_whitespace().next().unwrap_or_default();
    if name.is_empty() || name.starts_with('/') || open.ends_with('/') {
        return text;
    }
    match inner.strip_suffix(&format!("</{name}>")) {
        Some(inner) => inner.trim(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_reads_without_the_tag_its_whole_text_is_wrapped_in() {
        // Magic Context's reminder as Occipital served it on a live chat.
        let reminder = "<system-reminder>\n12 spent tool outputs (~20k tokens) are reclaimable. \
            Make a ctx_reduce pass now.\n</system-reminder>";
        assert_eq!(
            shown_text(reminder),
            "12 spent tool outputs (~20k tokens) are reclaimable. Make a ctx_reduce pass now."
        );
        assert_eq!(
            shown_text("<note kind=\"x\">Hi</note>"),
            "Hi",
            "a tag with attributes"
        );
        // Prefrontal's status line, and text a tag only starts or only ends,
        // stay as sent.
        for text in [
            "[WK R1]",
            "<b>Bold</b> and more",
            "Before <tag>inside</tag>",
            "<open>never closed",
            "<a>wrong</b>",
            "<br/>",
        ] {
            assert_eq!(shown_text(text), text);
        }
    }

    /// A file of Occipital's `phone-reader-notices-v1`, as tagged.
    fn sample(name: &str) -> Vec<u8> {
        let path = format!(
            "{}/../../fixtures/phone-reader-notices-v1/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn request_params(name: &str) -> Value {
        let request: Value = serde_json::from_slice(&sample(name)).unwrap();
        request["params"].clone()
    }

    #[test]
    fn the_app_asks_for_notices_as_occipital_recorded() {
        let key: Key = ("opencode2".into(), "ses_head".into());
        let all: Vec<String> = ["ck_one", "ck_two", "ck_three"].map(String::from).into();
        assert_eq!(
            params(&key, &all, false),
            request_params("02-notices.request.json")
        );
        assert_eq!(
            params(&key, &["ck_three".into()], false),
            request_params("05-notices-after-hint.request.json")
        );
        assert_eq!(
            watch_params(&key),
            request_params("03-notices-watch-open.request.json")
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&sample("02-notices.request.json")).unwrap()["method"],
            "session.notices"
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&sample("03-notices-watch-open.request.json")).unwrap()
                ["method"],
            "session.notices_watch"
        );
    }

    #[test]
    fn notices_read_by_call_in_delivery_order() {
        let calls = decode(&sample("02-notices.json")).unwrap();
        assert_eq!(calls.len(), 2, "a call no notice rode is left out");
        assert_eq!(calls["ck_one"].len(), 1);
        assert_eq!(calls["ck_one"][0].sender, "magic-context");
        assert_eq!(
            calls["ck_one"][0].delivered_as.as_deref(),
            Some("tool_result")
        );
        let two: Vec<&str> = calls["ck_two"].iter().map(|n| n.sender.as_str()).collect();
        assert_eq!(two, ["prefrontal-core", "example-notifier"]);
        assert_eq!(calls["ck_two"][0].text, "[WK R1]");
        let after = decode(&sample("05-notices-after-hint.json")).unwrap();
        assert!(after["ck_three"][0].text.starts_with("Context is at 71%"));
    }

    #[test]
    fn the_watch_listens_first_then_names_calls() {
        assert!(
            hint(&sample("03-notices-watch-open.json"))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            hint(&sample("04-notices-watch-hint.json")).unwrap(),
            ["ck_three"]
        );
    }

    #[test]
    fn turn_note_samples_decode_every_read_and_hint() {
        let sample = |name: &str| {
            let path = format!(
                "{}/../../fixtures/phone-reader-notices-v3/{name}.json",
                env!("CARGO_MANIFEST_DIR")
            );
            std::fs::read(path).unwrap()
        };
        for name in ["01-page", "07-page-again"] {
            let page = super::super::transcript::page(&sample(name)).unwrap();
            let calls: Vec<&str> = page.messages[0]
                .parts
                .iter()
                .filter_map(|part| match part {
                    super::super::transcript::Part::Tool { call_key, .. } => call_key.as_deref(),
                    _ => None,
                })
                .collect();
            assert_eq!(calls, ["ck_one", "ck_two", "ck_three", "ck_four"]);
        }
        assert_eq!(sample("01-page"), sample("07-page-again"));
        let calls = decode(&sample("02-notices")).unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls["ck_one"].len(), 1);
        assert_eq!(calls["ck_two"].len(), 1);
        assert_eq!(
            calls["ck_one"][0].delivered_as.as_deref(),
            Some("tool_result")
        );
        assert_eq!(calls["ck_one"][0].sender, "magic-context");
        assert_eq!(
            calls["ck_two"][0].delivered_as.as_deref(),
            Some("turn_system_cleared")
        );
        assert_eq!(
            calls["ck_two"][0].text,
            "Reminder: 3 spent tool outputs can be dropped."
        );
        for (name, expected) in [
            ("03-notices-watch-open", vec![]),
            ("04-notices-watch-hint", vec!["ck_three"]),
            ("05-notices-watch-hint-no-form", vec!["ck_four"]),
            ("08-notices-watch-hint-corrected", vec!["ck_four"]),
        ] {
            assert_eq!(hint(&sample(name)).unwrap(), expected, "{name}");
        }
        let live = decode(&sample("06-notices-live")).unwrap();
        assert_eq!(
            live["ck_three"][0].delivered_as.as_deref(),
            Some("turn_system_cleared")
        );
        assert_eq!(
            live["ck_four"][0].delivered_as.as_deref(),
            Some("tool_result")
        );
        let corrected = decode(&sample("09-notices-corrected")).unwrap();
        assert_eq!(
            corrected["ck_four"][0].delivered_as.as_deref(),
            Some("turn_system_cleared")
        );
        assert_eq!(live["ck_four"][0].text, corrected["ck_four"][0].text);

        let key = ("opencode2".into(), "ses_head".into());
        for (name, expected) in [
            (
                "02-notices",
                params(&key, &["ck_one".into(), "ck_two".into()], false),
            ),
            (
                "06-notices-live",
                params(&key, &["ck_three".into(), "ck_four".into()], false),
            ),
            (
                "09-notices-corrected",
                params(&key, &["ck_four".into()], false),
            ),
        ] {
            let request: Value =
                serde_json::from_slice(&sample(&format!("{name}.request"))).unwrap();
            assert_eq!(request["method"], "session.notices");
            assert_eq!(request["params"], expected);
        }
        for name in [
            "03-notices-watch-open",
            "04-notices-watch-hint",
            "05-notices-watch-hint-no-form",
            "08-notices-watch-hint-corrected",
        ] {
            let request: Value =
                serde_json::from_slice(&sample(&format!("{name}.request"))).unwrap();
            assert_eq!(request["method"], "session.notices_watch");
            assert_eq!(request["params"], watch_params(&key));
        }
        for name in ["01-page", "07-page-again"] {
            let request: Value =
                serde_json::from_slice(&sample(&format!("{name}.request"))).unwrap();
            assert_eq!(request["method"], "session.transcript_page");
            assert_eq!(
                request["params"],
                json!({"harness":"opencode2", "session":"ses_head", "limit":50})
            );
        }
    }

    /// A notice that rode a call can carry the agent whose words it is, as a
    /// peer's message does, in Occipital's `phone-reader-notices-v2`.
    #[test]
    fn a_riding_notice_names_the_agent_it_speaks_for() {
        let path = format!(
            "{}/../../fixtures/phone-reader-notices-v2/02-notices-speaks-for.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let calls = decode(&std::fs::read(path).unwrap()).unwrap();
        let notice = &calls["ck_one"][0];
        assert_eq!(notice.sender, "prefrontal-core");
        assert_eq!(
            notice.speaks_for.as_ref().map(|s| s.agent_id.as_str()),
            Some("agent_example_peer")
        );
        let own = decode(&sample("02-notices.json")).unwrap();
        assert!(own["ck_one"][0].speaks_for.is_none());
    }
}
