//! A Save that changes the Fonso's configuration together with a plugin or
//! an ability. Each is a request of its own with an answer of its own, and
//! what one press let through goes whole or not at all. A plugin or an
//! ability turned on is never turned on again without another press for it,
//! whatever its list says or fails to say afterwards.
//!
//! The lists of plugins and abilities, and the answers to their changes, are
//! the ones pinned from Service Connections and from Browser and Computer
//! Use.

use super::*;
use crate::dialog::persona_config::ability_scenes::{CALENDAR, reply as ability_reply};
use crate::dialog::persona_config::scenes::plugins_reply;

/// A plugin that is off as listed.
const DRIVE: &str = "@cortexkit/plugin-drive";
/// A calendar the choices of [`CALENDAR`], off as listed, have to pick.
const WORK: &str = "s77c223629b2459a5a2808aca";

const PLUGIN_GRANT: &str = "plugin_access.grant";
const ABILITY_GRANT: &str = "ability_access.grant";
const LISTS: [Op; 2] = [Op::PluginAccessList, Op::AbilityAccessList];

fn switched(case: &str) -> Value {
    let switches = include_str!("../../../../../../fixtures/plugin-access-v1.8/switch.json");
    serde_json::from_str::<Value>(switches).unwrap()[case].clone()
}

/// The person did not pass the check a plugin's grant asks for.
fn plugin_declined() -> Result<Vec<u8>, PairedError> {
    let refusals = include_str!(
        "../../../../../../fixtures/plugin-access-v1.8/switch-confirmation-refusals.json"
    );
    let refusals: Value = serde_json::from_str(refusals).unwrap();
    let error = &refusals["operator_declined"]["error"];
    Err(PairedError::Refused {
        code: error["code"].as_str().unwrap().into(),
        message: error["message"].as_str().unwrap().into(),
        detail: None,
    })
}

/// The pinned list of plugins, with [`DRIVE`] at `state`, or without it.
fn plugins(state: Option<&str>) -> Value {
    let mut list = plugins_reply("granted");
    let rows = list["result"]["plugins"].as_array_mut().unwrap();
    match state {
        Some(state) => {
            let drive = rows.iter_mut().find(|row| row["package"] == DRIVE);
            drive.unwrap()["state"] = json!(state);
        }
        None => rows.retain(|row| row["package"] != DRIVE),
    }
    list
}

fn ability(name: &str) -> Value {
    serde_json::from_str(ability_reply(name)).unwrap()
}

/// What the holder gives of plugins and abilities: none of the ones these
/// tests change is on.
fn lists() -> [(Op, Value); 7] {
    [
        (Op::PluginAccessList, plugins(Some("none"))),
        (Op::PluginAccessGrant, switched("grant")),
        (Op::PluginAccessRevoke, switched("revoke")),
        (Op::AbilityAccessList, ability("list.none")),
        (Op::AbilityAccessChoices, ability("choices.ungranted")),
        (Op::AbilityAccessGrant, ability("grant")),
        (Op::AbilityAccessRevoke, ability("revoke")),
    ]
}

impl Page {
    /// Made of, open with everything read, the plugins and abilities too, and
    /// nothing changed.
    fn open_with_access(on: On) -> Self {
        let mut page = Self::over(on, true, &lists());
        page.open_made_of();
        page.settled();
        page.listed();
        page
    }

    /// Waits until the lists of plugins and abilities asked for last have
    /// answered, and no other is wanted.
    #[track_caller]
    fn listed(&mut self) {
        self.until("the plugins and abilities", |page| {
            let held = page.rt.state.data.configurations.of(&page.agent);
            held.is_some_and(|held| {
                let plugins = held.plugins.is_some() && !held.plugins_due;
                let abilities = held.abilities.is_some() && !held.abilities_due;
                let on_the_way = held.plugins_in_flight || held.abilities_in_flight;
                plugins && abilities && !on_the_way
            })
        });
        self.idle();
    }

    /// Has both lists read again, as they are after an answer.
    fn list_again(&mut self) {
        let agent = self.agent.clone();
        self.update(|s, _| {
            read_plugins_again(&mut s.data, &agent);
            read_abilities_again(&mut s.data, &agent);
        });
    }

    /// How the holder answers `op` from now on.
    fn answers(&self, op: Op, answer: Result<Vec<u8>, PairedError>) {
        self.holder.replace_answer(op.name(), json!({}), answer);
    }

    /// Holds back the next answer to `op` until the sender is used.
    fn hold(&self, op: Op) -> oneshot::Sender<()> {
        self.holder.pause_reply(op.name())
    }

    fn at(&self) -> AccessAt {
        plugins_at(&self.rt.state.data, &self.agent).expect("where its plugins are")
    }

    /// Presses the plugin's check.
    fn switch_drive(&mut self) {
        let key = page::plugin_key_at(&self.at(), DRIVE, "check");
        self.press_on(Tab::Abilities, &key);
    }

    /// Turns the ability on, with one calendar for it to read.
    fn tick_calendar(&mut self) {
        let at = self.at();
        self.press_on(
            Tab::Abilities,
            &page::ability_key_at(&at, CALENDAR, "check"),
        );
        self.until("what the ability may reach", |page| {
            let held = page.rt.state.data.configurations.of(&page.agent);
            held.unwrap().choices.contains_key(CALENDAR)
        });
        self.frame();
        self.press_on(
            Tab::Abilities,
            &page::ability_key_at(&at, CALENDAR, "reads"),
        );
        let pick = format!("pick-calendar-{WORK}");
        self.press_on(Tab::Abilities, &page::ability_key_at(&at, CALENDAR, &pick));
    }

    /// Made of with a tool and a skill changed, and the plugin turned on.
    fn with_three_changes(on: On) -> Self {
        let mut page = Self::open_with_access(on);
        page.turn_tool_on();
        page.choose(FOLLOWS, "Search");
        page.switch_drive();
        assert_eq!(page.note().as_deref(), Some("3 changes"), "{on:?}");
        page
    }
}

fn methods(parts: &[Value]) -> Vec<&str> {
    let methods = parts.iter().map(|part| part["method"].as_str().unwrap());
    methods.collect()
}

/// A Save of a skill alone is one request, though the page has plugins and
/// abilities that could be turned on.
#[test]
fn a_save_of_a_skill_alone_turns_nothing_on() {
    for on in BOTH {
        let case = format!("{on:?}");
        let mut page = Page::open_with_access(on);
        page.choose(FOLLOWS, "Search");
        let parts = page.press_save(&case);
        page.until("the end of the page", |page| !page.saving());
        page.idle();
        assert_eq!(methods(&parts), [CONFIGURE], "{case}");
        page.check_went(0, &parts, &case);
        assert!(!page.page_open(), "{case}: it did what was asked");
    }
}

/// How the parts of one Save are answered.
#[derive(Clone, Copy, Debug)]
enum Answers {
    BothSaved,
    /// The skills are another inventory than the one chosen from.
    SkillsRefused,
    /// The configuration's change is refused for a reason of its own.
    ChangeRefused,
    /// The person didn't pass the check the plugin's grant asks for.
    GrantDeclined,
}

/// A tool, a skill and a plugin saved in one press: the configuration's
/// change and the plugin's grant go once each, and each has its own outcome,
/// whichever is answered first. Until both are, nothing more is sent. What
/// was refused is all there is left to save, and pressing Save for that
/// never turns the plugin on again.
fn a_mixed_save_turns_the_plugin_on_once(on: On) {
    use Answers::*;
    for grant_first in [false, true] {
        for answers in [BothSaved, SkillsRefused, ChangeRefused, GrantDeclined] {
            let case = format!("{on:?}, the grant first: {grant_first}, {answers:?}");
            mixed(on, grant_first, answers, &case);
        }
    }
}

#[test]
fn waiting_controls_details_shared_save() {
    for (name, tab) in [
        ("Abilities", Tab::Abilities),
        ("Skills", Tab::Skills),
        ("Automations", Tab::Flows),
    ] {
        let mut window = Page::with_three_changes(On::Here);
        window.update(|s, tx| page::pick_tab(s, tab, tx));
        window.frame();
        window.apart();
        assert!(window.save_on(), "{name}");
        let configure = window.hold(Op::CoreAgentConfigure);
        let grant = window.hold(Op::PluginAccessGrant);
        window.make_saved();
        let on = plugins(Some("granted")).to_string();
        window.answers(Op::PluginAccessList, Ok(on.into_bytes()));
        window.update(|_, tx| crate::ui::focus(tx, page::SAVE));
        window.frame();
        let holder = window.holder.clone();
        let seen = window.with(|rt| {
            crate::test_support::waiting::observe(
                rt,
                page::SAVE,
                |_| holder.asked().iter().filter(|asked| asked.write).count() == 2,
                |_| {
                    configure.send(()).unwrap();
                    grant.send(()).unwrap();
                },
                |rt| {
                    holder.answered(CONFIGURE) + holder.answered(PLUGIN_GRANT) == 2
                        && rect_of(rt, page::SAVE).is_none()
                },
            )
        });
        let moved = seen.while_waiting();
        assert!(moved.is_empty(), "{name} / Save: {moved:#?}");
        assert_eq!(
            seen.focus_problem(),
            None,
            "{name} / Save lost focus or didn't dim"
        );
    }
}

#[test]
fn a_mixed_save_turns_the_plugin_on_once_here() {
    a_mixed_save_turns_the_plugin_on_once(On::Here);
}

#[test]
fn a_mixed_save_turns_the_plugin_on_once_on_the_workshop() {
    a_mixed_save_turns_the_plugin_on_once(On::Workshop);
}

fn mixed(on: On, grant_first: bool, answers: Answers, case: &str) {
    let mut page = Page::with_three_changes(on);
    let changes = [tool_on(), choice(FOLLOWS, "search")];
    let drawn = page.kept_press();
    match answers {
        Answers::BothSaved => {}
        Answers::SkillsRefused => page.answer_saves(refused("skill_inventory_stale")),
        Answers::ChangeRefused => page.answer_saves(refused("delivery_not_allowed")),
        Answers::GrantDeclined => page.answers(Op::PluginAccessGrant, plugin_declined()),
    }
    let configure = page.hold(Op::CoreAgentConfigure);
    let grant = page.hold(Op::PluginAccessGrant);
    let parts = page.press_save(case);
    assert_eq!(methods(&parts), [CONFIGURE, PLUGIN_GRANT], "{case}");
    page.until("both on their computer", |page| page.written().len() == 2);
    page.check_sent(&parts[0]["params"], &changes, 7, Some("A"));
    page.sends_nothing(&drawn, case);

    if matches!(answers, Answers::BothSaved | Answers::GrantDeclined) {
        page.make_saved();
    }
    if !matches!(answers, Answers::GrantDeclined) {
        let on = plugins(Some("granted")).to_string();
        page.answers(Op::PluginAccessList, Ok(on.into_bytes()));
    }
    let (first, second) = if grant_first {
        (grant, configure)
    } else {
        (configure, grant)
    };
    first.send(()).unwrap();
    page.until("the first answer", |page| {
        let answered = |method| page.holder.answered(method);
        answered(CONFIGURE) + answered(PLUGIN_GRANT) == 1
    });
    page.idle();
    assert!(page.page_open(), "{case}: before the other answer");
    assert_eq!(page.saving(), grant_first, "{case}: one is still out");
    page.sends_nothing(&drawn, case);
    second.send(()).unwrap();
    page.until("the second answer", |page| {
        page.holder.answered(CONFIGURE) + page.holder.answered(PLUGIN_GRANT) == 2
    });
    page.idle();
    page.check_went(0, &parts, case);

    let first = &parts[0]["params"];
    match answers {
        Answers::BothSaved => assert!(!page.page_open(), "{case}: it did what was asked"),
        Answers::SkillsRefused => {
            page.settled();
            assert_eq!(page.note().as_deref(), Some(SKILLS_CHANGED), "{case}");
            assert_eq!(page.draft().change_count(), 1, "{case}: the tool");
            page.choose(FOLLOWS, "Search");
            assert_eq!(page.note().as_deref(), Some("2 changes"), "{case}");
            page.answer_saves(saved());
            let again = page.sends_once(case);
            page.check_sent(&again, &changes, 7, Some("A"));
            assert_ne!(again["requestKey"], first["requestKey"], "{case}");
        }
        Answers::ChangeRefused => {
            assert_eq!(page.draft().change_count(), 2, "{case}");
            page.answer_saves(saved());
            let again = page.sends_once(case);
            assert_eq!(again, *first, "{case}: not the same request");
        }
        Answers::GrantDeclined => {
            page.settled();
            assert!(page.page_open(), "{case}");
            page.update(|s, tx| page::pick_tab(s, Tab::Abilities, tx));
            page.frame();
            assert!(page.says("stays off."), "{case}: the plugin's row says why");
            assert_eq!(page.note(), None, "{case}: nothing is left to save");
            assert!(!page.save_on(), "{case}");
            let mut off = tool_on();
            off["checked"] = json!(false);
            page.turn_tool_on();
            let sent = page.sends_once(case);
            page.check_sent(&sent, &[off], 8, None);
        }
    }
    assert_eq!(page.count(PLUGIN_GRANT), 1, "{case}");
}

/// The Fonso changes in the moment between the page letting a press through
/// and the press going out. No part of it goes, none is left on its way and
/// none is shown as saved: every change is still waiting. Once the Fonso is
/// read again, one new press sends each part once.
#[test]
fn a_mixed_save_overtaken_on_its_way_out_sends_no_part() {
    for on in BOTH {
        let case = format!("{on:?}");
        let mut page = Page::with_three_changes(on);
        page.tick_calendar();
        assert_eq!(page.note().as_deref(), Some("4 changes"), "{case}");
        let reads = page.reads();
        let read = page.hold_read();
        let (watch, event) = (page.watch.clone().unwrap(), page.event("changed"));
        let agent = page.agent.clone();
        page.update(|s, _| {
            s.data.agent_dialogs.before_save = Some(Box::new(move |s| {
                watch.send(event).unwrap();
                let deadline = Instant::now() + Duration::from_secs(10);
                while !unheard(s, &agent) {
                    assert!(Instant::now() < deadline, "the hint never came");
                    std::thread::sleep(Duration::from_millis(1));
                }
            }));
        });
        page.press_save(&case);
        // Here the page asks first whether the plugin has a permission to sign.
        page.until("the page letting it through", |page| {
            page.rt.state.data.agent_dialogs.before_save.is_none()
        });
        page.until("the read the hint asks for", |page| page.reads() > reads);
        page.idle();
        assert_eq!(page.written(), [] as [Value; 0], "{case}");
        assert!(page.page_open() && !page.saving(), "{case}");
        assert_eq!(page.note().as_deref(), Some("4 changes"), "{case}");
        assert!(!page.save_on(), "{case}: before the Fonso is read again");

        read.send(()).unwrap();
        page.settled();
        assert_eq!(page.reads(), reads + 1, "{case}");
        assert_eq!(page.note().as_deref(), Some("4 changes"), "{case}");
        // A part still on its way would keep Save off.
        let parts = page.press_save(&case);
        let expected = [CONFIGURE, PLUGIN_GRANT, ABILITY_GRANT];
        assert_eq!(methods(&parts), expected, "{case}");
        let changes = [tool_on(), choice(FOLLOWS, "search")];
        page.check_sent(&parts[0]["params"], &changes, 7, Some("A"));
        page.until("the end of the page", |page| page.written().len() == 3);
        page.idle();
        page.check_went(0, &parts, &case);
        assert!(!page.page_open(), "{case}: it did what was asked");
    }
}

/// One of a plugin and an ability is turned on and the other declined, and
/// the configuration's change is refused, so there is more to save. Neither
/// the list of plugins nor that of abilities shows the one turned on as on:
/// first the lists asked for before that Save are still out, then they
/// answer as things were, and the ones after them fail. Pressing Save again
/// never sends the one that was turned on, though its list still has it off.
/// A declined ability stays ticked, so each press names it and sends it once
/// more; a declined plugin is off again, and goes no more.
#[test]
fn what_was_turned_on_is_not_sent_again_over_lists_from_before() {
    for on in BOTH {
        for access_first in [false, true] {
            for plugin_lands in [false, true] {
                let case =
                    format!("{on:?}, access first: {access_first}, the plugin: {plugin_lands}");
                stale_lists(on, access_first, plugin_lands, &case);
            }
        }
    }
}

fn stale_lists(on: On, access_first: bool, plugin_lands: bool, case: &str) {
    let mut page = Page::open_with_access(on);
    page.turn_tool_on();
    page.switch_drive();
    page.tick_calendar();
    assert_eq!(page.note().as_deref(), Some("3 changes"), "{case}");
    page.answer_saves(refused("delivery_not_allowed"));
    if plugin_lands {
        let declined = ability("declined").to_string();
        page.answers(Op::AbilityAccessGrant, Ok(declined.into_bytes()));
    } else {
        page.answers(Op::PluginAccessGrant, plugin_declined());
    }
    let asked = LISTS.map(|op| page.asked(op.name()).len());
    let early = LISTS.map(|op| page.hold(op));
    page.list_again();
    page.until("the lists asked for before the Save", |page| {
        LISTS.map(|op| page.asked(op.name()).len()) == asked.map(|asked| asked + 1)
    });

    let configure = page.hold(Op::CoreAgentConfigure);
    let access = page.hold(Op::PluginAccessGrant);
    let parts = page.press_save(case);
    let expected = [CONFIGURE, PLUGIN_GRANT, ABILITY_GRANT];
    assert_eq!(methods(&parts), expected, "{case}");
    page.until("both on their computer", |page| page.written().len() == 2);
    if access_first {
        access.send(()).unwrap();
        page.until("the ability's turn", |page| page.written().len() == 3);
        page.idle();
        assert!(!page.save_on(), "{case}: the other is still out");
        configure.send(()).unwrap();
    } else {
        configure.send(()).unwrap();
        page.until("the first answer", |page| !page.saving());
        page.idle();
        assert!(!page.save_on(), "{case}: the others are still out");
        access.send(()).unwrap();
    }
    page.until("every answer", |page| {
        page.holder.answered(ABILITY_GRANT) == 1 && !page.saving()
    });
    page.idle();
    page.check_went(0, &parts, case);

    for op in LISTS {
        page.answers(op, refused("unavailable"));
    }
    let left: &[&str] = if plugin_lands {
        &[CONFIGURE, ABILITY_GRANT]
    } else {
        &[CONFIGURE]
    };
    let mut early = Some(early);
    for lists in ["still out", "as before, then none"] {
        let case = format!("{case}, the lists: {lists}");
        if lists != "still out" {
            for list in early.take().unwrap() {
                list.send(()).unwrap();
            }
            page.listed();
            let held = page.rt.state.data.configurations.of(&page.agent).unwrap();
            assert!(held.plugins_failed.is_some(), "{case}");
            assert!(held.abilities_failed.is_some(), "{case}");
        }
        let before = page.written().len();
        let parts = page.press_save(&case);
        assert_eq!(methods(&parts), left, "{case}");
        page.until("what was left", |page| {
            page.written().len() == before + left.len() && !page.saving()
        });
        page.idle();
        page.check_went(before, &parts, &case);
    }
    let abilities = if plugin_lands { 3 } else { 1 };
    assert_eq!(page.count(PLUGIN_GRANT), 1, "{case}");
    assert_eq!(page.count(ABILITY_GRANT), abilities, "{case}: one a press");
}

/// A plugin's grant whose answer is lost, or that failed the check it asks
/// for, is followed only by a read of the list. Whether that read says the
/// plugin is off or fails too, the grant isn't sent again, by itself or with
/// the next Save. Only the person switching the plugin on again sends
/// another.
#[test]
fn a_grant_that_was_lost_or_declined_goes_again_only_when_switched_again() {
    for on in BOTH {
        for declined in [false, true] {
            for list_fails in [false, true] {
                let case = format!("{on:?}, declined: {declined}, the list fails: {list_fails}");
                let mut page = Page::open_with_access(on);
                page.turn_tool_on();
                page.switch_drive();
                page.answer_saves(refused("delivery_not_allowed"));
                let answer = if declined { plugin_declined() } else { lost() };
                page.answers(Op::PluginAccessGrant, answer);
                if list_fails {
                    page.answers(Op::PluginAccessList, refused("unavailable"));
                }
                let listed = page.asked(LISTS[0].name()).len();
                let parts = page.press_save(&case);
                assert_eq!(methods(&parts), [CONFIGURE, PLUGIN_GRANT], "{case}");
                page.until("the list after the grant", |page| {
                    page.asked(LISTS[0].name()).len() > listed && !page.saving()
                });
                page.listed();
                page.check_went(0, &parts, &case);
                let failed = page.rt.state.data.configurations.of(&page.agent);
                let failed = failed.unwrap().plugins_failed.is_some();
                assert_eq!(failed, list_fails, "{case}");

                let again = page.sends_once(&case);
                assert_eq!(again, parts[0]["params"], "{case}");
                assert_eq!(page.count(PLUGIN_GRANT), 1, "{case}");

                page.switch_drive();
                let before = page.written().len();
                let parts = page.press_save(&case);
                assert_eq!(methods(&parts), [CONFIGURE, PLUGIN_GRANT], "{case}");
                page.until("both once more", |page| page.written().len() > before + 1);
                page.idle();
                page.check_went(before, &parts, &case);
            }
        }
    }
}

/// A plugin that is gone from its list, or whose switch its computer no
/// longer shares, takes no part in the Save it was marked for. A press from
/// before sends nothing; one made since sends the rest.
#[test]
fn a_withdrawn_plugin_takes_no_part_in_the_save() {
    for (on, unshared) in [
        (On::Here, false),
        (On::Workshop, false),
        (On::Workshop, true),
    ] {
        let case = format!("{on:?}, no longer shared: {unshared}");
        let mut page = Page::with_three_changes(on);
        let drawn = page.kept_press();
        if unshared {
            let shared = CONFIGURATION.into_iter().chain([Op::PluginAccessList]);
            page.holder.offer(&shared.collect::<Vec<_>>());
            page.until("the offers", |page| {
                let place = plugin_place(&page.rt.state.data, &page.agent);
                place.is_some_and(|place| !place.switchable)
            });
            page.settled();
        } else {
            let gone = plugins(None).to_string();
            page.answers(Op::PluginAccessList, Ok(gone.into_bytes()));
            page.list_again();
            page.frame();
            page.listed();
        }
        assert_eq!(page.note().as_deref(), Some("2 changes"), "{case}");
        page.nothing_from(&drawn, &case);
        assert_eq!(page.written(), [] as [Value; 0], "{case}");

        let sent = page.sends_once(&case);
        let changes = [tool_on(), choice(FOLLOWS, "search")];
        page.check_sent(&sent, &changes, 7, Some("A"));
        assert_eq!(page.written().len(), 1, "{case}: the plugin went too");
    }
}

/// Pressing Save again while the first press is on its way, in the same
/// moment or later, by the button or by the keyboard, sends nothing more.
#[test]
fn a_mixed_save_pressed_again_sends_nothing_more() {
    for on in BOTH {
        let case = format!("{on:?}");
        let mut page = Page::with_three_changes(on);
        let held = [Op::CoreAgentConfigure, Op::PluginAccessGrant].map(|op| page.hold(op));
        let drawn = page.kept_press();
        page.apart();
        take_authorized();
        page.update(|s, tx| {
            drawn(s, tx);
            drawn(s, tx);
        });
        page.click_save();
        page.key_save();
        page.until("both on their computer", |page| page.written().len() == 2);
        page.idle();
        assert_eq!(take_authorized().len(), 1, "{case}: one press passed");
        page.sends_nothing(&drawn, &case);
        for answer in held {
            answer.send(()).unwrap();
        }
        page.until("both answers", |page| !page.saving());
        page.idle();
        assert_eq!(page.written().len(), 2, "{case}");
        assert_eq!(page.count(PLUGIN_GRANT), 1, "{case}");
        assert!(!page.page_open(), "{case}: it did what was asked");
    }
}

/// The Fonso moves to the other computer with a tool, a skill and a plugin
/// changed. No press sends any of it, to either computer, and once the Fonso
/// is back a press from before still sends nothing. A new one sends what the
/// page then counts as changed.
#[test]
fn a_mixed_save_pressed_after_a_move_sends_no_part() {
    for on in BOTH {
        let case = format!("{on:?}");
        let mut page = Page::with_three_changes(on);
        let drawn = page.kept_press();
        page.move_away();
        page.sends_nothing(&drawn, &case);
        assert_eq!(page.written(), [] as [Value; 0], "{case}");

        page.move_back();
        page.settled();
        page.listed();
        page.nothing_from(&drawn, &case);
        assert_eq!(page.written(), [] as [Value; 0], "{case}");
        let counted = page.note().expect("what is left to save");
        let parts = page.press_save(&case);
        let changes = [tool_on(), choice(FOLLOWS, "search")];
        page.check_sent(&parts[0]["params"], &changes, 7, Some("A"));
        let marked = changes.len() + parts.len() - 1;
        assert_eq!(counted, format!("{marked} changes"), "{case}");
        page.until("every part on its computer", |page| {
            page.written().len() == parts.len()
        });
        page.idle();
        page.check_went(0, &parts, &case);
    }
}

/// The workshop starts another session over the link it has while a Save is
/// on its way to it. That the link is the same doesn't show that what was
/// read before still holds there, so no part goes over the new session.
/// Nothing is left on its way or shown as saved. The Fonso is read again,
/// and only a new press sends the changes.
#[test]
fn a_mixed_save_never_goes_over_a_session_it_was_not_made_over() {
    let case = "another session";
    let mut page = Page::with_three_changes(On::Workshop);
    let drawn = page.kept_press();
    let binding = page.rt.state.data.binding_number(&page.agent);
    let reads = page.reads();
    page.holder.hold_changes();
    let parts = page.press_save(case);
    assert_eq!(methods(&parts), [CONFIGURE, PLUGIN_GRANT]);
    page.until("both on their way", |page| {
        page.holder.changes_waiting() == 2
    });
    page.holder.replace_session();
    page.holder.release_changes();
    page.until("a read over the new session", |page| page.reads() > reads);
    page.settled();
    page.listed();
    assert_eq!(page.written(), [] as [Value; 0]);
    assert!(page.page_open() && !page.saving());
    let now = page.rt.state.data.binding_number(&page.agent);
    assert_eq!(now, binding, "one link throughout");
    page.nothing_from(&drawn, case);
    assert_eq!(page.written(), [] as [Value; 0]);

    assert_eq!(page.note().as_deref(), Some("2 changes"));
    let sent = page.sends_once(case);
    let changes = [tool_on(), choice(FOLLOWS, "search")];
    page.check_sent(&sent, &changes, 7, Some("A"));
    assert_ne!(sent["requestKey"], parts[0]["params"]["requestKey"]);
    assert_eq!(page.written().len(), 1);
}
