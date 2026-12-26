//! "Mail to one address" for a Fonso held on the workshop: its field takes
//! the keyboard there too, the typed address goes once to the workshop, and
//! a refusal and a closed Mail name that computer. The replies are made up
//! (`fixtures/ability-mail-address-made-up`).

use super::*;
use crate::dialog::persona_config::address_scenes::{ADDRESS, BILLING, MAIL_ADDRESS, reply};

fn made_up(name: &str) -> Vec<u8> {
    reply(name).trim_end().as_bytes().to_vec()
}

/// The window on a workshop that lists the ability as `list` says and
/// answers its choices with `choices`.
fn workshop_with(list: &str, choices: &str) -> (Paired, Arc<Recorder>) {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.none", "choices.ungranted");
    workshop.replace_reply_when(LIST, json!({}), &made_up(list));
    workshop.replace_reply_when(CHOICES, json!({}), &made_up(choices));
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", |rt| checkable(rt, MAIL_ADDRESS));
    (w, workshop)
}

#[test]
fn a_typed_address_goes_once_to_the_workshop_whose_refusal_names_it() {
    let (mut w, workshop) = workshop_with("list.none", "choices.ungranted");
    workshop.replace_reply_when(GRANT, json!({}), &made_up("items.address_taken"));
    space(&mut w, MAIL_ADDRESS);
    let field = row_key(&w, MAIL_ADDRESS, &format!("typed-{ADDRESS}"));
    w.until("the way to its field", |rt| {
        shows(rt, MAIL_ADDRESS, "reads")
    });
    key_on(&mut w, MAIL_ADDRESS, "reads", Key::Enter);
    w.until("the keyboard in the field", |rt| {
        rt.elements()
            .iter()
            .any(|node| node.focused && node.key.as_deref() == Some(field.as_str()))
    });
    w.rt.key(KeyEvent::from(Key::Text(BILLING.into())));
    settle(&mut w.rt, 3);
    assert_eq!(note(&w).as_deref(), Some("1 change"));
    save(&mut w);
    w.until("why it was refused", |rt| {
        drawn(
            rt,
            "Another Fonso on Workshop already gets the mail for this address.",
        )
    });
    w.idle();
    let sent = writes(&workshop, GRANT);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["items"][0]["ability"], MAIL_ADDRESS);
    assert_eq!(sent[0]["items"][0]["picks"], json!({"address": [BILLING]}));
    nothing_here(&w);
}

#[test]
fn a_closed_mail_on_the_workshop_is_said_under_the_ability() {
    let (mut w, _workshop) = workshop_with("list.granted", "choices.not_running");
    w.until("why no mail arrives", |rt| {
        drawn(
            rt,
            "Mail isn\u{2019}t open on Workshop. New mail arrives once it is.",
        )
    });
    nothing_here(&w);
}
