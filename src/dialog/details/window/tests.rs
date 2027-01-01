//! The list of pages: how the keyboard and the pointer go through it, what
//! leaving a page does, and what the window shows once there is nothing left
//! to go to.

use alfonso_core::panes::details_dialog::window::{self as rules, Part};
use alfonso_core::panes::details_dialog::{Page, retired};
use alfonso_core::wire::Op;
use rune::{Key, Runtime};

use super::super::tests::{
    element, hold_retire, key, press, sent, show, text, turn_to, window, window_sized,
};
use super::super::{NAME, PERSONA, RENAME, RETIRE, SEARCH, opened};
use super::{BACK, list_key};
use crate::dialog::Dialog;
use crate::screen_tests::{rect_of, settle};
use crate::state::{App, FIRST};

const BOT: &str = "clio-alfonso in ada-example/bakery-orders";

#[track_caller]
fn part(rt: &Runtime<App>) -> Part {
    let opened = opened(&rt.state, FIRST).expect("the details are open");
    opened.window.part
}

fn focused(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, |e| e.focused && e.key.as_deref() == Some(key)).is_some()
}

fn at_rest(rt: &Runtime<App>) -> bool {
    matches!(opened(&rt.state, FIRST).unwrap().page, Page::Rows)
}

fn permission_control(rt: &Runtime<App>, id: &str, action: &str) -> Option<String> {
    element(rt, |e| {
        e.key.as_deref().is_some_and(|key| {
            key.starts_with("details-permission-") && key.contains(id) && key.ends_with(action)
        })
    })?
    .key
}

fn details_permissions_list(rt: &mut Runtime<App>, id: &str) -> serde_json::Value {
    let list = super::scenes::permission_sample(id);
    rt.update(|s, _| {
        if s.sample() {
            s.pin_sample_time(super::scenes::PERMISSION_SAMPLE_NOW);
        }
        super::scenes::permission_inventory(s, &list);
    });
    show(rt, id);
    key(rt, Key::Text("5".into()));
    assert_eq!(part(rt), Part::Permissions);
    list
}

#[test]
fn details_permissions_lists_only_the_fonso_and_counts_linked_rows() {
    let (mut rt, id, _) = window();
    let mut list = details_permissions_list(&mut rt, &id);
    let mut other = list["modules"][1]["grants"][0].clone();
    other["id"] = "foreign-mail".into();
    other["agent_id"] = "another-fonso".into();
    other["holder"]["agent_id"] = "another-fonso".into();
    other["subject_label"] = "Read someone else’s mail".into();
    list["modules"][1]["grants"]
        .as_array_mut()
        .unwrap()
        .push(other);
    rt.update(|s, _| super::scenes::permission_inventory(s, &list));
    settle(&mut rt, 3);
    let tab = list_key(Part::Permissions);
    assert!(
        element(&rt, |e| e.key.as_deref() == Some(&tab)
            && e.label.as_deref() == Some("Permissions, 6"))
        .is_some()
    );
    assert!(text(&rt, BOT));
    assert!(text(&rt, "Also allowed"));
    assert!(text(&rt, "Set labels on other people’s issues"));
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(BOT))
            .count(),
        1
    );
    let remove = permission_control(&rt, "add-comments", "-revoke").expect("the extra's Revoke");
    assert!(
        element(&rt, |e| e.key.as_deref() == Some(remove.as_str())
            && e.label.as_deref()
                == Some("Revoke: Set labels on other people’s issues"))
        .is_some()
    );
    assert!(!text(&rt, "Read someone else’s mail"));
}

#[test]
fn details_permissions_empty_and_failed_have_no_count() {
    use alfonso_core::panes::permissions::READING;
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    key(&mut rt, Key::Text("5".into()));
    assert!(text(&rt, READING));
    let name = rt.state.agent(&id).unwrap().name.clone();
    rt.update(|s, _| {
        s.data
            .apply_permission_inventory(Err("Couldn’t read permissions.".into()))
    });
    settle(&mut rt, 3);
    assert!(text(&rt, "Couldn’t read permissions."));
    assert!(rect_of(&rt, "details-permissions-retry").is_some());
    rt.update(|s, _| {
        super::scenes::permission_inventory(s, &serde_json::json!({"version":"empty","modules":[]}))
    });
    settle(&mut rt, 3);
    assert!(text(&rt, &format!("{name} has no permissions yet.")));
    let tab = list_key(Part::Permissions);
    assert!(
        element(&rt, |e| e.key.as_deref() == Some(tab.as_str())
            && e.label.as_deref() == Some("Permissions"))
        .is_some()
    );
    assert!(rect_of(&rt, "details-permissions-retry").is_none());
}

#[test]
fn details_permissions_retry_dims_in_place_until_the_list_answers() {
    use crate::test_support::waiting;
    use alfonso_core::wire::permissions::inventory;

    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    key(&mut rt, Key::Text("5".into()));
    let failure = "Couldn’t read permissions.";
    let retry = "details-permissions-retry";
    rt.update(|s, tx| {
        s.data.force_permission_read(false);
        let (ticket, _) = s.data.begin_permission_read(true).unwrap();
        s.data.permission_read_landed(ticket, Err(failure.into()));
        s.data.permission_calls = Some(Default::default());
        crate::ui::focus_when_shown(tx, retry);
    });
    settle(&mut rt, 3);
    let seen = waiting::observe(
        &mut rt,
        retry,
        |rt| {
            !rt.state
                .data
                .permission_calls
                .as_ref()
                .unwrap()
                .sent
                .is_empty()
        },
        |rt| {
            let note = element(rt, |e| e.text.as_deref() == Some(failure)).unwrap();
            assert_eq!(note.opacity, 0.55);
            key(rt, Key::Enter);
            assert_eq!(
                rt.state.data.permission_calls.as_ref().unwrap().sent.len(),
                1
            );
            rt.update(|s, _| {
                let ticket = s.data.permission_calls.as_mut().unwrap().take(0);
                s.data.permission_read_landed(
                    ticket,
                    inventory(&serde_json::json!({"version":"empty","modules":[]})),
                );
            });
        },
        |rt| rect_of(rt, retry).is_none() && !text(rt, failure),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(
        rt.state.data.permission_calls.as_ref().unwrap().sent.len(),
        1
    );
}

#[test]
fn details_permissions_revoke_checks_one_exact_linked_row() {
    use crate::panes::device_approvals::calls::{Calls, requests};
    use serde_json::json;
    for changed in [false, true] {
        let (mut rt, id, _) = window();
        rt.update(|s, _| {
            s.model.source = alfonso_core::model::Source::Live;
            s.computer_calls = Some(Calls::default());
        });
        let mut list = details_permissions_list(&mut rt, &id);
        let revoke = permission_control(&rt, "bot-orchard", "-revoke").expect("parent's Revoke");
        press(&mut rt, &revoke);
        assert!(rect_of(&rt, BACK).is_some());
        assert!(text(&rt, "This also ends:"));
        for action in [
            "Delete harmful comments from strangers",
            "Set labels on other people’s issues",
            "Start test runs and releases",
        ] {
            assert!(text(&rt, action), "the review must name {action}");
        }
        let confirm = element(&rt, |e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("permission-review-revoke-"))
        })
        .unwrap()
        .key
        .unwrap();
        assert!(
            requests(&rt)
                .iter()
                .all(|(op, _)| *op != Op::PermissionsRevoke)
        );
        if changed {
            list["version"] = json!("changed");
            list["modules"][0]["grants"][1]["scope_label"] = json!("In the Maple repository");
            rt.update(|s, _| super::scenes::permission_inventory(s, &list));
            settle(&mut rt, 3);
            assert!(rect_of(&rt, &confirm).is_none());
            assert!(text(&rt, alfonso_core::panes::permissions::INVALIDATED));
        } else {
            press(&mut rt, &confirm);
            assert!(rect_of(&rt, BACK).is_none());
        }
        let requests: Vec<_> = requests(&rt)
            .into_iter()
            .filter(|(op, _)| *op == Op::PermissionsRevoke)
            .collect();
        if changed {
            assert!(requests.is_empty());
        } else {
            assert_eq!(
                requests,
                [(
                    Op::PermissionsRevoke,
                    json!({"method":"permissions.revoke","params":{"module":"claustrum","id":"bot-orchard"}})
                )]
            );
        }
    }
}

#[test]
fn details_permissions_keyboard_back_preserves_the_reading_position() {
    let (mut rt, id, _) = window_sized((1280., 560.));
    details_permissions_list(&mut rt, &id);
    let revoke = permission_control(&rt, "bot-orchard", "-revoke").expect("parent's Revoke");
    key(&mut rt, Key::Right);
    for _ in 0..14 {
        if focused(&rt, &revoke) {
            break;
        }
        key(&mut rt, Key::Down);
    }
    assert!(focused(&rt, &revoke));
    let before = rect_of(&rt, &revoke).unwrap();
    key(&mut rt, Key::Enter);
    assert!(rect_of(&rt, BACK).is_some());
    key(&mut rt, Key::Escape);
    assert!(focused(&rt, &revoke));
    let after = rect_of(&rt, &revoke).unwrap();
    assert!(
        (before[1] - after[1]).abs() < 1.,
        "before: {before:?}, after: {after:?}"
    );
}

#[test]
fn details_permissions_reads_from_the_paired_fonsos_computer() {
    use alfonso_core::panes::permissions::elsewhere::Reach;
    let mut rt = crate::screen_tests::window_starting((1280., 860.), |s| {
        let (agent, holder) = super::super::scenes::remote::story(s, false).unwrap();
        let mut there = alfonso_core::wire::permissions::Permissions::default();
        there.apply_read(alfonso_core::wire::permissions::inventory(
            &super::scenes::permission_sample(&agent),
        ));
        crate::source::permission_reads::elsewhere::scene(
            s,
            vec![(
                holder.member,
                holder.fingerprint,
                Reach::Away,
                Some(1_000_000),
                there,
            )],
        );
        super::show(s, Part::Permissions, &mut rune::Tx::default());
    });
    settle(&mut rt, 3);
    assert!(text(&rt, BOT));
    assert!(
        element(&rt, |e| e
            .text
            .as_ref()
            .is_some_and(|text| text.contains("Studio isn’t connected")))
        .is_some()
    );
    let disabled =
        permission_control(&rt, "bot-orchard", "-revoke").expect("disabled button keeps its slot");
    assert!(!focused(&rt, &disabled));
}

#[test]
fn details_permissions_every_linked_revoke_keeps_its_original_wire_bytes() {
    use crate::panes::device_approvals::calls::{Calls, requests};
    for grant in ["bot-orchard", "open-issues", "add-comments", "start-runs"] {
        let (mut rt, id, _) = window();
        rt.update(|s, _| {
            s.model.source = alfonso_core::model::Source::Live;
            s.computer_calls = Some(Calls::default());
        });
        details_permissions_list(&mut rt, &id);
        let revoke = permission_control(&rt, grant, "-revoke").expect("the displayed Revoke");
        press(&mut rt, &revoke);
        assert!(
            requests(&rt)
                .iter()
                .all(|(op, _)| *op != Op::PermissionsRevoke)
        );
        let confirm = element(&rt, |e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("permission-review-revoke-"))
        })
        .expect("the current review")
        .key
        .unwrap();
        press(&mut rt, &confirm);
        let wire: Vec<_> = requests(&rt)
            .into_iter()
            .filter(|(op, _)| *op == Op::PermissionsRevoke)
            .map(|(_, json)| json.to_string())
            .collect();
        let before = format!(
            r#"{{"method":"permissions.revoke","params":{{"id":"{grant}","module":"claustrum"}}}}"#
        );
        assert_eq!(wire, [before]);
    }
}

#[test]
fn details_permissions_search_finds_an_extra_and_keeps_the_whole_card() {
    let (mut rt, id, _) = window();
    let mut list = details_permissions_list(&mut rt, &id);
    let read = list["modules"][1]["grants"][0].clone();
    let grants = list["modules"][1]["grants"].as_array_mut().unwrap();
    for at in 0..24 {
        let mut grant = read.clone();
        grant["id"] = format!("mail-{at}").into();
        grants.push(grant);
    }
    rt.update(|s, _| super::scenes::permission_inventory(s, &list));
    settle(&mut rt, 3);
    press(&mut rt, "details-permissions-search");
    rt.paste_content(rune::ClipboardContent::new("other people’s issues"));
    settle(&mut rt, 3);
    assert!(text(&rt, BOT));
    assert!(text(&rt, "Delete harmful comments from strangers"));
    assert!(text(&rt, "Set labels on other people’s issues"));
    assert!(text(&rt, "Start test runs and releases"));
    assert!(!text(&rt, "Read mail"));
}

#[test]
fn details_permissions_narrow_places_the_date_below_words_without_stacking_the_button() {
    let (_, scene) = super::scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "details-window-permissions-narrow")
        .unwrap();
    let mut rt = crate::screen_tests::window_starting((1280., 800.), scene);
    settle(&mut rt, 3);
    let part = |words| {
        element(&rt, |e| e.text.as_deref() == Some(words))
            .expect(words)
            .rect
    };
    let scope = part("Read, change, send, cancel and repeat test runs");
    let date = part("since 25 December");
    let revoke = permission_control(&rt, "bot-orchard", "-revoke").unwrap();
    let button = rect_of(&rt, &revoke).unwrap();
    assert!(date[1] > scope[1], "the date is underneath the scope");
    assert!(
        button[0] > date[0] && button[1] < date[1] + date[3],
        "the button stays at the right"
    );
    assert!(!text(&rt, "Until revoked"));
    assert!(!text(&rt, "Applied"));
}

#[test]
fn workers_divider_starts_at_the_row_text() {
    let (_, scene) = *super::scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "details-window-workers")
        .unwrap();
    let mut rt = crate::screen_tests::window_starting((1280., 800.), scene);
    settle(&mut rt, 3);
    let elements = rt.elements();
    let rows = elements
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("persona-config-worker-"))
        })
        .collect::<Vec<_>>();
    assert!(rows.len() >= 2);
    for pair in rows.windows(2) {
        let [before, after] = [pair[0], pair[1]];
        let divider = elements
            .iter()
            .find(|e| {
                e.parent == after.parent
                    && e.fill == rt.state.palette.rule
                    && (e.rect[3] - 1.).abs() < 0.1
                    && e.rect[1] > before.rect[1]
                    && e.rect[1] < after.rect[1]
            })
            .expect("a divider between workers");
        let title = elements
            .iter()
            .find(|e| !e.exiting && e.path.starts_with(&after.path) && e.text.is_some())
            .expect("worker title");
        assert!(
            (divider.rect[0] - title.rect[0]).abs() < 0.5,
            "divider at {:?}, title at {:?}",
            divider.rect,
            title.rect
        );
    }
}

#[test]
fn details_pages_follow_the_arrows_and_digits_in_the_list() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    let about = list_key(Part::About);
    assert!(focused(&rt, &about), "the window opens on About's place");
    key(&mut rt, Key::Down);
    assert_eq!(part(&rt), Part::Abilities);
    assert!(focused(&rt, &list_key(Part::Abilities)));
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Up);
    assert_eq!(part(&rt), Part::About, "the list ends at its top");
    key(&mut rt, Key::Text("5".into()));
    assert_eq!(part(&rt), Part::Permissions);
    key(&mut rt, Key::Down);
    assert_eq!(part(&rt), Part::Folders);
    key(&mut rt, Key::Text("1".into()));
    assert_eq!(part(&rt), Part::About);
}

#[test]
fn details_pages_are_entered_and_left_with_the_keyboard() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    for enter in [Key::Right, Key::Enter, Key::Tab] {
        key(&mut rt, enter.clone());
        assert!(
            !focused(&rt, &list_key(Part::About)),
            "{enter:?} goes into the page"
        );
        key(&mut rt, Key::Left);
        assert!(
            focused(&rt, &list_key(Part::About)),
            "Left goes back to the list after {enter:?}"
        );
    }
    key(&mut rt, Key::Escape);
    assert!(opened(&rt.state, FIRST).is_none(), "Escape closes at last");
}

/// Escape goes one step at a time: the page inside, then the window. The way
/// back beside its title does the same as the first step.
#[test]
fn details_page_inside_goes_back_to_the_page_it_came_from() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    for back in [None, Some(BACK)] {
        press(&mut rt, PERSONA);
        assert!(rect_of(&rt, SEARCH).is_some());
        assert_eq!(part(&rt), Part::About, "About stays marked");
        match back {
            Some(button) => press(&mut rt, button),
            None => key(&mut rt, Key::Escape),
        }
        assert!(at_rest(&rt) && rect_of(&rt, SEARCH).is_none());
    }
    press(&mut rt, PERSONA);
    turn_to(&mut rt, Part::Memory);
    assert!(
        at_rest(&rt),
        "another page at the left leaves the one inside"
    );
    assert_eq!(part(&rt), Part::Memory);
}

/// A typed name isn't thrown away by a press on another page: the question
/// stands over the window, and keeping it changes nothing.
#[test]
fn details_ask_before_typed_words_go_with_their_page() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    turn_to(&mut rt, Part::Memory);
    assert_eq!(part(&rt), Part::Memory, "an untouched name asks nothing");

    press(&mut rt, RENAME);
    key(&mut rt, Key::Text("Juniper".into()));
    let ask = |rt: &mut Runtime<App>| {
        turn_to(rt, Part::Memory);
        assert!(matches!(
            &*rt.state.windows.first().dialog,
            Some(Dialog::Confirm(_))
        ));
        assert!(text(rt, rules::LEAVE_TITLE));
    };
    ask(&mut rt);
    key(&mut rt, Key::Escape);
    assert_eq!(part(&rt), Part::About);
    assert_eq!(opened(&rt.state, FIRST).unwrap().edit.text, "Juniper");
    assert!(rect_of(&rt, NAME).is_some());

    ask(&mut rt);
    press(&mut rt, crate::dialog::CONFIRM);
    assert_eq!(part(&rt), Part::Memory);
    assert!(at_rest(&rt));
    assert!(sent(&calls, Op::AgentRename).is_empty());
}

#[test]
fn closing_details_counts_a_typed_name_or_purpose() {
    use super::super::PURPOSE_CHANGE;
    use super::closing::{DISCARD, KEEP, QUESTION};

    let (mut rt, id, calls) = window();
    for (open, title) in [
        (RENAME, rules::NAME_AND_AVATAR),
        (PURPOSE_CHANGE, alfonso_core::panes::hire::PURPOSE),
    ] {
        show(&mut rt, &id);
        press(&mut rt, open);
        key(&mut rt, Key::Text("Juniper".into()));
        press(&mut rt, crate::dialog::CLOSE_BUTTON);
        assert!(rect_of(&rt, QUESTION).is_some());
        let note = element(&rt, |e| e.key.as_deref() == Some("persona-config-note")).unwrap();
        assert_eq!(note.help.as_deref(), Some(title));
        press(&mut rt, KEEP);
        assert!(
            opened(&rt.state, FIRST)
                .unwrap()
                .edit
                .text
                .contains("Juniper")
        );
        press(&mut rt, crate::dialog::CLOSE_BUTTON);
        press(&mut rt, DISCARD);
        assert!(opened(&rt.state, FIRST).is_none());
    }
    assert!(sent(&calls, Op::AgentRename).is_empty());
    assert!(sent(&calls, Op::CoreAgentSetPurpose).is_empty());
}

/// Numbers nobody knows yet stand empty; the window never says zero for them.
#[test]
fn details_list_shows_no_number_before_its_read() {
    let (mut rt, id, _) = window();
    rt.update(|s, _| s.data.agent_dialogs.held_details_replies = Some(Vec::new()));
    show(&mut rt, &id);
    let label = |rt: &Runtime<App>, part| {
        element(rt, |e| e.key.as_deref() == Some(list_key(part).as_str()))
            .and_then(|e| e.label)
            .expect("the page's place")
    };
    assert_eq!(label(&rt, Part::Folders), "Folders");
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    settle(&mut rt, 10);
    assert!(label(&rt, Part::Folders).starts_with("Folders, "));
}

/// After a retirement only its result is left, with the way to close it.
#[test]
fn details_have_no_pages_once_the_fonso_is_retired() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    let name = rt.state.agent(&id).unwrap().name.clone();
    press(&mut rt, RETIRE);
    assert_eq!(part(&rt), Part::About);
    assert!(rect_of(&rt, BACK).is_some());
    hold_retire(&mut rt);
    assert_eq!(sent(&calls, Op::AgentDispose).len(), 1);
    assert!(text(&rt, &retired(&name)));
    for gone in [&list_key(Part::About), BACK, RETIRE] {
        assert!(rect_of(&rt, gone).is_none(), "{gone} has nothing to do");
    }
    press(&mut rt, crate::dialog::CLOSE_BUTTON);
    assert!(opened(&rt.state, FIRST).is_none());
}

/// In a narrow app window the column is only pictures, which the keyboard goes
/// through as it does through the words, and Archive… and Retire… end About.
#[test]
fn details_in_a_narrow_window_keep_every_page_for_the_keyboard() {
    let (mut rt, id, _) = window_sized((800., 900.));
    show(&mut rt, &id);
    let name = rt.state.agent(&id).unwrap().name.clone();
    let about = list_key(Part::About);
    let place = element(&rt, |e| e.key.as_deref() == Some(about.as_str())).unwrap();
    assert!(place.focused && place.rect[2] <= 60., "{:?}", place.rect);
    assert_eq!(place.help.as_deref(), Some("About"), "the name is its help");
    assert!(
        element(&rt, |e| e.help.as_deref() == Some(name.as_str())).is_some(),
        "and the Fonso's name that of its picture"
    );
    key(&mut rt, Key::Down);
    assert_eq!(part(&rt), Part::Abilities);
    key(&mut rt, Key::Text("3".into()));
    assert_eq!(part(&rt), Part::Skills);
    assert!(rect_of(&rt, RETIRE).is_none(), "they stand on About alone");
    key(&mut rt, Key::Text("1".into()));
    key(&mut rt, Key::Right);
    for _ in 0..20 {
        if focused(&rt, RETIRE) {
            break;
        }
        key(&mut rt, Key::Down);
    }
    assert!(focused(&rt, RETIRE), "the last thing on About");
    key(&mut rt, Key::Enter);
    assert!(matches!(
        opened(&rt.state, FIRST).unwrap().page,
        Page::Retire(_)
    ));

    let (mut rt, id, _) = window_sized((860., 900.));
    show(&mut rt, &id);
    assert!(
        rect_of(&rt, &about).unwrap()[2] > 200.,
        "from 860 on, words"
    );
}
