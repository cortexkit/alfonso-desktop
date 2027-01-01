//! The Abilities tab in a window when Browser and Computer Use's list gives
//! `grant_items`, as the pre-tag samples in
//! `fixtures/ability-access-v1` and
//! `fixtures/ability-access-grant-items-v1-pre3` record it: every grant
//! of a Save goes in one `ability_access.grant` naming them all, in the
//! list's order, under one press and one check, and the answer applies to
//! the whole batch; too many grants, or a limit this app can't
//! read, send nothing; and a press drawn under another limit does nothing.
//! An older list still sends one grant for each, as before.

use alfonso_core::panes::persona_config::Check;
use alfonso_core::panes::persona_config::abilities::Asked;
use alfonso_core::wire::ability_access::{GrantItems, Refusal};
use rune::Mods;

use super::unavailable::{pick_of, reads_of, refresh, row, shows};
use super::*;
use crate::dialog::details::tests::press;
use crate::dialog::persona_config::grant_samples as samples;

const CONTACTS: &str = "@cortexkit/ability-contacts";
const REMINDERS: &str = "@cortexkit/ability-reminders";
/// The one option the stand-in's choices offer Contacts and Reminders.
const FAMILY: &str = "g-family";
const SHOPPING: &str = "s28a7eb3f1073a3efbf2456b9";
const CONTACTS_DIGEST: &str = "sha256:contacts";
const REMINDERS_DIGEST: &str =
    "sha256:f748c13841eb8418d14ee59627008a50039d5620b7ac3b2b5d4b884b72aa249a";
/// The ability the grant-items samples name that this list doesn't have.
const NOTES: &str = "@example/ability-notes";

/// A pre-tag sample, as Browser and Computer Use sends it.
fn pretag(name: &str) -> &'static str {
    let text = match name {
        "list.none" => include_str!(
            "../../../../../fixtures/ability-access-v1/management/list.none.reply.json"
        ),
        "list.granted" => include_str!(
            "../../../../../fixtures/ability-access-v1/management/list.granted.reply.json"
        ),
        "accepted" => include_str!(
            "../../../../../fixtures/ability-access-grant-items-v1-pre3/accepted.reply.json"
        ),
        "invalid-item" => include_str!(
            "../../../../../fixtures/ability-access-grant-items-v1-pre3/invalid-item.reply.json"
        ),
        "declined" => include_str!(
            "../../../../../fixtures/ability-access-grant-items-v1-pre3/declined.reply.json"
        ),
        other => panic!("no pre-tag sample {other}"),
    };
    text.trim_end()
}

/// The sample answer `name` to a grant of several, for the abilities this
/// list has: Contacts stands where the sample names Notes.
fn answer(name: &str) -> String {
    let mut value: Value = serde_json::from_str(pretag(name)).expect("the sample is JSON");
    if let Some(items) = value["result"]["items"].as_array_mut() {
        for item in items {
            if item["ability"] == NOTES {
                item["ability"] = json!(CONTACTS);
            }
        }
    }
    value.to_string()
}

/// The same answer without `ability`'s item.
fn answer_without(name: &str, ability: &str) -> String {
    let mut value: Value = serde_json::from_str(&answer(name)).expect("the answer is JSON");
    value["result"]["items"]
        .as_array_mut()
        .expect("the answer's items")
        .retain(|item| item["ability"] != ability);
    value.to_string()
}

/// The pre-tag list `name` with its `grant_items` replaced by `said`.
fn list_saying(name: &str, said: Value) -> String {
    let mut list: Value = serde_json::from_str(pretag(name)).expect("the list is JSON");
    list["result"]["grant_items"] = said;
    list.to_string()
}

/// What each ability may reach: Calendar as pinned; Contacts and Reminders
/// shaped as Calendar's, each offering one option under the same list key.
fn choices_of(ability: &str) -> String {
    let calendar = ability_scenes::reply("choices.ungranted").trim_end();
    let (title, option, digest) = match ability {
        CALENDAR => return calendar.to_owned(),
        CONTACTS => ("Contacts", FAMILY, CONTACTS_DIGEST),
        REMINDERS => ("Reminders", SHOPPING, REMINDERS_DIGEST),
        other => panic!("no choices for {other}"),
    };
    let mut value: Value = serde_json::from_str(calendar).expect("the choices are JSON");
    let result = &mut value["result"];
    result["ability"] = json!(ability);
    result["title"] = json!(title);
    result["reach_digest"] = json!(digest);
    result["sections"][0]["options"] = json!([{"id": option, "label": "Home"}]);
    value.to_string()
}

/// What the stand-in for Browser and Computer Use answers the list and
/// every grant with, which a test changes as it goes.
pub(super) struct Answers {
    list: String,
    pub(super) grant: String,
    lose_grant: bool,
}

pub(super) type Held = Rc<RefCell<Answers>>;

/// The details of the sample Alfonso, open, with the stand-in answering
/// the list with `list`, each ability's choices with its own, each grant
/// with `grant` and each revoke as pinned.
fn window_with(list: String, grant: String) -> (Runtime<App>, String, Calls, Held) {
    window_with_choices(list, grant, choices_of)
}

pub(super) fn window_with_choices(
    list: String,
    grant: String,
    choices: impl Fn(&str) -> String + 'static,
) -> (Runtime<App>, String, Calls, Held) {
    let (mut rt, id, calls) = crate::dialog::details::tests::window();
    let seen = calls.clone();
    let answers = Held::new(RefCell::new(Answers {
        list,
        grant,
        lose_grant: false,
    }));
    let held = answers.clone();
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = match op {
                Op::AbilityAccessList => held.borrow().list.clone(),
                Op::AbilityAccessChoices => choices(params["ability"].as_str().unwrap_or_default()),
                Op::AbilityAccessGrant if held.borrow().lose_grant => {
                    seen.borrow_mut().push((op, params));
                    return Err(subc_client_rs::CallError::NotSent(
                        std::io::Error::other("answer lost").into(),
                    ));
                }
                Op::AbilityAccessGrant => held.borrow().grant.clone(),
                Op::AbilityAccessRevoke => ability_scenes::reply("revoke").trim_end().to_owned(),
                Op::PluginAccessList => {
                    seen.borrow_mut().push((op, params));
                    return Ok(scenes::plugins_reply("granted").to_string().into_bytes());
                }
                _ => return default_reply(&seen, op, params),
            };
            seen.borrow_mut().push((op, params));
            Ok(reply.into_bytes())
        }));
    });
    show(&mut rt, &id);
    (rt, id, calls, answers)
}

/// Ticks `ability` on and picks `option` in its list.
fn turn_on(rt: &mut Runtime<App>, ability: &str, option: &str) {
    space(rt, ability_key(ability, "check"));
    open_row(rt, ability);
    wait_for(rt, "its list", |rt| shows(rt, &pick_of(ability, option)));
    space(rt, pick_of(ability, option));
}

#[test]
fn ability_batch_replays_each_recorded_exchange_here() {
    for exchange in samples::EXCHANGES {
        let items = exchange.params("")["items"].as_array().unwrap().clone();
        let offered = items.clone();
        let (mut rt, id, calls, _) = window_with_choices(
            samples::list().to_string(),
            exchange.reply.trim_end().into(),
            move |ability| {
                let item = offered
                    .iter()
                    .find(|item| item["ability"] == ability)
                    .unwrap();
                let template =
                    serde_json::from_str(ability_scenes::reply("choices.ungranted")).unwrap();
                samples::choices(item, template).to_string()
            },
        );
        open_page(&mut rt);
        for item in &items {
            let (ability, key, option) = samples::pick(item);
            space(&mut rt, ability_key(ability, "check"));
            open_row(&mut rt, ability);
            let pick = ability_key(ability, &format!("pick-{key}-{option}"));
            wait_for(&mut rt, "the recorded choice", |rt| shows(rt, &pick));
            space(&mut rt, pick);
        }
        wait_for(&mut rt, "three changes", |rt| {
            note(rt).as_deref() == Some("3 changes")
        });
        assert!(text(&rt, &save_with_check()));
        let _ = crate::gate::take_authorized();
        press(&mut rt, SAVE);
        if let Some((_, title)) = exchange.refused.first() {
            let line = words(&rt, &Refusal::Changed, title, Asked::TurnOn);
            wait_for(&mut rt, "the first refusal", |rt| text(rt, &line));
            if let Some((other, _)) = exchange.refused.get(1) {
                assert_eq!(
                    row(&rt, other).refused.as_deref(),
                    Some("Nothing was saved. Check this one too.")
                );
            }
            wait_for(&mut rt, "the list read again", |_| {
                sent(&calls, Op::AbilityAccessList).len() == 2
            });
            for item in &items {
                let (ability, _, _) = samples::pick(item);
                let row = row(&rt, ability);
                assert_eq!((row.check, row.reads), (Check::On, None));
            }
        } else if exchange.reply.contains("declined") {
            wait_for(&mut rt, "the decline at Save", |rt| {
                note(rt).is_some_and(|note| note.starts_with("Nothing was saved."))
            });
        } else {
            details_again(&mut rt);
        }
        assert_eq!(sent(&calls, Op::AbilityAccessGrant), [exchange.params(&id)]);
        assert_eq!(saves_authorized(), 1);
        exchange.assert_confirmation();
    }
}

#[test]
fn a_lost_ability_batch_is_checked_once_and_never_resent() {
    let list_with_on = |count: usize| {
        let mut list: Value = serde_json::from_str(pretag("list.none")).unwrap();
        for row in list["result"]["abilities"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .take(count)
        {
            row["state"] = json!("granted");
        }
        list.to_string()
    };
    for (after, expected) in [
        (list_with_on(3), None),
        (list_with_on(0), Some("Nothing was saved.")),
        (
            list_with_on(1),
            Some("Couldn\u{2019}t tell whether the changes were saved."),
        ),
        (
            "bad list".into(),
            Some("Couldn\u{2019}t tell whether the changes were saved."),
        ),
    ] {
        let (mut rt, _, calls, answers) =
            window_with(pretag("list.none").into(), answer("accepted"));
        open_page(&mut rt);
        turn_on_three(&mut rt);
        {
            let mut answers = answers.borrow_mut();
            answers.lose_grant = true;
            answers.list.clone_from(&after);
        }
        let _ = crate::gate::take_authorized();
        press(&mut rt, SAVE);
        if let Some(expected) = expected {
            wait_for(&mut rt, "the check result", |rt| text(rt, expected));
        } else {
            details_again(&mut rt);
        }
        assert_eq!(
            sent(&calls, Op::AbilityAccessList).len(),
            2,
            "one read after Save"
        );
        assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
        assert_eq!(saves_authorized(), 1);
        if expected.is_some_and(|note| note.starts_with("It can")) {
            if after == list_with_on(1)
                && let Some(path) = std::env::var_os("ALFONSO_GRANT_PICTURE")
            {
                let mut pictures = crate::screen_tests::gpu::Pictures::sized(1400, 1000);
                rune::render::write_png(
                    std::path::Path::new(&path),
                    1400,
                    1000,
                    &pictures.capture(&mut rt),
                )
                .unwrap();
            }
            answers.borrow_mut().list = list_with_on(3);
            press(&mut rt, "persona-config-check-grant");
            details_again(&mut rt);
            assert_eq!(
                sent(&calls, Op::AbilityAccessList).len(),
                3,
                "Check again reads just once"
            );
            assert_eq!(
                sent(&calls, Op::AbilityAccessGrant).len(),
                1,
                "Check again never writes"
            );
            assert_eq!(saves_authorized(), 0);
        }
    }
}

#[test]
fn waiting_controls_ability_check_after_unknown_save() {
    use crate::test_support::waiting::observe;

    let (mut rt, _, calls, answers) = window_with(pretag("list.none").into(), answer("accepted"));
    open_page(&mut rt);
    turn_on_three(&mut rt);
    {
        let mut answers = answers.borrow_mut();
        answers.lose_grant = true;
        answers.list = "bad list".into();
    }
    press(&mut rt, SAVE);
    let key = "persona-config-check-grant";
    wait_for(&mut rt, "that nobody knows what Save did", |rt| {
        text(rt, "Couldn’t tell whether the changes were saved.")
            && element(rt, |e| e.key.as_deref() == Some(key) && !e.disabled).is_some()
    });
    let reads = sent(&calls, Op::AbilityAccessList).len();
    answers.borrow_mut().list = pretag("list.none").into();
    let release = super::super::hold_configuration(&mut rt, Op::AbilityAccessList);
    rt.update(|_, tx| crate::ui::focus(tx, key));
    settle(&mut rt, 3);
    let seen = observe(
        &mut rt,
        key,
        |_| sent(&calls, Op::AbilityAccessList).len() == reads + 1,
        release,
        |rt| text(rt, "Nothing was saved."),
    );
    let moved = seen.while_waiting_at(&[key, "persona-config-note", "details-discard"]);
    assert!(moved.is_empty(), "{moved:?}");
    assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
    assert_eq!(
        seen.first_and_last_waiting_labels(),
        (Some("Check again"), Some("Checking…"))
    );
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
}

/// Calendar, Contacts and Reminders ticked on, each with its option.
fn turn_on_three(rt: &mut Runtime<App>) {
    turn_on(rt, CALENDAR, WORK_1);
    turn_on(rt, CONTACTS, FAMILY);
    turn_on(rt, REMINDERS, SHOPPING);
}

/// One ability of a grant of several, as the page sends it.
fn item(ability: &str, option: &str, digest: &str) -> Value {
    json!({"ability": ability, "picks": {"calendar": [option]}, "reach_digest": digest})
}

fn three_items() -> [Value; 3] {
    [
        item(CALENDAR, WORK_1, DIGEST),
        item(CONTACTS, FAMILY, CONTACTS_DIGEST),
        item(REMINDERS, SHOPPING, REMINDERS_DIGEST),
    ]
}

fn details_again(rt: &mut Runtime<App>) {
    wait_for(rt, "the details again", super::super::page_done);
}

/// The save chord, Cmd+Return.
pub(super) fn save_by_keys(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(rt, 4);
}

/// How many presses on Save the input gate let through.
fn saves_authorized() -> usize {
    crate::gate::take_authorized()
        .iter()
        .filter(|operation| operation.kind == SAVE_KIND)
        .count()
}

/// A row's refusal in the words this computer's rows use.
fn words(rt: &Runtime<App>, refusal: &Refusal, title: &str, asked: Asked) -> String {
    ability_rules::refusal_words(
        refusal,
        title,
        rt.state.data.this_computer.as_deref(),
        asked,
        Some("calendar"),
    )
}

/// Three abilities turned on go in one grant naming them all in the
/// list's order, under one press whose operation names that grant and the
/// limit the list gave; Save names the check once. Each is saved, the
/// page closes, and nothing is sent again.
#[test]
fn three_abilities_turned_on_go_in_one_grant_under_one_press() {
    let (mut rt, id, calls, _) = window_with(pretag("list.none").into(), answer("accepted"));
    open_page(&mut rt);
    turn_on_three(&mut rt);
    wait_for(&mut rt, "three changes", |rt| {
        note(rt).as_deref() == Some("3 changes")
    });
    assert!(text(&rt, &save_with_check()));
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the grant sent", |_| {
        !sent(&calls, Op::AbilityAccessGrant).is_empty()
    });
    let grant = json!({"agent_id": id, "items": three_items()});
    assert_eq!(
        sent(&calls, Op::AbilityAccessGrant),
        std::slice::from_ref(&grant),
        "one grant naming all three"
    );
    details_again(&mut rt);
    assert!(sent(&calls, Op::AbilityAccessRevoke).is_empty());
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one operation");
    assert_eq!(authorized[0].kind, SAVE_KIND);
    assert_eq!(
        authorized[0].target,
        format!("{:?}", (id.as_str(), GrantItems::Max(16)))
    );
    assert_eq!(
        serde_json::from_str::<Value>(&authorized[0].choice).unwrap(),
        json!([{"method": "ability_access.grant", "params": grant}])
    );
    settle(&mut rt, 20);
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1, "sent again");
}

/// The positive control: an older list, which gives no `grant_items`, has
/// Save send one grant for each ability, in the list's order, as before.
#[test]
fn an_older_list_sends_one_grant_for_each_as_before() {
    let (mut rt, id, calls, _) = window_with(
        ability_scenes::reply("list.none").trim_end().into(),
        ability_scenes::reply("grant").trim_end().into(),
    );
    open_page(&mut rt);
    turn_on(&mut rt, CALENDAR, WORK_1);
    turn_on(&mut rt, REMINDERS, SHOPPING);
    wait_for(&mut rt, "two changes", |rt| {
        note(rt).as_deref() == Some("2 changes")
    });
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    details_again(&mut rt);
    let one = |ability: &str, option: &str, digest: &str| json!({"ability": ability, "agent_id": id, "picks": {"calendar": [option]}, "reach_digest": digest});
    let grants = [
        one(CALENDAR, WORK_1, DIGEST),
        one(REMINDERS, SHOPPING, REMINDERS_DIGEST),
    ];
    assert_eq!(sent(&calls, Op::AbilityAccessGrant), grants);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].target, id);
    assert_eq!(
        serde_json::from_str::<Value>(&authorized[0].choice).unwrap(),
        json!([
            {"method": "ability_access.grant", "params": grants[0]},
            {"method": "ability_access.grant", "params": grants[1]},
        ])
    );
}

/// The whole grant refused for Reminders before any check: only Reminders
/// says why and has its choices read again; Calendar and Contacts keep
/// their ticks with nothing said; nothing was saved or sent again, and
/// Save takes the same three again.
#[test]
fn a_whole_refusal_for_one_ability_keeps_every_change() {
    let (mut rt, _, calls, _) =
        window_with(pretag("list.none").into(), pretag("invalid-item").into());
    open_page(&mut rt);
    turn_on_three(&mut rt);
    let before = reads_of(&calls, [CALENDAR, CONTACTS, REMINDERS]);
    assert_eq!(before, [1, 1, 1]);
    press(&mut rt, SAVE);
    let changed = words(&rt, &Refusal::Changed, "Reminders", Asked::TurnOn);
    wait_for(&mut rt, "Reminders' refusal", |rt| text(rt, &changed));
    wait_for(&mut rt, "three changes again", |rt| {
        note(rt).as_deref() == Some("3 changes")
    });
    settle(&mut rt, 20);
    assert!(page_open(&rt));
    for ability in [CALENDAR, CONTACTS] {
        let row = row(&rt, ability);
        assert_eq!((row.refused, row.check), (None, Check::On), "{ability}");
    }
    assert_eq!(
        reads_of(&calls, [CALENDAR, CONTACTS, REMINDERS]),
        [1, 1, 2],
        "only Reminders' choices read again"
    );
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
    assert!(text(&rt, &save_with_check()), "Save can try again");
}

/// A declined check names no ability, so only the footer explains why.
#[test]
fn a_declined_check_keeps_every_change_and_explains_once() {
    let (mut rt, _, calls, _) = window_with(pretag("list.none").into(), pretag("declined").into());
    open_page(&mut rt);
    turn_on_three(&mut rt);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the refusals", |rt| {
        text(
            rt,
            &format!("Nothing was saved. {}.", computer_check::DID_NOT_COMPLETE),
        )
    });
    settle(&mut rt, 20);
    for ability in [CALENDAR, CONTACTS, REMINDERS] {
        let row = row(&rt, ability);
        assert_eq!((row.check, row.refused), (Check::On, None));
    }
    assert!(page_open(&rt));
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);

    // The words were about the choices that were sent.
    space(&mut rt, ability_key(REMINDERS, "check"));
    settle(&mut rt, 20);
    assert_eq!(row(&rt, REMINDERS).check, Check::Off);
    assert!(!text(
        &rt,
        &format!("Nothing was saved. {}.", computer_check::DID_NOT_COMPLETE)
    ));
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
}

/// An answer whose items come in another order than the grant's says
/// nothing of any ability: none reads as saved, the page stays open and
/// the list is read again.
#[test]
fn an_answer_out_of_order_reports_nothing_saved() {
    let mut reordered: Value = serde_json::from_str(&answer("accepted")).unwrap();
    reordered["result"]["items"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let (mut rt, _, calls, _) = window_with(pretag("list.none").into(), reordered.to_string());
    open_page(&mut rt);
    turn_on_three(&mut rt);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the unreadable answer", |rt| {
        text(rt, "The answer couldn\u{2019}t be read.")
    });
    settle(&mut rt, 20);
    assert!(page_open(&rt), "the page closed as if saved");
    for ability in [CALENDAR, CONTACTS, REMINDERS] {
        assert_eq!(row(&rt, ability).reads, None, "{ability} counted as saved");
    }
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
    assert_eq!(sent(&calls, Op::AbilityAccessList).len(), 2, "read again");
}

/// More grants than the list's limit send nothing, by pointer or by keys:
/// the foot says how many one Save may hold, and every change stays. With
/// one fewer, Save sends the rest in one grant.
#[test]
fn more_grants_than_the_limit_send_nothing_and_keep_the_changes() {
    let (mut rt, id, calls, answers) = window_with(
        list_saying("list.none", json!({"max": 2})),
        answer("accepted"),
    );
    open_page(&mut rt);
    turn_on_three(&mut rt);
    let over = "Turn on or update at most 2 abilities in one save.";
    wait_for(&mut rt, "the limit", |rt| note(rt).as_deref() == Some(over));
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    settle(&mut rt, 4);
    save_by_keys(&mut rt);
    settle(&mut rt, 10);
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
    assert_eq!(saves_authorized(), 0);
    assert!(page_open(&rt));
    for ability in [CALENDAR, CONTACTS, REMINDERS] {
        assert_eq!(row(&rt, ability).check, Check::On, "{ability}");
    }

    space(&mut rt, ability_key(REMINDERS, "check"));
    wait_for(&mut rt, "two changes", |rt| {
        note(rt).as_deref() == Some("2 changes")
    });
    answers.borrow_mut().grant = answer_without("accepted", REMINDERS);
    press(&mut rt, SAVE);
    details_again(&mut rt);
    let [calendar, contacts, _] = three_items();
    assert_eq!(
        sent(&calls, Op::AbilityAccessGrant),
        [json!({"agent_id": id, "items": [calendar, contacts]})]
    );
    let authorized = crate::gate::take_authorized();
    assert_eq!(
        authorized[0].target,
        format!("{:?}", (id.as_str(), GrantItems::Max(2)))
    );
}

/// A list whose `grant_items` is `null` stops a Save that holds a grant,
/// beside a revoke or not, and the foot says why; a Save of the revoke
/// alone still goes, once.
#[test]
fn an_unreadable_limit_stops_a_grant_but_not_a_revoke_alone() {
    let (mut rt, id, calls, _) =
        window_with(list_saying("list.granted", Value::Null), answer("accepted"));
    open_page(&mut rt);
    space(&mut rt, ability_key(CALENDAR, "check"));
    turn_on(&mut rt, REMINDERS, SHOPPING);
    let unreadable = "Can\u{2019}t save. Browser and Computer Use on this computer gave a limit \
                      this app can\u{2019}t read.";
    wait_for(&mut rt, "why nothing is sent", |rt| {
        note(rt).as_deref() == Some(unreadable)
    });
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    settle(&mut rt, 4);
    save_by_keys(&mut rt);
    settle(&mut rt, 10);
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
    assert!(sent(&calls, Op::AbilityAccessRevoke).is_empty());
    assert_eq!(saves_authorized(), 0);
    assert_eq!(row(&rt, REMINDERS).check, Check::On, "the change stays");

    space(&mut rt, ability_key(REMINDERS, "check"));
    wait_for(&mut rt, "the revoke alone", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    press(&mut rt, SAVE);
    details_again(&mut rt);
    assert_eq!(
        sent(&calls, Op::AbilityAccessRevoke),
        [json!({"ability": CALENDAR, "agent_id": id})]
    );
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
    let authorized = crate::gate::take_authorized();
    assert_eq!(
        authorized[0].target,
        format!("{:?}", (id.as_str(), GrantItems::Unreadable))
    );
}

/// A press kept from before the list was read again goes through only
/// while the list says the same of grants of several abilities: with
/// another limit, even one the grant fits, it sends nothing, and a fresh
/// press sends the grant once under the new limit.
#[test]
fn a_press_drawn_under_another_limit_sends_nothing() {
    for relimit in [false, true] {
        let (mut rt, id, calls, answers) = window_with(
            pretag("list.none").into(),
            answer_without("accepted", REMINDERS),
        );
        open_page(&mut rt);
        turn_on(&mut rt, CALENDAR, WORK_1);
        turn_on(&mut rt, CONTACTS, FAMILY);
        wait_for(&mut rt, "two changes", |rt| {
            note(rt).as_deref() == Some("2 changes")
        });
        let kept = crate::dialog::persona_config::save_as_drawn(&rt.state, crate::state::FIRST)
            .expect("Save is drawn");
        let limit = if relimit { 8 } else { 16 };
        answers.borrow_mut().list = list_saying("list.none", json!({"max": limit}));
        refresh(&mut rt, &calls, &id);
        let agent = id.clone();
        wait_for(&mut rt, "the limit read", move |rt| {
            rt.state
                .data
                .configurations
                .of(&agent)
                .and_then(|held| held.grant_items)
                == Some(GrantItems::Max(limit))
        });
        settle(&mut rt, 3);
        let _ = crate::gate::take_authorized();
        rt.update(move |s, tx| kept(s, tx));
        settle(&mut rt, 10);
        if !relimit {
            // The control: nothing changed, so the kept press saves.
            details_again(&mut rt);
            assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
            assert_eq!(saves_authorized(), 1);
            continue;
        }
        assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
        assert_eq!(saves_authorized(), 0);
        assert!(page_open(&rt));
        press(&mut rt, SAVE);
        details_again(&mut rt);
        let [calendar, contacts, _] = three_items();
        assert_eq!(
            sent(&calls, Op::AbilityAccessGrant),
            [json!({"agent_id": id, "items": [calendar, contacts]})]
        );
        let authorized = crate::gate::take_authorized();
        assert_eq!(
            authorized[0].target,
            format!("{:?}", (id.as_str(), GrantItems::Max(8)))
        );
    }
}

/// The sample accepted answer, for the abilities this list has, with
/// Contacts' item replaced by `contacts`.
fn accepted_with_contacts(contacts: Value) -> String {
    let mut value: Value = serde_json::from_str(&answer("accepted")).expect("the answer is JSON");
    for item in value["result"]["items"]
        .as_array_mut()
        .expect("the answer's items")
    {
        if item["ability"] == CONTACTS {
            *item = contacts.clone();
        }
    }
    value.to_string()
}

/// An answer that says `none` for Contacts, a state a grant can't come to,
/// confirms nothing: not even Calendar and Reminders, which it says were
/// granted, count as saved. The footer says the answer couldn't be read, the
/// page stays open, nothing is sent again, and the list is read again.
#[test]
fn an_answer_with_a_state_a_grant_cant_reach_confirms_no_row() {
    let contacts = json!({"ability": CONTACTS, "state": "none"});
    let (mut rt, _, calls, _) =
        window_with(pretag("list.none").into(), accepted_with_contacts(contacts));
    open_page(&mut rt);
    turn_on_three(&mut rt);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the list read again", |_| {
        sent(&calls, Op::AbilityAccessList).len() == 2
    });
    settle(&mut rt, 20);
    assert!(page_open(&rt), "the page closed as if saved");
    assert!(text(&rt, "The answer couldn\u{2019}t be read."));
    for ability in [CALENDAR, CONTACTS, REMINDERS] {
        assert_eq!(row(&rt, ability).reads, None, "{ability} counted as saved");
    }
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
}
