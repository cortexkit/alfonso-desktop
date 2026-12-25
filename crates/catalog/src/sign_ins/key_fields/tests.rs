use serde_json::{Value, json};

use super::*;
use crate::sign_ins::gateway::fields_operation;

fn samples() -> Value {
    serde_json::from_slice(fixture_bytes!("token-key-v1/desktop-key.json")).unwrap()
}

/// App Store Connect's catalog row as the token-key samples record it.
fn store() -> Provider {
    serde_json::from_value(samples()["login.providers_row"].clone()).unwrap()
}

fn with_fields(fields: Value) -> Provider {
    let mut row = samples()["login.providers_row"].clone();
    row["fields"] = fields;
    serde_json::from_value(row).unwrap()
}

#[test]
fn the_recorded_token_key_row_is_a_key_of_several_values_the_form_can_fill() {
    let store = store();
    assert!(several_values(&store));
    assert!(fillable(&store));
    // A single key lists no fields, and a sign-in is not a key at all.
    let mut single = store.clone();
    single.fields.clear();
    assert!(!several_values(&single) && !fillable(&single));
    let mut signed_in = store.clone();
    signed_in.mode = ProviderMode::Browser;
    assert!(!several_values(&signed_in) && !fillable(&signed_in));
}

/// A field list this app can't fill in is still a key of several values,
/// so it is never started as a sign-in, but it offers no form either.
#[test]
fn an_unknown_malformed_or_repeated_field_offers_no_form() {
    let field = |name: &str, label: &str, kind: &str, max: u64| json!({"name": name, "label": label, "kind": kind, "max_bytes": max});
    let good = field("issuer_id", "Issuer ID", "text", 36);
    for (case, fields) in [
        (
            "unknown kind",
            json!([good, field("key_id", "Key ID", "secret", 10)]),
        ),
        (
            "blank name",
            json!([good, field(" ", "Key ID", "text", 10)]),
        ),
        (
            "blank label",
            json!([good, field("key_id", "", "text", 10)]),
        ),
        (
            "no room",
            json!([good, field("key_id", "Key ID", "text", 0)]),
        ),
        (
            "repeated name",
            json!([good, field("issuer_id", "Issuer ID again", "file", 10)]),
        ),
    ] {
        let entry = with_fields(fields);
        assert!(several_values(&entry), "{case}");
        assert!(!fillable(&entry), "{case}");
    }
    // `key.create` names no account, so a row that needs one offers none.
    let mut account = store();
    account.account_id = AccountId::Required;
    assert!(several_values(&account) && !fillable(&account));
}

#[test]
fn a_name_is_empty_or_up_to_64_letters_digits_dots_underscores_or_hyphens() {
    for empty in ["", "   "] {
        assert_eq!(name(empty), KeyName::Unnamed, "{empty:?}");
        assert_eq!(name(empty).sent(), None);
    }
    let longest = "a".repeat(NAME_MOST);
    for allowed in [
        "work",
        "testflight-watch",
        "a.b_c-1",
        "Z9",
        longest.as_str(),
    ] {
        assert_eq!(name(allowed), KeyName::Named(allowed), "{allowed:?}");
    }
    assert_eq!(name(" work "), KeyName::Named("work"));
    let too_long = "a".repeat(NAME_MOST + 1);
    for refused in [
        too_long.as_str(),
        "my key",
        "w\u{f6}rk",
        "a:b",
        "a/b",
        "a+b",
        "work\u{0}",
    ] {
        assert_eq!(name(refused), KeyName::NotAllowed, "{refused:?}");
        assert_eq!(name(refused).sent(), None);
    }
}

#[test]
fn a_typed_value_fits_by_its_bytes() {
    let store = store();
    let key_id = &store.fields[1];
    assert_eq!(key_id.max_bytes, 10);
    assert!(fits(key_id, "ABCDEFGHIJ"));
    assert!(!fits(key_id, "ABCDEFGHIJK"));
    // Bytes, not characters: five two-byte letters fill ten bytes.
    assert!(fits(key_id, "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"));
    assert!(!fits(key_id, "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}x"));
}

/// The Add dialog's press authorises one form's key for one provider under
/// one name: never a card's, never a later form's, never another name's,
/// and it carries no value of the key.
#[test]
fn the_add_dialogs_press_names_its_form_provider_and_name_and_no_value() {
    let first = add_operation("appstoreconnect", 1, Some("work"), false);
    let local = add_operation("appstoreconnect", 1, Some("work"), true);
    assert_ne!(first, local);
    assert_eq!(
        serde_json::from_str::<Value>(&local.choice).unwrap(),
        json!({"form":1,"name":"work","this_computer_only":true})
    );
    assert_eq!(first.kind, "key.create");
    assert_eq!(first.target, "appstoreconnect");
    assert_eq!(
        serde_json::from_str::<Value>(&first.choice).unwrap(),
        json!({"form": 1, "name": "work"})
    );
    for other in [
        add_operation("appstoreconnect", 2, Some("work"), false),
        add_operation("appstoreconnect", 1, None, false),
        add_operation("appstoreconnect", 1, Some("home"), false),
        add_operation("otherstore", 1, Some("work"), false),
        fields_operation("appstoreconnect", "install-card:01"),
    ] {
        assert_ne!(first, other);
    }
    assert_eq!(
        serde_json::from_str::<Value>(&add_operation("appstoreconnect", 3, None, false).choice)
            .unwrap(),
        json!({"form": 3, "name": null})
    );
}

/// A folder of made-up files for the reading tests, removed when dropped.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("key-fields-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn text_of(chosen: Chosen) -> Option<String> {
    let Chosen::Text(text) = chosen else {
        return None;
    };
    // The only way out of a KeyText is a request body.
    let (_, _, body) = crate::wire::login::create::fields_request(
        "p",
        None,
        &[("v".into(), text)],
        crate::wire::login::create::Destination::Standalone,
        None,
    );
    let sent: Value = serde_json::from_slice(body.as_ref()).unwrap();
    Some(sent["params"]["fields"]["v"].as_str().unwrap().to_owned())
}

#[test]
fn a_chosen_file_is_kept_exactly_and_only_as_far_as_the_field_takes() {
    let folder = Folder::new("read");
    let pem = "-----BEGIN PRIVATE KEY-----\r\nMADEUP\r\n-----END PRIVATE KEY-----\r\n  ";
    let path = folder.file("made-up.p8", pem.as_bytes());
    // Line ends and spaces stay as they are: nothing is rewritten.
    assert_eq!(
        text_of(read_file(&path, pem.len() as u64)).as_deref(),
        Some(pem)
    );
    assert!(matches!(
        read_file(&path, pem.len() as u64 - 1),
        Chosen::TooLarge
    ));
    let big = folder.file("big.p8", &[b'a'; 5000]);
    assert!(matches!(read_file(&big, 4096), Chosen::TooLarge));
}

#[test]
fn a_folder_or_bytes_that_arent_text_are_refused_not_rewritten() {
    let folder = Folder::new("refuse");
    assert!(matches!(read_file(&folder.0, 4096), Chosen::NotText));
    let binary = folder.file("binary.p8", &[0x2d, 0xff, 0xfe, 0x2d]);
    assert!(matches!(read_file(&binary, 4096), Chosen::NotText));
    // Windows reserves NUL even with a file extension. Check that the
    // reader really gets an ordinary file containing the embedded zero.
    let nul = folder.file("embedded-zero.p8", b"KEY\0KEY");
    assert_eq!(std::fs::read(&nul).unwrap(), b"KEY\0KEY");
    assert!(matches!(read_file(&nul, 4096), Chosen::NotText));
    assert!(matches!(
        read_file(&folder.0.join("missing.p8"), 4096),
        Chosen::Unreadable(std::io::ErrorKind::NotFound)
    ));
}
