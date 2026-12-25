//! A switch Service Connections confirmed, while the page still holds the
//! list from before it: the plugin stands as confirmed and nothing is sent
//! for it again, until a list read after the answer lands. The page tells
//! which list is later by numbering its reads as it starts them.

use super::*;

/// The number of the last read of the list started when an answer came.
const STARTED: u64 = 3;

/// Presses Save for what the person switched over `list`.
fn save(switches: &mut Switches, list: &[Access]) -> Vec<Switch> {
    let sent = switches.changes(Some(list), Servers::NONE);
    switches.start(&sent);
    sent
}

/// Switches `package` over `list` and saves that alone, which Service
/// Connections confirms.
fn confirmed(switches: &mut Switches, list: &[Access], package: &str) {
    assert!(switches.toggle(list, package));
    let sent = save(switches, list);
    let [switch] = sent.as_slice() else {
        panic!("one switch: {sent:?}");
    };
    assert_eq!(switch.package, package);
    let state = if switch.on {
        State::Granted
    } else {
        State::None
    };
    assert_eq!(
        switches.finish_after(switch, Ok(state), STARTED),
        Some(true)
    );
}

/// What Save would send over `list`: each plugin, and whether on or off.
fn unsaved(switches: &Switches, list: &[Access]) -> Vec<(String, bool)> {
    switches
        .changes(Some(list), Servers::NONE)
        .into_iter()
        .map(|switch| (switch.package, switch.on))
        .collect()
}

fn drawn(switches: &Switches, list: &[Access], package: &str) -> PluginRow {
    let catalog = Catalog {
        packages: None,
        directory: &Directory::default(),
        connected: &[],
    };
    rows(&section(&read(list), &catalog, switches))
        .iter()
        .find(|row| row.package == package)
        .unwrap()
        .clone()
}

/// `list` with `package` in `state`.
fn with(list: &[Access], package: &str, state: State) -> Vec<Access> {
    let mut list = list.to_vec();
    list.iter_mut()
        .find(|access| access.package == package)
        .unwrap()
        .state = state;
    list
}

/// A plugin that stands as it was saved: no wash, no note that Save will
/// ask to confirm it, no refusal, and a switch that takes a press.
fn settled(row: &PluginRow, check: Check) {
    assert_eq!(
        (row.check, row.changed, &row.confirm, &row.refused),
        (check, false, &None, &None)
    );
    assert!(row.checkable);
}

/// One Save turns Drive on and Notion off. One is confirmed and the other
/// refused, whichever answers first. The confirmed one is over at once,
/// though the list still says otherwise; only the refused one can be sent
/// again, once the person switches it again.
#[test]
fn a_confirmed_switch_is_over_before_the_list_shows_it() {
    let list = listed();
    let [(drive, on), (notion, off)] = [(DRIVE, true), (NOTION, false)];
    for (done, left) in [((drive, on), (notion, off)), ((notion, off), (drive, on))] {
        for done_first in [true, false] {
            let what = format!("{done:?} confirmed, first: {done_first}");
            let mut switches = Switches::default();
            assert!(switches.toggle(&list, DRIVE) && switches.toggle(&list, NOTION));
            let sent = save(&mut switches, &list);
            let of = |package: &str| sent.iter().find(|sent| sent.package == package).unwrap();
            let answer = |switches: &mut Switches, first: bool| {
                if first == done_first {
                    let state = if done.1 { State::Granted } else { State::None };
                    assert_eq!(
                        switches.finish_after(of(done.0), Ok(state), STARTED),
                        Some(true),
                        "{what}"
                    );
                    settled(
                        &drawn(switches, &list, done.0),
                        if done.1 { Check::On } else { Check::Off },
                    );
                } else {
                    assert_eq!(
                        switches.finish_after(of(left.0), Err(Refusal::NotWritten), STARTED),
                        Some(false),
                        "{what}"
                    );
                }
            };
            answer(&mut switches, true);
            assert!(switches.sending(), "{what}");
            answer(&mut switches, false);

            assert_eq!(
                switches.pending(Some(&list)),
                PluginSave::default(),
                "{what}"
            );
            let refused = drawn(&switches, &list, left.0);
            assert!(refused.refused.is_some() && !refused.changed, "{what}");
            assert!(switches.toggle(&list, left.0), "{what}");
            assert_eq!(unsaved(&switches, &list), [(left.0.into(), left.1)]);
        }
    }
}

/// Pressing a confirmed plugin's switch again is a change against what was
/// confirmed, not against the older list: it is sent once, and pressing
/// back leaves nothing to send.
#[test]
fn switching_a_confirmed_plugin_back_is_sent_once() {
    let list = listed();
    let mut switches = Switches::default();
    confirmed(&mut switches, &list, DRIVE);

    assert!(switches.toggle(&list, DRIVE));
    let drive = drawn(&switches, &list, DRIVE);
    assert_eq!((drive.check, drive.changed), (Check::Off, true));
    assert_eq!(unsaved(&switches, &list), [(DRIVE.into(), false)]);
    assert!(switches.toggle(&list, DRIVE));
    settled(&drawn(&switches, &list, DRIVE), Check::On);
    assert!(unsaved(&switches, &list).is_empty());

    confirmed(&mut switches, &list, DRIVE);
    settled(&drawn(&switches, &list, DRIVE), Check::Off);
    assert!(unsaved(&switches, &list).is_empty());

    // Turned on once more, that is one more grant, which asks to confirm.
    assert!(switches.toggle(&list, DRIVE));
    assert!(drawn(&switches, &list, DRIVE).confirm.is_some());
    assert_eq!(unsaved(&switches, &list), [(DRIVE.into(), true)]);
}

/// A list read before the answer never brings a finished grant back,
/// however late it lands, nor does a read that fails, which is told to
/// nothing. The first list read after the answer says how the plugin
/// stands, even where something else has turned it off since.
#[test]
fn only_a_list_read_after_the_answer_replaces_it() {
    let older = listed();
    let mut switches = Switches::default();
    confirmed(&mut switches, &older, DRIVE);
    for read in [STARTED - 1, STARTED] {
        assert!(!switches.listed(read), "{read}");
        settled(&drawn(&switches, &older, DRIVE), Check::On);
        assert!(unsaved(&switches, &older).is_empty(), "{read}");
    }

    let mut agreed = switches.clone();
    let on = with(&older, DRIVE, State::Granted);
    assert!(agreed.listed(STARTED + 1));
    settled(&drawn(&agreed, &on, DRIVE), Check::On);
    assert!(!agreed.listed(STARTED + 2), "nothing is held by then");

    // The later list says off again: turned off somewhere else.
    assert!(switches.listed(STARTED + 1));
    settled(&drawn(&switches, &older, DRIVE), Check::Off);
    assert!(unsaved(&switches, &older).is_empty(), "nothing by itself");
    assert!(switches.toggle(&older, DRIVE));
    assert_eq!(unsaved(&switches, &older), [(DRIVE.into(), true)]);
}

/// A switch the person made over what was confirmed waits through the later
/// list, and is no change where that list already has it.
#[test]
fn a_switch_over_a_confirmed_plugin_outlives_the_later_list() {
    let older = listed();
    let mut switches = Switches::default();
    confirmed(&mut switches, &older, DRIVE);
    assert!(switches.toggle(&older, DRIVE));
    assert!(switches.listed(STARTED + 1));
    let on = with(&older, DRIVE, State::Granted);
    assert_eq!(unsaved(&switches, &on), [(DRIVE.into(), false)]);
    assert!(unsaved(&switches, &older).is_empty(), "off already");
}

/// Only an answer that says the switch was made confirms anything. Every
/// other one leaves the plugin as it last stood: as listed, or as an
/// earlier switch was confirmed.
#[test]
fn an_answer_that_confirms_nothing_leaves_the_plugin_as_it_was() {
    let list = listed();
    for result in [
        Ok(State::Granted),
        Ok(State::Other),
        Err(Refusal::Unknown("No answer came.".into())),
        Err(Refusal::Declined),
    ] {
        let mut switches = Switches::default();
        confirmed(&mut switches, &list, DRIVE);
        assert!(switches.toggle(&list, DRIVE) && switches.toggle(&list, NOTION));
        for switch in save(&mut switches, &list) {
            assert_eq!(
                switches.finish_after(&switch, result.clone(), STARTED + 1),
                Some(false),
                "{result:?}"
            );
        }
        for package in [DRIVE, NOTION] {
            let row = drawn(&switches, &list, package);
            assert_eq!((row.check, row.changed), (Check::On, false), "{result:?}");
            assert!(row.refused.is_some(), "{result:?}");
        }
        assert!(unsaved(&switches, &list).is_empty(), "{result:?}");
    }
}
