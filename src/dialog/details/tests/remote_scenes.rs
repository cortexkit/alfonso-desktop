//! Details for an Alfonso on a paired computer. Check what each control
//! offers and that the sample connection can never send a change. Folder
//! paths are chosen on the other computer, never typed on this one.

use alfonso_core::panes::details_dialog::remote_actions::{Action, Offer};
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::wire::Op;
use rune::accesskit::Role;

use super::super::scenes::remote::{self as scenes, Protection};
use super::{App, Runtime, text};
use crate::screen_tests::{settle, window_of};

/// The narrowest supported window and a wider desktop.
const SIZES: [(f32, f32); 2] = [(980., 640.), (1440., 900.)];
const WORK: &str = include_str!("../../../../fixtures/agent-open-work-v1/all-kinds.json");
const CLEAR: &str = include_str!("../../../../fixtures/agent-open-work-v1/empty.json");

/// The window at `size` showing the picture `set` sets, once at rest.
fn drawn(size: (f32, f32), set: impl Fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| set(s));
    settle(&mut rt, 8);
    rt
}

/// The window at `size` showing the scene `name`, once at rest.
fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    drawn(size, show)
}

/// Every button drawn, by what it says to assistive technology, with
/// whether it can act.
fn buttons(rt: &Runtime<App>) -> Vec<(String, bool)> {
    rt.accessibility_tree()
        .nodes
        .into_iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .filter_map(|(_, node)| Some((node.label()?.to_owned(), !node.is_disabled())))
        .collect()
}

/// The button spoken as `label`: whether it can act; none when it isn't
/// drawn.
fn button(rt: &Runtime<App>, label: &str) -> Option<bool> {
    buttons(rt)
        .into_iter()
        .find(|(spoken, _)| spoken == label)
        .map(|(_, enabled)| enabled)
}

/// What archiving does, which Archive… says as its help.
fn archive_offer(rt: &Runtime<App>) -> Option<String> {
    let archive = super::element(rt, |e| e.key.as_deref() == Some(super::archive::ROW))?;
    archive.help
}

/// Shows the folders of the open details.
fn folders(rt: &mut Runtime<App>) {
    super::turn_to(rt, super::Part::Folders);
}

/// Checks that each button in `expected` is drawn as able to act or not,
/// or isn't drawn, as given.
fn expect_buttons(rt: &Runtime<App>, what: &str, expected: &[(&str, Option<bool>)]) {
    for (label, state) in expected {
        assert_eq!(
            button(rt, label),
            *state,
            "{what}: {label:?}; buttons drawn: {:?}",
            buttons(rt)
        );
    }
}

/// No text field or Add button accepts a typed path on Studio.
fn no_path_field(rt: &Runtime<App>, what: &str) {
    for words in [
        "Folder path on Studio",
        "Atlas will use this folder on Studio.",
        "Use the full path on Studio, starting at the drive or root folder.",
    ] {
        assert!(!text(rt, words), "{what}: {words:?} is drawn");
    }
    assert_eq!(
        button(rt, "Add"),
        None,
        "{what}: the path field's Add is drawn"
    );
}

#[test]
fn the_paired_scenes_are_registered_and_the_path_field_scenes_are_not() {
    let names: Vec<&str> = crate::scene_table::picture_scenes()
        .iter()
        .map(|(name, _)| *name)
        .collect();
    for name in [
        "remote-actions",
        "remote-key",
        "remote-move",
        "remote-archive",
        "remote-password",
        "remote-retire",
        "remote-retire-instead",
    ] {
        assert_eq!(
            names.iter().filter(|held| **held == name).count(),
            1,
            "{name}"
        );
    }
    for name in ["remote-add", "remote-bad"] {
        assert!(!names.contains(&name), "{name} is still a scene");
    }
}

/// With no change in progress and approvals ready, Add folder… opens
/// Studio's picker. The `remote-key` scene and the picker window tests
/// cover when the button must stay disabled.
#[test]
fn at_rest_every_change_can_act_and_the_start_cant_be_removed() {
    for size in SIZES {
        let mut rt = scene("remote-actions", size);
        let what = format!("remote-actions at {size:?}");
        assert!(
            super::element(&rt, |e| e.key.as_deref() == Some("details-elsewhere-note")).is_none(),
            "{what}: redundant ready banner"
        );
        assert!(
            super::element(&rt, |e| e.text.as_deref().is_some_and(|t| t == "on Studio")).is_some(),
            "{what}: the column must name the holder"
        );
        assert_eq!(
            archive_offer(&rt).as_deref(),
            Some("It stops and is saved to a file on Studio. You can bring it back."),
            "{what}"
        );
        expect_buttons(
            &rt,
            &what,
            &[
                ("Set up approvals…", None),
                ("Move…", Some(true)),
                ("Archive Alba", Some(true)),
                ("Retire Alba", Some(true)),
            ],
        );
        folders(&mut rt);
        expect_buttons(
            &rt,
            &what,
            &[
                ("Remove /home/ada/Atlas", None),
                ("Remove /home/ada/Atlas-notes", Some(true)),
                ("Add folder…", Some(true)),
            ],
        );
        no_path_field(&rt, &what);
    }
}

#[test]
fn the_archive_row_names_the_holder_only_for_an_alfonso_on_a_paired_computer() {
    let rt = scene("details-rest", SIZES[0]);
    assert_eq!(
        archive_offer(&rt).as_deref(),
        Some("It stops and is saved to one file. You can bring it back.")
    );
    let rt = scene("remote-key", SIZES[0]);
    assert_eq!(
        archive_offer(&rt).as_deref(),
        Some("It stops and is saved to a file on Studio. You can bring it back.")
    );
}

#[test]
fn before_approvals_are_set_up_only_retire_and_the_setup_can_act() {
    for size in SIZES {
        let mut rt = scene("remote-key", size);
        let what = format!("remote-key at {size:?}");
        assert!(
            text(
                &rt,
                "Set up approvals for Studio to move or archive Alba or change its folders."
            ),
            "{what}"
        );
        expect_buttons(
            &rt,
            &what,
            &[
                ("Set up approvals…", Some(true)),
                ("Move…", Some(false)),
                ("Archive Alba", Some(false)),
                ("Retire Alba", Some(true)),
            ],
        );
        folders(&mut rt);
        expect_buttons(
            &rt,
            &what,
            &[
                ("Remove /home/ada/Atlas-notes", Some(false)),
                ("Add folder…", Some(false)),
            ],
        );
        no_path_field(&rt, &what);
    }
}

#[test]
fn the_move_offers_studios_other_computers_and_names_both() {
    for size in SIZES {
        let rt = scene("remote-move", size);
        let what = format!("remote-move at {size:?}");
        for words in [
            "Office",
            "Laptop",
            "Can’t read its memory yet",
            "Move Alba from Studio to Office. This computer asks you to verify it\u{2019}s you.",
        ] {
            assert!(text(&rt, words), "{what}: {words:?}");
        }
        let tiles: Vec<String> = super::super::opened(&rt.state, crate::state::FIRST)
            .map(|opened| super::super::computer::tiles(&rt.state, opened))
            .unwrap_or_default()
            .into_iter()
            .map(|tile| tile.name)
            .collect();
        assert_eq!(tiles, ["Office", "Laptop"], "{what}: Studio is left out");
        expect_buttons(
            &rt,
            &what,
            &[("Cancel", Some(true)), ("Move to Office", Some(true))],
        );
    }
}

#[test]
fn the_archive_confirms_with_account_keys_and_a_password_holder_keeps_it_off() {
    for size in SIZES {
        let rt = scene("remote-archive", size);
        let what = format!("remote-archive at {size:?}");
        for words in [
            "Its chat is open. Archiving closes it and saves its conversation.",
            "The file will be saved on Studio, protected with your account’s backup keys. This computer asks you to verify it\u{2019}s you.",
        ] {
            assert!(text(&rt, words), "{what}: {words:?}");
        }
        expect_buttons(
            &rt,
            &what,
            &[("Cancel", Some(true)), ("Archive Alba", Some(true))],
        );
        let rt = scene("remote-password", size);
        let what = format!("remote-password at {size:?}");
        assert!(
            text(
                &rt,
                "Studio needs a password to protect this file. Open Alfonso on Studio to archive Alba there."
            ),
            "{what}"
        );
        expect_buttons(
            &rt,
            &what,
            &[("Cancel", Some(true)), ("Archive Alba", Some(false))],
        );
        let password = rt.accessibility_tree().nodes.into_iter().any(|(_, node)| {
            matches!(node.role(), Role::PasswordInput) || node.label() == Some("Password")
        });
        assert!(!password, "{what}: a password can be typed");
    }
}

#[test]
fn retire_counts_studios_open_work_and_offers_archive_instead_only_when_studio_could_archive() {
    for size in SIZES {
        let rt = scene("remote-retire", size);
        let what = format!("remote-retire at {size:?}");
        for words in [
            "This computer asks you to verify it\u{2019}s you. Alba’s chat and work will stop on Studio.",
            "7 pieces of delegated work are open",
            "3 asks wait on you",
            "1 chat is open",
            "Its messages, summaries and notes are deleted on Studio. The project memories and smart notes it wrote stay with the project.",
        ] {
            assert!(text(&rt, words), "{what}: {words:?}");
        }
        expect_buttons(
            &rt,
            &what,
            &[
                ("Archive instead", None),
                ("Cancel", Some(true)),
                ("Hold to retire Alba", Some(true)),
            ],
        );
        // The positive control: with nothing open on Studio, archiving there
        // is possible.
        let rt = scene("remote-retire-instead", size);
        expect_buttons(
            &rt,
            &format!("remote-retire-instead at {size:?}"),
            &[("Archive instead", Some(true))],
        );
    }
    // And with nothing open, but a password on Studio, no approvals, or a
    // preview that never answered, it isn't offered.
    for (what, work, protection, approvals) in [
        ("a password", Some(CLEAR), Protection::Password, true),
        ("no approvals", Some(CLEAR), Protection::AccountKeys, false),
        ("no preview", None, Protection::AccountKeys, true),
        ("open work", Some(WORK), Protection::AccountKeys, true),
    ] {
        let rt = drawn(SIZES[1], |s| {
            scenes::retiring(s, work, protection, approvals);
        });
        expect_buttons(&rt, what, &[("Archive instead", None)]);
    }
}

/// Studio's link in the pictures offers every operation but refuses the
/// check every change makes just before it is sent, so a press that got
/// past everything else would still send nothing.
#[test]
fn the_pictures_holder_link_refuses_every_change_before_it_is_sent() {
    for name in [
        "remote-actions",
        "remote-move",
        "remote-archive",
        "remote-retire",
    ] {
        let rt = scene(name, SIZES[0]);
        let s = &rt.state;
        let agent = super::super::opened(s, crate::state::FIRST)
            .map(|opened| opened.agent().to_owned())
            .expect("the details are open");
        let ShownSource::Paired(holder) = s.data.shown_source(&agent) else {
            panic!("{name}: Alba isn't shown from Studio");
        };
        let link = s
            .data
            .computer_bindings
            .get(&holder.fingerprint)
            .expect("Studio's link");
        let catalog = s
            .data
            .details_actions
            .offers
            .catalog(&holder.fingerprint, link)
            .expect("Studio's offers");
        assert_eq!(catalog.offer(link, Op::AgentMove), Offer::Shared, "{name}");
        for action in [
            Action::ConfirmMove,
            Action::Stop,
            Action::ConfirmArchive,
            Action::Cancel,
            Action::Remove,
            Action::RetireHold,
        ] {
            assert!(
                catalog.recheck(link, action).is_err(),
                "{name}: {action:?} passes the last check"
            );
        }
    }
}
