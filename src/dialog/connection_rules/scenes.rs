//! Pictures of the dialog for one connection: the first view, its setting menu
//! open, with no rules or history, Add a rule in each of its states, also with
//! what it says about the person's other computers, one call opened, calls whose
//! card ended without an answer or was withdrawn, and long words everywhere a
//! name or title goes. The rows use Service Connections' recorded rules and
//! history, with the scene's connection and action titles. Only the ended and
//! withdrawn cards need the newer recordings that say why a request ended.

use alfonso_core::panes::connection_rules::all_computers::{self, AllComputers, Block};
use alfonso_core::panes::connection_rules::{View, Who, add_line};
use alfonso_core::wire::connection_rules::{
    Listed, Page, Refusal, RuleEffect, decode_audit, decode_policies,
};
use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use super::Opened;
use crate::dialog::Dialog;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("connection-rules", |s| show(s, Scene::Rules)),
    ("connection-rules-menu", |s| show(s, Scene::Menu)),
    ("connection-rules-empty", |s| show(s, Scene::Empty)),
    ("connection-rules-entry", |s| show(s, Scene::Entry)),
    ("connection-rules-ended", |s| show(s, Scene::Ended)),
    ("connection-rules-long", |s| show(s, Scene::Long)),
    ("connection-rules-add", |s| show(s, Scene::Add(Add::Blank))),
    ("connection-rules-add-filled", |s| {
        show(s, Scene::Add(Add::Filled))
    }),
    ("connection-rules-add-deny", |s| {
        show(s, Scene::Add(Add::Deny))
    }),
    ("connection-rules-add-refused", |s| {
        show(s, Scene::Add(Add::Refused))
    }),
    ("connection-rules-add-declined", |s| {
        show(s, Scene::Add(Add::Declined))
    }),
    ("connection-rules-add-who", |s| add_who(s, "")),
    ("connection-rules-add-who-typed", |s| add_who(s, "c")),
    ("connection-rules-add-paragraph", add_paragraph),
    ("connection-rules-add-longest", add_longest),
    ("connection-rules-add-narrow", add_narrow),
    ("connection-rules-computers", |s| {
        computers(s, Computers::Everywhere)
    }),
    ("connection-rules-computers-long", |s| {
        computers(s, Computers::Long)
    }),
    ("connection-rules-computers-here", |s| {
        computers(s, Computers::Here)
    }),
    ("connection-rules-set-up-approvals", |s| {
        computers(s, Computers::Here);
        crate::source::approval_key::local_setup::scene(
            s,
            alfonso_core::approval_registration::LocalState::Off,
        );
    }),
    ("connection-rules-computers-changed", |s| {
        computers(s, Computers::Changed)
    }),
    ("connection-rules-computers-again", |s| {
        computers(s, Computers::Again)
    }),
];

const OPS: &str = include_str!("../../../fixtures/person-action-rules-v1.10/app-ops.json");
const NEXT_OPS: &str = include_str!("../../../fixtures/person-action-rules-v1.13/app-ops.json");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Rules,
    Menu,
    Empty,
    Entry,
    Ended,
    Long,
    Add(Add),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Add {
    Blank,
    Filled,
    Deny,
    Refused,
    Declined,
}

fn sample(name: &str) -> Value {
    let all: Value = serde_json::from_str(OPS).expect("the pinned sample reads");
    all[name]["reply"]["body"].clone()
}

/// The sample fleet's Alfonso named `name`, else its `fallback`th.
fn alfonso(s: &App, name: &str, fallback: usize) -> String {
    let agents = &s.model.agents;
    agents
        .iter()
        .find(|agent| agent.name == name)
        .or_else(|| agents.get(fallback))
        .map(|agent| agent.id.clone())
        .unwrap_or_default()
}

/// The sample mail connection: Send, Read and Delete mail and Other actions,
/// and its four rules.
fn listed(s: &App, empty: bool, long: bool) -> Listed {
    let body = sample("policies_list");
    let send = body["policies"][2].clone();
    let mut read = send.clone();
    read["action"] = json!("read");
    read["title"] = json!("Read mail");
    read["setting"] = json!("allow");
    read["in_force"] = json!("allow");
    read["targets"] = json!([]);
    read["words"] = json!({ "to": "read mail", "does": "reads mail" });
    let mut send = send;
    send["title"] = json!(if long {
        "Send mail to every address in the organisation's shared directory at once"
    } else {
        "Send mail"
    });
    send["in_force"] = json!("ask_first");
    let mut delete = send.clone();
    delete["action"] = json!("delete");
    delete["title"] = json!("Delete mail");
    delete["setting"] = json!("block");
    delete["in_force"] = json!("block");
    delete["targets"] = json!([]);
    let mut others = body["policies"][3].clone();
    others["setting"] = json!("ask_first");
    let (clio, celia) = (alfonso(s, "Clio", 0), alfonso(s, "Celia", 1));
    let rule =
        |id: &str, agent: Option<&str>, target: Option<Value>, action: &str, effect: &str| {
            let mut rule = body["rules"][0].clone();
            rule["id"] = json!(id);
            rule["action"] = json!(action);
            rule["title"] = json!(if action == "read" {
                "Read mail"
            } else {
                "Send mail"
            });
            rule["effect"] = json!(effect);
            rule["holder"] = match agent {
                Some(agent) => json!({ "kind": "agent", "agent_id": agent }),
                None => json!({ "kind": "any_local" }),
            };
            rule["target"] = target.unwrap_or(Value::Null);
            rule
        };
    let target =
        |scope: &str, value: &str| json!({ "kind": "email", "scope": scope, "value": value });
    let first = if long {
        "a.very.long.address.that.never.breaks@an-organisation-with-a-long-domain-name.example.com"
    } else {
        "abc@example.com"
    };
    let mut from_card = rule(
        "r1",
        Some(&clio),
        Some(target("exact", first)),
        "send",
        "allow",
    );
    from_card["card_ref"] = json!("card-42");
    let rules = if empty {
        json!([])
    } else {
        json!([
            from_card,
            rule(
                "r2",
                None,
                Some(target("domain", "example.com")),
                "send",
                "allow"
            ),
            rule(
                "r3",
                None,
                Some(target("exact", "ceo@example.com")),
                "send",
                "deny"
            ),
            rule("r4", Some(&celia), None, "read", "allow"),
        ])
    };
    let laid = json!({
        "policies": [send, read, delete, others],
        "rules": rules,
    });
    decode_policies(laid.to_string().as_bytes()).expect("the scene's settings read")
}

/// The sample's five newest calls, and an older page to show.
fn page(s: &App, empty: bool, long: bool) -> Page {
    let body = sample("audit_list");
    let now = s.model.now;
    let (clio, celia) = (alfonso(s, "Clio", 0), alfonso(s, "Celia", 1));
    let entry = |id: i64,
                 agent: &str,
                 ago: i64,
                 title: &str,
                 verdict: &str,
                 reason: &str,
                 rule: Option<&str>,
                 targets: Value| {
        let mut entry = body["entries"][0].clone();
        entry["journal_id"] = json!(id);
        entry["holder"] = json!({ "kind": "agent", "agent_id": agent });
        entry["ts"] = json!(now - ago);
        entry["title"] = json!(title);
        entry["verdict_code"] = json!(verdict);
        entry["reason_code"] = json!(reason);
        entry["rule_id"] = json!(rule);
        entry["targets"] = targets;
        entry
    };
    let mail = |value: &str| json!([{ "kind": "email", "value": value, "rule_id": null }]);
    let minutes = 60_000;
    let first = if long {
        "a.very.long.address.that.never.breaks@an-organisation-with-a-long-domain-name.example.com"
    } else {
        "abc@example.com"
    };
    let entries = if empty {
        json!([])
    } else {
        json!([
            entry(
                9,
                &clio,
                2 * minutes,
                "Send mail",
                "allowed",
                "target_rule",
                Some("r1"),
                mail(first)
            ),
            entry(
                8,
                &clio,
                20 * minutes,
                "Send mail",
                "held",
                "action_request_created",
                None,
                json!([
                    { "kind": "email", "value": "a@example.com", "rule_id": null },
                    { "kind": "email", "value": "b@example.com", "rule_id": null },
                    { "kind": "email", "value": "c@example.com", "rule_id": null },
                ])
            ),
            entry(
                7,
                &celia,
                45 * minutes,
                "Send mail",
                "refused",
                "target_denied",
                Some("r3"),
                mail("ceo@example.com")
            ),
            entry(
                6,
                &celia,
                (17 * 60 + 40) * minutes,
                "Delete mail",
                "refused",
                "policy_blocked",
                None,
                json!([])
            ),
            entry(
                5,
                &clio,
                (26 * 60 + 55) * minutes,
                "Read mail",
                "allowed",
                "credential_resolved",
                None,
                json!([])
            ),
        ])
    };
    let laid = json!({ "entries": entries, "next_cursor": if empty { Value::Null } else { json!("older") } });
    decode_audit(laid.to_string().as_bytes()).expect("the scene's history reads")
}

/// The recorded history of a card that was withdrawn, one that ended without an
/// answer, and a call that passed, as calls of two Fonsos earlier today.
fn ended(s: &App) -> Page {
    let all: Value = serde_json::from_str(NEXT_OPS).expect("the pinned sample reads");
    let mut body = all["audit_list"]["reply"]["body"].clone();
    let (clio, celia) = (alfonso(s, "Clio", 0), alfonso(s, "Celia", 1));
    let callers = [(clio.clone(), 12), (celia, 47), (clio, 95)];
    let entries = body["entries"].as_array_mut().expect("the sample's calls");
    for (entry, (agent, minutes)) in entries.iter_mut().zip(callers) {
        entry["holder"] = json!({ "kind": "agent", "agent_id": agent });
        entry["ts"] = json!(s.model.now - minutes * 60_000);
    }
    decode_audit(body.to_string().as_bytes()).expect("the scene's history reads")
}

/// The list of Who open, with `query` typed.
fn add_who(s: &mut App, query: &str) {
    show(s, Scene::Add(Add::Filled));
    let people = super::people(s, s.windows.first_id()).expect("the form is open");
    *s.windows.scene_mut().picker = crate::ui::picker::Window::scene(people, query);
}

/// A server that sends its tool's whole description as the tool's title.
fn add_paragraph(s: &mut App) {
    add_titled(
        s,
        "searchGitHub",
        "Find real-world code examples from over a million public GitHub repositories to help \
         answer programming questions.\n\n**IMPORTANT: This tool searches for literal code \
         patterns, not keywords.** Search for actual code that would appear in files.",
    );
}

/// The longest title there is, for a Fonso with a long name.
fn add_longest(s: &mut App) {
    if let Some(agent) = s.model.agents.first_mut() {
        agent.name = "ExtraordinarilyLongFonsoNameWithNoSpaces".into();
    }
    add_titled(
        s,
        "export",
        "Export every report of the organisation's shared workspace to a spreadsheet file",
    );
}

fn add_narrow(s: &mut App) {
    show(s, Scene::Long);
    let who = s
        .model
        .agents
        .first()
        .map(|agent| Who::Alfonso(agent.id.clone()));
    let window = s.windows.first_id();
    if let Some(opened) = super::opened_mut(s, window) {
        opened.state.open_form();
        if let Some(form) = opened.state.form_mut() {
            form.what = "send".into();
            form.who = who;
        }
        opened.to = TextEdit::new(
            "a.very.long.address.that.never.breaks@an-organisation-with-a-long-domain-name.example.com",
        );
    }
}

/// What an "Allow" says about the person's other computers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Computers {
    /// A press would sign it for all of them.
    Everywhere,
    /// The same with a sentence that takes two lines.
    Long,
    /// It counts here only.
    Here,
    /// What was signed didn't count any more, and what stands there is new.
    Changed,
    /// What was signed can go again.
    Again,
}

/// Add a rule for a tool, with what Service Connections said of the person's
/// other computers.
fn computers(s: &mut App, scene: Computers) {
    if scene == Computers::Everywhere {
        show(s, Scene::Add(Add::Filled));
        let laptop = "22".repeat(32);
        let inventory = json!({"devices": [{
            "fingerprint": laptop, "name": "Laptop", "device_class": "computer",
            "tunnel": "established",
        }]});
        let (inventory, _) =
            alfonso_core::wire::computers::inventory(inventory.to_string().as_bytes())
                .expect("the shared rule's computer reads");
        s.data.computers.inventory = Some(inventory);
        s.data.links.scene(&[(&laptop, "laptop", false)]);
        *s.data.this_computer = Some("Studio".into());
    } else if scene == Computers::Long {
        add_titled(s, "export_reports_to_spreadsheet", "Export reports");
    } else {
        show(s, Scene::Add(Add::Blank));
    }
    let clio = alfonso(s, "Clio", 0);
    let named = |s: &App, id: &str| s.agent(id).map_or_else(String::new, |it| it.name.clone());
    let clio_named = named(s, &clio);
    let first = s.model.agents.first().map(|agent| agent.name.clone());
    let sentence = match scene {
        Computers::Long => format!(
            "{} may always use export_reports_to_spreadsheet with Reports and dashboards of the whole \
             organisation.",
            first.unwrap_or_default()
        ),
        Computers::Changed => {
            format!("{clio_named} may always use read_mail with Gmail and Calendar.")
        }
        Computers::Everywhere => "Any Fonso may send mail to maya@example.com.".to_owned(),
        _ => format!("{clio_named} may always use read_mail with Gmail."),
    };
    let line = match scene {
        Computers::Changed => Some(all_computers::CHANGED),
        Computers::Again => Some(all_computers::UNANSWERED),
        _ => None,
    };
    let block = match scene {
        Computers::Here => Block::HereOnly(None),
        _ => Block::Everywhere(vec![sentence]),
    };
    let window = s.windows.first_id();
    let Some(opened) = super::opened_mut(s, window) else {
        return;
    };
    opened.all = AllComputers::sample(block, scene == Computers::Again);
    if let Some(form) = opened.state.form_mut() {
        if scene == Computers::Everywhere {
            form.who = Some(Who::Any);
        } else if scene != Computers::Long {
            form.what = "read".into();
            form.who = Some(Who::Alfonso(clio));
        }
        if scene == Computers::Here {
            form.who = Some(Who::Any);
        }
        form.line = line.map(all_computers::line);
    }
}

fn add_titled(s: &mut App, action: &str, title: &str) {
    show(s, Scene::Add(Add::Blank));
    let mut row = sample("policies_list")["policies"][0].clone();
    row["action"] = json!(action);
    row["title"] = json!(title);
    row["words"] = Value::Null;
    row["targets"] = json!([]);
    let body = json!({ "policies": [row], "rules": [] });
    let listed = decode_policies(body.to_string().as_bytes()).expect("the scene's listing reads");
    let who = s.model.agents.first().map(|agent| agent.id.clone());
    let window = s.windows.first_id();
    if let Some(opened) = super::opened_mut(s, window) {
        opened.name = "grep.app".into();
        opened.state.listed_answered(Ok(listed));
        if let Some(form) = opened.state.form_mut() {
            form.what = action.to_owned();
            form.who = who.map(Who::Alfonso);
        }
    }
}

fn show(s: &mut App, scene: Scene) {
    s.windows.scene_mut().gate.look_only();
    let long = scene == Scene::Long;
    if long && let Some(agent) = s.model.agents.first_mut() {
        agent.name = "ExtraordinarilyLongAlfonsoNameWithNoSpaces".repeat(2);
    }
    let empty = scene == Scene::Empty;
    // Without rules above it, the history stands in sight whole.
    let listed = listed(s, empty || scene == Scene::Ended, long);
    let page = match scene {
        Scene::Ended => ended(s),
        _ => page(s, empty, long),
    };
    let name = if long {
        "Work mail for the whole organisation's shared inbox \u{b7} operations-and-support"
    } else {
        "Gmail \u{b7} work"
    };
    let mut opened = Opened::new("gmail-work", name.into(), None);
    opened.state.take_reads();
    opened.state.listed_answered(Ok(listed));
    opened.state.page_answered(true, Ok(page));
    let clio = alfonso(s, "Clio", 0);
    match scene {
        Scene::Entry => opened.state.view = View::Entry(8),
        Scene::Add(add) => {
            opened.state.open_form();
            let typed = match add {
                Add::Blank => "",
                Add::Refused => "gmail.com",
                Add::Deny => "ceo@example.com",
                Add::Filled => "maya@example.com",
                Add::Declined => "example.com",
            };
            opened.to = TextEdit::new(typed);
            if let Some(form) = opened.state.form_mut() {
                form.what = "send".into();
                if add != Add::Blank {
                    form.who = Some(Who::Alfonso(clio));
                    form.domain = matches!(add, Add::Refused | Add::Declined);
                }
                match add {
                    Add::Deny => {
                        form.who = Some(Who::Any);
                        form.domain = false;
                        form.effect = RuleEffect::Deny;
                    }
                    Add::Refused => {
                        form.line = add_line(&Err(Refusal::PublicMailDomain), Some("email"), typed);
                    }
                    Add::Declined => {
                        form.line = add_line(&Err(Refusal::Declined), Some("email"), typed);
                    }
                    Add::Blank | Add::Filled => {}
                }
            }
        }
        Scene::Rules | Scene::Menu | Scene::Empty | Scene::Ended | Scene::Long => {}
    }
    let window = s.windows.first_id();
    s.open_dialog(window, Dialog::ConnectionRules(Box::new(opened)));
    if scene == Scene::Menu {
        super::open_setting_menu(s, "send", &mut Tx::default());
    }
}
