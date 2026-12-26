//! Pictures of the Skills tab of an existing Alfonso, and the reads its
//! window tests are given. Every skill here is invented and every inventory
//! synthetic: no reply of Agent Coordination's with one has been recorded
//! yet. The rest of each read is the pinned `agent-configuration-v1.5`
//! sample the page's other pictures use. Nothing is read or sent.

use alfonso_core::panes::persona_config::skills::SkillAction;
use alfonso_core::panes::persona_config::{Item, Tab};
use alfonso_core::wire::agent_configuration::{self as wire, Configuration, SkillMode};
use alfonso_core::wire::cloud_catalog::browse::Package;
use serde_json::{Value, json};

use super::scenes::{case, fail_read, opened as page, page_with, plugins, show};
use crate::state::App;

/// The skills of these pictures, by the ids their reads give them.
pub(super) const CHARTS: &str = "synthetic:charts";
pub(super) const LETTERS: &str = "synthetic:letters";
pub(super) const TIDES: &str = "synthetic:tides";
pub(super) const KNOTS: &str = "synthetic:knots";
pub(super) const MAPS: &str = "synthetic:maps";
pub(super) const SIGNALS: &str = "synthetic:signals";

/// A skill that stands at Search because nobody chose anything for it, with
/// each member of `over` in place of its own.
pub(super) fn skill(id: &str, title: &str, source: (&str, &str), over: Value) -> Value {
    let mut skill = json!({
        "id": id, "title": title,
        "source": {"kind": source.0, "label": source.1},
        "personaNeed": "optional",
        "effective": "search", "default": "search", "override": null,
        "allowed": ["off", "search", "pinned"], "pinState": "absent",
    });
    for (name, value) in over.as_object().expect("the members to change") {
        skill[name] = value.clone();
    }
    skill
}

pub(super) fn inventory(items: Vec<Value>) -> Value {
    json!({"revision": "synthetic-1", "unavailableSources": [], "items": items})
}

/// The answer to a read of what the sample Alfonso is made of, with
/// `inventory` for its skills, or with none at all.
pub(super) fn reply(inventory: Option<Value>) -> Value {
    let mut reply = case("fresh")["reply"].clone();
    if let Some(inventory) = inventory {
        reply["result"]["skillInventory"] = inventory;
    }
    reply
}

pub(super) fn read(inventory: Option<Value>) -> Configuration {
    wire::agent_configuration_reply(Ok(reply(inventory).to_string().into_bytes()))
        .expect("the synthetic read decodes")
}

/// The page over `inventory`, on its Skills tab. Returns the Alfonso's id.
pub(super) fn open(s: &mut App, inventory: Option<Value>, long: bool) -> String {
    let id = page_with(s, read(inventory), long);
    show(s, Tab::Skills);
    id
}

fn charts() -> Value {
    let mut charts = skill(
        CHARTS,
        "Harbour charts",
        ("shared", "Shared folder"),
        json!({"personaNeed": "recommended"}),
    );
    charts["source"]["reference"] = json!("github:example/harbour-skills#charts");
    charts
}

fn letters() -> Value {
    skill(
        LETTERS,
        "Lighthouse letters",
        ("project", "This project"),
        json!({"effective": "pinned", "override": "pinned", "pinState": "present"}),
    )
}

fn tides() -> Value {
    skill(
        TIDES,
        "Tide tables",
        ("package", "Example Press \u{b7} Package"),
        json!({"effective": "off", "override": "off"}),
    )
}

/// One of each choice, two of them the person's own, one the persona
/// recommends and one whose shortcut isn't in the prompt yet.
pub(super) fn ordinary() -> Value {
    inventory(vec![
        charts(),
        letters(),
        tides(),
        skill(
            KNOTS,
            "Knots and splices",
            ("plugin_package", "Example Rigging \u{b7} Plugin package"),
            json!({"effective": "pinned", "override": "pinned", "pinState": "pending_add"}),
        ),
    ])
}

/// A pin over the limit of pinned skills, which stands at Search meanwhile.
pub(super) fn over_limit() -> Value {
    let over = skill(
        MAPS,
        "Folding maps",
        ("shared", "Shared folder"),
        json!({
            "effective": "search", "override": "pinned", "allowed": ["off", "search"],
            "reasonCode": "pin_limit", "reason": "Only 8 skills can be pinned at once.",
        }),
    );
    inventory(vec![letters(), over, tides()])
}

/// Two skills whose older saved choices disagree, one kept off.
pub(super) fn conflicting() -> Value {
    let reason = "Two older choices for this skill disagree. The stricter one is in effect.";
    let one = |id: &str, title: &str, source: (&str, &str), effective: &str| {
        skill(
            id,
            title,
            source,
            json!({
                "effective": effective, "override": effective, "personaNeed": "recommended",
                "reasonCode": "conflicting_choices", "reason": reason,
            }),
        )
    };
    inventory(vec![
        one(
            SIGNALS,
            "Signal flags",
            ("shared", "Shared folder"),
            "search",
        ),
        letters(),
        one(MAPS, "Folding maps", ("project", "This project"), "off"),
    ])
}

/// Skills the person can't change: one the persona requires, one that needs
/// a permission, with no reason given, and one nothing is known of.
pub(super) fn fixed() -> Value {
    inventory(vec![
        skill(
            CHARTS,
            "Harbour charts",
            ("shared", "Shared folder"),
            json!({
                "effective": "pinned", "default": "pinned", "personaNeed": "mandatory",
                "allowed": [], "pinState": "present", "reasonCode": "persona_required",
                "reason": "The persona can\u{2019}t work without this skill.",
            }),
        ),
        letters(),
        skill(
            KNOTS,
            "Knots and splices",
            ("plugin_package", "Example Rigging \u{b7} Plugin package"),
            json!({"allowed": [], "reasonCode": "permission_required"}),
        ),
        skill(
            MAPS,
            "Folding maps",
            ("package", "Example Press \u{b7} Package"),
            json!({
                "effective": null, "allowed": [], "pinState": "unknown",
                "reasonCode": "source_unavailable",
                "reason": "This package couldn\u{2019}t be checked.",
            }),
        ),
    ])
}

/// A list with a source that couldn't be read, and a skill that can't be
/// told apart from another.
pub(super) fn partial() -> Value {
    let mut partial = ordinary();
    partial["unavailableSources"] = json!([{
        "kind": "plugin_package", "reasonCode": "source_unavailable",
        "reason": "Skills from plugins couldn\u{2019}t be read.",
    }]);
    let items = partial["items"].as_array_mut().unwrap();
    items.pop();
    let twice = skill(
        SIGNALS,
        "Signal flags",
        ("shared", "Shared folder"),
        json!({}),
    );
    items.extend([twice.clone(), twice]);
    partial
}

/// `count` skills, one like the next, each with a title of its own.
pub(super) fn many(count: usize) -> Value {
    inventory(
        (0..count)
            .map(|at| {
                let title = format!("Synthetic skill {}", at + 1);
                let mut skill = skill(
                    &format!("synthetic:{at}"),
                    &title,
                    ("shared", "Shared folder"),
                    json!({"override": "search", "personaNeed": "recommended"}),
                );
                skill["source"]["reference"] = json!(format!("github:example/skills#{at}"));
                skill
            })
            .collect(),
    )
}

/// `inventory` with names and reasons that run on in every place one goes,
/// one word with no place to break it and one that wraps.
pub(super) fn lengthened(mut inventory: Value) -> Value {
    let unbroken = "ASkillWhoseNameNeverEnds".repeat(5);
    let wrapped = "a source whose name goes on and on, ".repeat(5);
    for item in inventory["items"].as_array_mut().unwrap() {
        let title = item["title"].as_str().unwrap().to_owned();
        item["title"] = json!(format!("{title} {unbroken}"));
        let label = item["source"]["label"].as_str().unwrap().to_owned();
        item["source"]["label"] = json!(format!("{label}, {wrapped}"));
        if item["source"]["reference"].is_string() {
            item["source"]["reference"] = json!(format!("github:example/{unbroken}#{unbroken}"));
        }
        if let Some(reason) = item["reason"].as_str().map(str::to_owned) {
            item["reason"] = json!(format!("{reason} {wrapped}{unbroken}"));
        }
    }
    inventory
}

pub(super) fn skills(s: &mut App) {
    open(s, Some(ordinary()), false);
}

/// A row opened to show the skill's whole reference.
pub(super) fn opened(s: &mut App) {
    skills(s);
    page(s).opened.insert(Item::skill(CHARTS));
}

pub(super) fn limit(s: &mut App) {
    open(s, Some(over_limit()), false);
}

pub(super) fn conflict(s: &mut App) {
    open(s, Some(conflicting()), false);
}

pub(super) fn locked(s: &mut App) {
    open(s, Some(fixed()), false);
}

pub(super) fn missing_source(s: &mut App) {
    open(s, Some(partial()), false);
}

/// The read gave no skills this app can read.
pub(super) fn not_available(s: &mut App) {
    open(s, None, false);
}

pub(super) fn none(s: &mut App) {
    open(s, Some(inventory(Vec::new())), false);
}

/// As many skills as the list must stay quick with.
pub(super) fn busy(s: &mut App) {
    open(s, Some(many(300)), false);
}

/// Choices waiting for Save: one picked, one going back to its default,
/// one going back to a default that can't be picked, and Search in place of
/// a pin over the limit.
pub(super) fn waiting(s: &mut App) {
    let mut items = over_limit()["items"].as_array().unwrap().clone();
    items.push(charts());
    items.push(skill(
        SIGNALS,
        "Signal flags",
        ("project", "This project"),
        json!({
            "effective": "off", "override": "off", "default": "pinned",
            "allowed": ["off", "search"],
        }),
    ));
    open(s, Some(inventory(items)), false);
    let draft = page(s).draft.as_mut().unwrap();
    assert!(draft.pick_skill(CHARTS, SkillMode::Pinned));
    assert!(draft.reset_skill(LETTERS));
    assert!(draft.reset_skill(SIGNALS));
    assert!(draft.confirm_skill(MAPS, SkillAction::UseSearch));
}

/// A read that failed over a choice waiting for Save.
pub(super) fn failed(s: &mut App) {
    let id = open(s, Some(ordinary()), false);
    let draft = page(s).draft.as_mut().unwrap();
    assert!(draft.pick_skill(CHARTS, SkillMode::Pinned));
    fail_read(s, &id);
}

/// Long words in every place a name or a reason goes, in every kind of row.
pub(super) fn long(s: &mut App) {
    let mut first = over_limit();
    first["items"][0]["source"]["reference"] = json!("to be lengthened");
    let mut all = lengthened(first);
    for more in [conflicting(), fixed()] {
        let more = lengthened(more);
        let items = all["items"].as_array_mut().unwrap();
        for item in more["items"].as_array().unwrap() {
            if items.iter().all(|held| held["id"] != item["id"]) {
                items.push(item.clone());
            }
        }
    }
    open(s, Some(all), true);
    page(s).opened.insert(Item::skill(LETTERS));
}

/// The Plugins tab with a plugin whose server names its tools: its line is
/// what it is for, and says nothing of the tools.
pub(super) fn plugin_from_server(s: &mut App) {
    plugins(s, "granted");
    let packages = s.data.cloud_catalog.packages.as_mut();
    for package in packages.into_iter().flatten() {
        if package.name == "@cortexkit/plugin-notion" {
            *package = Package {
                plugin: Some(serde_json::from_value(json!({"tools": "from_server"})).unwrap()),
                ..package.clone()
            };
        }
    }
}
