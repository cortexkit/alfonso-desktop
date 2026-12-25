//! The review under an existing project's Kind row: picking another kind
//! only reads what the change would mean for the project's memory pack,
//! and only the review's own "Change kind" sends the one gated
//! `project.set_domain`. The fake Entorhinal answers with the served samples
//! in `fixtures/project-pack-v1/kind-preview.json`, moved to pj-atlas.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use alfonso_core::panes::projects::kind_review as words;

use super::{keys::focused, pack::sent, *};
use crate::{screen_tests::labelled, shown::Shown};

const SERVED: &str = include_str!("../../../../fixtures/project-pack-v1/kind-preview.json");
const ROW: &str = "projects-button-domain";
const CANCEL: &str = "projects-button-kind-cancel";
const CHANGE: &str = "projects-button-kind-change";
const CARD: &str = "projects-kind-review";
const CLEAR: &str = "@example/domain-clear";
/// The title while pj-atlas, of kind @example/atlas-domain, is reviewed for
/// @example/domain-clear.
const TITLE: &str = "Change Kind from @example/atlas-domain to @example/domain-clear?";
const COUNTED_3: &str = "3 of this project’s memories are in categories that pack doesn’t have. They are kept and Fonsos still see them. The nightly upkeep stops maintaining them.";
const KEEPS: &str = "This project will keep using @example/project-memory.";

/// The served reply of `case`, moved to pj-atlas.
fn served(case: &str) -> Value {
    let cases: Vec<Value> = serde_json::from_str(SERVED).unwrap();
    let mut reply = cases
        .into_iter()
        .find(|row| row["case"] == case)
        .unwrap_or_else(|| panic!("no served case {case}"))["reply"]
        .clone();
    if let Some(result) = reply.get_mut("result") {
        result["project_id"] = json!("pj-atlas");
    }
    reply
}

/// pj-atlas's pack as Entorhinal reads it: its own on the Direct route's
/// samples, none on the phone's.
#[derive(Clone, Copy)]
enum Own {
    Pack,
    None,
}

/// Entorhinal for pj-atlas: its pack read, the kinds its catalog names, the
/// pack row's own preview, `preview` for each kind preview, and a kind
/// change it accepts.
fn kind_window(
    calls: &Calls,
    own: Own,
    mut preview: impl FnMut(&Value) -> Result<Vec<u8>, CallError> + Send + 'static,
) -> Runtime<App> {
    let mut rt = window((1400., 1000.), calls, |_, _| None);
    rt.update(|s, _| {
        calls.install_answers(s, move |op, params| match op {
            Op::ProjectGetPack => Some(bytes(&match own {
                Own::Pack => json!({"result":{"project_id":"pj-atlas","state":"set","local":true,
                    "pack":{"name":"@example/project-memory","version":"1.0.0"}}}),
                Own::None => json!({"result":{"project_id":"pj-atlas","state":"unset"}}),
            })),
            Op::ProjectCatalogDefaults => Some(bytes(&json!({"result":{"defaults":[
                {"domain":CLEAR,"pack":"@example/memory-clear"},
                {"domain":"@example/domain-clear-unknown","pack":"@example/none"},
                {"domain":"@example/domain-clear-conflict","pack":"@example/memory-clear-a"},
            ]}}))),
            Op::ProjectPackChangePreview if params.get("domain").is_some() => Some(preview(&params)),
            // The pack row's own read of the pack a project without one uses.
            Op::ProjectPackChangePreview => Some(bytes(&json!({"result":{"project_id":"pj-atlas",
                "current_pack":null,"target_pack":null,"affected":0,"default":{"state":"chosen",
                "name":"@example/memory-atlas","version":"1.0.0","selected_by":"domain_default"}}}))),
            Op::ProjectSetDomain => Some(bytes(&json!({"result":{"project_id":params["project_id"],
                "domain":params["domain"],"generation":20,"noop":false}}))),
            _ => None,
        });
    });
    press(&mut rt, "projects-project:pj-atlas");
    until(&mut rt, |rt| {
        rect_of(rt, ROW).is_some() && rect_of(rt, PACK_BUTTON).is_some()
    });
    rt
}

/// Answers every kind preview with the served reply of `case`.
fn answering(case: &str) -> impl FnMut(&Value) -> Result<Vec<u8>, CallError> + Send + 'static {
    let reply = served(case);
    move |_| bytes(&reply)
}

/// The kind previews sent, by their parameters.
fn previews(calls: &Calls) -> Vec<Value> {
    sent(calls, Op::ProjectPackChangePreview)
        .into_iter()
        .filter(|params| params.get("domain").is_some())
        .collect()
}

fn kind_writes(calls: &Calls) -> Vec<Value> {
    sent(calls, Op::ProjectSetDomain)
}

/// The Kind menu's line for `kind`, once the menu shows it: where it is
/// and its key.
fn menu_line(rt: &mut Runtime<App>, kind: &str) -> ([f32; 4], Option<String>) {
    until(rt, |rt| {
        rt.elements()
            .into_iter()
            .any(|e| e.label.as_deref() == Some(kind) && !e.exiting)
    });
    rt.elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some(kind) && !e.exiting)
        .map(|e| (e.rect, e.key))
        .unwrap()
}

/// Picks `kind` in pj-atlas's Kind menu with the pointer.
fn pick_kind(rt: &mut Runtime<App>, kind: &str) {
    press(rt, ROW);
    let (rect, _) = menu_line(rt, kind);
    click(rt, rect);
}

fn change_kind_offered(rt: &Runtime<App>) -> bool {
    rect_of(rt, CHANGE).is_some()
}

/// Picking another kind opens the review and reads its preview, and writes
/// nothing; only "Change kind" sends one gated `project.set_domain`.
#[test]
fn projects_kind_pick_reviews_first_and_change_kind_sends_one_gated_write() {
    let calls = Calls::default();
    let mut rt = kind_window(&calls, Own::None, answering("phone-kind-with-default"));
    crate::gate::take_authorized();
    pick_kind(&mut rt, CLEAR);
    settle(&mut rt, 3);
    assert!(
        kind_writes(&calls).is_empty(),
        "picking a kind wrote it before any review"
    );
    until(&mut rt, |rt| top_of(rt, TITLE).is_some());
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(
        previews(&calls),
        [json!({"domain": CLEAR, "project_id": "pj-atlas"})],
        "one read of the kind alone, naming no pack"
    );
    until(&mut rt, |rt| {
        top_of(
            rt,
            &format!("This project will use @example/memory-clear. {COUNTED_3}"),
        )
        .is_some()
    });
    assert!(
        rect_of(&rt, ROW).is_none(),
        "the review stands in for the row's button"
    );
    let card = rect_of(&rt, CARD).expect("the review's card");
    let row = rect_of(&rt, "projects-fact:domain").expect("the Kind row");
    let pack = rect_of(&rt, "projects-fact:pack").expect("the pack row");
    assert!(
        card[1] >= row[1] + row[3] && card[1] + card[3] <= pack[1],
        "the review stands directly under Kind"
    );
    press(&mut rt, CHANGE);
    until(&mut rt, |rt| rect_of(rt, CARD).is_none());
    let writes = kind_writes(&calls);
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0]["project_id"], "pj-atlas");
    assert_eq!(writes[0]["domain"], CLEAR);
    assert!(
        writes[0]["request_key"]
            .as_str()
            .is_some_and(|key| !key.is_empty())
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1, "one press authorises one change");
    assert_eq!(passed[0].kind, "project.set_domain");
    assert_eq!(passed[0].target, "pj-atlas");
    assert_eq!(
        sent(&calls, Op::ProjectClearPack).len() + sent(&calls, Op::ProjectSetPack).len(),
        0,
        "a kind change never sets or clears a pack"
    );
    settle(&mut rt, 10);
    assert_eq!(kind_writes(&calls).len(), 1, "nothing was sent again");
    assert_eq!(previews(&calls).len(), 1);
}

/// Picking the kind the project has opens nothing and reads nothing.
#[test]
fn projects_kind_pick_of_the_same_kind_does_nothing() {
    let calls = Calls::default();
    let mut rt = kind_window(&calls, Own::None, answering("phone-kind-with-default"));
    pick_kind(&mut rt, "@example/atlas-domain");
    settle(&mut rt, 5);
    assert!(rect_of(&rt, CARD).is_none());
    assert!(previews(&calls).is_empty());
    assert!(kind_writes(&calls).is_empty());
    assert!(rect_of(&rt, ROW).is_some());
}

/// Frames until `ready`, or a failure naming `what` and where the keyboard
/// is.
fn wait(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..180 {
        rt.frame(1. / 60.);
        if ready(rt) {
            return;
        }
    }
    panic!(
        "never reached: {what}; the keyboard is at {:?}",
        focused(rt)
    );
}

/// From the keyboard alone: the menu, the review with the keyboard on
/// Cancel, Escape back to the row with nothing written, then the review
/// again and Return on "Change kind". A second Return queued behind it, and
/// one after, send nothing more.
#[test]
fn projects_kind_review_works_from_the_keyboard_alone() {
    let calls = Calls::default();
    let mut rt = kind_window(&calls, Own::None, answering("phone-no-kind"));
    let open = |rt: &mut Runtime<App>| {
        super::keys::tab_to(rt, ROW);
        key(rt, Key::Enter);
        let line = menu_line(rt, rules::NO_KIND).1.expect("a keyed menu line");
        for _ in 0..12 {
            if focused(rt).as_deref() == Some(line.as_str()) {
                break;
            }
            key(rt, Key::Down);
        }
        assert_eq!(focused(rt).as_deref(), Some(line.as_str()));
        key(rt, Key::Enter);
        wait(rt, "the review", |rt| {
            top_of(rt, "Change Kind from @example/atlas-domain to None?").is_some()
        });
    };
    open(&mut rt);
    wait(&mut rt, "the keyboard on Cancel", |rt| {
        focused(rt).as_deref() == Some(CANCEL)
    });
    wait(&mut rt, "the answer", change_kind_offered);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(CANCEL),
        "the answer leaves the keyboard on Cancel"
    );
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the review closed", |rt| {
        rect_of(rt, CARD).is_none()
    });
    wait(&mut rt, "the keyboard back on the row", |rt| {
        focused(rt).as_deref() == Some(ROW)
    });
    assert!(kind_writes(&calls).is_empty());
    open(&mut rt);
    wait(&mut rt, "Change kind offered", change_kind_offered);
    assert!(top_of(&rt, "This project will use @cortexkit/memory-swe. 1 of this project’s memories is in a category that pack doesn’t have. It is kept and Fonsos still see it. The nightly upkeep stops maintaining it.").is_some());
    assert_eq!(
        previews(&calls).last(),
        Some(&json!({"domain": null, "project_id": "pj-atlas"})),
        "no kind is asked as an explicit null"
    );
    super::keys::tab_to(&mut rt, CHANGE);
    crate::gate::take_authorized();
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    wait(&mut rt, "the review closed on its change", |rt| {
        rect_of(rt, CARD).is_none()
    });
    key(&mut rt, Key::Enter);
    settle(&mut rt, 5);
    let writes = kind_writes(&calls);
    assert_eq!(writes.len(), 1, "one Return, one change");
    assert!(writes[0]["domain"].is_null());
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// Each served answer, in a window: the words the review says and whether
/// it offers the change. A project with its own pack keeps it whatever the
/// new kind's default.
#[test]
fn projects_kind_review_says_each_served_answer() {
    let cases = [
        (
            "phone-kind-with-default",
            Own::None,
            CLEAR,
            format!("This project will use @example/memory-clear. {COUNTED_3}"),
        ),
        (
            "phone-kind-without-default",
            Own::None,
            "@example/domain-clear-unknown",
            words::NO_SINGLE_DEFAULT.into(),
        ),
        (
            "phone-kind-with-conflicting-defaults",
            Own::None,
            "@example/domain-clear-conflict",
            words::NO_SINGLE_DEFAULT.into(),
        ),
        (
            "phone-kind-count-unavailable",
            Own::None,
            CLEAR,
            words::UNCHECKED.into(),
        ),
        ("direct-kind-with-default", Own::Pack, CLEAR, KEEPS.into()),
        (
            "direct-kind-without-default",
            Own::Pack,
            "@example/domain-clear-unknown",
            KEEPS.into(),
        ),
        (
            "direct-kind-with-conflicting-defaults",
            Own::Pack,
            "@example/domain-clear-conflict",
            KEEPS.into(),
        ),
        ("direct-no-kind", Own::Pack, rules::NO_KIND, KEEPS.into()),
        (
            "direct-kind-count-unavailable",
            Own::Pack,
            CLEAR,
            KEEPS.into(),
        ),
    ];
    for (case, own, kind, says) in cases {
        let calls = Calls::default();
        let mut rt = kind_window(&calls, own, answering(case));
        pick_kind(&mut rt, kind);
        until(&mut rt, |rt| top_of(rt, &says).is_some());
        assert!(change_kind_offered(&rt), "{case} offers the change");
        assert_eq!(previews(&calls).len(), 1, "{case}");
        assert!(kind_writes(&calls).is_empty(), "{case}");
    }
}

/// An Entorhinal from before kind previews refuses the kind as a parameter
/// it doesn't take: the review warns that the app couldn't check and still
/// offers the change. An answer that contradicts what the app read, or no
/// answer, offers only Close.
#[test]
fn projects_kind_review_warns_when_unchecked_and_refuses_what_contradicts() {
    let calls = Calls::default();
    let mut rt = kind_window(&calls, Own::None, |_| {
        bytes(&json!({"code":"invalid_params","detail":null,"message":"unknown field `domain`"}))
    });
    pick_kind(&mut rt, CLEAR);
    until(&mut rt, |rt| top_of(rt, words::UNCHECKED).is_some());
    assert!(change_kind_offered(&rt));
    press(&mut rt, CHANGE);
    until(&mut rt, |rt| rect_of(rt, CARD).is_none());
    assert_eq!(kind_writes(&calls).len(), 1);

    let closed = |own: Own, reply: Result<Vec<u8>, CallError>, kind: &str| {
        let calls = Calls::default();
        let reply = Arc::new(std::sync::Mutex::new(Some(reply)));
        let mut rt = kind_window(&calls, own, move |_| {
            reply.lock().unwrap().take().expect("one read")
        });
        crate::gate::take_authorized();
        pick_kind(&mut rt, kind);
        until(&mut rt, |rt| {
            top_of(rt, "What this change would do can’t be read right now.").is_some()
        });
        assert!(!change_kind_offered(&rt));
        assert!(labelled(&rt, "Close").is_some());
        press(&mut rt, CANCEL);
        until(&mut rt, |rt| rect_of(rt, CARD).is_none());
        assert!(kind_writes(&calls).is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    };
    // The Direct route's answer, naming a pack the app read pj-atlas without.
    closed(Own::None, bytes(&served("direct-kind-with-default")), CLEAR);
    // The phone's, for a project the app read with a pack of its own.
    closed(Own::Pack, bytes(&served("phone-kind-with-default")), CLEAR);
    // Another project's answer.
    let mut other = served("phone-kind-with-default");
    other["result"]["project_id"] = json!("pj-notes");
    closed(Own::None, bytes(&other), CLEAR);
    // A default by the rule for no kind, for a kind.
    closed(Own::None, bytes(&served("phone-no-kind")), CLEAR);
    // A route that closed before the answer.
    closed(
        Own::None,
        Err(CallError::NotSent("the route closed".into())),
        CLEAR,
    );
}

/// The review's answer counts only for the review it was read for, over
/// the connection it went out on, while the project's kind is as read. A
/// late answer after any of those changed authorizes nothing; a "Change
/// kind" drawn for an earlier review, or pressed in another window, sends
/// nothing.
#[test]
fn projects_kind_review_answer_and_press_hold_to_their_own_review() {
    let calls = Calls::default();
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    let reply = served("phone-kind-with-default");
    let mut rt = kind_window(&calls, Own::None, move |_| {
        counted.fetch_add(1, Ordering::SeqCst);
        bytes(&reply)
    });
    let take = |rt: &mut Runtime<App>| {
        let mut held = Vec::new();
        rt.update(|s, _| held = std::mem::take(&mut Shown::quiet(&mut s.data.projects).events));
        assert!(
            held.iter()
                .any(|event| matches!(event, crate::source::projects::Event::KindPreview(..))),
            "the answer was still out"
        );
        held
    };
    let give = |rt: &mut Runtime<App>, held: Vec<crate::source::projects::Event>| {
        rt.update(|s, _| Shown::quiet(&mut s.data.projects).events.extend(held));
        settle(rt, 3);
    };

    // A reconnect while the answer is out.
    pick_kind(&mut rt, CLEAR);
    let held = take(&mut rt);
    rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(2));
    give(&mut rt, held);
    assert!(
        rect_of(&rt, CARD).is_none(),
        "the review closed with its connection"
    );
    assert!(!change_kind_offered(&rt));

    // The kind changed elsewhere while the answer is out.
    pick_kind(&mut rt, CLEAR);
    let held = take(&mut rt);
    rt.update(|s, _| {
        s.data
            .projects
            .facts
            .domains
            .insert("pj-atlas".into(), Some("@example/other".into()));
    });
    give(&mut rt, held);
    assert!(
        rect_of(&rt, CARD).is_none(),
        "the review closed with the kind it read"
    );
    rt.update(|s, _| {
        s.data
            .projects
            .facts
            .domains
            .insert("pj-atlas".into(), Some("@example/atlas-domain".into()));
    });
    settle(&mut rt, 3);

    // An earlier review's answer, after it was cancelled and another opened.
    pick_kind(&mut rt, CLEAR);
    let first = take(&mut rt);
    let earlier = rt
        .state
        .panes
        .projects
        .kind_review
        .as_ref()
        .unwrap()
        .number();
    press(&mut rt, CANCEL);
    pick_kind(&mut rt, CLEAR);
    let second = take(&mut rt);
    give(&mut rt, first);
    assert!(
        top_of(&rt, words::CHECKING).is_some(),
        "an earlier review's answer doesn't answer this one"
    );
    assert!(!change_kind_offered(&rt));
    give(&mut rt, second);
    until(&mut rt, change_kind_offered);
    let now = rt
        .state
        .panes
        .projects
        .kind_review
        .as_ref()
        .unwrap()
        .number();
    assert_ne!(earlier, now);
    let pane = visible(&rt.state, rt.state.windows.first_id()).unwrap();
    rt.update(|s, tx| super::super::actions::activate(s, Action::KindConfirm(earlier), pane, tx));
    settle(&mut rt, 3);
    assert!(
        kind_writes(&calls).is_empty(),
        "a press drawn for an earlier review"
    );

    // A second window showing the same page presses nothing of this one's.
    crate::windows::let_tests_open_windows();
    rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 2);
    let b = rt.shared_window_keys()[0].to_owned();
    rt.with_window(&b, |window| {
        window.update(|s, tx| {
            s.open_view_keyed(rules::TITLE, tx);
            let which = s.windows.id_of(tx.window_key());
            pick_project_in(s, which, "pj-atlas");
        });
        settle(window, 3);
        window.update(|s, tx| {
            let which = s.windows.id_of(tx.window_key());
            let pane = visible(s, which).expect("B shows the place");
            super::super::actions::activate(s, Action::KindConfirm(now), pane, tx);
        });
        settle(window, 2);
    })
    .expect("the second window is open");
    assert!(kind_writes(&calls).is_empty(), "a press in another window");
    assert!(
        change_kind_offered(&rt),
        "the review stays where it was opened"
    );
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(previews(&calls).len(), reads.load(Ordering::SeqCst));
    assert_eq!(previews(&calls).len(), 4, "one read for each review opened");
}

/// A pointer held on "Change kind" while the review it was drawn for gives
/// way to another sends nothing on release.
#[test]
fn projects_kind_change_held_across_another_review_sends_nothing() {
    let calls = Calls::default();
    let mut rt = kind_window(&calls, Own::None, answering("phone-kind-with-default"));
    pick_kind(&mut rt, CLEAR);
    until(&mut rt, change_kind_offered);
    let rect = rect_of(&rt, CHANGE).unwrap();
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    // The review is replaced by a fresh one of the same change.
    rt.update(|s, tx| {
        let pane = visible(s, s.windows.first_id()).unwrap();
        super::super::actions::activate(s, Action::KindCancel, pane, tx);
        super::super::kind::open(s, "pj-atlas", Some(CLEAR), tx);
    });
    until(&mut rt, change_kind_offered);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        kind_writes(&calls).is_empty(),
        "a press held across reviews"
    );
    assert!(rect_of(&rt, CARD).is_some());
}

/// A window a script drives reads the preview like any other, and its
/// "Change kind" sends nothing.
#[test]
fn projects_kind_review_in_a_look_only_window_sends_nothing() {
    let calls = Calls::default();
    let mut rt = kind_window(&calls, Own::None, answering("phone-kind-with-default"));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    crate::gate::take_authorized();
    pick_kind(&mut rt, CLEAR);
    until(&mut rt, change_kind_offered);
    let change = labelled(&rt, words::CHANGE_KIND).expect("the button's spoken label");
    click(&mut rt, change);
    settle(&mut rt, 3);
    assert!(kind_writes(&calls).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

/// The review's controls are named for a screen reader as they read, and a
/// press through them does what a pointer's does.
#[test]
fn projects_kind_review_controls_are_spoken_and_pressable() {
    let calls = Calls::default();
    let mut rt = kind_window(&calls, Own::Pack, answering("direct-kind-with-default"));
    pick_kind(&mut rt, CLEAR);
    until(&mut rt, |rt| top_of(rt, KEEPS).is_some());
    let cancel = labelled(&rt, "Cancel").expect("Cancel is spoken");
    let change = labelled(&rt, words::CHANGE_KIND).expect("Change kind is spoken");
    assert!(cancel[0] < change[0], "Cancel comes first");
    crate::gate::take_authorized();
    click(&mut rt, change);
    until(&mut rt, |rt| rect_of(rt, CARD).is_none());
    assert_eq!(kind_writes(&calls).len(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// The review stands where the pack question does: the same column and
/// width, at each of the window sizes the pictures use.
#[test]
fn projects_kind_review_stands_in_the_pack_questions_column() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let calls = Calls::default();
        let mut rt = window(size, &calls, |_, _| None);
        rt.update(|s, _| {
            calls.install_answers(
                s,
                super::pack::entorhinal(|_, params| {
                    Ok(super::pack::answer(super::pack::CLEARED, params))
                }),
            );
        });
        press(&mut rt, "projects-project:pj-atlas");
        until(&mut rt, |rt| rect_of(rt, ROW).is_some());
        rt.update(|s, tx| super::super::kind::open(s, "pj-atlas", None, tx));
        until(&mut rt, |rt| rect_of(rt, CARD).is_some());
        let kind = rect_of(&rt, CARD).unwrap();
        rt.update(|s, tx| {
            let pane = visible(s, s.windows.first_id()).unwrap();
            super::super::actions::activate(
                s,
                Action::PackOffer {
                    project: "pj-atlas".into(),
                    offer: Offer::Default,
                },
                pane,
                tx,
            );
        });
        until(&mut rt, |rt| rect_of(rt, "projects-pack-change").is_some());
        let pack = rect_of(&rt, "projects-pack-change").unwrap();
        assert_eq!(kind[0], pack[0], "{size:?}: the same left edge");
        assert_eq!(kind[2], pack[2], "{size:?}: the same width");
        assert!(kind[2] > 0., "{size:?}");
    }
}
