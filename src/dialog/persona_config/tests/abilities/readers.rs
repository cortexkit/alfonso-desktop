//! A helper on this computer that reads one kind of data for abilities and
//! is at another version than Browser and Computer Use, as a choices read
//! answers it. The answer is made up in the shape Browser and Computer Use
//! gives it, since its recorded samples in `fixtures/ability-access-v8`
//! have none.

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
    assert!(!text(&rt, "Reads: Work \u{b7} 1"));
    assert!(note(&rt).is_none(), "nothing to save");
}
