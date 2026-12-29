use std::{
    fs,
    path::{Path, PathBuf},
};

/// The raw entry the app uses: one check of the person for one text, or for
/// several that one press named.
const ENTRY: &str = "sign_desktop_approval_texts";
/// The same for one text, which only this crate's own tests and probe use.
const FOR_ONE: &str = "sign_desktop_approval_bytes";

/// The app's one signer. Core uses a press to authorize one exact operation
/// before it creates a signing job. Only that job can make the typed inputs
/// for the traits that call the private signing method.
const SIGNER: &str = "src/source/approval_key/store.rs";

/// Core's side of a card's signing job, which alone can make the call that has
/// the Credential Vault sign, on a computer without a key store of its own.
const SIGNING_JOB: &str = "crates/wire/src/grant_approval/signing.rs";

/// The same for what the Permissions page's dialog confirms or lifts: its job
/// is made only from a press that the input gate let through, for the records
/// that the dialog drew.
const PAGE_JOB: &str = "crates/wire/src/permission_sign/signing.rs";

/// The method of either job's input which gives the call.
const VAULT_CALL: &str = "vault_call";

/// The checked card, which puts the call together for [`SIGNING_JOB`].
const SIGNABLE: &str = "crates/wire/src/signable.rs";

/// The private method in [`SIGNER`] that calls the raw entry.
const SIGNER_METHOD: &str = "sign_bytes";

// Name inventory only: this catches a direct reference, not indirect reachability.
fn references(root: &Path, dir: &Path, name: &str, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("source directory") {
        let entry = entry.expect("source entry");
        let path = entry.path();
        let relative = path.strip_prefix(root).unwrap();
        let ty = entry.file_type().expect("source entry type");
        if ty.is_dir() {
            if ![".git", ".cortexkit", "target", "out", "crates/approval-key"]
                .iter()
                .any(|skip| relative == Path::new(skip))
            {
                references(root, &path, name, found);
            }
        } else if ty.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            let source = fs::read_to_string(&path).expect("Rust source");
            if words(&source).any(|word| word == name) {
                found.push(relative.to_path_buf());
            }
        }
    }
}

fn words(source: &str) -> impl Iterator<Item = &str> {
    source.split(|c: char| c != '_' && !c.is_alphanumeric())
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

#[test]
fn sign_entry_inventory() {
    let root = root();
    let mut found = Vec::new();
    references(root, root, ENTRY, &mut found);
    found.sort_unstable();
    assert_eq!(
        found,
        [PathBuf::from(SIGNER)],
        "direct references to the raw sign entry outside the approval-key crate"
    );
    let mut found = Vec::new();
    references(root, root, FOR_ONE, &mut found);
    assert!(found.is_empty(), "{FOR_ONE} outside the crate: {found:?}");
}

/// The one exception stays narrow: the signer's method is private, named in
/// no other file, and called only from the `Signer` trait impls that core's
/// signing jobs call. A new one is added here only once its input can be made
/// by its own signing job alone, for one press.
#[test]
fn the_app_signer_is_reached_only_through_cores_signing_jobs() {
    let root = root();
    let mut found = Vec::new();
    references(root, root, SIGNER_METHOD, &mut found);
    assert_eq!(
        found,
        [PathBuf::from(SIGNER)],
        "{SIGNER_METHOD} named elsewhere"
    );
    let source = fs::read_to_string(root.join(SIGNER)).unwrap();
    assert_eq!(
        source.matches("fn sign_bytes(").count(),
        1,
        "one definition"
    );
    for line in source
        .lines()
        .filter(|line| line.contains("fn sign_bytes("))
    {
        assert!(
            !line.contains("pub"),
            "the signer's method must stay private: {line}"
        );
    }
    let raw_calls = source.matches(&format!("{ENTRY}(")).count();
    assert_eq!(raw_calls, 1, "one call of the raw entry");
    // Every call of the method sits in one of core's signing traits.
    let impls = [
        "impl alfonso_core::presence_approval::Signer for Signer",
        "impl alfonso_core::vault_card_approval::Signer for Signer",
        "impl alfonso_core::fleet_secret_card::paired::Signer for Signer",
        "impl alfonso_core::settings_card_approval::Signer for Signer",
        "impl alfonso_core::permission_sign::Signer for Signer",
        // Its job comes only from a press on a card that signed a permission,
        // for the statement that the same press offered.
        "impl alfonso_core::second_key::Signer for Signer",
        "impl alfonso_core::wire::setting_status::Signer for Signer",
        "impl grant_approval::Signer for Signer",
    ];
    let mut current = None;
    let mut calls = Vec::new();
    for line in source.lines() {
        if line.starts_with("impl ") {
            current = impls.iter().find(|name| line.starts_with(**name)).copied();
        }
        if line.contains("self.sign_bytes(") {
            calls.push(current.expect("a call outside the signing traits"));
        }
    }
    calls.sort_unstable();
    let mut expected = impls.to_vec();
    expected.sort_unstable();
    assert_eq!(calls, expected);
}

/// The vault's own signature is reached the same way: only the signing job of
/// a card, or of the Permissions page's dialog, can make the call, and only the
/// signer's trait for each takes it from there, once.
#[test]
fn the_vault_signs_only_for_a_signing_job_of_a_card_or_the_permissions_page() {
    let root = root();
    let mut found = Vec::new();
    references(root, root, VAULT_CALL, &mut found);
    // The rules' own tests check what such a call holds.
    found.retain(|path| {
        !path.ends_with("grant_approval/tests/vault_tests.rs")
            && !path.ends_with("grant_review/choices_tests/deferred.rs")
            && !path.ends_with("permission_sign/tests.rs")
            && !path.ends_with("permission_sign/tests/press.rs")
            && !path.ends_with("permission_sign/tests/plugin_press.rs")
    });
    found.sort_unstable();
    assert_eq!(
        found,
        [SIGNING_JOB, PAGE_JOB, SIGNABLE, SIGNER].map(PathBuf::from),
        "{VAULT_CALL} named elsewhere"
    );
    let source = fs::read_to_string(root.join(SIGNER)).unwrap();
    let mut current = None;
    let mut calls = Vec::new();
    for line in source.lines() {
        if line.starts_with("impl ") {
            current = Some(line);
        }
        if line.contains(&format!(".{VAULT_CALL}(")) {
            calls.push(current.expect("a call inside a trait"));
        }
    }
    assert_eq!(
        calls,
        [
            "impl grant_approval::Signer for Signer {",
            "impl alfonso_core::permission_sign::Signer for Signer {",
        ]
    );
    // The requests themselves are made in the wire crate alone, that for the
    // second key too, which asks nobody.
    for request in ["VaultApproverSign", "VaultApproverTapSign"] {
        let mut found = Vec::new();
        references(root, root, request, &mut found);
        assert!(
            found.iter().all(|path| path.starts_with("crates/wire")),
            "{found:?}"
        );
    }
}
