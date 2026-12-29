use std::collections::BTreeMap;

use crate::wire::flows::{self, GroupKey, Maker, Page, RemovedPages, StateFilter};
use crate::wire::persona_flows::{self, Kind};
use serde_json::{Value, json};

use super::*;

const AT: NameClock = NameClock {
    now: 1_777_593_600_002,
    zone: Zone::Utc,
};

#[test]
fn flows_words_keep_basals_text_and_word_date_parts_in_the_desktop_clock() {
    use crate::wire::flows::{Name, NamePart};
    let ms = |text| {
        chrono::DateTime::parse_from_rfc3339(text)
            .unwrap()
            .timestamp_millis()
    };
    let at = NameClock {
        now: ms("2026-12-03T22:00:00Z"),
        zone: Zone::Utc,
    };
    for (timestamp, expected) in [
        ("2026-12-03T18:00:00Z", "Remind Alma at 18:00"),
        ("2026-12-04T05:00:00Z", "Remind Alma at 05:00 tomorrow"),
        ("2026-12-02T14:00:00Z", "Remind Alma at 14:00 yesterday"),
        ("2026-12-05T18:00:00Z", "Remind Alma at 18:00 on 5 Dec"),
        ("2027-12-05T18:00:00Z", "Remind Alma at 18:00 on 5 Dec 2027"),
    ] {
        let name = Name {
            text: "Fallback from Basal".into(),
            parts: vec![
                NamePart::Text {
                    text: "Remind Alma at ".into(),
                },
                NamePart::Time {
                    time_ms: ms(timestamp),
                },
            ],
        };
        assert_eq!(flow_name(&name, at), expected);
    }
    let name = Name {
        text: "No transformation".into(),
        parts: vec![NamePart::Text {
            text: "Different name".into(),
        }],
    };
    assert_eq!(flow_name(&name, at), "No transformation");
}

#[test]
fn flows_template_access_distinguishes_everyone_named_personas_no_one_and_absent() {
    use crate::wire::flows::TemplateMakers;
    let held = pinned_place();
    let mut template = template(&held, "phone-template").unwrap().clone();
    for (access, expected) in [
        (
            Some(TemplateMakers {
                agents: Some(true),
                personas: Some(vec!["Alfonso".into()]),
                persona_titles: None,
            }),
            Some("Every Fonso"),
        ),
        (
            Some(TemplateMakers {
                agents: Some(false),
                personas: Some(vec!["Alfonso".into()]),
                persona_titles: None,
            }),
            Some("Every Fonso with the Alfonso persona"),
        ),
        (
            Some(TemplateMakers {
                agents: None,
                personas: Some(vec!["Alfonso".into(), "Docs".into()]),
                persona_titles: None,
            }),
            Some("Every Fonso with the Alfonso or Docs persona"),
        ),
        (
            Some(TemplateMakers {
                agents: Some(false),
                personas: None,
                persona_titles: None,
            }),
            Some("No Fonso"),
        ),
        // Two personas with one title are named once.
        (
            Some(TemplateMakers {
                agents: Some(false),
                personas: Some(vec!["alfonso".into(), "alfonso-say".into()]),
                persona_titles: Some(BTreeMap::from([
                    ("alfonso".into(), "Alfonso".into()),
                    ("alfonso-say".into(), "Alfonso".into()),
                ])),
            }),
            Some("Every Fonso with the Alfonso persona"),
        ),
        (
            Some(TemplateMakers {
                agents: Some(false),
                personas: Some(vec!["alfonso".into(), "docs".into(), "alfonso-say".into()]),
                persona_titles: Some(BTreeMap::from([
                    ("alfonso".into(), "Alfonso".into()),
                    ("alfonso-say".into(), " Alfonso ".into()),
                ])),
            }),
            Some("Every Fonso with the Alfonso or docs persona"),
        ),
        (None, None),
    ] {
        template.made_by = access;
        assert_eq!(template_access(&template).as_deref(), expected);
    }
    assert_eq!(
        templates_unavailable(Some("Studio")),
        "Templates aren’t available on Studio."
    );
}

fn pinned_titles() -> Flows {
    let overview: Value =
        serde_json::from_slice(fixture_bytes!("flows-phone-v1/overview-persona-title.json"))
            .unwrap();
    let mut held = Flows::default();
    held.apply_list(None, flows::overview(&overview));
    let catalog: Value = serde_json::from_slice(fixture_bytes!(
        "flows-phone-v1/templates-persona-title.json"
    ))
    .unwrap();
    held.templates = Some(flows::templates(&catalog));
    held
}

fn pinned_place() -> Flows {
    let rows = serde_json::from_slice(fixture_bytes!(
        "flows-phone-v1/overview-copies-and-removed.json"
    ))
    .unwrap();
    let mut held = Flows::default();
    held.apply_list(None, flows::overview(&rows));
    let catalog = serde_json::from_slice(fixture_bytes!("flows-phone-v1/templates.json")).unwrap();
    held.templates = Some(flows::templates(&catalog));
    held
}

fn flow_rows(list: &List) -> Vec<&Card> {
    list.items
        .iter()
        .filter_map(|row| match row {
            ListItem::Flow(card) => Some(card),
            _ => None,
        })
        .collect()
}

#[test]
fn flows_groups_keep_basals_order_and_use_the_catalog_without_naming_copies() {
    let mut held = pinned_place();
    let model = Model::sample(0);
    let rest = list(&held, &model, &ModuleNames::default(), "", AT).unwrap();
    let groups = rest
        .items
        .iter()
        .filter_map(|row| match row {
            ListItem::Group(group) => Some(group),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(groups.len(), 2);
    // A persona's package and a template are each one group by package. In
    // this sample a module keeps the persona package's copy, so that group
    // names the module, by the name this app knows while the catalog names
    // no modules; the template's copies are the Alfonso's own.
    assert_eq!(
        (&*groups[0].title, &*groups[0].count, &*groups[0].chip.label),
        (
            "phone-persona",
            "1 automation",
            "Context and Memory Manager"
        )
    );
    assert_eq!(groups[1].chip.label, "Template");
    assert!(groups[0].small_title && groups[0].icon.is_none());
    assert_eq!(
        (
            &*groups[1].title,
            &*groups[1].count,
            groups[1].icon.as_deref()
        ),
        ("phone-template", "2 automations", Some("bell"))
    );
    assert_eq!(groups[1].purpose.as_deref(), Some("A test flow."));
    assert!(flow_rows(&rest).is_empty());

    held.opened.insert(GroupKey("phone-template".into()));
    let shown = list(&held, &model, &ModuleNames::default(), "", AT).unwrap();
    let rows = flow_rows(&shown);
    assert_eq!(
        rows.iter()
            .map(|row| row.title.as_str())
            .collect::<Vec<_>>(),
        ["Quick for Owner", "Quick for Owner at 00:30"]
    );
    assert!(
        rows.iter()
            .all(|row| row.chip.is_none() && row.avatar.as_deref() == Some("agent_phone_owner"))
    );
    let mut copy = held.lists[&None].as_ref().unwrap().flows[1].clone();
    copy.display.name = None;
    assert_eq!(
        flow_title(&held, &copy, AT),
        (Cow::Borrowed(copy.id.as_str()), true)
    );
    held.templates.as_mut().unwrap().as_mut().unwrap()[1].title = Some("From Basal".into());
    assert_eq!(
        flow_title(&held, &copy, AT),
        (Cow::Borrowed("From Basal"), false)
    );
}

/// What the group's heading says of all its flows stands there alone; only
/// a flow that says something of its own keeps its line.
#[test]
fn flows_in_a_group_dont_repeat_what_its_heading_says() {
    let mut held = pinned_place();
    held.opened.insert(GroupKey("phone-template".into()));
    let flows = &mut held.lists.get_mut(&None).unwrap().as_mut().unwrap().flows;
    let mut says = ["A test flow.", "Wakes Owner at night."].into_iter();
    for flow in flows.iter_mut() {
        if flow.id.starts_with("phone-template") {
            flow.purpose = says.next().unwrap().to_owned();
        }
    }
    let shown = list(&held, &Model::sample(0), &ModuleNames::default(), "", AT).unwrap();
    let rows = flow_rows(&shown);
    let purposes: Vec<_> = rows.iter().map(|row| row.purpose.as_deref()).collect();
    assert_eq!(purposes, [None, Some("Wakes Owner at night.")]);
}

/// The catalog's name for Magic Context, as the daemon declares it.
fn magic_context() -> ModuleNames {
    ModuleNames::from_catalog(
        &serde_json::from_value(json!({"op":"catalog.list","generation":1,"modules":[
            {"module_id":"magic-context","display_name":"Magic Context","roles":[],"control_ops":[]},
        ]}))
        .unwrap(),
    )
}

#[test]
fn flows_persona_title_names_the_flow_and_templates_while_its_keeper_names_the_group() {
    let model = Model::sample(0);
    let titled = pinned_titles();
    let shown = list(&titled, &model, &magic_context(), "", AT).unwrap();
    let group = shown
        .items
        .iter()
        .find_map(|row| match row {
            ListItem::Group(group) => Some(group),
            _ => None,
        })
        .unwrap();
    // The heading says what the flows do. Basal's `persona` names the
    // persona that approves a copy's version, not what keeps the copy in
    // place: here a module keeps it, so the chip names the module as
    // Settings does, and counts copies, not Alfonsos.
    assert_eq!(
        (group.title.as_str(), group.small_title),
        ("phone-persona", true)
    );
    assert_eq!(
        (group.chip.label.as_str(), group.count.as_str()),
        ("Magic Context", "1 automation")
    );
    // The group is still found by its persona's title.
    assert!(
        list(&titled, &model, &magic_context(), "docs helper", AT)
            .unwrap()
            .items
            .iter()
            .any(|row| matches!(row, ListItem::Group(_)))
    );
    let mut picked = titled;
    let id = picked.lists[&None].as_ref().unwrap().flows[0].id.clone();
    picked.picked = Some(id.clone());
    let shown = details(
        &picked,
        Selection {
            query: "",
            alone: true,
            clock: AT,
        },
        &model,
        &crate::wire::health::ModuleNames::default(),
        0,
        std::time::Instant::now(),
        crate::clock::Zone::Utc,
    )
    .unwrap();
    let came_from = shown
        .sections
        .iter()
        .find_map(|section| match section {
            Section::Facts(facts) => facts.iter().find(|fact| fact.label == "Came from"),
            _ => None,
        })
        .unwrap();
    assert_eq!(came_from.value, "The Docs Helper persona");
    assert_eq!(
        template_access(template(&picked, "phone-persona").unwrap()).as_deref(),
        Some("Every Fonso with the Docs Helper persona")
    );
    // Without the catalog's name the module reads from its id, in the
    // group's chip and on a row outside the group alike.
    let plain = pinned_place();
    let shown = list(&plain, &model, &ModuleNames::default(), "", AT).unwrap();
    let group = shown
        .items
        .iter()
        .find_map(|row| match row {
            ListItem::Group(group) => Some(group),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        (group.title.as_str(), group.small_title),
        ("phone-persona", true)
    );
    assert_eq!(group.chip.label, "Context and Memory Manager");
    let flow = &plain.lists[&None].as_ref().unwrap().flows[0];
    assert_eq!(
        origin(flow, &model, &ModuleNames::default(), false).unwrap(),
        Chip {
            kind: OriginKind::Installed,
            label: "Context and Memory Manager".into()
        }
    );
    let flow = &picked.lists[&None].as_ref().unwrap().flows[0];
    assert_eq!(
        origin(flow, &model, &magic_context(), false).unwrap().label,
        "Magic Context"
    );
    assert_eq!(
        template_access(template(&plain, "phone-persona").unwrap()).as_deref(),
        Some("Every Fonso with the docs persona")
    );
    // A blank title, or a title map without the listed id, leaves the id.
    let mut blank = pinned_titles();
    for titles in [
        Some(BTreeMap::from([("docs".to_string(), "   ".to_string())])),
        Some(BTreeMap::new()),
    ] {
        blank.templates.as_mut().unwrap().as_mut().unwrap()[0]
            .made_by
            .as_mut()
            .unwrap()
            .persona_titles = titles;
        assert_eq!(
            template_access(template(&blank, "phone-persona").unwrap()).as_deref(),
            Some("Every Fonso with the docs persona")
        );
    }
}

#[test]
fn flows_search_keeps_only_matching_copies_and_intersects_with_state() {
    let mut held = pinned_place();
    let mut row = held.lists.get_mut(&None).unwrap().as_mut().unwrap().flows[1].clone();
    row.state = "disabled".into();
    held.lists.get_mut(&None).unwrap().as_mut().unwrap().flows[1] = row;
    let model = Model::sample(0);
    let searched = list(&held, &model, &ModuleNames::default(), "00:30:00", AT).unwrap();
    assert_eq!(
        flow_rows(&searched).len(),
        1,
        "a parameter need not be in the displayed name"
    );
    let group = searched
        .items
        .iter()
        .find_map(|row| match row {
            ListItem::Group(group) => Some(group),
            _ => None,
        })
        .unwrap();
    assert!(group.open && !group.can_toggle);
    assert_eq!(group.purpose.as_deref(), Some("1 of 2 match"));
    let by_name = list(
        &held,
        &model,
        &ModuleNames::default(),
        " QUICK FOR OWNER ",
        AT,
    )
    .unwrap();
    assert_eq!(flow_rows(&by_name).len(), 2);
    let mut known = Model::sample(0);
    known.agents[0].id = "agent_phone_owner".into();
    let name = known.agents[0].name.clone();
    let by_alfonso = list(&held, &known, &ModuleNames::default(), &name, AT).unwrap();
    assert_eq!(flow_rows(&by_alfonso).len(), 3);
    held.filter = StateFilter::Paused;
    assert!(
        flow_rows(&list(&held, &model, &ModuleNames::default(), "00:30:00", AT).unwrap())
            .is_empty()
    );
    assert_eq!(
        flow_rows(&list(&held, &model, &ModuleNames::default(), "", AT).unwrap()).len(),
        1
    );
    held.filter = StateFilter::Failed;
    let (answer, _) = flows::overview(&json!({"flows": [{"flow_id":"f", "title":"F", "state":"enabled", "last_run":{"at_ms":5,"outcome":"failed"}}]})).unwrap();
    held.lists
        .get_mut(&None)
        .unwrap()
        .as_mut()
        .unwrap()
        .flows
        .extend(answer.flows);
    let failed = list(&held, &model, &ModuleNames::default(), "", AT).unwrap();
    assert!(
        matches!(flow_rows(&failed).as_slice(), [row] if row.id == "f" && row.tone == Tone::Failed)
    );
}

#[test]
fn ended_automation_is_muted_and_neither_running_nor_paused() {
    let mut model = Model::sample(0);
    let mut held = Flows::default();
    let end = 60_000;
    held.apply_list(
        None,
        flows::overview(&json!({"flows": [{
            "flow_id":"daily", "title":"Daily check-in", "state":"enabled", "expires_at_ms":end,
            "owner":model.agents[0].id, "when":{"repeats":true,"schedule":{"cron":"0 9 * * *"}},
            "last_run":{"at_ms":0,"outcome":"succeeded"},
        }]})),
    );
    held.filter = StateFilter::Running;
    let shown = list(&held, &model, &ModuleNames::default(), "", AT).unwrap();
    assert_eq!(flow_rows(&shown)[0].tone, Tone::Running);
    model.now = end;
    let shown = list(&held, &model, &ModuleNames::default(), "", AT).unwrap();
    assert!(flow_rows(&shown).is_empty());
    model.agents[0].place = Some(
        serde_json::from_value(json!({
            "agent_id": model.agents[0].id, "status": "archived", "stale": false,
        }))
        .unwrap(),
    );
    held.filter = StateFilter::Paused;
    let shown = list(&held, &model, &ModuleNames::default(), "", AT).unwrap();
    assert!(flow_rows(&shown).is_empty());
    held.filter = StateFilter::All;
    let shown = list(&held, &model, &ModuleNames::default(), "", AT).unwrap();
    let rows = flow_rows(&shown);
    assert_eq!(rows[0].tone, Tone::Muted);
    assert_eq!(
        display_state(&held.lists[&None].as_ref().unwrap().flows[0], &model),
        "Ended"
    );
}

#[test]
fn flows_chips_and_explicit_pick_are_separate_from_standalone_fallback() {
    let mut held = pinned_place();
    let model = Model::sample(0);
    let selection = Selection {
        query: "",
        alone: false,
        clock: AT,
    };
    assert!(picked(&held, &model, selection).is_none());
    assert!(
        picked(
            &held,
            &model,
            Selection {
                alone: true,
                ..selection
            }
        )
        .is_some()
    );
    let mut row = held.lists[&None].as_ref().unwrap().flows[0].clone();
    row.display.persona = None;
    row.display.made_by = None;
    let names = ModuleNames::default();
    assert!(origin(&row, &model, &names, false).is_none());
    row.display.made_by = Some(Maker::Operator);
    assert_eq!(
        origin(&row, &model, &names, false).unwrap().label,
        "Installed by you"
    );
    // A module is named as Settings names it: the catalog's name, else
    // the one this app knows.
    row.display.made_by = Some(Maker::Module {
        module: "magic-context".into(),
    });
    assert_eq!(
        origin(&row, &model, &names, false).unwrap().label,
        "Installed by Context and Memory Manager"
    );
    assert_eq!(
        origin(&row, &model, &magic_context(), false).unwrap().label,
        "Installed by Magic Context"
    );
    pick(&mut held, "phone-template_1232fc72ba51bed7".into());
    assert_eq!(
        picked(&held, &model, selection).unwrap().id,
        "phone-template_1232fc72ba51bed7"
    );
    assert!(
        picked(
            &held,
            &model,
            Selection {
                query: "not present",
                ..selection
            }
        )
        .is_none()
    );
}

#[test]
fn flows_removed_pages_keep_only_removed_rows_in_server_order_and_take_each_cursor_once() {
    let mut pages = RemovedPages::default();
    let first = serde_json::from_slice(fixture_bytes!(
        "flows-phone-v1/overview-copies-and-removed.json"
    ))
    .unwrap();
    assert_eq!(pages.begin(false), Some(Page::First));
    assert!(
        pages.begin(true).is_none(),
        "one read while the first page is pending"
    );
    pages.apply(Page::First, flows::overview(&first));
    assert_eq!(pages.rows[0].id, "phone-removed-newer");
    assert!(
        pages.begin(false).is_none(),
        "wait until the end is in sight"
    );
    let next = pages.begin(true).unwrap();
    let mut last: Value = first;
    last["flows"][0]["flow_id"] = json!("older");
    last["flows"][0]["state"] = json!("removed");
    pages.apply(next, flows::overview(&last));
    assert_eq!(
        pages
            .rows
            .iter()
            .map(|flow| flow.id.as_str())
            .collect::<Vec<_>>(),
        ["phone-removed-newer", "older"]
    );
    assert!(
        pages.begin(true).is_none(),
        "a repeated server cursor stops the page loop"
    );
}

#[test]
fn flows_persona_switch_requires_the_matching_instance_and_respects_new_capability() {
    let mut held = pinned_place();
    let model = Model::sample(0);
    let mut flow = held.lists[&None].as_ref().unwrap().flows[0].clone();
    let list: Value = serde_json::from_slice(fixture_bytes!("persona-flows-v1/list.json")).unwrap();
    let list = persona_flows::list_reply(&serde_json::to_vec(&list["reply"]).unwrap()).unwrap();
    let mut declaration = list
        .flows
        .iter()
        .find(|row| row.package == "sample-calendar")
        .expect("the calendar instance")
        .clone();
    flow.owner = Some(list.agent_id.clone());
    flow.display.persona.as_mut().unwrap().id = "sample-sage".into();
    flow.display.persona.as_mut().unwrap().package = "sample-calendar".into();
    assert!(!uninstallable(&flow));
    let agent = list.agent_id.clone();
    for (capability, kind, expected) in [
        (None, Kind::Instance, true),
        (Some(true), Kind::Instance, true),
        (Some(false), Kind::Instance, false),
        (Some(true), Kind::Template, false),
    ] {
        // The pre-directional list did not include either of these fields.
        declaration.need = None;
        declaration.can_turn_on = None;
        declaration.can_turn_off = capability;
        declaration.kind = kind;
        held.personas.insert(
            agent.clone(),
            Ok(persona_flows::List {
                flows: vec![declaration.clone()],
                ..list.clone()
            }),
        );
        assert_eq!(persona_switch(&held, &flow, &model).is_some(), expected);
    }
}

/// Flows the way the live fleet sends them: one persona package given by
/// two personas that share a title, whose copies Prefrontal keeps in place,
/// and copies of a template the Alfonsos made, one of them naming the
/// persona whose approval covers it. Basal lists a template's copy first.
fn two_personas() -> Flows {
    let persona = |id: &str, package: &str| json!({"id":id,"package":package,"title":"Alfonso","source_kind":"module","off":false});
    let kept = |id: &str| json!({"kind":"persona","persona_id":id,"title":"Alfonso"});
    let (answer, unreadable) = flows::overview(&json!({"flows":[
        {"flow_id":"r1","title":"Remind Mae","state":"enabled","owner":"Mae","template":"remind-at","persona":persona("alfonso","remind-at")},
        {"flow_id":"t1","title":"Tidy Mae’s board","state":"enabled","owner":"Mae","persona":persona("alfonso","board-tidy"),"managed_by":kept("alfonso")},
        {"flow_id":"t2","title":"Tidy Abel’s board","state":"enabled","owner":"Abel","persona":persona("alfonso-say","board-tidy"),"managed_by":kept("alfonso-say")},
        {"flow_id":"r2","title":"Remind Abel","state":"enabled","owner":"Abel","template":"remind-at"},
        {"flow_id":"r3","title":"Remind Mae again","state":"enabled","owner":"Mae","template":"remind-at"},
    ]}))
    .unwrap();
    assert!(unreadable.is_empty());
    let mut held = Flows::default();
    held.apply_list(None, Ok((answer, unreadable)));
    held
}

fn groups_of(list: &List) -> Vec<(&str, &str, &str)> {
    list.items
        .iter()
        .filter_map(|row| match row {
            ListItem::Group(group) => Some((
                group.key.0.as_str(),
                group.count.as_str(),
                group.chip.label.as_str(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn flows_one_package_is_one_group_whichever_persona_gave_or_approved_it() {
    let mut held = two_personas();
    let model = Model::sample(0);
    let names = ModuleNames::default();
    let shown = list(&held, &model, &names, "", AT).unwrap();
    // Two personas titled "Alfonso" keep one board tidy: one group, named
    // as the persona's and counting the Alfonsos it serves, before the
    // template's group. The copy a persona only approves sits with the
    // template's other copies, which count copies.
    assert_eq!(
        groups_of(&shown),
        [
            ("board-tidy", "2 Fonsos", "Alfonso persona"),
            ("remind-at", "3 reminders", "Template")
        ]
    );
    assert_eq!(
        shown
            .items
            .iter()
            .find(|row| matches!(row, ListItem::Group(_)))
            .unwrap()
            .key(),
        "group-board-tidy"
    );
    held.opened.insert(GroupKey("remind-at".into()));
    let opened = list(&held, &model, &names, "", AT).unwrap();
    assert_eq!(
        flow_rows(&opened)
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        ["r1", "r2", "r3"]
    );
    // A search still opens the one group with only its matching copies.
    let searched = list(&held, &model, &names, "mae", AT).unwrap();
    assert_eq!(
        groups_of(&searched),
        [
            ("board-tidy", "1 Fonso", "Alfonso persona"),
            ("remind-at", "2 reminders", "Template")
        ]
    );
    assert_eq!(flow_rows(&searched).len(), 3);
    // Basal builds that don't say what keeps a copy leave every copy the
    // Alfonso's own: each group reads "Template", in Basal's order.
    for flow in &mut held.lists.get_mut(&None).unwrap().as_mut().unwrap().flows {
        flow.display.managed_by = None;
    }
    held.opened.clear();
    assert_eq!(
        groups_of(&list(&held, &model, &names, "", AT).unwrap()),
        [
            ("remind-at", "3 reminders", "Template"),
            ("board-tidy", "2 automations", "Template")
        ]
    );
}

#[test]
fn flows_a_group_names_what_keeps_every_copy_once() {
    use super::list::group_origin;
    use crate::wire::flows::Keeper;
    let held = two_personas();
    let names = ModuleNames::default();
    let flows = held.lists[&None].as_ref().unwrap().flows.iter();
    let tidy = flows
        .clone()
        .filter(|flow| flow.id.starts_with('t'))
        .collect::<Vec<_>>();
    assert_eq!(
        group_origin(&tidy, &names),
        Chip {
            kind: OriginKind::Persona,
            label: "Alfonso persona".into()
        }
    );
    let keep = |flow: &Flow, keeper: Keeper| {
        let mut flow = flow.clone();
        flow.display.managed_by = Some(keeper);
        flow
    };
    let persona = |title: Option<&str>| Keeper::Persona {
        persona_id: "docs".into(),
        title: title.map(str::to_owned),
    };
    let retitled = keep(tidy[1], persona(Some("Docs")));
    assert_eq!(
        group_origin(&[tidy[0], &retitled], &names).label,
        "Template"
    );
    // A persona with no title, or a blank one, keeps the generic words.
    let untitled = [
        keep(tidy[0], persona(None)),
        keep(tidy[1], persona(Some("  "))),
    ];
    assert_eq!(
        group_origin(&[&untitled[0], &untitled[1]], &names),
        Chip {
            kind: OriginKind::Persona,
            label: "Fonso persona".into()
        }
    );
    // A module that keeps every copy is named as Settings names it.
    let module = || Keeper::Module {
        module: "magic-context".into(),
    };
    let by_module = [keep(tidy[0], module()), keep(tidy[1], module())];
    assert_eq!(
        group_origin(&[&by_module[0], &by_module[1]], &magic_context()),
        Chip {
            kind: OriginKind::Installed,
            label: "Magic Context".into()
        }
    );
    // A copy nothing keeps, or one this app can't name the keeper of,
    // makes the group a template's.
    let copies = flows
        .filter(|flow| flow.id.starts_with('r'))
        .collect::<Vec<_>>();
    assert_eq!(group_origin(&copies, &names).label, "Template");
    assert_eq!(
        group_origin(&[&by_module[0], copies[1]], &names).label,
        "Template"
    );
    let unknown = keep(tidy[0], Keeper::Unknown);
    assert_eq!(group_origin(&[&unknown], &names).label, "Template");
}

/// One pinned overview of one copy, picked, and read in full from its row.
fn pinned_copy(bytes: &[u8]) -> Flows {
    let overview: Value = serde_json::from_slice(bytes).unwrap();
    let row = &overview["flows"][0];
    let id = row["flow_id"].as_str().unwrap().to_owned();
    let mut held = Flows::default();
    held.apply_list(None, flows::overview(&overview));
    held.apply_details(id.clone(), flows::details(row));
    pick(&mut held, id);
    held
}

#[test]
fn flows_basals_samples_offer_uninstall_only_where_nothing_keeps_the_copy() {
    let model = Model::sample(0);
    let names = magic_context();
    for (sample, chip, count, uninstall, kept) in [
        (
            fixture_bytes!("flows-phone-v1/overview-managed-by-persona.json").as_slice(),
            // This is the recorded persona's own title, not a generic label.
            "Alfonso persona",
            Some("1 Fonso"),
            false,
            None,
        ),
        // Its row stands alone: it is no package's copy. Its chip and its
        // details name the module as its kept line does.
        (
            fixture_bytes!("flows-phone-v1/overview-managed-by-module.json").as_slice(),
            "Installed by Magic Context",
            None,
            false,
            Some("Magic Context keeps this automation in place, so it can’t be uninstalled here."),
        ),
        // An Alfonso's own copy of a version a persona approves.
        (
            fixture_bytes!("flows-phone-v1/overview-own-remind-at.json").as_slice(),
            "Template",
            Some("1 reminder"),
            true,
            None,
        ),
        // A copy an Alfonso made before Prefrontal kept one for it.
        (
            fixture_bytes!("flows-phone-v1/overview-own-docs-proposals.json").as_slice(),
            "Template",
            Some("1 automation"),
            true,
            None,
        ),
    ] {
        let held = pinned_copy(sample);
        let flow = &held.lists[&None].as_ref().unwrap().flows[0];
        let shown = list(&held, &model, &names, "", AT).unwrap();
        let (label, counted) = match &shown.items[0] {
            ListItem::Group(group) => (group.chip.label.as_str(), Some(group.count.as_str())),
            ListItem::Flow(card) => (card.chip.as_ref().unwrap().label.as_str(), None),
            _ => panic!("{}: no flow listed", flow.id),
        };
        assert_eq!((label, counted), (chip, count), "{}", flow.id);
        assert_eq!(uninstallable(flow), uninstall, "{}", flow.id);
        let view = details(
            &held,
            Selection {
                query: "",
                alone: false,
                clock: AT,
            },
            &model,
            &names,
            AT.now,
            std::time::Instant::now(),
            Zone::Utc,
        )
        .unwrap();
        if counted.is_none() {
            let came_from = view.sections.iter().find_map(|section| match section {
                Section::Facts(facts) => facts
                    .iter()
                    .find(|fact| fact.label == "Came from")
                    .map(|fact| fact.value.as_str()),
                _ => None,
            });
            assert_eq!(came_from, Some(chip), "{}", flow.id);
        }
        assert_eq!(
            view.sections
                .iter()
                .any(|section| matches!(section, Section::Uninstall(_))),
            uninstall,
            "{}",
            flow.id
        );
        assert_eq!(
            view.sections.iter().find_map(|section| match section {
                Section::Kept(words) => Some(words.as_str()),
                _ => None,
            }),
            kept,
            "{}",
            flow.id
        );
    }
}

/// Search finds a group by the title of the persona that keeps its copies,
/// even where the copy's own `persona` carries no title.
#[test]
fn flows_search_matches_the_title_of_the_persona_that_keeps_a_copy() {
    let model = Model::sample(0);
    let mut held = pinned_copy(fixture_bytes!(
        "flows-phone-v1/overview-managed-by-persona.json"
    ));
    let found = |held: &Flows| {
        groups_of(&list(held, &model, &ModuleNames::default(), "ALFONSO", AT).unwrap()).len()
    };
    assert_eq!(found(&held), 1);
    first_flow(&mut held)
        .display
        .persona
        .as_mut()
        .unwrap()
        .title = None;
    assert_eq!(found(&held), 1, "the keeper's title alone");
    first_flow(&mut held).display.managed_by = None;
    assert_eq!(found(&held), 0);
}

fn first_flow(held: &mut Flows) -> &mut Flow {
    &mut held.lists.get_mut(&None).unwrap().as_mut().unwrap().flows[0]
}

#[test]
fn flows_a_copy_a_persona_keeps_is_turned_off_rather_than_uninstalled() {
    let model = Model::sample(0);
    let mut held = pinned_copy(fixture_bytes!(
        "flows-phone-v1/overview-managed-by-persona.json"
    ));
    let list: Value = serde_json::from_slice(fixture_bytes!("persona-flows-v1/list.json")).unwrap();
    let mut list = persona_flows::list_reply(&serde_json::to_vec(&list["reply"]).unwrap()).unwrap();
    list.agent_id = "agent_phone_owner".into();
    list.persona.as_mut().unwrap().id = "alfonso".into();
    let declaration = list
        .flows
        .iter_mut()
        .find(|row| row.package == "sample-calendar")
        .expect("an enabled instance that the persona allows turning off");
    assert_eq!(declaration.kind, Kind::Instance);
    assert_eq!(declaration.can_turn_off, Some(true));
    assert!(!declaration.off);
    declaration.package = "board-tidy".into();
    held.personas.insert("agent_phone_owner".into(), Ok(list));
    let view = details(
        &held,
        Selection {
            query: "",
            alone: false,
            clock: AT,
        },
        &model,
        &ModuleNames::default(),
        AT.now,
        std::time::Instant::now(),
        Zone::Utc,
    )
    .unwrap();
    let controls = view
        .sections
        .iter()
        .filter_map(|section| match section {
            Section::Uninstall(_) => Some("Uninstall".to_owned()),
            Section::Kept(words) => Some(words.clone()),
            Section::PersonaSwitch(switch) => Some(switch.label.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(controls, ["Turn off for a Fonso"]);
}

/// How many a group holds always comes with the word for them, from what its
/// package is called.
#[test]
fn a_groups_count_has_its_word() {
    for (package, one, two) in [
        ("remind-at", "1 reminder", "2 reminders"),
        ("@cortexkit/flow-remind-at", "1 reminder", "2 reminders"),
        ("cortexkit--flow-watch-github", "1 watch", "2 watches"),
        ("watch-file", "1 watch", "2 watches"),
        ("watchmaker", "1 automation", "2 automations"),
        ("inbox-tidy", "1 automation", "2 automations"),
    ] {
        for (count, words) in [(1, one), (2, two)] {
            let rows: Vec<_> = (0..count)
                .map(|i| {
                    json!({"flow_id": format!("f{i}"), "title": "T", "state": "enabled",
                        "owner": "Mae", "template": package})
                })
                .collect();
            let (answer, unreadable) = flows::overview(&json!({"flows": rows})).unwrap();
            assert!(unreadable.is_empty());
            let mut held = Flows::default();
            held.apply_list(None, Ok((answer, unreadable)));
            let shown = list(&held, &Model::sample(0), &ModuleNames::default(), "", AT).unwrap();
            assert_eq!(groups_of(&shown)[0].1, words, "{package}");
        }
    }
}
