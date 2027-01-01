use super::*;
use facts::{Changelog, Changes, ReleaseNote};

fn notes(at: Option<i64>) -> Updates {
    let mut facts = sample_updates::ready(at);
    let Section::Known(computer) = &mut facts.computer else {
        unreachable!()
    };
    let releases = [
        vec![("0.1.1", "Alfonso reopens on the page you last used.")],
        vec![
            ("1.2.3", "Preview audio without leaving the conversation."),
            ("1.2.2", "Keep your place when switching audio outputs."),
            ("1.2.1", "Playback controls have spoken names."),
        ],
    ];
    computer.pending[1].to = "1.2.3".into();
    for (part, releases) in computer.pending.iter_mut().zip(releases) {
        part.changes = Some(Changes::Listed(Changelog {
            earlier_missing: releases.len() > 1,
            entries: releases
                .into_iter()
                .map(|(version, change)| ReleaseNote {
                    version: version.into(),
                    published_at: at
                        .and_then(chrono::DateTime::from_timestamp_millis)
                        .map(|at| at.to_rfc3339()),
                    notes: format!("- {change}"),
                    truncated: version == "1.2.2",
                })
                .collect(),
        }));
    }
    facts
}

fn shared_notes(at: Option<i64>) -> Updates {
    let mut facts = notes(at);
    let Section::Known(computer) = &mut facts.computer else {
        unreachable!()
    };
    let mut shared = computer.pending[1].clone();
    shared.id = "workspace".into();
    shared.name = "Workspaces".into();
    shared.changes = Some(Changes::WithCortexKit);
    computer.pending.push(shared);
    facts
}

const ALFONSO: &str = "Alfonso, 0.1.0 to 0.1.1";
const MEDIA: &str = "Voice & Media, 1.2.0 to 1.2.3";
const SHARED: &str = "Workspaces, 1.2.0 to 1.2.3";

#[test]
fn the_cortexkit_pointer_opens_and_closes_independently() {
    let (mut rt, pressed) = on_updates((1440., 900.), shared_notes);
    let shared = disclosure(&rt, SHARED, false).0;
    let alfonso = disclosure(&rt, ALFONSO, false).0;
    hit(&mut rt, &alfonso);
    disclosure(&rt, SHARED, false);
    assert!(!has(&rt, facts::CHANGES_WITH_CORTEXKIT));
    hit(&mut rt, &shared);
    disclosure(&rt, SHARED, true);
    disclosure(&rt, ALFONSO, true);
    assert!(has(&rt, facts::CHANGES_WITH_CORTEXKIT));
    hit(&mut rt, &shared);
    disclosure(&rt, SHARED, false);
    disclosure(&rt, ALFONSO, true);
    disclosure(&rt, MEDIA, false);
    assert!(pressed.borrow().is_empty());
}

fn disclosure(rt: &Runtime<App>, label: &str, open: bool) -> (String, bool) {
    let row = rt
        .elements()
        .into_iter()
        .find(|row| row.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("the update speaks {label:?}"));
    assert_eq!(row.role, "button");
    assert_eq!(row.expanded, Some(open));
    assert!(row.focusable);
    (row.key.unwrap(), row.focused)
}

/// A release's notes may say what is new about a command. That asks nobody
/// to run it, so it stays, unlike a command in what an update still needs.
#[test]
fn a_command_in_the_release_notes_stays() {
    const SAID: &str = "In a terminal, ck upgrade --check now lists them by name.";
    let (mut rt, _) = on_updates((1440., 900.), |at| {
        let mut facts = notes(at);
        let Section::Known(computer) = &mut facts.computer else {
            unreachable!()
        };
        let Some(Changes::Listed(changelog)) = &mut computer.pending[0].changes else {
            unreachable!()
        };
        changelog.entries[0].notes = format!("- {SAID}");
        facts
    });
    let (alfonso, _) = disclosure(&rt, ALFONSO, false);
    hit(&mut rt, &alfonso);
    // A name with punctuation stands between marks that keep its direction.
    let said = |text: &str| text.replace(['\u{2066}', '\u{2069}'], "") == SAID;
    assert!((rt.elements().iter()).any(|e| e.text.as_deref().is_some_and(said)));
}

#[test]
fn updates_disclose_with_keys_and_close_in_place() {
    let (mut rt, pressed) = on_updates((1440., 900.), notes);
    let (alfonso, _) = disclosure(&rt, ALFONSO, false);
    let (media, _) = disclosure(&rt, MEDIA, false);
    assert!(!has(&rt, facts::RELEASE_NOTES));
    tab_to(&mut rt, &alfonso);
    push(&mut rt, Key::Enter);
    assert_eq!(disclosure(&rt, ALFONSO, true), (alfonso.clone(), true));
    assert!(has(&rt, "Alfonso reopens on the page you last used."));
    assert!(has(&rt, "0.1.1"));
    assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.role() == rune::accesskit::Role::Group && node.label() == Some("Version 0.1.1, today")
    }));
    push(&mut rt, Key::Down);
    assert_eq!(disclosure(&rt, MEDIA, false), (media.clone(), true));
    push(&mut rt, Key::Text(" ".into()));
    assert_eq!(disclosure(&rt, MEDIA, true), (media.clone(), true));
    for words in [
        "1.2.3",
        "1.2.2",
        "1.2.1",
        facts::REST_ON_GITHUB,
        facts::EARLIER_CHANGES,
    ] {
        assert!(has(&rt, words));
    }
    assert!(!has(&rt, "Show changes") && !has(&rt, "Hide changes"));
    push(&mut rt, Key::Text(" ".into()));
    assert_eq!(disclosure(&rt, MEDIA, false), (media, true));
    disclosure(&rt, ALFONSO, true);
    assert!(
        pressed.borrow().is_empty(),
        "the disclosure controls send nothing"
    );
}

#[test]
fn earlier_changes_use_the_same_release_offer_as_the_drawn_row() {
    let (mut rt, pressed) = on_updates((1440., 900.), notes);
    let media = disclosure(&rt, MEDIA, false).0;
    hit(&mut rt, &media);
    let earlier_key = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|element| element.label.as_deref() == Some(facts::EARLIER_CHANGES))
            .and_then(|element| element.key)
    };
    let earlier = earlier_key(&rt).unwrap();
    hit(&mut rt, &earlier);
    assert!(matches!(&pressed.borrow()[..], [Action::ReleaseNotes { to, .. }] if to == "1.2.3"));

    let mut report = now_facts(&rt);
    let Section::Known(computer) = &mut report.computer else {
        unreachable!()
    };
    computer.pending[1].notes = None;
    change(&mut rt, report);
    disclosure(&rt, MEDIA, true);
    assert!(earlier_key(&rt).is_none());
}

#[test]
fn open_updates_belong_to_one_window_and_are_forgotten_only_when_gone() {
    let (mut rt, _) = on_updates((1440., 900.), notes);
    let (alfonso, _) = disclosure(&rt, ALFONSO, false);
    hit(&mut rt, &alfonso);
    let media = disclosure(&rt, MEDIA, false).0;
    let stable = rect_of(&rt, &media).unwrap();
    rt.update(|s, _| {
        let facts = &mut s.data.updates.as_mut().unwrap().facts;
        assert!(!facts.computer.take(Section::Checking));
        assert!(!facts.computer.take(Section::Unavailable));
        assert!(!facts.computer.take(notes(facts.checked_at).computer));
        crate::panes::settings::updates_page::retain_changes(s);
    });
    settle(&mut rt, 3);
    assert_eq!(rect_of(&rt, &media), Some(stable));
    disclosure(&rt, ALFONSO, true);

    rt.update(|s, _| s.open_test_window("b"));
    rt.set_window_key(Some("b"));
    rt.update(shell_open);
    settle(&mut rt, 3);
    disclosure(&rt, ALFONSO, false);
    rt.set_window_key(None);
    settle(&mut rt, 3);
    disclosure(&rt, ALFONSO, true);

    let original = now_facts(&rt);
    let mut newer = original.clone();
    let Section::Known(computer) = &mut newer.computer else {
        unreachable!()
    };
    computer.pending.remove(0);
    change(&mut rt, newer);
    change(&mut rt, original);
    disclosure(&rt, ALFONSO, false);
}
