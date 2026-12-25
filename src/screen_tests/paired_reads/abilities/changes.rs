//! Each ability change Save sends to the workshop: once, as the pinned
//! management requests have it, by keys or by pointer, under the one
//! operation the press authorized; never over another computer, binding,
//! link or set of offers than the list it was made over; never when what
//! the press reviewed changed while it was held, not even a part of it.

use super::*;
use crate::source::agent_dialogs::persona_config::read_choices;

/// A grant made by keys, or by pointer, goes once to the workshop as the
/// pinned grant has it: the ticked ability's choices are read there, the
/// person picks one of them, and the press names the link and the offers
/// it goes over. Nothing is asked of this computer.
#[test]
fn a_grant_goes_once_to_the_workshop_as_pinned_by_keys_or_pointer() {
    for keys in [true, false] {
        let agent = focus_agent();
        let workshop = ability_computer(&agent, "list.none", "choices.ungranted");
        let mut w = on_workshop(&workshop);
        w.until("the workshop's abilities", changeable);
        assert!(reads(&workshop, CHOICES).is_empty(), "read with none on");
        if keys {
            space(&mut w, CALENDAR);
        } else {
            click_on(&mut w, CALENDAR, "check");
        }
        let pick = format!("pick-calendar-{WORK_1}");
        w.until("Calendar's lists", |rt| shows(rt, CALENDAR, &pick));
        assert_eq!(
            reads(&workshop, CHOICES),
            [json!({"ability": CALENDAR, "agent_id": agent})]
        );
        if keys {
            key_on(&mut w, CALENDAR, &pick, Key::Text(" ".into()));
        } else {
            click_on(&mut w, CALENDAR, &pick);
        }
        assert_eq!(note(&w).as_deref(), Some("1 change"), "keys: {keys}");
        assert!(writes(&workshop, GRANT).is_empty(), "picking sends nothing");
        let Some(AccessAt::Paired(over)) = at(&w) else {
            panic!("the workshop's abilities")
        };
        crate::gate::take_authorized();
        if keys {
            save_by_keys(&mut w);
        } else {
            save(&mut w);
        }
        w.until("the grant on the workshop", |_| {
            workshop.answered(GRANT) > 0
        });
        w.until("the page closed", closed);
        w.idle();
        let pinned = pinned_params("grant.request", &agent);
        assert_eq!(
            writes(&workshop, GRANT),
            std::slice::from_ref(&pinned),
            "once, as pinned"
        );
        assert!(writes(&workshop, REVOKE).is_empty());
        let authorized = crate::gate::take_authorized();
        assert_eq!(authorized.len(), 1, "one press, one operation");
        assert_eq!(authorized[0].kind, SAVE_KIND);
        let target = &authorized[0].target;
        for part in [
            WORKSHOP.to_owned(),
            format!("{}, {}", over.link, over.offers),
        ] {
            assert!(target.contains(&part), "{part} in {target}");
        }
        let calls: Value = serde_json::from_str(&authorized[0].choice).unwrap();
        assert_eq!(calls, json!([{"method": GRANT, "params": pinned}]));
        nothing_here(&w);
    }
}

/// Turning a saved grant off goes once to the workshop as the pinned
/// revoke has it.
#[test]
fn a_revoke_goes_once_to_the_workshop_as_pinned() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.granted", "choices.granted");
    let mut w = on_workshop(&workshop);
    w.until("what Calendar reads there", |rt| {
        changeable(rt) && drawn(rt, "Reads: Work \u{b7} 1")
    });
    click_on(&mut w, CALENDAR, "check");
    assert_eq!(note(&w).as_deref(), Some("1 change"));
    crate::gate::take_authorized();
    save_by_keys(&mut w);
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
    assert_eq!(saves_authorized(), 1);
    nothing_here(&w);
}

/// The person declines the check: the row says so, the page stays open,
/// and the grant is never sent again by itself.
#[test]
fn a_declined_grant_stays_on_the_page_and_is_not_sent_again() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.none", "choices.ungranted");
    workshop.replace_reply_when(GRANT, json!({}), &bytes(&sample("declined")));
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", changeable);
    space(&mut w, CALENDAR);
    let pick = format!("pick-calendar-{WORK_1}");
    w.until("Calendar's lists", |rt| shows(rt, CALENDAR, &pick));
    click_on(&mut w, CALENDAR, &pick);
    save(&mut w);
    w.until("why Calendar stays off", |rt| {
        drawn(
            rt,
            &format!(
                "Calendar stays off. {}.",
                alfonso_core::panes::computer_check::DID_NOT_COMPLETE
            ),
        )
    });
    w.idle();
    assert!(!closed(&w.rt), "the page closed");
    assert_eq!(
        writes(&workshop, GRANT),
        [pinned_params("grant.request", &agent)]
    );
    nothing_here(&w);
}

/// A change after which a change made before it must never be sent.
type Change = (
    &'static str,
    fn(&mut Paired, &Arc<Recorder>, &Arc<Recorder>),
);

/// The workshop's offers come again, or one is withdrawn and comes back,
/// its session or its link is replaced, or the Fonso moves to the shed,
/// while a pointer holds Save over a revoke: each time nothing is sent on
/// release, nor by the keys after; the list is read afresh where the
/// abilities are now, with what Calendar reads, and a fresh change over it
/// goes once, there.
#[test]
fn a_held_save_sends_nothing_once_the_abilities_moved_or_were_read_afresh() {
    let cases: [Change; 5] = [
        ("the same offers again", |_, workshop, _| {
            workshop.offer(&ABILITIES)
        }),
        ("an offer withdrawn and back", |w, workshop, _| {
            workshop.offer(&[
                Op::AbilityAccessList,
                Op::AbilityAccessChoices,
                Op::AbilityAccessRevoke,
            ]);
            w.until("the grant withdrawn", |rt| !changeable(rt));
            workshop.offer(&ABILITIES);
        }),
        ("a new session", |_, workshop, _| workshop.replace_session()),
        ("the link lost and back", |w, workshop, shed| {
            let agent = w.agent.clone();
            let gone = [(WORKSHOP, WORKSHOP_BOX, None), (SHED, SHED_BOX, Some(shed))];
            w.hold_elsewhere(&agent, &gone, (WORKSHOP_BOX, "Workshop"));
            w.until("the link gone", |rt| {
                drawn(rt, rules::NOT_READ_YET) && !changeable(rt)
            });
            let back = [
                (WORKSHOP, WORKSHOP_BOX, Some(workshop)),
                (SHED, SHED_BOX, Some(shed)),
            ];
            w.hold_elsewhere(&agent, &back, (WORKSHOP_BOX, "Workshop"));
        }),
        ("moved to the shed", |w, workshop, shed| {
            let agent = w.agent.clone();
            let both = [
                (WORKSHOP, WORKSHOP_BOX, Some(workshop)),
                (SHED, SHED_BOX, Some(shed)),
            ];
            w.hold_elsewhere(&agent, &both, (SHED_BOX, "Shed"));
        }),
    ];
    for (case, change) in cases {
        let agent = focus_agent();
        let workshop = ability_computer(&agent, "list.granted", "choices.granted");
        let shed = ability_computer(&agent, "list.granted", "choices.granted");
        let both = [
            (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
            (SHED, SHED_BOX, Some(&shed)),
        ];
        let mut w = on(&both, "Workshop");
        w.until("what Calendar reads on the workshop", |rt| {
            changeable(rt) && drawn(rt, "Reads: Work \u{b7} 1")
        });
        click_on(&mut w, CALENDAR, "check");
        assert_eq!(note(&w).as_deref(), Some("1 change"), "{case}");
        let before = at(&w);
        let listed = reads(&workshop, LIST).len() + reads(&shed, LIST).len();
        let chosen = reads(&workshop, CHOICES).len() + reads(&shed, CHOICES).len();
        crate::gate::take_authorized();
        let (x, y) = over_save(&mut w);
        w.rt.pointer_down(x, y);
        change(&mut w, &workshop, &shed);
        let agent_now = agent.clone();
        w.until("a fresh list where the abilities are now", |rt| {
            let now = abilities_at(&rt.state.data, &agent_now);
            now.is_some() && now != before && changeable(rt) && drawn(rt, "Reads: Work \u{b7} 1")
        });
        w.rt.pointer_up(x, y);
        w.idle();
        assert_eq!(saves_authorized(), 0, "{case}: the held press went through");
        assert_eq!(note(&w), None, "{case}: the change came along");
        save_by_keys(&mut w);
        w.idle();
        assert_eq!(saves_authorized(), 0, "{case}: the keys saved");
        for computer in [&workshop, &shed] {
            assert!(writes(computer, REVOKE).is_empty(), "{case}: sent");
        }
        assert!(
            reads(&workshop, LIST).len() + reads(&shed, LIST).len() > listed,
            "{case}: read afresh"
        );
        assert!(
            reads(&workshop, CHOICES).len() + reads(&shed, CHOICES).len() > chosen,
            "{case}: choices read afresh"
        );
        // A fresh change over the list read now goes once, there.
        let there = if case == "moved to the shed" {
            &shed
        } else {
            &workshop
        };
        click_on(&mut w, CALENDAR, "check");
        save(&mut w);
        w.until("the fresh revoke", |_| there.answered(REVOKE) > 0);
        w.idle();
        assert_eq!(writes(there, REVOKE).len(), 1, "{case}");
        assert_eq!(
            writes(&workshop, REVOKE).len() + writes(&shed, REVOKE).len(),
            1,
            "{case}"
        );
        nothing_here(&w);
    }
}

/// The choices a grant was picked over are read again while a pointer
/// holds Save, naming an option differently but with the same digest and
/// picks: the release sends nothing. A fresh press over the choices read
/// now sends the grant once.
#[test]
fn a_held_grant_sends_nothing_once_its_choices_changed() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.none", "choices.ungranted");
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", changeable);
    space(&mut w, CALENDAR);
    let pick = format!("pick-calendar-{WORK_1}");
    w.until("Calendar's lists", |rt| shows(rt, CALENDAR, &pick));
    key_on(&mut w, CALENDAR, &pick, Key::Text(" ".into()));
    assert_eq!(note(&w).as_deref(), Some("1 change"));
    let mut renamed = sample("choices.ungranted");
    renamed["result"]["sections"][0]["options"][1]["label"] = json!("Work \u{b7} 2 (shared)");
    workshop.replace_reply_when(CHOICES, json!({}), &bytes(&renamed));
    crate::gate::take_authorized();
    let (x, y) = over_save(&mut w);
    w.rt.pointer_down(x, y);
    let asked = agent.clone();
    w.rt.update(move |s, _| read_choices(&mut s.data, &asked, CALENDAR));
    w.until("the renamed option", |rt| {
        drawn(rt, "Work \u{b7} 2 (shared)")
    });
    w.rt.pointer_up(x, y);
    w.idle();
    assert_eq!(saves_authorized(), 0, "the held press went through");
    assert!(writes(&workshop, GRANT).is_empty());
    save(&mut w);
    w.until("the grant", |_| workshop.answered(GRANT) > 0);
    w.idle();
    assert_eq!(
        writes(&workshop, GRANT),
        [pinned_params("grant.request", &agent)]
    );
    nothing_here(&w);
}

/// A grant held up on its way when the workshop's offers are replaced is
/// stopped before it leaves, and never sent, nor sent again once they are
/// back.
#[test]
fn a_change_on_its_way_is_stopped_when_its_offers_are_replaced() {
    let agent = focus_agent();
    let workshop = ability_computer(&agent, "list.none", "choices.ungranted");
    let mut w = on_workshop(&workshop);
    w.until("the workshop's abilities", changeable);
    space(&mut w, CALENDAR);
    let pick = format!("pick-calendar-{WORK_1}");
    w.until("Calendar's lists", |rt| shows(rt, CALENDAR, &pick));
    click_on(&mut w, CALENDAR, &pick);
    workshop.hold_changes();
    crate::gate::take_authorized();
    save(&mut w);
    assert_eq!(saves_authorized(), 1);
    w.until("the grant held up", |_| workshop.changes_waiting() > 0);
    let before = at(&w);
    workshop.offer(&ABILITIES);
    let agent_now = agent.clone();
    w.until("the new offers' list", |rt| {
        abilities_at(&rt.state.data, &agent_now) != before && changeable(rt)
    });
    workshop.release_changes();
    w.idle();
    assert!(
        writes(&workshop, GRANT).is_empty(),
        "the held grant was sent"
    );
    assert_eq!(note(&w), None, "the held grant came back");
    nothing_here(&w);
}

/// A paired computer that also shares the Plugins tab's operations and
/// Prefrontal's batch.
fn mixed_computer(agent: &str) -> Arc<Recorder> {
    let workshop = ability_computer(agent, "list.granted", "choices.granted");
    let plugins = json_of(include_str!(
        "../../../../fixtures/plugin-access-v1.8/list.json"
    ))["granted"]
        .clone();
    let switched = json_of(include_str!(
        "../../../../fixtures/plugin-access-v1.8/paired-grant.json"
    ))["reply"]
        .clone();
    let configured = json_of(include_str!(
        "../../../../fixtures/agent-configuration-v1.5/samples.json"
    ))["configure"]["reply"]
        .clone();
    workshop
        .reply("plugin_access.list", bytes(&plugins))
        .reply("plugin_access.grant", bytes(&switched))
        .reply("agent.configure", bytes(&configured));
    workshop.offer(&MIXED);
    workshop
}

/// Everything Save needs shared for a change on any of the page's tabs.
const MIXED: [Op; 10] = [
    Op::CoreAgentConfiguration,
    Op::CoreAgentConfigurationWatch,
    Op::CoreAgentConfigure,
    Op::AbilityAccessList,
    Op::AbilityAccessChoices,
    Op::AbilityAccessGrant,
    Op::AbilityAccessRevoke,
    Op::PluginAccessList,
    Op::PluginAccessGrant,
    Op::PluginAccessRevoke,
];

const DRIVE: &str = "@cortexkit/plugin-drive";

/// Turns Calendar off, switches Drive on and turns a capability on: three
/// changes on three tabs.
fn three_changes(w: &mut Paired) {
    w.until("what Calendar reads there", |rt| {
        changeable(rt) && drawn(rt, "Reads: Work \u{b7} 1")
    });
    click_on(w, CALENDAR, "check");
    w.rt.update(|s, tx| persona_config::pick_tab(s, Tab::Plugins, tx));
    let agent = w.agent.clone();
    let drive = move |rt: &Runtime<App>| {
        crate::source::agent_dialogs::persona_config::plugins_at(&rt.state.data, &agent)
            .map(|at| persona_config::plugin_key_at(&at, DRIVE, "check"))
    };
    let check = drive.clone();
    w.until("the workshop's plugins", move |rt| {
        check(rt).is_some_and(|key| {
            rt.elements().iter().any(|node| {
                !node.exiting && node.key.as_deref() == Some(key.as_str()) && !node.disabled
            })
        })
    });
    let key = drive(&w.rt).expect("Drive's switch");
    w.rt.update(move |_, tx| crate::ui::focus(tx, key));
    settle(&mut w.rt, 3);
    w.rt.key(KeyEvent::from(Key::Text(" ".into())));
    settle(&mut w.rt, 3);
    w.rt.update(|s, tx| persona_config::pick_tab(s, Tab::Tools, tx));
    settle(&mut w.rt, 3);
    let shell = alfonso_core::panes::persona_config::Item::capability("shell.exec/v1");
    w.rt.update(move |s, tx| persona_config::toggle(s, &shell, tx));
    settle(&mut w.rt, 3);
    assert_eq!(note(w).as_deref(), Some("3 changes"));
}

/// One press on Save sends the batch, the plugin switch and the ability's
/// revoke, each once, under one operation that names all three in order.
#[test]
fn mixed_changes_go_in_one_press_each_once() {
    let agent = focus_agent();
    let workshop = mixed_computer(&agent);
    let mut w = on_workshop(&workshop);
    three_changes(&mut w);
    crate::gate::take_authorized();
    save(&mut w);
    w.until("every call answered", |_| {
        workshop.answered("agent.configure") > 0
            && workshop.answered("plugin_access.grant") > 0
            && workshop.answered(REVOKE) > 0
    });
    w.until("the page closed", closed);
    w.idle();
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one operation");
    assert_eq!(authorized[0].kind, SAVE_KIND);
    let calls: Value = serde_json::from_str(&authorized[0].choice).unwrap();
    let methods: Vec<&str> = calls
        .as_array()
        .unwrap()
        .iter()
        .map(|call| call["method"].as_str().unwrap())
        .collect();
    assert_eq!(methods, ["agent.configure", "plugin_access.grant", REVOKE]);
    let configures = workshop
        .asked()
        .iter()
        .filter(|asked| asked.method == "agent.configure")
        .count();
    assert_eq!(configures, 1);
    assert_eq!(
        writes(&workshop, "plugin_access.grant"),
        [json!({"agent_id": agent, "package": DRIVE})]
    );
    assert_eq!(
        writes(&workshop, REVOKE),
        [pinned_params("revoke.request", &agent)]
    );
    nothing_here(&w);
}

/// A pointer held on Save over the three changes while the workshop's
/// offers come again sends nothing on release: not the batch that still
/// stands, nor any part of the press.
#[test]
fn a_held_mixed_save_sends_nothing_at_all_once_the_offers_changed() {
    let agent = focus_agent();
    let workshop = mixed_computer(&agent);
    let mut w = on_workshop(&workshop);
    three_changes(&mut w);
    crate::gate::take_authorized();
    let (x, y) = over_save(&mut w);
    w.rt.pointer_down(x, y);
    let before = at(&w);
    let listed = reads(&workshop, LIST).len();
    workshop.offer(&MIXED);
    let (agent_now, asked) = (agent.clone(), workshop.clone());
    // The page shows the Tools tab: the lists are read all the same.
    w.until("the lists read over the new offers", |rt| {
        abilities_at(&rt.state.data, &agent_now) != before
            && reads(&asked, LIST).len() > listed
            && asked.answered(LIST) > listed
    });
    w.idle();
    assert_eq!(note(&w).as_deref(), Some("1 change"), "the batch stays");
    w.rt.pointer_up(x, y);
    w.idle();
    assert!(crate::gate::take_authorized().is_empty());
    for method in ["agent.configure", "plugin_access.grant", REVOKE] {
        let sent = workshop
            .asked()
            .iter()
            .filter(|asked| asked.method == method)
            .count();
        assert_eq!(sent, 0, "{method} sent");
    }
    assert_eq!(note(&w).as_deref(), Some("1 change"));
    nothing_here(&w);
}
