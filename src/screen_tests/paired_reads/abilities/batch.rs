//! Save's ability grants for a Fonso on the workshop, whose Browser and
//! Computer Use's list gives `grant_items`, as the pre-tag samples in
//! `fixtures/ability-access-pretag-b56a756c` and
//! `fixtures/ability-access-grant-items-v1-pre3` record it: every grant
//! goes to the workshop in one `ability_access.grant` naming them all,
//! under one press; the answer applies to the whole grant; too
//! many grants, or a limit this app can't read, send nothing; and a press
//! held while the workshop's limit changes sends nothing at all. Nothing
//! is asked of this computer. An older workshop's list still has each
//! grant go alone, as `changes.rs` shows.

use alfonso_core::wire::ability_access::GrantItems;
use alfonso_core::wire::conn::{PairedError, PairedFailure};

use super::*;
use crate::dialog::persona_config::grant_samples as samples;
use crate::source::agent_dialogs::persona_config::read_abilities_again;

const REMINDERS: &str = "@cortexkit/ability-reminders";
/// The ability the grant-items samples name that the workshop's list
/// doesn't have.
const NOTES: &str = "@example/ability-notes";
/// The one option the workshop's choices offer Contacts and Reminders.
const FAMILY: &str = "g-family";
const SHOPPING: &str = "s28a7eb3f1073a3efbf2456b9";
const DIGEST: &str = "sha256:c908b2c2651bcb32947090fee432bee84a4eb56845818b7fe41d2c3e5a65b52c";
const CONTACTS_DIGEST: &str = "sha256:contacts";
const REMINDERS_DIGEST: &str =
    "sha256:f748c13841eb8418d14ee59627008a50039d5620b7ac3b2b5d4b884b72aa249a";

/// A pre-tag sample, as JSON.
fn pretag(name: &str) -> Value {
    json_of(match name {
        "list.none" => include_str!(
            "../../../../fixtures/ability-access-pretag-b56a756c/management/list.none.reply.json"
        ),
        "list.granted" => include_str!(
            "../../../../fixtures/ability-access-pretag-b56a756c/management/list.granted.reply.json"
        ),
        "accepted" => include_str!(
            "../../../../fixtures/ability-access-grant-items-v1-pre3/accepted.reply.json"
        ),
        other => panic!("no pre-tag sample {other}"),
    })
}

/// The sample answer `name` to a grant of several, for the abilities the
/// workshop lists: Contacts stands where the sample names Notes.
fn answer(name: &str) -> Value {
    let mut value = pretag(name);
    for item in value["result"]["items"]
        .as_array_mut()
        .expect("the answer's items")
    {
        if item["ability"] == NOTES {
            item["ability"] = json!(CONTACTS);
        }
    }
    value
}

/// The pre-tag list `name` with its `grant_items` replaced by `said`.
fn list_saying(name: &str, said: Value) -> Value {
    let mut list = pretag(name);
    list["result"]["grant_items"] = said;
    list
}

/// What `ability` may reach on the workshop: Calendar as pinned; Contacts
/// and Reminders shaped as Calendar's, each with one option under the
/// same list key.
fn choices_of(ability: &str) -> Value {
    let mut value = sample("choices.ungranted");
    let (title, option, digest) = match ability {
        CALENDAR => return value,
        CONTACTS => ("Contacts", FAMILY, CONTACTS_DIGEST),
        REMINDERS => ("Reminders", SHOPPING, REMINDERS_DIGEST),
        other => panic!("no choices for {other}"),
    };
    let result = &mut value["result"];
    result["ability"] = json!(ability);
    result["title"] = json!(title);
    result["reach_digest"] = json!(digest);
    result["sections"][0]["options"] = json!([{"id": option, "label": "Home"}]);
    value
}

/// A workshop holding `agent` that shares the Abilities tab's operations,
/// lists `list`, answers each ability's choices with its own and every
/// grant with `grant`.
fn workshop_with(agent: &str, list: &Value, grant: &Value) -> Arc<Recorder> {
    let recorder = computer(&[agent]);
    recorder
        .reply("agent.configuration", bytes(&configuration()))
        .reply(LIST, bytes(list));
    for ability in [CALENDAR, CONTACTS, REMINDERS] {
        recorder.reply_when(
            CHOICES,
            json!({"ability": ability}),
            bytes(&choices_of(ability)),
        );
    }
    recorder
        .reply(GRANT, bytes(grant))
        .reply(REVOKE, bytes(&sample("revoke.reply")));
    recorder.offer(&ABILITIES);
    recorder
}

/// Ticks `ability` on by key and picks `option` in its list.
fn turn_on(w: &mut Paired, ability: &str, option: &str) {
    space(w, ability);
    let pick = format!("pick-calendar-{option}");
    w.until("its list", |rt| shows(rt, ability, &pick));
    key_on(w, ability, &pick, Key::Text(" ".into()));
}

fn turn_on_three(w: &mut Paired) {
    turn_on(w, CALENDAR, WORK_1);
    turn_on(w, CONTACTS, FAMILY);
    turn_on(w, REMINDERS, SHOPPING);
}

#[test]
fn ability_batch_replays_each_recorded_exchange_on_the_workshop() {
    for exchange in samples::EXCHANGES {
        let agent = focus_agent();
        let params = exchange.params(&agent);
        let items = params["items"].as_array().unwrap();
        let workshop = computer(&[&agent]);
        workshop
            .reply("agent.configuration", bytes(&configuration()))
            .reply(LIST, bytes(&samples::list()))
            .reply(GRANT, exchange.reply.trim_end().as_bytes());
        workshop.offer(&ABILITIES);
        for item in items {
            let (ability, _, _) = samples::pick(item);
            workshop.reply_when(
                CHOICES,
                json!({"ability": ability}),
                bytes(&samples::choices(item, sample("choices.ungranted"))),
            );
        }
        let mut w = on_workshop(&workshop);
        w.until("the workshop's abilities", changeable);
        for item in items {
            let (ability, key, option) = samples::pick(item);
            space(&mut w, ability);
            let pick = format!("pick-{key}-{option}");
            w.until("the recorded choice", |rt| shows(rt, ability, &pick));
            key_on(&mut w, ability, &pick, Key::Text(" ".into()));
        }
        assert_eq!(note(&w).as_deref(), Some("3 changes"));
        crate::gate::take_authorized();
        save(&mut w);
        if let Some((_, title)) = exchange.refused.first() {
            let line = format!(
                "{title}\u{2019}s choices changed on Workshop. The page shows the new list; choose again."
            );
            w.until("the refusal beside the first ability", |rt| {
                drawn(rt, &line)
            });
            if exchange.refused.len() > 1 {
                assert!(drawn(&w.rt, "Nothing was saved. Check this one too."));
            }
            w.until("the list read again", |_| workshop.answered(LIST) == 2);
            let held = w.rt.state.data.configurations.of(&agent).unwrap();
            assert!(
                held.abilities
                    .as_ref()
                    .unwrap()
                    .iter()
                    .all(|row| row.state == alfonso_core::wire::ability_access::State::None),
                "nothing was saved"
            );
        } else if exchange.reply.contains("declined") {
            w.until("the decline at Save", |rt| {
                drawn(
                    rt,
                    &format!(
                        "Nothing was saved. {}.",
                        alfonso_core::panes::computer_check::DID_NOT_COMPLETE
                    ),
                )
            });
        } else {
            w.until("the page closed", closed);
        }
        assert_eq!(writes(&workshop, GRANT), [params]);
        assert_eq!(saves_authorized(), 1);
        exchange.assert_confirmation();
        nothing_here(&w);
    }
}

#[test]
fn a_lost_ability_batch_is_checked_on_the_workshop_only() {
    let after = |count: usize| {
        let mut list = pretag("list.none");
        for row in list["result"]["abilities"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .take(count)
        {
            row["state"] = json!("granted");
        }
        bytes(&list)
    };
    for (count, expected) in [
        (3, None),
        (0, Some("Nothing was saved.")),
        (
            1,
            Some("Couldn\u{2019}t tell whether the changes were saved."),
        ),
    ] {
        let agent = focus_agent();
        let workshop = workshop_with(&agent, &pretag("list.none"), &answer("accepted"));
        let mut w = on_workshop(&workshop);
        w.until("the workshop's abilities", changeable);
        turn_on_three(&mut w);
        workshop.replace_answer(
            GRANT,
            json!({}),
            Err(PairedError::Failed(PairedFailure::TimedOut)),
        );
        workshop.replace_reply_when(LIST, json!({}), &after(count));
        save(&mut w);
        if let Some(expected) = expected {
            w.until("the check result", |rt| drawn(rt, expected));
        } else {
            w.until("the page closed", closed);
        }
        assert_eq!(workshop.answered(LIST), 2);
        assert_eq!(writes(&workshop, GRANT).len(), 1);
        if count == 1 {
            workshop.replace_reply_when(LIST, json!({}), &after(3));
            let check = rect_of(&w.rt, "persona-config-check-grant").expect("Check again is drawn");
            click(&mut w.rt, check);
            w.until("the page closed", closed);
            assert_eq!(workshop.answered(LIST), 3);
            assert_eq!(writes(&workshop, GRANT).len(), 1);
        }
        nothing_here(&w);
    }
}

fn item(ability: &str, option: &str, digest: &str) -> Value {
    json!({"ability": ability, "picks": {"calendar": [option]}, "reach_digest": digest})
}

/// Three abilities turned on go to the workshop in one grant naming them
/// all in the list's order, once, under one press that names the link,
/// the offers and the limit the workshop's list gave. Each is saved and
/// the page closes; nothing is asked of this computer.
#[test]
fn three_grants_go_to_the_workshop_in_one_grant_under_one_press() {
    let agent = focus_agent();
    let workshop = workshop_with(&agent, &pretag("list.none"), &answer("accepted"));
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", changeable);
    turn_on_three(&mut w);
    assert_eq!(note(&w).as_deref(), Some("3 changes"));
    let Some(AccessAt::Paired(over)) = at(&w) else {
        panic!("the workshop's abilities")
    };
    crate::gate::take_authorized();
    save(&mut w);
    w.until("the grant on the workshop", |_| {
        workshop.answered(GRANT) > 0
    });
    w.idle();
    let grant = json!({
        "agent_id": agent,
        "items": [
            item(CALENDAR, WORK_1, DIGEST),
            item(CONTACTS, FAMILY, CONTACTS_DIGEST),
            item(REMINDERS, SHOPPING, REMINDERS_DIGEST),
        ],
    });
    assert_eq!(
        writes(&workshop, GRANT),
        std::slice::from_ref(&grant),
        "one grant naming all three"
    );
    w.until("the page closed", closed);
    w.idle();
    assert_eq!(writes(&workshop, GRANT).len(), 1, "sent again");
    assert!(writes(&workshop, REVOKE).is_empty());
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one operation");
    assert_eq!(authorized[0].kind, SAVE_KIND);
    let target = &authorized[0].target;
    for part in [
        WORKSHOP.to_owned(),
        format!("{}, {}", over.link, over.offers),
        format!("{:?}", GrantItems::Max(16)),
    ] {
        assert!(target.contains(&part), "{part} in {target}");
    }
    let calls: Value = serde_json::from_str(&authorized[0].choice).unwrap();
    assert_eq!(calls, json!([{"method": GRANT, "params": grant}]));
    nothing_here(&w);
}

/// An answer whose items come in another order than the grant's reports
/// nothing saved on the workshop: the footer says the answer couldn't be
/// read, and the page stays open.
#[test]
fn an_answer_out_of_order_from_the_workshop_reports_nothing_saved() {
    let agent = focus_agent();
    let mut reordered = answer("accepted");
    reordered["result"]["items"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let workshop = workshop_with(&agent, &pretag("list.none"), &reordered);
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", changeable);
    turn_on_three(&mut w);
    save(&mut w);
    w.until("the unreadable answer", |rt| {
        drawn(rt, "The answer couldn\u{2019}t be read.")
    });
    w.idle();
    assert!(!closed(&w.rt), "the page closed as if saved");
    assert_eq!(writes(&workshop, GRANT).len(), 1);
    nothing_here(&w);
}

/// More grants than the workshop's limit send nothing there, by pointer
/// or by keys; the foot says how many one Save may hold.
#[test]
fn more_grants_than_the_workshops_limit_send_nothing() {
    let agent = focus_agent();
    let list = list_saying("list.none", json!({"max": 2}));
    let workshop = workshop_with(&agent, &list, &answer("accepted"));
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", changeable);
    turn_on_three(&mut w);
    assert_eq!(
        note(&w).as_deref(),
        Some("Turn on or update at most 2 abilities in one save.")
    );
    crate::gate::take_authorized();
    save(&mut w);
    save_by_keys(&mut w);
    w.idle();
    assert_eq!(saves_authorized(), 0);
    assert!(writes(&workshop, GRANT).is_empty());
    assert!(!closed(&w.rt));
    nothing_here(&w);
}

/// A workshop whose list gives a `null` limit gets no Save that holds a
/// grant, and the foot names the workshop; turning a saved grant off
/// alone still goes there, once.
#[test]
fn an_unreadable_limit_on_the_workshop_stops_a_grant_but_not_a_revoke_alone() {
    let agent = focus_agent();
    let list = list_saying("list.granted", Value::Null);
    let workshop = workshop_with(&agent, &list, &answer("accepted"));
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", changeable);
    space(&mut w, CALENDAR);
    turn_on(&mut w, REMINDERS, SHOPPING);
    assert_eq!(
        note(&w).as_deref(),
        Some(
            "Can\u{2019}t save. Browser and Computer Use on Workshop gave a limit this app \
             can\u{2019}t read."
        )
    );
    crate::gate::take_authorized();
    save(&mut w);
    save_by_keys(&mut w);
    w.idle();
    assert_eq!(saves_authorized(), 0);
    assert!(writes(&workshop, GRANT).is_empty() && writes(&workshop, REVOKE).is_empty());

    space(&mut w, REMINDERS);
    assert_eq!(note(&w).as_deref(), Some("1 change"));
    save(&mut w);
    w.until("the revoke on the workshop", |_| {
        workshop.answered(REVOKE) > 0
    });
    w.until("the page closed", closed);
    w.idle();
    assert_eq!(
        writes(&workshop, REVOKE),
        [pinned_params("revoke.request", &agent)]
    );
    assert!(writes(&workshop, GRANT).is_empty());
    nothing_here(&w);
}

/// The workshop's list is read again while a pointer holds Save, giving
/// another limit that the grant still fits: the release sends nothing. A
/// fresh press sends the grant once, naming the new limit.
#[test]
fn a_held_save_sends_nothing_once_the_workshops_limit_changed() {
    let agent = focus_agent();
    let mut accepted = answer("accepted");
    accepted["result"]["items"]
        .as_array_mut()
        .unwrap()
        .retain(|item| item["ability"] != REMINDERS);
    let workshop = workshop_with(&agent, &pretag("list.none"), &accepted);
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", changeable);
    turn_on(&mut w, CALENDAR, WORK_1);
    turn_on(&mut w, CONTACTS, FAMILY);
    assert_eq!(note(&w).as_deref(), Some("2 changes"));
    let relimited = list_saying("list.none", json!({"max": 8}));
    workshop.replace_reply_when(LIST, json!({}), &bytes(&relimited));
    crate::gate::take_authorized();
    let (x, y) = over_save(&mut w);
    w.rt.pointer_down(x, y);
    let asked = agent.clone();
    w.rt.update(move |s, _| read_abilities_again(&mut s.data, &asked));
    let held = agent.clone();
    w.until("the new limit", move |rt| {
        rt.state
            .data
            .configurations
            .of(&held)
            .and_then(|followed| followed.grant_items)
            == Some(GrantItems::Max(8))
    });
    w.rt.pointer_up(x, y);
    w.idle();
    assert_eq!(saves_authorized(), 0, "the held press went through");
    assert!(writes(&workshop, GRANT).is_empty());
    save(&mut w);
    w.until("the grant", |_| workshop.answered(GRANT) > 0);
    w.until("the page closed", closed);
    w.idle();
    assert_eq!(
        writes(&workshop, GRANT),
        [json!({
            "agent_id": agent,
            "items": [item(CALENDAR, WORK_1, DIGEST), item(CONTACTS, FAMILY, CONTACTS_DIGEST)],
        })]
    );
    let authorized = crate::gate::take_authorized();
    assert!(
        authorized[0]
            .target
            .contains(&format!("{:?}", GrantItems::Max(8))),
        "{}",
        authorized[0].target
    );
    nothing_here(&w);
}
