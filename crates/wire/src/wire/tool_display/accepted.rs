//! What a display accepted for one read, written out again as a reply, so
//! that a cache keeps the call's settled state rather than the last body
//! the wire happened to bring.
//!
//! A reply can carry more than the display took from it: a start record or
//! live output that stands in only while the call runs, a record that
//! conflicts with the one held, or a late body that says no detail is kept
//! after a final one arrived. Keeping such a body would make the next open
//! of the call start from it. What is written here is built from the held
//! state alone, and only from members that can no longer change.

use serde_json::{Map, Value, json};

use super::{Key, PinView, Read, Record, ToolDisplay};

/// How [`ToolDisplay::accepted`] writes that a call keeps no detail.
pub const NO_DETAIL: &[u8] = br#"{"result":{"detail":null}}"#;

impl ToolDisplay {
    /// Whether the call's record is settled ([`Record::settled`]) under the
    /// view this display holds now. A record waiting to be read again,
    /// because the view of its pin grew since it landed, may still be
    /// reinterpreted, so it is not.
    pub fn record_settled(&self, key: &Key, call: &str) -> bool {
        self.sessions.get(key).is_some_and(|session| {
            session.loading_window_ms.is_some()
                && !session.stale.contains_key(call)
                && session.records.get(call).is_some_and(Record::settled)
        })
    }

    /// Whether the call's detail is settled: a final detail, or no detail
    /// beside a settled record that says none can be read. An empty answer
    /// for a call still running, or one whose record names a detail, may
    /// still be followed by a detail.
    pub fn detail_settled(&self, key: &Key, call: &str) -> bool {
        match self.kept_detail(key, call) {
            None => false,
            Some(detail) if !detail.is_null() => true,
            Some(_) => {
                self.record_settled(key, call)
                    && self.record(key, call).is_some_and(|record| !record.detail)
            }
        }
    }

    /// The reply to `read` that lands in a fresh display exactly what this
    /// one accepted, or `None` when part of it may still change:
    ///
    /// - a view read: each pin's held view (a newer revision is never
    ///   replaced by an older one, so this is the newest accepted);
    /// - a records read: each call's record, when settled
    ///   ([`Self::record_settled`]), with its completion and whether a
    ///   detail can be read, never a start record;
    /// - a detail read: the detail, when settled ([`Self::detail_settled`]),
    ///   never live output.
    ///
    /// A template read gives `None`: its bytes are checked against their
    /// digest and never change, so they are kept as they came.
    pub fn accepted(&self, read: &Read) -> Option<Vec<u8>> {
        let result = match read {
            Read::Views(pins, _) => {
                let mut views = Map::new();
                for pin in pins {
                    let view = match self.pin(pin)? {
                        PinView::Unknown => json!("unknown"),
                        // Keep the entire decoded view. Rebuilding a subset
                        // can lose the words for a call on the next open.
                        PinView::View(view) => serde_json::to_value(view).ok()?,
                    };
                    views.insert(pin.clone(), view);
                }
                json!({ "views": views })
            }
            Read::Template(_) => return None,
            Read::Records(key, calls) => {
                let session = self.sessions.get(key)?;
                let mut rows = Map::new();
                for call in calls {
                    if !self.record_settled(key, call) {
                        return None;
                    }
                    let record = session.records.get(call)?;
                    let mut row = Map::new();
                    row.insert("record".into(), record.record.clone()?);
                    if let Some(completion) = &record.completion {
                        row.insert("completion".into(), completion.clone());
                    }
                    row.insert("detail".into(), json!(record.detail));
                    rows.insert(call.clone(), Value::Object(row));
                }
                json!({ "calls": rows, "loadingWindowMs": session.loading_window_ms? })
            }
            Read::Detail(key, call) => {
                if !self.detail_settled(key, call) {
                    return None;
                }
                let detail = self.kept_detail(key, call)?;
                if detail.is_null() {
                    return Some(NO_DETAIL.to_vec());
                }
                json!({ "detail": detail })
            }
        };
        serde_json::to_vec(&json!({ "result": result })).ok()
    }
}

/// Two records replies [`ToolDisplay::accepted`] wrote for the same calls,
/// in two windows, as one: `later` was kept after `earlier`. A member one
/// holds and the other lacks is kept, and a detail either says can be read
/// stays readable, so a window that settled on less never takes back what
/// another window settled on. Where both hold a member and they differ,
/// the view of the call's pin grew between them and the one read under
/// the newer view stands: `earlier` when `earlier_newer`, else `later`.
/// `None` when either can't be read.
pub fn records_over(later: &[u8], earlier: &[u8], earlier_newer: bool) -> Option<Vec<u8>> {
    let mut later: Value = serde_json::from_slice(later).ok()?;
    let earlier: Value = serde_json::from_slice(earlier).ok()?;
    let kept = earlier["result"]["calls"].as_object()?;
    let calls = later["result"]["calls"].as_object_mut()?;
    for (call, kept) in kept {
        let row = calls
            .entry(call.clone())
            .or_insert_with(|| kept.clone())
            .as_object_mut()?;
        for member in ["record", "completion"] {
            if (earlier_newer || !row.contains_key(member))
                && let Some(value) = kept.get(member)
            {
                row.insert(member.into(), value.clone());
            }
        }
        let readable = [row.get("detail"), kept.get("detail")]
            .into_iter()
            .any(|detail| detail.and_then(Value::as_bool) == Some(true));
        row.insert("detail".into(), json!(readable));
    }
    serde_json::to_vec(&later).ok()
}

/// Whether a records reply [`ToolDisplay::accepted`] wrote says the call's
/// detail can be read.
pub fn names_a_detail(records: &[u8], call: &str) -> bool {
    serde_json::from_slice::<Value>(records)
        .is_ok_and(|reply| reply["result"]["calls"][call]["detail"] == json!(true))
}
