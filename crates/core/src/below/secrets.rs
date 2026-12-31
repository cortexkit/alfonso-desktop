//! Tests of `crate::wire::secrets` that need a page: its words, rows or controls.

use crate::wire::Op;
use crate::wire::secrets::delete::DeleteStatement;
use crate::wire::secrets::delete::decode_delete;
use crate::wire::secrets::put::PutValues;
use crate::wire::secrets::*;
use serde_json::Value;
use serde_json::json;

fn sample(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

fn bytes(file: &Value) -> Vec<u8> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let bytes = URL_SAFE_NO_PAD
        .decode(file["reply_b64url"].as_str().unwrap())
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        file["reply"]
    );
    bytes
}

const NOW: i64 = 1_700_000_000_000;

/// `reply`, a recorded `secret.delete` statement reply, carrying
/// `statement` instead of the one it was recorded with.
fn with_statement(reply: &Value, statement: &Value) -> Vec<u8> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let mut reply = reply.clone();
    reply["result"]["statement_b64url"] = URL_SAFE_NO_PAD
        .encode(serde_json::to_vec(statement).unwrap())
        .into();
    serde_json::to_vec(&reply).unwrap()
}

/// `row` as a synced secret whose list names `items` as its values.
fn listed_with(row: &Entry, items: &Value) -> Entry {
    let mut entry = row.clone();
    entry.sync = Some(
        serde_json::from_value(
            json!({"items": items.as_array().unwrap().iter().map(|item| {
            let mut item = item.clone();
            item["owner"] = json!("a".repeat(32));
            item["created_at_ms"] = json!(NOW);
            item
        }).collect::<Vec<_>>()}),
        )
        .unwrap(),
    );
    entry
}

/// The recorded v1 statement reply for `desktop-key`, and a tag's
/// `phone.json` `v2_statement` with that reply's request, computer and
/// secret identity, so it can be checked against the recorded home.
fn v2_statement(phone: &str) -> (Value, Value) {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let preview = sample(fixture!("desktop-secrets-v1/delete.statement.json"));
    let reply: Value = serde_json::from_slice(&bytes(&preview)).unwrap();
    let v1: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(reply["result"]["statement_b64url"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    let phone: Value = serde_json::from_str(phone).unwrap();
    let mut v2 = phone["v2_statement"].clone();
    assert_eq!(v2["v"], "ck-secret-delete-statement/v2");
    for field in ["request_id", "member_id", "secret", "request_expires_at_ms"] {
        v2[field] = v1[field].clone();
    }
    (reply, v2)
}

#[test]
fn secrets_site_login_and_sudo_puts_match_desktop_recordings() {
    use crate::sign_ins::secrets::{site_login, sudo_password};

    let password = "fixture-only-password";
    let origin = "https://login.example.test";
    let user = "desktop-user";
    let otp = "otpauth://totp/Example:desktop-user?secret=JBSWY3DPEHPK3PXP&issuer=Example";
    for (sample_json, put, user, code) in [
        (
            fixture!("desktop-secrets-v1/put.site-login.stored.json"),
            site_login("desktop-site-login", origin, user, password, ""),
            user,
            "",
        ),
        (
            fixture!("desktop-secrets-v1/put.site-login.with-otp.stored.json"),
            site_login("desktop-site-login-with-otp", origin, user, password, otp),
            user,
            otp,
        ),
        (
            fixture!("desktop-secrets-v1/put.sudo.stored.json"),
            sudo_password("desktop-sudo", password),
            "",
            "",
        ),
    ] {
        let recording = sample(sample_json);
        let (target, _, body) =
            put.unwrap()
                .request(PutValues::new(password.into(), user.into(), code.into()));
        assert_eq!(target, Op::VaultOperator.target());
        assert_eq!(
            serde_json::from_slice::<Value>(body.as_ref()).unwrap(),
            recording["request"],
            "{}",
            recording["case"],
        );
        assert_eq!(format!("{body:?}"), "PutBody([redacted])");
        assert_eq!(decode_put(&bytes(&recording)), Ok(()));
    }
}

#[test]
fn secrets_sudo_refusals_use_the_recorded_codes() {
    use crate::sign_ins::secrets::put_refusal;

    for (raw, code, words) in [
        (
            fixture!("desktop-secrets-v1/put.sudo.refused.invalid-target.json"),
            "invalid_credential_id",
            "Name the account sudo runs as.",
        ),
        (
            fixture!("desktop-secrets-v1/put.sudo.refused.setting-off.json"),
            "secret_local_programs_disabled",
            "Turn on local programs for this vault first.",
        ),
    ] {
        let error = decode_put(&bytes(&sample(raw))).unwrap_err();
        assert_eq!(error.code(), Some(code));
        assert_eq!(put_refusal(Kind::LocalProgram, &error), words);
    }
}

/// The tagged v2 statements, `phone.json`'s `v2_statement` in both
/// `sync-change-sets` tags, delete a synced secret on all the person's
/// computers, and the question before it says so: for the one value they
/// name, and for the same statement naming three computers' copies. The
/// recorded v1 statement, for a secret kept on this computer alone, keeps
/// the question that names this computer.
#[test]
fn a_synced_secrets_delete_asks_about_all_your_computers() {
    use crate::sign_ins::secrets::delete_question;

    let rows = decode_list(&bytes(&sample(fixture!(
        "desktop-secrets-v1/list.result.json"
    ))))
    .unwrap()
    .secrets;
    let home = decode_home(&bytes(&sample(fixture!(
        "secret-home-desktop-v1/home.confirm.json"
    ))))
    .unwrap();
    let v1 = DeleteStatement::decode(
        &bytes(&sample(fixture!(
            "desktop-secrets-v1/delete.statement.json"
        ))),
        &rows[0],
        &home,
    )
    .unwrap();
    assert!(!v1.all_computers());
    assert_eq!(v1.items(), 0);
    assert_eq!(
        delete_question("desktop-key", "Studio", Some(&v1)),
        (
            "Delete desktop-key?".to_owned(),
            "Studio removes it for good, with every grant on it.".to_owned()
        )
    );
    for phone in [
        fixture!("sync-change-sets-v1/phone.json"),
        fixture!("sync-change-sets-v1.1/phone.json"),
    ] {
        let (reply, mut v2) = v2_statement(phone);
        assert_eq!(v2["all_computers"], true);
        let one = v2["items"].clone();
        assert_eq!(one.as_array().unwrap().len(), 1);
        let three = json!([
            one[0],
            {"item_id": "2".repeat(32), "version": 1},
            {"item_id": "3".repeat(32), "version": 4},
        ]);
        for (items, count, words) in [
            (
                one,
                1,
                "Every computer removes it for good, with every grant on it.",
            ),
            (
                three,
                3,
                "Every computer removes it for good, with every grant on it. It’s saved with the same value on 3 computers.",
            ),
        ] {
            v2["items"] = items.clone();
            let statement = DeleteStatement::decode(
                &with_statement(&reply, &v2),
                &listed_with(&rows[0], &items),
                &home,
            )
            .unwrap();
            assert!(statement.all_computers());
            assert_eq!(statement.items(), count);
            assert_eq!(
                delete_question("desktop-key", "Studio", Some(&statement)),
                (
                    "Delete desktop-key on all your computers?".to_owned(),
                    words.to_owned()
                )
            );
        }
    }
    // With no statement (the picture of the question) it names the computer.
    assert_eq!(
        delete_question("desktop-key", "Studio", None).0,
        "Delete desktop-key?"
    );
}

#[test]
fn secrets_refusals_never_turn_into_inventory_or_success() {
    let as_error = |result: Result<_, Failure>| result.unwrap_err();
    let rows = decode_list(&bytes(&sample(fixture!(
        "desktop-secrets-v1/list.result.json"
    ))))
    .unwrap()
    .secrets;
    let home = decode_home(&bytes(&sample(fixture!(
        "secret-home-desktop-v1/home.confirm.json"
    ))))
    .unwrap();
    let preview = sample(fixture!("desktop-secrets-v1/delete.statement.json"));
    let commit = DeleteStatement::decode(&bytes(&preview), &rows[0], &home)
        .unwrap()
        .commit(NOW, home.authority())
        .unwrap();
    for (decode, raw, code, words) in [
        (
            "list",
            fixture!("desktop-secrets-v1/list.refused.not-home.json"),
            "secret_home_elsewhere",
            "The secrets are kept on another computer.",
        ),
        (
            "list",
            fixture!("desktop-secrets-v1/list.refused.unstamped.json"),
            "not_found",
            "The computer refused the request.",
        ),
        (
            "put",
            fixture!("desktop-secrets-v1/put.refused.unstamped.json"),
            "not_found",
            "The computer refused the request.",
        ),
        (
            "revoke",
            fixture!("desktop-secrets-v1/revoke.refused.unstamped.json"),
            "not_found",
            "The computer refused the request.",
        ),
        (
            "preview",
            fixture!("desktop-secrets-v1/delete.statement.refused.not-home.json"),
            "secret_home_elsewhere",
            "The secrets are kept on another computer.",
        ),
        (
            "preview",
            fixture!("desktop-secrets-v1/delete.statement.refused.unstamped.json"),
            "not_found",
            "The computer refused the request.",
        ),
        (
            "commit",
            fixture!("desktop-secrets-v1/delete.commit.refused.setting-off.json"),
            "not_found",
            "The computer refused the request.",
        ),
        (
            "commit",
            fixture!("desktop-secrets-v1/delete.commit.refused.unstamped.json"),
            "not_found",
            "The computer refused the request.",
        ),
        (
            "commit",
            fixture!("desktop-confirm-v1/allow.declined.json"),
            "approval_declined",
            "Verifying it’s you didn’t complete, so nothing was deleted.",
        ),
        (
            "commit",
            fixture!("desktop-confirm-v1/allow.unavailable.json"),
            "approval_unavailable",
            "The computer couldn’t ask you to verify it’s you, so nothing was deleted.",
        ),
        (
            "home",
            fixture!("secret-home-desktop-v1/home.refused.invalid_params.json"),
            "invalid_params",
            "The computer didn’t accept the request. This version of Alfonso may not match the computer’s.",
        ),
        (
            "home",
            fixture!("secret-home-desktop-v1/home.refused.unstamped.json"),
            "not_found",
            "The computer refused the request.",
        ),
        (
            "home",
            fixture!("secret-home-desktop-v1/home.refused.unplaceable.json"),
            "remote_setup_incomplete",
            "The computer can’t tell which computer keeps the secrets.",
        ),
    ] {
        let body = bytes(&sample(raw));
        let error = match decode {
            "list" => as_error(decode_list(&body).map(drop)),
            "put" => as_error(decode_put(&body)),
            "revoke" => as_error(decode_revoke(&body).map(drop)),
            "preview" => as_error(DeleteStatement::decode(&body, &rows[0], &home).map(drop)),
            "commit" => as_error(decode_delete(&commit, &body)),
            "home" => as_error(decode_home(&body).map(drop)),
            _ => unreachable!(),
        };
        assert_eq!(error.code(), Some(code));
        assert_eq!(crate::sign_ins::secrets::refusal(&error), words);
    }
}

/// Replays the vault's recorded `secret-key-unusable-v1` set: each
/// refusal's words for a service key, and for an unknown reason its plain
/// line. Only service keys take these words; other kinds keep the general
/// refusal.
#[test]
fn secret_key_unusable_refusals_speak_each_reason_for_service_keys_only() {
    use crate::sign_ins::secrets::put_refusal;
    use crate::wire::secrets::KeyUnusable;

    for (raw, key_unusable, words) in [
        (
            fixture!("secret-key-unusable-v1/operator.too_short.json"),
            KeyUnusable::TooShort { min_length: 16 },
            "This key is too short. A Fonso can only use service keys with at least 16 characters.",
        ),
        (
            fixture!("secret-key-unusable-v1/operator.placeholder_text.json"),
            KeyUnusable::PlaceholderText,
            "This isn’t a real key. Paste the key itself.",
        ),
        (
            fixture!("secret-key-unusable-v1/operator.unsendable_character.json"),
            KeyUnusable::UnsendableCharacter,
            "This key has a character that can’t be sent, such as a line break or an accent. Copy it again.",
        ),
    ] {
        let error = decode_put(&bytes(&sample(raw))).unwrap_err();
        assert_eq!(error.key_unusable(), Some(key_unusable));
        assert_eq!(put_refusal(Kind::AgentApiKey, &error), words);
        assert!(!words.contains('_'));

        let general = crate::sign_ins::secrets::refusal(&error);
        for kind in [Kind::SiteLogin, Kind::LocalProgram, Kind::Unknown] {
            assert_eq!(put_refusal(kind, &error).as_ref(), general);
        }
    }

    // The recorded success after the refusals under the same name decodes as stored.
    let stored = sample(fixture!("secret-key-unusable-v1/operator.stored.json"));
    assert_eq!(decode_put(&bytes(&stored)), Ok(()));

    // `min_length` in the refusal sets the number, and an unknown reason or a
    // missing `min_length` says the one plain line for an unusable key.
    let too_short = sample(fixture!("secret-key-unusable-v1/operator.too_short.json"));
    let mut wider = too_short["reply"].clone();
    wider["result"]["error"]["min_length"] = json!(20);
    let wider = decode_put(&serde_json::to_vec(&wider).unwrap()).unwrap_err();
    assert_eq!(
        put_refusal(Kind::AgentApiKey, &wider),
        "This key is too short. A Fonso can only use service keys with at least 20 characters."
    );

    for changed in [
        serde_json::json!({"reason": "a_reason_from_later"}),
        serde_json::json!({"min_length": Value::Null}),
    ] {
        let mut reply = too_short["reply"].clone();
        for (key, value) in changed.as_object().unwrap() {
            reply["result"]["error"][key] = value.clone();
        }
        let error = decode_put(&serde_json::to_vec(&reply).unwrap()).unwrap_err();
        assert_eq!(error.code(), Some("secret_key_unusable"));
        assert_eq!(
            put_refusal(Kind::AgentApiKey, &error),
            "A Fonso couldn’t use this key."
        );
        // Other kinds keep today's general refusal even for that code.
        assert_eq!(
            put_refusal(Kind::LocalProgram, &error).as_ref(),
            crate::sign_ins::secrets::refusal(&error)
        );
    }
}
