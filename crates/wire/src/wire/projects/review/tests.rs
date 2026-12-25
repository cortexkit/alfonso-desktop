//! Replays of the service's recorded review exchanges
//! (`fixtures/catalog-review-v2/`), one test file per recording, and the
//! app's own limits on what it reads.
//!
//! Each replay names every row of its recording once, in order, with what
//! the app does with it: builds the request (matched byte for byte, then its
//! reply read), only reads the reply of a request the app never builds, or
//! leaves the row out, with the reason. The recordings' placeholders
//! (`<review-1>`, `<source-1>`, `<review-digest-1>`) stay as they are: a
//! request is built from the handles the earlier replies decoded to.

use std::cell::RefCell;
use std::collections::BTreeSet;

use serde_json::Value;
use subc_client_rs::CallError;

use super::*;
use crate::wire::projects::Request;

mod approve_here;
mod bounds;
mod comparisons;
mod cto_pair;
mod decoding;
mod exclusions;
mod github_skills;
mod hire;
mod incomplete;
mod outside_publisher;
mod pending_error;
mod phone;
mod plain_skill;
mod readiness;
mod refusals;
mod requests;
mod sections;
mod several_updates;
mod shared_lists;
mod states;
mod update_removed;

/// What a replay does with one recorded row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    /// The app builds this request: it is matched byte for byte, and its
    /// reply is read.
    Built,
    /// The app never builds this request, for the reason given; only its
    /// reply is read.
    DecodeOnly(&'static str),
    /// Neither the request nor the reply is the app's, for the reason given.
    Excluded(&'static str),
}

struct Row {
    case: String,
    use_: Use,
    request: String,
    outcome: String,
    reply: String,
}

impl Row {
    /// The reply as a call returns it: the answer's bytes, or the module's
    /// refusal.
    fn result(&self) -> Result<Vec<u8>, CallError> {
        match self.outcome.as_str() {
            "response" => Ok(self.reply.as_bytes().to_vec()),
            "error" => Err(CallError::Module(
                serde_json::from_str(&self.reply)
                    .unwrap_or_else(|error| panic!("{}: refusal: {error}", self.case)),
            )),
            other => panic!("{}: an outcome these tests don't know: {other}", self.case),
        }
    }
}

/// One recording, with each of its rows named by a replay.
struct Recording {
    file: &'static str,
    rows: Vec<Row>,
    used: RefCell<BTreeSet<String>>,
}

/// Reads `text`, the recording `file`, and checks that `table` names each of
/// its rows once, in order.
fn recording(file: &'static str, text: &str, table: &[(&str, Use)]) -> Recording {
    let all: Vec<Value> = serde_json::from_str(text).unwrap();
    let cases: Vec<&str> = all
        .iter()
        .map(|row| row["case"].as_str().unwrap())
        .collect();
    let named: Vec<&str> = table.iter().map(|(case, _)| *case).collect();
    assert_eq!(cases, named, "{file}: every row is named once, in order");
    let text = |row: &Value, member: &str| row[member].as_str().unwrap().to_owned();
    let rows = all
        .iter()
        .zip(table)
        .map(|(row, (case, use_))| Row {
            case: (*case).to_owned(),
            use_: *use_,
            request: text(row, "request_bytes"),
            outcome: text(row, "outcome"),
            reply: text(row, "reply_bytes"),
        })
        .collect();
    Recording {
        file,
        rows,
        used: RefCell::default(),
    }
}

/// A checked phone apply has the same parameters as a Desktop apply. Check
/// both method names and compare the remaining bytes without re-encoding.
fn desktop_bytes(case: &str, recorded: &str) -> String {
    let phone_apply =
        case.starts_with("phone-") && case.contains("apply") && case != "phone-check-lost-apply"
            || matches!(case, "target-apply-reply-lost" | "pending-apply-commits");
    if phone_apply {
        let rest = recorded
            .strip_prefix(r#"{"method":"catalog.review_apply_checked","#)
            .unwrap_or_else(|| panic!("expected checked phone apply: {case}"));
        format!(r#"{{"method":"catalog.review_apply",{rest}"#)
    } else {
        recorded.to_owned()
    }
}

impl Recording {
    fn row(&self, case: &str) -> &Row {
        let row = self
            .rows
            .iter()
            .find(|row| row.case == case)
            .unwrap_or_else(|| panic!("{}: no row {case}", self.file));
        self.used.borrow_mut().insert(case.to_owned());
        row
    }

    /// The reply to `built`, which must be exactly the request the row
    /// `case` records.
    fn sent(&self, case: &str, built: &Request) -> Result<Vec<u8>, CallError> {
        let row = self.row(case);
        assert_eq!(row.use_, Use::Built, "{}: {case}", self.file);
        assert_eq!(
            String::from_utf8(built.body()).unwrap(),
            desktop_bytes(case, &row.request),
            "{}: {case}",
            self.file
        );
        row.result()
    }

    /// The reply of a row whose request the app never builds.
    fn decode_only(&self, case: &str) -> Result<Vec<u8>, CallError> {
        let row = self.row(case);
        assert!(
            matches!(row.use_, Use::DecodeOnly(_)),
            "{}: {case}",
            self.file
        );
        row.result()
    }

    /// The recorded request of the row `case`, as JSON.
    fn request(&self, case: &str) -> Value {
        serde_json::from_str(&self.row(case).request).unwrap()
    }

    /// Checks that the replay used every row it didn't leave out.
    fn done(self) {
        let used = self.used.into_inner();
        for row in &self.rows {
            match row.use_ {
                Use::Excluded(_) => {
                    assert!(!used.contains(&row.case), "{}: {}", self.file, row.case)
                }
                _ => assert!(
                    used.contains(&row.case),
                    "{}: {} unused",
                    self.file,
                    row.case
                ),
            }
        }
    }
}

fn read<T: std::fmt::Debug>(case: &str, reply: Reply<T>) -> T {
    match reply {
        Reply::Read(answer) => answer,
        other => panic!("{case}: {other:?}"),
    }
}

fn refused<T: std::fmt::Debug>(case: &str, reply: Reply<T>) -> Refusal {
    match reply {
        Reply::Refused(refusal) => refusal,
        other => panic!("{case}: {other:?}"),
    }
}

fn prepared(case: &str, result: Result<Vec<u8>, CallError>) -> Review {
    read(case, review_reply(Op::CatalogReviewPrepare, result))
}

/// The one flow of a facts section's fact.
fn flow(fact: &Fact) -> &Flow {
    match &fact.body {
        FactBody::Flow(flow) => flow,
        other => panic!("{}: not a flow: {other:?}", fact.package),
    }
}

/// The facts of a section that has them.
fn facts(section: &Section) -> &[Fact] {
    match &section.body {
        SectionBody::Facts(facts) => facts,
        other => panic!("{}: not facts: {other:?}", section.module_id),
    }
}
