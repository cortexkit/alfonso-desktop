//! A helper on the workshop that reads one kind of data for abilities and
//! couldn't be verified, or is at another version than Browser and
//! Computer Use there, as the workshop answers a choices read or a grant.
//! The row names the reader and the workshop, says to update Browser and
//! Computer Use there, and says the ability stays as the workshop's list
//! has it. The answers are made up in the shape Browser and Computer Use
//! gives them, since its recorded samples in `fixtures/ability-access-v8`
//! have none.

use super::*;

/// The workshop's refusal for `reason`, naming Calendar's reader.
fn calendar_reader(reason: &str) -> Value {
    json!({
        "outcome": "ability_store_unavailable",
        "detail": {"reason": reason, "token": "cap/calendar.read@1"},
    })
}

/// Calendar, on as the workshop saved it, has its choices read there once
/// and refused by the reader: the row says so by the workshop's name, with
/// nothing it reads, and nothing is sent or asked of this computer.
#[test]
fn a_saved_grants_unverified_reader_is_named_on_the_workshop() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.granted", "choices.granted");
    workshop.replace_reply_when(
        CHOICES,
        json!({}),
        &bytes(&calendar_reader("helper_unverified")),
    );
    let mut w = on_workshop(&workshop);
    w.until("why Calendar reads nothing", |rt| {
        changeable(rt)
            && drawn(
                rt,
                "Calendar stays on. Alfonso couldn\u{2019}t verify the Calendar reader on \
                 Workshop. Update Browser and Computer Use there.",
            )
    });
    w.idle();
    assert_eq!(
        reads(&workshop, CHOICES),
        [json!({"ability": CALENDAR, "agent_id": agent})],
        "read once"
    );
    assert!(!shows(&w.rt, CALENDAR, "reads"));
    assert_eq!(note(&w), None);
    assert!(writes(&workshop, GRANT).is_empty() && writes(&workshop, REVOKE).is_empty());
    nothing_here(&w);
}

/// A grant the workshop refuses because its reader is at another version
/// stays on the page, says Calendar stays off as the workshop's list has
/// it, and is never sent again by itself.
#[test]
fn a_grant_refused_by_a_reader_of_another_version_says_it_stays_off() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.none", "choices.ungranted");
    workshop.replace_reply_when(
        GRANT,
        json!({}),
        &bytes(&calendar_reader("helper_revision_mismatch")),
    );
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", changeable);
    space(&mut w, CALENDAR);
    let pick = format!("pick-calendar-{WORK_1}");
    w.until("Calendar's lists", |rt| shows(rt, CALENDAR, &pick));
    click_on(&mut w, CALENDAR, &pick);
    save(&mut w);
    w.until("why Calendar stays off", |rt| {
        drawn(
            rt,
            "Calendar stays off. The Calendar reader and Browser and Computer Use are different \
             versions on Workshop. Update Browser and Computer Use there.",
        )
    });
    w.idle();
    assert!(!closed(&w.rt), "the page closed");
    assert_eq!(
        writes(&workshop, GRANT),
        [pinned_params("grant.request", &agent)]
    );
    nothing_here(&w);
}
