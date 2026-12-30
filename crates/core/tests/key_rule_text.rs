//! A saved key's rule is written for people by one module, so that its port
//! can't be left out in one place and shown in another.

use std::{fs, path::Path};

const RULE: &str = "crates/wire/src/wire/secret_rule.rs";

/// The files that name a rule's `path_prefix`, and what for. A new one that
/// shows a rule calls that module's `text`, `address` or `used_on`.
const NAMES_A_PREFIX: [&str; 9] = [
    RULE,
    "crates/catalog/src/sign_ins/secrets/edit.rs", // Reads what was typed.
    "crates/wire/src/wire/secrets.rs",             // Reads the list; its methods call the module.
    "crates/wire/src/wire/secrets/put.rs",         // Sends a rule; its methods call the module.
    "crates/wire/src/wire/vault_cards.rs",         // Reads and checks a card's rules.
    "crates/wire/src/wire/vault_cards/flow_review.rs", // Holds a checked rule's parts.
    "crates/wire/src/wire/vault_cards/flow_review/grant.rs", // Fills them.
    "crates/wire/src/vault_view.rs",               // The line under an address: "Only /v1".
    "src/panes/sign_ins/secrets/form.rs",          // Reads what was typed.
];

fn sources(folder: &Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|end| end == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn only_one_module_writes_a_keys_rule() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    sources(&root.join("src"), &mut files);
    for member in fs::read_dir(root.join("crates")).unwrap() {
        let source = member.unwrap().path().join("src");
        if source.is_dir() {
            sources(&source, &mut files);
        }
    }
    let mut seen = 0;
    for file in files {
        let name = file.strip_prefix(&root).unwrap();
        let name = name.to_str().unwrap().replace('\\', "/");
        // `crates/core/src/below` holds only tests of the crates below core.
        if ["test", "scenes", "samples", "core/src/below/"]
            .iter()
            .any(|part| name.contains(part))
        {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        // Tests at a file's end build rules of their own.
        let text = text.split("mod tests {").next().unwrap();
        if text.contains("path_prefix") {
            assert!(
                NAMES_A_PREFIX.contains(&name.as_str()),
                "{name} names a key rule's path_prefix: write the rule with {RULE}"
            );
            seen += 1;
        }
        if name != RULE {
            for own in ["\"Used on {", "flat_api_key", "{host}{prefix"] {
                assert!(!text.contains(own), "{name} has its own {own}: use {RULE}");
            }
        }
    }
    assert_eq!(seen, NAMES_A_PREFIX.len());
}
