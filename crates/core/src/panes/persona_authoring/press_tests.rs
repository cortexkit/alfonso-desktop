//! Presses: reservations made from a reviewed write and released once, and
//! the write owner's one write per computer, played with the recorded list
//! and reads and with made-up ones of fictional personas.

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::Op;
use crate::wire::persona_authoring::{
    Digest, Failure, Refusal, Slug,
    private::{Confirmed, FlatDraft, Installed, KeptVersion, Write, list_reply, read_reply},
};

const SAVE_OPS: &str = include_str!("../../../../../fixtures/persona-authoring-v1/save-ops.json");

/// The recorded list's Triage versions: v2 (not latest) and v3 (latest).
const TRIAGE_V2: &str = "623dbcf3733a221952c4f6d35218d1267c553809faf8bd6f7b45fd6dc38e9830";
const TRIAGE_V3: &str = "d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b";

/// Fictional digests for the made-up replies.
const ALPHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BRAVO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

// --- Builders ---------------------------------------------------------------------

fn sample(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAVE_OPS).unwrap();
    samples["samples"][name].clone()
}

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

/// The recorded `persona.list`, read by the production reader.
fn recorded_list() -> Result<PersonaList, Failure> {
    list_reply(reply_of(&sample("list")).as_ref().map(Vec::as_slice))
}

/// A recorded `persona.read`, read by the production reader.
fn recorded_read(name: &str) -> Result<KeptVersion, Failure> {
    let case = sample(name);
    let requested = digest(case["request"]["params"]["digest"].as_str().unwrap());
    read_reply(&requested, reply_of(&case).as_ref().map(Vec::as_slice))
}

fn digest(digest: &str) -> Digest {
    Digest::parse(digest).unwrap()
}

fn slug(name: &str) -> Slug {
    Slug::parse(name).unwrap()
}

fn slot(name: &str, version_digest: &str) -> SlotReference {
    SlotReference {
        slug: slug(name),
        digest: digest(version_digest),
    }
}

fn mac() -> ComputerId {
    ComputerId::new("computer-mac")
}

fn pc() -> ComputerId {
    ComputerId::new("computer-pc")
}

fn key(key: &str) -> RequestKey {
    RequestKey::new(key).unwrap()
}

fn package(name: &str) -> PackageName {
    PackageName::parse(name).unwrap()
}

fn exact(version: &str) -> ExactVersion {
    ExactVersion::parse(version).unwrap()
}

/// An installed selection listing the made-up Catalog persona
/// `@acme/writer` at `version`.
fn writer_at(revision: u64, version: &str) -> InstalledSelection {
    InstalledSelection {
        revision,
        installed: vec![Installed {
            name: package("@acme/writer"),
            kind: PackageKind::Persona,
            version: version.to_owned(),
        }],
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
    let body = serde_json::to_vec(&json!({"result": {"personas": rows}})).unwrap();
    list_reply(Ok(&body))
}

/// The made-up sorter persona: v1 at ALPHA, and v2 at BRAVO, the latest.
fn sorter_list() -> Result<PersonaList, Failure> {
    listed(&[
        row("sorter", ALPHA, 1, false),
        row("sorter", BRAVO, 2, true),
    ])
}

/// A made-up `persona.read` of the private persona `name`.
fn read_of(
    name: &str,
    version_digest: &str,
    version: u64,
    latest: bool,
) -> Result<KeptVersion, Failure> {
    let body = serde_json::to_vec(&json!({"result": {
        "body": {
            "capabilities": [],
            "flows": [],
            "options": [],
            "prompt": "prompt.md",
            "skills": [],
        },
        "created_at_ms": 0,
        "digest": version_digest,
        "edited_from": null,
        "extends": null,
        "forked_from": null,
        "latest": latest,
        "lineage": "<lineage>",
        "message_tool_snapshot": {},
        "name": format!("local:persona-{name}"),
        "prompt": "Sort the inbox.\n",
        "requires": {"packages": {}},
        "summary": "Sorts the inbox.",
        "title": "Sorter",
        "updated_at_ms": 0,
        "version": version,
    }}))
    .unwrap();
    read_reply(&digest(version_digest), Ok(&body))
}

fn sorter_v2() -> SlotReference {
    slot("sorter", BRAVO)
}

fn open(token: u64, computer: ComputerId, generation: u64) -> Opening {
    Opening::new(OpeningToken(token), computer, generation)
}

/// A fresh list and read of the sorter's v2, landing in order.
fn refresh(opening: &mut Opening, owner: &WriteOwner) {
    let list = opening.issue_list(owner);
    assert_eq!(opening.list_landed(&list, sorter_list()), Landed::Installed);
    let read = opening.issue_read(owner).unwrap();
    assert_eq!(
        opening.read_landed(&read, read_of("sorter", BRAVO, 2, true)),
        Landed::Installed
    );
}

/// An opening on `computer` with the sorter's v2 chosen, listed and read,
/// so it may be edited.
fn ready_to_edit(owner: &WriteOwner, token: u64, computer: ComputerId) -> Opening {
    let mut opening = open(token, computer, 1);
    opening.select(Some(sorter_v2()));
    refresh(&mut opening, owner);
    assert!(opening.may_edit(owner).is_ok());
    opening
}

fn type_into(opening: &mut Opening, words: &str) {
    assert!(opening.edit(|text| text.prompt.push_str(words)));
}

fn prompt(opening: &Opening) -> String {
    opening.text().unwrap().prompt.clone()
}

/// The bytes a `persona.save` with `params` sends, built from the params
/// alone, not from a typed write.
fn save_bytes(params: Value) -> Vec<u8> {
    crate::wire::request(Op::CorePersonaSave, &params).2
}

/// The edit of the sorter's v2 to `prompt`, as the service is sent it.
fn sorter_edit(prompt: &str, key: &str) -> Vec<u8> {
    save_bytes(json!({
        "body": {
            "capabilities": [],
            "flows": [],
            "options": [],
            "prompt": "prompt.md",
            "skills": [],
        },
        "digest": BRAVO,
        "prompt": prompt,
        "request_key": key,
        "requires": {"packages": {}},
        "summary": "Sorts the inbox.",
        "title": "Sorter",
    }))
}

/// A made-up new persona, built on `extends` if given.
fn draft(extends: Option<Base>) -> FlatDraft {
    FlatDraft {
        capabilities: vec![],
        extends,
        flows: vec![],
        options: vec![],
        prompt: "Write plainly.\n".into(),
        skills: vec![],
        slug: slug("plain-writer"),
        summary: "Writes plainly.".into(),
        title: "Plain writer".into(),
    }
}

fn writer_base() -> Option<Base> {
    Some(Base::Catalog(package("@acme/writer")))
}

/// The create of [`draft`] built on `@acme/writer`, as the service is sent it.
fn writer_create(key: &str) -> Vec<u8> {
    save_bytes(json!({
        "capabilities": [],
        "extends": "@acme/writer",
        "flows": [],
        "options": [],
        "prompt": "Write plainly.\n",
        "request_key": key,
        "skills": [],
        "slug": "plain-writer",
        "summary": "Writes plainly.",
        "title": "Plain writer",
    }))
}

/// The fork of `@acme/writer` at 1.2.0, as the service is sent it.
fn writer_fork(key: &str) -> Vec<u8> {
    save_bytes(json!({
        "from": {"name": "@acme/writer", "version": "1.2.0"},
        "request_key": key,
        "slug": "my-writer",
    }))
}

fn reserve_writer_fork(
    opening: &mut Opening,
    owner: &WriteOwner,
    request_key: &str,
) -> Result<Reservation, NotReserved> {
    opening.reserve_catalog_fork(
        owner,
        slug("my-writer"),
        package("@acme/writer"),
        exact("1.2.0"),
        None,
        None,
        key(request_key),
    )
}

fn reserve_private_fork(
    opening: &mut Opening,
    owner: &WriteOwner,
    request_key: &str,
) -> Result<Reservation, NotReserved> {
    opening.reserve_private_fork(
        owner,
        slug("sorter-copy"),
        slot("sorter", ALPHA),
        None,
        None,
        key(request_key),
    )
}

fn sent(dispatch: &Dispatch) -> Vec<u8> {
    dispatch.write().body()
}

fn refusal(code: &str) -> CallError {
    CallError::Module(ErrorBody::new(code, "refused"))
}

/// A refused answer to `dispatch`, freeing its computer.
fn refuse(owner: &mut WriteOwner, dispatch: &Dispatch) {
    let answered = owner.write_answered(dispatch.ticket(), Err(&refusal("persona_name_taken")));
    assert!(matches!(answered, Answered::Refused(_)));
}

/// The receipt of a new persona `name` at version 1.
fn first_version(name: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {
        "digest": ALPHA,
        "name": format!("local:persona-{name}"),
        "version": 1,
    }}))
    .unwrap()
}

// --- One review, one request ------------------------------------------------------

#[test]
fn a_reviewed_edit_goes_out_once_with_exactly_its_bytes() {
    let mut owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1, mac());
    type_into(&mut opening, "Urgent first.\n");
    let press = opening.reserve_edit(&owner, key("edit-1")).unwrap();
    // Reserving sends nothing and spends no key.
    assert!(owner.is_free(&mac()));
    assert!(!owner.is_spent(&key("edit-1")));
    assert_eq!(
        opening.reserved(&press).map(Write::body),
        Some(sorter_edit("Sort the inbox.\nUrgent first.\n", "edit-1"))
    );

    let dispatch = opening.release(&mut owner, &press).unwrap();
    assert_eq!(
        sent(&dispatch),
        sorter_edit("Sort the inbox.\nUrgent first.\n", "edit-1")
    );
    assert!(!owner.is_free(&mac()));
    assert!(owner.is_spent(&key("edit-1")));
    assert_eq!(
        opening.release(&mut owner, &press),
        Err(NotReserved::Retired)
    );
    assert_eq!(opening.reserved(&press), None);
}

#[test]
fn two_queued_releases_of_one_review_send_once_even_with_its_answer_between() {
    let mut owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1, mac());
    type_into(&mut opening, "Urgent first.\n");
    let press = opening.reserve_edit(&owner, key("edit-1")).unwrap();
    // The same review pressed twice holds two reservations.
    let again = opening.reserve_edit(&owner, key("edit-1")).unwrap();

    let dispatch = opening.release(&mut owner, &press).unwrap();
    refuse(&mut owner, &dispatch);
    assert!(owner.is_free(&mac()));
    assert_eq!(
        opening.release(&mut owner, &press),
        Err(NotReserved::Retired)
    );
    assert_eq!(
        opening.release(&mut owner, &again),
        Err(NotReserved::Retired)
    );

    // A confirmed answer between the two releases frees the computer just
    // the same, and the second release still sends nothing.
    let mut owner = WriteOwner::new();
    let mut opening = opening_ready_for_a_fork(&owner, 1);
    let press = reserve_private_fork(&mut opening, &owner, "fork-1").unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    let receipt = first_version("sorter-copy");
    assert!(matches!(
        owner.write_answered(dispatch.ticket(), Ok(&receipt)),
        Answered::Confirmed(_)
    ));
    assert!(owner.is_free(&mac()));
    assert_eq!(
        opening.release(&mut owner, &press),
        Err(NotReserved::Retired)
    );
}

/// An opening on the mac holding the sorter list, so the sorter's v1 may be
/// forked.
fn opening_ready_for_a_fork(owner: &WriteOwner, token: u64) -> Opening {
    let mut opening = open(token, mac(), 1);
    let list = opening.issue_list(owner);
    assert_eq!(opening.list_landed(&list, sorter_list()), Landed::Installed);
    opening
}

#[test]
fn a_release_retires_every_other_reservation_of_its_computer_only() {
    let mut owner = WriteOwner::new();
    let mut first = ready_to_edit(&owner, 1, mac());
    let mut second = ready_to_edit(&owner, 2, mac());
    let mut elsewhere = ready_to_edit(&owner, 3, pc());
    type_into(&mut first, "First.\n");
    type_into(&mut second, "Second.\n");
    type_into(&mut elsewhere, "Elsewhere.\n");
    let one = first.reserve_edit(&owner, key("one")).unwrap();
    let other = first.reserve_private_fork(
        &owner,
        slug("sorter-copy"),
        sorter_v2(),
        None,
        None,
        key("other"),
    );
    let other = other.unwrap();
    let two = second.reserve_edit(&owner, key("two")).unwrap();
    let three = elsewhere.reserve_edit(&owner, key("three")).unwrap();

    let dispatch = first.release(&mut owner, &one).unwrap();
    assert_eq!(first.release(&mut owner, &other), Err(NotReserved::Retired));
    // The other opening's review is gone even once the computer is free.
    refuse(&mut owner, &dispatch);
    assert_eq!(second.release(&mut owner, &two), Err(NotReserved::Changed));
    assert_eq!(prompt(&second), "Sort the inbox.\nSecond.\n");
    // Another computer's reservation is untouched.
    let elsewhere_sent = elsewhere.release(&mut owner, &three).unwrap();
    assert_eq!(
        sent(&elsewhere_sent),
        sorter_edit("Sort the inbox.\nElsewhere.\n", "three")
    );
    // Nothing the second opening held was sent or spent.
    assert!(!owner.is_spent(&key("two")));
    assert!(!owner.is_spent(&key("other")));
}

#[test]
fn a_reservation_in_another_opening_is_not_this_ones() {
    let mut owner = WriteOwner::new();
    let mut first = ready_to_edit(&owner, 1, mac());
    let mut second = ready_to_edit(&owner, 2, mac());
    let press = first.reserve_edit(&owner, key("edit-1")).unwrap();
    assert_eq!(
        second.release(&mut owner, &press),
        Err(NotReserved::Retired)
    );
    second.cancel(&press);
    assert!(first.reserved(&press).is_some());
    assert!(owner.is_free(&mac()));
}

// --- Before a dispatch ----------------------------------------------------------

/// One change that leaves an edit reservation unable to send, and what
/// makes the opening fit to edit again afterwards.
struct Invalidation {
    name: &'static str,
    change: fn(&mut Opening, &mut WriteOwner),
}

fn invalidations() -> Vec<Invalidation> {
    vec![
        Invalidation {
            name: "typing more",
            change: |opening, _| type_into(opening, "More.\n"),
        },
        Invalidation {
            name: "choosing another version and back",
            change: |opening, owner| {
                opening.select(Some(slot("sorter", ALPHA)));
                opening.select(Some(sorter_v2()));
                refresh(opening, owner);
            },
        },
        Invalidation {
            name: "a reconnection",
            change: |opening, owner| {
                opening.reconnect(2);
                refresh(opening, owner);
            },
        },
        Invalidation {
            name: "a fresh list and read",
            change: |opening, owner| refresh(opening, owner),
        },
        Invalidation {
            name: "a newer list failing",
            change: |opening, owner| {
                let list = opening.issue_list(owner);
                let failed = Err(Failure::Unanswered { maybe_sent: false });
                assert_eq!(opening.list_landed(&list, failed), Landed::Withdrew);
            },
        },
        Invalidation {
            name: "a newer read saying the version isn't the latest",
            change: |opening, owner| {
                let read = opening.issue_read(owner).unwrap();
                let landed = opening.read_landed(&read, read_of("sorter", BRAVO, 2, false));
                assert_eq!(landed, Landed::Withdrew);
            },
        },
        Invalidation {
            name: "another opening's write to the same computer",
            change: |_, owner| {
                let mut other = opening_ready_for_a_fork(owner, 9);
                let press = reserve_private_fork(&mut other, owner, "other-write").unwrap();
                let dispatch = other.release(owner, &press).unwrap();
                refuse(owner, &dispatch);
            },
        },
    ]
}

#[test]
fn each_invalidation_sends_nothing_and_keeps_the_text_until_a_new_review() {
    for invalidation in invalidations() {
        let mut owner = WriteOwner::new();
        let mut opening = ready_to_edit(&owner, 1, mac());
        type_into(&mut opening, "Urgent first.\n");
        let press = opening.reserve_edit(&owner, key("edit-1")).unwrap();
        (invalidation.change)(&mut opening, &mut owner);
        let typed = prompt(&opening);
        assert!(
            typed.starts_with("Sort the inbox.\nUrgent first.\n"),
            "{}",
            invalidation.name
        );

        assert!(
            opening.release(&mut owner, &press).is_err(),
            "{}",
            invalidation.name
        );
        assert_eq!(prompt(&opening), typed, "{}", invalidation.name);
        assert!(!owner.is_spent(&key("edit-1")), "{}", invalidation.name);
        assert!(owner.is_free(&mac()), "{}", invalidation.name);

        // A new review of the text as it now stands sends it once, under
        // the key the retired reservation never spent.
        refresh(&mut opening, &owner);
        let press = opening.reserve_edit(&owner, key("edit-1")).unwrap();
        let dispatch = opening.release(&mut owner, &press).unwrap();
        assert_eq!(
            sent(&dispatch),
            sorter_edit(&typed, "edit-1"),
            "{}",
            invalidation.name
        );
        assert_eq!(
            opening.release(&mut owner, &press),
            Err(NotReserved::Retired),
            "{}",
            invalidation.name
        );
    }
}

#[test]
fn cancelling_before_dispatch_sends_nothing_and_leaves_the_key_unspent() {
    let mut owner = WriteOwner::new();
    let mut opening = opening_ready_for_a_fork(&owner, 1);
    let press = reserve_private_fork(&mut opening, &owner, "fork-1").unwrap();
    // Backing out of the fork's review.
    opening.cancel(&press);
    assert_eq!(
        opening.release(&mut owner, &press),
        Err(NotReserved::Retired)
    );
    assert!(owner.is_free(&mac()));
    assert!(!owner.is_spent(&key("fork-1")));

    let press = reserve_private_fork(&mut opening, &owner, "fork-1").unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    assert_eq!(
        sent(&dispatch),
        save_bytes(json!({
            "from": {"digest": ALPHA},
            "request_key": "fork-1",
            "slug": "sorter-copy",
        }))
    );
}

#[test]
fn closing_an_opening_retires_its_reservations() {
    let mut owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1, mac());
    type_into(&mut opening, "Urgent first.\n");
    let press = opening.reserve_edit(&owner, key("edit-1")).unwrap();
    opening.close();

    let mut reopened = ready_to_edit(&owner, 2, mac());
    assert_eq!(
        reopened.release(&mut owner, &press),
        Err(NotReserved::Retired)
    );
    assert!(owner.is_free(&mac()));
    assert!(!owner.is_spent(&key("edit-1")));
}

#[test]
fn a_reservation_needs_a_free_computer_and_an_unspent_key() {
    let mut owner = WriteOwner::new();
    let mut opening = opening_ready_for_a_fork(&owner, 1);
    let press = reserve_private_fork(&mut opening, &owner, "fork-1").unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();

    // While the write is out nothing else is reserved on that computer.
    let mut other = opening_ready_for_a_fork(&owner, 2);
    assert_eq!(
        reserve_private_fork(&mut other, &owner, "fork-2"),
        Err(NotReserved::Busy)
    );
    refuse(&mut owner, &dispatch);
    // After a refusal the key stays spent, on every opening and computer.
    let mut other = opening_ready_for_a_fork(&owner, 3);
    assert_eq!(
        reserve_private_fork(&mut other, &owner, "fork-1"),
        Err(NotReserved::KeySpent)
    );
    let mut elsewhere = open(4, pc(), 1);
    elsewhere.set_installed(writer_at(1, "1.2.0")).unwrap();
    assert_eq!(
        reserve_writer_fork(&mut elsewhere, &owner, "fork-1"),
        Err(NotReserved::KeySpent)
    );
    // A new review under a new key sends.
    let press = reserve_private_fork(&mut other, &owner, "fork-2").unwrap();
    assert!(other.release(&mut owner, &press).is_ok());
}

// --- Edit eligibility, at reservation and at release ------------------------------

/// An opening with `chosen` selected, the list and read given landed.
fn listed_and_read(
    owner: &WriteOwner,
    chosen: SlotReference,
    list: Result<PersonaList, Failure>,
    read: Result<KeptVersion, Failure>,
) -> Opening {
    let mut opening = open(1, mac(), 1);
    opening.select(Some(chosen));
    let ticket = opening.issue_list(owner);
    assert_eq!(opening.list_landed(&ticket, list), Landed::Installed);
    let ticket = opening.issue_read(owner).unwrap();
    assert_eq!(opening.read_landed(&ticket, read), Landed::Installed);
    opening
}

/// The versions that can't be edited: the recorded v2, which the list says
/// isn't the latest though its read (`read-edited`) says it is; the
/// recorded v1 read of the digest the list has as v3; and a made-up v2 the
/// list has as the latest whose read says it isn't.
fn cant_be_edited() -> Vec<(&'static str, Opening, NotEligible)> {
    let owner = WriteOwner::new();
    vec![
        (
            "non-latest v2 read as read-edited",
            listed_and_read(
                &owner,
                slot("triage", TRIAGE_V2),
                recorded_list(),
                recorded_read("read-edited"),
            ),
            NotEligible::NotLatest,
        ),
        (
            "v1 sharing a digest with list v3",
            listed_and_read(
                &owner,
                slot("triage", TRIAGE_V3),
                recorded_list(),
                recorded_read("read"),
            ),
            NotEligible::OtherVersion,
        ),
        (
            "list-latest row read as not latest",
            listed_and_read(
                &owner,
                sorter_v2(),
                sorter_list(),
                read_of("sorter", BRAVO, 2, false),
            ),
            NotEligible::NotLatest,
        ),
    ]
}

#[test]
fn versions_that_cant_be_edited_reserve_nothing() {
    let owner = WriteOwner::new();
    for (name, mut opening, reason) in cant_be_edited() {
        assert_eq!(
            opening.reserve_edit(&owner, key("edit-1")),
            Err(NotReserved::NotEligible(reason)),
            "{name}"
        );
    }
}

#[test]
fn versions_that_stop_being_editable_before_release_send_nothing() {
    // Each starts editable on made-up answers, then a newer list or read
    // turns it into one of the recorded or made-up uneditable versions.
    let cases: Vec<(&str, SlotReference, Value, u64, Newer)> = vec![
        (
            "non-latest v2",
            slot("triage", TRIAGE_V2),
            row("triage", TRIAGE_V2, 2, true),
            2,
            Newer::List(recorded_list),
        ),
        (
            "read-edited against a list that moved on",
            slot("triage", TRIAGE_V2),
            row("triage", TRIAGE_V2, 2, true),
            2,
            Newer::ListAndRead(recorded_list, "read-edited"),
        ),
        (
            "v1 sharing a digest with list v3",
            slot("triage", TRIAGE_V3),
            row("triage", TRIAGE_V3, 3, true),
            3,
            Newer::Read("read"),
        ),
        (
            "list-latest row read as not latest",
            sorter_v2(),
            row("sorter", BRAVO, 2, true),
            2,
            Newer::ReadNotLatest,
        ),
    ];
    for (name, chosen, listed_row, version, newer) in cases {
        let mut owner = WriteOwner::new();
        let mut opening = listed_and_read(
            &owner,
            chosen.clone(),
            listed(&[listed_row]),
            read_of(chosen.slug.as_str(), chosen.digest.as_str(), version, true),
        );
        let press = opening.reserve_edit(&owner, key("edit-1")).unwrap();
        match newer {
            Newer::List(list) => {
                let ticket = opening.issue_list(&owner);
                opening.list_landed(&ticket, list());
            }
            Newer::ListAndRead(list, read) => {
                let ticket = opening.issue_list(&owner);
                opening.list_landed(&ticket, list());
                let ticket = opening.issue_read(&owner).unwrap();
                opening.read_landed(&ticket, recorded_read(read));
            }
            Newer::Read(read) => {
                let ticket = opening.issue_read(&owner).unwrap();
                opening.read_landed(&ticket, recorded_read(read));
            }
            Newer::ReadNotLatest => {
                let ticket = opening.issue_read(&owner).unwrap();
                opening.read_landed(&ticket, read_of("sorter", BRAVO, 2, false));
            }
        }
        assert!(opening.release(&mut owner, &press).is_err(), "{name}");
        assert!(owner.is_free(&mac()), "{name}");
        assert!(!owner.is_spent(&key("edit-1")), "{name}");
        assert!(
            opening.reserve_edit(&owner, key("edit-1")).is_err(),
            "{name}"
        );
    }
}

/// What lands after the reservation in
/// `versions_that_stop_being_editable_before_release_send_nothing`.
enum Newer {
    List(fn() -> Result<PersonaList, Failure>),
    ListAndRead(fn() -> Result<PersonaList, Failure>, &'static str),
    Read(&'static str),
    ReadNotLatest,
}

#[test]
fn historical_reads_and_private_forks_need_no_latest_version() {
    let mut owner = WriteOwner::new();
    let mut opening = open(1, mac(), 1);
    // A history row is read with no list at all, and isn't editable.
    opening.select(Some(slot("sorter", ALPHA)));
    let read = opening.issue_read(&owner).unwrap();
    assert_eq!(
        opening.read_landed(&read, read_of("sorter", ALPHA, 1, false)),
        Landed::Installed
    );
    assert_eq!(
        opening.reserve_edit(&owner, key("edit-1")),
        Err(NotReserved::NotEligible(NotEligible::NoList))
    );
    // With the list, the history row still forks.
    let list = opening.issue_list(&owner);
    opening.list_landed(&list, sorter_list());
    assert_eq!(
        opening.reserve_edit(&owner, key("edit-1")),
        Err(NotReserved::NotEligible(NotEligible::NotLatest))
    );
    let press = reserve_private_fork(&mut opening, &owner, "fork-1").unwrap();
    assert!(opening.release(&mut owner, &press).is_ok());
}

// --- The installed selection --------------------------------------------------------

/// A Catalog fork and a new persona on a Catalog base, both reserved
/// under the installed selection at revision 1.
fn reserved_under_revision_one(owner: &WriteOwner) -> (Opening, Reservation, Reservation) {
    let mut opening = open(1, mac(), 1);
    opening.set_installed(writer_at(1, "1.2.0")).unwrap();
    let fork = reserve_writer_fork(&mut opening, owner, "fork-1").unwrap();
    let create = opening
        .reserve_create(owner, draft(writer_base()), key("create-1"))
        .unwrap();
    (opening, fork, create)
}

/// A change the caller makes to an opening's installed selection.
type SelectionChange = fn(&mut Opening);

#[test]
fn a_changed_or_removed_installed_selection_sends_nothing_and_substitutes_no_version() {
    let changes: Vec<(&str, SelectionChange)> = vec![
        ("removed", |opening| opening.clear_installed()),
        ("a new revision of the same contents", |opening| {
            opening.set_installed(writer_at(2, "1.2.0")).unwrap();
        }),
        ("another installed version", |opening| {
            opening.set_installed(writer_at(2, "1.3.0")).unwrap();
        }),
        ("revision 1, 2 and 1 again", |opening| {
            opening.set_installed(writer_at(2, "1.3.0")).unwrap();
            assert_eq!(
                opening.set_installed(writer_at(1, "1.2.0")),
                Err(StaleSelection)
            );
        }),
    ];
    for (name, change) in changes {
        let mut owner = WriteOwner::new();
        let (mut opening, fork, create) = reserved_under_revision_one(&owner);
        change(&mut opening);
        assert!(opening.release(&mut owner, &fork).is_err(), "{name}");
        assert!(opening.release(&mut owner, &create).is_err(), "{name}");
        assert!(owner.is_free(&mac()), "{name}");
        assert!(!owner.is_spent(&key("fork-1")), "{name}");
        assert!(!owner.is_spent(&key("create-1")), "{name}");
    }
}

#[test]
fn a_new_review_under_the_current_selection_sends_exactly_once() {
    let mut owner = WriteOwner::new();
    let (mut opening, fork, _) = reserved_under_revision_one(&owner);
    opening.set_installed(writer_at(2, "1.2.0")).unwrap();
    assert_eq!(
        opening.release(&mut owner, &fork),
        Err(NotReserved::Changed)
    );

    let fork = reserve_writer_fork(&mut opening, &owner, "fork-1").unwrap();
    let dispatch = opening.release(&mut owner, &fork).unwrap();
    assert_eq!(sent(&dispatch), writer_fork("fork-1"));
    assert_eq!(dispatch.write().selection_revision(), Some(2));
    refuse(&mut owner, &dispatch);

    // The new persona's review was retired by the fork's dispatch.
    let mut later = open(2, mac(), 1);
    later.set_installed(writer_at(3, "1.2.0")).unwrap();
    let create = later
        .reserve_create(&owner, draft(writer_base()), key("create-1"))
        .unwrap();
    let dispatch = later.release(&mut owner, &create).unwrap();
    assert_eq!(sent(&dispatch), writer_create("create-1"));
}

#[test]
fn a_write_using_no_selection_ignores_a_changed_selection() {
    let mut owner = WriteOwner::new();
    let mut opening = open(1, mac(), 1);
    opening.set_installed(writer_at(1, "1.2.0")).unwrap();
    let press = opening
        .reserve_create(&owner, draft(Some(Base::Builtin)), key("create-1"))
        .unwrap();
    opening.set_installed(writer_at(2, "1.3.0")).unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    assert_eq!(
        sent(&dispatch),
        save_bytes(json!({
            "capabilities": [],
            "extends": "base",
            "flows": [],
            "options": [],
            "prompt": "Write plainly.\n",
            "request_key": "create-1",
            "skills": [],
            "slug": "plain-writer",
            "summary": "Writes plainly.",
            "title": "Plain writer",
        }))
    );
}

// --- After a dispatch: the first answer ---------------------------------------------

#[test]
fn a_final_store_busy_is_an_answered_refusal_of_the_one_dispatch() {
    let mut owner = WriteOwner::new();
    let mut opening = opening_ready_for_a_fork(&owner, 1);
    let press = reserve_private_fork(&mut opening, &owner, "fork-1").unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    assert_eq!(
        owner.write_answered(dispatch.ticket(), Err(&refusal("store_busy"))),
        Answered::Refused(Refusal::Other {
            code: "store_busy".into(),
            detail: None,
        })
    );
    assert!(owner.is_free(&mac()));
    // Nothing goes out again by itself, and the old press stays dead.
    assert_eq!(
        opening.release(&mut owner, &press),
        Err(NotReserved::Retired)
    );
    assert_eq!(
        reserve_private_fork(&mut opening, &owner, "fork-1"),
        Err(NotReserved::KeySpent)
    );
    // The list asked before the write backs nothing after it.
    assert_eq!(
        reserve_private_fork(&mut opening, &owner, "fork-2"),
        Err(NotReserved::NotEligible(NotEligible::NoList))
    );
    let list = opening.issue_list(&owner);
    opening.list_landed(&list, sorter_list());
    let press = reserve_private_fork(&mut opening, &owner, "fork-2").unwrap();
    assert!(opening.release(&mut owner, &press).is_ok());
}

#[test]
fn a_write_proved_unsent_frees_its_computer_and_keeps_its_key_spent() {
    let mut owner = WriteOwner::new();
    let mut opening = opening_ready_for_a_fork(&owner, 1);
    let press = reserve_private_fork(&mut opening, &owner, "fork-1").unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    let unsent = CallError::DaemonTooOld {
        daemon_ver: "0.38.0".into(),
    };
    assert_eq!(
        owner.write_answered(dispatch.ticket(), Err(&unsent)),
        Answered::NotSent
    );
    assert!(owner.is_free(&mac()));
    assert!(owner.is_spent(&key("fork-1")));
    // A late second answer for the same ticket changes nothing.
    let receipt = first_version("sorter-copy");
    assert_eq!(
        owner.write_answered(dispatch.ticket(), Ok(&receipt)),
        Answered::Stale
    );
}

#[test]
fn a_task_that_never_started_frees_only_its_own_ticket() {
    let mut owner = WriteOwner::new();
    let mut opening = opening_ready_for_a_fork(&owner, 1);
    let press = reserve_private_fork(&mut opening, &owner, "fork-1").unwrap();
    let first = opening.release(&mut owner, &press).unwrap();
    assert_eq!(owner.write_not_started(first.ticket()), Answered::NotSent);
    assert!(owner.is_free(&mac()));
    assert!(owner.is_spent(&key("fork-1")));
    assert!(owner.issue_check(&mac(), 1).is_none());

    let mut other = opening_ready_for_a_fork(&owner, 2);
    let press = reserve_private_fork(&mut other, &owner, "fork-2").unwrap();
    let second = other.release(&mut owner, &press).unwrap();
    assert_eq!(owner.write_not_started(first.ticket()), Answered::Stale);
    assert!(!owner.is_free(&mac()));
    let lost = CallError::OutcomeUnknown("lost".into());
    assert_eq!(
        owner.write_answered(second.ticket(), Err(&lost)),
        Answered::Unresolved
    );
    assert_eq!(owner.write_not_started(second.ticket()), Answered::Stale);
    assert!(owner.unresolved(&mac()).is_some());
}

#[test]
fn an_unresolved_write_blocks_its_computer_and_not_another() {
    let unresolving: Vec<(&str, Result<Vec<u8>, CallError>)> = vec![
        (
            "a lost answer",
            Err(CallError::OutcomeUnknown("lost".into())),
        ),
        (
            "a malformed success",
            Ok(br#"[{"result": {"digest": "x"}}]"#.to_vec()),
        ),
        ("a receipt for another persona", Ok(first_version("other"))),
    ];
    for (name, reply) in unresolving {
        let mut owner = WriteOwner::new();
        let mut first = opening_ready_for_a_fork(&owner, 1);
        let mut second = opening_ready_for_a_fork(&owner, 2);
        let held = reserve_private_fork(&mut second, &owner, "fork-2").unwrap();
        let mut elsewhere = open(3, pc(), 1);
        elsewhere.set_installed(writer_at(1, "1.2.0")).unwrap();

        let press = reserve_private_fork(&mut first, &owner, "fork-1").unwrap();
        let dispatch = first.release(&mut owner, &press).unwrap();
        let answered = owner.write_answered(dispatch.ticket(), reply.as_ref().map(Vec::as_slice));
        assert_eq!(answered, Answered::Unresolved, "{name}");
        assert_eq!(owner.unresolved(&mac()), Some(dispatch.write()), "{name}");

        // The second opening's review, made before, sends nothing; a new
        // one isn't even reserved while the write is unresolved.
        assert!(second.release(&mut owner, &held).is_err(), "{name}");
        let list = second.issue_list(&owner);
        second.list_landed(&list, sorter_list());
        assert_eq!(
            reserve_private_fork(&mut second, &owner, "fork-3"),
            Err(NotReserved::Busy),
            "{name}"
        );
        // A later answer for the spent ticket settles nothing.
        let receipt = first_version("sorter-copy");
        assert_eq!(
            owner.write_answered(dispatch.ticket(), Ok(&receipt)),
            Answered::Stale,
            "{name}"
        );
        assert!(!owner.is_free(&mac()), "{name}");

        // The pc is free.
        let press = reserve_writer_fork(&mut elsewhere, &owner, "fork-4").unwrap();
        let sent_elsewhere = elsewhere.release(&mut owner, &press).unwrap();
        assert_eq!(sent(&sent_elsewhere), writer_fork("fork-4"), "{name}");
    }
}

// --- Deleting a kept version ---------------------------------------------------------

/// An opening on the mac whose newest list, the sorter's, has landed.
fn listed_opening(owner: &WriteOwner, token: u64) -> Opening {
    let mut opening = open(token, mac(), 1);
    let list = opening.issue_list(owner);
    assert_eq!(opening.list_landed(&list, sorter_list()), Landed::Installed);
    opening
}

/// The sorter's v2 deleted under `key`, as the service is sent it.
fn sorter_delete(key: &str) -> Vec<u8> {
    let params = json!({"digest": BRAVO, "request_key": key});
    crate::wire::request(Op::CorePersonaDelete, &params).2
}

#[test]
fn a_delete_needs_a_current_list_that_shows_exactly_that_version() {
    let mut owner = WriteOwner::new();
    let mut unlisted = open(1, mac(), 1);
    assert_eq!(
        unlisted.reserve_delete(&owner, sorter_v2(), key("first")),
        Err(NotReserved::NotEligible(NotEligible::NoList))
    );

    let mut opening = listed_opening(&owner, 2);
    let elsewhere = slot("sorter", TRIAGE_V3);
    assert_eq!(
        opening.reserve_delete(&owner, elsewhere, key("first")),
        Err(NotReserved::NotEligible(NotEligible::NotSelectable))
    );

    // A failed newer list leaves nothing to back the deletion.
    let mut failed = listed_opening(&owner, 3);
    let newer = failed.issue_list(&owner);
    assert_eq!(
        failed.may_delete(&owner, &sorter_v2()),
        Err(NotEligible::NoList),
        "the prior list is no longer authoritative while its replacement is pending"
    );
    failed.list_landed(&newer, Err(Failure::Malformed));
    assert_eq!(
        failed.reserve_delete(&owner, sorter_v2(), key("first")),
        Err(NotReserved::NotEligible(NotEligible::NoList))
    );

    let press = opening
        .reserve_delete(&owner, sorter_v2(), key("first"))
        .unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    assert_eq!(dispatch.write().body(), sorter_delete("first"));
}

#[test]
fn a_delete_reviewed_before_a_newer_list_landed_sends_nothing() {
    let mut owner = WriteOwner::new();
    let mut opening = listed_opening(&owner, 1);
    let press = opening
        .reserve_delete(&owner, sorter_v2(), key("first"))
        .unwrap();
    let newer = opening.issue_list(&owner);
    opening.list_landed(&newer, sorter_list());
    assert_eq!(
        opening.release(&mut owner, &press),
        Err(NotReserved::Changed)
    );
    assert!(owner.is_free(&mac()));
    assert!(!owner.is_spent(&key("first")));
}

#[test]
fn a_delete_holds_its_computer_like_a_save_until_its_answer() {
    let mut owner = WriteOwner::new();
    let mut opening = listed_opening(&owner, 1);
    let press = opening
        .reserve_delete(&owner, sorter_v2(), key("first"))
        .unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();

    let mut other = listed_opening(&owner, 2);
    assert_eq!(
        other.reserve_create(&owner, draft(None), key("second")),
        Err(NotReserved::Busy)
    );
    // Another computer's writes don't wait for it.
    let mut elsewhere = open(3, pc(), 1);
    assert!(
        elsewhere
            .reserve_create(&owner, draft(None), key("third"))
            .is_ok()
    );

    let deleted = serde_json::to_vec(&json!({"result": {"digest": BRAVO}})).unwrap();
    assert_eq!(
        owner.write_answered(dispatch.ticket(), Ok(&deleted)),
        Answered::Confirmed(Confirmed::Deleted(digest(BRAVO)))
    );
    assert!(owner.is_free(&mac()));
}

#[test]
fn a_delete_refused_because_the_version_is_in_use_names_who_uses_it() {
    let mut owner = WriteOwner::new();
    let mut opening = listed_opening(&owner, 1);
    let press = opening
        .reserve_delete(&owner, sorter_v2(), key("first"))
        .unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    let in_use = CallError::Module(
        serde_json::from_value(json!({
            "code": "persona_in_use",
            "detail": {"agents": ["authoring-alpha"], "slots": [0, 2]},
            "message": "in use",
        }))
        .unwrap(),
    );
    assert_eq!(
        owner.write_answered(dispatch.ticket(), Err(&in_use)),
        Answered::Refused(Refusal::InUse {
            agents: vec!["authoring-alpha".into()],
            slots: vec![0, 2],
        })
    );
    assert!(owner.is_free(&mac()));
}
