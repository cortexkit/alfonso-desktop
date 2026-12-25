//! The editor's list and read tickets, its write epochs and what each change
//! needs, played with the recorded list and reads and with made-up ones of
//! fictional personas for the shapes the recordings don't hold.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::persona_authoring::{
    Digest, Failure, Slug,
    private::{Installed, KeptVersion, list_reply, read_reply},
};

const SAVE_OPS: &str = include_str!("../../../../../fixtures/persona-authoring-v1/save-ops.json");

/// The recorded list's Triage versions: v2 (not latest) and v3 (latest).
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

fn slot(name: &str, version_digest: &str) -> SlotReference {
    SlotReference {
        slug: Slug::parse(name).unwrap(),
        digest: digest(version_digest),
    }
}

fn mac() -> ComputerId {
    ComputerId::new("computer-mac")
}

fn pc() -> ComputerId {
    ComputerId::new("computer-pc")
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

/// The sorter list with one row the reader can't read, so it is incomplete.
fn incomplete_sorter_list() -> Result<PersonaList, Failure> {
    let list = listed(&[
        row("sorter", ALPHA, 1, false),
        row("sorter", BRAVO, 2, true),
        json!(["a", "positional", "row"]),
    ]);
    assert!(!list.as_ref().unwrap().is_complete());
    list
}

fn unanswered() -> Failure {
    Failure::Unanswered { maybe_sent: false }
}

/// A made-up `persona.read` of the sorter persona.
fn sorter_read(version_digest: &str, version: u64, latest: bool) -> Result<KeptVersion, Failure> {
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
        "name": "local:persona-sorter",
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

/// The service's refusal of a read of a version that isn't there, as the
/// recorded `missing-read` gives it, for any digest.
fn missing(version_digest: &str) -> Result<KeptVersion, Failure> {
    let mut case = sample("missing-read");
    case["reply"]["detail"]["digest"] = json!(version_digest);
    read_reply(
        &digest(version_digest),
        reply_of(&case).as_ref().map(Vec::as_slice),
    )
}

fn sorter_v2() -> SlotReference {
    slot("sorter", BRAVO)
}

fn opening(token: u64, computer: ComputerId, generation: u64) -> Opening {
    Opening::new(OpeningToken(token), computer, generation)
}

/// An opening on the mac with the sorter's v2 chosen, listed and read, so
/// it may be edited.
fn ready_to_edit(owner: &WriteOwner, token: u64) -> Opening {
    let mut opening = opening(token, mac(), 1);
    opening.select(Some(sorter_v2()));
    refresh(&mut opening, owner);
    assert!(opening.may_edit(owner).is_ok());
    opening
}

/// A fresh list and read of the sorter's v2, landing in order.
fn refresh(opening: &mut Opening, owner: &WriteOwner) {
    let list = opening.issue_list(owner);
    assert_eq!(opening.list_landed(&list, sorter_list()), Landed::Installed);
    let read = opening.issue_read(owner).unwrap();
    assert_eq!(
        opening.read_landed(&read, sorter_read(BRAVO, 2, true)),
        Landed::Installed
    );
}

fn type_into(opening: &mut Opening, words: &str) {
    assert!(opening.edit(|text| text.prompt.push_str(words)));
}

fn prompt(opening: &Opening) -> &str {
    &opening.text().unwrap().prompt
}

fn package(name: &str) -> PackageName {
    PackageName::parse(name).unwrap()
}

fn installed(name: &str, kind: PackageKind, version: &str) -> Installed {
    Installed {
        name: package(name),
        kind,
        version: version.to_owned(),
    }
}

fn selection(revision: u64, installed: Vec<Installed>) -> InstalledSelection {
    InstalledSelection {
        revision,
        installed,
    }
}

fn writer_persona(revision: u64) -> InstalledSelection {
    selection(
        revision,
        vec![installed("@acme/writer", PackageKind::Persona, "1.2.0")],
    )
}

fn exact(version: &str) -> ExactVersion {
    ExactVersion::parse(version).unwrap()
}

// --- Openings and the write owner ---------------------------------------------------

#[test]
fn a_new_opening_needs_fresh_reads_whatever_another_opening_holds() {
    let owner = WriteOwner::new();
    let first = ready_to_edit(&owner, 1);
    let mut second = opening(2, mac(), 1);
    assert_eq!(second.may_edit(&owner), Err(NotEligible::NothingSelected));
    second.select(Some(sorter_v2()));
    assert_eq!(second.may_edit(&owner), Err(NotEligible::NoList));
    assert_eq!(
        second.may_fork_private(&owner, &sorter_v2()),
        Err(NotEligible::NoList)
    );
    assert_eq!(second.text(), None);
    assert!(first.may_edit(&owner).is_ok());
}

#[test]
fn a_ticket_lands_only_in_the_opening_that_asked() {
    let owner = WriteOwner::new();
    let mut first = opening(1, mac(), 1);
    let mut second = opening(2, mac(), 1);
    first.select(Some(sorter_v2()));
    second.select(Some(sorter_v2()));
    let list = first.issue_list(&owner);
    let read = first.issue_read(&owner).unwrap();
    // The second opening gave out tickets with the same numbers.
    second.issue_list(&owner);
    second.issue_read(&owner).unwrap();
    assert_eq!(second.list_landed(&list, sorter_list()), Landed::Stale);
    assert_eq!(
        second.read_landed(&read, sorter_read(BRAVO, 2, true)),
        Landed::Stale
    );
    assert_eq!(second.list(), None);
    assert_eq!(second.text(), None);
}

#[test]
fn each_computer_has_its_own_write_epoch() {
    let mut owner = WriteOwner::new();
    assert_eq!(owner.epoch(&mac()), 0);
    owner.write_dispatched(&mac());
    assert_eq!(owner.epoch(&mac()), 1);
    assert_eq!(owner.epoch(&pc()), 0);
    owner.write_settled(&mac());
    assert_eq!(owner.epoch(&mac()), 2);
    assert_eq!(owner.epoch(&pc()), 0);
}

#[test]
fn a_reconnection_drops_reads_and_tickets_but_keeps_the_typed_text() {
    let owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1);
    type_into(&mut opening, "Urgent first.\n");
    opening.set_installed(writer_persona(1)).unwrap();
    let old_list = opening.issue_list(&owner);
    let old_read = opening.issue_read(&owner).unwrap();

    opening.reconnect(2);
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NoList));
    assert_eq!(opening.list(), None);
    assert_eq!(opening.installed(), None);
    assert_eq!(opening.selection(), Some(&sorter_v2()));
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\n");
    // Answers asked over the old connection never land.
    assert_eq!(opening.list_landed(&old_list, sorter_list()), Landed::Stale);
    assert_eq!(
        opening.read_landed(&old_read, sorter_read(BRAVO, 2, true)),
        Landed::Stale
    );
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NoList));

    // A refresh confirming the version the text was drafted against brings
    // the edit back, with the text as typed.
    refresh(&mut opening, &owner);
    assert!(opening.may_edit(&owner).is_ok());
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\n");
}

#[test]
fn a_refresh_after_reconnecting_that_finds_another_version_gives_no_edit_and_no_rebase() {
    let owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1);
    type_into(&mut opening, "Urgent first.\n");
    opening.reconnect(2);
    // Meanwhile the same digest came back as v3, the latest.
    let list = opening.issue_list(&owner);
    assert_eq!(
        opening.list_landed(
            &list,
            listed(&[
                row("sorter", ALPHA, 1, false),
                row("sorter", BRAVO, 3, true),
            ])
        ),
        Landed::Installed
    );
    let read = opening.issue_read(&owner).unwrap();
    assert_eq!(
        opening.read_landed(&read, sorter_read(BRAVO, 3, true)),
        Landed::Withdrew
    );
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotRead));
    assert_eq!(opening.loaded().unwrap().version(), 2);
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\n");
}

#[test]
fn another_computer_needs_its_version_chosen_again() {
    let owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1);
    type_into(&mut opening, "Urgent first.\n");
    let list = opening.issue_list(&owner);
    let revision = opening.revision();

    opening.switch_computer(pc(), 1);
    assert_eq!(opening.selection(), None);
    assert!(opening.revision() > revision);
    assert_eq!(opening.list_landed(&list, sorter_list()), Landed::Stale);
    // The same digest on the other computer is another persona: nothing
    // typed on the mac and no read of it carries over.
    opening.select(Some(sorter_v2()));
    assert_eq!(opening.text(), None);
    let list = opening.issue_list(&owner);
    opening.list_landed(&list, sorter_list());
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotRead));

    // Back on the mac the text typed there is still there, but it needs
    // fresh reads again.
    opening.switch_computer(mac(), 3);
    opening.select(Some(sorter_v2()));
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\n");
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NoList));
}

// --- List tickets -----------------------------------------------------------------

#[test]
fn lists_landing_in_reverse_order_keep_the_newest() {
    let owner = WriteOwner::new();
    let mut opening = opening(1, mac(), 1);
    let older = opening.issue_list(&owner);
    let newer = opening.issue_list(&owner);
    assert_eq!(
        opening.list_landed(&newer, sorter_list()),
        Landed::Installed
    );
    // The older one asked the same thing, but lands after the newer one.
    assert_eq!(
        opening.list_landed(&older, listed(&[row("sorter", CHARLIE, 1, true)])),
        Landed::Stale
    );
    assert_eq!(opening.list().unwrap().rows().len(), 2);
    assert!(opening.may_fork_private(&owner, &sorter_v2()).is_ok());
    assert_eq!(
        opening.may_fork_private(&owner, &slot("sorter", CHARLIE)),
        Err(NotEligible::NotSelectable)
    );
}

#[test]
fn an_older_complete_list_after_a_newer_failed_one_restores_nothing() {
    let owner = WriteOwner::new();
    let mut opening = opening(1, mac(), 1);
    let first = opening.issue_list(&owner);
    opening.list_landed(&first, sorter_list());
    assert!(opening.may_fork_private(&owner, &sorter_v2()).is_ok());

    let older = opening.issue_list(&owner);
    let newer = opening.issue_list(&owner);
    assert_eq!(
        opening.list_landed(&newer, Err(unanswered())),
        Landed::Withdrew
    );
    assert!(opening.list_failed());
    assert_eq!(opening.list(), None);
    assert_eq!(opening.list_landed(&older, sorter_list()), Landed::Stale);
    assert_eq!(opening.list(), None);
    assert_eq!(
        opening.may_fork_private(&owner, &sorter_v2()),
        Err(NotEligible::NoList)
    );
}

#[test]
fn an_older_complete_list_after_a_newer_incomplete_one_restores_nothing() {
    let owner = WriteOwner::new();
    let mut opening = opening(1, mac(), 1);
    opening.select(Some(sorter_v2()));
    let older = opening.issue_list(&owner);
    let newer = opening.issue_list(&owner);
    assert_eq!(
        opening.list_landed(&newer, incomplete_sorter_list()),
        Landed::Installed
    );
    // The rows it could read are shown, but it backs no change.
    assert_eq!(opening.list().unwrap().rows().len(), 2);
    assert_eq!(opening.list_landed(&older, sorter_list()), Landed::Stale);
    assert_eq!(
        opening.may_fork_private(&owner, &sorter_v2()),
        Err(NotEligible::NoList)
    );
    let read = opening.issue_read(&owner).unwrap();
    opening.read_landed(&read, sorter_read(BRAVO, 2, true));
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NoList));
}

#[test]
fn asking_again_with_nothing_changed_still_gives_a_new_ticket() {
    let owner = WriteOwner::new();
    let mut opening = opening(1, mac(), 1);
    opening.select(Some(sorter_v2()));
    let first = opening.issue_list(&owner);
    let second = opening.issue_list(&owner);
    assert_ne!(first, second);
    assert_eq!(opening.list_landed(&first, sorter_list()), Landed::Stale);
    let first = opening.issue_read(&owner).unwrap();
    let second = opening.issue_read(&owner).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        opening.read_landed(&first, sorter_read(BRAVO, 2, true)),
        Landed::Stale
    );
    assert_eq!(opening.text(), None);
}

// --- Read tickets -----------------------------------------------------------------

#[test]
fn a_first_read_landing_after_the_draft_moved_loads_nothing() {
    let owner = WriteOwner::new();
    let mut opening = opening(1, mac(), 1);
    opening.select(Some(slot("sorter", ALPHA)));
    let read_a = opening.issue_read(&owner).unwrap();
    // A→B→A: the version chosen is the same as when the read was asked,
    // but it was chosen again since.
    opening.select(Some(sorter_v2()));
    opening.select(Some(slot("sorter", ALPHA)));
    assert_eq!(
        opening.read_landed(&read_a, sorter_read(ALPHA, 1, false)),
        Landed::Stale
    );
    assert_eq!(opening.text(), None);
    let read_a = opening.issue_read(&owner).unwrap();
    assert_eq!(
        opening.read_landed(&read_a, sorter_read(ALPHA, 1, false)),
        Landed::Installed
    );
    assert_eq!(prompt(&opening), "Sort the inbox.\n");
}

#[test]
fn a_read_landing_after_editing_keeps_the_text_and_confirms_nothing() {
    let owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1);
    let read = opening.issue_read(&owner).unwrap();
    type_into(&mut opening, "Urgent first.\n");
    let earlier = opening.may_edit(&owner).unwrap();
    assert_eq!(
        opening.read_landed(&read, sorter_read(BRAVO, 2, true)),
        Landed::Unchanged
    );
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\n");
    // The evidence from before stands; the edit rests on the same tickets.
    assert_eq!(opening.may_edit(&owner), Ok(earlier));
}

#[test]
fn an_edit_returning_to_a_version_chosen_before_keeps_its_text_but_reads_again() {
    let owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1);
    type_into(&mut opening, "Urgent first.\n");
    let read = opening.issue_read(&owner).unwrap();
    opening.select(Some(slot("sorter", ALPHA)));
    opening.select(Some(sorter_v2()));
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\n");
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotRead));
    assert_eq!(
        opening.read_landed(&read, sorter_read(BRAVO, 2, true)),
        Landed::Stale
    );
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotRead));
    let read = opening.issue_read(&owner).unwrap();
    assert_eq!(
        opening.read_landed(&read, sorter_read(BRAVO, 2, true)),
        Landed::Installed
    );
    assert!(opening.may_edit(&owner).is_ok());
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\n");
}

#[test]
fn an_older_read_landing_after_a_newer_missing_one_restores_nothing() {
    let owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1);
    type_into(&mut opening, "Urgent first.\n");
    let older = opening.issue_read(&owner).unwrap();
    let newer = opening.issue_read(&owner).unwrap();
    assert_eq!(
        opening.read_landed(&newer, missing(BRAVO)),
        Landed::Withdrew
    );
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotRead));
    assert_eq!(
        opening.read_landed(&older, sorter_read(BRAVO, 2, true)),
        Landed::Stale
    );
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotRead));
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\n");
}

#[test]
fn the_recorded_missing_read_withdraws_the_recorded_versions_evidence() {
    let owner = WriteOwner::new();
    let mut opening = opening(1, mac(), 1);
    opening.select(Some(slot("triage", TRIAGE_V3)));
    let older = opening.issue_read(&owner).unwrap();
    let newer = opening.issue_read(&owner).unwrap();
    assert!(matches!(
        recorded_read("missing-read"),
        Err(Failure::Refused(_))
    ));
    assert_eq!(
        opening.read_landed(&newer, recorded_read("missing-read")),
        Landed::Withdrew
    );
    assert_eq!(
        opening.read_landed(&older, recorded_read("read")),
        Landed::Stale
    );
    assert_eq!(opening.text(), None);
}

#[test]
fn a_newest_refresh_overtaken_by_typing_that_fails_leaves_no_edit() {
    for (what, failing) in [
        ("missing", missing(BRAVO)),
        ("not latest", sorter_read(BRAVO, 2, false)),
        ("another version", sorter_read(BRAVO, 3, true)),
        ("unanswered", Err(unanswered())),
    ] {
        let owner = WriteOwner::new();
        let mut opening = ready_to_edit(&owner, 1);
        let earlier = opening.may_edit(&owner).unwrap();
        let read = opening.issue_read(&owner).unwrap();
        type_into(&mut opening, "Urgent first.\n");
        assert_eq!(
            opening.read_landed(&read, failing),
            Landed::Withdrew,
            "{what}"
        );
        assert_eq!(
            opening.may_edit(&owner),
            Err(NotEligible::NotRead),
            "{what}"
        );
        assert_eq!(
            prompt(&opening),
            "Sort the inbox.\nUrgent first.\n",
            "{what}"
        );

        // A fresh matching read brings the edit back, resting on new
        // tickets, so nothing reviewed against the earlier success matches.
        let read = opening.issue_read(&owner).unwrap();
        assert_eq!(
            opening.read_landed(&read, sorter_read(BRAVO, 2, true)),
            Landed::Installed,
            "{what}"
        );
        let restored = opening.may_edit(&owner).unwrap();
        assert_ne!(restored.tickets(), earlier.tickets(), "{what}");
        assert_ne!(restored, earlier, "{what}");
        assert_eq!(
            prompt(&opening),
            "Sort the inbox.\nUrgent first.\n",
            "{what}"
        );
    }
}

#[test]
fn a_superseded_reads_failure_revokes_nothing() {
    let owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1);
    let older = opening.issue_read(&owner).unwrap();
    let newer = opening.issue_read(&owner).unwrap();
    assert_eq!(
        opening.read_landed(&newer, sorter_read(BRAVO, 2, true)),
        Landed::Installed
    );
    let current = opening.may_edit(&owner).unwrap();
    assert_eq!(opening.read_landed(&older, missing(BRAVO)), Landed::Stale);
    assert_eq!(opening.may_edit(&owner), Ok(current));
}

#[test]
fn a_read_of_another_persona_for_the_digest_loads_nothing() {
    let owner = WriteOwner::new();
    let mut opening = opening(1, mac(), 1);
    opening.select(Some(slot("other", BRAVO)));
    let read = opening.issue_read(&owner).unwrap();
    assert_eq!(
        opening.read_landed(&read, sorter_read(BRAVO, 2, true)),
        Landed::Withdrew
    );
    assert_eq!(opening.text(), None);
}

// --- Write epochs -----------------------------------------------------------------

#[test]
fn a_list_asked_before_a_write_went_out_backs_nothing_after_it() {
    let mut owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1);
    let list = opening.issue_list(&owner);
    let read = opening.issue_read(&owner).unwrap();
    owner.write_dispatched(&mac());
    // What was held and what lands afterwards both predate the write.
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NoList));
    assert_eq!(opening.list_landed(&list, sorter_list()), Landed::Installed);
    assert_eq!(
        opening.read_landed(&read, sorter_read(BRAVO, 2, true)),
        Landed::Installed
    );
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NoList));
    assert_eq!(
        opening.may_fork_private(&owner, &sorter_v2()),
        Err(NotEligible::NoList)
    );

    // A list asked while the write was out lands after its outcome.
    let list = opening.issue_list(&owner);
    let read = opening.issue_read(&owner).unwrap();
    owner.write_settled(&mac());
    opening.list_landed(&list, sorter_list());
    opening.read_landed(&read, sorter_read(BRAVO, 2, true));
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NoList));

    // A list alone is not enough: the read must also be asked afresh.
    let list = opening.issue_list(&owner);
    opening.list_landed(&list, sorter_list());
    assert!(opening.may_fork_private(&owner, &sorter_v2()).is_ok());
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotRead));
    let read = opening.issue_read(&owner).unwrap();
    opening.read_landed(&read, sorter_read(BRAVO, 2, true));
    assert!(opening.may_edit(&owner).is_ok());
}

#[test]
fn a_write_on_one_opening_withdraws_authority_from_every_opening_of_its_computer_only() {
    let mut owner = WriteOwner::new();
    let mut writer = ready_to_edit(&owner, 1);
    let mut other = ready_to_edit(&owner, 2);
    type_into(&mut other, "Other window.\n");
    let pending = other.issue_read(&owner).unwrap();
    let mut elsewhere = opening(3, pc(), 1);
    elsewhere.select(Some(sorter_v2()));
    refresh(&mut elsewhere, &owner);

    owner.write_dispatched(&mac());
    owner.write_settled(&mac());
    for opening in [&writer, &other] {
        assert_eq!(opening.may_edit(&owner), Err(NotEligible::NoList));
    }
    assert!(elsewhere.may_edit(&owner).is_ok());
    // The other opening's text and its ticket are untouched: the read it
    // asked before the write still lands, but backs nothing.
    assert_eq!(prompt(&other), "Sort the inbox.\nOther window.\n");
    assert_eq!(
        other.read_landed(&pending, sorter_read(BRAVO, 2, true)),
        Landed::Installed
    );
    assert_eq!(other.may_edit(&owner), Err(NotEligible::NoList));
    let list = other.issue_list(&owner);
    other.list_landed(&list, sorter_list());
    assert_eq!(other.may_edit(&owner), Err(NotEligible::NotRead));
    let read = other.issue_read(&owner).unwrap();
    other.read_landed(&read, sorter_read(BRAVO, 2, true));
    assert!(other.may_edit(&owner).is_ok());
    assert_eq!(prompt(&other), "Sort the inbox.\nOther window.\n");

    refresh(&mut writer, &owner);
    assert!(writer.may_edit(&owner).is_ok());
}

// --- What each change needs ---------------------------------------------------------

#[test]
fn an_edit_rests_on_a_latest_listed_row_and_a_matching_latest_read() {
    let owner = WriteOwner::new();
    let opening = ready_to_edit(&owner, 1);
    let edit = opening.may_edit(&owner).unwrap();
    assert_eq!(edit.slot(), &sorter_v2());
    assert_eq!(edit.version(), 2);
    assert_eq!(edit.binding(), &opening.binding());
    assert_eq!(edit.revision(), opening.revision());
    assert_eq!(edit.epoch(), 0);
}

#[test]
fn an_edit_is_told_stale_once_the_text_changes() {
    let owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1);
    let before = opening.may_edit(&owner).unwrap();
    type_into(&mut opening, "Urgent first.\n");
    let after = opening.may_edit(&owner).unwrap();
    assert_ne!(before, after);
    assert_eq!(before.tickets(), after.tickets());
    // Text that changes nothing moves nothing.
    assert!(!opening.edit(|_| {}));
    assert_eq!(opening.may_edit(&owner), Ok(after));
}

#[test]
fn the_recorded_versions_that_cant_be_edited() {
    let owner = WriteOwner::new();
    let edit_after = |chosen: SlotReference, read: &str| {
        let mut opening = opening(1, mac(), 1);
        opening.select(Some(chosen));
        let list = opening.issue_list(&owner);
        assert_eq!(
            opening.list_landed(&list, recorded_list()),
            Landed::Installed
        );
        let ticket = opening.issue_read(&owner).unwrap();
        assert_eq!(
            opening.read_landed(&ticket, recorded_read(read)),
            Landed::Installed
        );
        opening.may_edit(&owner)
    };
    // v2 is listed but isn't the latest, though its read says it is.
    assert_eq!(
        edit_after(slot("triage", TRIAGE_V2), "read-edited"),
        Err(NotEligible::NotLatest)
    );
    // The read says v1 of the digest the list has as v3.
    assert_eq!(
        edit_after(slot("triage", TRIAGE_V3), "read"),
        Err(NotEligible::OtherVersion)
    );
}

#[test]
fn a_list_latest_row_whose_read_says_not_latest_cant_be_edited() {
    let owner = WriteOwner::new();
    let mut opening = opening(1, mac(), 1);
    opening.select(Some(sorter_v2()));
    let list = opening.issue_list(&owner);
    opening.list_landed(&list, sorter_list());
    let read = opening.issue_read(&owner).unwrap();
    assert_eq!(
        opening.read_landed(&read, sorter_read(BRAVO, 2, false)),
        Landed::Installed
    );
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotLatest));
}

#[test]
fn a_historical_version_reads_with_no_list_and_never_edits() {
    let owner = WriteOwner::new();
    let mut opening = opening(1, mac(), 1);
    opening.select(Some(slot("sorter", ALPHA)));
    let read = opening.issue_read(&owner).unwrap();
    assert_eq!(read.digest(), &digest(ALPHA));
    assert_eq!(
        opening.read_landed(&read, sorter_read(ALPHA, 1, false)),
        Landed::Installed
    );
    assert_eq!(opening.loaded().unwrap().version(), 1);
    let list = opening.issue_list(&owner);
    opening.list_landed(&list, sorter_list());
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotLatest));
    // An older version may still be forked.
    assert!(
        opening
            .may_fork_private(&owner, &slot("sorter", ALPHA))
            .is_ok()
    );
}

#[test]
fn a_private_fork_needs_a_selectable_row_of_a_current_complete_list() {
    let owner = WriteOwner::new();
    let mut opening = opening(1, mac(), 1);
    let mut held_back = row("held", CHARLIE, 1, true);
    held_back["selectable"] = json!(false);
    let list = opening.issue_list(&owner);
    opening.list_landed(
        &list,
        listed(&[
            row("sorter", ALPHA, 1, false),
            row("sorter", BRAVO, 2, true),
            held_back,
        ]),
    );
    let fork = opening
        .may_fork_private(&owner, &slot("sorter", ALPHA))
        .unwrap();
    assert_eq!(fork.slot(), &slot("sorter", ALPHA));
    assert_eq!(fork.epoch(), 0);
    assert_eq!(fork.binding(), &opening.binding());
    assert_eq!(
        opening.may_fork_private(&owner, &slot("held", CHARLIE)),
        Err(NotEligible::NotSelectable)
    );
    // The digest under another name is not the row.
    assert_eq!(
        opening.may_fork_private(&owner, &slot("other", ALPHA)),
        Err(NotEligible::NotSelectable)
    );

    // Rows that contradict each other are never forked, in either order.
    for rows in [
        [row("sorter", ALPHA, 1, true), row("sorter", BRAVO, 2, true)],
        [row("sorter", BRAVO, 2, true), row("sorter", ALPHA, 1, true)],
    ] {
        let list = opening.issue_list(&owner);
        opening.list_landed(&list, listed(&rows));
        assert_eq!(
            opening.may_fork_private(&owner, &slot("sorter", ALPHA)),
            Err(NotEligible::NotSelectable)
        );
    }
}

#[test]
fn a_new_persona_needs_no_list_and_a_catalog_base_needs_the_installed_selection() {
    let mut opening = opening(1, mac(), 1);
    let none = opening.may_create(None).unwrap();
    assert_eq!(none.selection_revision(), None);
    assert_eq!(none.binding(), &opening.binding());
    assert_eq!(
        opening
            .may_create(Some(&Base::Builtin))
            .unwrap()
            .selection_revision(),
        None
    );
    let writer = Base::Catalog(package("@acme/writer"));
    assert_eq!(
        opening.may_create(Some(&writer)),
        Err(NotEligible::Blocked(Blocked::NoSelection {
            name: package("@acme/writer")
        }))
    );
    opening.set_installed(writer_persona(4)).unwrap();
    assert_eq!(
        opening
            .may_create(Some(&writer))
            .unwrap()
            .selection_revision(),
        Some(4)
    );
}

#[test]
fn a_catalog_fork_needs_exactly_one_installed_persona_at_the_version_chosen() {
    let writer = package("@acme/writer");
    let mut opening = opening(1, mac(), 1);
    assert_eq!(
        opening.may_fork_catalog(&writer, &exact("1.2.0")),
        Err(NotEligible::Blocked(Blocked::NoSelection {
            name: writer.clone()
        }))
    );
    opening.set_installed(writer_persona(1)).unwrap();
    let fork = opening.may_fork_catalog(&writer, &exact("1.2.0")).unwrap();
    assert_eq!(fork.selection_revision(), 1);
    assert_eq!(fork.binding(), &opening.binding());
    // Another version is never forked in its place.
    assert_eq!(
        opening.may_fork_catalog(&writer, &exact("1.3.0")),
        Err(NotEligible::Blocked(Blocked::OtherVersion {
            name: writer.clone()
        }))
    );
    let blocked = |opening: &mut Opening, revision, entries| {
        opening.set_installed(selection(revision, entries)).unwrap();
        opening.may_fork_catalog(&writer, &exact("1.2.0"))
    };
    let name = writer.clone();
    assert_eq!(
        blocked(&mut opening, 2, vec![]),
        Err(NotEligible::Blocked(Blocked::NotInstalled {
            name: name.clone()
        }))
    );
    assert_eq!(
        blocked(
            &mut opening,
            3,
            vec![
                installed("@acme/writer", PackageKind::Persona, "1.2.0"),
                installed("@acme/writer", PackageKind::Persona, "1.2.0"),
            ]
        ),
        Err(NotEligible::Blocked(Blocked::Duplicate {
            name: name.clone()
        }))
    );
    assert_eq!(
        blocked(
            &mut opening,
            4,
            vec![
                installed("@acme/writer", PackageKind::Persona, "1.2.0"),
                installed("@acme/writer", PackageKind::Persona, "1.3.0"),
            ]
        ),
        Err(NotEligible::Blocked(Blocked::TwoVersions {
            name: name.clone()
        }))
    );
    assert_eq!(
        blocked(
            &mut opening,
            5,
            vec![installed("@acme/writer", PackageKind::Skill, "1.2.0")]
        ),
        Err(NotEligible::Blocked(Blocked::WrongKind {
            name: name.clone()
        }))
    );
    assert_eq!(
        blocked(
            &mut opening,
            6,
            vec![installed("@acme/writer", PackageKind::Persona, "^1.2.0")]
        ),
        Err(NotEligible::Blocked(Blocked::NotExact { name }))
    );
}

// --- The installed selection --------------------------------------------------------

#[test]
fn the_installed_selection_is_bound_to_its_computer_and_connection() {
    let writer = package("@acme/writer");
    let mut opening = opening(1, mac(), 1);
    opening.set_installed(writer_persona(1)).unwrap();
    assert_eq!(opening.installed(), Some(&writer_persona(1)));
    opening.reconnect(2);
    assert_eq!(opening.installed(), None);
    assert!(opening.may_fork_catalog(&writer, &exact("1.2.0")).is_err());
    // The revision given over the old connection can't be given again.
    assert_eq!(
        opening.set_installed(writer_persona(1)),
        Err(StaleSelection)
    );
    opening.set_installed(writer_persona(2)).unwrap();
    opening.switch_computer(pc(), 1);
    assert_eq!(opening.installed(), None);
}

#[test]
fn an_installed_selection_revision_is_never_reused() {
    let writer = package("@acme/writer");
    let mut opening = opening(1, mac(), 1);
    opening.set_installed(writer_persona(1)).unwrap();
    // Giving the held one again changes nothing.
    opening.set_installed(writer_persona(1)).unwrap();
    assert_eq!(opening.installed(), Some(&writer_persona(1)));

    // The same revision with other contents is refused, and then nothing
    // that needs a selection goes out.
    let other = selection(
        1,
        vec![installed("@acme/writer", PackageKind::Persona, "1.3.0")],
    );
    assert_eq!(opening.set_installed(other), Err(StaleSelection));
    assert_eq!(opening.installed(), None);
    assert!(opening.may_fork_catalog(&writer, &exact("1.2.0")).is_err());

    // A→B→A: going back to an earlier revision is refused even with its
    // contents unchanged.
    opening.set_installed(writer_persona(2)).unwrap();
    let changed = selection(
        3,
        vec![installed("@acme/writer", PackageKind::Persona, "1.3.0")],
    );
    opening.set_installed(changed).unwrap();
    assert_eq!(
        opening.set_installed(writer_persona(2)),
        Err(StaleSelection)
    );
    assert_eq!(opening.installed(), None);
    opening.set_installed(writer_persona(4)).unwrap();
    assert_eq!(
        opening
            .may_fork_catalog(&writer, &exact("1.2.0"))
            .unwrap()
            .selection_revision(),
        4
    );

    opening.clear_installed();
    assert!(opening.may_fork_catalog(&writer, &exact("1.2.0")).is_err());
}

// --- Versions the service made by itself -------------------------------------------

/// The row of a version the service made for an update of the base.
fn renewed_row(version_digest: &str, version: u64, latest: bool) -> Value {
    let mut row = row("sorter", version_digest, version, latest);
    row["renewed"] = json!(true);
    row
}

const DELTA: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

/// The sorter's v2 with text typed, whose connection was made again: the
/// service then answers with `list` and says v2 isn't the latest.
fn typed_then_reconnected(list: Result<PersonaList, Failure>, read_first: bool) -> Opening {
    let owner = WriteOwner::new();
    let mut opening = ready_to_edit(&owner, 1);
    type_into(&mut opening, "Urgent first.\n");
    opening.reconnect(2);
    let list_ticket = opening.issue_list(&owner);
    let read_ticket = opening.issue_read(&owner).unwrap();
    if !read_first {
        opening.list_landed(&list_ticket, list.clone());
    }
    opening.read_landed(&read_ticket, sorter_read(BRAVO, 2, false));
    if read_first {
        opening.list_landed(&list_ticket, list);
    }
    assert_eq!(prompt(&opening), "Sort the inbox.\nUrgent first.\n");
    opening
}

/// An edit goes on from the version it was opened on, whichever answer came
/// first, and replaces the newest version for whoever uses the persona.
#[test]
fn an_edit_outlives_a_reconnection_after_the_service_renewed_its_version() {
    let owner = WriteOwner::new();
    for rows in [
        vec![
            row("sorter", BRAVO, 2, false),
            renewed_row(CHARLIE, 3, true),
        ],
        vec![
            renewed_row(DELTA, 4, true),
            row("sorter", ALPHA, 1, false),
            renewed_row(CHARLIE, 3, false),
            row("sorter", BRAVO, 2, false),
        ],
    ] {
        for read_first in [false, true] {
            let newest = 1 + rows.iter().filter(|row| row["version"] != 1).count() as u64;
            let opening = typed_then_reconnected(listed(&rows), read_first);
            let edit = opening.may_edit(&owner).unwrap();
            assert_eq!(edit.slot(), &sorter_v2());
            assert_eq!((edit.version(), edit.replaces()), (2, newest));
        }
    }
    let unmoved = ready_to_edit(&owner, 1).may_edit(&owner).unwrap();
    assert_eq!(unmoved.replaces(), 2);
}

/// Anything but the service's own versions in between blocks the edit as
/// before, and the text stays.
#[test]
fn a_version_somebody_saved_in_between_still_blocks_the_edit() {
    let owner = WriteOwner::new();
    let edited = || row("sorter", BRAVO, 2, false);
    let mut other_lineage = renewed_row(CHARLIE, 3, true);
    other_lineage["lineage"] = json!("<another>");
    for (what, rows) in [
        (
            "a person's",
            vec![edited(), row("sorter", CHARLIE, 3, true)],
        ),
        (
            "a person's, then the service's",
            vec![
                edited(),
                row("sorter", CHARLIE, 3, false),
                renewed_row(DELTA, 4, true),
            ],
        ),
        (
            "one deleted since",
            vec![edited(), renewed_row(DELTA, 4, true)],
        ),
        ("another persona's", vec![edited(), other_lineage]),
        ("no latest", vec![edited(), renewed_row(CHARLIE, 3, false)]),
    ] {
        for read_first in [false, true] {
            let opening = typed_then_reconnected(listed(&rows), read_first);
            assert_eq!(
                opening.may_edit(&owner),
                Err(NotEligible::NotLatest),
                "{what}"
            );
        }
    }
    let unreadable = listed(&[edited(), renewed_row(CHARLIE, 3, true), json!([])]);
    assert_eq!(
        typed_then_reconnected(unreadable, false).may_edit(&owner),
        Err(NotEligible::NoList)
    );
}
