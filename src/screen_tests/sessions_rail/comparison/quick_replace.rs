//! Writes pictures and part boxes of the list Replace… opens, in the form
//! `crates/design-check` compares, for comparing with reference pictures which
//! aren't in this repository, over the form as `quick_form.rs` draws it. Written by
//! hand, on a computer with a graphics device:
//!
//! `QUICK_PERSONAS_DESIGN_OUT=<folder> cargo test -p alfonso-desktop --lib -- \
//!  --ignored capture_quick_replace`
//!
//! writes `<folder>/quick-personas/<state>-<width>.png` and `.json` for the state
//! `replace` (what can stand in Code and web's place), at 980, 1280 and 1728 points
//! wide; and, for looking at, further states: `list-forks` (the personas to copy,
//! two of one title), `list-elsewhere` (the form on Workshop), `list-none` (nothing
//! else to choose), `list-reading` and `list-unread` (after the persona editor),
//! `list-changed` (the three, one of them changed by another window meanwhile) and
//! `list-long` (long words in every name).
//!
//! What the list shows is sample data made up for these tests, as in
//! `quick_change.rs`, never recorded data.

use alfonso_core::wire::computers::Device;

use super::quick_change::{
    RELEASE_EDITOR, REVIEWER, SENTENCE, cut, long_read, puts, sheet_page, with_own, write,
};
use super::quick_form::boxes as form_boxes;
use super::quick_personas::SIZES;
use super::*;
use crate::dialog::SURFACE;
use crate::rail::quick_personas::{AGAIN, about_key, changed_words, replace_key};
use crate::rail::quick_replace::{
    BACK, CREATE, FORK, NONE, NOTE, choose_key, offer_about_key, offer_key,
};
use crate::screen_tests::sessions_rail::chat::drawn_text;
use crate::screen_tests::sessions_rail::form::serve_editor;
use crate::source::quick_sessions::forms;
use crate::source::quick_sessions::tests::key;

/// The list for Code and web's place over the sample form, with this computer's
/// persona editor to go to; then `draw`.
fn list_page(size: (u32, u32), read: Value, draw: impl FnOnce(&mut Rig)) {
    sheet_page(size, read, |rig, _| {
        serve_editor(rig);
        rig.until("the ways to the editor", |rig| {
            crate::source::quick_sessions::saves::opened(
                rig.rt.state.windows.first().dialog.as_ref().unwrap(),
            )
            .is_some_and(|sheet| {
                sheet.making()
                    == crate::source::quick_sessions::saves::replace::Making::Here { forks: true }
            })
        });
        lists(rig, 2);
        draw(rig);
    });
}

/// Opens the list for the persona at `at` of the three.
fn lists(rig: &mut Rig, at: usize) {
    rig.rt.frame(1.);
    click_key(&mut rig.rt, &replace_key(at));
    settle(&mut rig.rt, 3);
}

/// The boxes of the form under the sheet and of the list, each with the key of the
/// element drawn for it.
fn boxes() -> Vec<(String, String)> {
    let mut boxes = form_boxes("web");
    boxes.extend(
        [
            (".sheet#0", SURFACE),
            (".flat#3", BACK),
            (".create#0", FORK),
            (".create#1", CREATE),
        ]
        .map(|(id, key)| (id.to_owned(), key.to_owned())),
    );
    for (at, selector) in [REVIEWER, RELEASE_EDITOR].into_iter().enumerate() {
        boxes.push((format!(".flat#{}", at + 1), choose_key(selector)));
        boxes.push((format!(".person-entry#{at}"), offer_key(selector)));
        boxes.push((format!(".purpose#{at}"), offer_about_key(selector)));
    }
    boxes
}

/// Puts the form under the sheet on the paired computer Workshop, and opens
/// its own sheet's list.
fn on_workshop(rig: &mut Rig, id: alfonso_core::panes::quick_sessions::OpenDraftId) {
    use crate::source::quick_sessions::recorders::{
        MODELS, PROJECTS, models_reply, projects_reply,
    };
    press(&mut rig.rt, Key::Escape);
    rig.rt.update(|s, _| {
        s.data
            .computers
            .inventory
            .as_mut()
            .unwrap()
            .devices
            .push(Device {
                fingerprint: "fb".into(),
                name: Some("Workshop".into()),
                platform: None,
                class: "computer".into(),
                trust: None,
                tunnel: "established".into(),
                carrier: None,
                last_seen: None,
                shares: None,
                remote_pairing: None,
                vault_held: None,
                pairing_release_build: None,
                proof: None,
                hub_conflict: None,
                ..Device::default()
            });
    });
    let workshop = crate::source::quick_sessions::recorders::Recorder::new();
    workshop.script.always("session.personas", with_own());
    workshop.script.always(PROJECTS, projects_reply(&[]));
    workshop.script.always(
        MODELS,
        models_reply(&[("anthropic", "Claude Opus 4.7", false)]),
    );
    rig.link("fb", Some(&workshop));
    rig.ready_again(B, &workshop);
    rig.rt
        .update(move |s, _| forms::pick_computer(s, id, &key(B)));
    rig.until("Workshop's personas", |rig| {
        forms::slots(&rig.rt.state, id).is_some_and(|(_, now)| now)
    });
    rig.settle();
    click_key(&mut rig.rt, crate::rail::quick_form::CHANGE);
    lists(rig, 2);
}

#[test]
#[ignore = "writes quick-personas comparison pictures and needs an off-screen GPU"]
fn capture_quick_replace() {
    let out = std::path::PathBuf::from(
        std::env::var_os("QUICK_PERSONAS_DESIGN_OUT").expect("set QUICK_PERSONAS_DESIGN_OUT"),
    );
    let looks: &[(String, String)] = &[(".sheet#0".into(), SURFACE.into())];
    for size in SIZES {
        // Each picture is of a window of its own: a second one of the same
        // window would be drawn without the letters of the first.
        list_page(size, with_own(), |rig| {
            write(&out, rig, "replace", size, &boxes());
        });
        let mut twins = with_own();
        twins["result"]["candidates"].as_array_mut().unwrap().push(
            json!({"persona": "@acme/session-reviewer", "title": "Reviewer",
                "description": "Another one.", "version": "1.0.0", "eligible": true}),
        );
        list_page(size, twins, |rig| {
            click_key(&mut rig.rt, FORK);
            settle(&mut rig.rt, 3);
            write(&out, rig, "list-forks", size, looks);
        });
        sheet_page(size, with_own(), |rig, id| {
            on_workshop(rig, id);
            assert!(element(&rig.rt, NOTE).is_some());
            write(&out, rig, "list-elsewhere", size, looks);
        });
        let mut only = with_own();
        only["result"]["candidates"]
            .as_array_mut()
            .unwrap()
            .truncate(3);
        list_page(size, only, |rig| {
            assert!(element(&rig.rt, NONE).is_some());
            write(&out, rig, "list-none", size, looks);
        });
        list_page(size, with_own(), |rig| {
            click_key(&mut rig.rt, CREATE);
            rig.stash();
            press(&mut rig.rt, Key::Escape);
            rig.until("the read", |rig| rig.stashed() > 0);
            write(&out, rig, "list-reading", size, looks);
        });
        list_page(size, with_own(), |rig| {
            click_key(&mut rig.rt, CREATE);
            let script = rig.service().script.clone();
            script.always("session.personas", json!({"result": {}}));
            press(&mut rig.rt, Key::Escape);
            rig.until("Check again", |rig| element(&rig.rt, AGAIN).is_some());
            rig.settle();
            write(&out, rig, "list-unread", size, looks);
        });
        list_page(size, with_own(), |rig| {
            changed_meanwhile(rig);
            write(&out, rig, "list-changed", size, looks);
        });
        list_page(size, long_read(), |rig| {
            write(&out, rig, "list-long", size, looks);
        });
    }
}

/// Another window puts Reviewer in Code's place while the person is in the
/// persona editor; then back to the three.
fn changed_meanwhile(rig: &mut Rig) {
    click_key(&mut rig.rt, CREATE);
    let mut read = with_own();
    read["result"]["slots"][1] = json!({"persona": REVIEWER, "title": "Reviewer",
        "description": "", "version": "1.0.0", "state": "ready"});
    rig.service().script.always("session.personas", read);
    press(&mut rig.rt, Key::Escape);
    rig.until("the list again", |rig| {
        element(&rig.rt, &choose_key(RELEASE_EDITOR)).is_some()
    });
    rig.settle();
    click_key(&mut rig.rt, BACK);
    assert!(drawn_text(&rig.rt, &changed_words("Reviewer")));
}

/// At the three window sizes the list stands at its expected place and shows every
/// word whole. When what Release editor is for takes a second line, the list is
/// that much taller.
#[test]
fn the_list_stands_at_its_expected_places() {
    // The sheet's left edge at each width, the middle of the window's height it stands
    // about, and its height.
    let frames = [(223., 320.), (373., 400.), (597., 540.)];
    let (height, line) = (424.1, 17.);
    for (size, (left, middle)) in SIZES.into_iter().zip(frames) {
        list_page(size, with_own(), |rig| {
            let rect = |key: &str| rect_of(&rig.rt, key).unwrap_or_else(|| panic!("{key} drawn"));
            let stands = |key: &str, wanted: [f32; 4]| {
                let rect = rect(key);
                assert!(
                    rect.iter().zip(wanted).all(|(a, b)| (a - b).abs() <= 1.),
                    "{key} at {size:?}: {rect:?}, the frame has {wanted:?}"
                );
            };
            let lines = [REVIEWER, RELEASE_EDITOR]
                .map(|selector| (rect(&offer_about_key(selector))[3] / line).round());
            assert_eq!(lines[0], 2., "at {size:?}");
            assert!([1., 2.].contains(&lines[1]), "{lines:?} at {size:?}");
            let more = (lines[1] - 1.) * line;
            let height = height + more;
            let top = middle - height / 2.;
            stands(SURFACE, [left, top, 534., height]);
            let mut y = top + 94.4;
            for (selector, lines) in [REVIEWER, RELEASE_EDITOR].into_iter().zip(lines) {
                let high = 46.7 + lines * line;
                stands(&offer_key(selector), [left + 22., y, 490., high]);
                stands(
                    &offer_about_key(selector),
                    [left + 22., y + 34.7, 408.9, lines * line],
                );
                let button = y + (high - 27.) / 2.;
                stands(&choose_key(selector), [left + 444.9, button, 67.1, 28.]);
                y += high;
            }
            stands(FORK, [left + 22., y + 49.3, 490., 32.]);
            stands(CREATE, [left + 22., y + 81.3, 490., 32.]);
            stands(BACK, [left + 463.2, top + height - 42., 51.8, 28.]);
            for words in [
                "Replace Code and web",
                "Your session personas",
                "Reviewer",
                "Release editor",
                "Choose",
                "Make a session persona in Catalog",
                "Make a copy of a persona\u{2026}",
                "Create from scratch\u{2026}",
                "Back",
            ] {
                assert!(drawn_text(&rig.rt, words), "{words:?} not drawn");
            }
            assert!(cut(rig).is_empty(), "{size:?}: {:?}", cut(rig));
        });
    }
}

/// With more personas than fit, or long words in every name, the sheet keeps
/// to the window with its head and its Back in sight, and the names give way
/// beside Choose. Each persona can still be reached.
#[test]
fn many_personas_and_long_names_keep_the_sheets_edges_in_sight() {
    let mut read = long_read();
    let list = read["result"]["candidates"].as_array_mut().unwrap();
    for at in 0..60 {
        list.push(json!({"persona": format!("@example/session-more-{at}"),
            "title": format!("{SENTENCE} {at}"), "description": "One more.",
            "version": "1.0.0", "eligible": true}));
    }
    let last = choose_key("@example/session-more-59");
    for size in SIZES {
        list_page(size, read.clone(), |rig| {
            let sheet = rect_of(&rig.rt, SURFACE).expect("the sheet");
            assert!(sheet[1] >= 0. && sheet[1] + sheet[3] <= size.1 as f32);
            let within = |rig: &Rig, key: &str| {
                let [x, y, w, h] =
                    rect_of(&rig.rt, key).unwrap_or_else(|| panic!("{key} drawn at {size:?}"));
                assert!(
                    x >= sheet[0]
                        && x + w <= sheet[0] + sheet[2]
                        && y >= sheet[1]
                        && y + h <= sheet[1] + sheet[3],
                    "{key} at {size:?} leaves the sheet"
                );
            };
            within(rig, BACK);
            within(rig, crate::dialog::CLOSE_BUTTON);
            within(rig, &choose_key(REVIEWER));
            assert_eq!(rect_of(&rig.rt, &choose_key(REVIEWER)).unwrap()[3], 28.);
            // Only the personas near the visible part of the list are built.
            assert!(element(&rig.rt, &last).is_none(), "all of them are built");
            if size != SIZES[0] {
                return;
            }
            for _ in 0..80 {
                if focused(&rig.rt).as_deref() == Some(&last) {
                    break;
                }
                press(&mut rig.rt, Key::Tab);
            }
            assert_eq!(focused(&rig.rt).as_deref(), Some(&*last), "at {size:?}");
            within(rig, &last);
            within(rig, BACK);
        });
    }
}

/// A changed position's sentence takes the place of what the persona is for,
/// whole, and no other line of the sheet moves.
#[test]
fn a_changed_position_says_so_in_its_own_row() {
    list_page(SIZES[0], with_own(), |rig| {
        puts(rig, 0, REVIEWER);
        changed_meanwhile(rig);
        let said = element(&rig.rt, &about_key(1)).expect("the row's words");
        assert_eq!(said.text.as_deref(), Some(&*changed_words("Reviewer")));
        assert!(cut(rig).is_empty(), "{:?}", cut(rig));
        assert!(!drawn_text(&rig.rt, "Replaces Reviewer"));
    });
}
