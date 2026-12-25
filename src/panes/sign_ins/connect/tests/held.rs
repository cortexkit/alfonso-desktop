//! A press on a card's Connect row acts only on the card, the list that
//! holds it and the need it was drawn for. A press held while the card is
//! revised under its id, replaced, moved to a paired computer's list and
//! back, or closed and opened again does nothing when it is let go, even
//! where it lands on the very same row; a fresh press then acts once. A
//! paired computer's card shows no row at all: this computer's vault is
//! never asked about its providers, and a press drawn for one of its needs
//! acts on nothing. That holds for the whole of a dialog opened for a paired
//! computer's card, even once a card under the same id is listed here.

use alfonso_core::wire::consent::{Card, Update};

use super::*;

/// The paired computer a card is moved to.
const PAIRED: &str = "33333333333333333333333333333333";

#[derive(Clone, Copy, Debug)]
enum Change {
    /// The same card under its id at its next round.
    Revised,
    /// Another card under the same id, with the same needs.
    Replaced,
    /// The card moves to a paired computer's list, then back.
    PairedAndBack,
    /// The dialog closes and the same card opens again.
    Reopened,
}

fn card_of(s: &App) -> Card {
    s.data.approvals.cards.values().next().unwrap().clone()
}

fn change(rt: &mut Runtime<App>, change: Change) {
    match change {
        Change::Revised => rt.update(|s, _| {
            let id = card_of(s).id;
            s.data.approvals.cards.get_mut(&id).unwrap().round += 1;
        }),
        Change::Replaced => rt.update(|s, _| {
            let id = card_of(s).id;
            let mut card = samples::flow_card(&PROVIDERS, s.model.now + 27 * 60_000);
            card.created_at = s.model.now - 60_000;
            card.id = id.clone();
            s.data.approvals.cards.insert(id, card);
        }),
        Change::PairedAndBack => {
            rt.update(|s, _| {
                let card = card_of(s);
                s.data.approvals.apply(Update::All(Vec::new()));
                s.data
                    .approvals
                    .apply_there(PAIRED, Update::All(vec![card]));
                assert!(s.data.approvals.computer_of(&card_of(s).id).is_some());
            });
            settle(rt, 3);
            assert!(rect_of(rt, super::super::draw::SECTION).is_none());
            rt.update(|s, _| {
                let card = card_of(s);
                s.data
                    .approvals
                    .apply_there(PAIRED, Update::All(Vec::new()));
                s.data.approvals.apply(Update::All(vec![card]));
            });
            settle(rt, 3);
            // This computer's vault answers about the card's providers
            // again, as it is asked once the card is its own again.
            rt.update(|s, _| samples::rows(s, Look::Rest));
        }
        Change::Reopened => rt.update(|s, tx| {
            let card = card_of(s);
            crate::dialog::close(s, tx);
            crate::panes::ask_dialog::connect_scenes::install(s, card);
        }),
    }
    settle(rt, 3);
}

/// Holds the pointer down on the middle of `rect`, runs `meanwhile`, and
/// lets go in the same place.
fn hold(rt: &mut Runtime<App>, rect: [f32; 4], meanwhile: impl FnOnce(&mut Runtime<App>)) {
    let [x, y, w, h] = rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    meanwhile(rt);
    rt.pointer_up(x, y);
    settle(rt, 3);
}

fn forms(rt: &Runtime<App>) -> usize {
    rt.state.panes.sign_ins.connect.forms.len()
}

fn starts() -> usize {
    writes()
        .iter()
        .filter(|(_, kind, _)| *kind == WriteKind::Start)
        .count()
}

#[test]
fn a_press_held_across_a_change_of_the_card_acts_on_nothing() {
    for when in [
        Change::Revised,
        Change::Replaced,
        Change::PairedAndBack,
        Change::Reopened,
    ] {
        // App Store Connect's Add key… opens its key form; Notion's
        // Sign in… starts its sign-in.
        for (row, opens) in [("appstoreconnect", true), ("notion", false)] {
            let case = format!("{when:?} on {row}");
            let mut rt = window(Look::Rest);
            let button = super::super::button_key(&need(row));
            let rect = rect_of(&rt, &button).unwrap_or_else(|| panic!("{case}: drawn"));
            hold(&mut rt, rect, |rt| {
                change(rt, when);
                assert_eq!(
                    rect_of(rt, &button),
                    Some(rect),
                    "{case}: drawn again in place"
                );
            });
            assert_eq!(forms(&rt), 0, "{case}: the held press opened a form");
            assert_eq!(starts(), 0, "{case}: the held press started a sign-in");
            assert!(rt.state.panes.sign_ins.vault.panel().is_none(), "{case}");
            // One fresh press acts, once.
            press(&mut rt, &button);
            if opens {
                assert_eq!(forms(&rt), 1, "{case}");
                assert_eq!(starts(), 0, "{case}");
            } else {
                assert_eq!(forms(&rt), 0, "{case}");
                assert_eq!(starts(), 1, "{case}");
            }
        }
    }
}

/// A flow install's Connect section leaves out the note that the person
/// can approve before connecting; its rows are as they were.
#[test]
fn a_flow_installs_connect_section_leaves_out_the_approve_first_note() {
    let rt = window(Look::Rest);
    assert!(shows(&rt, &connect::CAPTION.to_uppercase()));
    assert!(shows(&rt, connect::ADD_KEY) && shows(&rt, connect::SIGN_IN));
    assert!(!shows(&rt, connect::NOTE));
}

/// A card can remain visible to explain what happened after it leaves the
/// list. It must not keep the Connect rows of a live request.
#[test]
fn a_removed_local_install_no_longer_offers_to_connect() {
    let mut rt = window(Look::Rest);
    let serial = first_serial(&rt.state).expect("local opening");
    let prefix = format!("approval-connect-{serial}-");
    let offered = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(&prefix)))
    };
    assert!(offered(&rt));
    rt.update(|s, _| {
        let id = card_of(s).id;
        s.data.approvals.apply(Update::All(Vec::new()));
        assert!(!s.data.approvals.cards.contains_key(&id));
        derives_nothing_here(s, "local request withdrawn");
    });
    settle(&mut rt, 3);
    assert!(!offered(&rt), "removed request still draws Connect");
    assert!(writes().is_empty());
}

/// A paired computer's card needs its keys on that computer: no row, no Tab
/// hint, no description of its providers asked of this computer's vault,
/// and a press drawn for one of its needs opens and sends nothing, by
/// pointer, key or screen reader alike, all of which reach the same handler.
#[test]
fn a_paired_computers_card_connects_nothing_here() {
    let mut rt = window_of((1400., 1300.));
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(|s, _| {
        samples::rows(s, Look::Rest);
        crate::panes::sign_ins::connect_describes_for_test(s);
        let mut card = samples::flow_card(&PROVIDERS, s.model.now + 26 * 60_000);
        card.created_at = s.model.now - 2 * 60_000;
        let id = crate::panes::ask_dialog::connect_scenes::install(s, card.clone());
        s.data.approvals.apply(Update::All(Vec::new()));
        s.data
            .approvals
            .apply_there(PAIRED, Update::All(vec![card]));
        assert_eq!(s.data.approvals.computer_of(&id), Some(PAIRED));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, super::super::draw::SECTION).is_none());
    assert!(rect_of(&rt, "connect-hint").is_none());
    assert!(!shows(&rt, &connect::CAPTION.to_uppercase()));
    for provider in PROVIDERS {
        assert!(rect_of(&rt, &super::super::button_key(&need(provider))).is_none());
    }
    rt.update(|s, tx| {
        assert!(super::super::window_needs(s, s.windows.first_id()).is_empty());
        let store = need("appstoreconnect");
        super::super::pressed(
            s,
            &store,
            &connect::End::AddKey {
                fields: Vec::new(),
                media: false,
            },
            tx,
        );
        super::super::pressed(s, &need("notion"), &connect::End::SignIn, tx);
    });
    settle(&mut rt, 3);
    assert_eq!(forms(&rt), 0);
    assert!(writes().is_empty());
    rt.update(|s, _| assert!(crate::panes::sign_ins::connect_describes_for_test(s).is_empty()));
}

/// How a paired computer's card stops being that computer's while its
/// dialog is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ending {
    /// The paired computer's list no longer holds it.
    Gone,
    /// This computer lists a card under the same id, with the same needs.
    Local,
}

const PAIRED_CARD: &str = "paired-install";
const LOCAL_CARD: &str = "local-install";
const OTHER_WINDOW: &str = "local-install-window";

/// The serial of the dialog open in the first window, while one is.
fn first_serial(s: &App) -> Option<u64> {
    match &*s.windows.first().dialog {
        Some(crate::dialog::Dialog::Ask(opened)) => Some(opened.serial()),
        _ => None,
    }
}

/// The first window's opening, made for a paired computer's card, derives
/// nothing of this computer's: no need, row, hint or Connect section.
#[track_caller]
fn derives_nothing_here(s: &App, case: &str) {
    let first = s.windows.first_id();
    let needs = super::super::window_needs(s, first);
    assert!(needs.is_empty(), "{case}: {needs:?}");
    assert!(!super::super::hint_offered(s, first, &needs), "{case}");
    for provider in PROVIDERS {
        assert!(
            super::super::row_of(s, first, &need(provider)).is_none(),
            "{case}: {provider}'s row"
        );
    }
}

/// A dialog opened for a paired computer's card, its link bound or still
/// awaited, whose card then leaves that computer's list, or is replaced by
/// a card this computer lists under the same id with the very same needs.
/// Another window shows this computer's own card with those needs, so this
/// computer's vault has already answered about them. Nothing of this
/// computer's Connect rows reaches the paired opening, even in the same turn
/// as the change, before any poll: no row, no Tab hint, no section, no new
/// description asked, and a press drawn for one of its needs opens and
/// starts nothing. The other window's own opening keeps its rows.
#[test]
fn a_paired_opening_takes_nothing_of_this_computers_connect_rows() {
    for bound in [false, true] {
        for ending in [Ending::Gone, Ending::Local] {
            let case = format!("bound {bound}, {ending:?}");
            let mut rt = window_of((1400., 1300.));
            ROUTE.with_borrow_mut(|route| *route = Recording::default());
            rt.update(move |s, _| {
                samples::rows(s, Look::Rest);
                crate::panes::sign_ins::connect_describes_for_test(s);
                let now = s.model.now;
                let mut local = samples::flow_card(&PROVIDERS, now + 26 * 60_000);
                local.created_at = now - 2 * 60_000;
                local.id = LOCAL_CARD.into();
                let mut paired = local.clone();
                paired.id = PAIRED_CARD.into();
                s.data.approvals.apply(Update::All(vec![local]));
                s.data
                    .approvals
                    .apply_there(PAIRED, Update::All(vec![paired]));
                if bound {
                    let link = crate::source::reach::fake::Recorder::new().link();
                    s.data.computer_bindings.resolve([(PAIRED.into(), link)]);
                }
                s.model.asks = crate::source::model(&s.data, now).asks;
                s.open_test_window(OTHER_WINDOW);
                let other = s.windows.id_of(Some(OTHER_WINDOW));
                s.windows.get_mut(other).on_screen = true;
                *s.windows.get_mut(other).gate = Gate::settled(crate::gate::now(s));
                assert!(crate::panes::ask_dialog::open(
                    s,
                    crate::dialog::one_holder::By::Itself(other),
                    LOCAL_CARD
                ));
                let first = s.windows.first_id();
                assert!(crate::panes::ask_dialog::open(
                    s,
                    crate::dialog::one_holder::By::Itself(first),
                    PAIRED_CARD
                ));
                *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
                s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
            });
            settle(&mut rt, 3);
            // The other window's own card keeps its rows, from the answer
            // this computer's vault gave about them.
            let store = need("appstoreconnect");
            let store_end = rt.state.windows.ids().into_iter().find_map(|window| {
                super::super::row_of(&rt.state, window, &store).map(|row| row.end)
            });
            let store_end = store_end.unwrap_or_else(|| panic!("{case}: the local row"));
            assert!(first_serial(&rt.state).is_some(), "{case}: opened");
            derives_nothing_here(&rt.state, &format!("{case}, paired"));
            let asked = {
                let mut asked = 0;
                rt.update(|s, _| {
                    asked = crate::panes::sign_ins::connect_describes_for_test(s).len()
                });
                asked
            };
            assert_eq!(asked, 0, "{case}: the cached answer was asked again");

            let turn = format!("{case}, in the same turn");
            rt.update(move |s, tx| {
                let local = card_of_id(s, LOCAL_CARD);
                let mut same = local.clone();
                same.id = PAIRED_CARD.into();
                s.data
                    .approvals
                    .apply_there(PAIRED, Update::All(Vec::new()));
                let here = match ending {
                    Ending::Gone => vec![local],
                    Ending::Local => vec![local, same],
                };
                s.data.approvals.apply(Update::All(here));
                assert!(s.data.approvals.computer_of(PAIRED_CARD).is_none());
                // Before any poll or draw has seen the change.
                derives_nothing_here(s, &turn);
                super::super::pressed(s, &store, &store_end, tx);
                super::super::pressed(s, &need("notion"), &connect::End::SignIn, tx);
                super::super::sign_in(s, &need("notion"), "connect-notion-button", tx);
            });
            assert_eq!(forms(&rt), 0, "{case}");
            assert!(writes().is_empty(), "{case}");
            settle(&mut rt, 3);
            derives_nothing_here(&rt.state, &format!("{case}, after the poll"));
            if ending == Ending::Local {
                assert!(first_serial(&rt.state).is_some(), "{case}: still open");
            }
            if let Some(serial) = first_serial(&rt.state) {
                let prefix = format!("approval-connect-{serial}-");
                assert!(
                    !rt.elements().iter().any(|element| !element.exiting
                        && element
                            .key
                            .as_deref()
                            .is_some_and(|key| key.starts_with(&prefix))),
                    "{case}: the paired opening drew a Connect section"
                );
            }
            assert_eq!(forms(&rt), 0, "{case}");
            assert!(writes().is_empty(), "{case}");
            assert!(rt.state.panes.sign_ins.vault.panel().is_none(), "{case}");
            let mut asked = 0;
            rt.update(|s, _| asked = crate::panes::sign_ins::connect_describes_for_test(s).len());
            assert_eq!(asked, 0, "{case}: a description was asked");
            let other = rt.state.windows.id_of(Some(OTHER_WINDOW));
            assert_eq!(
                super::super::window_needs(&rt.state, other).len(),
                PROVIDERS.len(),
                "{case}: this computer's own opening keeps its needs"
            );
        }
    }
}

fn card_of_id(s: &App, id: &str) -> Card {
    s.data.approvals.cards[id].clone()
}
