//! The Abilities page for a Fonso held on a paired computer: the
//! abilities installed there, read over that computer's own link and the
//! offers it shares with Details; what each that is on, or that the person
//! ticks, may reach, read there too; and each grant or revoke Save sends
//! there once, on the session the list came from. Nothing of it is read or
//! sent on this computer. A change made over one computer, binding, link or
//! set of offers is never sent over another, and a press held while what
//! it reviewed changes sends nothing at all.

use alfonso_core::gate::Gate;
use alfonso_core::panes::persona_config::abilities as rules;
use alfonso_core::panes::persona_config::plugins::SAVE_KIND;
use alfonso_core::panes::persona_config::{ON_THIS_COMPUTER, Tab};
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::dialog::{Dialog, details, persona_config};
use crate::screen_tests::{click, rect_of, settle};
use crate::source::agent_dialogs::persona_config::{AccessAt, abilities_at};

mod address;
mod batch;
mod changes;
mod readers;
mod sizes;
mod unconfirmed;

const LIST: &str = "ability_access.list";
const CHOICES: &str = "ability_access.choices";
const GRANT: &str = "ability_access.grant";
const REVOKE: &str = "ability_access.revoke";
const CALENDAR: &str = "@cortexkit/ability-calendar";
const CONTACTS: &str = "@cortexkit/ability-contacts";
/// The first calendar the pinned choices offer, which the pinned grant
/// picks.
const WORK_1: &str = "s77c223629b2459a5a2808aca";
/// What Calendar's row says it reads, by that grant.
const READS_WORK: &str = "Only the calendar \u{201c}Work\u{201d}";
/// What the Abilities tab needs a paired computer to share.
const ABILITIES: [Op; 4] = [
    Op::AbilityAccessList,
    Op::AbilityAccessChoices,
    Op::AbilityAccessGrant,
    Op::AbilityAccessRevoke,
];

/// Browser and Computer Use's pinned management frame `name`, as JSON.
fn sample(name: &str) -> Value {
    json_of(match name {
        "list.request" => {
            include_str!("../../../fixtures/ability-access-v8/management/list.request.json")
        }
        "list.granted" => {
            include_str!("../../../fixtures/ability-access-v8/management/list.granted.reply.json")
        }
        "list.none" => {
            include_str!("../../../fixtures/ability-access-v8/management/list.none.reply.json")
        }
        "list.unavailable" => include_str!(
            "../../../fixtures/ability-access-v8/management/list.unavailable.reply.json"
        ),
        "choices.granted" => include_str!(
            "../../../fixtures/ability-access-v8/management/choices.granted.reply.json"
        ),
        "choices.ungranted" => include_str!(
            "../../../fixtures/ability-access-v8/management/choices.ungranted.reply.json"
        ),
        "setup_needed" => include_str!(
            "../../../fixtures/ability-access-v8/management/ability_store_unavailable.setup_needed.reply.json"
        ),
        "grant.request" => {
            include_str!("../../../fixtures/ability-access-v8/management/grant.request.json")
        }
        "grant.reply" => {
            include_str!("../../../fixtures/ability-access-v8/management/grant.reply.json")
        }
        "revoke.request" => {
            include_str!("../../../fixtures/ability-access-v8/management/revoke.request.json")
        }
        "revoke.reply" => {
            include_str!("../../../fixtures/ability-access-v8/management/revoke.reply.json")
        }
        "declined" => include_str!(
            "../../../fixtures/ability-access-v8/management/operator_confirmation_declined.reply.json"
        ),
        other => panic!("no pinned sample {other}"),
    })
}

/// The parameters of the pinned `request` sample, for `agent`.
fn pinned_params(request: &str, agent: &str) -> Value {
    let mut params = sample(request)["params"].clone();
    params["agent_id"] = json!(agent);
    params
}

/// What the Fonso is made of, as Prefrontal's pinned fresh read gives it.
fn configuration() -> Value {
    json_of(include_str!(
        "../../../fixtures/agent-configuration-v1.5/samples.json"
    ))["fresh"]["reply"]
        .clone()
}

/// A paired computer holding `agent`, which shares the Abilities tab's four
/// operations, lists `list`, answers every choices read with `choices` and
/// each change as the pinned management frames do.
fn ability_computer(agent: &str, list: &str, choices: &str) -> Arc<Recorder> {
    let recorder = computer(&[agent]);
    recorder
        .reply("agent.configuration", bytes(&configuration()))
        .reply(LIST, bytes(&sample(list)))
        .reply(CHOICES, bytes(&sample(choices)))
        .reply(GRANT, bytes(&sample("grant.reply")))
        .reply(REVOKE, bytes(&sample("revoke.reply")));
    recorder.offer(&ABILITIES);
    recorder
}

/// Opens the focused Fonso's details at Abilities.
fn open_abilities(w: &mut Paired) {
    let agent = w.agent.clone();
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w.rt.update(|s, tx| {
        crate::dialog::persona_config::scenes::on_tab(
            s,
            &agent,
            alfonso_core::panes::persona_config::Tab::Tools,
            tx,
        );
        persona_config::pick_tab(s, Tab::Abilities, tx);
    });
    w.until("the Abilities page", |rt| {
        has(rt, "persona-config-abilities")
    });
}

/// The window with its focused Fonso held on `computers[0]`'s box, named
/// `name`, among `computers`; its details open, and over them Made of on
/// its Abilities tab.
fn on(computers: &[(&str, &str, Option<&Arc<Recorder>>)], name: &str) -> Paired {
    on_sized((1400., 1000.), computers, name)
}

/// The same in a window `size` points wide and high.
fn on_sized(
    (width, height): (f32, f32),
    computers: &[(&str, &str, Option<&Arc<Recorder>>)],
    name: &str,
) -> Paired {
    let mut w = window_sized(width, height, |s, agent, _| {
        place_elsewhere(s, agent, computers, (computers[0].1, name));
    });
    let agent = w.agent.clone();
    w.until("the paired computer's details", |rt| {
        rt.state.data.details.by_agent.contains_key(&agent)
    });
    w.rt.update(|s, tx| details::open(s, &agent, tx));
    open_abilities(&mut w);
    w
}

/// The window on the workshop alone, called Workshop.
fn on_workshop(workshop: &Arc<Recorder>) -> Paired {
    on(&[(WORKSHOP, WORKSHOP_BOX, Some(workshop))], "Workshop")
}

fn has(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|node| !node.exiting && node.key.as_deref() == Some(key))
}

/// Where the Fonso's abilities are read and changed now.
fn at(w: &Paired) -> Option<AccessAt> {
    abilities_at(&w.rt.state.data, &w.agent)
}

/// The key of `ability`'s `part` on the rows as read where the abilities
/// are now.
fn row_key(w: &Paired, ability: &str, part: &str) -> String {
    persona_config::ability_key_at(&at(w).expect("the abilities' place"), ability, part)
}

/// Whether `ability`'s check on the rows read where the abilities are now
/// shows and takes a press.
fn checkable(rt: &Runtime<App>, ability: &str) -> bool {
    let agent: &str = &rt.state.windows.first().focus;
    let Some(at) = abilities_at(&rt.state.data, agent) else {
        return false;
    };
    let key = persona_config::ability_key_at(&at, ability, "check");
    rt.elements()
        .iter()
        .any(|node| !node.exiting && node.key.as_deref() == Some(key.as_str()) && !node.disabled)
}

/// For [`Paired::until`]: Calendar's check takes a press.
fn changeable(rt: &Runtime<App>) -> bool {
    checkable(rt, CALENDAR)
}

/// The foot's note, which counts the changes.
fn note(w: &Paired) -> Option<String> {
    w.rt.elements()
        .into_iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some("persona-config-note"))
        .and_then(|node| node.text)
}

/// `key` held on the control `part` of `ability`'s row, which first takes
/// the keyboard.
fn key_on(w: &mut Paired, ability: &str, part: &str, key: Key) {
    let control = row_key(w, ability, part);
    bring_into_sight(w, &control);
    w.rt.update(move |_, tx| crate::ui::focus(tx, control));
    settle(&mut w.rt, 3);
    w.rt.key(KeyEvent::from(key));
    settle(&mut w.rt, 3);
}

/// Space on `ability`'s check.
fn space(w: &mut Paired, ability: &str) {
    key_on(w, ability, "check", Key::Text(" ".into()));
}

/// A click on the control `part` of `ability`'s row.
fn click_on(w: &mut Paired, ability: &str, part: &str) {
    let key = row_key(w, ability, part);
    bring_into_sight(w, &key);
    let rect = rect_of(&w.rt, &key).expect("the control");
    click(&mut w.rt, rect);
    settle(&mut w.rt, 3);
}

/// A click on Save.
fn save(w: &mut Paired) {
    let rect = rect_of(&w.rt, persona_config::SAVE).expect("Save");
    click(&mut w.rt, rect);
    settle(&mut w.rt, 4);
}

/// The save chord, Cmd+Return.
fn save_by_keys(w: &mut Paired) {
    w.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut w.rt, 4);
}

/// Where a pointer presses Save, once it is over it.
fn over_save(w: &mut Paired) -> (f32, f32) {
    let [x, y, width, height] = rect_of(&w.rt, persona_config::SAVE).expect("Save");
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(x, y);
    (x, y)
}

/// The parameters of every `method` `recorder` was sent as a change.
fn writes(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter_map(|asked| (asked.write && asked.method == method).then_some(asked.params))
        .collect()
}

/// The parameters of every read of `method` `recorder` was asked.
fn reads(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter_map(|asked| (!asked.write && asked.method == method).then_some(asked.params))
        .collect()
}

/// This computer was asked nothing of abilities at all.
fn nothing_here(w: &Paired) {
    let asked: Vec<String> = w
        .here
        .asked()
        .into_iter()
        .map(|asked| asked.method)
        .filter(|method| method.starts_with("ability_access."))
        .collect();
    assert_eq!(asked, Vec::<String>::new(), "asked this computer");
}

/// How many presses on Save went through the input gate.
fn saves_authorized() -> usize {
    crate::gate::take_authorized()
        .iter()
        .filter(|operation| operation.kind == SAVE_KIND)
        .count()
}

/// Whether everything of the last Save landed.
fn all_saved(rt: &Runtime<App>) -> bool {
    persona_config::saved_for_test(&rt.state, rt.state.windows.first_id())
}

/// Opens the lists of `ability`, which is on, from the line that says what to
/// choose or what is chosen, once it is there, and waits for `pick` in them.
fn open_lists(w: &mut Paired, ability: &str, pick: &str) {
    w.until("the way to its choices", |rt| shows(rt, ability, "reads"));
    if !shows(&w.rt, ability, pick) {
        key_on(w, ability, "reads", Key::Enter);
    }
    w.until("its lists", |rt| shows(rt, ability, pick));
}

/// Scrolls the page to the control `key`, as a person does before a press.
fn bring_into_sight(w: &mut Paired, key: &str) {
    let key = key.to_owned();
    w.rt.update(move |_, tx| {
        tx.scroll_into_view_in(persona_config::list_key(Tab::Abilities), key);
    });
    settle(&mut w.rt, 3);
}

/// The workshop's abilities are read from it over its own link, under a
/// heading that names it, and the choices of the one that is on are read
/// there too, as the pinned requests have them; nothing is asked of this
/// computer. Before, the tab said the list wasn't read.
#[test]
fn the_workshops_abilities_and_the_choices_of_one_on_are_read_there() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.granted", "choices.granted");
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", |rt| {
        drawn(rt, "Abilities on Workshop") && changeable(rt)
    });
    w.until("what Calendar reads there", |rt| drawn(rt, READS_WORK));
    w.idle();
    assert_eq!(
        reads(&workshop, LIST),
        [pinned_params("list.request", &agent)]
    );
    assert_eq!(
        reads(&workshop, CHOICES),
        [json!({"ability": CALENDAR, "agent_id": agent, "ask": false})],
        "only the choices of the ability that is on"
    );
    assert!(drawn(&w.rt, "1 of 3 on"));
    assert!(!drawn(&w.rt, ON_THIS_COMPUTER));
    assert!(!has(&w.rt, "persona-config-abilities-unread"));
    assert!(!drawn(&w.rt, WORKSHOP), "the device id stood in for a name");
    assert!(writes(&workshop, GRANT).is_empty() && writes(&workshop, REVOKE).is_empty());
    nothing_here(&w);
}

/// With no name to show, the heading and the empty list say another
/// computer, never its id.
#[test]
fn a_computer_with_no_name_is_another_computer() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.granted", "choices.granted");
    let mut w = on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))], "");
    w.until("the heading", |rt| {
        drawn(rt, "Abilities on another computer") && changeable(rt)
    });
    let mut empty = sample("list.none");
    empty["result"]["abilities"] = json!([]);
    workshop.replace_reply_when(LIST, json!({}), &bytes(&empty));
    workshop.offer(&ABILITIES);
    w.until("the empty list", |rt| {
        drawn(rt, "No ability is installed on another computer yet.")
    });
    assert!(!drawn(&w.rt, rules::NONE_INSTALLED));
    assert!(!drawn(&w.rt, WORKSHOP));
    nothing_here(&w);
}

/// Whether the control `part` of `ability`'s row, as read where the
/// abilities are now, is drawn.
fn shows(rt: &Runtime<App>, ability: &str, part: &str) -> bool {
    let agent: &str = &rt.state.windows.first().focus;
    abilities_at(&rt.state.data, agent)
        .is_some_and(|at| has(rt, &persona_config::ability_key_at(&at, ability, part)))
}

/// While the workshop shares the list but not the changes, its abilities
/// stay in sight with no check to press and no choices read. With the
/// choices shared too, what the one that is on reads shows, still with
/// nothing to press. Without the list, nothing is read and the tab says
/// the list isn't read. Nothing is sent, nor asked of this computer.
#[test]
fn without_the_changes_shared_the_list_stays_in_sight_and_changes_nothing() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.granted", "choices.granted");
    workshop.offer(&[Op::AbilityAccessList]);
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", |rt| {
        drawn(rt, "Abilities on Workshop") && shows(rt, CALENDAR, "check")
    });
    w.idle();
    assert!(!changeable(&w.rt) && !checkable(&w.rt, CONTACTS));
    assert!(drawn(&w.rt, "1 of 3 on"));
    assert!(
        reads(&workshop, CHOICES).is_empty(),
        "choices read unshared"
    );
    space(&mut w, CALENDAR);
    click_on(&mut w, CONTACTS, "check");
    assert_eq!(note(&w), None, "a check changed");
    crate::gate::take_authorized();
    save_by_keys(&mut w);
    assert_eq!(saves_authorized(), 0);

    workshop.offer(&[Op::AbilityAccessList, Op::AbilityAccessChoices]);
    w.until("what Calendar reads", |rt| drawn(rt, READS_WORK));
    assert!(!changeable(&w.rt));
    key_on(&mut w, CALENDAR, "reads", Key::Enter);
    assert!(shows(&w.rt, CALENDAR, "opened"));
    assert!(!shows(&w.rt, CALENDAR, "lists"), "lists nobody can change");

    let listed = reads(&workshop, LIST).len();
    workshop.offer(&[
        Op::AbilityAccessChoices,
        Op::AbilityAccessGrant,
        Op::AbilityAccessRevoke,
    ]);
    w.until("the unread list", |rt| {
        drawn(rt, rules::NOT_READ_YET) && !drawn(rt, "Abilities on Workshop")
    });
    w.idle();
    assert_eq!(reads(&workshop, LIST).len(), listed, "read unshared");
    assert!(writes(&workshop, GRANT).is_empty() && writes(&workshop, REVOKE).is_empty());
    nothing_here(&w);
}

/// An ability that needs access set up on the workshop says so by the
/// workshop's name once its choices answer, offers nothing to pick or
/// grant, and its choices aren't read again by themselves. One that can't
/// run there says why by the workshop's name, with no remedy that points
/// at this computer's Catalog, settings or apps.
#[test]
fn what_the_workshop_needs_or_cannot_do_is_said_by_its_name_with_nothing_to_do_here() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.none", "setup_needed");
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", changeable);
    space(&mut w, CALENDAR);
    w.until("why Calendar can't be used", |rt| {
        drawn(rt, "Calendar needs access on Workshop first.")
    });
    w.idle();
    assert_eq!(
        reads(&workshop, CHOICES),
        [json!({"ability": CALENDAR, "agent_id": agent})],
        "read again by itself"
    );
    assert!(!drawn(&w.rt, "Allow it there"));
    assert!(!shows(&w.rt, CALENDAR, "lists"));
    assert_eq!(note(&w), None);
    crate::gate::take_authorized();
    save_by_keys(&mut w);
    assert_eq!(saves_authorized(), 0);

    workshop.replace_reply_when(LIST, json!({}), &bytes(&sample("list.unavailable")));
    workshop.offer(&ABILITIES);
    w.until("why each can't run there", |rt| {
        drawn(
            rt,
            "The publisher doesn\u{2019}t list support for Workshop\u{2019}s platform.",
        )
    });
    for why in [
        "This ability is being replaced or removed on Workshop. Try again in a moment.",
        "Browser and Computer Use can\u{2019}t enforce this ability\u{2019}s access limits on \
         Workshop.",
        "The publisher withdrew this version.",
    ] {
        assert!(drawn(&w.rt, why), "{why}");
    }
    for remedy in [
        "Catalog page",
        "Use this ability on a computer",
        "Use a built-in ability",
    ] {
        assert!(!drawn(&w.rt, remedy), "{remedy}");
    }
    w.idle();
    assert_eq!(reads(&workshop, CHOICES).len(), 1, "a choices read since");
    assert!(writes(&workshop, GRANT).is_empty() && writes(&workshop, REVOKE).is_empty());
    nothing_here(&w);
}
