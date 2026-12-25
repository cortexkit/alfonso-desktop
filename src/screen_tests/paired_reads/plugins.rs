//! Made of's Plugins tab for a Fonso held on a paired computer: the plugins
//! installed there, read over that computer's own link and the offers it
//! shares with Details, and each switch Save sends there once, on the
//! session the list came from. A switch made over one computer, binding,
//! link or set of offers is never sent over another, nor to this computer,
//! and a list read over one never shows switches the person can change
//! over another until a fresh read answers.

use alfonso_core::gate::Gate;
use alfonso_core::panes::persona_config::Tab;
use alfonso_core::panes::persona_config::plugins::{self as rules, SAVE_KIND};
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::dialog::{Dialog, details, persona_config};
use crate::screen_tests::{click, rect_of, settle};
use crate::source::agent_dialogs::persona_config::{AccessAt, plugins_at};

const LIST: &str = "plugin_access.list";
const GRANT: &str = "plugin_access.grant";
const REVOKE: &str = "plugin_access.revoke";
const DRIVE: &str = "@cortexkit/plugin-drive";
const NOTION: &str = "@cortexkit/plugin-notion";
/// What the Plugins tab needs a paired computer to share.
const PLUGINS: [Op; 3] = [
    Op::PluginAccessList,
    Op::PluginAccessGrant,
    Op::PluginAccessRevoke,
];

/// The same, and what Save needs it to share for every other change on the
/// page.
const MIXED: [Op; 6] = [
    Op::PluginAccessList,
    Op::PluginAccessGrant,
    Op::PluginAccessRevoke,
    Op::CoreAgentConfiguration,
    Op::CoreAgentConfigurationWatch,
    Op::CoreAgentConfigure,
];

/// Service Connections' pinned list `case`, as its management surface
/// sends it.
fn listed(case: &str) -> Value {
    json_of(include_str!(
        "../../../fixtures/plugin-access-v1.8/list.json"
    ))[case]
        .clone()
}

/// The pinned list of two plugins with Notion's access turned off too, so
/// a switch can turn it on as the pinned paired grant does.
fn none_granted() -> Value {
    let mut list = listed("granted");
    list["result"]["plugins"][1]["state"] = json!("none");
    list
}

/// A pinned paired switch: the request a desktop sends and its reply.
fn paired(op: &str) -> Value {
    json_of(match op {
        GRANT => include_str!("../../../fixtures/plugin-access-v1.8/paired-grant.json"),
        REVOKE => include_str!("../../../fixtures/plugin-access-v1.8/paired-revoke.json"),
        other => panic!("no pinned paired {other}"),
    })
}

/// A paired computer holding `agent`, which shares the Plugins tab's three
/// operations, lists `list` and answers each switch as the pinned paired
/// switches do.
fn plugin_computer(agent: &str, list: &Value) -> Arc<Recorder> {
    let recorder = computer(&[agent]);
    let configuration = json_of(include_str!(
        "../../../fixtures/agent-configuration-v1.5/samples.json"
    ))["fresh"]["reply"]
        .clone();
    recorder
        .reply("agent.configuration", bytes(&configuration))
        .reply(LIST, bytes(list))
        .reply(GRANT, bytes(&paired(GRANT)["reply"]))
        .reply(REVOKE, bytes(&paired(REVOKE)["reply"]));
    recorder.offer(&PLUGINS);
    recorder
}

/// The window with its focused Fonso held on `computers[0]`'s box, named
/// `name`, among `computers`; its details open, and over them Made of on
/// its Plugins tab.
fn on(computers: &[(&str, &str, Option<&Arc<Recorder>>)], name: &str) -> Paired {
    let mut w =
        window_with(|s, agent| place_elsewhere(s, agent, computers, (computers[0].1, name)));
    let agent = w.agent.clone();
    w.until("the paired computer's details", |rt| {
        rt.state.data.details.by_agent.contains_key(&agent)
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w.rt.update(|s, tx| details::open(s, &agent, tx));
    w.until("the details", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Details(_)))
    });
    w.rt.update(|s, tx| {
        persona_config::open(s, &agent, details::MADE_OF, tx);
        persona_config::pick_tab(s, Tab::Plugins, tx);
    });
    w.until("Made of's Plugins tab", |rt| {
        has(rt, "persona-config-plugins")
    });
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

/// Where the Fonso's plugins are read and switched now.
fn at(w: &Paired) -> Option<AccessAt> {
    plugins_at(&w.rt.state.data, &w.agent)
}

/// The key of `package`'s `part` on the rows as read where the plugins
/// are now.
fn row_key(w: &Paired, package: &str, part: &str) -> String {
    persona_config::plugin_key_at(&at(w).expect("the plugins' place"), package, part)
}

/// Whether the rows read where the plugins are now show, with a switch
/// the person can change.
fn switchable(w: &Paired) -> bool {
    let Some(at) = at(w) else {
        return false;
    };
    let key = persona_config::plugin_key_at(&at, DRIVE, "check");
    w.rt.elements()
        .iter()
        .any(|node| !node.exiting && node.key.as_deref() == Some(key.as_str()) && !node.disabled)
}

/// The foot's note, which counts the changes.
fn note(w: &Paired) -> Option<String> {
    w.rt.elements()
        .into_iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some("persona-config-note"))
        .and_then(|node| node.text)
}

/// Space on `package`'s switch, which first takes the keyboard.
fn switch(w: &mut Paired, package: &str) {
    let key = row_key(w, package, "check");
    w.rt.update(move |_, tx| crate::ui::focus(tx, key));
    settle(&mut w.rt, 3);
    w.rt.key(KeyEvent::from(Key::Text(" ".into())));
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

/// The parameters of every `method` `recorder` was sent as a change.
fn writes(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter_map(|asked| (asked.write && asked.method == method).then_some(asked.params))
        .collect()
}

/// How many times `recorder` was asked to list the plugins.
fn lists(recorder: &Recorder) -> usize {
    recorder
        .asked()
        .iter()
        .filter(|asked| !asked.write && asked.method == LIST)
        .count()
}

/// This computer was asked nothing of plugins at all.
fn nothing_here(w: &Paired) {
    let asked: Vec<String> = w
        .here
        .asked()
        .into_iter()
        .map(|asked| asked.method)
        .filter(|method| method.starts_with("plugin_access."))
        .collect();
    assert_eq!(asked, Vec::<String>::new(), "asked this computer");
}

/// Whether a press on Save went through the input gate.
fn saves_authorized() -> usize {
    crate::gate::take_authorized()
        .iter()
        .filter(|operation| operation.kind == SAVE_KIND)
        .count()
}

/// The workshop's plugins are read from it over its own link and shown as
/// its own: titled by their package, with nothing this computer's catalog
/// says and no way into its Catalog. One press on Save sends the switch
/// once, to the workshop, as the pinned paired records have it, under the
/// one operation the press authorized; then the list is read again there.
#[test]
fn each_switch_goes_once_to_the_computer_whose_list_it_was_made_over() {
    for (op, package, list) in [
        (GRANT, NOTION, none_granted()),
        (REVOKE, NOTION, listed("granted")),
    ] {
        let agent = focus_agent();
        let workshop = plugin_computer(&agent, &list);
        let mut w = on_workshop(&workshop);
        w.until("the workshop's plugins", |rt| {
            drawn(rt, "Plugins on Workshop")
        });
        assert!(switchable(&w));
        assert_eq!(lists(&workshop), 1);
        assert!(
            workshop
                .asked()
                .iter()
                .any(|asked| asked.method == LIST && asked.params == json!({"agent_id": agent}))
        );
        assert!(drawn(&w.rt, "plugin-notion") && drawn(&w.rt, "plugin-drive"));
        assert!(!has(&w.rt, &row_key(&w, NOTION, "open")), "a Catalog arrow");
        assert!(!drawn(&w.rt, "Reads "), "this computer's catalog counts");
        assert!(!has(&w.rt, persona_config::PLUGINS_CATALOG));

        switch(&mut w, package);
        assert_eq!(note(&w).as_deref(), Some("1 change"), "{op}");
        if op == GRANT {
            assert!(drawn(&w.rt, &rules::confirm_note("plugin-notion")));
        }
        assert!(writes(&workshop, op).is_empty(), "switching sends nothing");
        crate::gate::take_authorized();
        save(&mut w);
        w.until("the switch on the workshop", |_| workshop.answered(op) > 0);
        w.until("the page closed", |rt| {
            matches!(&*rt.state.windows.first().dialog, Some(Dialog::Details(_)))
        });
        w.idle();
        let mut expected = paired(op)["request"]["params"].clone();
        expected["agent_id"] = json!(agent);
        assert_eq!(writes(&workshop, op), [expected], "{op}: once, as pinned");
        assert_eq!(
            writes(&workshop, GRANT).len() + writes(&workshop, REVOKE).len(),
            1
        );
        let authorized = crate::gate::take_authorized();
        assert_eq!(authorized.len(), 1, "{op}: one press, one operation");
        assert_eq!(authorized[0].kind, SAVE_KIND);
        nothing_here(&w);
    }
}

/// The press names the computer, the link and the offers the switch goes
/// over, so the same switch on another link is another operation.
#[test]
fn the_press_names_the_link_and_offers_its_switch_goes_over() {
    let agent = focus_agent();
    let workshop = plugin_computer(&agent, &listed("granted"));
    let mut w = on_workshop(&workshop);
    w.until("the workshop's plugins", switchable_now);
    switch(&mut w, DRIVE);
    w.until("one change", |rt| drawn(rt, "1 change"));
    let Some(AccessAt::Paired(over)) = at(&w) else {
        panic!("the workshop's plugins")
    };
    crate::gate::take_authorized();
    save_by_keys(&mut w);
    w.until("the grant on the workshop", |_| {
        workshop.answered(GRANT) > 0
    });
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one operation");
    let target = &authorized[0].target;
    assert_eq!(authorized[0].kind, SAVE_KIND);
    for part in [
        WORKSHOP.to_owned(),
        format!("{}, {}", over.link, over.offers),
    ] {
        assert!(target.contains(&part), "{part} in {target}");
    }
    let calls: Value = serde_json::from_str(&authorized[0].choice).unwrap();
    assert_eq!(
        calls,
        json!([{"method": GRANT, "params": {"agent_id": agent, "package": DRIVE}}])
    );
    assert_eq!(writes(&workshop, GRANT).len(), 1);
}

/// For [`Paired::until`]: the rows show with switches the person can
/// change.
fn switchable_now(rt: &Runtime<App>) -> bool {
    let agent: &str = &rt.state.windows.first().focus;
    let Some(at) = plugins_at(&rt.state.data, agent) else {
        return false;
    };
    let key = persona_config::plugin_key_at(&at, DRIVE, "check");
    rt.elements()
        .iter()
        .any(|node| !node.exiting && node.key.as_deref() == Some(key.as_str()) && !node.disabled)
}

/// A change after which a switch made before it must never be sent.
type Change = (&'static str, fn(&mut Paired, &Arc<Recorder>));

/// The workshop's offers come again, or one of them is withdrawn and
/// comes back, or its session or its link is replaced: each time the
/// switch made before is left behind and nothing is sent, by a click or by
/// the keys. The list is read afresh over the new link and offers, its
/// switches held until it answers, and a fresh switch over it goes once.
#[test]
fn a_switch_made_over_one_link_or_set_of_offers_is_never_sent_over_another() {
    let cases: [Change; 4] = [
        ("the same offers again", |_, workshop| {
            workshop.offer(&PLUGINS)
        }),
        ("an offer withdrawn and back", |w, workshop| {
            workshop.offer(&[Op::PluginAccessList, Op::PluginAccessRevoke]);
            w.until("the grant withdrawn", |rt| !switchable_now(rt));
            workshop.offer(&PLUGINS);
        }),
        ("a new session", |_, workshop| workshop.replace_session()),
        ("the link lost and back", |w, workshop| {
            let agent = w.agent.clone();
            let gone = [(WORKSHOP, WORKSHOP_BOX, None)];
            w.hold_elsewhere(&agent, &gone, (WORKSHOP_BOX, "Workshop"));
            w.until("the link gone", |rt| {
                drawn(rt, rules::NOT_READ_YET) && !switchable_now(rt)
            });
            let back = [(WORKSHOP, WORKSHOP_BOX, Some(workshop))];
            w.hold_elsewhere(&agent, &back, (WORKSHOP_BOX, "Workshop"));
        }),
    ];
    for (case, change) in cases {
        let agent = focus_agent();
        let workshop = plugin_computer(&agent, &listed("granted"));
        let mut w = on_workshop(&workshop);
        w.until("the workshop's plugins", switchable_now);
        switch(&mut w, DRIVE);
        assert_eq!(note(&w).as_deref(), Some("1 change"), "{case}");
        let before = at(&w);
        let read = lists(&workshop);
        change(&mut w, &workshop);
        w.until("a fresh list over the new link and offers", |rt| {
            let now = plugins_at(&rt.state.data, &agent);
            now.is_some() && now != before && switchable_now(rt)
        });
        assert!(lists(&workshop) > read, "{case}: read afresh");
        assert_eq!(note(&w), None, "{case}: the switch is left behind");
        crate::gate::take_authorized();
        save(&mut w);
        save_by_keys(&mut w);
        w.idle();
        assert_eq!(saves_authorized(), 0, "{case}: a press went through");
        assert!(writes(&workshop, GRANT).is_empty(), "{case}: sent");
        // A fresh switch over the list read now goes, once.
        switch(&mut w, DRIVE);
        save(&mut w);
        w.until("the fresh grant", |_| workshop.answered(GRANT) > 0);
        w.idle();
        assert_eq!(writes(&workshop, GRANT).len(), 1, "{case}");
        nothing_here(&w);
    }
}

/// A pointer pressed on Save, or on a switch, and held while the offers
/// are replaced, does nothing when released over the redrawn page; nor
/// does Space on the switch that held the keyboard before.
#[test]
fn a_press_held_across_new_offers_sends_nothing() {
    let agent = focus_agent();
    let workshop = plugin_computer(&agent, &listed("granted"));
    let mut w = on_workshop(&workshop);
    w.until("the workshop's plugins", switchable_now);
    switch(&mut w, DRIVE);
    assert_eq!(note(&w).as_deref(), Some("1 change"));
    let fresh = |w: &mut Paired, workshop: &Arc<Recorder>| {
        let before = at(w);
        workshop.offer(&PLUGINS);
        let agent = w.agent.clone();
        w.until("the list over the new offers", |rt| {
            plugins_at(&rt.state.data, &agent) != before && switchable_now(rt)
        });
    };

    crate::gate::take_authorized();
    let [x, y, width, height] = rect_of(&w.rt, persona_config::SAVE).expect("Save");
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    fresh(&mut w, &workshop);
    w.rt.pointer_up(x, y);
    w.idle();
    assert_eq!(saves_authorized(), 0, "the held press on Save went through");
    assert!(writes(&workshop, GRANT).is_empty());

    let check = row_key(&w, NOTION, "check");
    let [x, y, width, height] = rect_of(&w.rt, &check).expect("Notion's switch");
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    fresh(&mut w, &workshop);
    w.rt.pointer_up(x, y);
    w.idle();
    assert_eq!(note(&w), None, "the held press switched a plugin");

    let check = row_key(&w, NOTION, "check");
    w.rt.update(move |_, tx| crate::ui::focus(tx, check));
    settle(&mut w.rt, 3);
    fresh(&mut w, &workshop);
    w.rt.key(KeyEvent::from(Key::Text(" ".into())));
    save_by_keys(&mut w);
    w.idle();
    assert_eq!(note(&w), None, "Space switched a plugin of the new list");
    assert_eq!(saves_authorized(), 0);
    assert!(writes(&workshop, GRANT).is_empty() && writes(&workshop, REVOKE).is_empty());
    nothing_here(&w);
}

/// Two paired computers list the same plugins. A switch made over the
/// workshop's list is never sent anywhere once the Fonso has moved to the
/// shed: the shed's list is read and shown fresh, and only a switch made
/// over it goes, once, to the shed.
#[test]
fn a_switch_never_follows_the_fonso_to_another_computer_with_the_same_plugins() {
    let agent = focus_agent();
    let workshop = plugin_computer(&agent, &listed("granted"));
    let shed = plugin_computer(&agent, &listed("granted"));
    let both = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    let mut w = on(&both, "Workshop");
    w.until("the workshop's plugins", |rt| {
        drawn(rt, "Plugins on Workshop") && switchable_now(rt)
    });
    switch(&mut w, DRIVE);
    assert_eq!(note(&w).as_deref(), Some("1 change"));
    w.hold_elsewhere(&agent.clone(), &both, (SHED_BOX, "Shed"));
    w.until("the shed's plugins", |rt| {
        drawn(rt, "Plugins on Shed") && switchable_now(rt)
    });
    assert!(matches!(at(&w), Some(AccessAt::Paired(over)) if over.computer == SHED));
    assert_eq!(lists(&shed), 1);
    assert_eq!(note(&w), None, "the workshop's switch came along");
    crate::gate::take_authorized();
    save(&mut w);
    save_by_keys(&mut w);
    w.idle();
    assert_eq!(saves_authorized(), 0);
    for computer in [&workshop, &shed] {
        assert!(writes(computer, GRANT).is_empty());
    }
    switch(&mut w, DRIVE);
    save(&mut w);
    w.until("the grant on the shed", |_| shed.answered(GRANT) > 0);
    w.idle();
    assert_eq!(
        writes(&shed, GRANT),
        [json!({"agent_id": agent, "package": DRIVE})]
    );
    assert!(writes(&workshop, GRANT).is_empty());
    nothing_here(&w);
}

/// A list read over offers since replaced lands nowhere, even when it
/// answers after the fresh one; and a switch held up on its way when the
/// offers are replaced is never sent, nor sent again once they are back.
#[test]
fn late_answers_over_earlier_offers_never_land_or_send() {
    let agent = focus_agent();
    let workshop = plugin_computer(&agent, &listed("granted"));
    let first = workshop.pause_reply(LIST);
    let mut w = on_workshop(&workshop);
    w.until("the first list asked", |_| lists(&workshop) == 1);
    assert!(drawn(&w.rt, rules::NOT_READ_YET));
    workshop.replace_reply_when(LIST, json!({}), &bytes(&listed("empty")));
    workshop.offer(&PLUGINS);
    w.until("the fresh, empty list", |rt| {
        drawn(rt, "No plugins are installed on Workshop.")
    });
    first.send(()).unwrap();
    w.until("the first list answered", |_| workshop.answered(LIST) == 2);
    w.idle();
    assert!(drawn(&w.rt, "No plugins are installed on Workshop."));
    assert!(!drawn(&w.rt, "1 of 2 on"), "the late list landed");

    workshop.replace_reply_when(LIST, json!({}), &bytes(&listed("granted")));
    workshop.offer(&PLUGINS);
    w.until("the workshop's plugins", switchable_now);
    switch(&mut w, DRIVE);
    workshop.hold_changes();
    crate::gate::take_authorized();
    save(&mut w);
    assert_eq!(saves_authorized(), 1);
    w.until("the switch held up", |_| workshop.changes_waiting() > 0);
    workshop.offer(&PLUGINS);
    w.until("the new offers' list", |rt| {
        lists(&workshop) == 4 && switchable_now(rt)
    });
    workshop.release_changes();
    w.idle();
    assert!(
        writes(&workshop, GRANT).is_empty(),
        "the held switch was sent"
    );
    assert_eq!(note(&w), None, "the held switch came back");
    nothing_here(&w);
}

/// While the workshop's link is down, the tab says the list isn't read and
/// offers no switch; nothing is read or switched on this computer in its
/// place, and nothing is sent when the link comes back.
#[test]
fn with_the_computer_out_of_reach_nothing_stands_in_here() {
    let agent = focus_agent();
    let workshop = plugin_computer(&agent, &listed("granted"));
    let mut w = on_workshop(&workshop);
    w.until("the workshop's plugins", switchable_now);
    switch(&mut w, DRIVE);
    let gone = [(WORKSHOP, WORKSHOP_BOX, None)];
    w.hold_elsewhere(&agent.clone(), &gone, (WORKSHOP_BOX, "Workshop"));
    w.until("the unread list", |rt| {
        drawn(rt, rules::NOT_READ_YET) && !drawn(rt, "Plugins on Workshop")
    });
    w.idle();
    assert!(!switchable_now(&w.rt));
    assert_eq!(note(&w), None);
    crate::gate::take_authorized();
    save_by_keys(&mut w);
    assert_eq!(saves_authorized(), 0);
    nothing_here(&w);
    let read = lists(&workshop);
    let back = [(WORKSHOP, WORKSHOP_BOX, Some(&workshop))];
    w.hold_elsewhere(&agent.clone(), &back, (WORKSHOP_BOX, "Workshop"));
    w.until("the workshop's plugins", switchable_now);
    w.idle();
    assert_eq!(lists(&workshop), read + 1, "read once, afresh");
    assert_eq!(note(&w), None, "the switch came back");
    assert!(writes(&workshop, GRANT).is_empty() && writes(&workshop, REVOKE).is_empty());
    nothing_here(&w);
}

/// A Fonso whose place says another computer holds it, where no paired
/// computer matches that place, is read through this computer for what
/// this computer can answer, but its plugins are never this computer's:
/// none is read or switched here.
#[test]
fn a_holder_that_cannot_be_named_never_has_this_computers_plugins() {
    let mut w = window_with_recorder(|s, agent, here| {
        place_elsewhere(s, agent, &[], (WORKSHOP_BOX, "Workshop"));
        // What it is made of is read here, so the page draws its tabs.
        let configuration = json_of(include_str!(
            "../../../fixtures/agent-configuration-v1.5/samples.json"
        ))["fresh"]["reply"]
            .clone();
        here.reply("agent.configuration", bytes(&configuration));
    });
    let agent = w.agent.clone();
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w.rt.update(|s, tx| {
        persona_config::open(s, &agent, details::MADE_OF, tx);
        persona_config::pick_tab(s, Tab::Plugins, tx);
    });
    w.until("Made of's Plugins tab", |rt| {
        has(rt, "persona-config-plugins")
    });
    w.idle();
    assert!(
        !w.rt.state.data.elsewhere(&agent),
        "read through this computer"
    );
    assert_eq!(at(&w), None);
    assert!(drawn(&w.rt, rules::NOT_READ_YET));
    assert!(!switchable_now(&w.rt));
    nothing_here(&w);
}
/// No plugin on the paired computer says so, by its name or as another
/// computer when it has none, with no way into this computer's Catalog.
#[test]
fn a_computer_with_no_plugins_says_so_by_name_or_as_another_computer() {
    for (name, words, heading) in [
        (
            "Workshop",
            "No plugins are installed on Workshop.",
            "Plugins on Workshop",
        ),
        (
            "",
            "No plugins are installed on another computer.",
            "Plugins on another computer",
        ),
    ] {
        let agent = focus_agent();
        let workshop = plugin_computer(&agent, &listed("empty"));
        let mut w = on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))], name);
        w.until("the empty list", |rt| drawn(rt, words));
        assert!(!has(&w.rt, persona_config::PLUGINS_CATALOG));
        assert!(!drawn(&w.rt, rules::NONE_INSTALLED));
        assert!(!drawn(&w.rt, heading), "a heading with no plugins");
        assert!(!drawn(&w.rt, WORKSHOP), "the device id stood in for a name");
        // With plugins listed, the heading names it the same way.
        workshop.replace_reply_when(LIST, json!({}), &bytes(&listed("granted")));
        workshop.offer(&PLUGINS);
        w.until("the heading", |rt| drawn(rt, heading) && switchable_now(rt));
        nothing_here(&w);
    }
}

/// With a change for Prefrontal as well, the batch still goes, once, over
/// the pairing to the computer that holds the Fonso, when the plugin
/// switch beside it was left behind by new offers.
#[test]
fn the_rest_of_a_save_stands_when_its_switch_is_left_behind() {
    mixed_save(false);
}

/// A fresh press may save the remaining change, but a press held from the
/// two-change review cannot be spent on a different batch.
#[test]
fn a_held_mixed_save_cannot_shrink_to_one_change() {
    mixed_save(true);
}

/// The window on the workshop, which shares `shared` and saves a batch as
/// Agent Coordination's pinned reply does.
fn saving_there(shared: &[Op]) -> (Paired, Arc<Recorder>) {
    let agent = focus_agent();
    let workshop = plugin_computer(&agent, &listed("granted"));
    let configured = json_of(include_str!(
        "../../../fixtures/agent-configuration-v1.5/samples.json"
    ))["configure"]["reply"]
        .clone();
    workshop.reply("agent.configure", bytes(&configured));
    workshop.offer(shared);
    let mut w = on_workshop(&workshop);
    w.until("the workshop's plugins", switchable_now);
    (w, workshop)
}

/// Turns a capability off on the Tools tab.
fn untick_shell(w: &mut Paired) {
    w.rt.update(|s, tx| persona_config::pick_tab(s, Tab::Tools, tx));
    settle(&mut w.rt, 3);
    let shell = alfonso_core::panes::persona_config::Item::capability("shell.exec/v1");
    w.rt.update(move |s, tx| persona_config::toggle(s, &shell, tx));
    settle(&mut w.rt, 3);
}

/// Whether Save, as drawn, takes a press.
fn save_on(rt: &Runtime<App>) -> bool {
    let save = rt
        .elements()
        .into_iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some(persona_config::SAVE))
        .expect("Save");
    !save.disabled
}

/// A paired computer that shares its plugins but not the change of what a
/// Fonso is made of takes no such change, by pointer or by a press kept from
/// before: Save is off and the foot says why, naming the computer. The same
/// page still switches a plugin there, once the other change is undone.
#[test]
fn a_computer_that_shares_no_configuration_change_takes_none_and_the_foot_says_so() {
    let (mut w, workshop) = saving_there(&PLUGINS);
    let words = "Workshop doesn\u{2019}t share this with this app yet.";
    assert_eq!(note(&w), None);
    untick_shell(&mut w);
    w.idle();
    assert_eq!(note(&w).as_deref(), Some(words));
    assert!(!save_on(&w.rt));
    crate::gate::take_authorized();
    let kept = persona_config::save_as_drawn(&w.rt.state, crate::state::FIRST).unwrap();
    save(&mut w);
    w.rt.update(|s, tx| kept(s, tx));
    w.rt.update(persona_config::save);
    w.idle();
    assert!(crate::gate::take_authorized().is_empty());
    let configures = |workshop: &Recorder| {
        let asked = workshop.asked();
        asked.iter().any(|asked| asked.method == "agent.configure")
    };
    assert!(!configures(&workshop));
    nothing_here(&w);

    untick_shell(&mut w);
    assert_eq!(note(&w), None, "nothing is left to save");
    w.rt.update(|s, tx| persona_config::pick_tab(s, Tab::Plugins, tx));
    settle(&mut w.rt, 3);
    switch(&mut w, DRIVE);
    assert_eq!(note(&w).as_deref(), Some("1 change"));
    assert!(save_on(&w.rt));
    save(&mut w);
    w.until("the switch on the workshop", |_| {
        workshop.answered(GRANT) > 0
    });
    w.idle();
    assert_eq!(writes(&workshop, GRANT).len(), 1);
    assert!(!configures(&workshop));
    nothing_here(&w);
}

/// The workshop starts another session over the same link, with the same
/// revision to read. A press from before it is worth nothing after it: the
/// configuration is read again first, and a press made then goes once, over
/// the new session.
#[test]
fn a_press_from_before_the_workshops_new_session_sends_nothing_over_it() {
    let (mut w, workshop) = saving_there(&MIXED);
    untick_shell(&mut w);
    w.idle();
    assert!(save_on(&w.rt));
    let agent = w.agent.clone();
    let link = w.rt.state.data.binding_number(&agent);
    let kept = persona_config::save_as_drawn(&w.rt.state, crate::state::FIRST).unwrap();
    let reads = |workshop: &Recorder| workshop.answered("agent.configuration");
    let read = reads(&workshop);
    crate::gate::take_authorized();
    let asked = |workshop: &Recorder| -> Vec<bool> {
        let asked = workshop.asked();
        let configures = asked
            .iter()
            .filter(|asked| asked.method == "agent.configure");
        configures.map(|asked| asked.write).collect()
    };
    // The press is let through while the session it was reviewed on is still
    // there, and that session ends before the change is handed to it.
    workshop.hold_changes();
    w.rt.update(|s, tx| kept(s, tx));
    assert_eq!(crate::gate::take_authorized().len(), 1);
    w.until("the press on its way", |_| {
        workshop.changes_waiting() > 0 || !asked(&workshop).is_empty()
    });
    workshop.replace_session();
    workshop.release_changes();
    w.until("a read over the new session", |_| reads(&workshop) > read);
    w.idle();
    assert!(
        asked(&workshop).is_empty(),
        "it was not held to the session it was reviewed on"
    );
    w.until("Save after that read", save_on);
    assert_eq!(
        w.rt.state.data.binding_number(&agent),
        link,
        "one link throughout"
    );
    assert_eq!(
        note(&w).as_deref(),
        Some("1 change"),
        "nothing is said of it"
    );
    w.rt.update(|s, tx| kept(s, tx));
    w.idle();
    assert!(asked(&workshop).is_empty(), "the kept press was sent");

    save(&mut w);
    w.until("the batch on the workshop", |_| {
        workshop.answered("agent.configure") > 0
    });
    w.idle();
    assert_eq!(asked(&workshop), [true], "once, as a change");
    nothing_here(&w);
}

fn mixed_save(hold: bool) {
    let (mut w, workshop) = saving_there(&MIXED);
    let agent = w.agent.clone();
    switch(&mut w, DRIVE);
    untick_shell(&mut w);
    assert_eq!(note(&w).as_deref(), Some("2 changes"));
    let [x, y, width, height] = rect_of(&w.rt, persona_config::SAVE).expect("Save");
    let (x, y) = (x + width / 2., y + height / 2.);
    if hold {
        crate::gate::take_authorized();
        w.rt.pointer_move(x, y);
        w.rt.pointer_down(x, y);
    }
    let before = at(&w);
    let listed = lists(&workshop);
    workshop.offer(&MIXED);
    let agent_now = agent.clone();
    w.until("the new offers", |rt| {
        plugins_at(&rt.state.data, &agent_now) != before
    });
    w.until("the list read over them", |_| {
        lists(&workshop) == listed + 1
    });
    w.idle();
    assert_eq!(note(&w).as_deref(), Some("1 change"), "the batch stays");
    if hold {
        w.rt.pointer_up(x, y);
        w.idle();
        assert!(
            writes(&workshop, "agent.configure").is_empty(),
            "the held click sent a different batch"
        );
        assert!(writes(&workshop, GRANT).is_empty());
        assert!(crate::gate::take_authorized().is_empty());
        assert_eq!(note(&w).as_deref(), Some("1 change"));
    }
    crate::gate::take_authorized();
    save(&mut w);
    w.until("the batch on the workshop", |_| {
        workshop.answered("agent.configure") > 0
    });
    w.idle();
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_ne!(authorized[0].kind, SAVE_KIND, "the press named a switch");
    let batches = workshop
        .asked()
        .iter()
        .filter(|asked| asked.method == "agent.configure")
        .count();
    assert_eq!(batches, 1);
    assert!(writes(&workshop, GRANT).is_empty());
    nothing_here(&w);
}
