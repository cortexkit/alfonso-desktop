//! Made-up reviews of several updates, for pictures and tests. Each package
//! in one is a recorded single review (`fixtures/catalog-review-v2/`) under
//! another name and version, put together the way the service puts the
//! packages of a list together (`multi-update-direct.json`): one section to
//! a module, and the list's first package as the review's subject. No
//! service sent any of them.

use serde_json::{Value, json};

const FLOW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/catalog-review-v2/dependency-flow-update.json"
));
const ACTIONS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/catalog-review-v2/plugin-update-action-rows.json"
));
const KEPT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/catalog-review-v2/plugin-update-keeps-access.json"
));
const SIGN_IN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/catalog-review-v2/plugin-update-sign-in-added.json"
));
const SKILL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/catalog-review-v2/compare.json"
));

/// What a made-up package's part of the review says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// A flow whose access and saved data stay as they are.
    Same,
    /// A flow whose review doesn't say what happens to its access.
    Unsaid,
    /// A flow that needs more access.
    Wider,
    /// A flow that would erase its saved data.
    Erases,
    /// A flow that asks the person to choose something.
    Choice,
    /// A plugin whose access stays as it is.
    PluginKept,
    /// A plugin whose actions change, every change named.
    PluginActions,
    /// A plugin that needs a new sign-in.
    PluginSignIn,
    /// A skill, which has no access of its own.
    Skill,
}

/// One package of a made-up review.
#[derive(Clone, Copy, Debug)]
pub struct Made<'a> {
    pub package: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub said: Said,
    /// The packages that bring it in.
    pub parents: &'a [&'a str],
}

fn recorded(said: Said) -> Value {
    let file = match said {
        Said::Same | Said::Unsaid | Said::Wider | Said::Erases | Said::Choice => FLOW,
        Said::PluginKept => KEPT,
        Said::PluginActions => ACTIONS,
        Said::PluginSignIn => SIGN_IN,
        Said::Skill => SKILL,
    };
    let rows: Vec<Value> = serde_json::from_str(file).expect("a recording");
    let reply = rows[0]["reply_bytes"].as_str().expect("a recorded reply");
    let mut reply: Value = serde_json::from_str(reply).expect("a recorded review");
    reply["result"].take()
}

/// The recorded review that says `made.said`, with the package's name and
/// versions in place of its own and its script's handle numbered `at`.
fn renamed(made: &Made<'_>, at: usize) -> Value {
    let mut one = recorded(made.said);
    let (name, from, to) = (json!(made.package), json!(made.from), json!(made.to));
    let row = &mut one["packages"][0];
    row["name"] = name.clone();
    row["from_version"] = from.clone();
    row["version"] = to.clone();
    row["parents"] = json!(made.parents);
    one["subject"]["name"] = name.clone();
    one["subject"]["version"] = to.clone();
    one["update"]["package"] = name.clone();
    let pair = &mut one["update"]["rows"][0];
    pair["package"] = name.clone();
    pair["from"]["version"] = from.clone();
    pair["to"]["version"] = to.clone();
    // Indexing would add the member to a review that leaves it out.
    let needs = one.get_mut("needs").and_then(Value::as_array_mut);
    for need in needs.into_iter().flatten() {
        need["package"] = name.clone();
        need["version"] = to.clone();
        need["connect_ref"] = json!(format!("<connect-ref-{at}>"));
    }
    let handle = json!(format!("<source-{at}>"));
    for source in one["sources"].as_array_mut().into_iter().flatten() {
        source["package"] = name.clone();
        source["version"] = to.clone();
        source["source_ref"] = handle.clone();
    }
    let section = &mut one["sections"][0];
    if let Some(listed) = section.get_mut("packages") {
        *listed = json!([{"package": name, "version": to}]);
        return one;
    }
    let fact = &mut section["facts"][0];
    fact["package"] = name.clone();
    fact["version"] = to.clone();
    if fact.get("flow").is_none() {
        fact["update"]["from_version"] = from;
        return one;
    }
    fact["flow"]["source"]["source_ref"] = handle;
    let grown = json!([{"kind": "facts_text", "item": "text"}]);
    if made.said != Said::Unsaid {
        fact["flow"]["update"]["access"] = json!({
            "wider": made.said == Said::Wider,
            "growth": if made.said == Said::Wider { grown } else { json!([]) },
            "clears_values": made.said == Said::Erases,
        });
    }
    if made.said == Said::Choice {
        one["picks"] = json!({"sections": [{
            "key": format!("digest-{at}"),
            "kind": "destination",
            "label": "Room for the daily digest",
            "min": 1,
            "max": 1,
            "options": [
                {"id": "room-planning", "label": "Planning"},
                {"id": "room-updates", "label": "Updates"},
            ],
            "package": name,
            "version": to,
        }]});
    }
    one
}

/// The answer to preparing a review of `chosen` in one list, under the
/// handle `id`, which also brings in `brought`.
pub fn review(id: &str, chosen: &[Made<'_>], brought: &[Made<'_>]) -> Value {
    let mut parts: Vec<Value> = chosen
        .iter()
        .chain(brought)
        .enumerate()
        .map(|(at, made)| renamed(made, at + 1))
        .collect();
    let list: Vec<Value> = chosen
        .iter()
        .map(|made| json!({"name": made.package, "version": made.to}))
        .collect();
    let mut all = parts.remove(0);
    all["review_id"] = json!(id);
    all["review_digest"] = json!(format!("digest-of-{id}"));
    all["change"] = match list.as_slice() {
        [one] => json!({"update": one}),
        list => json!({"update": list}),
    };
    for mut part in parts {
        for (path, list) in [
            ("/packages", part["packages"].take()),
            ("/sources", part["sources"].take()),
            ("/update/rows", part["update"]["rows"].take()),
            ("/needs", part["needs"].take()),
            ("/picks/sections", part["picks"]["sections"].take()),
        ] {
            let Value::Array(list) = list else { continue };
            if list.is_empty() {
                continue;
            }
            match path {
                "/needs" if all["needs"].is_null() => all["needs"] = json!([]),
                "/picks/sections" if all["picks"].is_null() => {
                    all["picks"] = json!({"sections": []});
                }
                _ => {}
            }
            extend(&mut all, path, list);
        }
        let mut section = part["sections"][0].take();
        let module = section["module_id"].clone();
        let sections = all["sections"].as_array_mut().expect("sections");
        match sections.iter_mut().find(|one| one["module_id"] == module) {
            Some(same) => {
                let member = if same["facts"].is_array() {
                    "/facts"
                } else {
                    "/packages"
                };
                let Value::Array(list) = section[&member[1..]].take() else {
                    continue;
                };
                extend(same, member, list);
            }
            None => sections.push(section),
        }
    }
    json!({ "result": all })
}

fn extend(value: &mut Value, path: &str, list: Vec<Value>) {
    value
        .pointer_mut(path)
        .and_then(Value::as_array_mut)
        .expect("a list")
        .extend(list);
}
