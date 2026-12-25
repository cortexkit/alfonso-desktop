use super::tests::{
    AGENT, MIDNIGHT, Tab, configuration_sample, first, held, list, list_sample, overview,
};
use super::*;
use serde_json::{Value, json};

const BOARD: &str = "@example/flow-board-check";
const DAILY: &str = "@example/flow-daily-review";
const RELEASE: &str = "@example/flow-release-notes";
const TEMPLATE: &str = "@example/flow-watch-folder";

fn configuration_for(reply: &Value) -> Value {
    let vectors: Value =
        serde_json::from_str(fixture!("agent-configuration-v1.13/samples.json")).unwrap();
    let mut config = vectors["private_persona_configuration"]["reply"].clone();
    let optional = config["result"]["flows"][0].clone();
    let required = &vectors["default_head_configuration"]["reply"]["result"]["flows"][0];
    let older = configuration_sample("default_head_configuration");
    let template = &older["result"]["other"]["flows"][0];
    let flows = reply["result"]["flows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let mut flow = match row["package"].as_str().unwrap() {
                BOARD => required.clone(),
                TEMPLATE => template.clone(),
                _ => optional.clone(),
            };
            flow["package"] = row["package"].clone();
            flow["title"] = row["package"].clone();
            if flow.get("template_id").is_some() {
                flow["template_id"] = row["template_id"].clone();
            }
            flow["checked"] = json!(row["off"] == false);
            flow
        })
        .collect::<Vec<_>>();
    config["result"]["persona"]["id"] = reply["result"]["persona"]["id"].clone();
    config["result"]["flows"] = json!(flows);
    config["result"]["other"]["flows"] = json!([]);
    config
}

/// A recorded running copy, bound to the corresponding Catalog declaration.
fn copy_of(declaration: &Declaration, persona: &str) -> Value {
    let mut copy = first(fixture!("flows-phone-v1/overview-managed-by-persona.json"));
    copy["flow_id"] = json!(declaration.flow_ids.as_ref().unwrap()[0]);
    copy["persona"]["id"] = json!(persona);
    copy["persona"]["package"] = json!(declaration.package);
    copy["managed_by"]["persona_id"] = json!(persona);
    copy
}

#[test]
fn catalog_automations_have_one_home_and_one_control() {
    for (sample, disabled) in [
        (
            fixture!("persona-flows-v1-1226-pretag/list-catalog.json"),
            false,
        ),
        (
            fixture!("persona-flows-v1-1226-pretag/list-catalog-after-disable.json"),
            true,
        ),
    ] {
        let mut reply = list_sample(sample);
        reply["result"]["agent_id"] = json!(AGENT);
        let listed = list(&reply);
        let persona = &listed.persona.as_ref().unwrap().id;
        for running in [false, true] {
            let rows = listed
                .flows
                .iter()
                .filter(|row| running && matches!(row.package.as_str(), BOARD | DAILY))
                .map(|row| copy_of(row, persona))
                .collect();
            let tab = Tab::new(
                &configuration_for(&reply),
                held(Some(overview(rows)), Some(listed.clone())),
            );
            let shown = tab.at(MIDNIGHT);
            let mut groups = tab.groups.clone();
            shown.apply_catalog(&mut groups);
            assert_eq!(
                shown.count,
                Some(if running {
                    2 - usize::from(disabled)
                } else {
                    0
                })
            );
            assert_eq!(
                groups.available.count,
                Some(
                    6 - usize::from(running) * (2 - usize::from(disabled)) - usize::from(disabled)
                )
            );
            assert_eq!(groups.other_choices.len(), 0);
            assert_eq!(
                groups.off.len() + shown.section(Home::Off).count(),
                1 + usize::from(disabled)
            );
            assert!(shown.off_declarations.is_empty());
            assert!(shown.returning.is_empty());

            let choices = [
                &groups.ready,
                &groups.available.automatic,
                &groups.available.on_demand,
                &groups.available.other,
                &groups.off,
                &groups.other_choices,
                &groups.unavailable,
            ];
            for row in &listed.flows {
                let package = row.package.as_str();
                let kinds: Vec<_> = choices
                    .into_iter()
                    .flatten()
                    .filter(|kind| kind.row.item.id == package)
                    .collect();
                let copies: Vec<_> = shown.rows.iter().filter(|copy| {
                    matches!(&copy.link, Link::Kind { package: of, by: By::List } if of == package)
                }).collect();
                assert_eq!(kinds.len() + copies.len(), 1, "{package}");
                let switches: Vec<_> = copies
                    .iter()
                    .filter_map(|copy| copy.switch.as_ref())
                    .chain(shown.declared.get(package))
                    .collect();
                let check = kinds.first().is_some_and(|kind| kind.row.checkable);
                match package {
                    BOARD => assert!(!check && switches.is_empty()),
                    TEMPLATE => assert!(check && switches.is_empty()),
                    _ => {
                        assert!(!check, "{package} has a switch, not a checkbox");
                        let [switch] = switches.as_slice() else {
                            panic!("{package}: expected one switch")
                        };
                        assert!(switch.pressable, "{package}");
                        assert_eq!(
                            switch.request.clear,
                            matches!(package, RELEASE | "@example/flow-calendar-check")
                                || (disabled && package == DAILY)
                        );
                        assert_eq!(
                            matches!(switch.host, Host::Copy(_)),
                            running && package == DAILY
                        );
                    }
                }
            }
            for (package, words) in [
                ("@example/flow-calendar-check", "Not installed"),
                ("@example/flow-inbox-tidy", "Waiting for approval"),
                (
                    "@example/flow-weekly-digest",
                    "This automation needs some settings before it can run.",
                ),
            ] {
                assert_eq!(shown.catalog_words(package), Some(words));
            }
        }
    }
}

#[test]
fn catalog_choice_uses_the_checkbox_only_without_an_instance_declaration() {
    let mut reply = list_sample(fixture!("persona-flows-v1-1226-pretag/list-catalog.json"));
    reply["result"]["agent_id"] = json!(AGENT);
    let config = configuration_for(&reply);
    let template = reply["result"]["flows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["package"] == TEMPLATE)
        .unwrap()["template_id"]
        .clone();
    let mut own_copy = first(fixture!("flows-phone-v1/overview-own-docs-proposals.json"));
    own_copy["template"] = template;
    reply["result"]["flows"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["package"] != RELEASE);
    let tab = Tab::new(
        &config,
        held(Some(overview(vec![own_copy])), Some(list(&reply))),
    );
    let shown = tab.at(MIDNIGHT);
    let mut groups = tab.groups.clone();
    shown.apply_catalog(&mut groups);
    assert!(
        groups
            .other_choices
            .iter()
            .any(|kind| kind.row.item.id == RELEASE && kind.row.checkable)
    );
    assert!(!shown.declared.contains_key(RELEASE));
    assert!(
        groups
            .available
            .on_demand
            .iter()
            .any(|kind| kind.row.item.id == TEMPLATE && kind.row.checkable)
    );
    let [copy] = shown.rows.as_slice() else {
        panic!("the Fonso's own template copy stays visible")
    };
    assert!(matches!(&copy.link, Link::Kind { package, by: By::Template } if package == TEMPLATE));
    assert!(copy.switch.is_none());
}

#[test]
fn catalog_choices_are_current_before_the_first_plan_only_for_the_read_configuration() {
    use crate::wire::persona_flows::{ConfiguredAt, ListScope};

    let mut reply = list_sample(fixture!("persona-flows-v1-1226-pretag/list-catalog.json"));
    reply["result"]["agent_id"] = json!(AGENT);
    let config = configuration_for(&reply);
    reply["result"]["persona"] = Value::Null;
    let mut tab = Tab::new(&config, held(None, None));
    let configured = tab.draft.read();
    let mut scope = ListScope {
        binding: None,
        configuration: Some(ConfiguredAt {
            persona: configured.persona.id.clone(),
            version: configured.persona.version.clone(),
            revision: configured.revision,
        }),
    };
    tab.held.persona_scope(AGENT, scope.clone());
    let read = tab.held.begin_persona(AGENT).unwrap();
    tab.held.apply_persona(AGENT.into(), read, Ok(list(&reply)));
    tab.regroup();
    assert!(tab.at(MIDNIGHT).declared[RELEASE].pressable);
    let at = scope.configuration.as_mut().unwrap();
    at.revision = Some(at.revision.unwrap_or_default() + 1);
    tab.held.persona_scope(AGENT, scope);
    assert!(!tab.at(MIDNIGHT).declared.contains_key(RELEASE));
}
