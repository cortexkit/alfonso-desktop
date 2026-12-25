use serde_json::Value;
use subc_protocol::RouteTarget;

use super::*;

#[test]
fn project_resolve_matches_registered_path_recordings() {
    use ResolveVia::*;

    for (sample, expected_vias) in [
        (
            fixture!("project-resolve-v1/resolve.json"),
            &[Root, Walk, Worktree, Implicit, Root][..],
        ),
        (
            fixture!("project-resolve-v1/resolve-root-records.json"),
            &[Root, Root, Root, Root, Containment],
        ),
        (
            fixture!("project-resolve-v1/resolve-root-keys.json"),
            &[Root, Root, Root],
        ),
    ] {
        let rows: Vec<Value> = serde_json::from_str(sample).unwrap();
        let mut vias = Vec::new();
        for row in rows {
            let request = &row["request"];
            let reply = &row["reply"];
            let bytes = serde_json::to_vec(reply).unwrap();
            let Some(root) = request["params"]["canonicalRoot"].as_str() else {
                assert_eq!(*request, json!({"method": "resolve", "params": {}}));
                assert_eq!(reply["code"], "invalid_params");
                assert!(resolution(&bytes).is_err());
                continue;
            };

            let query = resolve(root);
            let (target, _, _) = crate::wire::request(query.op(), query.params());
            assert!(
                matches!(target, RouteTarget::ManagementSurface { module_id } if module_id == "entorhinal")
            );
            assert_eq!(query.op(), Op::ProjectResolve);
            assert_eq!(
                serde_json::from_slice::<Value>(&query.body()).unwrap(),
                *request
            );

            let decoded = resolution(&bytes).unwrap();
            let result = &reply["result"];
            assert_eq!(decoded.project_id.as_deref(), result["projectId"].as_str());
            assert_eq!(decoded.gone, result["gone"].as_bool());
            assert_eq!(decoded.canonical_root.as_deref(), Some(root));
            assert_eq!(
                decoded.matched_root.as_deref(),
                result["matchedRoot"].as_str()
            );
            assert_eq!(
                decoded.source_root.as_deref(),
                result["sourceRoot"].as_str()
            );
            assert_eq!(
                decoded.worktree_of.as_deref(),
                result["worktreeOf"].as_str()
            );
            let via = decoded.via.unwrap();
            match via {
                Walk => {
                    assert_eq!(root, "/fixture/root-checkout/subfolder");
                    assert_eq!(
                        decoded.matched_root.as_deref(),
                        Some("/fixture/root-checkout")
                    );
                }
                Worktree => {
                    assert_eq!(decoded.matched_root, None);
                    assert_eq!(
                        decoded.worktree_of.as_deref(),
                        Some("/fixture/root-checkout")
                    );
                }
                Containment => {
                    assert_eq!(decoded.matched_root.as_deref(), Some(root));
                    assert_eq!(
                        decoded.source_root.as_deref(),
                        Some("/fixture/remotes-checkout")
                    );
                }
                _ => {}
            }
            vias.push(via);
        }
        assert_eq!(vias, expected_vias);
    }
}

#[test]
fn project_resolve_preserves_remote_path_spelling() {
    // Both paths are synthetic; their separators and case belong to the holder.
    for (root, checkout) in [
        (r"D:\Work Trees\Foo\..\Bar", r"D:\Main Checkout\Bar"),
        ("/Users/ada/Wörk Trees//Bar", "/Users/ada/Mêin Checkout/Bar"),
    ] {
        assert_eq!(resolve(root).params(), &json!({"canonicalRoot": root}));
        let reply = json!({"result": {
            "via": "worktree", "canonicalRoot": root, "matchedRoot": root,
            "sourceRoot": checkout, "worktreeOf": checkout,
        }});
        let resolved = resolution(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(resolved.canonical_root.as_deref(), Some(root));
        assert_eq!(resolved.matched_root.as_deref(), Some(root));
        assert_eq!(resolved.source_root.as_deref(), Some(checkout));
        assert_eq!(resolved.worktree_of.as_deref(), Some(checkout));
    }
}

#[test]
fn project_resolve_does_not_infer_facts_from_missing_or_null_fields() {
    for bytes in [
        &br#"{"result":{}}"#[..],
        br#"{"result":{"projectId":null,"gone":null,"canonicalRoot":null,"via":null,"matchedRoot":null,"sourceRoot":null,"worktreeOf":null}}"#,
    ] {
        assert_eq!(resolution(bytes).unwrap(), Resolution::default());
    }
    assert_eq!(
        resolution(br#"{"result":{"via":"future_kind"}}"#)
            .unwrap()
            .via,
        Some(ResolveVia::Unknown)
    );
    assert!(resolution(br#"{"result":{"gone":"false"}}"#).is_err());
}
