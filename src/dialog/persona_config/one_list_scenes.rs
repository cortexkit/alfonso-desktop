//! What the pictures of the one list of services and abilities show, over the
//! page of abilities that the details' own pictures set up: rows open in
//! place, one of them switched off; one switched on with something left to
//! choose; a list long enough for its search; a refused Save; long words; and
//! nothing installed. The lists and choices are recorded answers of Service
//! Connections and of Browser and Computer Use, with more rows made after them.
//! Nothing is read or sent.

use std::collections::BTreeMap;

use alfonso_core::panes::lasting::{Computers, Sentence, Who};
use alfonso_core::panes::permissions::everywhere::asked::{Asked, Shown};
use alfonso_core::panes::persona_config::abilities::ChoicesRead;
use alfonso_core::panes::persona_config::plugins::Servers;
use alfonso_core::permission_sign::Action;
use alfonso_core::wire::ability_access::{self, Ability};
use alfonso_core::wire::plugin_access::{Access, Refusal, State};
use rune::Tx;
use serde_json::{Value, json};

use super::ability_scenes::{CALENDAR, over, reply};
use super::one_list::{Kind, open_for_picture, type_for_picture};
use super::scenes::{hold_plugins, opened, plugin_list};
use super::{AccessAt, toggle_ability, toggle_plugin};
use crate::dialog::permission_confirm;
use crate::panes::catalog::sample_logos;
use crate::shown;
use crate::state::{App, SCENE};

pub(in crate::dialog) mod mail_limit;

const CONTACTS: &str = "@cortexkit/ability-contacts";
const DRIVE: &str = "@cortexkit/plugin-drive";

fn agent(s: &mut App) -> String {
    opened(s).agent.clone().expect("the page is a Fonso's")
}

/// The choices of Calendar as it is on, and of Contacts while it is off.
fn choices() -> BTreeMap<String, ChoicesRead> {
    let read = |body: &str| {
        ChoicesRead::Read(ability_access::chosen(body.as_bytes()).expect("the choices decode"))
    };
    let mut contacts: Value = serde_json::from_str(reply("choices.ungranted")).unwrap();
    contacts["result"]["ability"] = json!(CONTACTS);
    contacts["result"]["title"] = json!("Contacts");
    let list = &mut contacts["result"]["sections"][0];
    list["key"] = json!("group");
    list["item_noun"] = json!("group");
    list["label"] = json!("Groups it may read");
    list["options"][0]["label"] = json!("Suppliers");
    list["options"][1]["label"] = json!("Customers");
    BTreeMap::from([
        (CALENDAR.to_owned(), read(reply("choices.granted"))),
        (CONTACTS.to_owned(), read(&contacts.to_string())),
    ])
}

/// Holds the recorded list of abilities, with Calendar on, once `change` has
/// had its rows.
fn hold(s: &mut App, change: impl FnOnce(&mut Vec<Value>)) -> Vec<Ability> {
    let mut list: Value = serde_json::from_str(reply("list.granted")).unwrap();
    change(list["result"]["abilities"].as_array_mut().unwrap());
    let list = ability_access::listed(list.to_string().as_bytes()).expect("the list decodes");
    let agent = agent(s);
    shown::Shown::apply(&mut s.data.configurations, |held| {
        held.set_abilities(&agent, Ok(list.clone()), choices());
        true
    });
    list
}

fn switch(s: &mut App, ability: &str) {
    toggle_ability(s, ability, &AccessAt::Here, &mut Tx::default());
}

fn unfold(s: &mut App, kind: Kind, id: &str) {
    let window = s.windows.id_of(SCENE);
    open_for_picture(s, window, (kind, id.to_owned()));
    if kind == Kind::Own {
        let id = (kind, id.to_owned());
        super::one_list::shows_lists(s, &id, &AccessAt::Here, &mut Tx::default());
    }
}

/// Google Drive and Calendar open, both on.
pub(in crate::dialog) fn open(s: &mut App) {
    hold(s, |_| {});
    unfold(s, Kind::Service, DRIVE);
    unfold(s, Kind::Own, CALENDAR);
}

/// Calendar open and switched off, Contacts switched on with its groups still
/// to be chosen, and Google Drive switched off.
pub(in crate::dialog) fn switched(s: &mut App) {
    hold(s, |_| {});
    unfold(s, Kind::Own, CALENDAR);
    switch(s, CALENDAR);
    switch(s, CONTACTS);
    toggle_plugin(s, DRIVE, &AccessAt::Here, &mut Tx::default());
}

/// More than twelve rows, with the search over them.
pub(in crate::dialog) fn many(s: &mut App) {
    hold(s, |rows| {
        for (name, title) in [
            ("mail", "Mail"),
            ("messages", "Messages"),
            ("notes", "Notes"),
            ("photos", "Photos"),
            ("browser", "Browser"),
            ("screen", "Computer"),
        ] {
            let mut row = rows[2].clone();
            row["ability"] = json!(format!("@cortexkit/ability-{name}"));
            row["title"] = json!(title);
            row["state"] = json!(if name == "browser" { "granted" } else { "none" });
            rows.push(row);
        }
    });
    let mut list = plugin_list("granted");
    for (package, title, summary, state) in [
        (
            sample_logos::GMAIL,
            "Gmail",
            "Finds and reads mail, and prepares drafts that you send.",
            State::Granted,
        ),
        (
            sample_logos::LINEAR,
            "Linear",
            "Reads and changes issues, projects and cycles.",
            State::None,
        ),
        (
            "@cortexkit/plugin-google-calendar",
            "Google Calendar",
            "Sees what is planned, and adds or moves events.",
            State::None,
        ),
    ] {
        let known = s.data.cloud_catalog.packages.iter_mut().flatten();
        for known in known.filter(|known| known.name == package) {
            known.title = Some(title.to_owned());
            known.summary = summary.to_owned();
        }
        list.push(Access {
            package: package.to_owned(),
            state,
            shared: false,
            title: None,
            record: None,
        });
    }
    let agent = agent(s);
    hold_plugins(s, &agent, list);
}

pub(in crate::dialog) fn found(s: &mut App) {
    many(s);
    typed(s, "ma");
}

pub(in crate::dialog) fn nothing_found(s: &mut App) {
    many(s);
    typed(s, "telescope");
}

fn typed(s: &mut App, words: &str) {
    let window = s.windows.id_of(SCENE);
    type_for_picture(s, window, words);
}

/// A Save in which this computer's check was declined for a service, and
/// another ability couldn't be switched off: one row open, one folded.
pub(in crate::dialog) fn refused(s: &mut App) {
    let list = hold(s, |_| {});
    let services = plugin_list("granted");
    let agent = agent(s);
    hold_plugins(s, &agent, services.clone());
    let switches = &mut opened(s).switches;
    switches.toggle(&services, DRIVE);
    let sent = switches.changes(Some(&services), Servers::NONE);
    switches.start(&sent);
    for switch in &sent {
        switches.finish_after(switch, Err(Refusal::Declined), 0);
    }
    switch(s, CALENDAR);
    let held = choices();
    let abilities = &mut opened(s).abilities;
    let changes = abilities.changes(&over(&list, &held));
    abilities.start(&changes);
    for change in &changes {
        abilities.finish_after(change, Err(ability_access::Refusal::NotSaved), 0);
    }
    unfold(s, Kind::Service, DRIVE);
}

/// Services switched on for the Fonso on both of the person's computers, with
/// the dialog that asks to confirm it, for which the press alone is enough
/// (`by_press`) or not.
fn confirming(s: &mut App, plugins: &[(&str, &str)], by_press: bool) {
    hold(s, |_| {});
    let agent = agent(s);
    let mut list = plugin_list("granted");
    for (package, title) in plugins.iter().filter(|(package, _)| *package != DRIVE) {
        let known = s.data.cloud_catalog.packages.iter_mut().flatten();
        for known in known.filter(|known| known.name == *package) {
            known.title = Some((*title).to_owned());
        }
        list.push(Access {
            package: (*package).to_owned(),
            state: State::None,
            shared: false,
            title: None,
            record: None,
        });
    }
    hold_plugins(s, &agent, list);
    for (package, _) in plugins {
        toggle_plugin(s, package, &AccessAt::Here, &mut Tx::default());
    }
    let name = s.agent(&agent).map(|one| one.name.clone());
    let name = name.unwrap_or_default();
    let records = plugins.iter().map(|(package, title)| {
        let words = format!("{name} may read, and change things after asking you, with {title}.");
        Shown {
            sentences: vec![Sentence {
                words,
                who: Some(Who::Fonsos(vec![agent.clone()])),
                service: Some((*package).to_owned()),
            }],
            computers: Some(Computers {
                names: vec!["studio".into(), "laptop".into()],
                unknown: 0,
                asked: "this computer".into(),
            }),
            pressed: 1,
        }
    });
    let asked = Asked::sample(Action::SwitchOn, records.collect(), None, 0, None);
    let asked = if by_press {
        asked.sample_by_press()
    } else {
        asked
    };
    permission_confirm::cover_sample(s, asked);
}

pub(in crate::dialog) fn confirm(s: &mut App) {
    confirming(s, &[(DRIVE, "Google Drive")], false);
}

/// The same where this computer's second key signs after the press.
pub(in crate::dialog) fn confirm_by_press(s: &mut App) {
    confirming(s, &[(DRIVE, "Google Drive")], true);
}

pub(in crate::dialog) fn confirm_two(s: &mut App) {
    confirming(
        s,
        &[(DRIVE, "Google Drive"), (sample_logos::LINEAR, "Linear")],
        false,
    );
}

/// What the person signed for Google Drive can't be taken yet, with the way to
/// send it once more.
pub(in crate::dialog) fn not_yet(s: &mut App) {
    hold(s, |_| {});
    let services = plugin_list("granted");
    let agent = agent(s);
    hold_plugins(s, &agent, services.clone());
    let switches = &mut opened(s).switches;
    switches.toggle(&services, DRIVE);
    let sent = switches.changes(Some(&services), Servers::NONE);
    switches.start(&sent);
    for switch in sent {
        let switch = switch.signed_with("a-made-up-permission".into());
        switches.finish_after(&switch, Err(Refusal::NotYet), 0);
    }
    unfold(s, Kind::Service, DRIVE);
}

/// Long words in every place a name or a line goes, with a row open.
pub(in crate::dialog) fn long(s: &mut App) {
    let title = "CalendarsAndEventsEverywhere".repeat(5);
    hold(s, |rows| {
        rows[0]["title"] = json!(title);
        rows[1]["title"] = json!("Contacts and everything that belongs to them ".repeat(4));
    });
    let mut list = plugin_list("granted");
    list.push(Access {
        package: format!("@example/{}", "a-plugin-whose-name-runs-on".repeat(5)),
        state: State::Granted,
        shared: false,
        title: None,
        record: None,
    });
    let agent = agent(s);
    hold_plugins(s, &agent, list);
    unfold(s, Kind::Own, CALENDAR);
    switch(s, CONTACTS);
}

pub(in crate::dialog) fn none(s: &mut App) {
    hold(s, Vec::clear);
    let agent = agent(s);
    hold_plugins(s, &agent, Vec::new());
}
