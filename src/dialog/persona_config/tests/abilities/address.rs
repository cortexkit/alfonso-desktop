//! "Mail to one address" in a window: ticking it puts the keyboard in its
//! field, what is typed is sent once as the ability's pick, and a refusal,
//! a list read meanwhile or a full field never takes the text away. The
//! replies are made up (`fixtures/ability-mail-address-made-up`).

use alfonso_core::panes::persona_config::abilities::{Entry, Field};
use rune::{ClipboardContent, Mods};

use super::batch::{save_by_keys, window_with_choices};
use super::unavailable::{refresh, row, shows};
use super::*;
use crate::dialog::details::tests::press;
use crate::dialog::persona_config::address_scenes::{ADDRESS, BILLING, MAIL_ADDRESS, reply};
use crate::dialog::persona_config::typed::field_key;

fn choices_of(ability: &str) -> String {
    match ability {
        MAIL_ADDRESS => reply("choices.ungranted").to_owned(),
        CALENDAR => ability_scenes::reply("choices.ungranted").to_owned(),
        other => panic!("no choices for {other}"),
    }
}

fn address() -> String {
    field_key(&AccessAt::Here, MAIL_ADDRESS, ADDRESS)
}

fn focused(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, |e| e.key.as_deref() == Some(key) && e.focused).is_some()
}

fn type_text(rt: &mut Runtime<App>, words: &str) {
    rt.key(KeyEvent::from(Key::Text(words.into())));
    settle(rt, 3);
}

/// The field as the page has it.
fn field(rt: &Runtime<App>) -> Field {
    match row(rt, MAIL_ADDRESS)
        .lists
        .and_then(|mut lists| lists.remove(0).entry)
    {
        Some(Entry::Field(field)) => field,
        other => panic!("no field: {other:?}"),
    }
}

/// What the field draws, as its editor holds it.
fn drawn(rt: &Runtime<App>) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some(address().as_str())).and_then(|e| e.text)
}

/// Switches the ability on and goes on by the line that asks for the address,
/// which leads into the field; one whose row is still open has it there.
fn turn_on(rt: &mut Runtime<App>, keys: bool) {
    let check = ability_key(MAIL_ADDRESS, "check");
    if keys {
        space(rt, check);
    } else {
        press(rt, &check);
    }
    let page = opened(&rt.state, crate::state::FIRST).expect("the page is open");
    if one_list::is_open(page, MAIL_ADDRESS) {
        wait_for(rt, "the field", |rt| shows(rt, &address()));
        rt.update(|_, tx| crate::ui::focus(tx, address()));
        settle(rt, 3);
    }
    open_row(rt, MAIL_ADDRESS);
    wait_for(rt, "the keyboard in the field", |rt| {
        focused(rt, &address())
    });
}

/// Ticking puts the keyboard in the empty field, where Save waits; then
/// what is typed goes once, in one grant with the text itself and the
/// digest as read, by the keyboard or by a click on Save while the field
/// has the keyboard.
#[test]
fn a_ticked_abilitys_field_takes_the_keyboard_and_its_text_is_sent_once() {
    for keys in [true, false] {
        let answer = json!({"result": {"items": [
            {"ability": MAIL_ADDRESS, "state": "granted"}
        ]}});
        let (mut rt, id, calls, _) =
            window_with_choices(reply("list.none").into(), answer.to_string(), choices_of);
        open_address_page(&mut rt);
        turn_on(&mut rt, keys);
        assert_eq!(note(&rt).as_deref(), Some("Enter an email address first."));
        let _ = crate::gate::take_authorized();
        save_by_keys(&mut rt);
        press(&mut rt, SAVE);
        assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
        assert!(crate::gate::take_authorized().is_empty());
        rt.update(|_, tx| crate::ui::focus(tx, address()));
        settle(&mut rt, 3);

        type_text(&mut rt, &format!(" {BILLING} "));
        assert_eq!(note(&rt).as_deref(), Some("1 change"));
        assert!(text(&rt, &save_with_check()));
        if keys {
            save_by_keys(&mut rt);
        } else {
            press(&mut rt, SAVE);
        }
        wait_for(&mut rt, "the details again", |rt| {
            super::super::page_done(rt)
        });
        settle(&mut rt, 20);
        let digest: Value = serde_json::from_str(reply("choices.ungranted")).unwrap();
        assert_eq!(
            sent(&calls, Op::AbilityAccessGrant),
            [json!({"agent_id": id, "items": [{
                "ability": MAIL_ADDRESS,
                "picks": {"address": [BILLING]},
                "reach_digest": digest["result"]["reach_digest"],
            }]})],
            "keys: {keys}"
        );
        assert_eq!(crate::gate::take_authorized().len(), 1);
    }
}

fn open_address_page(rt: &mut Runtime<App>) {
    open_page_showing(rt, "Mail to one address");
}

#[test]
fn old_address_ability_is_hidden_only_while_mail_is_offered() {
    let (mut rt, _, _, _) =
        window_with_choices(reply("list.none").into(), String::new(), choices_of);
    open_address_page(&mut rt);
    let check = ability_key(MAIL_ADDRESS, "check");
    wait_for(&mut rt, "the old address ability", |rt| shows(rt, &check));
    rt.update(|s, _| s.data.mail.offer(true));
    wait_for(&mut rt, "the old ability to be hidden", |rt| {
        !shows(rt, &check)
    });
    rt.update(|s, _| s.data.mail.offer(false));
    wait_for(&mut rt, "the old ability to return", |rt| shows(rt, &check));
}

/// The other Fonso's name stands under the field, the text stays, and
/// typing on takes the words away. Calendar, turned on in the same save,
/// keeps its tick with nothing said.
#[test]
fn a_taken_address_keeps_the_text_and_its_words_go_when_typing() {
    let (mut rt, id, calls, answers) =
        window_with_choices(reply("list.none").into(), String::new(), choices_of);
    let lin = rt
        .state
        .model
        .agents
        .iter()
        .find(|agent| agent.id != id)
        .map(|agent| (agent.id.clone(), agent.name.clone()))
        .expect("another Fonso");
    answers.borrow_mut().grant = reply("items.address_taken").replace("lin-agent", &lin.0);
    open_address_page(&mut rt);
    space(&mut rt, ability_key(CALENDAR, "check"));
    open_row(&mut rt, CALENDAR);
    wait_for(&mut rt, "Calendar's list", |rt| {
        text(rt, "Calendars it may read")
    });
    space(&mut rt, pick_key(WORK_1));
    turn_on(&mut rt, true);
    type_text(&mut rt, BILLING);
    assert_eq!(note(&rt).as_deref(), Some("2 changes"));
    save_by_keys(&mut rt);
    let words = format!("{} already gets the mail for this address.", lin.1);
    wait_for(&mut rt, "why it was refused", |rt| text(rt, &words));
    settle(&mut rt, 20);
    assert_eq!(field(&rt).text, BILLING);
    assert_eq!(drawn(&rt).as_deref(), Some(BILLING));
    assert_eq!(row(&rt, CALENDAR).refused, None);
    assert_eq!(note(&rt).as_deref(), Some("2 changes"), "nothing was saved");
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
    let node = rt
        .accessibility_tree()
        .nodes
        .into_iter()
        .map(|(_, node)| node)
        .find(|node| node.label() == Some("Email address") && node.invalid().is_some())
        .expect("the field, marked as refused");
    assert_eq!(
        node.description(),
        Some(
            format!("The Fonso gets mail to this address when it arrives in Mail. {words}")
                .as_str()
        )
    );

    assert!(focused(&rt, &address()), "the keyboard stayed");
    type_text(&mut rt, "x");
    assert!(!text(&rt, &words));
    assert_eq!(field(&rt).text, format!("{BILLING}x"));
}

/// A list read, and new choices, that arrive while the person types leave
/// the text and the keyboard; the grant sends the newest digest.
#[test]
fn reads_that_arrive_while_typing_leave_the_text_and_the_keyboard() {
    let digest = Rc::new(RefCell::new("sha256:first".to_owned()));
    let said = digest.clone();
    let (mut rt, id, calls, _) = window_with_choices(
        reply("list.none").into(),
        reply("items.address_taken").into(),
        move |_| {
            let mut read: Value = serde_json::from_str(reply("choices.ungranted")).unwrap();
            read["result"]["reach_digest"] = json!(*said.borrow());
            read.to_string()
        },
    );
    open_address_page(&mut rt);
    turn_on(&mut rt, true);
    type_text(&mut rt, "bill");
    refresh(&mut rt, &calls, &id);
    assert_eq!(drawn(&rt).as_deref(), Some("bill"));
    *digest.borrow_mut() = "sha256:second".into();
    let agent = id.clone();
    rt.update(move |s, _| source::read_choices(&mut s.data, &agent, MAIL_ADDRESS));
    wait_for(&mut rt, "the choices read again", |_| {
        sent(&calls, Op::AbilityAccessChoices).len() == 2
    });
    settle(&mut rt, 5);
    assert!(focused(&rt, &address()));
    type_text(&mut rt, "ing@example.com");
    assert_eq!(drawn(&rt).as_deref(), Some(BILLING));
    save_by_keys(&mut rt);
    wait_for(&mut rt, "the grant", |_| {
        !sent(&calls, Op::AbilityAccessGrant).is_empty()
    });
    let grant = &sent(&calls, Op::AbilityAccessGrant)[0]["items"][0];
    assert_eq!(grant["reach_digest"], "sha256:second");
    assert_eq!(grant["picks"], json!({"address": [BILLING]}));
}

/// A pasted line break is left out, the text ends at the limit in bytes,
/// and unticking the ability empties the field.
#[test]
fn the_field_takes_one_line_up_to_its_limit_and_unticking_empties_it() {
    let (mut rt, _, _, _) =
        window_with_choices(reply("list.none").into(), String::new(), choices_of);
    open_address_page(&mut rt);
    turn_on(&mut rt, true);
    rt.paste_content(ClipboardContent::new("billing@\nexample.com\n"));
    settle(&mut rt, 3);
    assert!(!field(&rt).text.contains(['\n', '\r']));
    for (typed, kept) in [("a", "a".repeat(254)), ("é", "é".repeat(127))] {
        rt.key(KeyEvent {
            key: Key::Text("a".into()),
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        });
        type_text(&mut rt, &typed.repeat(300));
        assert_eq!(field(&rt).text, kept);
        assert_eq!(drawn(&rt), Some(kept));
    }
    space(&mut rt, ability_key(MAIL_ADDRESS, "check"));
    turn_on(&mut rt, true);
    assert_eq!(drawn(&rt).unwrap_or_default(), "");
    type_text(&mut rt, "b");
    assert_eq!(field(&rt).text, "b");
}
