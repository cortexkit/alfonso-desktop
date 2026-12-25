//! An ability turned off on the workshop while an email of it is still with
//! Apple Mail there: its row says so in that computer's words, from its own
//! answer, and the line ends once that computer's own list no longer says
//! the removal is open.

use super::*;
use crate::dialog::persona_config::ability_scenes::unconfirmed_reply;

const WORDS: &str = "Access is off. Apple Mail may still finish an email or draft that was \
                     already handed to it.";

#[test]
fn a_revoke_not_confirmed_there_shows_until_that_computers_list_says_it_is_over() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.granted", "choices.granted");
    workshop.replace_reply_when(REVOKE, json!({}), &bytes(&unconfirmed_reply()));
    let mut w = on_workshop(&workshop);
    w.until("what Calendar reads there", |rt| {
        changeable(rt) && drawn(rt, "Reads: Work \u{b7} 1")
    });
    click_on(&mut w, CALENDAR, "check");
    let mut open = sample("list.none");
    open["result"]["abilities"][0]["withdrawal"] = json!("unconfirmed");
    workshop.replace_reply_when(LIST, json!({}), &bytes(&open));
    save_by_keys(&mut w);
    w.until("Calendar's line", |rt| drawn(rt, WORDS));
    w.until("the list read after it", |_| workshop.answered(LIST) == 2);
    w.idle();
    assert!(!closed(&w.rt), "the page closed over the line");
    assert!(drawn(&w.rt, WORDS) && drawn(&w.rt, "0 of 3 on"));
    assert!(!drawn(&w.rt, "stays on"));
    assert_eq!(note(&w), None);

    click_on(&mut w, CALENDAR, "check-again");
    w.until("the list read once more", |_| workshop.answered(LIST) == 3);
    w.idle();
    assert_eq!(
        reads(&workshop, LIST),
        vec![pinned_params("list.request", &agent); 3]
    );
    assert!(drawn(&w.rt, WORDS));

    workshop.replace_reply_when(LIST, json!({}), &bytes(&sample("list.none")));
    w.rt.frame(15.);
    w.until("the line gone by itself", |rt| !drawn(rt, WORDS));
    w.idle();
    assert_eq!(workshop.answered(LIST), 4);
    assert_eq!(
        writes(&workshop, REVOKE),
        [pinned_params("revoke.request", &agent)]
    );
    nothing_here(&w);
}
