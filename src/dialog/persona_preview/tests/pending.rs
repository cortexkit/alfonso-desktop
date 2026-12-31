//! Answers that come back while something else changed: while the person
//! is changing Preview settings, after Preview settings asked again, and
//! after the Catalog's record of what this computer has installed names
//! another version of the base the persona builds on. Each pair's two
//! answers are held back as they were sent and let through in the order a
//! test names, as two separate calls may come back.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::panes::persona_editor::FONSO_BASE_PACKAGE;
use alfonso_core::panes::persona_template::preview::{Setting, Setup, setting};
use alfonso_core::wire::Op;
use alfonso_core::wire::cloud_catalog::browse;
use alfonso_core::wire::persona_authoring::PackageName;
use alfonso_core::wire::projects::kinds::{self, Answer};
use rune::Runtime;
use serde_json::{Value, json};

use super::super::source::stand_in;
use super::super::{BLOCKED, OUTDATED, View, key, open, pair, settings};
use super::{
    SIZE, Sent, WEB_SEARCH, answering, editor, holds, preview, serial, shows, token, tool_answer,
    window,
};
use crate::dialog::Dialog;
use crate::dialog::persona_editor::held_mut;
use crate::dialog::persona_save::source::read_for_editor;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::source::agent_dialogs::Reply;
use crate::state::App;

/// A new persona, Reviewer, building on nothing.
const CREATED: &str = "persona-editor-created";
/// The same Reviewer building on Fonso base, a Catalog persona.
const EXTENDED: &str = "persona-editor-extended";
/// The instructions typed before the preview opens.
const TYPED: &str = "Review the changes.";

#[test]
fn the_insert_dialogs_read_the_default_once_without_opening_preview() {
    for action in ["template-inputs", "insert-value", "insert-condition"] {
        let mut rt = scene(CREATED, SIZE);
        let sent = answering(&mut rt, tool_answer);
        let (window, token) = (window(&rt), token(&rt));
        rt.update(move |s, tx| {
            let editor = held_mut(s, window, token).unwrap();
            editor.instructions.type_for_scene(TYPED, 0..0);
            assert!(editor.served.is_none());
            match action {
                "insert-condition" => {
                    crate::dialog::persona_instructions::condition::open_as_drawn(
                        s, window, token, tx,
                    )
                }
                "insert-value" => {
                    crate::dialog::persona_insert::open_value(s, window, token, String::new())
                }
                _ => crate::dialog::persona_insert::open_inputs(s, window, token, String::new()),
            }
        });
        settle(&mut rt, 4);
        let requests = previews_sent(&sent);
        assert_eq!(requests.len(), 1, "{action}");
        assert!(requests[0].get("context").is_none());
        assert!(requests[0].get("agent_id").is_none());
        assert!(requests[0].to_string().contains(TYPED));
        assert!(
            matches!(
                rt.state.windows.first().dialog.as_ref(),
                Some(Dialog::PersonaInsert(_))
            ),
            "{action}"
        );
        assert!(editor(&rt).served.is_some(), "{action}");
        assert!(!shows(&rt, "Reading template inputs…"));
        assert!(!shows(&rt, "Template inputs haven’t been read yet."));
        assert!(
            matches!(rt.state.windows.first().dialog.as_ref(), Some(Dialog::PersonaInsert(o)) if o.form.is_some())
        );
        assert_eq!(editor(&rt).instructions.rules.text(), Some(TYPED));
    }
}

#[test]
fn a_closed_inputs_read_cannot_fill_a_later_opening() {
    let mut rt = scene(CREATED, SIZE);
    let sent = answering(&mut rt, tool_answer);
    let (window, token) = (window(&rt), token(&rt));
    let show = move |s: &mut App| {
        held_mut(s, window, token)
            .unwrap()
            .instructions
            .type_for_scene(TYPED, 0..0);
        crate::dialog::persona_insert::open_inputs(s, window, token, String::new());
    };
    let old = holding(&mut rt, show);
    rt.update(crate::dialog::close);
    settle(&mut rt, 2);
    let new = holding(&mut rt, show);
    assert_eq!(previews_sent(&sent).len(), 2);
    release(&mut rt, old, &[0]);
    assert!(editor(&rt).served.is_none());
    assert!(shows(&rt, "Reading template inputs…"));
    release(&mut rt, new, &[0]);
    assert!(shows(&rt, "This Fonso"));
    assert!(editor(&rt).served.is_some());
}

#[test]
fn a_failed_template_read_can_be_retried_from_the_keyboard() {
    let mut rt = scene(CREATED, SIZE);
    let first = answering(&mut rt, |_| b"{}".to_vec());
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, _| {
        held_mut(s, window, token)
            .unwrap()
            .instructions
            .type_for_scene(TYPED, 0..0);
        crate::dialog::persona_insert::open_inputs(s, window, token, String::new());
    });
    settle(&mut rt, 4);
    assert_eq!(previews_sent(&first).len(), 1);
    assert!(editor(&rt).served.is_none());
    let retry = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .find(|key| key.starts_with("persona-inputs-") && key.ends_with("-retry"))
        .unwrap();
    let again = answering(&mut rt, tool_answer);
    super::focus(&mut rt, retry);
    super::press(&mut rt, rune::Key::Enter);
    settle(&mut rt, 4);
    assert_eq!(previews_sent(&again), previews_sent(&first));
    assert!(editor(&rt).served.is_some());
    assert!(shows(&rt, "This Fonso"));
    assert!(!shows(&rt, "Check again"));
}

/// Preview answers held back by a test until it lets them through.
type Kept = Rc<RefCell<Vec<Reply>>>;

/// The preview answers waiting to be polled, taken out of the queue; every
/// other answer stays in it.
fn take_previews(s: &mut App) -> Vec<Reply> {
    let (previews, others): (Vec<Reply>, Vec<Reply>) =
        std::mem::take(&mut s.data.agent_dialogs.replies)
            .into_iter()
            .partition(|reply| matches!(reply, Reply::PersonaPreview(_)));
    s.data.agent_dialogs.replies = others;
    previews
}

/// Runs `act` and holds back the preview answers it asked for, in the
/// order they were sent: a pair's left side, then its right.
fn holding(rt: &mut Runtime<App>, act: impl FnOnce(&mut App) + 'static) -> Vec<Reply> {
    let kept: Kept = Rc::default();
    let into = kept.clone();
    rt.update(move |s, _| {
        act(s);
        *into.borrow_mut() = take_previews(s);
    });
    settle(rt, 2);
    kept.take()
}

/// Types Reviewer's instructions and holds the answer containing the
/// service's initial sample, before either side of the pair is requested.
fn open_default(rt: &mut Runtime<App>) -> Vec<Reply> {
    let (window, token) = (window(rt), token(rt));
    holding(rt, move |s| {
        if let Some(editor) = held_mut(s, window, token) {
            editor.instructions.type_for_scene(TYPED, 0..0);
        }
        open(s, window, token, "Preview".into(), String::new());
    })
}

/// Supply the default and intercept both comparison replies in the same
/// update, so neither can land before the test changes the window.
fn open_waiting(rt: &mut Runtime<App>) -> Vec<Reply> {
    let mut replies = open_default(rt);
    assert_eq!(replies.len(), 1);
    let Reply::PersonaPreview(initial) = replies.pop().unwrap() else {
        unreachable!()
    };
    let window = window(rt);
    holding(rt, move |s| {
        assert!(super::super::source::landed(s, window, *initial));
    })
}

/// Lets the held answers `waiting` through, in the order of their
/// positions in `order`, and polls them.
fn release(rt: &mut Runtime<App>, waiting: Vec<Reply>, order: &[usize]) {
    let mut slots: Vec<Option<Reply>> = waiting.into_iter().map(Some).collect();
    let ordered: Vec<Reply> = order
        .iter()
        .map(|&at| slots[at].take().expect("each answer is let through once"))
        .collect();
    rt.update(move |s, _| s.data.agent_dialogs.replies.extend(ordered));
    settle(rt, 3);
}

/// The parameters of each `persona.preview` sent so far.
fn previews_sent(sent: &Sent) -> Vec<Value> {
    sent.borrow()
        .iter()
        .filter(|(op, _)| *op == Op::CorePersonaPreview)
        .map(|(_, params)| params.clone())
        .collect()
}

/// The service's answer when the instructions don't render: one problem,
/// on a line the typed instructions don't have.
fn problem_answer(params: &Value) -> Vec<u8> {
    if params.get("context").is_none() {
        return tool_answer(params);
    }
    let errors = json!([{
        "code": "persona_undeclared_option", "column": 7, "kind": "undeclared_option",
        "line": 7, "message": "The prompt uses option `lenght`, which the persona doesn’t declare.",
    }]);
    stand_in(&[], None, errors)
}

/// Renders when the sample's effort is low, as [`change_settings`] sets
/// it; a request with any other effort comes back with a problem.
fn low_effort_renders(params: &Value) -> Vec<u8> {
    if params["context"]["model"]["variant"] == json!("low") {
        tool_answer(params)
    } else {
        problem_answer(params)
    }
}

/// What the preview dialog shows, in words for a failure message.
fn showing(rt: &Runtime<App>) -> &'static str {
    match preview(rt).map(|opened| opened.view()) {
        Some(View::Preview) => "the preview",
        Some(View::Settings(_)) => "Preview settings",
        Some(View::Problem(_)) => "a problem",
        None => "no preview",
    }
}

/// The setup being changed in Preview settings, while they show.
fn being_set(rt: &Runtime<App>) -> Option<Setup> {
    match preview(rt)?.view() {
        View::Settings(setup) => Some((**setup).clone()),
        _ => None,
    }
}

/// Opens Preview settings and sets the sample's effort to low without
/// pressing Preview: what the person has set but not asked for yet.
fn change_settings(rt: &mut Runtime<App>) -> Setup {
    let (window, token, serial) = (window(rt), token(rt), serial(rt));
    rt.update(move |s, _| {
        pair::open_settings_as_drawn(s, window, token, serial);
        settings::set_as_drawn(s, window, token, serial, Setting::Effort, "low");
    });
    settle(rt, 2);
    let form = being_set(rt).expect("Preview settings show");
    assert_eq!(setting(&form.sample, Setting::Effort), Some("low"));
    form
}

/// Presses Preview in Preview settings, holding back what it asks for.
fn apply_waiting(rt: &mut Runtime<App>) -> Vec<Reply> {
    let (window, token, serial) = (window(rt), token(rt), serial(rt));
    holding(rt, move |s| {
        settings::apply_as_drawn(s, window, token, serial);
    })
}

// --- Answers landing while Preview settings are being changed -----------------------

/// Answers that render, landing in either order while the person changes
/// Preview settings, are kept for the preview and leave the settings,
/// what was set in them and the typed instructions as they were.
#[test]
fn rendered_answers_landing_in_preview_settings_keep_what_was_set() {
    for order in [[0, 1], [1, 0]] {
        let mut rt = scene(CREATED, SIZE);
        let _sent = answering(&mut rt, tool_answer);
        let waiting = open_waiting(&mut rt);
        assert_eq!(waiting.len(), 2, "a pair asks twice");
        let form = change_settings(&mut rt);
        release(&mut rt, waiting, &order);
        let editor = editor(&rt);
        assert!(
            editor.opening.shown_preview().is_some(),
            "{order:?}: the pair landed"
        );
        assert_eq!(editor.instructions.rules.text(), Some(TYPED), "{order:?}");
        assert_eq!(showing(&rt), "Preview settings", "{order:?}");
        assert_eq!(being_set(&rt), Some(form), "{order:?}");
    }
}

/// An answer with a problem that lands, in either order, while the person
/// changes Preview settings leaves the settings and what was set in them;
/// the typed instructions stay as they were.
#[test]
fn a_problem_landing_in_preview_settings_keeps_what_was_set() {
    for order in [[0, 1], [1, 0]] {
        let mut rt = scene(CREATED, SIZE);
        let sent = answering(&mut rt, problem_answer);
        let waiting = open_waiting(&mut rt);
        assert_eq!(waiting.len(), 2, "a pair asks twice");
        let form = change_settings(&mut rt);
        release(&mut rt, waiting, &order);
        let editor = editor(&rt);
        assert!(
            editor.opening.shown_preview().is_some(),
            "{order:?}: the pair landed"
        );
        assert_eq!(editor.instructions.rules.text(), Some(TYPED), "{order:?}");
        assert_eq!(being_set(&rt), Some(form), "{order:?}");
        let (window, token, serial) = (window(&rt), token(&rt), serial(&rt));
        rt.update(move |s, _| settings::back_as_drawn(s, window, token, serial));
        settle(&mut rt, 2);
        assert_eq!(showing(&rt), "a problem", "Back shows the original result");
        assert_eq!(previews_sent(&sent).len(), 3);
    }
}

#[test]
fn a_late_compare_press_cannot_reset_settings_or_issue_a_new_pair() {
    let mut rt = scene(CREATED, SIZE);
    let sent = answering(&mut rt, low_effort_renders);
    let waiting = open_waiting(&mut rt);
    let form = change_settings(&mut rt);
    let (window, token, serial) = (window(&rt), token(&rt), serial(&rt));
    rt.update(move |s, _| {
        pair::open_settings_as_drawn(s, window, token, serial);
        pair::again_as_drawn(s, window, token, serial);
    });
    release(&mut rt, waiting, &[0, 1]);
    assert_eq!(being_set(&rt), Some(form));
    assert_eq!(previews_sent(&sent).len(), 3);
    let edited = apply_waiting(&mut rt);
    assert_eq!(edited.len(), 2);
    release(&mut rt, edited, &[1, 0]);
    assert!(holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH));
}

/// After Preview settings asked again, the earlier pair's answers, which
/// carry a problem, are dropped in whatever order they come among the new
/// pair's: only the new pair shows, and no problem.
#[test]
fn the_earlier_pairs_answers_after_preview_settings_asked_again_are_dropped() {
    // Positions 0 and 1 are the new pair's left and right; 2 and 3 the
    // earlier pair's.
    for order in [[2, 3, 0, 1], [0, 2, 3, 1], [1, 3, 0, 2], [0, 1, 3, 2]] {
        let mut rt = scene(CREATED, SIZE);
        let sent = answering(&mut rt, low_effort_renders);
        let earlier = open_waiting(&mut rt);
        assert_eq!(earlier.len(), 2, "a pair asks twice");
        change_settings(&mut rt);
        let mut waiting = apply_waiting(&mut rt);
        assert_eq!(waiting.len(), 2, "Preview asks for a new pair");
        waiting.extend(earlier);
        release(&mut rt, waiting, &order);
        assert_eq!(previews_sent(&sent).len(), 5, "{order:?}");
        assert_eq!(showing(&rt), "the preview", "{order:?}");
        let serial = serial(&rt);
        assert!(
            holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH),
            "{order:?}"
        );
        assert!(
            !holds(&rt, &key(serial, "left-instructions"), WEB_SEARCH),
            "{order:?}"
        );
    }
}

// --- Answers and this computer's installed base --------------------------------------

/// Fonso base as the Catalog lists it and, by the Catalog's record of
/// what this computer has installed, installed here at `version` alone.
/// Synthetic, and read through the live decoders.
fn base_installed(s: &mut App, version: &str) {
    let held = &mut *s.data.cloud_catalog;
    let packages = held.packages.get_or_insert_with(Vec::new);
    if !packages
        .iter()
        .any(|package| package.name == FONSO_BASE_PACKAGE)
    {
        let page = json!({"schema": "ck-catalog-browse/v1", "next_cursor": null, "packages": [{
            "name": FONSO_BASE_PACKAGE, "title": "Fonso base", "kind": "persona",
            "latest_version": "2.0.0", "first_party": true,
            "published_at": "2026-12-10T09:00:00Z", "summary": "What a Fonso starts from.",
        }]});
        let page = browse::decode(&serde_json::to_vec(&page).expect("a sample page"))
            .expect("the sample page");
        packages.extend(page.packages);
    }
    let record = json!({"result": {"packages": [{
        "kind": "persona", "name": FONSO_BASE_PACKAGE, "version": version,
        "publisher": {"scope": "@cortexkit", "first_party": true},
        "used_by": {"agents": [], "projects": []},
    }]}});
    let list = kinds::installed_reply(&serde_json::to_vec(&record).expect("a sample record"))
        .expect("the sample record of what is installed");
    held.installed = Some(Answer::Read(list));
}

/// The version of Fonso base in the installed selection the editor's
/// opening holds, if it holds one naming the base.
fn held_base(rt: &Runtime<App>) -> Option<String> {
    let base = PackageName::parse(FONSO_BASE_PACKAGE)?;
    editor(rt)
        .opening
        .installed()?
        .installed
        .iter()
        .find(|one| one.name == base)
        .map(|one| one.version.clone())
}

/// The Catalog's record says this computer has Fonso base at `version`,
/// and the editor takes what is installed the way it does as it opens and
/// after a save settles.
fn give_base(rt: &mut Runtime<App>, version: &'static str) {
    let (window, token) = (window(rt), token(rt));
    rt.update(move |s, _| {
        base_installed(s, version);
        read_for_editor(s, window, token);
    });
    settle(rt, 3);
}

/// The Catalog's record alone changes to say this computer has Alfonso
/// base at `version`, as a read of what is installed would bring it.
fn catalog_moves_to(rt: &mut Runtime<App>, version: &'static str) {
    rt.update(move |s, _| base_installed(s, version));
    settle(rt, 3);
}

/// Building on Fonso base installed here at 1.0.0, the preview names the
/// base without a version or pins, so the service renders it with the base
/// it holds as it renders; the pair shows in either order.
#[test]
fn an_extended_preview_names_its_base_without_a_version_and_shows() {
    for order in [[0, 1], [1, 0]] {
        let mut rt = scene(EXTENDED, SIZE);
        let sent = answering(&mut rt, tool_answer);
        give_base(&mut rt, "1.0.0");
        assert_eq!(held_base(&rt).as_deref(), Some("1.0.0"), "{order:?}");
        let waiting = open_waiting(&mut rt);
        assert_eq!(preview(&rt).unwrap().said(), None, "{order:?}");
        assert_eq!(waiting.len(), 2, "a pair asks twice");
        let asked = previews_sent(&sent);
        assert_eq!(asked.len(), 3, "{order:?}");
        assert!(asked[0].get("context").is_none());
        assert_eq!(asked[1]["context"]["model"]["id"], "example-model");
        for params in &asked {
            assert_eq!(params["extends"], json!(FONSO_BASE_PACKAGE), "{params}");
            assert!(params.get("requires").is_none(), "{params}");
            assert!(!params.to_string().contains("1.0.0"), "{params}");
        }
        release(&mut rt, waiting, &order);
        assert!(editor(&rt).opening.shown_preview().is_some(), "{order:?}");
        let serial = serial(&rt);
        assert!(
            holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH),
            "{order:?}"
        );
    }
}

/// The editor's own way of taking what is installed, run after the
/// Catalog's record moved to base 2.0.0, moves the preview on: answers
/// asked under base 1.0.0 are then dropped, in either order.
#[test]
fn taking_the_changed_base_drops_answers_asked_before() {
    for order in [[0, 1], [1, 0]] {
        let mut rt = scene(EXTENDED, SIZE);
        let _sent = answering(&mut rt, tool_answer);
        give_base(&mut rt, "1.0.0");
        let waiting = open_waiting(&mut rt);
        assert_eq!(waiting.len(), 2, "a pair asks twice");
        give_base(&mut rt, "2.0.0");
        assert_eq!(held_base(&rt).as_deref(), Some("2.0.0"), "{order:?}");
        release(&mut rt, waiting, &order);
        assert!(editor(&rt).opening.shown_preview().is_none(), "{order:?}");
    }
}

/// Answers asked while this computer had base 1.0.0 that land, in either
/// order, after the Catalog's record says base 2.0.0 is installed here
/// don't show as the current preview.
#[test]
fn answers_asked_before_this_computers_base_changed_dont_show_as_current() {
    for order in [[0, 1], [1, 0]] {
        let mut rt = scene(EXTENDED, SIZE);
        let sent = answering(&mut rt, tool_answer);
        give_base(&mut rt, "1.0.0");
        let waiting = open_waiting(&mut rt);
        assert_eq!(waiting.len(), 2, "a pair asks twice");
        catalog_moves_to(&mut rt, "2.0.0");
        release(&mut rt, waiting, &order);
        assert_eq!(held_base(&rt).as_deref(), Some("2.0.0"), "{order:?}");
        assert!(editor(&rt).opening.shown_preview().is_none());
        assert!(!editor(&rt).opening.preview_pending());
        assert!(shows(&rt, OUTDATED));
        assert_eq!(previews_sent(&sent).len(), 3, "no automatic retry");
    }
}

/// Pressing Preview in Preview settings after the Catalog's record says
/// this computer has base 2.0.0 sends the same requests as before, which
/// name no version: the new pair renders with whatever base the service
/// holds, and shows once both of its answers land.
#[test]
fn asking_again_after_the_base_changed_sends_the_same_unversioned_requests() {
    let mut rt = scene(EXTENDED, SIZE);
    let sent = answering(&mut rt, tool_answer);
    give_base(&mut rt, "1.0.0");
    let first = open_waiting(&mut rt);
    release(&mut rt, first, &[0, 1]);
    let before = previews_sent(&sent);
    assert_eq!(before.len(), 3);
    catalog_moves_to(&mut rt, "2.0.0");
    let (window, token, serial) = (window(&rt), token(&rt), serial(&rt));
    rt.update(move |s, _| pair::open_settings_as_drawn(s, window, token, serial));
    settle(&mut rt, 2);
    let waiting = apply_waiting(&mut rt);
    assert_eq!(waiting.len(), 2, "Preview asks for a new pair");
    let after = previews_sent(&sent);
    assert_eq!(&after[3..], &before[1..]);
    release(&mut rt, waiting, &[1, 0]);
    assert!(editor(&rt).opening.shown_preview().is_some());
    assert!(holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH));
}

/// Once the Catalog's record says this computer has base 2.0.0, pressing
/// Preview in Preview settings doesn't leave the pair rendered under base
/// 1.0.0 showing as current while the new pair's answers are on their way.
#[test]
fn asking_again_after_this_computers_base_changed_doesnt_keep_the_earlier_pair() {
    let mut rt = scene(EXTENDED, SIZE);
    let _sent = answering(&mut rt, tool_answer);
    give_base(&mut rt, "1.0.0");
    let first = open_waiting(&mut rt);
    release(&mut rt, first, &[0, 1]);
    let serial = serial(&rt);
    assert!(
        editor(&rt).opening.shown_preview().is_some(),
        "the first pair shows"
    );
    assert!(holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH));
    catalog_moves_to(&mut rt, "2.0.0");
    assert!(shows(&rt, OUTDATED));
    assert!(editor(&rt).served.is_none());
    assert!(!holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH));
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, _| pair::open_settings_as_drawn(s, window, token, serial));
    settle(&mut rt, 2);
    let waiting = apply_waiting(&mut rt);
    assert_eq!(waiting.len(), 2, "Preview asks for a new pair");
    let kept = editor(&rt).opening.shown_preview().is_some();
    let on_screen = holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH);
    assert!(
        !kept && !on_screen,
        "while the new pair is on its way, the pair answered under base 1.0.0 \
         is kept {kept} and on screen {on_screen}; the opening holds base {:?}",
        held_base(&rt)
    );
}

#[test]
fn losing_the_base_and_getting_it_back_needs_a_fresh_preview() {
    let mut rt = scene(EXTENDED, SIZE);
    let sent = answering(&mut rt, tool_answer);
    give_base(&mut rt, "1.0.0");
    let first = open_waiting(&mut rt);
    let revision = editor(&rt).opening.installed().unwrap().revision;
    catalog_moves_to(&mut rt, "1.0.0");
    assert_eq!(editor(&rt).opening.installed().unwrap().revision, revision);
    release(&mut rt, first, &[1, 0]);
    let (window, token, serial) = (window(&rt), token(&rt), serial(&rt));
    assert!(holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH));
    let form = change_settings(&mut rt);
    rt.update(|s, _| s.data.cloud_catalog.installed = None);
    settle(&mut rt, 3);
    assert_eq!(being_set(&rt), Some(form));
    assert!(editor(&rt).opening.installed().is_none());
    assert!(apply_waiting(&mut rt).is_empty());
    assert!(shows(&rt, BLOCKED));
    catalog_moves_to(&mut rt, "1.0.0");
    assert_eq!(previews_sent(&sent).len(), 3);
    let fresh = holding(&mut rt, move |s| {
        pair::again_as_drawn(s, window, token, serial)
    });
    assert_eq!(fresh.len(), 2);
    assert!(editor(&rt).opening.installed().unwrap().revision > revision);
    release(&mut rt, fresh, &[1, 0]);
    assert!(holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH));
}

#[test]
fn a_default_that_arrives_after_the_base_changes_cannot_start_a_comparison() {
    let mut rt = scene(EXTENDED, SIZE);
    let sent = answering(&mut rt, tool_answer);
    give_base(&mut rt, "1.0.0");
    let waiting = open_default(&mut rt);
    assert_eq!(waiting.len(), 1);
    catalog_moves_to(&mut rt, "2.0.0");
    release(&mut rt, waiting, &[0]);
    assert_eq!(previews_sent(&sent).len(), 1);
    assert!(preview(&rt).unwrap().setup.is_none());
    assert!(editor(&rt).served.is_none());
    assert!(shows(&rt, OUTDATED));
    let (window, token, serial) = (window(&rt), token(&rt), serial(&rt));
    rt.update(move |s, _| pair::again_as_drawn(s, window, token, serial));
    settle(&mut rt, 4);
    let requests = previews_sent(&sent);
    assert_eq!(requests.len(), 4);
    assert!(requests[1].get("context").is_none());
    assert_eq!(requests[2]["context"]["model"]["id"], "example-model");
    assert_eq!(requests[3]["context"]["model"]["id"], "example-model");
    assert!(holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH));
}
