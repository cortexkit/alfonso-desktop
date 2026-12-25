//! Who uses a private persona (`used_by`): the v1.2 recordings that
//! carry it replayed through the production readers, the earlier
//! recordings that don't, and made-up rows for the shapes the recordings
//! don't hold. The made-up Fonso ids and names are fictional.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{Digest, Failure, SlotReference, Slug};
use super::*;

const TAGGED: &str = fixture!("persona-authoring-v1.1/save-ops.json");
const V12: &str = fixture!("persona-authoring-v1.2/save-ops.json");
const V12_EDITOR: &str = fixture!("persona-authoring-v1.2/editor-contract.json");

const TRIAGE_V1: &str = "d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b";
const TRIAGE_V2: &str = "623dbcf3733a221952c4f6d35218d1267c553809faf8bd6f7b45fd6dc38e9830";
const FORKED: &str = "ec31cf8c90147f6d58f8feda590622b8f5a952063616d01289b2bd60c4d0bfc7";
const UNUSED: &str = "53c24a7563e848d49a1ac06688182f80885039925365e45734b187c135a65847";

/// The v1.2 cases the earlier recordings don't hold, or hold with
/// another reply. Every other v1.2 case is the same request and reply
/// as the earlier recordings, which the other replay tests read.
const CHANGED: [&str; 6] = [
    "create-unused",
    "list",
    "read",
    "read-catalog-fork",
    "read-edited",
    "read-in-use",
];

fn sample(file: &str, name: &str) -> Value {
    let samples: Value = serde_json::from_str(file).unwrap();
    samples["samples"][name].clone()
}

fn digest(digest: &str) -> Digest {
    Digest::parse(digest).unwrap()
}

fn slot(name: &str, version_digest: &str) -> SlotReference {
    SlotReference {
        slug: Slug::parse(name).unwrap(),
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

fn list_of(case: &Value) -> Result<PersonaList, Failure> {
    list_reply(reply_of(case).as_deref())
}

fn read_of(case: &Value) -> Result<KeptVersion, Failure> {
    let requested = digest(case["request"]["params"]["digest"].as_str().unwrap());
    read_reply(&requested, reply_of(case).as_deref())
}

/// The recorded list with `change` made to its `index`th row.
fn list_with(index: usize, change: impl FnOnce(&mut Value)) -> Result<PersonaList, Failure> {
    let mut case = sample(V12, "list");
    change(&mut case["reply"]["result"]["personas"][index]);
    list_of(&case)
}

/// The recorded `read-in-use` with `change` made to its reply.
fn read_with(change: impl FnOnce(&mut Value)) -> Result<KeptVersion, Failure> {
    let mut case = sample(V12, "read-in-use");
    change(&mut case["reply"]["result"]);
    read_of(&case)
}

fn used_by(value: Value) -> UsedBy {
    serde_json::from_value(value).unwrap()
}

/// Each row of a list: its slot, its version and its USED BY words.
fn lines(list: &PersonaList) -> Vec<(String, u64, Option<String>)> {
    list.rows()
        .iter()
        .map(|row| (row.slot().to_string(), row.version(), row.used_by_line()))
        .collect()
}

// --- The recordings -------------------------------------------------------------

#[test]
fn only_the_cases_replayed_here_differ_from_the_earlier_recordings() {
    let tagged: Value = serde_json::from_str(TAGGED).unwrap();
    let pretag: Value = serde_json::from_str(V12).unwrap();
    let tagged = tagged["samples"].as_object().unwrap();
    let pretag = pretag["samples"].as_object().unwrap();
    assert!(tagged.keys().all(|name| pretag.contains_key(name)));
    let differ: Vec<&str> = pretag
        .iter()
        .filter(|(name, case)| tagged.get(*name) != Some(*case))
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(differ, CHANGED);
}

#[test]
fn the_recorded_list_says_who_uses_each_version() {
    let list = list_of(&sample(V12, "list")).unwrap();
    assert!(list.is_complete());
    assert!(list.rows().iter().all(ListRow::is_selectable));
    assert_eq!(
        lines(&list),
        [
            (
                format!("local:persona-forked@{FORKED}"),
                1,
                Some("Quick-session slot 1".to_owned()),
            ),
            // The older version's row names the users of the newer one,
            // each with the version it uses.
            (
                format!("local:persona-triage@{TRIAGE_V2}"),
                2,
                Some(
                    "Alpha (version 3), quick-session slot 0 (version 3) and \
                     quick-session slot 2 (version 3)"
                        .to_owned()
                ),
            ),
            (
                format!("local:persona-triage@{TRIAGE_V1}"),
                3,
                Some("Alpha, quick-session slot 0 and quick-session slot 2".to_owned()),
            ),
            (
                format!("local:persona-unused@{UNUSED}"),
                1,
                Some("Not used".to_owned()),
            ),
        ]
    );
    let older = list.selectable(&slot("triage", TRIAGE_V2)).unwrap();
    let users = older.used_by().unwrap();
    let agents: Vec<_> = users
        .agents()
        .iter()
        .map(|agent| (agent.agent_id(), agent.name(), agent.version()))
        .collect();
    assert_eq!(agents, [("authoring-alpha", Some("Alpha"), 3)]);
    let slots: Vec<_> = users
        .slots()
        .iter()
        .map(|slot| (slot.slot(), slot.version()))
        .collect();
    assert_eq!(slots, [(0, 3), (2, 3)]);
    // Present but empty: known to be used by nothing.
    let unused = list.selectable(&slot("unused", UNUSED)).unwrap();
    assert!(unused.used_by().unwrap().is_empty());
}

#[test]
fn the_recorded_reads_say_who_uses_the_persona() {
    let in_use = read_of(&sample(V12, "read-in-use")).unwrap();
    assert_eq!(in_use.base().digest(), &digest(TRIAGE_V1));
    assert_eq!(in_use.base().version(), 1);
    let users = in_use.used_by().unwrap();
    let agents: Vec<_> = users
        .agents()
        .iter()
        .map(|agent| (agent.agent_id(), agent.name(), agent.version()))
        .collect();
    assert_eq!(agents, [("authoring-alpha", Some("Alpha"), 1)]);
    let slots: Vec<_> = users
        .slots()
        .iter()
        .map(|slot| (slot.slot(), slot.version()))
        .collect();
    assert_eq!(slots, [(0, 1), (2, 1)]);
    assert_eq!(
        in_use.used_by_line().as_deref(),
        Some("Alpha, quick-session slot 0 and quick-session slot 2")
    );

    for (file, name, version, line) in [
        (V12, "read", 1, "Not used"),
        (V12, "read-catalog-fork", 1, "Not used"),
        (
            V12,
            "read-edited",
            2,
            "Alpha, quick-session slot 0 and quick-session slot 2",
        ),
        (V12_EDITOR, "create-read", 1, "Not used"),
        (V12_EDITOR, "read-surviving-lineage", 2, "Not used"),
    ] {
        let read = read_of(&sample(file, name)).unwrap();
        assert_eq!(read.base().version(), version, "{name}");
        assert_eq!(read.used_by_line().as_deref(), Some(line), "{name}");
    }
}

#[test]
fn the_recorded_unused_persona_is_confirmed_as_its_slugs_first_version() {
    let case = sample(V12, "create-unused");
    let draft = FlatDraft {
        capabilities: vec![],
        extends: None,
        flows: vec![],
        options: vec![],
        prompt: "Nobody uses this yet.\n".into(),
        skills: vec![],
        slug: Slug::parse("unused").unwrap(),
        summary: "Triage requests.".into(),
        title: "Triage".into(),
    };
    let write =
        Write::Create(Create::new(draft, None, RequestKey::new("unused").unwrap()).unwrap());
    assert_eq!(write.params(), case["request"]["params"]);
    assert_eq!(
        write_reply(&write, reply_of(&case).as_deref()),
        Ok(Confirmed::Saved(Receipt {
            slot: slot("unused", UNUSED),
            version: 1,
        }))
    );
}

#[test]
fn the_earlier_recordings_read_with_who_uses_it_unknown() {
    let list = list_of(&sample(TAGGED, "list")).unwrap();
    assert!(list.is_complete());
    assert_eq!(list.rows().len(), 3);
    for row in list.rows() {
        assert_eq!(row.used_by(), None);
        assert_eq!(row.used_by_line(), None);
    }
    for name in ["read", "read-catalog-fork", "read-edited"] {
        let read = read_of(&sample(TAGGED, name)).unwrap();
        assert_eq!(read.used_by(), None, "{name}");
        assert_eq!(read.used_by_line(), None, "{name}");
    }
}

// --- Made-up shapes -------------------------------------------------------------

#[test]
fn a_fonso_with_no_name_stays_nameless_and_its_id_names_it_in_the_words() {
    let list = list_with(2, |row| row["used_by"]["agents"][0]["name"] = Value::Null).unwrap();
    assert!(list.is_complete());
    let row = &list.rows()[2];
    let agent = &row.used_by().unwrap().agents()[0];
    assert_eq!((agent.agent_id(), agent.name()), ("authoring-alpha", None));
    assert_eq!(
        row.used_by_line().as_deref(),
        Some("authoring-alpha, quick-session slot 0 and quick-session slot 2")
    );

    let read = read_with(|reply| reply["used_by"]["agents"][0]["name"] = Value::Null).unwrap();
    assert_eq!(read.used_by().unwrap().agents()[0].name(), None);
    assert_eq!(
        read.used_by_line().as_deref(),
        Some("authoring-alpha, quick-session slot 0 and quick-session slot 2")
    );
}

#[test]
fn a_user_of_another_version_has_that_version_named() {
    let users = used_by(json!({
        "agents": [
            {"agent_id": "fonso-mira", "name": "Mira", "version": 1},
            {"agent_id": "fonso-otto", "name": "Otto", "version": 2},
        ],
        "slots": [{"slot": 4, "version": 1}, {"slot": 5, "version": 2}],
    }));
    assert_eq!(
        users.line(2),
        "Mira (version 1), Otto, quick-session slot 4 (version 1) and quick-session slot 5"
    );
    assert_eq!(
        users.line(1),
        "Mira, Otto (version 2), quick-session slot 4 and quick-session slot 5 (version 2)"
    );
}

#[test]
fn the_words_join_names_with_commas_and_a_last_and() {
    let agent = |id: &str, name: Value| json!({"agent_id": id, "name": name, "version": 1});
    for (users, line) in [
        (json!({"agents": [], "slots": []}), "Not used"),
        (
            json!({"agents": [agent("fonso-mira", json!("Mira"))], "slots": []}),
            "Mira",
        ),
        (
            json!({"agents": [], "slots": [{"slot": 3, "version": 1}]}),
            "Quick-session slot 3",
        ),
        (
            json!({"agents": [agent("fonso-mira", json!("Mira"))], "slots": [{"slot": 3, "version": 1}]}),
            "Mira and quick-session slot 3",
        ),
        (
            json!({
                "agents": [
                    agent("fonso-mira", json!("Mira")),
                    agent("fonso-otto", Value::Null),
                    agent("fonso-ines", json!("Ines")),
                ],
                "slots": [],
            }),
            "Mira, fonso-otto and Ines",
        ),
        // A name of only spaces would leave a gap; the id names it.
        (
            json!({"agents": [agent("fonso-mira", json!("  "))], "slots": []}),
            "fonso-mira",
        ),
        // A Fonso's own name is shown as it is, never capitalized.
        (
            json!({"agents": [agent("fonso-mira", json!("mira"))], "slots": []}),
            "mira",
        ),
    ] {
        assert_eq!(used_by(users).line(1), line);
    }
}

#[test]
fn members_used_by_adds_are_ignored() {
    let list = list_with(2, |row| {
        row["used_by"]["note"] = json!("later");
        row["used_by"]["agents"][0]["role"] = json!("head");
        row["used_by"]["slots"][0]["label"] = json!("Reviewer");
    })
    .unwrap();
    assert!(list.is_complete());
    assert_eq!(
        list.rows()[2].used_by_line().as_deref(),
        Some("Alpha, quick-session slot 0 and quick-session slot 2")
    );
}

/// A change to a row's `used_by` that leaves it unreadable.
type Break = Box<dyn Fn(&mut Value)>;

/// Sets the member at the JSON pointer `at`, under the row, to `value`.
fn set(at: &'static str, value: Value) -> Break {
    Box::new(move |row: &mut Value| *row.pointer_mut(at).unwrap() = value.clone())
}

/// Removes the member `member` of the object at the JSON pointer `at`.
fn remove(at: &'static str, member: &'static str) -> Break {
    Box::new(move |row: &mut Value| {
        let object = row.pointer_mut(at).unwrap().as_object_mut().unwrap();
        assert!(object.remove(member).is_some(), "{at}/{member}");
    })
}

/// Every way a `used_by` can't be read. Absent is not one of them.
fn unreadable() -> Vec<(&'static str, Break)> {
    vec![
        ("null", set("/used_by", Value::Null)),
        ("a list", set("/used_by", json!([[], []]))),
        ("no agents", remove("/used_by", "agents")),
        ("no slots", remove("/used_by", "slots")),
        ("agents null", set("/used_by/agents", Value::Null)),
        ("slots an object", set("/used_by/slots", json!({}))),
        (
            "an agent no object",
            set("/used_by/agents/0", json!("authoring-alpha")),
        ),
        (
            "an agent's name left out",
            remove("/used_by/agents/0", "name"),
        ),
        (
            "an agent's name a number",
            set("/used_by/agents/0/name", json!(7)),
        ),
        (
            "an agent's id left out",
            remove("/used_by/agents/0", "agent_id"),
        ),
        (
            "an agent's id empty",
            set("/used_by/agents/0/agent_id", json!("")),
        ),
        (
            "an agent's version 0",
            set("/used_by/agents/0/version", json!(0)),
        ),
        (
            "an agent's version text",
            set("/used_by/agents/0/version", json!("1")),
        ),
        ("a slot no object", set("/used_by/slots/0", json!(0))),
        (
            "a slot's number text",
            set("/used_by/slots/0/slot", json!("0")),
        ),
        (
            "a slot's number negative",
            set("/used_by/slots/0/slot", json!(-1)),
        ),
        (
            "a slot's version left out",
            remove("/used_by/slots/0", "version"),
        ),
        (
            "a slot's version 0",
            set("/used_by/slots/0/version", json!(0)),
        ),
    ]
}

#[test]
fn a_list_row_whose_used_by_cant_be_read_is_left_out_alone() {
    let whole = list_of(&sample(V12, "list")).unwrap();
    for (what, change) in unreadable() {
        let list = list_with(2, |row| change(row)).unwrap();
        assert!(!list.is_complete(), "{what}");
        let mut expected = whole.rows().to_vec();
        expected.remove(2);
        assert_eq!(list.rows(), expected, "{what}");
        // A list that left a row out authorizes no change, even from the
        // rows it kept.
        assert_eq!(list.selectable(&slot("unused", UNUSED)), None, "{what}");
    }
}

#[test]
fn a_read_whose_used_by_cant_be_read_is_malformed() {
    for (what, change) in unreadable() {
        assert_eq!(
            read_with(|reply| change(reply)),
            Err(Failure::Malformed),
            "{what}"
        );
    }
}

#[test]
fn absent_used_by_is_unknown_and_never_nobody() {
    let list = list_with(3, |row| {
        row.as_object_mut().unwrap().remove("used_by");
    })
    .unwrap();
    assert!(list.is_complete());
    assert_eq!(list.rows()[3].used_by(), None);
    assert_eq!(list.rows()[3].used_by_line(), None);
    // Present and empty is known: nothing uses it.
    let read = read_with(|reply| reply["used_by"] = json!({"agents": [], "slots": []})).unwrap();
    assert_eq!(read.used_by_line().as_deref(), Some("Not used"));
    let read = read_with(|reply| {
        reply.as_object_mut().unwrap().remove("used_by");
    })
    .unwrap();
    assert_eq!(read.used_by(), None);
    assert_eq!(read.used_by_line(), None);
}
