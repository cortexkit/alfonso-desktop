//! When Save takes a press and what becomes of one, in a window: it waits
//! for a read of what the Alfonso is made of that is still good, whatever
//! the press would send; a press sends every part once or none at all; an
//! answer counts only over the connection the press went over; and what an
//! answer confirmed of a plugin or an ability stands until a later list.
//! The stand-in for the services keeps what it is sent, so a later read
//! gives it back. Its skills are synthetic: no reply of Agent
//! Coordination's with a skill inventory has been recorded yet.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::{Hint, HintKind, SkillMode};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::dialog::details::tests::{Calls, default_reply, element, press, sent, show};
use crate::screen_tests::settle;
use crate::source::reach::fake::Recorder;

const SKILL: &str = "synthetic:one";
const DRIVE: &str = "@cortexkit/plugin-drive";
const CALENDAR: &str = "@cortexkit/ability-calendar";
const WRITES: [Op; 5] = [
    Op::CoreAgentConfigure,
    Op::PluginAccessGrant,
    Op::PluginAccessRevoke,
    Op::AbilityAccessGrant,
    Op::AbilityAccessRevoke,
];

/// How the stand-in answers one batch of changes.
enum Answered {
    /// It saves the batch, at the next revision.
    Saved,
    Refused(&'static str),
    /// No answer comes, and nothing says whether the batch was saved.
    Lost,
}

/// What the stand-in holds of the Alfonso.
pub(super) struct Service {
    pub(super) configuration: Value,
    plugins: Value,
    abilities: Value,
    /// Why it can't be asked what the Alfonso is made of, while it can't.
    pub(super) down: bool,
    /// How it answers each batch in turn; it saves any after them.
    answers: VecDeque<Answered>,
}

impl Service {
    fn new() -> Self {
        let mut configuration = scenes::case("fresh")["reply"].clone();
        configuration["result"]["revision"] = json!(7);
        configuration["result"]["skillInventory"] = json!({
            "revision": "synthetic-1", "unavailableSources": [], "items": [{
                "id": SKILL, "title": "Synthetic skill",
                "source": {"kind": "shared", "label": "Synthetic source"},
                "effective": "search", "default": "search", "override": null,
                "allowed": ["off", "search", "pinned"], "pinState": "absent",
            }],
        });
        Self {
            configuration,
            plugins: scenes::plugins_reply("granted"),
            abilities: serde_json::from_str(ability_scenes::reply("list.granted")).unwrap(),
            down: false,
            answers: VecDeque::new(),
        }
    }

    fn state(list: &mut Value, id: &str, name: &str, state: &str) {
        for row in list.as_array_mut().expect("the pinned rows") {
            if row[id] == name {
                row["state"] = json!(state);
            }
        }
    }

    fn configure(&mut self, params: &Value) -> Result<Value, CallError> {
        match self.answers.pop_front().unwrap_or(Answered::Saved) {
            Answered::Lost => {
                let lost = std::io::Error::other("the reply was lost");
                return Err(CallError::OutcomeUnknown(lost.into()));
            }
            Answered::Refused(code) => {
                let refusal = json!({"code": code, "message": "a synthetic refusal"});
                return Err(CallError::Module(serde_json::from_value(refusal).unwrap()));
            }
            Answered::Saved => {}
        }
        let held = &mut self.configuration["result"];
        for change in params["changes"].as_array().expect("the changes") {
            if change["kind"] == "skill" {
                let row = &mut held["skillInventory"]["items"][0];
                row["override"] = change["delivery"].clone();
                row["effective"] = change["delivery"].clone();
                continue;
            }
            for list in ["/capabilities", "/other/capabilities"] {
                let rows = held.pointer_mut(list).and_then(Value::as_array_mut);
                for row in rows.into_iter().flatten() {
                    if row["tag"] == change["id"] {
                        row["checked"] = change["checked"].clone();
                    }
                }
            }
        }
        let revision = held["revision"].as_u64().unwrap() + 1;
        held["revision"] = json!(revision);
        Ok(json!({"result": {"revision": revision}}))
    }

    fn answer(&mut self, op: Op, params: &Value) -> Result<Value, CallError> {
        Ok(match op {
            Op::CoreAgentConfiguration if self.down => {
                let down = std::io::Error::other("no link to Subconscious");
                return Err(CallError::NotSent(down.into()));
            }
            Op::CoreAgentConfiguration => self.configuration.clone(),
            Op::CoreAgentConfigure => return self.configure(params),
            Op::PluginAccessList => self.plugins.clone(),
            Op::PluginAccessGrant | Op::PluginAccessRevoke => {
                let state = if op == Op::PluginAccessGrant {
                    "granted"
                } else {
                    "none"
                };
                let package = params["package"].as_str().unwrap();
                Self::state(
                    &mut self.plugins["result"]["plugins"],
                    "package",
                    package,
                    state,
                );
                json!({"result": {"package": package, "state": state}})
            }
            Op::AbilityAccessList => self.abilities.clone(),
            Op::AbilityAccessChoices => {
                serde_json::from_str(ability_scenes::reply("choices.granted")).unwrap()
            }
            Op::AbilityAccessRevoke => {
                Self::state(
                    &mut self.abilities["result"]["abilities"],
                    "ability",
                    CALENDAR,
                    "none",
                );
                serde_json::from_str(ability_scenes::reply("revoke")).unwrap()
            }
            other => panic!("the stand-in has no answer to {}", other.name()),
        })
    }
}

/// The page open over the details of the sample Alfonso, with nothing
/// changed yet.
pub(super) struct Page {
    pub(super) rt: Runtime<App>,
    pub(super) agent: String,
    calls: Calls,
    pub(super) service: Rc<RefCell<Service>>,
}

/// One change a person makes on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edit {
    Tool,
    Skill,
    Plugin,
    Ability,
}

#[test]
fn waiting_controls_skills_check_read() {
    observe_check_read(Tab::Skills, Edit::Skill);
}

#[test]
fn waiting_controls_tools_check_read() {
    observe_check_read(Tab::Tools, Edit::Tool);
}

#[test]
fn waiting_controls_tools_save() {
    use crate::test_support::waiting::observe;

    for lost in [false, true] {
        let mut page = Page::open();
        page.edit(Edit::Tool);
        if lost {
            page.service.borrow_mut().answers.push_back(Answered::Lost);
        }
        let release = hold_configuration(&mut page.rt, Op::CoreAgentConfigure);
        page.rt.update(|_, tx| crate::ui::focus(tx, SAVE));
        settle(&mut page.rt, 3);
        let calls = page.calls.clone();
        let seen = observe(
            &mut page.rt,
            SAVE,
            |_| sent(&calls, Op::CoreAgentConfigure).len() == 1,
            release,
            |rt| {
                if lost {
                    note(rt).is_some_and(|words| words.contains("may have been saved"))
                } else {
                    page_done(rt)
                }
            },
        );
        let moved = seen.while_waiting();
        assert!(moved.is_empty(), "lost={lost}: {moved:?}");
        assert!(
            seen.waits_with_focus(),
            "lost={lost}: {:?}",
            seen.focus_problem()
        );
        assert_eq!(page.writes(), ["agent.configure"]);
    }
}

fn observe_check_read(tab: Tab, edit: Edit) {
    use crate::test_support::waiting::observe;

    let mut page = Page::open();
    show_tab(&mut page.rt, tab);
    page.edit(edit);
    page.service.borrow_mut().down = true;
    let agent = page.agent.clone();
    page.rt.update(|s, _| Page::hint(s, &agent));
    page.until("the read’s refusal", Page::failed);
    let reads = page.reads();
    page.service.borrow_mut().down = false;
    let release = hold_configuration(&mut page.rt, Op::CoreAgentConfiguration);
    page.rt.update(|_, tx| crate::ui::focus(tx, CHECK_READ));
    settle(&mut page.rt, 3);
    let calls = page.calls.clone();
    let seen = observe(
        &mut page.rt,
        CHECK_READ,
        |_| sent(&calls, Op::CoreAgentConfiguration).len() == reads + 1,
        release,
        |rt| element(rt, |e| e.key.as_deref() == Some(SAVE) && !e.disabled).is_some(),
    );
    let moved = seen.while_waiting();
    assert!(moved.is_empty(), "{tab:?}: {moved:?}");
    assert!(
        seen.waits_with_focus(),
        "{tab:?}: {:?}",
        seen.focus_problem()
    );
    assert_eq!(
        seen.first_and_last_waiting_labels(),
        (Some("Check again"), Some("Checking…"))
    );
    assert_eq!(page.reads(), reads + 1);
    assert!(page.writes().is_empty());
}

impl Page {
    pub(super) fn open() -> Self {
        let (mut rt, agent, calls) = crate::dialog::details::tests::window();
        let service = Rc::new(RefCell::new(Service::new()));
        let (seen, answers) = (calls.clone(), service.clone());
        rt.update(move |s, _| {
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                let reads = [
                    Op::CoreAgentConfiguration,
                    Op::PluginAccessList,
                    Op::AbilityAccessList,
                    Op::AbilityAccessChoices,
                ];
                if !reads.contains(&op) && !WRITES.contains(&op) {
                    return default_reply(&seen, op, params);
                }
                let answer = answers.borrow_mut().answer(op, &params);
                seen.borrow_mut().push((op, params));
                answer.map(|reply| reply.to_string().into_bytes())
            }));
        });
        show(&mut rt, &agent);
        let mut page = Self {
            rt,
            agent,
            calls,
            service,
        };
        // What an ability reads is asked for only on its own tab.
        page.turn_to(alfonso_core::panes::persona_config::Tab::Abilities);
        page.until("everything it lists", |page| {
            let held = page.rt.state.data.configurations.of(&page.agent);
            page.now().draft.is_some()
                && held.is_some_and(|held| {
                    held.plugins.is_some()
                        && held.abilities.is_some()
                        && held.choices.contains_key(CALENDAR)
                })
        });
        page.turn_to(alfonso_core::panes::persona_config::Tab::Tools);
        settle(&mut page.rt, 1);
        crate::gate::take_authorized();
        page
    }

    fn turn_to(&mut self, tab: alfonso_core::panes::persona_config::Tab) {
        let id = self.agent.clone();
        self.rt.update(|s, tx| {
            crate::dialog::persona_config::scenes::on_tab(s, &id, tab, tx);
        });
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..60 {
            if done(self) {
                return;
            }
            settle(&mut self.rt, 1);
        }
        panic!("waited in vain for {what}");
    }

    /// Frames enough for every read due to be made and answered.
    pub(super) fn settled(&mut self) {
        settle(&mut self.rt, 6);
    }

    pub(super) fn now(&self) -> &Opened {
        opened(&self.rt.state, crate::state::FIRST).expect("the page is open")
    }

    pub(super) fn open_still(&self) -> bool {
        !page_done(&self.rt)
    }

    fn edit(&mut self, change: Edit) {
        self.rt.update(|s, tx| make(s, change, tx));
        self.settled();
    }

    /// Each write sent so far, by its method, in order.
    pub(super) fn writes(&self) -> Vec<&'static str> {
        let calls = self.calls.borrow();
        let writes = calls.iter().filter(|(op, _)| WRITES.contains(op));
        writes.map(|(op, _)| op.name()).collect()
    }

    pub(super) fn batches(&self) -> Vec<Value> {
        sent(&self.calls, Op::CoreAgentConfigure)
    }

    pub(super) fn reads(&self) -> usize {
        sent(&self.calls, Op::CoreAgentConfiguration).len()
    }

    /// Whether Save, as drawn, takes a press.
    pub(super) fn save_on(&self) -> bool {
        let save = element(&self.rt, |e| e.key.as_deref() == Some(SAVE)).expect("Save");
        !save.disabled
    }

    pub(super) fn note(&self) -> Option<String> {
        note(&self.rt)
    }

    /// Something says the Alfonso changed, at the revision already read.
    pub(super) fn hint(s: &mut App, agent: &str) {
        let hint = Hint {
            agent: agent.to_owned(),
            kind: HintKind::Changed,
            revision: None,
        };
        source::hinted(&mut s.data, &hint);
    }

    pub(super) fn failed(&self) -> bool {
        element(&self.rt, |e| e.key.as_deref() == Some(FAILED)).is_some()
    }

    fn focused(&self) -> Option<String> {
        element(&self.rt, |e| e.focused).and_then(|e| e.key)
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent::from(key));
        settle(&mut self.rt, 4);
    }
}

fn make(s: &mut App, change: Edit, tx: &mut Tx) {
    match change {
        Edit::Tool => {
            pick_tab(s, Tab::Tools, tx);
            toggle(s, &shell(), tx);
        }
        Edit::Skill => edit(s, tx, |draft| draft.pick_skill(SKILL, SkillMode::Off)),
        Edit::Plugin => {
            pick_tab(s, Tab::Abilities, tx);
            toggle_plugin(s, DRIVE, &AccessAt::Here, tx);
        }
        Edit::Ability => {
            pick_tab(s, Tab::Abilities, tx);
            toggle_ability(s, CALENDAR, &AccessAt::Here, tx);
        }
    }
}

fn keyboard_save(s: &mut App, tx: &mut Tx) {
    let ev = KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert!(before_key(s, &ev, tx));
}

/// Whatever Save would send, a hint, a read on its way and a read that
/// failed each hold it: the button is off, the keyboard's Save does nothing
/// and the change stays. Check again makes one read at a time, and a good
/// one lets the change go, once.
#[test]
fn save_waits_for_a_good_read_whatever_it_would_send() {
    for (change, method) in [
        (Edit::Tool, "agent.configure"),
        (Edit::Skill, "agent.configure"),
        (Edit::Plugin, "plugin_access.grant"),
        (Edit::Ability, "ability_access.revoke"),
    ] {
        let mut page = Page::open();
        page.edit(change);
        assert_eq!(page.note().as_deref(), Some("1 change"), "{change:?}");
        assert!(page.save_on(), "{change:?}");
        let held = save_as_drawn(&page.rt.state, crate::state::FIRST).unwrap();
        let agent = page.agent.clone();

        page.service.borrow_mut().down = true;
        page.rt.update(|s, tx| {
            Page::hint(s, &agent);
            held(s, tx);
            keyboard_save(s, tx);
        });
        page.settled();
        assert!(page.failed(), "{change:?}: the page says the read failed");
        assert!(!page.save_on(), "{change:?}");
        press(&mut page.rt, SAVE);
        page.rt.update(|s, tx| {
            held(s, tx);
            keyboard_save(s, tx);
        });
        page.settled();
        assert!(page.writes().is_empty(), "{change:?}: {:?}", page.writes());
        assert_eq!(page.note().as_deref(), Some("1 change"), "{change:?}");

        // Two presses before the read starts ask for one, which fails too.
        let reads = page.reads();
        page.rt.update(|s, tx| {
            check_read_again(s, tx);
            check_read_again(s, tx);
            let page = opened(s, crate::state::FIRST).unwrap();
            assert!(checking_read(s, page), "{change:?}: Check again is off");
        });
        page.settled();
        assert_eq!(page.reads(), reads + 1, "{change:?}");
        assert!(page.failed() && !page.save_on(), "{change:?}");

        page.service.borrow_mut().down = false;
        press(&mut page.rt, CHECK_READ);
        page.until("the read that lands", |page| !page.failed());
        assert_eq!(page.reads(), reads + 2, "{change:?}");
        assert!(page.save_on(), "{change:?}");
        page.rt.update(|s, tx| held(s, tx));
        assert!(
            page.writes().is_empty(),
            "{change:?}: an old press was sent"
        );
        press(&mut page.rt, SAVE);
        page.settled();
        assert_eq!(page.writes(), [method], "{change:?}");
        assert!(!page.open_still(), "{change:?}: it did what was asked");
    }
}

/// One press sends a choice for a skill once, against both revisions it was
/// made over, alone and beside every other kind of change. A batch with no
/// skill in it says nothing of the skills.
#[test]
fn one_press_sends_a_choice_for_a_skill_alone_and_beside_the_rest() {
    let skill = json!({"kind": "skill", "id": SKILL, "delivery": "off"});
    let tool = json!({"kind": "capability", "id": "shell.exec/v1", "checked": true});
    let cases: [(&[Edit], Vec<Value>, &[&str]); 3] = [
        (&[Edit::Skill], vec![skill.clone()], &["agent.configure"]),
        (
            &[Edit::Plugin, Edit::Tool, Edit::Skill, Edit::Ability],
            vec![tool.clone(), skill],
            &[
                "agent.configure",
                "plugin_access.grant",
                "ability_access.revoke",
            ],
        ),
        (&[Edit::Tool], vec![tool], &["agent.configure"]),
    ];
    for (edits, changes, methods) in cases {
        let mut page = Page::open();
        for change in edits {
            page.edit(*change);
        }
        press(&mut page.rt, SAVE);
        page.settled();
        assert_eq!(page.writes(), methods, "{edits:?}");
        assert_eq!(crate::gate::take_authorized().len(), 1, "{edits:?}");
        let batches = page.batches();
        assert_eq!(batches[0]["changes"], json!(changes), "{edits:?}");
        assert_eq!(batches[0]["expectedRevision"], 7, "{edits:?}");
        let inventory = edits.contains(&Edit::Skill).then_some("synthetic-1");
        assert_eq!(
            batches[0].get("skillInventoryRevision"),
            inventory.map(Value::from).as_ref(),
            "{edits:?}"
        );
        assert!(!page.open_still(), "{edits:?}");
    }
}

/// The skills of an existing Alfonso take their choices and nothing else: a
/// check on a skill's row, as a persona's own skills have, changes nothing.
#[test]
fn a_skill_of_an_existing_alfonso_is_never_checked_or_unchecked() {
    let mut page = Page::open();
    page.rt.update(|s, tx| {
        // A read with skills as a persona lists them, which an existing
        // Alfonso's never has.
        let listed = scenes::sample("fresh");
        let skill = listed.skills().find(|skill| !skill.locked).unwrap();
        let item = Item::skill(&skill.id);
        opened_mut(s, crate::state::FIRST).unwrap().draft = Some(Draft::new(listed.clone()));
        pick_tab(s, Tab::Skills, tx);
        toggle(s, &item, tx);
        let draft = opened(s, crate::state::FIRST).unwrap().draft.as_ref();
        assert!(!draft.unwrap().dirty());
        let mut hire = Draft::new(listed);
        assert!(hire.toggle(&item, false), "before a hire, it is");
    });
    page.settled();
    assert!(page.writes().is_empty());
}

/// A press the page let through, overtaken before it went, sends no part of
/// itself and leaves none on its way. The batch that was lost before it
/// goes again as the very same request.
#[test]
fn an_overtaken_press_sends_nothing_and_keeps_the_lost_attempt() {
    let mut page = Page::open();
    page.edit(Edit::Tool);
    page.service.borrow_mut().answers.push_back(Answered::Lost);
    press(&mut page.rt, SAVE);
    page.settled();
    let lost = page.batches();
    assert_eq!(lost.len(), 1);
    let said = page.note().expect("why it may not be saved");
    assert_ne!(said, "1 change");

    page.edit(Edit::Plugin);
    page.edit(Edit::Ability);
    let agent = page.agent.clone();
    page.rt.update(|s, _| {
        s.data.agent_dialogs.before_save = Some(Box::new(move |s| Page::hint(s, &agent)));
    });
    // The clock the gate goes by has moved on, so this is a press of its
    // own rather than the second click of a double click.
    page.rt.update(|s, _| s.gate_clock += 1.);
    settle(&mut page.rt, 40);
    let held = save_as_drawn(&page.rt.state, crate::state::FIRST).unwrap();
    page.rt.update(|s, tx| {
        held(s, tx);
        assert!(
            s.data.agent_dialogs.before_save.is_none(),
            "it got that far"
        );
        let page = opened(s, crate::state::FIRST).unwrap();
        assert!(!page.sending(), "a part of it was left on its way");
        assert!(s.data.agent_dialogs.replies.is_empty());
    });
    page.settled();
    assert_eq!(page.writes(), ["agent.configure"], "only the first press");
    assert!(page.open_still());

    page.rt.update(|s, _| s.gate_clock += 1.);
    settle(&mut page.rt, 40);
    press(&mut page.rt, SAVE);
    page.settled();
    assert_eq!(
        page.writes()[1..],
        [
            "agent.configure",
            "plugin_access.grant",
            "ability_access.revoke"
        ]
    );
    assert_eq!(page.batches()[1], lost[0], "the same request under its key");
}

/// What may happen to an Alfonso's connection between an answer's arrival
/// and the page taking it.
#[derive(Clone, Copy, Debug)]
enum Then {
    Nothing,
    Reconnected,
    AwayAndBack,
}

fn happen(s: &mut App, agent: &str, then: Then) {
    match then {
        Then::Nothing => {}
        Then::Reconnected => s.data.sign_ins_transport_epoch = Some(2),
        Then::AwayAndBack => {
            const WORKSHOP: &str = "workshop-fingerprint";
            const BOX: &str = "0123456789abcdef0123456789abcdef";
            s.data.links.stand_in(
                &[(WORKSHOP, BOX)],
                [(WORKSHOP.to_owned(), Some(Recorder::new().link()))],
            );
            s.data.places.by_agent.insert(
                agent.to_owned(),
                crate::source::reach::tests::elsewhere(agent, BOX, "Workshop"),
            );
            s.data.decide_for_test(agent);
            assert!(s.data.elsewhere(agent));
            s.data.places.by_agent.remove(agent);
            s.data.decide_for_test(agent);
            assert!(!s.data.elsewhere(agent));
        }
    }
}

/// An answer already waiting to be taken counts only over the connection its
/// press went over. Over another one, whatever it says, the page stays open,
/// says nothing of it and sends nothing by itself; a batch still to save
/// goes under a new key. The same answers over the same connection close the
/// page, or say what went wrong.
#[test]
fn a_waiting_answer_over_an_earlier_connection_neither_closes_nor_says_anything() {
    for then in [Then::Nothing, Then::Reconnected, Then::AwayAndBack] {
        for (change, answered) in [
            (Edit::Tool, Answered::Saved),
            (Edit::Tool, Answered::Lost),
            (Edit::Skill, Answered::Refused("skill_inventory_stale")),
            (Edit::Plugin, Answered::Saved),
        ] {
            let (kept, saved) = (
                !matches!(answered, Answered::Saved),
                matches!(answered, Answered::Saved),
            );
            let case = format!("{then:?}, {change:?}, saved: {saved}");
            let mut page = Page::open();
            page.edit(change);
            page.service.borrow_mut().answers.push_back(answered);
            let held = save_as_drawn(&page.rt.state, crate::state::FIRST).unwrap();
            let agent = page.agent.clone();
            page.rt.update(|s, tx| {
                held(s, tx);
                assert!(!s.data.agent_dialogs.replies.is_empty(), "{case}");
                assert!(opened(s, crate::state::FIRST).unwrap().sending(), "{case}");
                happen(s, &agent, then);
            });
            page.settled();
            assert_eq!(page.writes().len(), 1, "{case}: sent again by itself");
            if matches!(then, Then::Nothing) {
                assert_eq!(page.open_still(), kept, "{case}");
                if kept {
                    assert_ne!(page.note().as_deref(), Some("1 change"), "{case}");
                }
                continue;
            }
            assert!(page.open_still(), "{case}: closed over another connection");
            assert!(!page.now().sending(), "{case}: still on its way");
            assert!(!page.failed(), "{case}");
            // What was saved is no change once it is read back; anything
            // else still waits, and nothing is said of the old answer.
            let expected = kept.then_some("1 change");
            assert_eq!(page.note().as_deref(), expected, "{case}");
            if kept {
                page.rt.update(|s, _| s.gate_clock += 1.);
                settle(&mut page.rt, 40);
                press(&mut page.rt, SAVE);
                page.settled();
                let batches = page.batches();
                assert_eq!(batches.len(), 2, "{case}");
                assert_eq!(batches[0]["changes"], batches[1]["changes"], "{case}");
                assert_ne!(batches[0]["requestKey"], batches[1]["requestKey"], "{case}");
                assert!(!page.open_still(), "{case}");
            }
        }
    }
}

/// A change made after the press keeps the page open once the press is
/// answered, and goes with the next one alone.
#[test]
fn a_change_made_after_the_press_keeps_the_page_open_for_it() {
    for (first, then, method) in [
        (Edit::Tool, Edit::Plugin, "plugin_access.grant"),
        (Edit::Plugin, Edit::Ability, "ability_access.revoke"),
        (Edit::Ability, Edit::Skill, "agent.configure"),
    ] {
        let mut page = Page::open();
        page.edit(first);
        let held = save_as_drawn(&page.rt.state, crate::state::FIRST).unwrap();
        page.rt.update(|s, tx| {
            held(s, tx);
            make(s, then, tx);
        });
        page.settled();
        assert!(page.open_still(), "{first:?}, then {then:?}");
        assert_eq!(page.note().as_deref(), Some("1 change"), "{then:?}");
        assert_eq!(page.writes().len(), 1, "{first:?}");
        page.rt.update(|s, _| s.gate_clock += 1.);
        settle(&mut page.rt, 40);
        press(&mut page.rt, SAVE);
        page.settled();
        assert_eq!(page.writes()[1..], [method], "{then:?} alone");
        assert!(!page.open_still(), "{then:?}");
    }
}

/// A plugin and an ability a Save changed are no changes any more, though
/// its batch was refused, and don't go with the next press. A list read
/// later that has them otherwise, because something else changed them since,
/// is what the page then shows; and changing them back goes once.
#[test]
fn what_a_save_confirmed_stands_until_a_later_list() {
    let mut page = Page::open();
    for change in [Edit::Tool, Edit::Plugin, Edit::Ability] {
        page.edit(change);
    }
    let refused = Answered::Refused("delivery_not_allowed");
    page.service.borrow_mut().answers.push_back(refused);
    press(&mut page.rt, SAVE);
    page.settled();
    assert_eq!(page.writes().len(), 3);
    assert!(page.open_still());
    let pending = |page: &Page| {
        let now = page.now();
        let state = &page.rt.state;
        (
            plugin_pending(state, now).changes,
            abilities_now(state, now).pending.changes,
        )
    };
    let on = |page: &Page| {
        let (state, now) = (&page.rt.state, page.now());
        let held = state.data.configurations.of(&page.agent).unwrap();
        let drive = held.plugins.as_ref().unwrap();
        let drive = drive.iter().find(|row| row.package == DRIVE).unwrap();
        let calendar = held.abilities.as_ref().unwrap();
        let calendar = calendar.iter().find(|row| row.ability == CALENDAR);
        (now.switches.on(drive), now.abilities.on(calendar.unwrap()))
    };
    assert_eq!(pending(&page), (0, 0));
    assert_eq!(on(&page), (Some(true), Some(false)));

    {
        let service = &mut *page.service.borrow_mut();
        let plugins = &mut service.plugins["result"]["plugins"];
        Service::state(plugins, "package", DRIVE, "none");
        let abilities = &mut service.abilities["result"]["abilities"];
        Service::state(abilities, "ability", CALENDAR, "granted");
    }
    let agent = page.agent.clone();
    page.rt.update(|s, _| {
        source::read_plugins_again(&mut s.data, &agent);
        source::read_abilities_again(&mut s.data, &agent);
    });
    page.settled();
    assert_eq!(
        on(&page),
        (Some(false), Some(true)),
        "as something else left them"
    );
    assert_eq!(
        pending(&page),
        (0, 0),
        "neither is this person\u{2019}s change"
    );

    page.rt.update(|s, _| s.gate_clock += 1.);
    settle(&mut page.rt, 40);
    page.edit(Edit::Plugin);
    press(&mut page.rt, SAVE);
    page.settled();
    assert_eq!(
        page.writes()[3..],
        ["agent.configure", "plugin_access.grant"],
        "the batch, and the one switch made again"
    );
}

/// After a read that failed, Tab goes from the shown tab to Check again and
/// from there into the rows, on the Flows tab too, which otherwise goes back
/// to the row last used. Once a read lands, the keyboard goes from Check
/// again to the first row, and stays where it is anywhere else.
#[test]
fn the_keyboard_reaches_check_again_before_the_rows_and_leaves_it_for_them() {
    for tab in [Tab::Tools, Tab::Flows, Tab::Workers] {
        for on_check in [true, false] {
            let case = format!("{tab:?}, on Check again: {on_check}");
            let mut page = Page::open();
            show_tab(&mut page.rt, tab);
            let shows = control_of(&page.rt, tab);
            // Neither is over the rows or among them.
            let elsewhere = crate::dialog::CLOSE_BUTTON;
            let to = shows.clone();
            page.rt.update(move |_, tx| crate::ui::focus(tx, to));
            page.settled();
            if tab == Tab::Flows {
                // A row that held the keyboard, which Tab would go back to.
                page.key(Key::Tab);
                assert_ne!(page.focused(), Some(shows.clone()), "{case}");
                let to = shows.clone();
                page.rt.update(move |_, tx| crate::ui::focus(tx, to));
                page.settled();
            }
            page.service.borrow_mut().down = true;
            let agent = page.agent.clone();
            page.rt.update(|s, _| Page::hint(s, &agent));
            page.settled();
            assert!(page.failed(), "{case}");
            assert_eq!(page.focused(), Some(shows.clone()), "{case}");
            page.key(Key::Tab);
            assert_eq!(page.focused().as_deref(), Some(CHECK_READ), "{case}");
            // A check that fails again leaves the keyboard on it.
            page.key(Key::Enter);
            page.settled();
            assert!(page.failed(), "{case}");
            assert_eq!(page.focused().as_deref(), Some(CHECK_READ), "{case}");

            page.service.borrow_mut().down = false;
            if on_check {
                page.key(Key::Enter);
            } else {
                page.rt.update(|_, tx| crate::ui::focus(tx, elsewhere));
                page.settled();
                page.rt
                    .update(move |s, _| source::read_again(&mut s.data, &agent));
            }
            page.settled();
            assert!(!page.failed(), "{case}");
            let focused = page.focused().unwrap_or_default();
            if !on_check {
                assert_eq!(focused, elsewhere, "{case}");
            } else if tab == Tab::Workers {
                assert_eq!(focused, shows, "{case}: its rows take no key");
            } else {
                let list = crate::screen_tests::rect_of(&page.rt, &list_key(tab)).unwrap();
                let row = crate::screen_tests::rect_of(&page.rt, &focused);
                let row = row.unwrap_or_else(|| panic!("{case}: {focused:?} isn\u{2019}t drawn"));
                assert!(
                    row[1] >= list[1] && row[1] < list[1] + 120.,
                    "{case}: {focused:?} is no first row"
                );
            }
        }
    }
}
