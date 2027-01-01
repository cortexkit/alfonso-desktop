use alfonso_core::{model::Source, wire::computers::Candidates};
use rune::Runtime;

use super::*;
use crate::screen_tests::{
    click, labelled, offered, offers, recessed, rect_of, settle, top_of, window_of,
};

mod account;
mod account_only;
mod commands;
mod deletion;
mod hub;
mod hub_move;
mod identity;
mod introductions;
mod local_network;
mod main_computer;
mod online;
mod paired_programs;
mod pairing;
mod renaming;
mod writes;

fn pane_id(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .unwrap()
        .0
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn pick_label(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|item| {
            item.item_selected
                && !item.exiting
                && item.key.as_deref().is_some_and(|key| {
                    key.starts_with("computers-")
                        && (key.contains("-computer-") || key.contains("-device-"))
                })
        })
        .and_then(|item| item.label)
        .map(|label| {
            label
                .split_once(", ")
                .map_or(label.as_str(), |(name, _)| name)
                .to_owned()
        })
}

#[test]
fn computer_disclosures_are_independent_of_the_cursor_and_removed_filter() {
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| crate::live_computers_scene(s));
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 3);

    assert_eq!(
        pick_label(&rt).as_deref(),
        Some("This Mac"),
        "the cursor starts on the local computer"
    );
    let shown = |words| top_of(&rt, words).unwrap_or_else(|| panic!("missing {words}"));
    assert!(recessed(&rt, pane));
    assert!(shown("This Mac") < shown("Office Mac"));
    assert!(shown("Build box") < shown("Studio PC"));
    assert!(shown("REMOVED · 2") < shown("PHONES AND APPS · 2"));
    assert!(top_of(&rt, "Old laptop").is_none());
    assert!(top_of(&rt, "Pairing id").is_none(), "all rows start closed");

    for (key, expected) in [
        (Key::Down, "Office Mac"),
        (Key::Down, "Build box"),
        (Key::Text("j".into()), "Studio PC"),
        (Key::Up, "Build box"),
        (Key::Text("k".into()), "Office Mac"),
        (Key::End, "phone"),
        (Key::Home, "This Mac"),
    ] {
        press(&mut rt, key);
        assert_eq!(pick_label(&rt).as_deref(), Some(expected));
    }
    press(&mut rt, Key::Text("e".into()));
    for _ in 0..4 {
        press(&mut rt, Key::Down);
    }
    assert_eq!(pick_label(&rt).as_deref(), Some("Old laptop"));
    press(&mut rt, Key::Enter);
    assert!(top_of(&rt, "Pairing id").is_some());
    press(&mut rt, Key::Text("e".into()));
    assert!(
        pick_label(&rt).is_none(),
        "folding does not move an explicit pick"
    );
    assert!(
        top_of(&rt, "Pairing id").is_none(),
        "hiding a removed row closes it"
    );
    press(&mut rt, Key::Text("e".into()));
    assert!(
        top_of(&rt, "Pairing id").is_none(),
        "showing it again does not reopen it"
    );
    press(&mut rt, Key::Text("e".into()));
    press(&mut rt, Key::Down);
    assert_eq!(pick_label(&rt).as_deref(), Some("This Mac"));
}

#[test]
fn opening_a_second_computer_row_closes_the_first() {
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| crate::live_computers_scene(s));
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 3);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    let open = rt
        .state
        .windows
        .first()
        .panes
        .computers
        .open(pane)
        .unwrap()
        .to_owned();
    assert_ne!(open, rules::LOCAL_ROW);
    let button = format!("computers-{pane}-unpair-{open}");
    assert!(rect_of(&rt, &button).is_some());
    press(&mut rt, Key::Up);
    assert!(
        rect_of(&rt, &button).is_some(),
        "moving the cursor does not close the open row"
    );
    press(&mut rt, Key::Right);
    assert!(rect_of(&rt, &button).is_none());
    assert_eq!(
        rt.state.windows.first().panes.computers.open(pane),
        Some(rules::LOCAL_ROW)
    );
    assert!(rt.elements().iter().any(|item| item.label.as_deref()
        == Some("This Mac, This computer")
        && item.role == "button"
        && item.expanded == Some(true)));
    press(&mut rt, Key::Enter);
    assert!(top_of(&rt, "Pairing id").is_none());
}

#[test]
fn long_computer_lists_build_only_rows_near_the_viewport() {
    use alfonso_core::wire::computers::Candidate;

    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Computers);
        s.data.computers.apply_read(Ok((
            Candidates {
                registry: "synced".into(),
                automatic_shares: None,
                devices: (0..250)
                    .map(|n| Candidate {
                        fingerprint: format!("{n:032x}"),
                        name: format!("Computer {n}"),
                        platform: "linux".into(),
                        state: "available".into(),
                        online: None,
                        last_seen_ms: None,
                    })
                    .collect(),
            },
            vec![],
        )));
    });
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 3);
    let mounted = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .filter(|el| {
                el.role == "button"
                    && el
                        .label
                        .as_deref()
                        .is_some_and(|label| label.starts_with("Computer "))
                    && !el.exiting
            })
            .count()
    };
    assert!(mounted(&rt) < 60, "the closed rows were mounted off screen");
    assert!(top_of(&rt, "Computer 249").is_none());
    press(&mut rt, Key::End);
    settle(&mut rt, 3);
    assert_eq!(pick_label(&rt).as_deref(), Some("Computer 249"));
    assert!(mounted(&rt) < 60);
}

#[test]
fn long_computer_names_leave_room_for_their_connection_status() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| preview(s, Preview::Long));
    settle(&mut rt, 3);
    assert!(
        rt.elements().iter().any(|item| {
            item.text.as_deref() == Some("macOS · Paired") && !item.text_cut && item.rect[2] >= 100.
        }),
        "the long computer name hid its connection status"
    );
}

#[test]
fn the_computers_account_area_does_not_hide_unread_failed_and_empty_notices() {
    let mut rt = window_of((520., 900.));
    rt.update(|s, _| crate::pane_alone(s, Component::Computers));
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    let check = |rt: &Runtime<App>, words| {
        assert!(recessed(rt, pane));
        assert!(
            top_of(rt, words).unwrap()
                < top_of(rt, "This app shows only the Fonsos on this computer.").unwrap()
        );
        assert!(top_of(rt, "THIS COMPUTER").is_none());
    };
    check(&rt, "Reading…");
    assert!(top_of(&rt, "No other computer is connected yet.").is_none());
    rt.update(|s, _| s.model.source = Source::Live);
    settle(&mut rt, 2);
    check(&rt, "Reading…");
    rt.update(|s, _| {
        s.data
            .apply_computer_candidates(alfonso_core::wire::SnapshotEvent::Read(Err(
                "The computers can’t be reached.".into(),
            )));
    });
    settle(&mut rt, 2);
    check(&rt, "The computers can’t be reached.");
    rt.update(|s, _| {
        s.data
            .apply_computer_candidates(alfonso_core::wire::SnapshotEvent::Read(Ok((
                Candidates {
                    registry: "synced".into(),
                    automatic_shares: None,
                    devices: vec![],
                },
                vec![],
            ))));
    });
    settle(&mut rt, 2);
    check(&rt, "No other computer is connected yet.");
}

/// Keys that pair, or answer a pairing, do nothing while no row is open;
/// the row of a computer the account lists as available offers pairing
/// once it is opened (each step of it is tested in `tests/pairing.rs`).
#[test]
fn the_unpaired_computer_row_offers_pairing_only_once_opened() {
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.computer_call = Some(Box::new(|op, _, _| {
            panic!("the account area called {op:?}")
        }));
    });
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    assert!(top_of(&rt, "THIS DESKTOP").is_none());
    // Nothing speaks of an account before its state has been read.
    let title = "This app can’t open the chats on your other computers yet.";
    assert!(top_of(&rt, title).is_none());
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    for key in ["p", "o", "m", "n", "c"] {
        press(&mut rt, Key::Text(key.into()));
    }
    assert!(rt.state.panes.computers.adding.is_none());
    assert!(rt.state.data.computer_pairing.session.is_none());
    assert!(top_of(&rt, title).is_none());
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(top_of(&rt, "Build box isn\u{2019}t paired with This Mac.").is_some());
    assert!(labelled(&rt, "Pair with Build box").is_some());
    assert_eq!(pick_label(&rt).as_deref(), Some("Build box"));
}

/// A paired computer puts Copy in its menu instead of showing the id. Both
/// rows still copy the bare id, without the spaces used for reading it.
#[test]
fn computers_copy_the_bare_pairing_id_from_the_menu_or_key() {
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| crate::live_computers_scene(s));
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 3);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let here = rt.state.data.computers.inventory.as_ref().unwrap();
    let here = here.fingerprint.clone().unwrap();
    let list = rt
        .state
        .data
        .computers
        .read
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap();
    let office = list
        .devices
        .iter()
        .find(|computer| computer.name == "Office Mac")
        .unwrap()
        .fingerprint
        .clone();
    for (row, downs, id) in [
        (rules::LOCAL_ROW.to_owned(), 0, here),
        (office.clone(), 1, office),
    ] {
        assert_eq!(id.len(), 32, "{id}");
        for _ in 0..downs {
            press(&mut rt, Key::Down);
        }
        press(&mut rt, Key::Enter);
        let shown = id
            .as_bytes()
            .chunks(4)
            .map(|group| std::str::from_utf8(group).unwrap())
            .collect::<Vec<_>>()
            .join(" ");
        let copies = clipboard.revision();
        let at = if row == rules::LOCAL_ROW {
            let [x, y, w, h] = rt
                .elements()
                .into_iter()
                .find(|node| node.text.as_deref() == Some(shown.as_str()) && !node.exiting)
                .expect("the local pairing id")
                .rect;
            let y = y + h / 2.;
            rt.pointer_move(x + 0.5, y);
            rt.pointer_down(x + 0.5, y);
            rt.frame(0.);
            rt.pointer_move(x + w - 0.5, y);
            rt.frame(0.);
            rt.pointer_up(x + w - 0.5, y);
            settle(&mut rt, 2);
            assert_eq!(rt.selected_text().as_deref(), Some(shown.as_str()));
            rect_of(&rt, &list::copy_key(pane, &row)).expect("Copy beside the local id")
        } else {
            assert!(top_of(&rt, &shown).is_none());
            assert!(rect_of(&rt, &list::copy_key(pane, &row)).is_none());
            let [x, y, w, h] = rect_of(&rt, &format!("computers-{pane}-computer-{row}")).unwrap();
            let (x, y) = (x + w / 2., y + h / 2.);
            rt.button_down(x, y, rune::PointerButton::Secondary);
            rt.button_up(x, y, rune::PointerButton::Secondary);
            settle(&mut rt, 2);
            labelled(&rt, "Copy pairing id").expect("Copy in the paired row's menu")
        };
        click(&mut rt, at);
        assert_eq!(clipboard.revision(), copies + 1);
        assert_eq!(clipboard.content().unwrap().text(), id, "{row}");

        rt.update(|_, tx| tx.focus(pane_key(pane), false));
        settle(&mut rt, 1);
        assert!(
            top_of(&rt, "Copy pairing id").is_some(),
            "{row}: the status bar doesn't name the copy key"
        );
        press(&mut rt, Key::Text(rules::COPY_ID_KEY.into()));
        assert_eq!(clipboard.revision(), copies + 2, "{row}: y didn't copy");
        assert_eq!(clipboard.content().unwrap().text(), id, "{row}");
    }
    // With no row open there is no id to copy, and the key does nothing.
    press(&mut rt, Key::Enter);
    assert!(top_of(&rt, "Pairing id").is_none());
    assert!(top_of(&rt, "Copy pairing id").is_none());
    let copies = clipboard.revision();
    press(&mut rt, Key::Text(rules::COPY_ID_KEY.into()));
    assert_eq!(clipboard.revision(), copies);
}

/// Opening a row of the place, by key or by press, while everything fits,
/// moves nothing: the place's caption keeps its inset from the pane's top
/// and is never cut by a scroll of the body under it.
#[test]
fn opening_a_row_that_fits_keeps_the_caption_whole_at_its_inset() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| crate::live_computers_scene(s));
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 3);
    let caption = |rt: &Runtime<App>| {
        let node = rt
            .elements()
            .into_iter()
            .find(|node| node.text.as_deref() == Some("COMPUTERS") && !node.exiting)
            .expect("the place's caption");
        let sheet = rect_of(rt, &pane_key(pane)).expect("the pane's sheet");
        (node.rect[1] - sheet[1], node.visible == node.rect)
    };
    let moved = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter(|node| node.scrolled != [0., 0.] && !node.exiting)
            .map(|node| format!("{:?} {:?}", node.key.unwrap_or(node.path), node.scrolled))
            .take(5)
            .collect::<Vec<_>>()
    };
    let at_rest = caption(&rt);
    assert!(at_rest.1, "the caption is cut at rest");
    assert!(
        moved(&rt).is_empty(),
        "the place is scrolled at rest: {:?}",
        moved(&rt)
    );
    let row = |rt: &Runtime<App>| {
        rect_of(
            rt,
            &format!("computers-{pane}-computer-{}", rules::LOCAL_ROW),
        )
        .unwrap()
    };

    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert!(
        top_of(&rt, "Pairing id").is_some(),
        "Return didn't open the row"
    );
    assert_eq!(caption(&rt), at_rest, "opening by key: {:?}", moved(&rt));
    assert!(
        moved(&rt).is_empty(),
        "opening by key scrolled: {:?}",
        moved(&rt)
    );

    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Pairing id").is_none());
    let at = row(&rt);
    click(&mut rt, at);
    settle(&mut rt, 3);
    assert!(
        top_of(&rt, "Pairing id").is_some(),
        "a press didn't open the row"
    );
    assert_eq!(caption(&rt), at_rest, "opening by press: {:?}", moved(&rt));
    assert!(
        moved(&rt).is_empty(),
        "opening by press scrolled: {:?}",
        moved(&rt)
    );
}
