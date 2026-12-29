//! What a computer is called reads the same on every page that names it: two
//! computers of one name each carry their id, a rename shows with the next
//! draw, and a row too narrow for the name still shows the id.

use alfonso_core::computer_labels::parts;
use alfonso_core::model::{Moving, Place};
use alfonso_core::panes::quick_sessions::OwnerKey;
use alfonso_core::panes::words::LinkOrigin;

use super::{settle, window_of};
use crate::source::quick_sessions::forms;
use crate::test_support::names::{HERE, ROOMY, follows, name_all, said, says, scene};

/// The label of `id` while this computer has the same name.
fn expected(name: &str, id: &str) -> String {
    format!("{name} \u{b7} {}", id.get(..8).unwrap_or(id))
}

#[test]
fn the_computers_page_tells_two_of_one_name_apart_and_shows_a_rename() {
    follows("computers-pair-online-list", |s| {
        let list = s.data.computers.read.as_ref().unwrap().as_ref().unwrap();
        let there = list.devices.iter().filter(|d| d.state != "unavailable");
        there.map(|d| d.fingerprint.clone()).collect()
    });
}

#[test]
fn the_rails_sessions_tell_two_of_one_name_apart_and_show_a_rename() {
    follows("rail-sessions-untitled", |_| vec!["2".repeat(32)]);
}

#[test]
fn new_fonsos_choice_of_a_computer_tells_two_of_one_name_apart_and_shows_a_rename() {
    follows("hire-computer-choice-menu", |s| {
        let paired = s.data.links.paired_entries();
        paired.iter().map(|p| p.fingerprint.to_owned()).collect()
    });
}

/// The form keeps what it read of its computer, but not the name.
#[test]
fn new_fonsos_open_form_follows_a_rename_of_its_computer() {
    const FIELD: &str = "Computer, ";
    let mut rt = scene("hire-computer-namesakes", ROOMY);
    let paired = rt.state.data.links.paired_entries();
    let ids: Vec<String> = paired.iter().map(|p| p.fingerprint.to_owned()).collect();
    for name in ["MacBook Pro", "Attic"] {
        rt.update(|s, _| name_all(s, &ids, name));
        settle(&mut rt, 2);
        let label = expected(name, &ids[0]);
        let field = format!("{FIELD}{label}");
        assert!(
            said(&rt).iter().any(|said| said.starts_with(&field)),
            "{field}: {:#?}",
            said(&rt)
        );
        assert!(says(&rt, &format!("works on {label}")));
    }
}

#[test]
fn an_approval_cards_line_tells_two_of_one_name_apart_and_shows_a_rename() {
    follows("approvals-list-paired", |s| {
        s.data.approvals.computers().map(str::to_owned).collect()
    });
}

#[test]
fn permissions_tell_two_of_one_name_apart_and_show_a_rename() {
    follows("permission-results-detail", |s| {
        let inventory = s.data.permissions.inventory.as_ref().expect("a list");
        let shared = inventory.grants.iter().filter_map(|g| g.shared.as_ref());
        shared
            .flat_map(|shared| &shared.computers)
            .filter(|computer| !computer.this_computer)
            .map(|computer| computer.machine_id.clone())
            .collect()
    });
}

/// The places that name a computer by what another module sent, all from one
/// state: what they say is what the Computers page says.
#[test]
fn an_archive_a_move_and_a_session_say_what_the_computers_page_says() {
    let studio = "9f72ea0cf49536e3c66c787f705186df".to_owned();
    let mut rt = window_of(ROOMY);
    rt.update(|s, _| name_all(s, std::slice::from_ref(&studio), "Studio"));
    let place = Place {
        agent_id: "ada".into(),
        status: "archived".into(),
        holder_name: Some("An old name".into()),
        holder_box: Some(studio.clone()),
        archive_id: Some("file".into()),
        archived_on: Some(studio.clone()),
        archived_on_name: Some("An old name".into()),
        stale: false,
        moving: Some(Moving {
            side: "source".into(),
            peer: Some(studio.clone()),
            peer_name: Some("An old name".into()),
        }),
    };
    for (name, label) in [
        ("Studio", expected("Studio", &studio)),
        ("Attic", expected("Attic", &studio)),
    ] {
        rt.update(|s, _| name_all(s, std::slice::from_ref(&studio), name));
        let s = &rt.state;
        let named = place.named(&s.data.machines());
        let owner = OwnerKey::new(&studio);
        assert_eq!(s.data.computer_label(&studio), Some(label.as_str()));
        assert_eq!(s.data.approval_computer_name(&studio), label);
        assert_eq!(s.lasting_computer(&studio), Some(label.clone()));
        assert_eq!(s.lasting_computer(HERE), Some(expected(name, HERE)));
        let words = s.data.words_elsewhere(&LinkOrigin {
            computer: Some(studio.clone()),
            ..LinkOrigin::default()
        });
        assert_eq!(words.expect("another computer").name, Some(label.clone()));
        assert_eq!(forms::owner_called(s, &owner, "An old name"), label);
        assert_eq!(named.archived_on_name.as_deref(), Some(label.as_str()));
        assert_eq!(named.holder_name.as_deref(), Some(label.as_str()));
        assert_eq!(
            named.moving.and_then(|moving| moving.peer_name),
            Some(label)
        );
        assert_eq!(s.data.this_label(), Some(expected(name, HERE).as_str()));
    }
    // A computer nobody here is paired with keeps the name its module sent.
    let owner = OwnerKey::new("cccccccc000000000000000000000001");
    assert_eq!(forms::owner_called(&rt.state, &owner, "Shed"), "Shed");
}

/// In a row too narrow for the whole label, the id is drawn whole and the
/// name before it is cut.
#[test]
fn a_long_name_in_a_narrow_row_keeps_its_id_in_sight() {
    for (name, size, within) in [
        ("computers-namesakes-narrow", (980., 640.), ""),
        (
            "hire-computer-namesakes-long",
            (980., 640.),
            crate::dialog::SURFACE,
        ),
    ] {
        let rt = scene(name, size);
        let names = rt.state.data.computers.names();
        let elements = rt.elements();
        let mut seen = 0;
        for (_, label) in names.iter() {
            let (long, id, _) = parts(label);
            if id.is_empty() || long.len() < 40 {
                continue;
            }
            for e in &elements {
                let text = e.text.as_deref().unwrap_or_default();
                if e.exiting
                    || !e.path.contains(within)
                    || text.replace(['\u{2066}', '\u{2069}'], "") != id
                {
                    continue;
                }
                let [x, y, w, h] = e.rect;
                assert!(
                    w > 0. && h > 0. && x >= 0. && x + w <= size.0,
                    "{name}: {id}"
                );
                let before = elements
                    .iter()
                    .filter(|other| other.text.as_deref().is_some_and(|t| t.contains(long)))
                    .find(|other| {
                        (other.rect[1] - y).abs() < 1.
                            && (other.rect[0] + other.rect[2] - x).abs() < 1.
                    });
                assert!(before.is_some(), "{name}: the name ends where {id} begins");
                seen += 1;
            }
        }
        assert!(seen > 0, "{name}: no id drawn");
    }
}
