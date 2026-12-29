//! Select the bootstrap programs from one signed release response. The
//! download step must use this output, never the unverified index file.

use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let response = PathBuf::from(env::args_os().nth(1).ok_or("missing response directory")?);
    let bytes = fs::read(response.join("index.json"))?;
    let headers = fs::read_to_string(response.join("index.headers"))?;
    let mut signatures = headers.lines().filter_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case("X-CortexKit-Signature-Ed25519")
            .then(|| value.trim())
    });
    let signature = signatures.next().ok_or("no signature")?;
    if signatures.next().is_some() {
        return Err("ambiguous signature".into());
    }
    cortexkit_release_index::verify_and_parse(&bytes, signature)
        .map_err(|e| format!("release index refused: {e:?}"))?;
    let index: serde_json::Value = serde_json::from_slice(&bytes)?;
    println!("{}", serde_json::Value::Object(ck_manifest(&index)?));
    Ok(())
}

fn ck_manifest(
    index: &serde_json::Value,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let core = &index["components"]["core"];
    let version = core["version"].as_str().ok_or("no core version")?;
    let mut manifest = serde_json::Map::new();
    for target in [
        "darwin-arm64",
        "darwin-x64",
        "linux-x64",
        "linux-arm64",
        "windows-x64",
        "windows-arm64",
    ] {
        let platform = core["assets"].get(target);
        let program = platform.and_then(|assets| assets.get("ck"));
        // Keep absence distinct from a malformed entry in the verified response.
        if target == "darwin-x64"
            && platform.is_none_or(|assets| assets.is_object())
            && program.is_none()
        {
            continue;
        }
        let program = program.ok_or_else(|| format!("missing ck for {target}"))?;
        // The list may name CortexKit's own copy of a release file. The copy
        // stands under the file's SHA-256, and the release it was taken from
        // stays named beside it.
        let release = format!(
            "https://github.com/cortexkit/subconscious/releases/download/subc-core-v{version}/ck-{target}.zip"
        );
        let copy = format!(
            "https://cortexkit.io/releases/v1/files/{}/ck-{target}.zip",
            program["sha256"].as_str().unwrap_or_default()
        );
        let source = program.get("source_url").unwrap_or(&program["url"]);
        let known = program["url"] == release || program["url"] == copy;
        if *source != release || !known || program["reports"] != version {
            return Err(format!("missing or inconsistent ck for {target}"));
        }
        manifest.insert(target.into(), program.clone());
    }
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn ck(target: &str) -> Value {
        json!({
            "reports": "1.2.3",
            "url": format!("https://github.com/cortexkit/subconscious/releases/download/subc-core-v1.2.3/ck-{target}.zip"),
        })
    }

    fn index() -> Value {
        let assets: serde_json::Map<_, _> = [
            "darwin-arm64",
            "linux-x64",
            "linux-arm64",
            "windows-x64",
            "windows-arm64",
        ]
        .into_iter()
        .map(|target| (target.to_owned(), json!({"ck": ck(target)})))
        .collect();
        json!({"components": {"core": {"version": "1.2.3", "assets": assets}}})
    }

    #[test]
    fn intel_ck_is_exposed_only_when_named_by_the_index() {
        let mut index = index();
        assert_eq!(ck_manifest(&index).unwrap().len(), 5);
        index["components"]["core"]["assets"]["darwin-x64"] = json!({"ck": ck("darwin-x64")});
        assert_eq!(ck_manifest(&index).unwrap()["darwin-x64"], ck("darwin-x64"));
    }

    #[test]
    fn malformed_intel_ck_and_missing_required_ck_are_not_absence() {
        let mut index = index();
        index["components"]["core"]["assets"]["darwin-x64"] = json!({"ck": null});
        assert!(ck_manifest(&index).unwrap_err().contains("darwin-x64"));
        let assets = index["components"]["core"]["assets"]
            .as_object_mut()
            .unwrap();
        assets.remove("darwin-x64");
        assets.remove("linux-x64");
        assert!(ck_manifest(&index).unwrap_err().contains("linux-x64"));
    }

    /// The list as it is since CortexKit 0.25.65: each file's copy at
    /// cortexkit.io, and the release it was taken from.
    #[test]
    fn a_copy_counts_only_under_its_own_sum_and_beside_its_release() {
        let sum = "ab".repeat(32);
        let release = ck("linux-x64")["url"].clone();
        let copied = |url: String, source: Value| {
            let mut index = index();
            let program = &mut index["components"]["core"]["assets"]["linux-x64"]["ck"];
            program["sha256"] = json!(sum);
            program["url"] = json!(url);
            program["source_url"] = source;
            ck_manifest(&index)
        };
        let at = |sum: &str, file: &str| {
            format!("https://cortexkit.io/releases/v1/files/{sum}/{file}.zip")
        };
        let good = at(&sum, "ck-linux-x64");
        let taken = copied(good.clone(), release.clone()).unwrap();
        assert_eq!(taken["linux-x64"]["url"], good);
        for (url, source) in [
            (at(&"cd".repeat(32), "ck-linux-x64"), release.clone()),
            (at(&sum, "ck-linux-arm64"), release.clone()),
            (
                "https://example.invalid/ck-linux-x64.zip".into(),
                release.clone(),
            ),
            (
                good.clone(),
                json!("https://example.invalid/ck-linux-x64.zip"),
            ),
            (good.clone(), Value::Null),
        ] {
            assert!(copied(url, source).unwrap_err().contains("linux-x64"));
        }
        // Without a source, only the release itself will do.
        let mut index = index();
        let program = &mut index["components"]["core"]["assets"]["linux-x64"]["ck"];
        program["sha256"] = json!(sum);
        program["url"] = json!(good);
        assert!(ck_manifest(&index).unwrap_err().contains("linux-x64"));
    }
}
