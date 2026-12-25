use serde_json::{Value, json};

use super::{Preview, connector, inventory};
use crate::state::App;

pub(super) fn show(s: &mut App, long: bool) {
    super::show(s, Preview::Rest);
    let mut sample = rows(!long);
    if long {
        s.panes.sign_ins.preview = Some(Preview::Narrow);
        let tail = "LongUnbrokenWordsThatMustLeaveRoomForTheControls";
        for row in &mut sample {
            let name = row["name"].as_str().unwrap();
            row["name"] = json!(format!("{name}{tail}"));
            let label = row["label"].as_str().unwrap_or("personal");
            row["label"] = json!(format!("{label}{tail}"));
            if let Some(plan) = row["plan"]["name"].as_str() {
                row["plan"]["name"] = json!(format!("{plan}{tail}"));
            }
        }
    }
    s.panes.sign_ins.vault = inventory(sample, false);
}

fn rows(all_keys: bool) -> Vec<Value> {
    let sample: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/connectors-v2/inventory.json"
    ))
    .expect("the pinned vault inventory");
    let [meta, personal, studio, voyage, ..] = sample["result"]["rows"]
        .as_array()
        .expect("the recorded rows")
        .as_slice()
    else {
        unreachable!("the recording has the retired key and three working keys");
    };
    let mut keys = vec![personal.clone()];
    // The narrow picture shows one of each row shape so the bottom action fits.
    if all_keys {
        let mut work = personal.clone();
        work["id"] = json!("apikey:openai:work");
        work["label"] = json!("work");
        work["incarnation"] = json!("00000000000000000000000000000007");
        work["added_at_ms"] = json!(1_788_307_200_000_i64); // 2 Sep 2026
        let mut testing = studio.clone();
        testing["id"] = json!("apikey:openai:testing");
        testing["label"] = json!("testing");
        testing["incarnation"] = json!("00000000000000000000000000000008");
        testing["added_at_ms"] = json!(1_788_739_200_000_i64); // 7 Sep 2026
        keys.extend([studio.clone(), work, testing]);
    }
    let mut chatgpt = connector(
        "chatgpt",
        "ChatGPT",
        "ai_models",
        "ok",
        Some("openai"),
        false,
    );
    chatgpt["plan"] = json!({"tier": "pro_200", "name": "Pro", "source": "operator"});
    keys.extend([chatgpt, voyage.clone(), meta.clone()]);
    keys
}
