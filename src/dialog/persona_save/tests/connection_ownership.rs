//! Where a private persona's save or deletion stands when what it was
//! reviewed on moves before the person confirms it: this computer's
//! connection lost, replaced or made again (told by the link's label or by
//! the transport's own reports, which can come together), answers to reads
//! asked over a connection that has since dropped, another editor's save
//! on the same computer (also one whose step or window closed while its
//! answer was out), text that reaches the editor after its review opened,
//! and a change to what the Catalog says is installed. Each drives the
//! app's own handlers and controls over a stand-in service; none reaches a
//! real one.
//!
//! What a press sends and what the app reads again are checked apart: a
//! connection change or a settled write makes every editor on this
//! computer read its list and its version again, and that is never taken
//! for a write.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::panes::persona_authoring::{ComputerId, NotReserved, OpeningToken};
use alfonso_core::panes::persona_editor::draft::Field;
use alfonso_core::panes::persona_editor::save::{NOT_CONNECTED, not_sent};
use alfonso_core::panes::persona_editor::{Entry, Origin, Start};
use alfonso_core::wire::cloud_catalog::browse::Package;
use alfonso_core::wire::persona_authoring::{PackageName, Skill, SkillDelivery, SkillSource, Want};
use alfonso_core::wire::projects::kinds::{self, Answer};
use alfonso_core::wire::{Link, Op};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::{CallError, ConnectionState};

use super::{
    Answers, SIZE, Sent, editor_open, editor_token, here_free, list, lost, ops, receipt, serial,
    serving, step, window,
};
use crate::dialog::Dialog;
use crate::dialog::details::tests::press;
use crate::dialog::persona_editor::{Opened as Editor, held_mut, opened_over};
use crate::dialog::persona_instructions::REVIEWER_PROMPT;
use crate::dialog::persona_save::source::{ADDED_SENTENCE, land_scene_reads};
use crate::dialog::persona_save::{
    Opened, View, delete_as_drawn, key, main_pressed_as_drawn, open_delete, open_review,
    save_as_drawn,
};
use crate::panes::catalog::persona_scenes::{CODE, COMPUTER, reviewer};
use crate::panes::catalog::personas::HERE;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::state::{App, FIRST, WindowId};

mod receipt_windows;

/// The second window's key.
const B: &str = "persona-save-second";
/// What the person adds to the second window's editor.
const SECOND_SENTENCE: &str = "Name the file of each finding.";
/// What reaches the first editor after its review opened.
const LATE_SENTENCE: &str = "Quote the line each finding is about.";
/// A Catalog skill Reviewer doesn't use.
const EXTRA_SKILL: &str = "@cortexkit/skill-extra";
/// What one editor asks for again once what it rests on may have changed.
const LIST_AND_READ: [Op; 2] = [Op::CorePersonaList, Op::CorePersonaRead];

// --- The stand-in service and the windows --------------------------------------------

/// Reviewer's version 1 as `persona.read` gives it: the sample's Reviewer
/// before the Ask questions tool and the added sentence.
fn reviewer_read() -> Value {
    let (mut body, _) = crate::dialog::persona_lists::reviewer_sample();
    body.capabilities
        .retain(|capability| capability.capability() != "chat.ask/v1");
    json!({"result": {
        "body": body, "created_at_ms": 0, "digest": reviewer().digest.as_str(),
        "edited_from": null, "extends": null,
        "forked_from": {"name": CODE, "version": "2.0.0"},
        "latest": true, "lineage": "<lineage>", "message_tool_snapshot": {},
        "name": "local:persona-reviewer", "prompt": REVIEWER_PROMPT,
        "requires": {"packages": {
            "@cortexkit/flow-tidy-board": "1.0.0",
            "@cortexkit/skill-review-changes": "1.0.0",
        }},
        "summary": "Checks changes against project guidelines.", "title": "Reviewer",
        "updated_at_ms": 0, "version": 1,
    }})
}

/// A final refusal of a write because the store was busy: nothing was
/// written and the computer is free again.
fn store_busy() -> CallError {
    CallError::Module(
        serde_json::from_value(json!({"code": "store_busy", "message": "busy"})).unwrap(),
    )
}

/// Lets presses through the gate of every window open now.
fn settle_gates(s: &mut App) {
    let now = crate::gate::now(s);
    for window in s.windows.ids() {
        *s.windows.get_mut(window).gate = Gate::settled(now);
    }
}

/// A stand-in service that answers every list with this computer's list
/// (Reviewer's version 1, the latest) and every read with that version, as
/// often as either is asked, so a read asked again finds the service as it
/// is; each write takes the next of `writes`, and is lost once they run
/// out.
fn serving_reads(rt: &mut Runtime<App>, writes: Vec<Result<Value, CallError>>) -> Sent {
    let sent: Sent = Rc::default();
    let writes: Answers = Rc::new(RefCell::new(writes.into()));
    let record = sent.clone();
    rt.update(move |s, _| {
        settle_gates(s);
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            // The editor's read of what its lists name is answered apart,
            // as in the other tests of these steps.
            if op == Op::CoreAgentConfiguration {
                return Err(lost());
            }
            record.borrow_mut().push((op, params.clone()));
            let answer = match op {
                Op::CorePersonaList => Ok(list(false)),
                Op::CorePersonaRead => Ok(reviewer_read()),
                Op::CorePersonaRequestStatus => Err(lost()),
                _ => writes
                    .borrow_mut()
                    .pop_front()
                    .unwrap_or_else(|| Err(lost())),
            };
            answer.map(|reply| serde_json::to_vec(&reply).unwrap())
        }));
    });
    let _ = crate::gate::take_authorized();
    sent
}

/// The saves the stand-in service was given, by their parameters.
fn saves(sent: &Sent) -> Vec<Value> {
    sent.borrow()
        .iter()
        .filter(|(op, _)| *op == Op::CorePersonaSave)
        .map(|(_, params)| params.clone())
        .collect()
}

fn is_read(op: Op) -> bool {
    matches!(
        op,
        Op::CorePersonaList | Op::CorePersonaRead | Op::CorePersonaRequestStatus
    )
}

/// The lists and reads the stand-in service was given, in order.
fn reads(sent: &Sent) -> Vec<Op> {
    ops(sent).into_iter().filter(|op| is_read(*op)).collect()
}

/// Everything else the stand-in service was given: the writes, in order.
fn writes(sent: &Sent) -> Vec<Op> {
    ops(sent).into_iter().filter(|op| !is_read(*op)).collect()
}

/// Opens a second window on the first one's page, its presses let through.
fn second_window(rt: &mut Runtime<App>) -> WindowId {
    rt.update(|s, _| {
        s.open_test_window(B);
        let second = s.windows.id_of(Some(B));
        *s.windows.get_mut(second).gate = Gate::settled(crate::gate::now(s));
    });
    rt.state.windows.id_of(Some(B))
}

/// The link's label shows this computer connected, as the app's poll
/// follows it.
fn label_up(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        crate::source::persona_list::poll(s, false);
    });
}

/// The link's label shows this computer's connection gone, as the app's
/// poll follows it.
fn label_down(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connecting;
        crate::source::persona_list::poll(s, false);
    });
}

/// This computer's connection drops and is made again, as the app's poll
/// follows the link's label. Gives the new connection's number.
fn reconnect(rt: &mut Runtime<App>) -> u64 {
    label_down(rt);
    label_up(rt);
    rt.state.data.persona_list.generation
}

/// The transport's reports of this computer's connection reach the window
/// in one go, before any poll, as reports drained together do.
fn report(rt: &mut Runtime<App>, states: &[ConnectionState]) {
    let states = states.to_vec();
    rt.update(move |s, _| {
        for state in states {
            crate::source::connection::connection_changed(&mut s.data, state);
        }
    });
}

/// Opens, in window `window`, an editor of Reviewer's version 1, with the list
/// and the read it rests on landed as the service would give them, and `extra`
/// added to its skills when given.
fn edit_reviewer_in(s: &mut App, window: WindowId, extra: Option<&str>) -> OpeningToken {
    let entry = Entry {
        start: Start::Edit {
            slot: reviewer(),
            title: "Reviewer".into(),
        },
        computer: ComputerId::new(HERE),
        generation: s.data.persona_list.generation,
        origin: Origin::Catalog,
    };
    let (mut body, inputs) = crate::dialog::persona_lists::reviewer_sample();
    if let Some(extra) = extra {
        body.skills.push(Skill::new(
            SkillSource::Package(PackageName::parse(extra).unwrap()),
            Want::Recommended(SkillDelivery::Pinned),
        ));
    }
    let opened = opened_over(s, window, entry, Some(COMPUTER.into()), String::new())
        .with_lists(&body, inputs)
        .with_instructions(REVIEWER_PROMPT);
    let token = opened.token();
    s.open_dialog(window, Dialog::PersonaEditor(Box::new(opened)));
    land_scene_reads(s, window, token);
    token
}

/// Opens Reviewer's editor in the first window as the Catalog's card does,
/// asking the service for what it rests on.
fn open_reviewer(s: &mut App) {
    let entry = Entry {
        start: Start::Edit {
            slot: reviewer(),
            title: "Reviewer".into(),
        },
        computer: ComputerId::new(HERE),
        generation: s.data.persona_list.generation,
        origin: Origin::Catalog,
    };
    crate::dialog::persona_editor::open(s, FIRST, entry, Some(COMPUTER.into()), String::new());
}

/// `sentence` added to the instructions of the editor of opening `token`,
/// as a change of its text field reaches it: through `held_mut`, which also
/// finds an editor a step covers.
fn type_sentence(s: &mut App, window: WindowId, token: OpeningToken, sentence: &str) {
    let editor = held_mut(s, window, token).expect("the editor is open");
    let text = format!(
        "{}\n{sentence}",
        editor.instructions.rules.text().unwrap_or_default()
    );
    editor.instructions.type_for_scene(&text, 0..0);
}

/// The Catalog lists `EXTRA_SKILL` and says it is installed here at
/// `version`, beside Code 2.0.0.
fn installed_extra_skill(s: &mut App, version: &str) {
    let package: Package = serde_json::from_value(json!({
        "name": EXTRA_SKILL, "title": "Extra", "kind": "skill", "latest_version": version,
        "first_party": true, "published_at": "2026-12-10T09:00:00Z",
        "summary": "A skill for these checks.",
    }))
    .unwrap();
    let held = &mut *s.data.cloud_catalog;
    let packages = held.packages.get_or_insert_with(Vec::new);
    packages.retain(|package| package.name != EXTRA_SKILL);
    packages.push(package);
    let row = |name: &str, kind: &str, version: &str| {
        json!({
            "kind": kind, "name": name, "version": version,
            "publisher": {"scope": "@cortexkit", "first_party": true},
            "used_by": {"agents": [], "projects": []},
        })
    };
    let reply = json!({"result": {"packages": [
        row(CODE, "persona", "2.0.0"),
        row(EXTRA_SKILL, "skill", version),
    ]}});
    let installed = kinds::installed_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
    held.installed = Some(Answer::Read(installed));
}

/// The step open on top of window `window`.
fn step_in(rt: &Runtime<App>, window: WindowId) -> Option<&Opened> {
    match rt.state.windows.get(window).dialog.as_ref() {
        Some(Dialog::PersonaSave(opened)) => Some(opened),
        _ => None,
    }
}

/// The editor in window `window`, on top or under a step.
fn editor_in(rt: &Runtime<App>, window: WindowId) -> Option<&Editor> {
    let held = rt.state.windows.get(window);
    held.dialog
        .iter()
        .chain(held.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) => Some(&**opened),
            _ => None,
        })
}

fn instructions_in(rt: &Runtime<App>, window: WindowId) -> String {
    editor_in(rt, window)
        .and_then(|editor| editor.instructions.rules.text())
        .unwrap_or_default()
        .to_owned()
}

/// Whether the editor in window `window` holds a list and a read of the
/// version it edits.
fn holds_reads(rt: &Runtime<App>, window: WindowId) -> bool {
    editor_in(rt, window)
        .is_some_and(|editor| editor.opening.list().is_some() && editor.opening.loaded().is_some())
}

/// Whether `opened` is a review that holds what Save new version sends.
fn reviewing(opened: Option<&Opened>) -> bool {
    matches!(
        opened.map(|opened| &opened.view),
        Some(View::Review {
            reservation: Some(_),
            ..
        })
    )
}

/// What a review or a deletion's confirmation says went wrong, if anything.
fn problem(opened: Option<&Opened>) -> Option<String> {
    match opened.map(|opened| &opened.view) {
        Some(View::Review { problem, .. } | View::Confirm { problem, .. }) => problem.clone(),
        _ => None,
    }
}

/// What a step says when what its write rested on changed since it was drawn,
/// for Reviewer on the sample's computer.
fn changed_words() -> String {
    not_sent(&NotReserved::Changed, "Reviewer", Some(COMPUTER))
}

/// What a step shows, for a failure's message.
fn shown(opened: Option<&Opened>) -> String {
    match opened.map(|opened| &opened.view) {
        None => "no step".into(),
        Some(View::Review {
            reservation,
            problem,
            ..
        }) => format!(
            "the review, holding a reservation: {}, problem: {problem:?}",
            reservation.is_some()
        ),
        Some(View::Blocked { said, check, .. }) => {
            format!(
                "nothing sent: {said:?}, Check again offered: {}",
                check.is_some()
            )
        }
        Some(View::Write { stage, .. }) => format!("a write at {stage:?}"),
        Some(View::Confirm { problem, .. }) => format!("the confirmation, problem: {problem:?}"),
        Some(View::InUse(_)) => "what still uses the copy".into(),
        Some(View::Saved(_)) => "a confirmed save".into(),
    }
}

/// Closes the review in window `window` with its Cancel, and opens a new
/// one from the editor of opening `token` there, as Review changes… does.
/// Gives the new review's step serial.
fn review_again(rt: &mut Runtime<App>, window: WindowId, token: OpeningToken) -> u64 {
    let serial = step_in(rt, window)
        .map(Opened::serial)
        .expect("a review is open");
    press(rt, &key(serial, "cancel"));
    assert!(step_in(rt, window).is_none(), "Cancel closed the review");
    rt.update(move |s, tx| main_pressed_as_drawn(s, window, token, tx));
    assert!(
        reviewing(step_in(rt, window)),
        "{}",
        shown(step_in(rt, window))
    );
    step_in(rt, window).map(Opened::serial).unwrap()
}

/// Presses Save new version on review `serial` in window `window`, through
/// its handler: a second click at the place of an earlier one would be
/// taken for a double click, which the gate refuses.
fn save_now(rt: &mut Runtime<App>, window: WindowId, serial: u64) {
    rt.update(move |s, tx| {
        settle_gates(s);
        save_as_drawn(s, window, serial, tx);
    });
    settle(rt, 4);
}

/// What a late change sets a text field of the editor to.
const LATER: &str = "later-title";

/// The Catalog's Code copied, with the copy named `persona-reviewer` and titled
/// Reviewer.
fn catalog_copy() -> Runtime<App> {
    scene("persona-editor-fork", SIZE)
}

/// Reviewer's kept version copied as `reviewer-copy`, keeping its title,
/// with the list it is copied from landed as the service would give it.
fn private_copy() -> Runtime<App> {
    let mut rt = scene("persona-editor-private", SIZE);
    rt.update(|s, _| {
        let entry = Entry {
            start: Start::ForkPrivate {
                slot: reviewer(),
                title: "Reviewer".into(),
            },
            computer: ComputerId::new(HERE),
            generation: s.data.persona_list.generation,
            origin: Origin::Catalog,
        };
        let window = s.windows.first_id();
        let opened = opened_over(s, window, entry, Some(COMPUTER.into()), String::new());
        let token = opened.token();
        s.open_dialog(window, Dialog::PersonaEditor(Box::new(opened)));
        land_scene_reads(s, window, token);
    });
    rt
}

/// A new persona whose display name is not already on the Catalog’s list.
fn new_persona() -> Runtime<App> {
    let mut rt = scene("persona-editor-created", SIZE);
    let (window, token) = (window(&rt), editor_token(&rt));
    rt.update(move |s, _| {
        let editor = held_mut(s, window, token).unwrap();
        assert!(editor.draft.set_text(Field::Title, "Project reviewer"));
        editor.show_draft();
    });
    rt
}

/// A new persona without a base does not need a list or an installed
/// package. The editor must still use the connection it opened for.
#[test]
fn a_new_persona_for_an_unavailable_peer_does_not_save_here() {
    for (computer, local) in [(HERE, true), ("abcdabcdabcdabcdabcdabcdabcdabcd", false)] {
        let mut rt = new_persona();
        let window = window(&rt);
        let sent = serving(&mut rt, vec![Err(lost())]);
        rt.update(move |s, _| {
            let entry = Entry {
                start: Start::New,
                computer: ComputerId::new(computer),
                generation: s.data.persona_list.generation,
                origin: Origin::Caller,
            };
            let opened = opened_over(s, window, entry, Some(COMPUTER.into()), String::new())
                .typed(Field::Title, "Project reviewer")
                .typed(Field::Summary, "Checks changes against project guidelines.");
            s.open_dialog(window, Dialog::PersonaEditor(Box::new(opened)));
        });
        let token = editor_token(&rt);
        rt.update(move |s, tx| {
            settle_gates(s);
            main_pressed_as_drawn(s, window, token, tx);
        });
        if local {
            assert_eq!(writes(&sent), [Op::CorePersonaSave]);
            assert_eq!(crate::gate::take_authorized().len(), 1);
        } else {
            assert!(
                ops(&sent).is_empty(),
                "paired creation called this computer: {:?}",
                ops(&sent)
            );
            assert!(here_free(&rt));
            assert!(crate::gate::take_authorized().is_empty());
            assert_eq!(
                editor_in(&rt, window).unwrap().draft().text(Field::Title),
                Some("Project reviewer")
            );
        }
    }
}

/// The editor `open` gives sends its write once when its main button is
/// pressed, named `slug`. Its receipt closes the editor while it holds
/// exactly what was sent, and leaves it open, holding the change, when one
/// of `fields` changed after the press. Nothing is ever sent again.
fn receipt_closes_only_what_was_sent(open: fn() -> Runtime<App>, slug: &str, fields: &[Field]) {
    for late in std::iter::once(None).chain(fields.iter().copied().map(Some)) {
        let mut rt = open();
        let (window, token) = (window(&rt), editor_token(&rt));
        let mut saved = receipt();
        saved["result"]["name"] = json!(format!("local:persona-{slug}"));
        saved["result"]["version"] = json!(1);
        let sent = serving(&mut rt, vec![Ok(saved)]);
        rt.update(move |s, tx| {
            main_pressed_as_drawn(s, window, token, tx);
            if let Some(field) = late {
                let editor = held_mut(s, window, token).unwrap();
                assert!(editor.draft.set_text(field, LATER));
            }
        });
        settle(&mut rt, 4);
        assert_eq!(
            writes(&sent),
            [Op::CorePersonaSave],
            "late change: {late:?}"
        );
        let body = &saves(&sent)[0];
        assert_eq!(body["slug"], slug);
        assert!(!body.to_string().contains(LATER), "{body}");
        assert!(
            step(&rt).is_none_or(|step| matches!(step.view, View::Saved(_))) && here_free(&rt),
            "the receipt settled the write: {}",
            shown(step(&rt))
        );
        assert_eq!(editor_open(&rt), late.is_some(), "late change: {late:?}");
        if late.is_none() {
            assert!(matches!(
                step(&rt).map(|step| &step.view),
                Some(View::Saved(_))
            ));
        }
        if let Some(field) = late {
            assert_eq!(
                editor_in(&rt, window).unwrap().draft().text(field),
                Some(LATER)
            );
        }
        settle(&mut rt, 4);
        assert_eq!(
            writes(&sent),
            [Op::CorePersonaSave],
            "nothing is sent again after a late change: {late:?}"
        );
    }
}

/// A copy of a Catalog persona sends only the name and the title typed;
/// its inherited lists aren't known to the editor, so the name and the
/// title themselves tell whether the receipt may close it.
#[test]
fn a_copy_receipt_closes_only_the_draft_that_was_sent() {
    receipt_closes_only_what_was_sent(catalog_copy, "code-copy", &[Field::Title]);
}

/// The same for a copy of a kept private version.
#[test]
fn a_private_copy_receipt_closes_only_the_draft_that_was_sent() {
    receipt_closes_only_what_was_sent(private_copy, "reviewer-copy", &[Field::Title]);
}

/// A new persona sends every part of it, all known to the editor.
#[test]
fn a_new_persona_receipt_closes_only_the_draft_that_was_sent() {
    receipt_closes_only_what_was_sent(
        new_persona,
        "project-reviewer",
        &[Field::Title, Field::Summary],
    );
}

// --- A connection lost, replaced or made again before the person confirms ---------------

/// The review holds an edit reserved on a list and a read asked over the
/// connection the editor opened on. Once that connection dropped and was
/// made again, the editor reads its list and its version again, and even
/// though the service answers exactly as before, Save new version on the
/// earlier review sends nothing, leaves the gate's authorization unused,
/// and says the review changed. Reviewed again, the edit goes out once.
#[test]
fn save_new_version_after_the_connection_was_made_again_sends_nothing() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving_reads(&mut rt, vec![Ok(receipt())]);
    let (window, token) = (window(&rt), editor_token(&rt));
    let bound = editor_in(&rt, window)
        .map(|editor| editor.opening.binding().generation)
        .unwrap();
    let now = reconnect(&mut rt);
    settle(&mut rt, 2);
    assert!(
        now > bound,
        "the connection was made again: {bound} to {now}"
    );
    assert_eq!(reads(&sent), LIST_AND_READ, "the editor read again");
    assert!(holds_reads(&rt, window), "the reads made again landed");
    assert!(reviewing(step(&rt)), "{}", shown(step(&rt)));

    let pressed = key(serial(&rt), "save");
    press(&mut rt, &pressed);
    assert_eq!(
        writes(&sent),
        [],
        "an edit reviewed over connection {bound} was sent over connection {now}"
    );
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(problem(step(&rt)), Some(changed_words()));
    assert!(instructions_in(&rt, window).ends_with(ADDED_SENTENCE));

    let serial = review_again(&mut rt, window, token);
    save_now(&mut rt, window, serial);
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
    let saved = saves(&sent)[0]["prompt"].as_str().unwrap().to_owned();
    assert!(saved.ends_with(ADDED_SENTENCE), "{saved}");
    assert!(here_free(&rt));
}

/// The confirmation's own opening rests on a list read over the
/// connection the Catalog's card was drawn from. Once that connection
/// dropped and was made again, the confirmation says it changed, reads
/// nothing again, and Delete private copy sends nothing and uses no
/// authorization: it is opened again from the card, and that one deletes.
#[test]
fn delete_private_copy_after_the_connection_was_made_again_sends_nothing() {
    let mut rt = scene("persona-editor-delete", SIZE);
    let deleted = json!({"result": {"digest": reviewer().digest.as_str()}});
    let sent = serving_reads(&mut rt, vec![Ok(deleted)]);
    let window = window(&rt);
    let bound = step(&rt)
        .and_then(|opened| opened.own.as_deref())
        .map(|opening| opening.binding().generation)
        .unwrap();
    let now = reconnect(&mut rt);
    settle(&mut rt, 2);
    assert!(
        now > bound,
        "the connection was made again: {bound} to {now}"
    );
    assert_eq!(problem(step(&rt)), Some(changed_words()));
    assert_eq!(reads(&sent), [], "the confirmation isn't read again");

    let pressed = key(serial(&rt), "delete");
    press(&mut rt, &pressed);
    let stale = serial(&rt);
    rt.update(move |s, tx| delete_as_drawn(s, window, stale, tx));
    settle(&mut rt, 2);
    assert_eq!(
        writes(&sent),
        [],
        "a deletion confirmed on a list read over connection {bound} was sent over connection \
         {now}"
    );
    assert!(crate::gate::take_authorized().is_empty());

    rt.update(move |s, _| {
        s.close_dialog(window);
        open_delete(
            s,
            window,
            reviewer(),
            "Reviewer".into(),
            Some(COMPUTER.into()),
            String::new(),
        );
    });
    settle(&mut rt, 2);
    assert_eq!(
        reads(&sent),
        [Op::CorePersonaList],
        "opened again, it reads"
    );
    let serial = serial(&rt);
    rt.update(move |s, tx| {
        settle_gates(s);
        delete_as_drawn(s, window, serial, tx);
    });
    settle(&mut rt, 4);
    assert_eq!(writes(&sent), [Op::CorePersonaDelete]);
    assert!(step(&rt).is_none(), "the deletion was made");
}

/// With no connection to this computer, Save new version says so, keeps
/// the review, and sends nothing. (A test's stand-in service is what lets
/// a write leave; with none, nothing can.)
#[test]
fn save_new_version_with_no_connection_says_so_and_sends_nothing() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, tx| save_as_drawn(s, window, serial, tx));
    settle(&mut rt, 2);
    assert!(reviewing(step(&rt)), "{}", shown(step(&rt)));
    assert_eq!(problem(step(&rt)).as_deref(), Some(NOT_CONNECTED));
    assert!(here_free(&rt));
    assert!(crate::gate::take_authorized().is_empty());
}

/// The editor asks for its list and its read as it opens; the link's label
/// shows the connection gone before their answers are taken, and they land
/// while there is none. They back nothing and fill nothing, nothing is read
/// while the connection is down, and once it is back the editor reads
/// again. The service answers those reads with nothing, so no review can
/// rest on anything and no save goes out.
#[test]
fn answers_landing_while_disconnected_back_no_save_after_reconnecting() {
    let mut rt = scene("persona-editor-private", SIZE);
    label_up(&mut rt);
    let sent = serving(&mut rt, vec![Ok(list(false)), Ok(reviewer_read())]);
    rt.update(|s, _| open_reviewer(s));
    assert_eq!(reads(&sent), LIST_AND_READ, "asked as the editor opened");
    label_down(&mut rt);
    settle(&mut rt, 3);
    let window = window(&rt);
    assert!(
        !holds_reads(&rt, window),
        "answers taken while down back nothing"
    );
    assert_eq!(reads(&sent), LIST_AND_READ, "nothing is read while down");

    label_up(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(
        reads(&sent),
        [LIST_AND_READ, LIST_AND_READ].concat(),
        "read again once back"
    );
    let token = editor_token(&rt);
    assert!(
        instructions_in(&rt, window).is_empty(),
        "the answers taken while down never filled the editor"
    );
    rt.update(move |s, tx| main_pressed_as_drawn(s, window, token, tx));
    settle(&mut rt, 2);
    assert!(!reviewing(step(&rt)), "{}", shown(step(&rt)));
    assert_eq!(writes(&sent), []);
}

/// The transport reports a drop between the editor asking for its list
/// and read and their answers landing, with the link's label unchanged.
/// The answers back nothing and nothing is read until the transport
/// reports the connection back; the editor then reads again, and a review
/// made on those reads saves once.
#[test]
fn answers_asked_before_a_reported_drop_back_nothing_until_read_again() {
    let mut rt = scene("persona-editor-private", SIZE);
    let sent = serving_reads(&mut rt, vec![Ok(receipt())]);
    rt.update(|s, _| {
        open_reviewer(s);
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
    });
    settle(&mut rt, 3);
    let window = window(&rt);
    assert_eq!(reads(&sent), LIST_AND_READ, "asked as the editor opened");
    assert!(!holds_reads(&rt, window), "answers taken after the drop");
    let token = editor_token(&rt);
    rt.update(move |s, tx| {
        type_sentence(s, window, token, SECOND_SENTENCE);
        main_pressed_as_drawn(s, window, token, tx);
    });
    assert!(!reviewing(step(&rt)), "{}", shown(step(&rt)));
    assert_eq!(reads(&sent), LIST_AND_READ, "nothing is read while down");
    rt.update(move |s, _| s.close_dialog(window));

    report(&mut rt, &[ConnectionState::Restored { epoch: 2 }]);
    settle(&mut rt, 3);
    assert_eq!(reads(&sent), [LIST_AND_READ, LIST_AND_READ].concat());
    assert!(holds_reads(&rt, window));
    assert!(instructions_in(&rt, window).ends_with(SECOND_SENTENCE));
    rt.update(move |s, tx| main_pressed_as_drawn(s, window, token, tx));
    assert!(reviewing(step(&rt)), "{}", shown(step(&rt)));
    let serial = serial(&rt);
    save_now(&mut rt, window, serial);
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
    let saved = saves(&sent)[0]["prompt"].as_str().unwrap().to_owned();
    assert!(saved.ends_with(SECOND_SENTENCE), "{saved}");
}

/// What the transport reports retires an open review even when the link's
/// label never changes: `reports`, drained together before the window
/// polls. The editor reads again, Save new version on the earlier review
/// sends nothing and uses no authorization, and a review made again saves
/// once.
fn transport_reports_retire_the_review(
    prepare: impl FnOnce(&mut App) + 'static,
    reports: &[ConnectionState],
) {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving_reads(&mut rt, vec![Ok(receipt())]);
    let (window, token) = (window(&rt), editor_token(&rt));
    rt.update(move |s, _| prepare(s));
    let before = rt.state.data.persona_list.generation;
    report(&mut rt, reports);
    assert_eq!(
        rt.state.data.persona_list.generation,
        before + 1,
        "one connection given up"
    );
    settle(&mut rt, 2);
    assert_eq!(reads(&sent), LIST_AND_READ, "the editor read again");
    assert!(reviewing(step(&rt)), "{}", shown(step(&rt)));

    let pressed = key(serial(&rt), "save");
    press(&mut rt, &pressed);
    assert_eq!(writes(&sent), [], "{}", shown(step(&rt)));
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(problem(step(&rt)), Some(changed_words()));

    let serial = review_again(&mut rt, window, token);
    save_now(&mut rt, window, serial);
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
}

#[test]
fn a_drop_and_its_restore_drained_together_retire_the_open_review() {
    transport_reports_retire_the_review(
        |_| {},
        &[
            ConnectionState::Dropped,
            ConnectionState::Restored { epoch: 2 },
        ],
    );
}

#[test]
fn a_transport_replaced_with_no_drop_reported_retires_the_open_review() {
    transport_reports_retire_the_review(
        |s| s.data.sign_ins_transport_epoch = Some(1),
        &[ConnectionState::Restored { epoch: 2 }],
    );
}

/// A save that went out before the connection was replaced keeps its
/// receipt: the write is settled, the editor gives way to the saved page,
/// and nothing is sent again.
#[test]
fn a_receipt_for_a_save_sent_before_a_reconnection_is_kept() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving_reads(&mut rt, vec![Ok(receipt())]);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, tx| {
        save_as_drawn(s, window, serial, tx);
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 2 },
        );
    });
    settle(&mut rt, 4);
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
    assert!(here_free(&rt), "the receipt settled the save");
    assert!(
        matches!(step(&rt).map(|step| &step.view), Some(View::Saved(_))) && !editor_open(&rt),
        "{}",
        shown(step(&rt))
    );
}

// --- Another save on the same computer ------------------------------------------------

/// One editor's save on this computer retires the review open in another
/// window's editor of the same persona: that editor reads again, its Save
/// new version sends nothing and uses no authorization, and what was typed
/// there stays.
#[test]
fn a_save_from_one_editor_retires_another_editors_open_review() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving_reads(&mut rt, vec![Ok(receipt())]);
    let second = second_window(&mut rt);
    rt.set_window_key(Some(B));
    rt.update(move |s, _| {
        let token = edit_reviewer_in(s, second, None);
        type_sentence(s, second, token, SECOND_SENTENCE);
        open_review(s, second, token);
    });
    assert!(
        reviewing(step_in(&rt, second)),
        "{}",
        shown(step_in(&rt, second))
    );
    let other = step_in(&rt, second).map(Opened::serial).unwrap();

    rt.set_window_key(None);
    settle(&mut rt, 2);
    let pressed = key(serial(&rt), "save");
    press(&mut rt, &pressed);
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert!(
        matches!(step(&rt).map(|step| &step.view), Some(View::Saved(_))),
        "the first editor's save was made"
    );
    assert_eq!(reads(&sent), LIST_AND_READ, "the second editor read again");

    rt.set_window_key(Some(B));
    rt.update(move |s, tx| save_as_drawn(s, second, other, tx));
    settle(&mut rt, 2);
    assert_eq!(
        writes(&sent),
        [Op::CorePersonaSave],
        "the second review sent nothing: {}",
        shown(step_in(&rt, second))
    );
    assert!(crate::gate::take_authorized().is_empty());
    assert!(instructions_in(&rt, second).ends_with(SECOND_SENTENCE));
}

/// Once another editor's save on this computer is refused, nothing changed
/// on the service: an editor in a second window keeps what was typed
/// there, has read again, and can review it, holding what Save new version
/// sends.
#[test]
fn another_editor_can_review_again_once_a_save_is_refused() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving_reads(&mut rt, vec![Err(store_busy())]);
    let second = second_window(&mut rt);
    rt.set_window_key(Some(B));
    let token = Rc::new(Cell::new(None));
    let held = token.clone();
    rt.update(move |s, _| {
        let token = edit_reviewer_in(s, second, None);
        type_sentence(s, second, token, SECOND_SENTENCE);
        held.set(Some(token));
    });
    let token = token.get().unwrap();

    rt.set_window_key(None);
    settle(&mut rt, 2);
    let pressed = key(serial(&rt), "save");
    press(&mut rt, &pressed);
    settle(&mut rt, 4);
    assert!(here_free(&rt), "the refusal settled the save");
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
    assert_eq!(
        reads(&sent),
        [LIST_AND_READ, LIST_AND_READ].concat(),
        "both editors read again"
    );
    assert!(instructions_in(&rt, second).ends_with(SECOND_SENTENCE));

    // The second window takes the answers to its editor's reads in its own
    // poll.
    rt.set_window_key(Some(B));
    settle(&mut rt, 2);
    assert!(holds_reads(&rt, second), "the second editor's reads landed");
    rt.update(move |s, tx| main_pressed_as_drawn(s, second, token, tx));
    assert!(
        reviewing(step_in(&rt, second)),
        "the second editor shows {}",
        shown(step_in(&rt, second))
    );
    let other = step_in(&rt, second).map(Opened::serial).unwrap();
    save_now(&mut rt, second, other);
    assert_eq!(writes(&sent), [Op::CorePersonaSave, Op::CorePersonaSave]);
    let saved = saves(&sent)[1]["prompt"].as_str().unwrap().to_owned();
    assert!(saved.ends_with(SECOND_SENTENCE), "{saved}");
}

/// A save whose step was closed while its answer was out settles when the
/// answer comes. Once it is refused, the editor it was pressed in keeps
/// its text, has read again, and can review it again.
#[test]
fn an_editor_whose_save_closed_while_pending_can_review_again_once_it_is_refused() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving_reads(&mut rt, vec![Err(store_busy())]);
    let (window, serial, token) = (window(&rt), serial(&rt), editor_token(&rt));
    rt.update(move |s, tx| {
        save_as_drawn(s, window, serial, tx);
        s.close_dialog(window);
    });
    settle(&mut rt, 4);
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
    assert_eq!(reads(&sent), LIST_AND_READ, "the editor read again");
    assert!(here_free(&rt), "the refusal settled the save");
    assert!(editor_open(&rt) && step(&rt).is_none());
    assert!(instructions_in(&rt, window).ends_with(ADDED_SENTENCE));

    rt.update(move |s, tx| main_pressed_as_drawn(s, window, token, tx));
    assert!(
        reviewing(step(&rt)),
        "the editor shows {}",
        shown(step(&rt))
    );
}

/// While a save is out, an editor in another window can't reserve one of
/// its own: nothing is sent and its text stays. Once that save, whose step
/// was closed while it was out, is refused, the second editor has read
/// again and can review its text.
#[test]
fn another_editor_can_review_again_once_a_save_closed_while_pending_is_refused() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving_reads(&mut rt, vec![Err(store_busy())]);
    let first = window(&rt);
    let (serial, second) = (serial(&rt), second_window(&mut rt));
    let token = Rc::new(Cell::new(None));
    let held = token.clone();
    rt.update(move |s, _| {
        let token = edit_reviewer_in(s, second, None);
        type_sentence(s, second, token, SECOND_SENTENCE);
        held.set(Some(token));
    });
    let token = token.get().unwrap();

    // The first editor's save goes out and its step closes before the
    // answer is taken; the second editor's review opens meanwhile.
    rt.update(move |s, tx| {
        save_as_drawn(s, first, serial, tx);
        s.close_dialog(first);
        main_pressed_as_drawn(s, second, token, tx);
    });
    assert_eq!(ops(&sent), [Op::CorePersonaSave]);
    assert!(
        matches!(
            step_in(&rt, second).map(|opened| &opened.view),
            Some(View::Blocked { .. })
        ),
        "{}",
        shown(step_in(&rt, second))
    );

    for _ in 0..40 {
        if here_free(&rt) && holds_reads(&rt, second) {
            break;
        }
        settle(&mut rt, 1);
    }
    assert!(here_free(&rt), "the refusal settled the save");
    assert!(holds_reads(&rt, second), "the second editor read again");
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
    assert_eq!(
        reads(&sent),
        [LIST_AND_READ, LIST_AND_READ].concat(),
        "both editors read again"
    );
    assert!(instructions_in(&rt, second).ends_with(SECOND_SENTENCE));
    // The second window takes the answers to its editor's reads in its own
    // poll.
    rt.set_window_key(Some(B));
    settle(&mut rt, 2);
    rt.update(move |s, tx| {
        s.close_dialog(second);
        main_pressed_as_drawn(s, second, token, tx);
    });
    assert!(
        reviewing(step_in(&rt, second)),
        "the second editor shows {}",
        shown(step_in(&rt, second))
    );
}

/// A save whose window closed while its answer was out still settles with
/// the app's keeper of writes when the answer comes, and the editors left
/// on this computer read again; nothing lands in another window.
#[test]
fn a_save_whose_window_closed_while_pending_still_settles() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving_reads(&mut rt, vec![Err(store_busy())]);
    let first = window(&rt);
    let second = second_window(&mut rt);
    rt.set_window_key(Some(B));
    rt.update(move |s, tx| {
        let token = edit_reviewer_in(s, second, None);
        type_sentence(s, second, token, SECOND_SENTENCE);
        open_review(s, second, token);
        let serial = match s.windows.get(second).dialog.as_ref() {
            Some(Dialog::PersonaSave(opened)) => opened.serial(),
            _ => unreachable!("the review is open"),
        };
        save_as_drawn(s, second, serial, tx);
    });
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
    rt.set_window_key(None);
    rt.update(move |s, _| s.windows.remove(second));
    settle(&mut rt, 4);
    assert!(here_free(&rt), "the refusal settled the save");
    assert_eq!(
        reads(&sent),
        LIST_AND_READ,
        "the first window's editor read again"
    );
    assert!(
        reviewing(step_in(&rt, first)),
        "the first window's review is still drawn: {}",
        shown(step_in(&rt, first))
    );
    assert!(instructions_in(&rt, first).ends_with(ADDED_SENTENCE));
}

// --- Text that reaches the editor after its review opened --------------------------------

/// A change of the instructions that reaches the editor while its review
/// is open retires the review: Save new version sends nothing, uses no
/// authorization and says the review changed, and the text stays. A review
/// opened again carries the change, and saves it once.
#[test]
fn a_late_edit_under_an_open_review_retires_it_and_is_saved_once_reviewed_again() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(&mut rt, vec![Ok(receipt())]);
    let (window, token) = (window(&rt), editor_token(&rt));
    rt.update(move |s, _| type_sentence(s, window, token, LATE_SENTENCE));
    settle(&mut rt, 2);
    assert!(reviewing(step(&rt)), "{}", shown(step(&rt)));
    let pressed = key(serial(&rt), "save");
    press(&mut rt, &pressed);
    assert_eq!(writes(&sent), []);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(problem(step(&rt)), Some(changed_words()));
    assert!(instructions_in(&rt, window).ends_with(LATE_SENTENCE));

    let serial = review_again(&mut rt, window, token);
    save_now(&mut rt, window, serial);
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
    let prompt = saves(&sent)[0]["prompt"].as_str().unwrap().to_owned();
    assert!(
        prompt.contains(ADDED_SENTENCE) && prompt.ends_with(LATE_SENTENCE),
        "{prompt}"
    );
}

/// Text that reaches the editor after Save new version was pressed and
/// before its receipt lands is newer than what was saved: the receipt
/// closes the step but leaves the editor open with that text.
#[test]
fn text_newer_than_the_save_is_not_discarded_when_its_receipt_lands() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(&mut rt, vec![Ok(receipt())]);
    let (window, serial, token) = (window(&rt), serial(&rt), editor_token(&rt));
    rt.update(move |s, tx| {
        save_as_drawn(s, window, serial, tx);
        type_sentence(s, window, token, LATE_SENTENCE);
    });
    assert!(instructions_in(&rt, window).ends_with(LATE_SENTENCE));
    settle(&mut rt, 4);
    assert_eq!(writes(&sent), [Op::CorePersonaSave]);
    assert!(here_free(&rt), "the receipt settled the save");
    let saved = saves(&sent)[0]["prompt"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(!saved.contains(LATE_SENTENCE));
    assert!(step(&rt).is_none(), "{}", shown(step(&rt)));
    assert!(
        editor_open(&rt) && instructions_in(&rt, window).ends_with(LATE_SENTENCE),
        "the receipt left the editor open: {}; the text typed after the press, which the save \
         didn't carry, is held: {}",
        editor_open(&rt),
        instructions_in(&rt, window).ends_with(LATE_SENTENCE)
    );
    assert_eq!(
        reads(&sent),
        LIST_AND_READ,
        "the editor left open read again"
    );
}

#[test]
fn a_late_receipt_lookup_uses_the_original_save_and_keeps_newer_text() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(
        &mut rt,
        vec![
            Err(lost()),
            Ok(json!({"result": {"state": "not_recorded"}})),
            Ok(super::done(&receipt())),
        ],
    );
    let (window, serial, token) = (window(&rt), serial(&rt), editor_token(&rt));
    rt.update(move |s, tx| save_as_drawn(s, window, serial, tx));
    settle(&mut rt, 4);
    assert!(!here_free(&rt));
    rt.update(move |s, _| {
        type_sentence(s, window, token, LATE_SENTENCE);
        super::super::check_again_as_drawn(s, window, serial);
    });
    settle(&mut rt, 4);
    assert_eq!(
        ops(&sent),
        [
            Op::CorePersonaSave,
            Op::CorePersonaRequestStatus,
            Op::CorePersonaRequestStatus,
            Op::CorePersonaList,
            Op::CorePersonaRead,
        ]
    );
    let calls = sent.borrow();
    assert_eq!(calls[2].1["params"], calls[0].1);
    assert_eq!(calls[2], calls[1]);
    assert!(here_free(&rt) && step(&rt).is_none());
    assert!(instructions_in(&rt, window).ends_with(LATE_SENTENCE));
}

// --- What is installed changing under an open review ------------------------------------

/// An edit that adds a Catalog skill pins the version the Catalog says is
/// installed when the review opens. Once the Catalog says another version
/// is installed, Save new version doesn't send the pin of the version that
/// was, and uses no authorization.
#[test]
fn a_review_confirmed_after_what_is_installed_changed_sends_no_earlier_pin() {
    let mut rt = scene("persona-editor-private", SIZE);
    let sent = serving(&mut rt, vec![Ok(receipt())]);
    let window = window(&rt);
    rt.update(move |s, _| {
        installed_extra_skill(s, "1.0.0");
        let token = edit_reviewer_in(s, window, Some(EXTRA_SKILL));
        open_review(s, window, token);
    });
    settle(&mut rt, 2);
    assert!(reviewing(step(&rt)), "{}", shown(step(&rt)));
    let pinned = match step(&rt).map(|opened| &opened.view) {
        Some(View::Review {
            reservation: Some(reservation),
            ..
        }) => editor_in(&rt, window)
            .and_then(|editor| editor.opening.reserved(reservation))
            .map(|write| {
                (
                    write.selection_revision(),
                    write.params()["requires"].clone(),
                )
            }),
        _ => None,
    };
    let (revision, requires) = pinned.expect("the review holds its write");
    assert!(revision.is_some(), "the edit used what is installed");
    assert!(requires.to_string().contains(EXTRA_SKILL), "{requires}");

    rt.update(|s, _| installed_extra_skill(s, "1.1.0"));
    settle(&mut rt, 2);
    let pressed = key(serial(&rt), "save");
    press(&mut rt, &pressed);
    let sent_pins: Vec<Value> = saves(&sent)
        .iter()
        .map(|params| params["requires"].clone())
        .collect();
    assert!(
        sent_pins.is_empty(),
        "after the Catalog said {EXTRA_SKILL} 1.1.0 is installed, the save went out pinning \
         {sent_pins:?}; the step shows {}",
        shown(step(&rt))
    );
    assert!(crate::gate::take_authorized().is_empty());
}
