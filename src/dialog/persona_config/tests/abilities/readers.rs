//! A helper on this computer that reads one kind of data for abilities and
//! is at another version than Browser and Computer Use, as a choices read
//! answers it. The answer is made up in the shape Browser and Computer Use
//! gives it, since its recorded samples in `fixtures/ability-access-v8`
//! have none.

use alfonso_core::panes::persona_config::Check;

use super::unavailable::{reads_of, row};
use super::*;

/// Calendar, on as saved, has its choices refused by its reader: the row
/// names the reader and this computer, says to update Browser and Computer
/// Use here and that Calendar stays on, and shows nothing it reads.
#[test]
fn a_saved_grants_reader_of_another_version_is_named_here() {
    let (mut rt, id, calls, _, choosing) = stand_in("list.granted", "choices.granted", "revoke");
    *choosing.borrow_mut() = json!({
        "outcome": "ability_store_unavailable",
        "detail": {"reason": "helper_revision_mismatch", "token": "cap/calendar.read@1"},
    })
    .to_string();
    open_page(&mut rt);
    let words = |rt: &Runtime<App>| {
        let at = rt
            .state
            .data
            .this_computer
            .as_deref()
            .unwrap_or("this computer");
        format!(
            "Calendar stays on. The Calendar reader and Browser and Computer Use are different \
             versions on {at}. Update Browser and Computer Use on this computer."
        )
    };
    wait_for(&mut rt, "why Calendar reads nothing", |rt| {
        text(rt, &words(rt))
    });
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices),
        [json!({"ability": CALENDAR, "agent_id": id})]
    );
    assert!(!text(&rt, READS_WORK));
    assert!(note(&rt).is_none(), "nothing to save");
}

/// A switch turned on whose choices are refused goes back to off: nothing is
/// left to save, and its row says why until the switch is pressed again, which
/// has the choices read again.
#[test]
fn a_switch_whose_choices_are_refused_goes_back_to_off_and_asks_again_when_pressed() {
    const WHY: &str = "Calendar stays off: there\u{2019}s no calendar on this computer yet. \
         Install GNOME Calendar or Evolution, add your account there, then try again.";
    let (mut rt, _, calls, _, choosing) = stand_in("list.none", "choices.ungranted", "grant");
    let offered = choosing.borrow().clone();
    *choosing.borrow_mut() = json!({
        "outcome": "ability_store_unavailable",
        "detail": {
            "reason": "source_missing",
            "token": "cap/calendar.read@1",
            "remedy": "Install GNOME Calendar or Evolution, add your account there, then try again.",
        },
    })
    .to_string();
    open_page(&mut rt);
    space(&mut rt, ability_key(CALENDAR, "check"));
    wait_for(&mut rt, "why Calendar stays off", |rt| text(rt, WHY));
    settle(&mut rt, 10);
    let calendar = row(&rt, CALENDAR);
    assert_eq!((calendar.check, calendar.changed), (Check::Off, false));
    assert!(text(&rt, "0 of 3 on"));
    assert!(note(&rt).is_none(), "nothing to save");
    assert!(text(&rt, WHY), "it stays");
    assert_eq!(reads_of(&calls, [CALENDAR]), [1]);

    *choosing.borrow_mut() = offered;
    space(&mut rt, ability_key(CALENDAR, "check"));
    wait_for(&mut rt, "what is still to be chosen", |rt| {
        row(rt, CALENDAR).asks.is_some()
    });
    assert_eq!(row(&rt, CALENDAR).check, Check::On);
    assert!(!text(&rt, WHY));
    assert_eq!(reads_of(&calls, [CALENDAR]), [2], "asked again, once");
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
}
