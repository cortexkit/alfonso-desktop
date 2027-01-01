//! The Abilities tab in a window after an ability was turned off while an
//! email of it was still with Apple Mail: its row shows off with a quiet
//! line and Check again, the page stays open to say so, the list is read
//! again on a press and by itself, and the line goes once the list no
//! longer says the removal is open.

use alfonso_core::panes::persona_config::Check;
use alfonso_core::panes::persona_config::abilities::NOT_CONFIRMED;
use subc_client_rs::CallError;

use super::unavailable::{relist, row, shows};
use super::*;
use crate::dialog::details::tests::press;
use crate::shown::Shown;

const WORDS: &str = "Access is off. Apple Mail may still finish an email or draft that was \
                     already handed to it.";

#[test]
fn waiting_controls_ability_check_after_revoke() {
    use crate::test_support::waiting::observe;

    let (mut rt, _, calls, listing) = after_the_revoke(false);
    let key = again();
    let prior = lists_read(&calls);
    turned_off(&listing, false);
    super::super::reveal(&mut rt, &key);
    let release = super::super::hold_configuration(&mut rt, Op::AbilityAccessList);
    rt.update(|_, tx| crate::ui::focus(tx, &key));
    settle(&mut rt, 3);
    let seen = observe(
        &mut rt,
        &key,
        |_| lists_read(&calls) == prior + 1,
        release,
        |rt| !shows(rt, &key) && !text(rt, NOT_CONFIRMED),
    );
    let moved = seen.while_waiting();
    assert!(moved.is_empty(), "{moved:?}");
    assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
    assert_eq!(sent(&calls, Op::AbilityAccessRevoke).len(), 1);
}

fn again() -> String {
    ability_key(CALENDAR, "check-again")
}

fn lists_read(calls: &Calls) -> usize {
    sent(calls, Op::AbilityAccessList).len()
}

/// Calendar's removal as the list gives it from its next read on: still
/// `open`, or over.
fn turned_off(listing: &Listing, open: bool) {
    relist(listing, &[CALENDAR], |row| {
        row["state"] = json!("none");
        if open {
            row["withdrawal"] = json!("unconfirmed");
        } else {
            row.as_object_mut().unwrap().remove("withdrawal");
        }
    });
}

/// The page over a list with Calendar on, whose revoke is answered with the
/// pinned answer, or with none that arrived. The list read after it says
/// the removal is still open.
fn after_the_revoke(answered: bool) -> (Runtime<App>, String, Calls, Listing) {
    let (mut rt, id, calls, listing) = window_listing("list.granted", "choices.granted", "revoke");
    let revoked = listing.clone();
    rt.update(move |s, _| {
        let mut answer = s.data.agent_dialogs.calls.take().expect("the stand-in");
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = answer(op, params);
            if op != Op::AbilityAccessRevoke {
                return reply;
            }
            turned_off(&revoked, true);
            if answered {
                Ok(ability_scenes::unconfirmed_reply().to_string().into_bytes())
            } else {
                Err(CallError::OutcomeUnknown("the connection closed".into()))
            }
        }));
    });
    open_page(&mut rt);
    wait_for(&mut rt, "what Calendar reads", |rt| text(rt, READS_WORK));
    space(&mut rt, ability_key(CALENDAR, "check"));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    press(&mut rt, SAVE);
    wait_for(&mut rt, "Calendar's line", |rt| {
        shows(rt, &ability_key(CALENDAR, "unconfirmed"))
    });
    wait_for(&mut rt, "the list read after it", |_| {
        lists_read(&calls) == 2
    });
    settle(&mut rt, 10);
    (rt, id, calls, listing)
}

/// Whether anything drawn says an ability stays on.
fn says_stays_on(rt: &Runtime<App>) -> bool {
    element(rt, |e| {
        [&e.text, &e.label]
            .into_iter()
            .flatten()
            .any(|words| words.contains("stays on"))
    })
    .is_some()
}

/// The page stays open on the row, which is off, says the service's words
/// and nothing in red, and leaves nothing to save; the switch can be turned
/// on again.
#[test]
fn the_row_shows_off_with_the_services_words_and_the_page_stays_open() {
    let (mut rt, id, calls, _) = after_the_revoke(true);
    assert!(page_open(&rt));
    assert!(text(&rt, WORDS));
    assert!(!says_stays_on(&rt));
    assert!(!shows(&rt, &ability_key(CALENDAR, "refused")));
    assert!(text(&rt, "0 of 3 on"));
    assert_eq!(note(&rt), None);
    let calendar = row(&rt, CALENDAR);
    assert_eq!((calendar.check, calendar.checkable), (Check::Off, true));
    let button = element(&rt, |e| e.key.as_deref() == Some(again().as_str())).unwrap();
    assert_eq!(button.role, "button");
    assert_eq!(button.label.as_deref(), Some("Check again"));
    assert!(button.focusable);
    assert_eq!(
        sent(&calls, Op::AbilityAccessRevoke),
        [json!({"ability": CALENDAR, "agent_id": id})]
    );
    // Turning it on again reads its choices, as for any ability that is
    // off, and the line stays until the list says it is on.
    space(&mut rt, ability_key(CALENDAR, "check"));
    open_row(&mut rt, CALENDAR);
    wait_for(&mut rt, "Calendar's list", |rt| {
        text(rt, "Calendars it may read")
    });
    assert!(text(&rt, WORDS));
}

/// Check again, by pointer or by key, reads the list once and sends nothing
/// else; a list that changed nothing builds nothing again.
#[test]
fn check_again_reads_the_list_once_and_sends_nothing_else() {
    let (mut rt, _, calls, _) = after_the_revoke(true);
    let before = calls.borrow().len();
    let drawn = Shown::version(&rt.state.data.configurations);
    let _ = crate::gate::take_authorized();
    press(&mut rt, &again());
    settle(&mut rt, 30);
    let after: Vec<Op> = calls.borrow()[before..].iter().map(|(op, _)| *op).collect();
    assert_eq!(after, [Op::AbilityAccessList]);
    key_on(&mut rt, again(), Key::Enter);
    settle(&mut rt, 30);
    let after: Vec<Op> = calls.borrow()[before..].iter().map(|(op, _)| *op).collect();
    assert_eq!(after, [Op::AbilityAccessList; 2]);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(Shown::version(&rt.state.data.configurations), drawn);
    assert!(text(&rt, WORDS));
}

/// Left alone, the list is read again 15 seconds after its last read ended,
/// only while the tab is in sight, until it no longer says the removal is
/// open: then the line goes by itself and nothing more is read.
#[test]
fn the_line_goes_by_itself_once_a_later_list_no_longer_has_it() {
    let (mut rt, _, calls, listing) = after_the_revoke(true);
    crate::screen_tests::quiet_motion(&mut rt);
    let clock = rt.state.gate_clock;
    assert!(
        rt.wake_deadline().is_some_and(|due| due <= clock + 15.),
        "nothing wakes a window at rest for the next read"
    );
    rt.frame(14.);
    settle(&mut rt, 3);
    assert_eq!(lists_read(&calls), 2, "too early");
    rt.frame(1.);
    settle(&mut rt, 3);
    assert_eq!(lists_read(&calls), 3);
    assert!(text(&rt, WORDS));

    // The details show the plugins above the abilities, so there it is the
    // skills that take them out of sight.
    press(&mut rt, &tab_key(Tab::Skills));
    rt.frame(40.);
    settle(&mut rt, 3);
    assert_eq!(lists_read(&calls), 3, "read out of sight");
    turned_off(&listing, false);
    press(&mut rt, &tab_key(Tab::Abilities));
    wait_for(&mut rt, "the line gone", |rt| {
        !shows(rt, &ability_key(CALENDAR, "unconfirmed"))
    });
    assert_eq!(lists_read(&calls), 4);
    assert_eq!(row(&rt, CALENDAR).check, Check::Off);
    assert!(!shows(&rt, &again()));
    rt.frame(40.);
    settle(&mut rt, 3);
    assert_eq!(lists_read(&calls), 4, "nothing waits any more");
}

/// After a revoke whose answer was lost, the list says what is known: off,
/// and not confirmed yet, with nothing in red. The line is the app's own
/// until the list gives words for it.
#[test]
fn a_lost_answer_gives_way_to_what_the_list_says() {
    let (mut rt, _, calls, listing) = after_the_revoke(false);
    assert!(page_open(&rt));
    assert!(text(&rt, NOT_CONFIRMED));
    assert!(!shows(&rt, &ability_key(CALENDAR, "refused")));
    assert!(!says_stays_on(&rt));
    assert_eq!(row(&rt, CALENDAR).check, Check::Off);
    relist(&listing, &[CALENDAR], |row| row["message"] = json!(WORDS));
    press(&mut rt, &again());
    wait_for(&mut rt, "the list's words", |rt| text(rt, WORDS));
    assert!(!text(&rt, NOT_CONFIRMED));
    assert_eq!(sent(&calls, Op::AbilityAccessRevoke).len(), 1);
}
