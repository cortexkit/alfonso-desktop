//! Approvals' recorded replies for confirming and allowing again
//! (`fixtures/permissions-sign-v1.5`), for tests at every level: the
//! cases as recorded, and the list that shows the rows a case is about.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cingulate_grant::{
    DenyComputers, DenyPayload, DenyRecordFacts, GrantPayload, Holder, RecordFacts,
};
use cortexkit_fleet_records::{Computers, DenyLift, LiftedDeny, Record};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::Target;

/// A moment at which every recorded record can be sent.
pub const NOW: i64 = 13_000;

fn file(name: &str) -> Value {
    serde_json::from_str(match name {
        "list" => fixture!("permissions-sign-v1.5/list.json"),
        "confirm" => fixture!("permissions-sign-v1.5/confirm.json"),
        "lift" => fixture!("permissions-sign-v1.5/lift.json"),
        "refusals" => fixture!("permissions-sign-v1.5/refusals.json"),
        other => panic!("no recorded file {other}"),
    })
    .unwrap()
}

/// The recorded case `pointer` (such as `/one_permission`) of `file_name`.
pub fn recorded(file_name: &str, pointer: &str) -> Value {
    let file = file(file_name);
    let case = file.pointer(pointer);
    case.unwrap_or_else(|| panic!("no case {pointer}")).clone()
}

/// The names of the recorded cases in `file_name`.
pub fn cases(file_name: &str) -> Vec<String> {
    file(file_name)
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

pub fn decoded(text: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(text.as_str().unwrap()).unwrap()
}

/// One row of the list for each row of the signed record in `container`,
/// with the ids `ids`, as Approvals would list it: waiting, or a "no".
fn rows(module: &str, container: &Value, ids: &[String]) -> Vec<Value> {
    let container: Value = serde_json::from_slice(&decoded(container)).unwrap();
    let record = &container["record"];
    let canonical = serde_json::to_vec(record).unwrap();
    let decoded_record = Record::decode(&canonical).unwrap();
    let digest = hex::encode(Sha256::digest(&canonical));
    let payload = decoded(&container["payload"]);
    let id = record["id"].as_str().unwrap();
    let payload_digest = record["payload_digest"].as_str().unwrap();
    let names = |machine: &str| match &machine[..1] {
        "1" => "Studio",
        "2" => "Laptop",
        _ => "Mini",
    };
    let state = |machine: &str, state: &str| {
        json!({
            "machine_id": machine, "name": names(machine), "name_source": "paired",
            "reason": null, "result_at_ms": null, "revision": null, "state": state,
            "this_computer": machine.starts_with('1'),
        })
    };
    let (computers, states) = match record["computers"].as_array() {
        None => {
            let known =
                ["1", "2"].map(|first| state(&format!("{first}{}", "0".repeat(31)), "applied"));
            (json!("fleet"), Some(json!(known)))
        }
        Some(ids) => (
            ids.iter()
                .map(|id| state(id.as_str().unwrap(), "pending"))
                .collect(),
            None,
        ),
    };
    let row = |id: &String, own: (&str, &str), key: &str, holder: Value, label: &str| {
        let mut row = json!({
            "id": id, "module": module, "granted_at_ms": 5000, "holder": holder,
            "scope": "target_rule", "subject_label": "Send email",
            "scope_label": format!("Sending email to {label}"),
            "fleet": {"record_digest": digest, "row_key": key, "computers": computers},
        });
        row["fleet"][own.0] = own.1.into();
        if let Some(states) = &states {
            row["fleet"]["states"] = states.clone();
        }
        row
    };
    match &decoded_record {
        Record::Grant(grant) => {
            let Computers::Listed(computers) = &grant.computers else {
                panic!("a permission is for listed computers")
            };
            let facts = RecordFacts {
                id,
                computers,
                payload_digest,
                issued_at_ms: i64::try_from(grant.issued_at_ms).unwrap(),
            };
            let payload = GrantPayload::decode(&payload, facts).unwrap();
            ids.iter()
                .zip(payload.rows())
                .map(|(id, shown)| {
                    let Holder::Agent { agent_id, .. } = shown.holder() else {
                        panic!("the samples' permissions are Fonsos'")
                    };
                    let holder = json!({"kind": "agent", "agent_id": agent_id});
                    let label = &shown.resource().unwrap().label;
                    let own = ("grant_id", grant.id.as_str());
                    let mut row = row(id, own, shown.row_key(), holder, label);
                    row["waiting"] = json!({"reason": "needs_check"});
                    row
                })
                .collect()
        }
        Record::Deny(deny) => {
            let computers = match &deny.computers {
                Computers::Listed(ids) => DenyComputers::Listed(ids.clone()),
                Computers::Fleet => DenyComputers::Fleet,
            };
            let facts = DenyRecordFacts {
                id,
                issuer: &deny.issuer,
                computers: &computers,
                payload_digest,
            };
            let payload = DenyPayload::decode(&payload, facts).unwrap();
            ids.iter()
                .zip(payload.rows())
                .map(|(id, shown)| {
                    let holder = json!({"kind": "every_agent", "label": "Every Fonso"});
                    let label = &shown.resource().unwrap().label;
                    let own = ("deny_id", deny.id.as_str());
                    let mut row = row(id, own, shown.row_key(), holder, label);
                    row["effect"] = "deny".into();
                    row
                })
                .collect()
        }
        _ => panic!("a permission or a denial"),
    }
}

/// The list's reply that shows every row the recorded `prepare` asks about.
pub fn list_for(prepare: &Value) -> Value {
    let targets = prepare["params"]["targets"].as_array().unwrap();
    let mut listed = Vec::new();
    for record in prepare["module_records"].as_array().unwrap() {
        let first = targets
            .iter()
            .find(|target| target["id"] == record["params"]["id"])
            .unwrap();
        let ids: Vec<String> = targets
            .iter()
            .filter(|target| target["record_digest"] == first["record_digest"])
            .map(|target| target["id"].as_str().unwrap().to_owned())
            .collect();
        let module = record["module"].as_str().unwrap();
        listed.extend(rows(module, &record["reply"]["container_b64url"], &ids));
    }
    list_of(&listed)
}

/// A list's reply with the rows `rows`, all of one module.
pub fn list_of(rows: &[Value]) -> Value {
    let module = rows
        .first()
        .map_or("plexus", |row| row["module"].as_str().unwrap());
    let version = hex::encode(Sha256::digest(serde_json::to_vec(rows).unwrap()));
    json!({
        "fleet_status_read_at_ms": NOW,
        "modules": [{"module": module, "status": "ok", "grants": rows}],
        "version": version,
    })
}

/// The rows of [`four`]; the last two belong to one record.
pub const FOUR: [&str; 4] = [
    "mail-1-agent-cedar",
    "mail-3-agent-marble",
    "mail-2-agent-cedar",
    "mail-2-agent-marble",
];

/// Two recorded records of one row each and one of two rows, as one `prepare`.
pub fn four() -> Value {
    let mut two = recorded("confirm", "/two_records/prepare");
    let pair = recorded("confirm", "/several_rows_of_one_record/prepare");
    for list in ["/params/targets", "/module_records", "/reply/records"] {
        let more = pair.pointer(list).unwrap().as_array().unwrap().clone();
        let into = two.pointer_mut(list).unwrap().as_array_mut().unwrap();
        into.extend(more);
    }
    two
}

/// What Approvals answers to a call that publishes `containers`.
pub fn published(containers: &Value) -> Value {
    let records = containers.as_array().unwrap().iter().map(|container| {
        let container: Value = serde_json::from_slice(&decoded(container)).unwrap();
        let record = &container["record"];
        json!({
            "id": record["id"], "state": "queued",
            "record_digest": hex::encode(Sha256::digest(serde_json::to_vec(record).unwrap())),
        })
    });
    json!({"records": records.collect::<Vec<_>>()})
}

/// The exchange that lifts the recorded denial `id` by itself, as the app
/// asks for it: the recorded denial, and a lift that names it alone.
pub fn lift_alone(id: &str) -> Value {
    let mut case = recorded("lift", "/denials_of_other_computers/prepare");
    let only = |list: &Value, id: &dyn Fn(&Value) -> bool| -> Vec<Value> {
        let list = list.as_array().unwrap().iter();
        list.filter(|one| id(one)).cloned().collect()
    };
    let targets = only(&case["params"]["targets"], &|one| one["id"] == id);
    let digest = targets[0]["record_digest"].as_str().unwrap().to_owned();
    case["params"]["targets"] = targets.into();
    case["module_records"] = only(&case["module_records"], &|one| one["params"]["id"] == id).into();
    let records = case["reply"]["records"].as_array().unwrap().clone();
    let (record, deny) = records
        .iter()
        .find_map(|record| {
            let denies = record["denies"].as_array().unwrap();
            let own = denies.iter().find(|deny| {
                hex::encode(Sha256::digest(decoded(&deny["record_b64url"]))) == digest
            })?;
            Some((record, own.clone()))
        })
        .unwrap();
    let Ok(Record::DenyLift(whole)) = Record::decode(&decoded(&record["record_b64url"])) else {
        panic!("a lift");
    };
    let lift = Record::DenyLift(DenyLift {
        lifts: vec![LiftedDeny {
            deny_id: deny["deny_id"].as_str().unwrap().into(),
            deny_digest: digest,
        }],
        ..whole
    });
    case["reply"]["records"] = json!([{
        "record_b64url": URL_SAFE_NO_PAD.encode(lift.canonical_bytes().unwrap()),
        "lines": deny["lines"],
        "denies": [deny],
    }]);
    case
}

/// The rows a recorded `prepare` names, as the list `inventory` shows them.
pub fn targets(
    prepare: &Value,
    action: super::Action,
    inventory: &crate::wire::permissions::Inventory,
) -> Vec<Target> {
    let asked = prepare["params"]["targets"].as_array().unwrap().iter();
    asked
        .map(|asked| {
            let row = inventory
                .shown()
                .find(|grant| asked["id"] == grant.id && asked["module"] == grant.module);
            Target::of(row.expect("the row is listed"), action).expect("it can be asked for")
        })
        .collect()
}

/// Service Connections' recorded exchanges for a plugin that is switched on
/// for a Fonso on all of the person's computers
/// (`fixtures/shared-permissions-writing-v1.1-pretag`), and those where a press alone
/// is enough or no longer is (`fixtures/shared-permissions-by-tap-v1.1`),
/// each its `request` and its `reply`.
pub mod plugins {
    use super::{Value, decoded, list_of};

    /// The moment at which every one of them was recorded.
    pub const NOW: i64 = 1_800_000_000_000;
    /// The Fonso Ada and the plugin the exchanges are about.
    pub const ADA: &str = "agent_0000000000000001";
    pub const NOTES: &str = "@example/plugin-notes";
    /// The Fonso Cedar and the plugin of the exchanges about a press.
    pub const CEDAR: &str = "agent_cedar";
    pub const MAIL: &str = "@example/plugin-mail";

    pub fn recorded(name: &str) -> Value {
        serde_json::from_str(match name {
            "prepare" => fixture!("shared-permissions-writing-v1.1-pretag/switch-prepare.json"),
            "only-this-computer" => {
                fixture!(
                    "shared-permissions-writing-v1.1-pretag/switch-prepare-only-this-computer.json"
                )
            }
            "stays-here-until" => {
                fixture!(
                    "shared-permissions-writing-v1.1-pretag/switch-prepare-stays-here-until.json"
                )
            }
            "grant" => fixture!("shared-permissions-writing-v1.1-pretag/switch-grant.json"),
            "changed" => {
                fixture!("shared-permissions-writing-v1.1-pretag/switch-grant-changed.json")
            }
            "signer-unknown" => {
                fixture!("shared-permissions-writing-v1.1-pretag/switch-grant-signer-unknown.json")
            }
            "list" => fixture!("shared-permissions-writing-v1.1-pretag/access-list.json"),
            "prepare-tap" => {
                fixture!("shared-permissions-by-tap-v1.1/switch-prepare-tap.json")
            }
            "prepare-check" => {
                fixture!("shared-permissions-by-tap-v1.1/switch-prepare-check.json")
            }
            "grant-tap" => fixture!("shared-permissions-by-tap-v1.1/switch-grant-tap.json"),
            "needs-check" => {
                fixture!("shared-permissions-by-tap-v1.1/switch-grant-needs-check.json")
            }
            "page-waiting" => {
                fixture!("shared-permissions-by-tap-v1.1/permissions-list-waiting.json")
            }
            "page-confirmed" => {
                fixture!("shared-permissions-by-tap-v1.1/permissions-list-confirmed.json")
            }
            other => panic!("no recorded exchange {other}"),
        })
        .unwrap()
    }

    /// The list of the Permissions page over the recorded rows `name`. They come
    /// from Service Connections itself, and Approvals adds to each computer its
    /// name and what is known of the record there.
    pub fn page(name: &str) -> Value {
        let recorded = recorded(name);
        let rows = &recorded["reply"]["result"]["grants"];
        let mut rows = rows.as_array().unwrap().clone();
        for row in &mut rows {
            let waits = row.get("waiting").is_some();
            for one in row["fleet"]["computers"].as_array_mut().unwrap() {
                let id = one.as_str().unwrap().to_owned();
                let here = id.ends_with('a');
                *one = serde_json::json!({
                    "machine_id": id, "name": if here { "Studio" } else { "Laptop" },
                    "name_source": "paired", "reason": null, "result_at_ms": null,
                    "revision": null, "state": if here && waits { "pending" } else { "applied" },
                    "this_computer": here,
                });
            }
        }
        list_of(&rows)
    }

    /// The recorded answer with what is signed changed by `edit`, which gets
    /// the payload, the card beside it and the record.
    pub fn edited(edit: impl FnOnce(&mut Value, &mut Value, &mut Value)) -> Value {
        edited_from("prepare", edit)
    }

    /// The same for the recorded answer `name`.
    pub fn edited_from(name: &str, edit: impl FnOnce(&mut Value, &mut Value, &mut Value)) -> Value {
        let mut reply = recorded(name)["reply"].clone();
        let entry = &mut reply["result"]["records"][0];
        let mut outer = serde_json::json!({ "grant": entry.take() });
        crate::grant_review::edit_fixture(&mut outer, edit);
        *entry = outer["grant"].take();
        reply
    }

    /// The recorded answer, for the Fonso `agent` and the plugin `package`
    /// called `title`, as the record `id`.
    pub fn answer_for(agent: &str, package: &str, title: &str, id: &str) -> Value {
        let mut reply = edited(|payload, card, record| {
            payload["grant_id"] = id.into();
            record["id"] = id.into();
            payload["rows"][0]["holder"]["agent_id"] = agent.into();
            payload["rows"][0]["subject"]["id"] = package.into();
            card["rows"][0]["subject"]["id"] = package.into();
            card["rows"][0]["subject"]["name"] = title.into();
        });
        reply["result"]["names"] = serde_json::json!({ agent: "Ada" });
        reply["result"]["subject_names"] = serde_json::json!({ package: title });
        reply
    }

    /// The record in the container `container`, as it was signed.
    pub fn record_in(container: &Value) -> Vec<u8> {
        let container: Value = serde_json::from_slice(&decoded(container)).unwrap();
        serde_json::to_vec(&container["record"]).unwrap()
    }
}

/// Service Connections' tool rules come from its published examples. The
/// email exchanges and their three-row list belong to a separate sample set.
pub mod rules {
    use subc_client_rs::CallError;
    use subc_protocol::ErrorBody;

    use super::Value;

    /// The moment at which every one of them was recorded.
    pub const NOW: i64 = 1_800_000_000_000;
    /// The Fonso Cedar, and the plugin, its connection and the tool that the
    /// exchanges are about.
    pub const CEDAR: &str = "agent_cedar";
    pub const MAIL: &str = "@example/plugin-mail";
    pub const CONNECTION: &str = "plugin-example__mail";
    pub const TOOL: &str = "save_note";

    pub fn recorded(name: &str) -> Value {
        serde_json::from_str(match name {
            "prepare-tool" => fixture!("rules-prepare-v1.1/prepare-tool.json"),
            "prepare-email" => fixture!("rules-prepare-v1.1-pretag/prepare-email.json"),
            "prepare-email-two-accounts" => {
                fixture!("rules-prepare-v1.1-pretag/prepare-email-two-accounts.json")
            }
            "prepare-stays-here" => fixture!("rules-prepare-v1.1/prepare-stays-here.json"),
            "prepare-stays-here-until" => {
                fixture!("rules-prepare-v1.1/prepare-stays-here-until.json")
            }
            "prepare-only-this-computer" => {
                fixture!("rules-prepare-v1.1/prepare-only-this-computer.json")
            }
            "add-tool" => fixture!("rules-prepare-v1.1/add-tool.json"),
            "add-tool-again" => fixture!("rules-prepare-v1.1/add-tool-again.json"),
            "add-tool-other-record" => {
                fixture!("plexus-0.1.23-pretag/rules-prepare-v1/add-tool-other-record.json")
            }
            "add-tool-taken-away" => fixture!("rules-prepare-v1.1/add-tool-taken-away.json"),
            "add-email" => fixture!("rules-prepare-v1.1-pretag/add-email.json"),
            "add-email-again" => fixture!("rules-prepare-v1.1-pretag/add-email-again.json"),
            "email-permissions-list" => fixture!("rules-prepare-v1.1-pretag/permissions-list.json"),
            "permissions-list" => fixture!("rules-prepare-v1.1/permissions-list.json"),
            "add-grant-changed" => fixture!("rules-prepare-v1.1/add-grant-changed.json"),
            "add-stopped-by-deny" => fixture!("rules-prepare-v1.1/add-stopped-by-deny.json"),
            other => panic!("no recorded exchange {other}"),
        })
        .unwrap()
    }

    /// The reply of the exchange `name`, as the client hands it over.
    pub fn reply(name: &str) -> Result<Vec<u8>, CallError> {
        as_received(&recorded(name)["reply"])
    }

    /// `reply` as the client hands it over.
    pub fn as_received(reply: &Value) -> Result<Vec<u8>, CallError> {
        let Some(code) = reply["code"].as_str() else {
            return Ok(serde_json::to_vec(reply).unwrap());
        };
        let mut error = ErrorBody::new(code, reply["message"].as_str().unwrap_or_default());
        error.detail = reply.get("detail").cloned();
        Err(CallError::Module(error))
    }

    /// The answer to the exchange `name` with what is signed changed by
    /// `edit`, which gets the payload, the card beside it and the record.
    pub fn edited(name: &str, edit: impl FnOnce(&mut Value, &mut Value, &mut Value)) -> Value {
        let mut reply = recorded(name)["reply"].clone();
        let entry = &mut reply["result"]["records"][0];
        let mut outer = serde_json::json!({ "grant": entry.take() });
        crate::grant_review::edit_fixture(&mut outer, edit);
        *entry = outer["grant"].take();
        reply
    }

    /// The recorded answer for the tool, for the Fonso `agent`, the tool
    /// `tool` and the plugin `package` called `title`, as the record `id`.
    pub fn answer_for(agent: &str, tool: &str, package: &str, title: &str, id: &str) -> Value {
        let mut reply = edited("prepare-tool", |payload, card, record| {
            payload["grant_id"] = id.into();
            record["id"] = id.into();
            let row = &mut payload["rows"][0];
            row["holder"]["agent_id"] = agent.into();
            row["subject"]["id"] = package.into();
            row["actions"][0]["id"] = format!("tool.unasked:{tool}").into();
            row["actions"][0]["label"] = format!("Always use {tool}").into();
            card["rows"][0]["subject"]["id"] = package.into();
            card["rows"][0]["subject"]["name"] = title.into();
        });
        reply["result"]["names"] = serde_json::json!({});
        reply["result"]["subject_names"] = serde_json::json!({ package: title });
        reply
    }
}

/// Approvals' recorded cards that carry permissions behind an answer or a
/// list's ticks (`fixtures/option-grant-v1`, over this computer's own route),
/// and those of its second key (`fixtures/option-grant-v1.1`).
pub mod cards {
    use super::{Value, decoded};
    use crate::approval_registration::ApprovalKey;
    use crate::wire::paired_approval::registration::ApprovalPublicKey;

    /// A moment at which every recorded card can be answered.
    pub const NOW: i64 = 13_000;
    /// The answer that gives a lasting permission, on the cards with one.
    pub const ALWAYS: &str = "always_exact";
    /// The answer that installs, on the cards with ticks.
    pub const INSTALL: &str = "install";

    /// The recorded case `name`.
    pub fn recorded(name: &str) -> Value {
        let file = fixture!("option-grant-v1/local-desktop.json");
        case(file, name)
    }

    /// The case `name` of the recording with a second key.
    pub fn tapped(name: &str) -> Value {
        case(fixture!("option-grant-v1.1/tap.json"), name)
    }

    fn case(file: &str, name: &str) -> Value {
        let file: Value = serde_json::from_str(file).unwrap();
        let case = file.get(name);
        case.unwrap_or_else(|| panic!("no case {name}")).clone()
    }

    /// The card of `case` as Approvals serves it to an app that signs.
    pub fn served(case: &Value) -> Value {
        for read in ["get", "list"] {
            let reply = &case[read]["reply"]["result"];
            if let Some(records) = reply["records"].as_array() {
                return records[0].clone();
            }
            if reply.is_object() {
                return reply.clone();
            }
        }
        panic!("a card that is served")
    }

    /// Changes the permission behind the answer at `index`, encoded anew so
    /// that its digest is right again.
    pub fn edit(
        card: &mut Value,
        index: usize,
        edit: impl FnOnce(&mut Value, &mut Value, &mut Value),
    ) {
        let option = &mut card["options"][index];
        crate::grant_review::edit_fixture(option, edit);
        option.as_object_mut().unwrap().remove("title");
    }

    /// The device key that signed the answer of `case`.
    pub fn key(case: &Value) -> ApprovalKey {
        let point = decoded(&case["signed"]["public_key_b64url"]);
        let point = point.as_slice().try_into().unwrap();
        ApprovalKey::from_public(ApprovalPublicKey::P256(point)).unwrap()
    }
}

/// Agents and Projects' recorded reviews whose lists give permissions
/// (`fixtures/catalog-option-grants-v1`), and what it would serve for a review
/// that a dialog can offer: the recorded one names no connector for its
/// package, which this app never asks about.
pub mod reviews {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use cingulate_grant::PickedGrant;
    use serde_json::{Value, json};

    /// The two computers that every offer here is for.
    pub const COMPUTERS: [&str; 2] = [
        "10000000000000000000000000000000",
        "20000000000000000000000000000000",
    ];

    /// The recorded exchange `name` of `file`: what was asked and answered.
    pub fn recorded(file: &str, name: &str) -> (Value, Value) {
        let file = match file {
            "review" => fixture!("catalog-option-grants-v1/review.json"),
            "picked-grants" => fixture!("catalog-option-grants-v1/picked-grants.json"),
            "apply" => fixture!("catalog-option-grants-v1/apply.json"),
            other => panic!("no recorded file {other}"),
        };
        let all: Vec<Value> = serde_json::from_str(file).unwrap();
        let one = all.iter().find(|one| one["case"] == name);
        let one = one.unwrap_or_else(|| panic!("no case {name}"));
        let read = |member: &str| serde_json::from_str(one[member].as_str().unwrap()).unwrap();
        (read("request_bytes"), read("reply_bytes"))
    }

    /// What a list offers that lets each of `agents` use the plugin `package`,
    /// each by a permission of its own, issued at `now_ms`.
    pub fn offer(agents: &[&str], package: &str, now_ms: i64) -> Value {
        let records: Vec<Value> = agents
            .iter()
            .enumerate()
            .map(|(at, agent)| {
                json!({"grant_id": format!("{:032x}", at + 1), "holders": {
                    *agent: {"holder": {"kind": "agent", "agent_id": agent}}}})
            })
            .collect();
        json!({
            "issuer": "plexus", "fleet_id": "12".repeat(16), "computers": COMPUTERS,
            "issued_at_ms": now_ms, "deliver_until_ms": now_ms + 600_000, "expires_at_ms": null,
            "access": [{"subject": {"kind": "package", "id": package}, "actions": [{
                "id": "use", "label": "Use this service", "effect": "change",
                "definition_digest": "ab".repeat(32)}]}],
            "records": records, "subject_names": {package: "Linear"},
        })
    }

    /// The answer about the ticks `selections` in the review `review`, with
    /// each Fonso called as `name` does.
    pub fn picked(review: &Value, selections: &Value, name: &dyn Fn(&str) -> String) -> Value {
        let mut grants = Vec::new();
        for list in review["picks"]["sections"].as_array().unwrap() {
            let Some(offer) = list.get("grant") else {
                continue;
            };
            let key = list["key"].as_str().unwrap();
            let ticked: Vec<String> = serde_json::from_value(selections[key].clone()).unwrap();
            for record in PickedGrant::decode(offer)
                .unwrap()
                .records(&ticked)
                .unwrap()
            {
                let payload: Value = serde_json::from_slice(&record.payload).unwrap();
                let rows = payload["rows"].as_array().unwrap().iter().map(|row| {
                    let id = row["holder"]["agent_id"].as_str().unwrap();
                    json!({"holder": {"id": id, "name": name(id), "name_source": "directory"},
                        "subject": {"id": row["subject"]["id"], "name": "Linear",
                            "name_source": "guard"}})
                });
                grants.push(json!({
                    "section": key, "grant_id": record.grant_id, "signing": "check",
                    "record_b64url": URL_SAFE_NO_PAD.encode(&record.record),
                    "payload_b64url": URL_SAFE_NO_PAD.encode(&record.payload),
                    "card": {"rows": rows.collect::<Vec<_>>(), "computers": []},
                }));
            }
        }
        json!({"result": {
            "review_id": review["review_id"], "review_digest": review["review_digest"],
            "selections": selections, "selections_digest": "cd".repeat(32),
            "signatureList": true, "grants": grants,
        }})
    }
}
