//! Every recorded reply of the private persona calls, replayed through the
//! production readers, and made-up replies (with fictional names) for the
//! shapes the recordings don't hold.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use crate::wire::Op;

use super::super::{
    Base, Body, Diagnostic, Digest, ExactVersion, Failure, PackageName, Refusal, Requires,
    SlotReference, Slug,
};
use super::*;

const SAVE_OPS: &str =
    include_str!("../../../../../../fixtures/persona-authoring-v1/save-ops.json");
const PREVIEW: &str = include_str!("../../../../../../fixtures/persona-authoring-v1/preview.json");

const TRIAGE_V1: &str = "d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b";
const TRIAGE_V2: &str = "623dbcf3733a221952c4f6d35218d1267c553809faf8bd6f7b45fd6dc38e9830";
const FORKED: &str = "ec31cf8c90147f6d58f8feda590622b8f5a952063616d01289b2bd60c4d0bfc7";
const FORK_CHILD: &str = "96a3bc120728fd4edf3cf4923d965fe0279b6f050e7e4102bc07d9398f83299d";

/// Fictional digests for the made-up replies.
const ALPHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BRAVO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CHARLIE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn file(label: &str) -> &'static str {
    match label {
        "save-ops" => SAVE_OPS,
        "preview" => PREVIEW,
        _ => unreachable!("{label}"),
    }
}

fn sample(label: &str, name: &str) -> Value {
    let samples: Value = serde_json::from_str(file(label)).unwrap();
    samples["samples"][name].clone()
}

fn digest(digest: &str) -> Digest {
    Digest::parse(digest).unwrap()
}

fn slug(slug: &str) -> Slug {
    Slug::parse(slug).unwrap()
}

fn key(key: &str) -> RequestKey {
    RequestKey::new(key).unwrap()
}

fn slot(name: &str, version_digest: &str) -> SlotReference {
    SlotReference {
        slug: slug(name),
        digest: digest(version_digest),
    }
}

/// A recorded reply as the call hands it over: a success body's bytes, or
/// the service's refusal.
fn reply_of(case: &Value) -> Result<Vec<u8>, CallError> {
    let reply = &case["reply"];
    if reply.get("code").is_some() {
        Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ))
    } else {
        Ok(serde_json::to_vec(reply).unwrap())
    }
}

fn refused(code: &str, detail: Option<Value>) -> CallError {
    let mut body = ErrorBody::new(code, "prose");
    body.detail = detail;
    CallError::Module(body)
}

fn body_of(reply: Value) -> Vec<u8> {
    serde_json::to_vec(&reply).unwrap()
}

/// The kept version a recorded `persona.read` gave, read by the production
/// reader.
fn kept(name: &str) -> LoadedBase {
    let case = sample("save-ops", name);
    let requested = digest(case["request"]["params"]["digest"].as_str().unwrap());
    read_reply(&requested, reply_of(&case).as_deref())
        .unwrap()
        .into_base()
}

fn edit(base: &LoadedBase, draft: &EditDraft, request_key: &str) -> Write {
    Write::Edit(Edit::new(base, draft, None, key(request_key)).unwrap())
}

fn triage(prompt: &str) -> FlatDraft {
    FlatDraft {
        capabilities: vec![],
        extends: None,
        flows: vec![],
        options: vec![],
        prompt: prompt.into(),
        skills: vec![],
        slug: slug("triage"),
        summary: "Triage requests.".into(),
        title: "Triage".into(),
    }
}

fn create(draft: FlatDraft, request_key: &str) -> Write {
    Write::Create(Create::new(draft, None, key(request_key)).unwrap())
}

fn catalog_fork(
    new_slug: &str,
    name: &str,
    version: &str,
    title: Option<&str>,
    request_key: &str,
) -> Write {
    let selection = InstalledSelection {
        revision: 1,
        installed: vec![Installed {
            name: PackageName::parse(name).unwrap(),
            kind: PackageKind::Persona,
            version: version.into(),
        }],
    };
    Write::Fork(
        Fork::catalog(
            slug(new_slug),
            PackageName::parse(name).unwrap(),
            ExactVersion::parse(version).unwrap(),
            &selection,
            title.map(Into::into),
            key(request_key),
        )
        .unwrap(),
    )
}

/// A made-up kept version standing in for the one the preview recordings'
/// successor save edits, which they hold no read of. Its prompt text and
/// integer version are invented; it is here only so the recorded receipt
/// has an edited version to be checked against.
fn successor_receipt_baseline() -> LoadedBase {
    LoadedBase {
        slug: slug("old-closure"),
        digest: digest("a67135092f17aa7dc2cb240e02f96d29853cd69aa33c5aa5f31fcfde1d7860d1"),
        version: 2,
        content: Content {
            body: serde_json::from_value(json!({
                "capabilities": [],
                "extends": "base",
                "flows": [],
                "options": [],
                "prompt": "prompt.md",
                "skills": [],
            }))
            .unwrap(),
            prompt: "A made-up earlier prompt.".into(),
            requires: serde_json::from_value(json!({"packages": {}})).unwrap(),
            summary: "Triage requests.".into(),
            title: "Triage".into(),
        },
    }
}

/// The write each recorded success answers, built from typed values. Edits
/// are drafted against the recorded reads as the production reader gives
/// them.
fn confirmed_write(label: &str, name: &str) -> Write {
    match (label, name) {
        ("save-ops", "create" | "replay-create") => {
            create(triage("Triage incoming requests.\n"), "first")
        }
        ("save-ops", "edit-repoint") => {
            let base = kept("read");
            let mut draft = EditDraft::of(&base);
            draft.prompt = "Triage incoming requests by urgency.\n".into();
            edit(&base, &draft, "change")
        }
        ("save-ops", "edit-back") => {
            let base = kept("read-edited");
            let mut draft = EditDraft::of(&base);
            draft.prompt = "Triage incoming requests.\n".into();
            edit(&base, &draft, "back")
        }
        ("save-ops", "unchanged-edit") => {
            let base = kept("read");
            edit(&base, &EditDraft::of(&base), "same")
        }
        ("save-ops", "fork-catalog") => catalog_fork(
            "fork-child",
            "@fixture/persona-first",
            "1.0.0",
            None,
            "fork-child",
        ),
        ("save-ops", "fork-private") => Write::Fork(Fork::private(
            slug("forked"),
            digest(TRIAGE_V1),
            None,
            key("fork"),
        )),
        ("save-ops", "delete") => Write::Delete(Delete::new(digest(TRIAGE_V1), key("first"))),
        ("preview", "setup-old-closure") => {
            let mut draft = triage("Local prompt.");
            draft.slug = slug("old-closure");
            draft.extends = Some(Base::Builtin);
            create(draft, "preview-setup")
        }
        ("preview", "setup-successor") => {
            let base = successor_receipt_baseline();
            let mut draft = EditDraft::of(&base);
            draft.prompt = "Saved successor.".into();
            edit(&base, &draft, "preview-setup-successor")
        }
        _ => unreachable!("{label} {name} has no confirmed write"),
    }
}

// --- Every recorded case ----------------------------------------------------

/// What a recorded reply must read as.
enum Expect {
    List {
        rows: usize,
    },
    Read {
        version: u64,
    },
    Saved {
        name: &'static str,
        digest: &'static str,
        version: u64,
    },
    Deleted(&'static str),
    Refused(Refusal),
}

/// Every recorded case of the private persona calls, by file and case
/// name: all of `save-ops`, and the two saves `preview` makes to set up its
/// stored personas. A recording added, renamed or dropped shows up in
/// [`every_recorded_private_call_is_listed`] instead of going untested.
const CASES: [(&str, &str); 30] = [
    ("save-ops", "agent-moving"),
    ("save-ops", "base-unsupported"),
    ("save-ops", "chain-too-deep"),
    ("save-ops", "create"),
    ("save-ops", "delete"),
    ("save-ops", "edit-back"),
    ("save-ops", "edit-repoint"),
    ("save-ops", "fork-catalog"),
    ("save-ops", "fork-invalid-title"),
    ("save-ops", "fork-missing-dependency"),
    ("save-ops", "fork-private"),
    ("save-ops", "in-use"),
    ("save-ops", "inherited-option-changed"),
    ("save-ops", "key-conflict-default"),
    ("save-ops", "list"),
    ("save-ops", "message-tool-option"),
    ("save-ops", "missing-read"),
    ("save-ops", "name-taken"),
    ("save-ops", "read"),
    ("save-ops", "read-catalog-fork"),
    ("save-ops", "read-edited"),
    ("save-ops", "replay-create"),
    ("save-ops", "slot-ineligible"),
    ("save-ops", "stale"),
    ("save-ops", "template-invalid"),
    ("save-ops", "unchanged-edit"),
    ("save-ops", "unstamped-caller"),
    ("save-ops", "version-exists"),
    ("preview", "setup-old-closure"),
    ("preview", "setup-successor"),
];

/// The call each recorded case makes and what its reply must read as.
fn expected(label: &str, name: &str) -> (Op, Expect) {
    use Expect::*;
    let save = Op::CorePersonaSave;
    let saved = |name, digest, version| Saved {
        name,
        digest,
        version,
    };
    match (label, name) {
        ("save-ops", "list") => (Op::CorePersonaList, List { rows: 3 }),
        ("save-ops", "read" | "read-catalog-fork") => (Op::CorePersonaRead, Read { version: 1 }),
        ("save-ops", "read-edited") => (Op::CorePersonaRead, Read { version: 2 }),
        ("save-ops", "missing-read") => (
            Op::CorePersonaRead,
            Refused(Refusal::PrivateMissing {
                digest: TRIAGE_V1.into(),
            }),
        ),
        ("save-ops", "create" | "replay-create" | "unchanged-edit") => {
            (save, saved("triage", TRIAGE_V1, 1))
        }
        ("save-ops", "edit-repoint") => (save, saved("triage", TRIAGE_V2, 2)),
        ("save-ops", "edit-back") => (save, saved("triage", TRIAGE_V1, 3)),
        ("save-ops", "fork-catalog") => (save, saved("fork-child", FORK_CHILD, 1)),
        ("save-ops", "fork-private") => (save, saved("forked", FORKED, 1)),
        ("save-ops", "delete") => (Op::CorePersonaDelete, Deleted(TRIAGE_V1)),
        ("save-ops", "in-use") => (
            Op::CorePersonaDelete,
            Refused(Refusal::InUse {
                agents: vec!["authoring-alpha".into()],
                slots: vec![0, 2],
            }),
        ),
        ("save-ops", "agent-moving") => (
            save,
            Refused(Refusal::InMove {
                agents: vec!["authoring-alpha".into()],
            }),
        ),
        ("save-ops", "base-unsupported") => (
            save,
            Refused(Refusal::BaseUnsupported {
                package: "local:persona-triage".into(),
            }),
        ),
        ("save-ops", "chain-too-deep") => (save, Refused(Refusal::ChainTooDeep { depth: 4 })),
        ("save-ops", "fork-invalid-title") => (
            save,
            Refused(Refusal::InvalidField {
                field: "title".into(),
            }),
        ),
        ("save-ops", "fork-missing-dependency") => (
            save,
            Refused(Refusal::DependencyMissing {
                package: "@fixture/persona-missing".into(),
                version: Some("1.0.0".into()),
            }),
        ),
        ("save-ops", "inherited-option-changed") => (
            save,
            Refused(Refusal::OptionChanged {
                option: "reply".into(),
            }),
        ),
        ("save-ops", "key-conflict-default") => (save, Refused(Refusal::RequestKeyConflict)),
        ("save-ops", "message-tool-option") => (save, Refused(Refusal::MessageToolOption)),
        ("save-ops", "name-taken") => (
            save,
            Refused(Refusal::NameTaken {
                name: "local:persona-triage".into(),
            }),
        ),
        ("save-ops", "slot-ineligible") => {
            (save, Refused(Refusal::SlotIneligible { slots: vec![0, 2] }))
        }
        ("save-ops", "stale") => (
            save,
            Refused(Refusal::EditStale {
                digest: TRIAGE_V1.into(),
                latest_digest: TRIAGE_V2.into(),
                latest_version: 2,
            }),
        ),
        ("save-ops", "template-invalid") => (
            save,
            Refused(Refusal::TemplateInvalid {
                errors: vec![Diagnostic {
                    code: "persona_undeclared_option".into(),
                    column: Some(4),
                    kind: "undeclared_option".into(),
                    line: Some(1),
                    message: "The prompt uses option `missing`, which the persona doesn't declare."
                        .into(),
                }],
            }),
        ),
        ("save-ops", "unstamped-caller") => (save, Refused(Refusal::CallerNotAdmitted)),
        ("save-ops", "version-exists") => (
            save,
            Refused(Refusal::VersionExists {
                digest: TRIAGE_V1.into(),
                version: 1,
            }),
        ),
        ("preview", "setup-old-closure") => (
            save,
            saved(
                "old-closure",
                "744048a24056f1b258d7d3f683f6294abea3f32041d34b71beb3e87e01cbab88",
                1,
            ),
        ),
        ("preview", "setup-successor") => (
            save,
            saved(
                "old-closure",
                "b399469780471ae2cafc5f45b5deb2d00a402c64a36692526f25beb2e01ddf32",
                3,
            ),
        ),
        _ => unreachable!("{label} {name} is not listed"),
    }
}

#[test]
fn every_recorded_private_call_is_listed() {
    let mut recorded = BTreeSet::new();
    for label in ["save-ops", "preview"] {
        let samples: Value = serde_json::from_str(file(label)).unwrap();
        for (name, case) in samples["samples"].as_object().unwrap() {
            if case["request"]["method"] != Op::CorePersonaPreview.name() {
                recorded.insert((label, name.clone()));
            }
        }
    }
    let listed: BTreeSet<_> = CASES
        .iter()
        .map(|(label, name)| (*label, (*name).to_owned()))
        .collect();
    assert_eq!(recorded, listed);
    // Every case of save-ops is one; preview's other cases are previews.
    let save_ops: Value = serde_json::from_str(SAVE_OPS).unwrap();
    assert_eq!(
        save_ops["samples"].as_object().unwrap().len(),
        CASES
            .iter()
            .filter(|(label, _)| *label == "save-ops")
            .count()
    );
}

#[test]
fn every_recorded_reply_reads_as_listed() {
    for (label, name) in CASES {
        let case = sample(label, name);
        let (op, expect) = expected(label, name);
        assert_eq!(case["request"]["method"], op.name(), "{name}");
        // The recorded parameters, sent as they are, make the recorded
        // request; a refusal is read from the reply that request got.
        let params = &case["request"]["params"];
        let (_, _, sent) = crate::wire::request(op, params);
        assert_eq!(
            serde_json::from_slice::<Value>(&sent).unwrap(),
            case["request"],
            "{name}"
        );
        let reply = reply_of(&case);
        let reply = reply.as_deref();
        match expect {
            Expect::Refused(refusal) => {
                let failure = match op {
                    Op::CorePersonaRead => {
                        let requested = digest(params["digest"].as_str().unwrap());
                        read_reply(&requested, reply).unwrap_err()
                    }
                    _ => Failure::from_call(op, reply.unwrap_err()),
                };
                assert_eq!(failure, Failure::Refused(refusal), "{name}");
            }
            Expect::List { rows } => {
                assert_eq!(params, &list_params());
                let list = list_reply(reply).unwrap();
                assert!(list.is_complete());
                assert_eq!(list.rows().len(), rows);
            }
            Expect::Read { version } => {
                let requested = digest(params["digest"].as_str().unwrap());
                assert_eq!(params, &read_params(&requested));
                let read = read_reply(&requested, reply).unwrap();
                let recorded = &case["reply"]["result"];
                assert_eq!(read.base().digest(), &requested, "{name}");
                assert_eq!(read.base().version(), version, "{name}");
                assert_eq!(
                    read.base().slot().to_string(),
                    format!(
                        "{}@{}",
                        recorded["name"].as_str().unwrap(),
                        requested.as_str()
                    )
                );
                assert_eq!(Some(read.is_latest()), recorded["latest"].as_bool());
                assert_eq!(
                    read.edited_from(),
                    recorded["edited_from"].as_str(),
                    "{name}"
                );
            }
            Expect::Saved {
                name: new_slug,
                digest: made,
                version,
            } => {
                let write = confirmed_write(label, name);
                assert_eq!(write.op(), op, "{name}");
                assert_eq!(&write.params(), params, "{name}");
                assert_eq!(
                    write_reply(&write, reply),
                    Ok(Confirmed::Saved(Receipt {
                        slot: slot(new_slug, made),
                        version,
                    })),
                    "{name}"
                );
            }
            Expect::Deleted(deleted) => {
                let write = confirmed_write(label, name);
                assert_eq!(write.op(), op, "{name}");
                assert_eq!(&write.params(), params, "{name}");
                assert_eq!(
                    write_reply(&write, reply),
                    Ok(Confirmed::Deleted(digest(deleted))),
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn a_refusal_reads_the_same_through_the_write_reader() {
    // The write reader hands a refusal to the same mapping, whatever write
    // it answers.
    let write = confirmed_write("save-ops", "edit-repoint");
    for name in [
        "stale",
        "slot-ineligible",
        "agent-moving",
        "key-conflict-default",
    ] {
        let case = sample("save-ops", name);
        let reply = reply_of(&case);
        let (_, Expect::Refused(refusal)) = expected("save-ops", name) else {
            unreachable!("{name} is a refusal");
        };
        assert_eq!(
            write_reply(&write, reply.as_deref()),
            Err(Failure::Refused(refusal)),
            "{name}"
        );
    }
}

// --- The list -----------------------------------------------------------------

#[test]
fn the_recorded_list_keeps_every_version_apart() {
    let case = sample("save-ops", "list");
    let list = list_reply(reply_of(&case).as_deref()).unwrap();
    let rows: Vec<(String, u64, bool, &str)> = list
        .rows()
        .iter()
        .map(|row| {
            (
                row.slot().to_string(),
                row.version(),
                row.is_latest(),
                row.title(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (format!("local:persona-forked@{FORKED}"), 1, true, "Triage"),
            (
                format!("local:persona-triage@{TRIAGE_V2}"),
                2,
                false,
                "Triage"
            ),
            (
                format!("local:persona-triage@{TRIAGE_V1}"),
                3,
                true,
                "Triage"
            ),
        ]
    );
    assert!(list.is_complete());
    assert!(list.rows().iter().all(ListRow::is_selectable));
    // Each version is chosen by its own slot; the older triage version is
    // never folded into the latest one.
    let older = list.selectable(&slot("triage", TRIAGE_V2)).unwrap();
    assert_eq!((older.version(), older.is_latest()), (2, false));
    let latest = list.selectable(&slot("triage", TRIAGE_V1)).unwrap();
    assert_eq!((latest.version(), latest.is_latest()), (3, true));
    // A slot is the whole local name and the digest, never the title or the
    // integer version.
    for not_a_slot in [
        "Triage",
        "local:persona-triage@3",
        "local:persona-triage",
        "triage@d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b",
        "Triage@d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b",
    ] {
        assert_eq!(SlotReference::parse(not_a_slot), None, "{not_a_slot}");
    }
}

/// A made-up list row that passes every check.
fn row(name: &str, version_digest: &str, version: u64, latest: bool) -> Value {
    let local = format!("local:persona-{name}");
    json!({
        "created_at_ms": 0,
        "description": "Sorts the inbox.",
        "digest": version_digest,
        "extends": null,
        "forked_from": null,
        "id": local,
        "latest": latest,
        "lineage": "<lineage>",
        "name": local,
        "selectable": true,
        "selector": {"package": local, "version": version_digest},
        "slot": format!("{local}@{version_digest}"),
        "source": {"digest": version_digest, "kind": "local"},
        "title": "Sorter",
        "updated_at_ms": 0,
        "version": version,
    })
}

fn listed(rows: &[Value]) -> Result<PersonaList, Failure> {
    list_reply(Ok(&body_of(json!({"result": {"personas": rows}}))))
}

#[test]
fn a_list_row_is_kept_only_when_every_member_names_one_version() {
    let good = || row("sorter", ALPHA, 1, true);
    let kept_row = row("keeper", BRAVO, 1, true);
    let with = |member: &str, value: Value| {
        let mut row = good();
        row[member] = value;
        row
    };
    let without = |member: &str| {
        let mut row = good();
        row.as_object_mut().unwrap().remove(member);
        row
    };
    let broken = [
        with("id", json!("local:persona-other")),
        with("id", json!("Sorter")),
        with("name", json!("@acme/persona-sorter")),
        with(
            "selector",
            json!({"package": "local:persona-other", "version": ALPHA}),
        ),
        with(
            "selector",
            json!({"package": "local:persona-sorter", "version": CHARLIE}),
        ),
        with("selector", json!(["local:persona-sorter", ALPHA])),
        with("source", json!({"digest": CHARLIE, "kind": "local"})),
        with("source", json!({"digest": ALPHA, "kind": "catalog"})),
        with("source", json!([ALPHA, "local"])),
        with("slot", json!("local:persona-sorter@1")),
        with("slot", json!(format!("Sorter@{ALPHA}"))),
        with("slot", json!(format!("local:persona-other@{ALPHA}"))),
        with("digest", json!(ALPHA.to_uppercase())),
        with("version", json!(0)),
        with("version", json!(-1)),
        with("version", json!("1")),
        with("version", json!(1.5)),
        with("latest", json!("true")),
        without("selectable"),
        without("title"),
        without("version"),
        // A positional array, and things that aren't rows at all.
        json!([
            "local:persona-sorter",
            ALPHA,
            1,
            true,
            true,
            "Sorter",
            "Sorts the inbox."
        ]),
        json!(null),
        json!("local:persona-sorter"),
    ];
    for row in broken {
        for rows in [
            vec![row.clone(), kept_row.clone()],
            vec![kept_row.clone(), row.clone()],
        ] {
            let list = listed(&rows).unwrap();
            assert!(!list.is_complete(), "{row}");
            assert_eq!(list.rows().len(), 1, "{row}");
            assert_eq!(list.rows()[0].slot(), &slot("keeper", BRAVO));
            // The rest of the list is shown, but an incomplete list
            // authorizes no change, even from a row it could read.
            assert_eq!(list.selectable(&slot("keeper", BRAVO)), None);
            assert_eq!(list.selectable(&slot("sorter", ALPHA)), None);
        }
    }
    let list = listed(&[good(), kept_row]).unwrap();
    assert!(list.is_complete());
    assert!(list.selectable(&slot("sorter", ALPHA)).is_some());
}

#[test]
fn a_row_giving_a_member_twice_is_left_out() {
    let good = serde_json::to_string(&row("sorter", ALPHA, 1, true)).unwrap();
    let repeat = |member: &str, again: &str| {
        // A repeated member goes in front of the row's own, so the later
        // value (the good one) is the one an ordinary reader would keep.
        let text = good.replacen('{', &format!("{{\"{member}\":{again},"), 1);
        format!(r#"{{"result":{{"personas":[{text}]}}}}"#)
    };
    let nested = good.replacen(
        r#""selector":{"#,
        &format!(r#""selector":{{"version":"{CHARLIE}","#),
        1,
    );
    for body in [
        repeat("digest", &format!("\"{CHARLIE}\"")),
        repeat("version", "7"),
        repeat("lineage", "\"<other>\""),
        format!(r#"{{"result":{{"personas":[{nested}]}}}}"#),
    ] {
        let list = list_reply(Ok(body.as_bytes())).unwrap();
        assert!(!list.is_complete(), "{body}");
        assert!(list.rows().is_empty(), "{body}");
    }
    let body = format!(r#"{{"result":{{"personas":[{good}]}}}}"#);
    assert!(list_reply(Ok(body.as_bytes())).unwrap().is_complete());
}

#[test]
fn members_a_list_row_adds_are_ignored() {
    let mut extra = row("sorter", ALPHA, 1, true);
    extra["badge"] = json!({"colour": "teal"});
    extra["forked_from"] = json!({"name": "@acme/persona-sorter", "version": "2.0.0"});
    let list = list_reply(Ok(&body_of(json!({
        "result": {"personas": [extra], "next_page": null},
    }))))
    .unwrap();
    assert!(list.is_complete());
    let row = list.selectable(&slot("sorter", ALPHA)).unwrap();
    assert_eq!(
        (row.title(), row.description()),
        ("Sorter", "Sorts the inbox.")
    );
}

#[test]
fn rows_that_contradict_each_other_are_never_selectable_in_either_order() {
    let bystander = row("keeper", CHARLIE, 1, true);
    let conflicts = [
        // One digest listed twice.
        (row("sorter", ALPHA, 1, true), row("sorter", ALPHA, 1, true)),
        (row("sorter", ALPHA, 1, true), row("other", ALPHA, 1, true)),
        // Two digests claiming one name and version.
        (
            row("sorter", ALPHA, 2, true),
            row("sorter", BRAVO, 2, false),
        ),
        // Two latest versions of one name.
        (row("sorter", ALPHA, 1, true), row("sorter", BRAVO, 2, true)),
    ];
    for (first, second) in conflicts {
        for rows in [
            [first.clone(), second.clone(), bystander.clone()],
            [second.clone(), bystander.clone(), first.clone()],
        ] {
            let list = listed(&rows).unwrap();
            assert!(list.is_complete());
            assert_eq!(list.rows().len(), 3);
            for row in list.rows() {
                let involved = row.slot().slug != slug("keeper");
                assert_eq!(row.is_selectable(), !involved, "{first} {second}");
                assert_eq!(list.selectable(row.slot()).is_some(), !involved);
            }
        }
    }
    // Two versions of one name, one of them latest, contradict nothing.
    let list = listed(&[
        row("sorter", ALPHA, 1, false),
        row("sorter", BRAVO, 2, true),
    ])
    .unwrap();
    assert!(list.rows().iter().all(ListRow::is_selectable));
}

#[test]
fn a_row_the_service_holds_back_is_kept_but_never_selected() {
    let mut held = row("sorter", ALPHA, 1, true);
    held["selectable"] = json!(false);
    let list = listed(&[held, row("keeper", BRAVO, 1, true)]).unwrap();
    assert!(list.is_complete());
    assert_eq!(list.rows().len(), 2);
    assert!(!list.rows()[0].is_selectable());
    assert_eq!(list.selectable(&slot("sorter", ALPHA)), None);
    assert!(list.selectable(&slot("keeper", BRAVO)).is_some());
}

#[test]
fn a_failed_list_is_not_an_empty_list() {
    let empty = list_reply(Ok(br#"{"result":{"personas":[]}}"#)).unwrap();
    assert!(empty.is_complete() && empty.rows().is_empty());
    let good = row("sorter", ALPHA, 1, true);
    for body in [
        body_of(json!({"result": {}})),
        body_of(json!({"result": {"personas": {}}})),
        body_of(json!({"result": {"personas": null}})),
        body_of(json!({"result": [[good.clone()]]})),
        body_of(json!([{"result": {"personas": [good.clone()]}}])),
        body_of(json!({"personas": [good.clone()]})),
        body_of(json!({"result": {"personas": [good.clone()]}, "code": "store_error"})),
        br#"{"result":{"personas":[],"personas":[]}}"#.to_vec(),
        b"personas".to_vec(),
    ] {
        assert_eq!(
            list_reply(Ok(&body)),
            Err(Failure::Malformed),
            "{}",
            String::from_utf8_lossy(&body)
        );
    }
    assert_eq!(
        list_reply(Err(&refused("store_busy", None))),
        Err(Failure::Refused(Refusal::Other {
            code: "store_busy".into(),
            detail: None,
        }))
    );
    assert_eq!(
        list_reply(Err(&CallError::OutcomeUnknown("lost".into()))),
        Err(Failure::Unanswered { maybe_sent: true })
    );
}

// --- Reading one version --------------------------------------------------------

/// A made-up `persona.read` reply of the second version of `sorter`, which
/// builds on a Catalog persona and pins it.
fn sorter_read() -> Value {
    json!({
        "body": {
            "capabilities": [{"capability": "acme:inbox/v1", "need": "mandatory"}],
            "extends": "@acme/persona-desk",
            "flows": [],
            "options": [],
            "prompt": "PROMPT.md",
            "skills": [],
        },
        "created_at_ms": 0,
        "digest": BRAVO,
        "edited_from": ALPHA,
        "extends": "@acme/persona-desk",
        "forked_from": null,
        "latest": true,
        "lineage": "<lineage>",
        "message_tool_snapshot": {},
        "name": "local:persona-sorter",
        "prompt": "Sort the inbox by sender.\n",
        "requires": {"packages": {"@acme/persona-desk": "2.1.0"}},
        "summary": "Sorts the inbox.",
        "title": "Sorter",
        "updated_at_ms": 0,
        "version": 2,
    })
}

fn read_of(requested: &str, result: Value) -> Result<KeptVersion, Failure> {
    read_reply(&digest(requested), Ok(&body_of(json!({"result": result}))))
}

#[test]
fn a_read_gives_the_version_it_was_asked_for() {
    let read = read_of(BRAVO, sorter_read()).unwrap();
    assert_eq!(read.base().slot(), slot("sorter", BRAVO));
    assert_eq!(read.base().version(), 2);
    assert_eq!(read.base().prompt(), "Sort the inbox by sender.\n");
    assert_eq!(read.base().body().prompt, "PROMPT.md");
    assert!(read.is_latest());
    assert_eq!(read.edited_from(), Some(ALPHA));
    // Another version's reply, even one of the same persona, is not this one.
    assert_eq!(read_of(ALPHA, sorter_read()), Err(Failure::Malformed));
    assert_eq!(read_of(CHARLIE, sorter_read()), Err(Failure::Malformed));
}

#[test]
fn a_read_whose_two_bases_disagree_is_malformed() {
    let read = |top: Option<Value>, body: Option<Value>| {
        let mut reply = sorter_read();
        match top {
            Some(top) => reply["extends"] = top,
            None => {
                reply.as_object_mut().unwrap().remove("extends");
            }
        }
        match body {
            Some(body) => reply["body"]["extends"] = body,
            None => {
                reply["body"].as_object_mut().unwrap().remove("extends");
            }
        }
        reply["requires"] = json!({"packages": {}});
        read_of(BRAVO, reply)
    };
    // Agreeing: no base (null beside the body, absent in it), the built-in
    // base, or one Catalog base.
    assert!(read(Some(json!(null)), None).is_ok());
    assert!(read(Some(json!("base")), Some(json!("base"))).is_ok());
    assert!(
        read(
            Some(json!("@acme/persona-desk")),
            Some(json!("@acme/persona-desk"))
        )
        .is_ok()
    );
    for (top, body) in [
        (Some(json!(null)), Some(json!("base"))),
        (Some(json!("base")), None),
        (Some(json!("@acme/persona-desk")), None),
        (Some(json!("@acme/persona-desk")), Some(json!("base"))),
        (
            Some(json!("@acme/persona-desk")),
            Some(json!("@acme/persona-chair")),
        ),
        // Absent beside the body is not the same as null.
        (None, None),
        // A private persona is never a base.
        (
            Some(json!("local:persona-sorter")),
            Some(json!("local:persona-sorter")),
        ),
    ] {
        assert_eq!(
            read(top.clone(), body.clone()),
            Err(Failure::Malformed),
            "{top:?} {body:?}"
        );
    }
}

#[test]
fn a_read_that_cant_be_edited_exactly_gives_no_version_to_edit() {
    let broken = |change: &dyn Fn(&mut Value)| {
        let mut reply = sorter_read();
        change(&mut reply);
        reply
    };
    for reply in [
        // An editable entry as a positional array.
        broken(&|reply| reply["body"]["capabilities"] = json!([["acme:inbox/v1", "mandatory"]])),
        // An entry with a member the editor doesn't know.
        broken(&|reply| reply["body"]["capabilities"][0]["grant"] = json!(true)),
        // A pin that isn't one exact version.
        broken(&|reply| reply["requires"]["packages"]["@acme/persona-desk"] = json!("^2.1.0")),
        // The predecessor member missing rather than null.
        broken(&|reply| {
            reply.as_object_mut().unwrap().remove("edited_from");
        }),
        broken(&|reply| reply["name"] = json!("@acme/persona-sorter")),
        broken(&|reply| reply["version"] = json!(0)),
        broken(&|reply| reply["latest"] = json!(null)),
    ] {
        assert_eq!(
            read_of(BRAVO, reply.clone()),
            Err(Failure::Malformed),
            "{reply}"
        );
    }
    // Two versions under one package: the read can't be decoded, so there is
    // no version to draft an edit against and nothing to send.
    let text = serde_json::to_string(&json!({"result": sorter_read()})).unwrap();
    let twice = text.replacen(
        r#""@acme/persona-desk":"2.1.0""#,
        r#""@acme/persona-desk":"2.1.0","@acme/persona-desk":"2.2.0""#,
        1,
    );
    assert_ne!(twice, text);
    assert_eq!(
        read_reply(&digest(BRAVO), Ok(twice.as_bytes())),
        Err(Failure::Malformed)
    );
    // A positional array for the whole reply is not one either.
    assert_eq!(
        read_reply(
            &digest(BRAVO),
            Ok(&body_of(json!({"result": [sorter_read()]})))
        ),
        Err(Failure::Malformed)
    );
}

#[test]
fn the_survivor_of_a_deleted_predecessor_keeps_its_own_identity() {
    // Version 2 of `sorter` was edited from version 1; version 1 is then
    // deleted by its digest, and version 2 survives with no predecessor.
    let delete = Write::Delete(Delete::new(digest(ALPHA), key("drop-first")));
    assert_eq!(
        write_reply(&delete, Ok(&body_of(json!({"result": {"digest": ALPHA}})))),
        Ok(Confirmed::Deleted(digest(ALPHA)))
    );
    let mut survivor = sorter_read();
    survivor["edited_from"] = json!(null);
    let read = read_of(BRAVO, survivor).unwrap();
    assert_eq!(read.edited_from(), None);
    assert_eq!(read.base().slot(), slot("sorter", BRAVO));
    assert_eq!(read.base().version(), 2);
    assert!(read.is_latest());
    let list = listed(&[row("sorter", BRAVO, 2, true)]).unwrap();
    let row = list.selectable(&read.base().slot()).unwrap();
    assert_eq!((row.version(), row.is_latest()), (2, true));
    // The deleted version is gone from the list, not replaced by the
    // survivor under its slot.
    assert_eq!(list.selectable(&slot("sorter", ALPHA)), None);
    // Its read is refused, echoing the digest as data.
    assert_eq!(
        read_reply(
            &digest(ALPHA),
            Err(&refused(
                "private_persona_missing",
                Some(json!({"digest": ALPHA}))
            ))
        ),
        Err(Failure::Refused(Refusal::PrivateMissing {
            digest: ALPHA.into()
        }))
    );
}

#[test]
fn a_refusals_echoed_values_stay_data() {
    // `absent` is no digest, but the refusal still reads: the echo is the
    // service's, and nothing is chosen or sent from it.
    let case = sample("preview", "missing-digest");
    assert_eq!(
        Failure::from_call(Op::CorePersonaPreview, &reply_of(&case).unwrap_err()),
        Failure::Refused(Refusal::PrivateMissing {
            digest: "absent".into()
        })
    );
    assert_eq!(
        read_reply(
            &digest(ALPHA),
            Err(&refused(
                "private_persona_missing",
                Some(json!({"digest": "absent"}))
            ))
        ),
        Err(Failure::Refused(Refusal::PrivateMissing {
            digest: "absent".into()
        }))
    );
}

// --- Write answers ----------------------------------------------------------------

/// A made-up kept version: the third of `sorter`, with digest `CHARLIE`.
fn sorter_v3() -> LoadedBase {
    LoadedBase {
        slug: slug("sorter"),
        digest: digest(CHARLIE),
        version: 3,
        content: Content {
            body: serde_json::from_value::<Body>(json!({
                "capabilities": [],
                "flows": [],
                "options": [],
                "prompt": "prompt.md",
                "skills": [],
            }))
            .unwrap(),
            prompt: "Sort the inbox.\n".into(),
            requires: serde_json::from_value::<Requires>(json!({"packages": {}})).unwrap(),
            summary: "Sorts the inbox.".into(),
            title: "Sorter".into(),
        },
    }
}

fn sorter_edit(prompt: &str, request_key: &str) -> Write {
    let base = sorter_v3();
    let mut draft = EditDraft::of(&base);
    draft.prompt = prompt.into();
    edit(&base, &draft, request_key)
}

fn receipt(name: &str, made: &str, version: u64) -> Vec<u8> {
    body_of(json!({"result": {
        "digest": made,
        "name": format!("local:persona-{name}"),
        "version": version,
    }}))
}

fn confirms(write: &Write, body: &[u8]) -> bool {
    match write_reply(write, Ok(body)) {
        Ok(_) => true,
        Err(Failure::Malformed) => false,
        Err(other) => panic!("a success body read as {other:?}"),
    }
}

#[test]
fn an_edit_is_confirmed_only_by_a_receipt_it_could_have_made() {
    let changed = sorter_edit("Sort the inbox by sender.\n", "sort-sender");
    let unchanged = sorter_edit("Sort the inbox.\n", "sort-same");
    let Write::Edit(same) = &unchanged else {
        unreachable!()
    };
    assert!(same.is_unchanged());

    // A new digest above the edited version, including an earlier text's
    // digest made again.
    assert!(confirms(&changed, &receipt("sorter", BRAVO, 4)));
    assert!(confirms(&changed, &receipt("sorter", ALPHA, 4)));
    assert!(confirms(&changed, &receipt("sorter", BRAVO, 9)));
    // The edited version itself, only for an edit that changes nothing.
    assert!(confirms(&unchanged, &receipt("sorter", CHARLIE, 3)));
    assert!(!confirms(&changed, &receipt("sorter", CHARLIE, 3)));

    for (name, made, version) in [
        // The same name's first version against an edit of the third.
        ("sorter", ALPHA, 1),
        // A changed digest at the edited version, or below it.
        ("sorter", BRAVO, 3),
        ("sorter", BRAVO, 2),
        // The edited digest at a higher version.
        ("sorter", CHARLIE, 4),
        // Another persona.
        ("keeper", BRAVO, 4),
    ] {
        assert!(
            !confirms(&changed, &receipt(name, made, version)),
            "{name} {version}"
        );
        assert!(
            !confirms(&unchanged, &receipt(name, made, version)),
            "{name} {version}"
        );
    }
}

#[test]
fn the_recorded_unchanged_and_edit_back_receipts_confirm_only_their_own_edits() {
    let reply = |name: &str| reply_of(&sample("save-ops", name)).unwrap();
    let unchanged = confirmed_write("save-ops", "unchanged-edit");
    let repoint = confirmed_write("save-ops", "edit-repoint");
    let back = confirmed_write("save-ops", "edit-back");
    assert!(confirms(&unchanged, &reply("unchanged-edit")));
    assert!(confirms(&back, &reply("edit-back")));
    assert!(confirms(&repoint, &reply("edit-repoint")));
    // The unchanged edit's receipt (the edited version itself) can't answer
    // an edit that changed the prompt.
    assert!(!confirms(&repoint, &reply("unchanged-edit")));
    // Version 3 with the first digest answers the edit of version 2, not
    // the edit of version 1.
    assert!(!confirms(&repoint, &reply("edit-back")));
    assert!(!confirms(&unchanged, &reply("edit-back")));
}

#[test]
fn a_new_persona_is_confirmed_only_as_its_slugs_first_version() {
    let made = create(
        FlatDraft {
            slug: slug("sorter"),
            ..triage("Sort the inbox.\n")
        },
        "new-sorter",
    );
    let private = Write::Fork(Fork::private(
        slug("sorter-copy"),
        digest(ALPHA),
        None,
        key("copy-sorter"),
    ));
    let catalog = catalog_fork(
        "desk-copy",
        "@acme/persona-desk",
        "2.1.0",
        None,
        "copy-desk",
    );
    for (write, name) in [
        (&made, "sorter"),
        (&private, "sorter-copy"),
        (&catalog, "desk-copy"),
    ] {
        assert!(confirms(write, &receipt(name, BRAVO, 1)), "{name}");
        assert!(!confirms(write, &receipt(name, BRAVO, 2)), "{name}");
        assert!(!confirms(write, &receipt("keeper", BRAVO, 1)), "{name}");
    }
    // The recorded create and fork receipts, above version 1, confirm
    // nothing.
    let mut late = sample("save-ops", "fork-private")["reply"].clone();
    late["result"]["version"] = json!(2);
    let fork = confirmed_write("save-ops", "fork-private");
    assert!(!confirms(&fork, &body_of(late)));
    let mut late = sample("save-ops", "create")["reply"].clone();
    late["result"]["version"] = json!(2);
    let first = confirmed_write("save-ops", "create");
    assert!(!confirms(&first, &body_of(late)));
}

#[test]
fn a_write_reply_that_isnt_a_well_formed_receipt_leaves_the_write_unresolved() {
    let write = sorter_edit("Sort the inbox by sender.\n", "sort-sender");
    let good = format!(r#"{{"digest":"{BRAVO}","name":"local:persona-sorter","version":4}}"#);
    assert!(confirms(
        &write,
        format!(r#"{{"result":{good}}}"#).as_bytes()
    ));
    for body in [
        // Raw bytes, and a body that is the receipt without its envelope.
        BRAVO.to_owned(),
        good.clone(),
        // A sequence, and a result that is one.
        format!("[{{\"result\":{good}}}]"),
        format!(r#"{{"result":[{good}]}}"#),
        format!(r#"{{"result":["{BRAVO}","local:persona-sorter",4]}}"#),
        // A result beside a refusal.
        format!(r#"{{"result":{good},"code":"store_error"}}"#),
        format!(r#"{{"code":"persona_edit_stale","result":{good}}}"#),
        format!(r#"{{"result":{good},"error":{{}}}}"#),
        // Identity members that contradict each other or aren't a private
        // persona's.
        format!(
            r#"{{"result":{{"digest":"{BRAVO}","name":"local:persona-sorter","slot":"local:persona-keeper@{BRAVO}","version":4}}}}"#
        ),
        format!(r#"{{"result":{{"digest":"{BRAVO}","name":"@acme/persona-sorter","version":4}}}}"#),
        format!(r#"{{"result":{{"digest":"{BRAVO}","name":"local:persona-sorter","version":0}}}}"#),
        format!(
            r#"{{"result":{{"digest":"{BRAVO}","name":"local:persona-sorter","version":"4"}}}}"#
        ),
        format!(r#"{{"result":{{"digest":"{BRAVO}","name":"local:persona-sorter"}}}}"#),
        format!(
            r#"{{"result":{{"digest":"{}","name":"local:persona-sorter","version":4}}}}"#,
            BRAVO.to_uppercase()
        ),
        // An identity member given twice, whichever comes last.
        format!(
            r#"{{"result":{{"digest":"{CHARLIE}","digest":"{BRAVO}","name":"local:persona-sorter","version":4}}}}"#
        ),
        format!(
            r#"{{"result":{{"digest":"{BRAVO}","name":"local:persona-sorter","name":"local:persona-sorter","version":4}}}}"#
        ),
        format!(
            r#"{{"result":{{"digest":"{BRAVO}","name":"local:persona-sorter","version":4,"version":4}}}}"#
        ),
        String::new(),
    ] {
        assert_eq!(
            write_reply(&write, Ok(body.as_bytes())),
            Err(Failure::Malformed),
            "{body}"
        );
    }
}

#[test]
fn a_delete_is_confirmed_only_for_the_version_it_named() {
    let delete = Write::Delete(Delete::new(digest(ALPHA), key("drop-first")));
    let deleted = |result: Value| write_reply(&delete, Ok(&body_of(json!({"result": result}))));
    assert_eq!(
        deleted(json!({"digest": ALPHA})),
        Ok(Confirmed::Deleted(digest(ALPHA)))
    );
    for result in [
        json!({"digest": BRAVO}),
        json!({"digest": ALPHA, "name": "local:persona-sorter"}),
        json!({"digest": ALPHA.to_uppercase()}),
        json!({}),
        json!([ALPHA]),
    ] {
        assert_eq!(deleted(result.clone()), Err(Failure::Malformed), "{result}");
    }
    // A save's receipt doesn't answer a delete.
    assert_eq!(
        write_reply(&delete, Ok(&receipt("sorter", ALPHA, 1))),
        Err(Failure::Malformed)
    );
    let twice = format!(r#"{{"result":{{"digest":"{ALPHA}","digest":"{ALPHA}"}}}}"#);
    assert_eq!(
        write_reply(&delete, Ok(twice.as_bytes())),
        Err(Failure::Malformed)
    );
}

#[test]
fn a_write_with_no_answer_is_unsent_only_on_the_transports_word() {
    let write = sorter_edit("Sort the inbox by sender.\n", "sort-sender");
    assert_eq!(
        write_reply(&write, Err(&CallError::OutcomeUnknown("lost".into()))),
        Err(Failure::Unanswered { maybe_sent: true })
    );
    let never_left = CallError::from(subc_protocol::FrameBuildError::BodyExceedsMax {
        body_len: 2,
        max: 1,
    });
    assert_eq!(
        write_reply(&write, Err(&never_left)),
        Err(Failure::Unanswered { maybe_sent: false })
    );
}

// --- Replays, keys and refusals -------------------------------------------------

#[test]
fn an_identical_replay_is_the_same_bytes_and_the_same_receipt_confirms_it() {
    let sorter = || {
        create(
            FlatDraft {
                slug: slug("sorter"),
                ..triage("Sort the inbox.\n")
            },
            "new-sorter",
        )
    };
    let edited = || sorter_edit("Sort the inbox by sender.\n", "sort-sender");
    let dropped = || Write::Delete(Delete::new(digest(ALPHA), key("drop-first")));
    for (first, again, answer) in [
        (sorter(), sorter(), receipt("sorter", ALPHA, 1)),
        (edited(), edited(), receipt("sorter", BRAVO, 4)),
        (
            dropped(),
            dropped(),
            body_of(json!({"result": {"digest": ALPHA}})),
        ),
    ] {
        assert_eq!(first, again);
        assert_eq!(first.body(), again.body());
        assert_eq!(first.key(), again.key());
        // The service answers a replay of a write it made with that write's
        // receipt, which confirms the replay exactly as it did the first.
        assert_eq!(
            write_reply(&first, Ok(&answer)),
            write_reply(&again, Ok(&answer))
        );
        assert!(write_reply(&again, Ok(&answer)).is_ok());
    }
    // As recorded: the replayed create got the first create's receipt.
    assert_eq!(
        sample("save-ops", "create")["reply"],
        sample("save-ops", "replay-create")["reply"]
    );
}

#[test]
fn a_conflicting_key_is_not_a_stale_edit() {
    // The same key on a write with other details is refused as a conflict,
    // with no detail; a stale edit names the latest version instead.
    let first = sorter_edit("Sort the inbox by sender.\n", "sort-sender");
    let other = sorter_edit("Sort the inbox by date.\n", "sort-sender");
    assert_eq!(first.key(), other.key());
    assert_ne!(first.body(), other.body());
    let conflict = write_reply(&other, Err(&refused("request_key_conflict", None)));
    assert_eq!(conflict, Err(Failure::Refused(Refusal::RequestKeyConflict)));
    let stale = write_reply(
        &first,
        Err(&refused(
            "persona_edit_stale",
            Some(json!({"digest": CHARLIE, "latest_digest": BRAVO, "latest_version": 4})),
        )),
    );
    assert_eq!(
        stale,
        Err(Failure::Refused(Refusal::EditStale {
            digest: CHARLIE.into(),
            latest_digest: BRAVO.into(),
            latest_version: 4,
        }))
    );
    assert_ne!(conflict, stale);
    // As recorded: the titled fork reused the untitled fork's key and was
    // refused, while the untitled one was saved.
    let titled = sample("save-ops", "key-conflict-default");
    let plain = sample("save-ops", "fork-private");
    assert_eq!(
        titled["request"]["params"]["request_key"],
        plain["request"]["params"]["request_key"]
    );
    assert_eq!(
        Failure::from_call(Op::CorePersonaSave, &reply_of(&titled).unwrap_err()),
        Failure::Refused(Refusal::RequestKeyConflict)
    );
}

#[test]
fn a_fork_is_confirmed_as_its_new_slug_with_or_without_a_title() {
    let untitled = catalog_fork(
        "desk-copy",
        "@acme/persona-desk",
        "2.1.0",
        None,
        "copy-desk",
    );
    let titled = catalog_fork(
        "desk-copy",
        "@acme/persona-desk",
        "2.1.0",
        Some("Front desk"),
        "copy-desk-titled",
    );
    assert_ne!(untitled.params(), titled.params());
    assert_eq!(untitled.params().get("title"), None);
    assert_eq!(titled.params()["title"], "Front desk");
    let made = receipt("desk-copy", BRAVO, 1);
    for fork in [&untitled, &titled] {
        assert_eq!(
            write_reply(fork, Ok(&made)),
            Ok(Confirmed::Saved(Receipt {
                slot: slot("desk-copy", BRAVO),
                version: 1,
            }))
        );
    }
    // A fork names a new persona: the receipt of its source is not one.
    let private = Write::Fork(Fork::private(
        slug("sorter-copy"),
        digest(CHARLIE),
        None,
        key("copy-sorter"),
    ));
    assert!(!confirms(&private, &receipt("sorter", CHARLIE, 1)));
    assert!(confirms(&private, &receipt("sorter-copy", ALPHA, 1)));
}

#[test]
fn a_missing_dependency_and_a_taken_name_are_refusals_with_typed_details() {
    let fork = catalog_fork(
        "desk-copy",
        "@acme/persona-desk",
        "2.1.0",
        None,
        "copy-desk",
    );
    assert_eq!(
        write_reply(
            &fork,
            Err(&refused(
                "persona_dependency_missing",
                Some(json!({"package": "@acme/persona-desk", "version": "2.1.0"})),
            ))
        ),
        Err(Failure::Refused(Refusal::DependencyMissing {
            package: "@acme/persona-desk".into(),
            version: Some("2.1.0".into()),
        }))
    );
    let again = create(
        FlatDraft {
            slug: slug("sorter"),
            ..triage("Sort the inbox again.\n")
        },
        "sorter-again",
    );
    assert_eq!(
        write_reply(
            &again,
            Err(&refused(
                "persona_name_taken",
                Some(json!({"name": "local:persona-sorter"})),
            ))
        ),
        Err(Failure::Refused(Refusal::NameTaken {
            name: "local:persona-sorter".into()
        }))
    );
    // Slot indices in the in-use and slot refusals are integers.
    assert_eq!(
        write_reply(
            &Write::Delete(Delete::new(digest(ALPHA), key("drop-first"))),
            Err(&refused(
                "persona_in_use",
                Some(json!({"agents": [], "slots": [1, 4]})),
            ))
        ),
        Err(Failure::Refused(Refusal::InUse {
            agents: vec![],
            slots: vec![1, 4],
        }))
    );
    assert_eq!(
        write_reply(
            &sorter_edit("Sort the inbox by sender.\n", "sort-sender"),
            Err(&refused(
                "persona_slot_ineligible",
                Some(json!({"slots": ["1"]})),
            ))
        ),
        Err(Failure::Refused(Refusal::Malformed {
            code: "persona_slot_ineligible".into()
        }))
    );
}

// --- A persona that takes over updates of the persona it builds on -----------

/// A case of the set that has them.
fn renewal(name: &str) -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/persona-authoring-v1.6/save-ops.json"
    ))
    .unwrap();
    let case = samples["samples"][name].clone();
    assert!(case.is_object(), "{name}");
    case
}

#[test]
fn a_version_the_service_made_reads_as_any_other_and_names_the_base_it_took() {
    let mut case = renewal("read-renewed");
    let asked = digest(case["request"]["params"]["digest"].as_str().unwrap());
    let kept = read_reply(&asked, reply_of(&case).as_deref()).unwrap();
    assert_eq!(kept.base().version, 2);
    assert!(kept.is_latest());
    let sent = case["reply"]["result"]["requires"].clone();
    assert_eq!(serde_json::to_value(&kept.base().requires).unwrap(), sent);
    let (package, version) = kept.renewed_with().unwrap();
    assert_eq!(package.as_str(), "@fixture/persona-coach");
    assert_eq!(version.as_str(), "1.1.0");

    // Left out, or anything but true, the member claims nothing and the
    // version still reads.
    let result = case["reply"]["result"].as_object_mut().unwrap();
    result.remove("renewed");
    let mut replies = vec![case.clone()];
    for unclear in [json!(false), json!(null), json!("yes")] {
        let mut other = case.clone();
        other["reply"]["result"]["renewed"] = unclear;
        replies.push(other);
    }
    for reply in replies {
        let kept = read_reply(&asked, reply_of(&reply).as_deref()).unwrap();
        assert_eq!(kept.renewed_with(), None);
    }
}

#[test]
fn a_list_with_waiting_updates_reads_whole() {
    let case = renewal("list-after-base-updates");
    let list = list_reply(reply_of(&case).as_deref()).unwrap();
    let sent = case["reply"]["result"]["personas"].as_array().unwrap();
    assert!(sent.iter().any(|row| row.get("update").is_some()));
    assert!(sent.iter().any(|row| row["renewed"] == json!(true)));
    assert!(list.is_complete());
    assert_eq!(list.rows().len(), sent.len());
    for (row, sent) in list.rows().iter().zip(sent) {
        assert_eq!(row.is_renewed(), sent.get("renewed").is_some());
        assert_eq!(row.update().is_some(), sent.get("update").is_some());
    }
    // Only what the service made by itself after a version leaves an edit of
    // that version standing.
    let followed: Vec<_> = list
        .rows()
        .iter()
        .filter_map(|row| Some((row.slot().slug.as_str(), list.renewed_since(row)?.version())))
        .collect();
    assert_eq!(followed, [("my-coach", 2)]);
    let update = list.rows().iter().find_map(ListRow::update).unwrap();
    assert_eq!(update.package.as_str(), "@fixture/persona-guide");
    assert_eq!(update.from.as_str(), "1.0.0");
    assert_eq!(update.to.as_str(), "2.0.0");
    assert_eq!(update.reason, WaitsBecause::MajorVersion);
}

/// What a row says of an update only adds a line: whatever is wrong with it
/// costs that line, and the row stays one the person can edit.
#[test]
fn an_update_that_cant_be_read_is_left_out_and_its_row_stays() {
    let row = |member: &str, value: Value| {
        let mut row = row("triage", ALPHA, 1, true);
        row[member] = value;
        let list = listed(&[row]).unwrap();
        assert!(list.is_complete(), "{member}");
        assert!(list.selectable(&slot("triage", ALPHA)).is_some());
        list.rows()[0].clone()
    };
    let whole = json!({
        "package": "@example/persona-guide", "from": "1.0.0", "to": "2.0.0",
        "reason": "persona_option_changed", "added_later": true,
    });
    let update = row("update", whole.clone()).update().cloned().unwrap();
    assert_eq!(
        update.reason,
        WaitsBecause::Other("persona_option_changed".into())
    );
    let mut unreadable = vec![json!(null), json!("2.0.0"), json!([])];
    for (member, value) in [
        ("package", json!("persona-guide")),
        ("from", json!("^1.0.0")),
        ("to", json!(2)),
        ("reason", json!(null)),
    ] {
        let mut other = whole.clone();
        other[member] = value;
        unreadable.push(other);
        let mut without = whole.clone();
        without.as_object_mut().unwrap().remove(member);
        unreadable.push(without);
    }
    for update in unreadable {
        assert_eq!(row("update", update.clone()).update(), None, "{update}");
    }
    assert!(row("renewed", json!(true)).is_renewed());
    for unclear in [json!(false), json!(null), json!("yes")] {
        assert!(!row("renewed", unclear).is_renewed());
    }
}

#[test]
fn an_edit_opened_before_an_update_still_saves() {
    // The version the edit was opened on isn't recorded: it is the one the
    // service made, a version earlier and on the earlier base.
    let mut opened = renewal("read-renewed");
    let case = renewal("edit-opened-before-renewal");
    let asked = case["request"]["params"]["digest"].clone();
    let read = opened["reply"]["result"].as_object_mut().unwrap();
    read.remove("renewed").unwrap();
    read.insert("digest".into(), asked.clone());
    read.insert("edited_from".into(), Value::Null);
    read.insert("version".into(), json!(1));
    read.insert(
        "requires".into(),
        case["request"]["params"]["requires"].clone(),
    );
    let base = read_reply(
        &digest(asked.as_str().unwrap()),
        reply_of(&opened).as_deref(),
    )
    .unwrap()
    .into_base();
    let mut draft = EditDraft::of(&base);
    draft.prompt = "Speak slowly.\n".into();
    let write = edit(&base, &draft, "after-renewal");
    // The version jumps by two: the service's own update stands between.
    let confirmed = write_reply(&write, reply_of(&case).as_deref());
    let Ok(Confirmed::Saved(receipt)) = confirmed else {
        panic!("{confirmed:?}");
    };
    assert_eq!((base.version(), receipt.version()), (1, 3));
}

/// The recorded lookups of one save: before the service had it, and after.
#[test]
fn a_recorded_lookup_says_whether_the_save_was_made() {
    let absent = renewal("request-status-not-recorded");
    let made = renewal("request-status-after-save");
    assert_eq!(made["request"], absent["request"]);
    let asked = &made["request"]["params"]["params"];
    let text = |member: &str| asked[member].as_str().unwrap().to_owned();
    let draft = FlatDraft {
        capabilities: vec![],
        extends: None,
        flows: vec![],
        options: vec![],
        prompt: text("prompt"),
        skills: vec![],
        slug: slug(&text("slug")),
        summary: text("summary"),
        title: text("title"),
    };
    let request_key = key(&text("request_key"));
    let write = Write::Create(Create::new(draft, None, request_key).unwrap());
    assert_eq!(request_status_params(&write), made["request"]["params"]);
    assert_eq!(
        request_status_reply(&write, reply_of(&absent).as_deref()),
        Ok(Recorded::Nothing)
    );
    let Ok(Recorded::Made(Confirmed::Saved(receipt))) =
        request_status_reply(&write, reply_of(&made).as_deref())
    else {
        panic!("the receipt confirms the save");
    };
    assert_eq!(receipt.version(), 1);
}
