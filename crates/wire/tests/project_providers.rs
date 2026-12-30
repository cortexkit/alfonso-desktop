//! A project's list of providers for its delegated work, as Model Routing
//! recorded it: no list, an empty one and one with a choice mean three things
//! and must stay apart in the app's reader. The recordings are Routing's own
//! calls to Settings, so the envelope the app gets is built around their data.
use alfonso_wire::wire::settings::decode_show;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{fs, path::Path};

const KEY: &str = "/delegated_providers";

fn sample(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/route-project-providers-v1")
        .join(format!("{name}.json"));
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn absent_empty_and_one_choice_remain_distinct_in_the_desktop_reader() {
    for (name, expected) in [
        ("config-omitted", None),
        ("config-empty", Some(json!([]))),
        ("config-allowlist", Some(json!(["synthetic"]))),
    ] {
        let pair = sample(name);
        let active = &pair["reply"]["active"];
        assert_eq!(pair["request"]["op"], "config.get");
        assert_eq!(active["project_id"], pair["request"]["project_id"]);
        let layers: Vec<_> = active["layers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|layer| {
                let doc: Value = serde_json::from_slice(
                    &STANDARD.decode(layer["bytes"].as_str().unwrap()).unwrap(),
                )
                .unwrap();
                assert_eq!(doc.pointer(KEY), expected.as_ref());
                assert_eq!(layer["project_id"], active["project_id"]);
                json!({"layer":layer["layer"],"project_id":layer["project_id"],"document":doc})
            })
            .collect();
        assert_eq!(layers.len(), usize::from(expected.is_some()));
        let simulated = json!({"module_id":"striatum","base_generation":active["generation"],"project_id":active["project_id"],"effective":active["effective"],"sources":active["sources"],"layers":layers,"stamped":false});
        let shown = decode_show(&serde_json::to_vec(&simulated).unwrap()).unwrap();
        assert_eq!(shown.value_at(KEY), expected.as_ref());
        assert_eq!(shown.source_of(KEY), expected.as_ref().map(|_| "project"));
    }
}
