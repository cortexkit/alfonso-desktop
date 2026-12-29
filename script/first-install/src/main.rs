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
    let core = &index["components"]["core"];
    let version = core["version"].as_str().ok_or("no core version")?;
    let mut manifest = serde_json::Map::new();
    for target in [
        "darwin-arm64",
        "linux-x64",
        "linux-arm64",
        "windows-x64",
        "windows-arm64",
    ] {
        let program = &core["assets"][target]["ck"];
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
            return Err(format!("missing or inconsistent ck for {target}").into());
        }
        manifest.insert(target.into(), program.clone());
    }
    println!("{}", serde_json::Value::Object(manifest));
    Ok(())
}
