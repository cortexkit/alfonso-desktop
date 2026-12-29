//! The words for a base's update, over the service's recorded list and read,
//! and what taking the newer base changes in a draft, its review and its save.

use serde_json::{Value, json};

use super::*;
use crate::panes::persona_editor::draft::{BUILDS_ON, SourceFacts};
use crate::panes::persona_editor::lists::ServedLists;
use crate::panes::persona_editor::save::{Section, review};
use crate::panes::persona_editor::{Start, VERSION, private_facts};
use crate::wire::persona_authoring::Digest;
use crate::wire::persona_authoring::private::{
    Edit, EditDraft, KeptVersion, PersonaList, RequestKey, Write, list_reply, read_reply,
};

fn recorded(name: &str) -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/persona-authoring-v1.6/save-ops.json"
    ))
    .unwrap();
    samples["samples"][name]["reply"].clone()
}

fn list(reply: &Value) -> PersonaList {
    list_reply(Ok(reply.to_string().as_bytes())).unwrap()
}

/// The recorded row whose update waits, with `change` made to it.
fn row_with(change: impl Fn(&mut Value)) -> ListRow {
    let mut reply = recorded("list-after-base-updates");
    let rows = reply["result"]["personas"].as_array_mut().unwrap();
    rows.retain(|row| row.get("update").is_some());
    assert_eq!(rows.len(), 1);
    change(&mut rows[0]);
    list(&reply).rows()[0].clone()
}

fn kept(reply: &Value) -> KeptVersion {
    let digest = Digest::parse(reply["result"]["digest"].as_str().unwrap()).unwrap();
    read_reply(&digest, Ok(reply.to_string().as_bytes())).unwrap()
}

/// The recorded version on the coach persona, as one a person saved.
fn on_coach() -> KeptVersion {
    let mut reply = recorded("read-renewed");
    reply["result"].as_object_mut().unwrap().remove("renewed");
    kept(&reply)
}

fn coach(to: &str) -> BaseUpdate {
    BaseUpdate {
        package: PackageName::parse("@fixture/persona-coach").unwrap(),
        from: ExactVersion::parse("1.1.0").unwrap(),
        to: ExactVersion::parse(to).unwrap(),
        reason: WaitsBecause::MajorVersion,
    }
}

fn edited(kept: &KeptVersion) -> Draft {
    let start = Start::Edit {
        slot: kept.base().slot(),
        title: kept.base().title().into(),
    };
    let mut draft = Draft::new(&start, SourceFacts::default());
    assert!(!draft.take_base(&coach("2.0.0")), "nothing was read yet");
    assert!(draft.load(kept.base()));
    draft
}

#[test]
fn a_new_major_version_is_out_and_named_by_its_title_or_plain_name() {
    let row = row_with(|_| {});
    let update = waiting(&row).expect("the recorded update waits");
    assert_eq!(
        waiting_line(update, Some("Assistant")),
        "Assistant 2.0.0 is out. Edit this persona to build it on that."
    );
    for untitled in [None, Some(" "), Some("@fixture/persona-guide")] {
        assert_eq!(
            waiting_line(update, untitled),
            "persona-guide 2.0.0 is out. Edit this persona to build it on that."
        );
    }
}

/// A refusal's code and a reason this app doesn't know read alike, and
/// neither is ever said.
#[test]
fn any_other_reason_says_the_version_doesnt_fit_and_never_the_code() {
    for reason in ["persona_option_changed", "a_reason_from_later"] {
        let row = row_with(|row| {
            row["update"]["reason"] = json!(reason);
            row["update"]["to"] = json!("1.4.0");
        });
        let update = waiting(&row).unwrap();
        assert_eq!(
            waiting_line(update, Some("Assistant")),
            "Assistant 1.4.0 doesn\u{2019}t fit this persona yet. Edit it to see why."
        );
        assert_eq!(
            waiting_line(update, None),
            "persona-guide 1.4.0 doesn\u{2019}t fit this persona yet. Edit it to see why."
        );
    }
}

#[test]
fn an_update_on_a_version_that_isnt_the_latest_is_ignored() {
    let row = row_with(|row| row["latest"] = json!(false));
    assert!(row.update().is_some());
    assert_eq!(waiting(&row), None);
}

/// The base's version comes from the renewed version's own pins, not from
/// anything installed; a version a person saved gets its number alone.
#[test]
fn a_version_that_came_by_itself_names_the_base_it_was_updated_with() {
    let renewed = kept(&recorded("read-renewed"));
    let words = |kept: &KeptVersion, title| version_words(4, kept.renewed_with(), title);
    assert_eq!(
        words(&renewed, Some("Assistant")),
        "4 \u{b7} updated with Assistant 1.1.0"
    );
    assert_eq!(
        words(&renewed, None),
        "4 \u{b7} updated with persona-coach 1.1.0"
    );
    assert_eq!(words(&on_coach(), Some("Assistant")), "4");

    let row = row_with(|_| {});
    let [first, ..] = private_facts(&row, words(&renewed, Some("Assistant")), None, None);
    assert_eq!(first.label, VERSION);
    assert_eq!(first.value, "4 \u{b7} updated with Assistant 1.1.0");
}

#[test]
fn builds_on_names_the_drafts_version_only_around_an_update() {
    let mut draft = edited(&on_coach());
    let update = coach("2.0.0");
    let title = Some("Assistant");
    assert_eq!(builds_on_words(&draft, None, title), None);
    assert_eq!(
        builds_on_words(&draft, Some(&update), title).as_deref(),
        Some("Assistant 1.1.0")
    );
    assert_eq!(use_words(&update.to), "Use 2.0.0");
    let revision = draft.revision();
    assert!(draft.take_base(&update));
    assert_eq!(draft.revision(), revision + 1);
    // Taken, it is no longer offered, and the draft keeps its own word for
    // it even if the service's list stops offering it.
    assert!(!draft.may_take(&update) && !draft.take_base(&update));
    assert_eq!(
        builds_on_words(&draft, None, title).as_deref(),
        Some("Assistant 2.0.0")
    );
    assert!(draft.may_take(&coach("2.1.0")), "a newer one still is");
}

/// The way back leaves the draft on the version the persona was saved with,
/// where the newer one is offered again.
#[test]
fn keeping_the_earlier_base_puts_the_draft_back() {
    let mut draft = edited(&on_coach());
    let update = coach("2.0.0");
    assert_eq!(draft.left_base(), None);
    assert!(!draft.keep_base(), "nothing was taken");
    assert!(draft.take_base(&update));
    assert_eq!(
        draft.left_base().map(keep_words).as_deref(),
        Some("Keep 1.1.0")
    );
    let revision = draft.revision();
    assert!(draft.keep_base());
    assert_eq!(draft.revision(), revision + 1);
    assert_eq!((draft.taken_base(), draft.left_base()), (None, None));
    assert_eq!(draft.base_version().unwrap().as_str(), "1.1.0");
    assert!(draft.may_take(&update));
}

#[test]
fn an_edit_takes_no_update_of_another_persona_or_to_the_version_it_has() {
    let mut draft = edited(&on_coach());
    let mut other = coach("2.0.0");
    other.package = PackageName::parse("@fixture/persona-guide").unwrap();
    assert!(!draft.take_base(&other));
    assert!(!draft.take_base(&coach("1.1.0")));
    assert_eq!(draft.taken_base(), None);
}

/// Taking the newer base is one more change: the review lists it beside the
/// others, and the save names that exact version in place of the earlier one.
#[test]
fn the_review_lists_the_newer_base_and_the_save_names_its_exact_version() {
    let read = on_coach();
    let before = read.base();
    let mut after = EditDraft::of(before);
    let sections = |after: &EditDraft, title| {
        review(
            before,
            after,
            &ServedLists::default(),
            None,
            before.version(),
            title,
        )
        .sections
    };
    let pins = |after: &EditDraft| {
        let edit = Edit::new(before, after, None, RequestKey::new("a-key").unwrap()).unwrap();
        let changed = !edit.is_unchanged();
        (Write::Edit(edit).params()["requires"].clone(), changed)
    };
    assert_eq!(sections(&after, Some("Assistant")), []);
    assert_eq!(
        pins(&after),
        (
            json!({"packages": {"@fixture/persona-coach": "1.1.0"}}),
            false
        )
    );

    after.base_version = Some(coach("2.0.0").to);
    let said = |words: &str| Section {
        heading: BUILDS_ON,
        words: words.into(),
    };
    assert_eq!(
        sections(&after, Some("Assistant")),
        [said("Assistant 2.0.0")]
    );
    assert_eq!(sections(&after, None), [said("persona-coach 2.0.0")]);
    assert_eq!(
        pins(&after),
        (
            json!({"packages": {"@fixture/persona-coach": "2.0.0"}}),
            true
        )
    );
}
