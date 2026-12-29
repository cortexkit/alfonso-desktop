use super::*;
use crate::wire::settings::{decode_plan, decode_schema, decode_show, plan_of, plan_request};
use subc_control::config::ConfigControlResponse;

const OLD: &str = "parakeet-tdt-0.6b-v3";
const NEW: &str = "qwen3-asr-1.7b";
const FILE: &str = "/home/example/cortexkit/voice.jsonc";
const HASH: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn schema() -> Value {
    json!({"type":"object", "properties":{
        NAME:{"type":"string", "default":OLD, "oneOf":[{"const":NEW},{"const":OLD}], "x-ck-apply":"live"},
        "voice_message_order":{"type":"string", "default":"local_first", "x-ck-apply":"live"}
    }})
}

fn schema_read(raw: Value) -> Schema {
    let response =
        json!({"op":"config.schema", "module_id":MODULE, "schema_digest":HASH, "schema":raw});
    decode_schema(response.to_string().as_bytes()).unwrap()
}

fn show(user: Option<Value>) -> Show {
    let mut personal = json!({"voice_message_order":"local_first"});
    if let Some(value) = &user {
        personal[NAME] = value.clone();
    }
    let layers =
        json!([{"layer":"default", "document":{NAME:OLD}}, {"layer":"user", "document":personal}]);
    let source = if user.is_some() { "user" } else { "default" };
    let response = json!({
        "op":"config.show", "module_id":MODULE, "through":"user", "stamped":true, "base_generation":7,
        "layers": layers, "effective":{NAME:user.unwrap_or(json!(OLD))}, "sources":{PATH:source}
    });
    decode_show(response.to_string().as_bytes()).unwrap()
}

fn saved(user: Option<Value>) -> Saved {
    Saved::read(&schema_read(schema()), &show(user)).unwrap()
}

#[test]
fn the_unified_picker_leaves_no_second_hidden_choice_on_download() {
    let mut raw = schema();
    assert!(Saved::read(&schema_read(raw.clone()), &show(None)).is_some());
    raw["properties"]["voice_message_model"] = json!({"type":"string"});
    assert!(Saved::read(&schema_read(raw), &show(None)).is_none());
}

/// A bare daemon plan fixture. Revision and generation deliberately differ.
fn raw_plan(stored: Option<&str>) -> Value {
    let mut previous = json!({"voice_message_order":"local_first"});
    if let Some(stored) = stored {
        previous[NAME] = json!(stored);
    }
    let mut next = previous.clone();
    next[NAME] = json!(NEW);
    let key = json!({"Layer":{"module":MODULE,"path":FILE}}).to_string();
    let declaration = json!({"Declaration": MODULE}).to_string();
    let entry = |value| {
        json!({"kind":"value", "value":{
            "state":{"state":"present", "digest":HASH}, "value":{"kind":"value","value":value}
        }})
    };
    let declared = entry(json!({"op":"config.declare","schema":schema(),"user_file":FILE}));
    json!({"op":"config.plan", "view":{"digest":HASH,"base_revision":123,
        "plan":{"base_revision":123,"base_generation":7,"daemon_incarnation":"test-daemon",
                "active_generations":{},"input_vector":{"inputs":{}},"changeset":{
            "affected_projects":[], "policy_changes":[], "launch_manifests":{},
            "fields":[{"module_id":MODULE,"path":PATH,"project_id":null,"apply":"live","reasons":[],
                        "old":{"kind":"value","value":OLD},"old_source":if stored.is_some() {"user"} else {"default"},
                        "new":{"kind":"value","value":NEW},"new_source":"user"}],
            "apply_plan":{"operation":"change","edit_plan":{"write_back":[{
                "module_id":MODULE,"path":FILE,"candidate_digest":HASH,"expected":{"state":"present","digest":HASH}
            }]}, "previous":{&key: entry(previous), &declaration: declared.clone()},
                 "snapshot":{key: entry(next), declaration: declared},
                 "module_transitions":{MODULE:{"transition":"live","explanation":"", "waits_for_daemon_restart":false,"waits_for_next_start":false}}
            }
        }}
    }})
}

fn plan(raw: &Value) -> PlanView {
    decode_plan(raw.to_string().as_bytes()).unwrap()
}

#[test]
fn speech_choice_reads_the_declared_default_and_only_plans_a_different_choice() {
    let read = saved(None);
    assert_eq!(read.selected, OLD);
    assert!(read.edit(OLD).is_none());
    assert!(read.edit("not-declared").is_none());
    assert_eq!(
        plan_request(&[read.edit(NEW).unwrap()], read.bases()),
        json!({
            "op":"config.plan", "base_generations":{"colliculus":7},
            "edits":[{"module_id":"colliculus","path":"/local_speech_model","layer":"user","set":NEW}]
        })
    );
    let response: ConfigControlResponse = serde_json::from_value(raw_plan(None)).unwrap();
    let ConfigControlResponse::Plan { view } = response else {
        panic!("expected a typed config.plan reply");
    };
    assert!(read.admits(NEW, &plan_of(view).unwrap()));
    let read = saved(Some(json!(OLD)));
    assert!(read.admits(NEW, &plan(&raw_plan(Some(OLD)))));
}

#[test]
fn speech_choice_requires_a_declared_user_setting_and_an_unambiguous_read() {
    let mut schema = schema();
    schema["properties"][NAME]["oneOf"] = json!([{"const":NEW}]);
    assert!(Saved::read(&schema_read(schema), &show(None)).is_none());
    let mut wrong_level = show(None);
    wrong_level.project_id = Some("project".into());
    let schema = schema_read(self::schema());
    assert!(Saved::read(&schema, &wrong_level).is_none());
    assert!(Saved::read(&schema, &show(Some(json!("removed-model")))).is_none());
    assert!(Saved::read(&schema, &show(Some(Value::Null))).is_none());
}

#[test]
fn speech_choice_rejects_a_conflicting_plan_even_if_the_visible_row_matches() {
    let read = saved(None);
    let mut reply = raw_plan(None);
    let key = json!({"Layer":{"module":MODULE,"path":FILE}}).to_string();
    reply["view"]["plan"]["changeset"]["apply_plan"]["snapshot"][key]["value"]["value"]["value"]
        ["voice_message_order"] = json!("online_first");
    assert!(!read.admits(NEW, &plan(&reply)));

    let mut reply = raw_plan(None);
    let change = &mut reply["view"]["plan"]["changeset"];
    let mut extra = change["fields"][0].clone();
    extra["path"] = json!("/voice_message_order");
    change["fields"].as_array_mut().unwrap().push(extra);
    assert!(!read.admits(NEW, &plan(&reply)));
    assert!(!read.admits(NEW, &plan(&raw_plan(Some(OLD)))));

    let mut reply = raw_plan(None);
    reply["view"]["plan"]["changeset"]["apply_plan"]["edit_plan"]["write_back"][0]
        .as_object_mut()
        .unwrap()
        .remove("expected");
    assert!(!read.admits(NEW, &plan(&reply)));
}
