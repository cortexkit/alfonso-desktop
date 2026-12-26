//! Pictures of "Mail to one address" on the Abilities tab, for a Fonso
//! called Cedar held on a paired computer called Studio: just turned on,
//! with the keyboard in its empty field; an address typed; the typed one
//! refused because Lin has it; saved, folded and opened, with nothing wrong
//! and with Mail closed on Studio; and a kind of text this app doesn't
//! know. The lists, choices and refusals are the made-up samples in
//! `fixtures/ability-mail-address-made-up`, since no service has recorded
//! any. Nothing is read or sent.

use std::collections::BTreeMap;

use alfonso_core::panes::persona_config::Tab;
use alfonso_core::panes::persona_config::abilities::ChoicesRead;
use alfonso_core::wire::Op;
use alfonso_core::wire::ability_access::{self, Choices, Listing};

use super::plugin_scenes::held_on;
use super::scenes::{opened, page, plugin_list, show};
use super::typed;
use crate::shown::Shown;
use crate::source::agent_dialogs::persona_config::AccessAt;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("persona-config-address-ticked", ticked),
    ("persona-config-address-typed", typed_in),
    ("persona-config-address-taken", taken),
    ("persona-config-address-saved", saved),
    ("persona-config-address-saved-open", saved_open),
    ("persona-config-address-mail-closed", closed),
    ("persona-config-address-mail-closed-open", closed_open),
    ("persona-config-address-unknown", unknown),
];

pub(crate) const MAIL_ADDRESS: &str = "@cortexkit/ability-mail-address";
/// The key of the one section among what that ability may reach.
pub(crate) const ADDRESS: &str = "address";
pub(crate) const BILLING: &str = "billing@example.com";
const STUDIO: &str = "Studio";

/// The made-up reply `name` of Browser and Computer Use, the module that
/// serves abilities.
pub(crate) fn reply(name: &str) -> &'static str {
    match name {
        "list.none" => {
            include_str!("../../../fixtures/ability-mail-address-made-up/list.none.json")
        }
        "list.granted" => {
            include_str!("../../../fixtures/ability-mail-address-made-up/list.granted.json")
        }
        "choices.ungranted" => {
            include_str!("../../../fixtures/ability-mail-address-made-up/choices.ungranted.json")
        }
        "choices.granted" => {
            include_str!("../../../fixtures/ability-mail-address-made-up/choices.granted.json")
        }
        "choices.not_running" => {
            include_str!("../../../fixtures/ability-mail-address-made-up/choices.not_running.json")
        }
        "choices.unknown_kind" => {
            include_str!("../../../fixtures/ability-mail-address-made-up/choices.unknown_kind.json")
        }
        "address_invalid" => {
            include_str!("../../../fixtures/ability-mail-address-made-up/address_invalid.json")
        }
        "address_taken" => {
            include_str!("../../../fixtures/ability-mail-address-made-up/address_taken.json")
        }
        "items.address_taken" => {
            include_str!("../../../fixtures/ability-mail-address-made-up/items.address_taken.json")
        }
        other => panic!("no made-up sample {other}"),
    }
}

fn listing(name: &str) -> Listing {
    ability_access::listing(reply(name).as_bytes()).expect("the made-up list decodes")
}

fn choices(name: &str) -> Choices {
    ability_access::chosen(reply(name).as_bytes()).expect("the made-up choices decode")
}

/// Cedar's page on the Abilities tab, held on Studio, which lists `list`
/// and reads `held` as what the address ability may reach. Lin is another
/// Fonso this app knows, whose id it returns.
fn there(s: &mut App, list: &str, held: &str) -> (AccessAt, String) {
    let id = page(s, "fresh");
    let mut lin = String::new();
    for agent in &mut s.model.agents {
        if agent.id == id {
            agent.name = "Cedar".into();
        } else if lin.is_empty() {
            agent.name = "Lin".into();
            lin.clone_from(&agent.id);
        }
    }
    let at = held_on(s, &id, STUDIO, plugin_list("granted")).expect("the picture's Studio");
    let (listed, read) = (listing(list), choices(held));
    let place = at.clone();
    Shown::apply(&mut s.data.configurations, |configurations| {
        let held = BTreeMap::from([(MAIL_ADDRESS.to_owned(), ChoicesRead::Read(read))]);
        configurations.set_abilities_at(&id, place, Ok(listed), held);
        true
    });
    opened(s).abilities_at = at.clone();
    show(s, Tab::Abilities);
    (at, lin)
}

/// Turned on in the draft, with the keyboard in the field, which holds
/// `text`.
fn with_text(s: &mut App, text: &str) -> String {
    let (at, lin) = there(s, "list.none", "choices.ungranted");
    let list = listing("list.none").abilities;
    let read = choices("choices.ungranted");
    let draft = &mut opened(s).abilities;
    draft.toggle(&list, MAIL_ADDRESS);
    draft.enter(&list, MAIL_ADDRESS, &read, ADDRESS, text);
    let window = s.windows.first_id();
    typed::focus_for_picture(s, window, (MAIL_ADDRESS, ADDRESS), &at);
    lin
}

fn ticked(s: &mut App) {
    with_text(s, "");
}

fn typed_in(s: &mut App) {
    with_text(s, BILLING);
}

/// Saved, and Studio answered that Lin gets the mail for the address.
fn taken(s: &mut App) {
    let lin = with_text(s, BILLING);
    let list = listing("list.none").abilities;
    let held = BTreeMap::from([(
        MAIL_ADDRESS.to_owned(),
        ChoicesRead::Read(choices("choices.ungranted")),
    )]);
    let changes = opened(s)
        .abilities
        .changes(&super::ability_scenes::over(&list, &held));
    let answer = reply("address_taken").replace("lin-agent", &lin);
    let refused = ability_access::switched(Op::AbilityAccessGrant, answer.as_bytes());
    let draft = &mut opened(s).abilities;
    draft.start(&changes);
    for change in &changes {
        draft.finish_after(change, refused.clone(), 0);
    }
}

fn saved(s: &mut App) {
    there(s, "list.granted", "choices.granted");
}

/// The saved address in its field, opened from what the ability reads.
fn saved_open(s: &mut App) {
    saved(s);
    open(s);
}

/// Mail is closed on Studio, so nothing arrives now.
fn closed(s: &mut App) {
    there(s, "list.granted", "choices.not_running");
}

fn closed_open(s: &mut App) {
    closed(s);
    open(s);
}

fn open(s: &mut App) {
    let list = listing("list.granted").abilities;
    super::ability_scenes::open_row(s, &list, MAIL_ADDRESS);
}

/// The choices take a kind of text newer than this app.
fn unknown(s: &mut App) {
    there(s, "list.none", "choices.unknown_kind");
    let list = listing("list.none").abilities;
    opened(s).abilities.toggle(&list, MAIL_ADDRESS);
}
