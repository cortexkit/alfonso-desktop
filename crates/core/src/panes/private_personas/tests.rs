//! The rows the private personas of a list take, by what is known of their
//! versions, and what a list read again does to a pick. The choices are
//! Agent Coordination's `choices-local.json`, with more versions added in its
//! own shape; the lists of versions go through the live decoder.

use serde_json::{Value, json};

use super::*;
use crate::wire::persona_authoring::private::list_reply;

pub(crate) const NOTES: &str = "local:persona-notes";

/// The digest of the version `mark` stands for.
pub(crate) fn digest(mark: char) -> String {
    mark.to_string().repeat(64)
}

pub(crate) fn sample() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-persona-v1-hire-app-v1.13/choices-local.json"
    ))
    .unwrap()
}

/// The sampled choices with these versions of private personas in place of the
/// sample's one: each a name, a digest and whether the Fonso runs it.
pub(crate) fn choices(kept: &[(&str, char, bool)]) -> PersonaChoices {
    let mut record = sample();
    let served = record["reply"]["result"]["choices"].as_array_mut().unwrap();
    let private = served.pop().unwrap();
    for (name, mark, current) in kept {
        let mut choice = private.clone();
        choice["id"] = json!(name);
        choice["title"] = json!(name);
        choice["current"] = json!(current);
        choice["source"]["digest"] = json!(digest(*mark));
        choice["selector"] = json!({"package": name, "version": digest(*mark)});
        served.push(choice);
    }
    crate::wire::agent_details::persona_choices_reply(Ok(
        serde_json::to_vec(&record["reply"]).unwrap()
    ))
    .unwrap()
}

/// What `persona.list` says of these versions, oldest first: each a name, a
/// digest, the title and whether it is the newest.
pub(crate) fn known(kept: &[(&str, char, &str, bool)]) -> Versions {
    let rows: Vec<Value> = kept
        .iter()
        .enumerate()
        .map(|(at, (name, mark, title, latest))| {
            let digest = digest(*mark);
            json!({
                "created_at_ms": 0, "updated_at_ms": 0, "description": "Notes.",
                "digest": digest, "id": name, "name": name, "latest": latest,
                "lineage": format!("lineage-{name}"), "extends": null, "forked_from": null,
                "selectable": true, "selector": {"package": name, "version": digest},
                "slot": format!("{name}@{digest}"),
                "source": {"digest": digest, "kind": "local"},
                "title": title, "version": at + 1,
            })
        })
        .collect();
    let reply = serde_json::to_vec(&json!({"result": {"personas": rows}})).unwrap();
    Versions::Known(Known::of(&list_reply(Ok(&reply)).unwrap()))
}

fn follow(versions: Versions, choices: &PersonaChoices) -> Follow {
    let mut follow = Follow::default();
    follow.set(versions, Some(choices));
    follow
}

fn row(at: usize) -> Row {
    Row { at, why: None }
}

fn waits(at: usize, why: &str) -> Row {
    Row {
        at,
        why: Some(why.to_owned().into()),
    }
}

#[test]
fn each_persona_has_one_row_for_its_newest_version_and_one_for_the_version_in_use() {
    let kept = known(&[
        (NOTES, 'a', "Notes", false),
        (NOTES, 'b', "Desk notes", true),
    ]);
    let listed = choices(&[(NOTES, 'a', false), (NOTES, 'b', false)]);
    assert_eq!(
        follow(kept.clone(), &listed).rows(&listed.choices),
        [row(3)]
    );
    // The Fonso runs the older one: that stays, beside the newest.
    let listed = choices(&[(NOTES, 'a', true), (NOTES, 'b', false)]);
    assert_eq!(
        follow(kept.clone(), &listed).rows(&listed.choices),
        [row(2), row(3)]
    );
    let listed = choices(&[(NOTES, 'a', false), (NOTES, 'b', true)]);
    assert_eq!(follow(kept, &listed).rows(&listed.choices), [row(3)]);
}

#[test]
fn a_persona_whose_newest_version_cannot_be_told_says_why_and_is_not_left_out() {
    let twice = choices(&[(NOTES, 'a', false), (NOTES, 'b', false)]);
    let once = choices(&[(NOTES, 'a', false)]);
    for (versions, why) in [
        (Versions::Reading, READING_VERSIONS.to_owned()),
        (Versions::Unread, CANT_TELL.to_owned()),
        (
            Versions::There(Some("Workshop".into())),
            format!("{CANT_TELL} Pick it on Workshop."),
        ),
        (
            Versions::There(None),
            format!("{CANT_TELL} Pick it on that computer."),
        ),
        // Two personas of one name, each with a newest version.
        (
            known(&[(NOTES, 'a', "Notes", true), (NOTES, 'b', "Notes", true)]),
            CANT_TELL.to_owned(),
        ),
    ] {
        assert_eq!(
            follow(versions.clone(), &twice).rows(&twice.choices),
            [waits(2, &why)]
        );
        // One version alone needs no telling apart.
        assert_eq!(
            follow(versions, &once).rows(&once.choices)[0].why,
            None,
            "{why}"
        );
    }
}

#[test]
fn a_list_from_before_a_new_version_is_read_again_once() {
    let old = choices(&[(NOTES, 'a', false)]);
    let mut held = follow(known(&[(NOTES, 'a', "Notes", true)]), &old);
    assert!(!held.due());
    let saved = known(&[(NOTES, 'a', "Notes", false), (NOTES, 'b', "Notes", true)]);
    assert!(held.set(saved.clone(), Some(&old)));
    assert!(held.due());
    assert_eq!(held.rows(&old.choices), [waits(2, READING_VERSIONS)]);
    held.start();
    assert!(!held.due() && held.rereading());
    // The service still leaves the new version out: nothing asks for ever.
    held.done();
    held.check(&old);
    assert!(!held.rereading());
    assert_eq!(held.rows(&old.choices), [waits(2, CANT_TELL)]);
    assert!(!held.set(saved, Some(&old)));
    let new = choices(&[(NOTES, 'a', false), (NOTES, 'b', false)]);
    assert_eq!(held.rows(&new.choices), [row(3)]);
}

#[test]
fn a_pick_follows_its_persona_but_the_version_in_use_stays() {
    let versions = known(&[(NOTES, 'a', "Notes", false), (NOTES, 'b', "Notes", true)]);
    let before = choices(&[(NOTES, 'a', false)]);
    let after = choices(&[(NOTES, 'a', false), (NOTES, 'b', false)]);
    let held = follow(versions.clone(), &after);
    assert_eq!(held.again(&after.choices, &before.choices[2]), Some(3));
    assert_eq!(held.again(&after.choices, &before.choices[0]), Some(0));
    let used = choices(&[(NOTES, 'a', true), (NOTES, 'b', false)]);
    assert_eq!(held.again(&used.choices, &used.choices[2]), Some(2));
    assert_eq!(held.again(&used.choices, &used.choices[3]), Some(3));
    let gone = choices(&[]);
    assert_eq!(held.again(&gone.choices, &before.choices[2]), None);
}

#[test]
fn a_private_persona_is_called_what_the_person_called_it() {
    let versions = known(&[
        (NOTES, 'a', "Notes", false),
        (NOTES, 'b', "Desk notes", true),
    ]);
    let listed = choices(&[
        (NOTES, 'a', false),
        (NOTES, 'b', false),
        (NOTES, 'c', false),
    ]);
    let titles: Vec<_> = listed
        .choices
        .iter()
        .map(|choice| versions.title(&choice.persona))
        .collect();
    assert_eq!(
        titles,
        [
            "SWE head",
            "@example/persona",
            "Notes",
            "Desk notes",
            "Desk notes"
        ]
    );
    // A Fonso's details give its name alone, and don't call it local.
    let mut running = listed.choices[2].persona.clone();
    running.source = PersonaSource::Builtin;
    assert_eq!(versions.title(&running), "Desk notes");
    assert_eq!(Versions::Unread.title(&running), "notes");
}

/// The choices of `kept`, each with the mark a newer service gives it.
fn marked(kept: &[(&str, char, bool, bool)]) -> PersonaChoices {
    let plain: Vec<_> = kept
        .iter()
        .map(|(name, mark, current, _)| (*name, *mark, *current))
        .collect();
    let mut listed = choices(&plain);
    for (choice, (.., latest)) in listed.choices[2..].iter_mut().zip(kept) {
        choice.latest = Some(*latest);
    }
    listed
}

/// Where the service itself marks the newest version, a paired computer's
/// personas can be told apart too, whatever this computer's list says.
#[test]
fn the_services_own_mark_says_which_version_is_the_newest() {
    let listed = marked(&[(NOTES, 'a', true, false), (NOTES, 'b', false, true)]);
    for versions in [
        Versions::Reading,
        Versions::Unread,
        Versions::There(Some("Workshop".into())),
        known(&[]),
    ] {
        assert_eq!(
            follow(versions, &listed).rows(&listed.choices),
            [row(2), row(3)]
        );
    }
    let two = marked(&[(NOTES, 'a', false, true), (NOTES, 'b', false, true)]);
    assert_eq!(
        follow(Versions::Unread, &two).rows(&two.choices),
        [waits(2, CANT_TELL)]
    );
    // A version saved since is in this computer's list first: the mark is
    // out of date until the choices are read again.
    let saved = known(&[
        (NOTES, 'a', "Notes", false),
        (NOTES, 'b', "Notes", false),
        (NOTES, 'c', "Notes", true),
    ]);
    let mut held = follow(saved, &listed);
    assert!(held.due());
    assert_eq!(
        held.rows(&listed.choices),
        [row(2), waits(3, READING_VERSIONS)]
    );
    held.start();
    held.done();
    assert_eq!(held.rows(&listed.choices), [row(2), row(3)]);
}

/// A persona that needs something not installed is shown with that, and so is
/// one whose version the service didn't name. The one in use stays as it is.
#[test]
fn a_version_that_cannot_be_used_yet_says_why() {
    let mut listed = choices(&[(NOTES, 'a', false)]);
    listed.choices[2].selectable = false;
    let held = follow(Versions::Unread, &listed);
    assert_eq!(held.rows(&listed.choices), [waits(2, NEEDS_MORE)]);
    assert_eq!(held.why(&listed.choices, 2), NEEDS_MORE);
    listed.choices[2].selector = None;
    assert_eq!(held.rows(&listed.choices), [waits(2, UNNAMED)]);
    listed.choices[2].current = true;
    assert_eq!(held.rows(&listed.choices), [row(2)]);
}

/// A newer service serves the person's own title, which stands where this
/// computer's list no longer has that version.
#[test]
fn a_served_title_is_not_replaced_by_another_versions() {
    let versions = known(&[(NOTES, 'b', "Desk notes", true)]);
    let mut listed = choices(&[(NOTES, 'a', false)]);
    listed.choices[2].persona.title = "Switch Notes".into();
    assert_eq!(versions.title(&listed.choices[2].persona), "Switch Notes");
    assert_eq!(
        Versions::There(None).title(&listed.choices[2].persona),
        "Switch Notes"
    );
}
