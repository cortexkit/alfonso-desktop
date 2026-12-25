//! What becomes of a write whose answer was lost: late answers, what its
//! computer allows meanwhile, and what a receipt lookup settles, played with
//! the recorded saves and refusals and with made-up ones of fictional
//! personas.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::Op;
use crate::wire::persona_authoring::{
    Digest, Failure, Refusal, Slug,
    private::{Confirmed, FlatDraft, KeptVersion, list_reply, read_reply},
};

const SAVE_OPS: &str = include_str!("../../../../../fixtures/persona-authoring-v1/save-ops.json");

/// The recorded Triage versions: v2 (not latest) and v3 (latest).
const TRIAGE_V2: &str = "623dbcf3733a221952c4f6d35218d1267c553809faf8bd6f7b45fd6dc38e9830";
const TRIAGE_V3: &str = "d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b";

/// Fictional digests for the made-up replies.
const ALPHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BRAVO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CHARLIE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

// --- Builders ---------------------------------------------------------------------

fn sample(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAVE_OPS).unwrap();
    samples["samples"][name].clone()
}

/// A recorded case's reply as the connection hands it over: a success's
/// bytes, or a module refusal.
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

/// The recorded refusal of the case `name`.
fn recorded_refusal(name: &str) -> CallError {
    reply_of(&sample(name)).unwrap_err()
}

fn lost() -> CallError {
    CallError::OutcomeUnknown("no answer came".into())
}

/// A failure that proves the request never left.
fn unsent() -> CallError {
    CallError::DaemonTooOld {
        daemon_ver: "0.38.0".into(),
    }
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

fn open(token: u64, computer: ComputerId, generation: u64) -> Opening {
    Opening::new(OpeningToken(token), computer, generation)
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

/// The recorded `persona.list`, read by the production reader.
fn recorded_list() -> Result<PersonaList, Failure> {
    let case = sample("list");
    list_reply(reply_of(&case).as_ref().map(Vec::as_slice))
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
fn save_bytes(params: &Value) -> Vec<u8> {
    crate::wire::request(Op::CorePersonaSave, params).2
}

/// The recorded `create` case's new persona, typed in by hand.
fn triage_draft() -> FlatDraft {
    FlatDraft {
        capabilities: vec![],
        extends: None,
        flows: vec![],
        options: vec![],
        prompt: "Triage incoming requests.\n".into(),
        skills: vec![],
        slug: slug("triage"),
        summary: "Triage requests.".into(),
        title: "Triage".into(),
    }
}

/// A made-up new persona `name`, for writes that follow a settled one.
fn other_draft(name: &str) -> FlatDraft {
    FlatDraft {
        slug: slug(name),
        ..triage_draft()
    }
}

/// The recorded `create` sent from a new opening on the mac under the key
/// `first`, its answer lost: the write is unresolved.
fn unresolved_create(owner: &mut WriteOwner, token: u64) -> (Opening, Dispatch) {
    let mut opening = open(token, mac(), 1);
    let press = opening
        .reserve_create(owner, triage_draft(), key("first"))
        .unwrap();
    let dispatch = opening.release(owner, &press).unwrap();
    assert_eq!(
        owner.write_answered(dispatch.ticket(), Err(&lost())),
        Answered::Unresolved
    );
    (opening, dispatch)
}

/// Whether a new persona under `request_key` is reserved on a new opening of
/// the mac: `Busy` while the mac's write is out or unresolved.
fn fresh_create(owner: &WriteOwner, request_key: &str) -> Result<Reservation, NotReserved> {
    let mut other = open(99, mac(), 1);
    other.reserve_create(owner, other_draft("fresh"), key(request_key))
}

// --- While the answer is lost -----------------------------------------------------------

#[test]
fn a_late_answer_to_a_lost_write_changes_nothing() {
    let late: Vec<(&str, Result<Vec<u8>, CallError>)> = vec![
        ("a late success", reply_of(&sample("create"))),
        ("a late proof it never left", Err(unsent())),
        ("a late refusal", Err(recorded_refusal("name-taken"))),
    ];
    for (name, reply) in late {
        let mut owner = WriteOwner::new();
        let (_, dispatch) = unresolved_create(&mut owner, 1);
        let epoch = owner.epoch(&mac());
        assert_eq!(
            owner.write_answered(dispatch.ticket(), reply.as_deref()),
            Answered::Stale,
            "{name}"
        );
        assert_eq!(owner.unresolved(&mac()), Some(dispatch.write()), "{name}");
        assert_eq!(owner.epoch(&mac()), epoch, "{name}");
        assert_eq!(
            fresh_create(&owner, "fresh"),
            Err(NotReserved::Busy),
            "{name}"
        );
    }
}

#[test]
fn while_a_write_is_unresolved_nothing_else_sends() {
    let mut owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1, mac());
    type_into(&mut opening, "Urgent first.\n");
    let press = opening.reserve_edit(&owner, key("edit-1")).unwrap();
    let held = opening
        .reserve_create(&owner, other_draft("held"), key("held"))
        .unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    owner.write_answered(dispatch.ticket(), Err(&lost()));

    // A newer edit under the old key, a new draft, a fresh key, and a
    // reservation made before the send: none of them sends.
    type_into(&mut opening, "Newer.\n");
    refresh(&mut opening, &owner);
    assert_eq!(
        opening.reserve_edit(&owner, key("edit-1")),
        Err(NotReserved::Busy)
    );
    assert_eq!(
        opening.reserve_edit(&owner, key("edit-2")),
        Err(NotReserved::Busy)
    );
    assert_eq!(fresh_create(&owner, "fresh"), Err(NotReserved::Busy));
    assert!(opening.release(&mut owner, &held).is_err());
    assert!(!owner.is_spent(&key("edit-2")));
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\nNewer.\n");
}

// --- Across openings and computers ------------------------------------------------

#[test]
fn a_second_opening_sees_the_unresolved_write_and_needs_fresh_reads() {
    let mut owner = WriteOwner::new();
    let mut first = ready_to_edit(&owner, 1, mac());
    type_into(&mut first, "Urgent first.\n");
    let press = first.reserve_edit(&owner, key("edit-1")).unwrap();
    let dispatch = first.release(&mut owner, &press).unwrap();
    owner.write_answered(dispatch.ticket(), Err(&lost()));
    first.close();

    // A reopened editor starts with nothing, and sees the write.
    let mut second = open(2, mac(), 1);
    assert_eq!(owner.unresolved(&mac()), Some(dispatch.write()));
    second.select(Some(sorter_v2()));
    assert_eq!(second.may_edit(&owner), Err(NotEligible::NoList));
    refresh(&mut second, &owner);
    type_into(&mut second, "Second.\n");
    assert_eq!(
        second.reserve_edit(&owner, key("edit-2")),
        Err(NotReserved::Busy)
    );

    // The receipt settles the first's write and leaves the second's text and
    // pending tickets alone.
    let list = second.issue_list(&owner);
    let read = second.issue_read(&owner).unwrap();
    let receipt = done(json!({"digest": CHARLIE, "name": "local:persona-sorter", "version": 3}));
    assert_eq!(check(&mut owner, receipt), Checked::Made);
    assert_eq!(prompt(&second), "Sort the inbox.\nSecond.\n");
    assert_eq!(second.list_landed(&list, sorter_list()), Landed::Installed);
    assert_eq!(
        second.read_landed(&read, read_of("sorter", BRAVO, 2, true)),
        Landed::Installed
    );
    // Both were asked before the write settled, so they back no edit.
    assert_eq!(second.may_edit(&owner), Err(NotEligible::NoList));
    refresh(&mut second, &owner);
    assert!(second.reserve_edit(&owner, key("edit-2")).is_ok());
}

#[test]
fn a_late_first_answer_settles_only_the_owners_slot() {
    let mut owner = WriteOwner::new();
    let mut first = ready_to_edit(&owner, 1, mac());
    type_into(&mut first, "Urgent first.\n");
    let press = first.reserve_edit(&owner, key("edit-1")).unwrap();
    let dispatch = first.release(&mut owner, &press).unwrap();
    first.close();

    // Another opening holding a list from before the write, and one it
    // asks for while the write is out.
    let mut other = ready_to_edit(&owner, 2, mac());
    type_into(&mut other, "Other.\n");
    let list = other.issue_list(&owner);
    let read = other.issue_read(&owner).unwrap();

    let receipt = serde_json::to_vec(&json!({"result": {
        "digest": CHARLIE, "name": "local:persona-sorter", "version": 3,
    }}))
    .unwrap();
    assert!(matches!(
        owner.write_answered(dispatch.ticket(), Ok(&receipt)),
        Answered::Confirmed(_)
    ));
    assert!(owner.is_free(&mac()));
    assert_eq!(prompt(&other), "Sort the inbox.\nOther.\n");
    assert!(other.list().is_some());
    assert_eq!(other.may_edit(&owner), Err(NotEligible::NoList));
    // Its pending tickets are still the newest and land, but were asked
    // before the write settled.
    assert_eq!(other.list_landed(&list, sorter_list()), Landed::Installed);
    assert_eq!(
        other.read_landed(&read, read_of("sorter", BRAVO, 2, true)),
        Landed::Installed
    );
    assert_eq!(other.may_edit(&owner), Err(NotEligible::NoList));
    refresh(&mut other, &owner);
    assert!(other.may_edit(&owner).is_ok());
}

#[test]
fn a_second_computers_writes_are_independent() {
    let mut owner = WriteOwner::new();
    let (_, mac_sent) = unresolved_create(&mut owner, 1);
    let mut elsewhere = open(2, pc(), 1);
    let press = elsewhere
        .reserve_create(&owner, other_draft("elsewhere"), key("pc-first"))
        .unwrap();
    let pc_sent = elsewhere.release(&mut owner, &press).unwrap();
    owner.write_answered(pc_sent.ticket(), Err(&lost()));
    assert_eq!(owner.unresolved(&pc()), Some(pc_sent.write()));
    assert_eq!(owner.unresolved(&mac()), Some(mac_sent.write()));
    let (ticket, _) = owner.issue_check(&pc(), 1).unwrap();
    let made = done(json!({"digest": ALPHA, "name": "local:persona-elsewhere", "version": 1}));
    let made = serde_json::to_vec(&made).unwrap();
    assert_eq!(owner.check_landed(&ticket, Some(Ok(&made))), Checked::Made);
    assert!(owner.is_free(&pc()));
    assert!(!owner.is_free(&mac()));
}

// --- What the caller is given -----------------------------------------------------

#[test]
fn a_fork_returns_only_the_new_personas_identity() {
    let mut owner = WriteOwner::new();
    let mut opening = open(1, mac(), 1);
    let list = opening.issue_list(&owner);
    assert_eq!(
        opening.list_landed(&list, recorded_list()),
        Landed::Installed
    );
    let case = sample("fork-private");
    let press = opening
        .reserve_private_fork(
            &owner,
            slug("forked"),
            slot("triage", TRIAGE_V3),
            None,
            None,
            key("fork"),
        )
        .unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    assert_eq!(
        dispatch.write().body(),
        save_bytes(&case["request"]["params"])
    );
    let reply = reply_of(&case).unwrap();
    let Answered::Confirmed(Confirmed::Saved(receipt)) =
        owner.write_answered(dispatch.ticket(), Ok(&reply))
    else {
        panic!("the fork wasn't confirmed");
    };
    // A candidate to choose later: the opening's own choice is unchanged.
    assert_eq!(
        receipt.slot(),
        &slot(
            "forked",
            "ec31cf8c90147f6d58f8feda590622b8f5a952063616d01289b2bd60c4d0bfc7"
        )
    );
    assert_eq!(receipt.version(), 1);
    assert_eq!(opening.selection(), None);
}

#[test]
fn a_stale_edits_refusal_keeps_its_details_for_the_caller() {
    let mut owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1, mac());
    type_into(&mut opening, "Urgent first.\n");
    let press = opening.reserve_edit(&owner, key("edit-1")).unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    assert_eq!(
        owner.write_answered(dispatch.ticket(), Err(&recorded_refusal("stale"))),
        Answered::Refused(Refusal::EditStale {
            digest: TRIAGE_V3.into(),
            latest_digest: TRIAGE_V2.into(),
            latest_version: 2,
        })
    );
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\n");
}

// --- Settling an unresolved write by a read -------------------------------------------

/// The connection each opening here sends over, and the one made after it was
/// lost.
const FIRST: u64 = 1;
const NEXT: u64 = 2;

/// The sorter's v2 edited and sent from a new opening on the mac under the
/// key `first`, its answer lost: the write is unresolved.
fn unresolved_edit(owner: &mut WriteOwner, token: u64) -> Opening {
    let mut opening = ready_to_edit(owner, token, mac());
    type_into(&mut opening, "Archive what is done.\n");
    let press = opening.reserve_edit(owner, key("first")).unwrap();
    let dispatch = opening.release(owner, &press).unwrap();
    assert_eq!(
        owner.write_answered(dispatch.ticket(), Err(&lost())),
        Answered::Unresolved
    );
    opening
}

/// The sorter's v2 deleted from a new opening on the mac under the key
/// `first`, its answer lost.
fn unresolved_delete(owner: &mut WriteOwner, token: u64) {
    let mut opening = open(token, mac(), 1);
    let list = opening.issue_list(owner);
    opening.list_landed(&list, sorter_list());
    let press = opening
        .reserve_delete(owner, sorter_v2(), key("first"))
        .unwrap();
    let dispatch = opening.release(owner, &press).unwrap();
    assert_eq!(
        owner.write_answered(dispatch.ticket(), Err(&lost())),
        Answered::Unresolved
    );
}

/// Looks the write up over the connection it went out over.
fn check(owner: &mut WriteOwner, reply: Value) -> Checked {
    check_over(owner, FIRST, reply)
}

fn check_over(owner: &mut WriteOwner, generation: u64, reply: Value) -> Checked {
    let (ticket, _) = owner.issue_check(&mac(), generation).unwrap();
    owner.check_landed(&ticket, Some(Ok(&serde_json::to_vec(&reply).unwrap())))
}

fn not_recorded() -> Value {
    json!({"result": {"state": "not_recorded"}})
}

fn done(reply: Value) -> Value {
    json!({"result": {"state": "done", "reply": reply}})
}

fn create_done() -> Value {
    done(json!({"digest": ALPHA, "name": "local:persona-triage", "version": 1}))
}

#[test]
fn a_lost_create_ignores_matching_inventory_and_waits_for_its_receipt() {
    let mut owner = WriteOwner::new();
    let (mut opening, dispatch) = unresolved_create(&mut owner, 1);
    let epoch = owner.epoch(&mac());
    let (ticket, params) = owner.issue_check(&mac(), FIRST).unwrap();
    assert_eq!(
        params,
        Some(json!({"operation": "persona.save", "params": dispatch.write().params()}))
    );
    let inventory = json!({"result": {"personas": [row("triage", ALPHA, 1, true)]}});
    assert_eq!(
        owner.check_landed(&ticket, Some(Ok(&serde_json::to_vec(&inventory).unwrap()))),
        Checked::Unknown,
        "another client can make the same row"
    );
    assert_eq!(
        check(&mut owner, json!({"result": {"state": "not_recorded"}})),
        Checked::Unknown
    );
    assert_eq!(owner.unresolved(&mac()), Some(dispatch.write()));
    assert_eq!(owner.epoch(&mac()), epoch);
    assert_eq!(
        opening.reserve_create(&owner, triage_draft(), key("second")),
        Err(NotReserved::Busy)
    );

    assert_eq!(check(&mut owner, create_done()), Checked::Made);
    assert!(owner.is_free(&mac()));
    assert_eq!(owner.epoch(&mac()), epoch + 1);
    assert!(owner.is_spent(&key("first")));
}

/// The connection the request went over has ended and the service keeps
/// nothing of it: it never arrived. The person's next press is an ordinary
/// new write under a key of its own.
#[test]
fn a_write_the_service_never_got_frees_its_computer_once_connected_again() {
    let lose: [fn(&mut WriteOwner); 3] = [
        |owner| drop(unresolved_create(owner, 1)),
        |owner| drop(unresolved_edit(owner, 1)),
        |owner| unresolved_delete(owner, 1),
    ];
    for lose in lose {
        let mut owner = WriteOwner::new();
        lose(&mut owner);
        let epoch = owner.epoch(&mac());
        assert_eq!(check(&mut owner, not_recorded()), Checked::Unknown);
        assert_eq!(fresh_create(&owner, "second"), Err(NotReserved::Busy));

        assert_eq!(
            check_over(&mut owner, NEXT, not_recorded()),
            Checked::NotMade
        );
        assert!(owner.is_free(&mac()));
        assert_eq!(owner.epoch(&mac()), epoch + 1);
        assert_eq!(fresh_create(&owner, "first"), Err(NotReserved::KeySpent));
        assert!(fresh_create(&owner, "second").is_ok());
    }
}

/// Each newer connection is worth one lookup, whatever the ones before it
/// said, and an answer to a lookup over an earlier one is too late.
#[test]
fn a_lookup_is_due_once_over_each_newer_connection() {
    let mut owner = WriteOwner::new();
    assert!(!owner.check_due(&mac(), NEXT), "nothing went out");
    let (_, dispatch) = unresolved_create(&mut owner, 1);
    assert!(!owner.check_due(&mac(), FIRST));
    let (early, _) = owner.issue_check(&mac(), FIRST).unwrap();
    assert!(owner.check_due(&mac(), NEXT));

    let (newer, params) = owner.issue_check(&mac(), NEXT).unwrap();
    assert!(params.is_some(), "the earlier lookup isn't joined");
    assert!(!owner.check_due(&mac(), NEXT));
    let absent = serde_json::to_vec(&not_recorded()).unwrap();
    assert_eq!(
        owner.check_landed(&early, Some(Ok(&absent))),
        Checked::Stale
    );
    assert_eq!(
        owner.check_landed(&newer, Some(Err(&lost()))),
        Checked::Unknown
    );
    assert_eq!(owner.unresolved(&mac()), Some(dispatch.write()));
    assert!(!owner.check_due(&mac(), NEXT), "not over and over");
    assert!(owner.check_due(&mac(), NEXT + 1));
    // Another press of Check again still asks.
    assert_eq!(
        check_over(&mut owner, NEXT, not_recorded()),
        Checked::NotMade
    );
    assert!(!owner.check_due(&mac(), NEXT + 1));
}

#[test]
fn a_check_with_transport_failure_or_key_conflict_leaves_the_write_unresolved() {
    let mut owner = WriteOwner::new();
    let (_, dispatch) = unresolved_create(&mut owner, 1);
    let conflict = CallError::Module(
        serde_json::from_value(json!({
            "code": "request_key_conflict", "message": "Different details."
        }))
        .unwrap(),
    );
    for reply in [None, Some(Err(&lost())), Some(Err(&conflict))] {
        let (ticket, _) = owner.issue_check(&mac(), NEXT).unwrap();
        assert_eq!(owner.check_landed(&ticket, reply), Checked::Unknown);
    }
    assert_eq!(owner.unresolved(&mac()), Some(dispatch.write()));
}

#[test]
fn receipt_checks_reject_ambiguous_envelopes_and_wrong_write_results() {
    let mut owner = WriteOwner::new();
    let (_, dispatch) = unresolved_create(&mut owner, 1);
    let made = create_done();
    let reply = &made["result"]["reply"];
    let positional = json!([ALPHA, "local:persona-triage", 1]);
    let version = done(json!({"digest": ALPHA, "name": "local:persona-triage", "version": 2}));
    for bad in [
        made["result"].to_string(),
        json!({"state": "not_recorded"}).to_string(),
        json!({"result": {"state": "not_recorded", "reply": reply}}).to_string(),
        json!({"result": reply}).to_string(),
        json!({"result": {"state": "unknown", "reply": reply}}).to_string(),
        json!({"result": {"state": {"done": null}, "reply": reply}}).to_string(),
        json!({"result": {"state": "done"}}).to_string(),
        json!({"result": made["result"], "error": null}).to_string(),
        done(positional).to_string(),
        version.to_string(),
        format!(r#"{{"result": {r}, "result": {r}}}"#, r = made["result"]),
        format!(r#"{{"result": {{"state":"not_recorded","state":"done","reply":{reply}}}}}"#),
        format!(r#"{{"result": {{"state":"done","reply":{reply},"reply":{reply}}}}}"#),
        format!(
            r#"{{"result": {{"state":"done","reply":{{"digest":"{ALPHA}","name":"local:persona-triage","version":2,"version":1}}}}}}"#
        ),
    ] {
        let (ticket, _) = owner.issue_check(&mac(), NEXT).unwrap();
        assert_eq!(
            owner.check_landed(&ticket, Some(Ok(bad.as_bytes()))),
            Checked::Unknown,
            "{bad}"
        );
        assert_eq!(owner.unresolved(&mac()), Some(dispatch.write()));
    }
    assert_eq!(check(&mut owner, made), Checked::Made);
}

#[test]
fn concurrent_checks_share_a_ticket_spent_once_and_a_later_check_ignores_it() {
    let mut owner = WriteOwner::new();
    let _ = unresolved_create(&mut owner, 1);
    let (first, params) = owner.issue_check(&mac(), FIRST).unwrap();
    let (joined, none) = owner.issue_check(&mac(), FIRST).unwrap();
    assert!(params.is_some());
    assert_eq!(first, joined);
    assert_eq!(none, None);
    assert_eq!(owner.check_landed(&first, None), Checked::Unknown);

    let (newer, params) = owner.issue_check(&mac(), FIRST).unwrap();
    assert_ne!(first, newer);
    assert!(params.is_some());
    let made = serde_json::to_vec(&create_done()).unwrap();
    assert_eq!(owner.check_landed(&first, Some(Ok(&made))), Checked::Stale);
    assert!(!owner.is_free(&mac()));
    assert_eq!(owner.check_landed(&newer, Some(Ok(&made))), Checked::Made);
    // A ticket lands once.
    assert_eq!(owner.check_landed(&newer, Some(Ok(&made))), Checked::Stale);
}

#[test]
fn nothing_is_checked_while_a_write_awaits_its_answer_or_none_is_out() {
    let mut owner = WriteOwner::new();
    assert_eq!(owner.issue_check(&mac(), FIRST), None);
    let mut opening = open(1, mac(), 1);
    let press = opening
        .reserve_create(&owner, triage_draft(), key("first"))
        .unwrap();
    let dispatch = opening.release(&mut owner, &press).unwrap();
    assert_eq!(owner.issue_check(&mac(), FIRST), None);
    owner.write_answered(dispatch.ticket(), Err(&lost()));
    assert!(owner.issue_check(&mac(), FIRST).is_some());
    // Another computer has nothing to check.
    assert_eq!(owner.issue_check(&pc(), FIRST), None);
}

#[test]
fn a_lost_edit_requires_a_receipt_for_the_edited_persona() {
    let mut owner = WriteOwner::new();
    unresolved_edit(&mut owner, 1);
    let wrong = done(json!({"digest": CHARLIE, "name": "local:persona-other", "version": 3}));
    assert_eq!(check(&mut owner, wrong), Checked::Unknown);
    let newer = done(json!({"digest": CHARLIE, "name": "local:persona-sorter", "version": 3}));
    assert_eq!(check(&mut owner, newer), Checked::Made);
    assert!(owner.is_free(&mac()));
}

#[test]
fn a_lost_delete_ignores_a_disappearing_row_and_requires_its_digest() {
    let mut owner = WriteOwner::new();
    unresolved_delete(&mut owner, 1);
    let gone = json!({"result": {"personas": [row("sorter", ALPHA, 1, true)]}});
    assert_eq!(check(&mut owner, gone), Checked::Unknown);
    assert_eq!(
        check(&mut owner, done(json!({"digest": ALPHA}))),
        Checked::Unknown
    );
    assert_eq!(
        check(&mut owner, done(json!({"digest": BRAVO}))),
        Checked::Made
    );
    assert!(owner.is_free(&mac()));
}
