//! Coverage of a scoped analytics read. An exclusion is not a zero reading.

use std::{collections::BTreeSet, fmt};

use serde::Deserialize;
use serde::de::{Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use super::Failure;

pub(crate) fn scoped_result(body: &[u8]) -> Result<Value, Failure> {
    // The derived envelope rejects repeated result or error fields. Its values
    // also record duplicates that would otherwise be erased inside those fields.
    #[derive(Deserialize)]
    struct Envelope {
        error: Option<CheckedValue>,
        result: Option<CheckedValue>,
    }

    #[derive(Deserialize)]
    struct Refusal {
        code: String,
        message: String,
        detail: Option<Value>,
    }

    let envelope: Envelope =
        serde_json::from_slice(body).map_err(|error| Failure::Unreadable(error.to_string()))?;
    if let Some(error) = envelope.error {
        let error = error.into_value()?;
        if !error.is_object() {
            return Err(Failure::Unreadable("error is not an object".into()));
        }
        let refusal: Refusal = serde_json::from_value(error)
            .map_err(|error| Failure::Unreadable(error.to_string()))?;
        return Err(Failure::Refused {
            code: refusal.code,
            message: refusal.message,
            detail: refusal.detail,
        });
    }
    envelope
        .result
        .ok_or_else(|| Failure::Unreadable("missing result".into()))?
        .into_value()
}

// Defer reporting a duplicate inside the result until after the refusal check.
// A valid refusal takes precedence even if an accompanying result is malformed.
struct CheckedValue {
    value: Value,
    duplicate: bool,
}

impl CheckedValue {
    fn plain(value: impl Into<Value>) -> Self {
        Self {
            value: value.into(),
            duplicate: false,
        }
    }

    fn into_value(self) -> Result<Value, Failure> {
        if self.duplicate {
            Err(Failure::Unreadable(
                "duplicate member in analytics reply".into(),
            ))
        } else {
            Ok(self.value)
        }
    }
}

impl<'de> Deserialize<'de> for CheckedValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(CheckedValueVisitor)
    }
}

struct CheckedValueVisitor;

impl<'de> Visitor<'de> for CheckedValueVisitor {
    type Value = CheckedValue;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
        Ok(CheckedValue::plain(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
        Ok(CheckedValue::plain(value))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
        Ok(CheckedValue::plain(value))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E> {
        Ok(CheckedValue::plain(value))
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
        Ok(CheckedValue::plain(value))
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(CheckedValue::plain(Value::Null))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        let mut duplicate = false;
        while let Some(CheckedValue {
            value,
            duplicate: nested,
        }) = seq.next_element()?
        {
            duplicate |= nested;
            values.push(value);
        }
        Ok(CheckedValue {
            value: Value::Array(values),
            duplicate,
        })
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut values = Map::new();
        let mut duplicate = false;
        while let Some((
            key,
            CheckedValue {
                value,
                duplicate: nested,
            },
        )) = map.next_entry()?
        {
            duplicate |= nested;
            duplicate |= values.insert(key, value).is_some();
        }
        Ok(CheckedValue {
            value: Value::Object(values),
            duplicate,
        })
    }
}

/// Which computers the read asks the local module about.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Computers {
    All,
    This,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reason {
    NotShared,
    Offline,
    Busy,
    Timeout,
    OlderBuild,
    Error,
    Other(String),
}

impl Reason {
    fn decode(value: Value) -> Option<Self> {
        let Value::String(reason) = value else {
            return None;
        };
        Some(match reason.as_str() {
            "" => return None,
            "not_shared" => Self::NotShared,
            "offline" => Self::Offline,
            "busy" => Self::Busy,
            "timeout" => Self::Timeout,
            "older_build" => Self::OlderBuild,
            "error" => Self::Error,
            _ => Self::Other(reason),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Status<D> {
    Included {
        data_through_ms: Option<i64>,
        revision: Option<u64>,
        detail: D,
    },
    Excluded {
        reason: Reason,
        away_since_ms: Option<i64>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry<D> {
    pub computer: String,
    pub name: Option<String>,
    pub status: Status<D>,
}

impl<D> Entry<D> {
    pub fn included(&self) -> bool {
        matches!(self.status, Status::Included { .. })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Coverage<D> {
    entries: Vec<Entry<D>>,
    // Like the roster, warnings apply to the entire result, not a row.
    // Replacing coverage on a fresh page must not add its warnings again.
    warnings: Option<Vec<super::credit_history::Warning>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoverageError {
    Unreadable,
    /// Valid entries in the wrong peer order. A Runs list continuation can
    /// distinguish this from a malformed reply and restart the walk.
    OutOfOrder,
}

pub fn valid_computer_id(computer: &str) -> bool {
    computer.len() == 32
        && computer
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

impl<D> Coverage<D> {
    pub fn credit_warnings(&self) -> Option<&[super::credit_history::Warning]> {
        self.warnings.as_deref()
    }

    pub(crate) fn read_credits(&mut self, value: Option<Value>) -> Result<(), &'static str> {
        self.warnings = super::credit_history::read(value)?;
        Ok(())
    }

    /// The included responder, then the peers in ascending computer ID order.
    pub fn entries(&self) -> &[Entry<D>] {
        &self.entries
    }

    pub fn responder(&self) -> &Entry<D> {
        &self.entries[0]
    }

    pub fn partial(&self) -> bool {
        self.entries.iter().any(|entry| !entry.included())
    }

    pub fn includes(&self, computer: &str) -> bool {
        self.entry(computer).is_some_and(Entry::included)
    }

    /// Keep a dropped peer's name from the first page, even if it was null.
    pub fn keep_excluded_names_from(&mut self, first: &Self) {
        for entry in &mut self.entries {
            if !entry.included()
                && let Some(previous) = first.entry(&entry.computer).filter(|e| e.included())
            {
                entry.name.clone_from(&previous.name);
            }
        }
    }

    fn entry(&self, computer: &str) -> Option<&Entry<D>> {
        let (responder, peers) = self.entries.split_first()?;
        if responder.computer == computer {
            return Some(responder);
        }
        peers
            .binary_search_by(|peer| peer.computer.as_str().cmp(computer))
            .ok()
            .map(|index| &peers[index])
    }

    /// `member` is the presence-sensitive `computers` member, not the reply.
    /// The callback decodes the required per-computer totals and ingest freshness.
    pub fn decode_report(
        computers: Computers,
        member: Option<Value>,
        mut details: impl FnMut(Value, Value) -> Option<D>,
    ) -> Result<Option<Self>, CoverageError> {
        Self::decode(computers, member, IncludedFields::Report, |entry| {
            details(entry.remove("totals")?, entry.remove("ingest_freshness")?)
        })
    }

    fn decode(
        computers: Computers,
        member: Option<Value>,
        fields: IncludedFields,
        mut details: impl FnMut(&mut Map<String, Value>) -> Option<D>,
    ) -> Result<Option<Self>, CoverageError> {
        let entries = match (computers, member) {
            (Computers::This, None) => return Ok(None),
            (Computers::All, Some(Value::Array(entries))) => entries,
            _ => return Err(CoverageError::Unreadable),
        };
        let entries: Vec<_> = entries
            .into_iter()
            .map(|entry| decode_entry(entry, fields, &mut details))
            .collect::<Option<_>>()
            .ok_or(CoverageError::Unreadable)?;
        let Some((responder, peers)) = entries.split_first() else {
            return Err(CoverageError::Unreadable);
        };
        // A bad ID, including a duplicate, is malformed rather than a roster
        // whose otherwise valid peers arrived out of order.
        let mut ids = BTreeSet::new();
        if !responder.included() || !entries.iter().all(|entry| ids.insert(&entry.computer)) {
            return Err(CoverageError::Unreadable);
        }
        if peers
            .windows(2)
            .any(|pair| pair[0].computer >= pair[1].computer)
        {
            return Err(CoverageError::OutOfOrder);
        }
        Ok(Some(Self {
            entries,
            warnings: None,
        }))
    }
}

impl Coverage<()> {
    pub(super) fn decode_first_recorded(
        computers: Computers,
        member: Option<Value>,
    ) -> Result<Option<Self>, CoverageError> {
        Self::decode(computers, member, IncludedFields::FirstRecorded, |_| {
            Some(())
        })
    }

    pub fn decode_quota(
        computers: Computers,
        member: Option<Value>,
    ) -> Result<Option<Self>, CoverageError> {
        Self::decode(computers, member, IncludedFields::Quota, |_| Some(()))
    }

    pub fn decode_runs_list(
        computers: Computers,
        member: Option<Value>,
    ) -> Result<Option<Self>, CoverageError> {
        Self::decode(computers, member, IncludedFields::RunsList, |_| Some(()))
    }

    pub fn decode_runs_detail(
        computers: Computers,
        member: Option<Value>,
    ) -> Result<Option<Self>, CoverageError> {
        Self::decode(computers, member, IncludedFields::RunsDetail, |_| Some(()))
    }
}

#[derive(Clone, Copy)]
enum IncludedFields {
    FirstRecorded,
    Report,
    Quota,
    RunsList,
    RunsDetail,
}

impl IncludedFields {
    fn allowed(self) -> &'static [&'static str] {
        match self {
            Self::Report => &["totals", "ingest_freshness", "data_through_ms"],
            Self::Quota => &["data_through_ms"],
            Self::RunsList => &["revision"],
            Self::FirstRecorded | Self::RunsDetail => &[],
        }
    }
}

fn decode_entry<D>(
    value: Value,
    fields: IncludedFields,
    details: &mut impl FnMut(&mut Map<String, Value>) -> Option<D>,
) -> Option<Entry<D>> {
    let Value::Object(mut entry) = value else {
        return None;
    };
    let Value::String(computer) = entry.remove("computer")? else {
        return None;
    };
    if !valid_computer_id(&computer) {
        return None;
    }
    let name = match entry.remove("name")? {
        Value::Null => None,
        Value::String(name) => Some(name),
        _ => return None,
    };
    let status = if entry.remove("included")?.as_bool()? {
        if has_contradiction(&entry, fields.allowed()) {
            return None;
        }
        let revision = match fields {
            IncludedFields::RunsList => Some(entry.get("revision")?.as_u64()?),
            _ => None,
        };
        Status::Included {
            data_through_ms: timestamp(&entry, "data_through_ms")?,
            revision,
            detail: details(&mut entry)?,
        }
    } else {
        let reason = Reason::decode(entry.remove("reason")?)?;
        let allowed: &[_] = if reason == Reason::Offline {
            &["away_since_ms"]
        } else {
            &[]
        };
        if has_contradiction(&entry, allowed) {
            return None;
        }
        Status::Excluded {
            reason,
            away_since_ms: timestamp(&entry, "away_since_ms")?,
        }
    };
    Some(Entry {
        computer,
        name,
        status,
    })
}

fn has_contradiction(entry: &Map<String, Value>, allowed: &[&str]) -> bool {
    const KNOWN: &[&str] = &[
        "totals",
        "ingest_freshness",
        "data_through_ms",
        "revision",
        "reason",
        "away_since_ms",
    ];
    KNOWN
        .iter()
        .any(|key| !allowed.contains(key) && entry.contains_key(*key))
}

fn timestamp(entry: &Map<String, Value>, key: &str) -> Option<Option<i64>> {
    match entry.get(key) {
        None => Some(None),
        Some(value) => value.as_i64().map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Synthetic test entries.
    const ZERO: &str = "00000000000000000000000000000000";
    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const C: &str = "cccccccccccccccccccccccccccccccc";

    fn included(computer: &str) -> Value {
        json!({"computer": computer, "name": null, "included": true})
    }

    fn excluded(computer: &str, reason: &str) -> Value {
        json!({"computer": computer, "name": null, "included": false, "reason": reason})
    }

    fn detail(entries: Value) -> Result<Option<Coverage<()>>, CoverageError> {
        Coverage::decode_runs_detail(Computers::All, Some(entries))
    }

    #[test]
    fn scope_distinguishes_absent_null_and_empty_coverage() {
        assert_eq!(Coverage::decode_quota(Computers::This, None), Ok(None));
        for value in [Value::Null, json!([included(A)])] {
            assert_eq!(
                Coverage::decode_quota(Computers::This, Some(value)),
                Err(CoverageError::Unreadable)
            );
        }
        for member in [None, Some(Value::Null), Some(json!({})), Some(json!([]))] {
            assert_eq!(
                Coverage::decode_quota(Computers::All, member),
                Err(CoverageError::Unreadable)
            );
        }
    }

    #[test]
    fn an_id_is_a_fixed_width_lowercase_hex_string() {
        for value in [
            json!(""),
            json!(" "),
            json!(0),
            json!("0"),
            json!(null),
            json!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            json!("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
            json!("gggggggggggggggggggggggggggggggg"),
        ] {
            let mut entry = included(A);
            entry["computer"] = value.clone();
            assert_eq!(
                detail(json!([entry])),
                Err(CoverageError::Unreadable),
                "{value}"
            );
        }
        let coverage = detail(json!([included(B), included(ZERO), included(A)]))
            .unwrap()
            .unwrap();
        assert_eq!(coverage.entries()[1].computer.as_bytes(), ZERO.as_bytes());
        assert!(coverage.includes(ZERO));
        assert!(!coverage.includes("0"));
    }

    #[test]
    fn computer_name_and_status_must_be_present_with_their_own_types() {
        for (field, wrong_type) in [
            ("computer", json!({})),
            ("name", json!(1)),
            ("included", json!("true")),
        ] {
            let mut entry = included(A);
            entry.as_object_mut().unwrap().remove(field);
            assert_eq!(
                detail(json!([entry])),
                Err(CoverageError::Unreadable),
                "missing {field}"
            );
            entry[field] = wrong_type;
            assert_eq!(
                detail(json!([entry])),
                Err(CoverageError::Unreadable),
                "nonconforming {field}"
            );
        }
        let mut entry = included(A);
        entry["future_member"] = json!({"anything": true});
        let coverage = detail(json!([entry])).unwrap().unwrap();
        assert_eq!(coverage.responder().name, None);
        assert!(coverage.responder().included());
        assert!(!coverage.partial());
    }

    #[test]
    fn only_peers_participate_in_id_order_and_names_do_not_sort_them() {
        let mut a = included(A);
        a["name"] = json!("Z");
        let mut b = included(B);
        b["name"] = json!("A");
        let coverage = detail(json!([included(C), a, b])).unwrap().unwrap();
        assert_eq!(coverage.responder().computer, C);
        assert!(coverage.includes(C));
        assert_eq!(coverage.entries()[1].computer, A);
        assert_eq!(coverage.entries()[2].computer, B);
        assert_eq!(
            detail(json!([included(C), b, a])),
            Err(CoverageError::OutOfOrder)
        );
        assert_eq!(
            detail(json!([included(A), included(C), included(B)])),
            Err(CoverageError::OutOfOrder)
        );
    }

    #[test]
    fn duplicate_or_invalid_entries_are_not_peer_order_errors() {
        for entries in [
            json!([included(A), included(A)]),
            json!([included(C), included(A), excluded(A, "busy")]),
            json!([included(A), included(C), included(B), included(C)]),
            json!([included(A), included(C), included(B), included("bad")]),
            json!([excluded(A, "busy"), included(C), included(B)]),
        ] {
            assert_eq!(detail(entries), Err(CoverageError::Unreadable));
        }
    }

    #[test]
    fn exclusion_reasons_are_typed_and_unknown_reasons_stay_excluded() {
        for (wire, reason) in [
            ("not_shared", Reason::NotShared),
            ("offline", Reason::Offline),
            ("busy", Reason::Busy),
            ("timeout", Reason::Timeout),
            ("older_build", Reason::OlderBuild),
            ("error", Reason::Error),
            ("future_reason", Reason::Other("future_reason".into())),
        ] {
            let coverage = detail(json!([included(A), excluded(B, wire), included(C)]))
                .unwrap()
                .unwrap();
            assert!(coverage.partial());
            assert!(coverage.includes(A));
            assert!(!coverage.includes(B));
            assert!(coverage.includes(C));
            assert_eq!(
                coverage.entries()[1].status,
                Status::Excluded {
                    reason,
                    away_since_ms: None
                }
            );
        }
    }

    #[test]
    fn a_reason_is_required_and_only_offline_allows_away_since() {
        let responder = included(A);
        let mut peer = excluded(B, "");
        assert_eq!(
            detail(json!([responder, peer])),
            Err(CoverageError::Unreadable)
        );
        peer["reason"] = json!(1);
        assert_eq!(
            detail(json!([responder, peer])),
            Err(CoverageError::Unreadable)
        );
        peer.as_object_mut().unwrap().remove("reason");
        assert_eq!(
            detail(json!([responder, peer])),
            Err(CoverageError::Unreadable)
        );
        peer["reason"] = json!("offline");
        peer["away_since_ms"] = json!(19);
        let coverage = detail(json!([responder, peer])).unwrap().unwrap();
        assert_eq!(
            coverage.entries()[1].status,
            Status::Excluded {
                reason: Reason::Offline,
                away_since_ms: Some(19)
            }
        );
        peer["away_since_ms"] = Value::Null;
        assert_eq!(
            detail(json!([responder, peer])),
            Err(CoverageError::Unreadable)
        );
        peer["reason"] = json!("future_reason");
        peer["away_since_ms"] = json!(19);
        assert_eq!(
            detail(json!([responder, peer])),
            Err(CoverageError::Unreadable)
        );
    }

    #[test]
    fn excluding_a_peer_keeps_its_first_page_name_by_id() {
        let mut b = included(B);
        b["name"] = json!("Initial name");
        let first = detail(json!([included(A), b, included(C)]))
            .unwrap()
            .unwrap();
        let mut b = excluded(B, "busy");
        b["name"] = json!("New name");
        let mut c = excluded(C, "timeout");
        c["name"] = json!("New name");
        let mut later = detail(json!([included(A), b, c])).unwrap().unwrap();
        later.keep_excluded_names_from(&first);
        assert_eq!(later.entries()[1].name.as_deref(), Some("Initial name"));
        assert_eq!(later.entries()[2].name, None);
        assert_eq!(
            later.entries()[2].status,
            Status::Excluded {
                reason: Reason::Timeout,
                away_since_ms: None
            }
        );
    }

    fn report_details(totals: Value, freshness: Value) -> Option<(Vec<i64>, bool)> {
        Some((serde_json::from_value(totals).ok()?, freshness.as_bool()?))
    }

    #[test]
    fn included_report_details_are_required_and_kept_with_their_computer() {
        let decode =
            |entries| Coverage::decode_report(Computers::All, Some(entries), report_details);
        let mut a = included(A);
        a["totals"] = json!([13, 29]);
        a["ingest_freshness"] = json!(false);
        a["data_through_ms"] = json!(27);
        let mut b = included(B);
        b["totals"] = json!([37]);
        b["ingest_freshness"] = json!(true);
        let coverage = decode(json!([b, a])).unwrap().unwrap();
        assert_eq!(
            coverage.responder().status,
            Status::Included {
                data_through_ms: None,
                revision: None,
                detail: (vec![37], true)
            }
        );
        assert_eq!(
            coverage.entries()[1].status,
            Status::Included {
                data_through_ms: Some(27),
                revision: None,
                detail: (vec![13, 29], false)
            }
        );
        for field in ["totals", "ingest_freshness"] {
            let mut invalid = a.clone();
            invalid.as_object_mut().unwrap().remove(field);
            assert_eq!(
                decode(json!([invalid])),
                Err(CoverageError::Unreadable),
                "missing {field}"
            );
            invalid[field] = Value::Null;
            assert_eq!(
                decode(json!([invalid])),
                Err(CoverageError::Unreadable),
                "null {field}"
            );
        }
    }

    #[test]
    fn quota_allows_optional_integer_time_and_runs_list_requires_unsigned_revision() {
        let mut entry = included(A);
        let quota = |entry: &Value| Coverage::decode_quota(Computers::All, Some(json!([entry])));
        assert_eq!(
            quota(&entry).unwrap().unwrap().responder().status,
            Status::Included {
                data_through_ms: None,
                revision: None,
                detail: ()
            }
        );
        for value in [Value::Null, json!("0"), json!(1.5)] {
            entry["data_through_ms"] = value;
            assert_eq!(quota(&entry), Err(CoverageError::Unreadable));
        }
        entry["data_through_ms"] = json!(-1);
        assert_eq!(
            quota(&entry).unwrap().unwrap().responder().status,
            Status::Included {
                data_through_ms: Some(-1),
                revision: None,
                detail: ()
            }
        );

        let list = |entry: &Value| Coverage::decode_runs_list(Computers::All, Some(json!([entry])));
        let mut entry = included(A);
        assert_eq!(list(&entry), Err(CoverageError::Unreadable));
        for value in [Value::Null, json!(-1), json!("0"), json!(1.5)] {
            entry["revision"] = value;
            assert_eq!(list(&entry), Err(CoverageError::Unreadable));
        }
        entry["revision"] = json!(u64::MAX);
        assert_eq!(
            list(&entry).unwrap().unwrap().responder().status,
            Status::Included {
                data_through_ms: None,
                revision: Some(u64::MAX),
                detail: ()
            }
        );
    }

    #[test]
    fn a_known_field_on_the_wrong_method_or_status_is_a_contradiction_even_if_null() {
        let mut report = included(A);
        report["totals"] = json!([]);
        report["ingest_freshness"] = json!(true);
        let quota = included(A);
        let mut list = included(A);
        list["revision"] = json!(1);
        let run = included(A);
        for (responder, decode, allowed) in [
            (
                report,
                report_shape as Decode,
                &["totals", "ingest_freshness", "data_through_ms"][..],
            ),
            (quota, Coverage::decode_quota, &["data_through_ms"][..]),
            (list, Coverage::decode_runs_list, &["revision"][..]),
            (run, Coverage::decode_runs_detail, &[][..]),
        ] {
            assert!(decode(Computers::All, Some(json!([responder]))).is_ok());
            for field in [
                "totals",
                "ingest_freshness",
                "data_through_ms",
                "revision",
                "reason",
                "away_since_ms",
            ] {
                if !allowed.contains(&field) {
                    let mut entry = responder.clone();
                    entry[field] = Value::Null;
                    assert_eq!(
                        decode(Computers::All, Some(json!([entry]))),
                        Err(CoverageError::Unreadable),
                        "included {field}"
                    );
                }
                if field != "reason" {
                    let mut peer = excluded(B, "busy");
                    peer[field] = Value::Null;
                    assert_eq!(
                        decode(Computers::All, Some(json!([responder, peer]))),
                        Err(CoverageError::Unreadable),
                        "excluded {field}"
                    );
                }
            }
        }
    }

    type Decode = fn(Computers, Option<Value>) -> Result<Option<Coverage<()>>, CoverageError>;

    fn report_shape(
        computers: Computers,
        member: Option<Value>,
    ) -> Result<Option<Coverage<()>>, CoverageError> {
        Coverage::decode_report(computers, member, |totals, freshness| {
            report_details(totals, freshness).map(|_| ())
        })
    }
}
