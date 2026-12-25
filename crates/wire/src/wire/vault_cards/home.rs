//! Proof of whether this computer holds the vault.

use serde_json::{Value, json};
use subc_client_rs::SubcConsumer;

use crate::wire::vault_approval::{Authority, is_fingerprint};
use crate::wire::{Op, call_options, request, result_or_bare};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Legacy,
    Fleet,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    mode: Mode,
    home: bool,
    member: Option<String>,
    authority: Authority,
}

impl Home {
    pub fn proves(&self, computer: Option<&str>) -> bool {
        self.home && computer.is_none_or(|id| self.member.as_deref() == Some(id))
    }

    pub fn member(&self) -> Option<&str> {
        self.member.as_deref()
    }

    /// Whether `secret.home` explicitly identified a fleet home, not a legacy home.
    pub fn is_explicit_fleet_home(&self) -> bool {
        self.mode == Mode::Fleet
    }

    pub fn authority(&self) -> &Authority {
        &self.authority
    }

    /// Which way the vault keeps its secrets and whether they are here, with
    /// no computer named. A vault names its mode only once it is the fleet's.
    fn for_the_log(&self) -> String {
        let mode = match self.mode {
            Mode::Legacy => "one computer keeps the secrets",
            Mode::Fleet => "the fleet keeps the secrets",
        };
        let place = if self.home { "here" } else { "on another" };
        format!("{mode}, {place}")
    }
}

pub fn decode(bytes: &[u8]) -> Option<Home> {
    decode_result(&result_or_bare(bytes).ok()?)
}

pub(in crate::wire) fn decode_result(result: &Value) -> Option<Home> {
    if result.get("error").is_some() {
        return None;
    }
    let home = result.get("home")?.as_bool()?;
    let member = result.get("home_member_id")?;
    let mode = match result.get("mode") {
        None => Mode::Legacy,
        Some(Value::String(mode))
            if mode == "fleet" && home && member.is_null() && result.get("code").is_none() =>
        {
            Mode::Fleet
        }
        _ => return None,
    };
    let authority = match (result.get("desktop_approval"), mode) {
        (Some(value), _) => decode_authority(value).unwrap_or_else(|| {
            crate::log_line!("vault: secret.home returned unreadable desktop approval settings");
            Authority::Unreadable
        }),
        (None, Mode::Legacy) => Authority::Unknown,
        // A phone can prove where the vault is without advertising desktop approval.
        (None, Mode::Fleet) => Authority::Unreadable,
    };
    Some(Home {
        mode,
        home,
        member: match member {
            Value::Null => None,
            member => Some(super::member(member).ok()?),
        },
        authority,
    })
}

fn decode_authority(value: &Value) -> Option<Authority> {
    super::keys(value, &["mode", "device_fingerprint"], &[]).ok()?;
    let fingerprint = &value["device_fingerprint"];
    match (value["mode"].as_str()?, fingerprint.as_str()) {
        ("confirm", Some(id)) if is_fingerprint(id) => Some(Authority::Confirm(id.into())),
        ("off", None) if fingerprint.is_null() => Some(Authority::Off),
        _ => None,
    }
}

#[cfg(test)]
#[test]
fn vault_confirmation_home_authority_is_optional_and_strict() {
    let reply = |authority: &str| {
        let body = format!(r#"{{"result":{{"home":true,"home_member_id":null{authority}}}}}"#);
        decode(body.as_bytes()).unwrap()
    };
    let id = "00000000000000000000000000000011";
    let with = |mode: &str, fingerprint: &str| {
        reply(&format!(
            r#", "desktop_approval":{{"mode":"{mode}","device_fingerprint":{fingerprint}}}"#
        ))
    };
    assert_eq!(reply("").authority(), &Authority::Unknown);
    let confirmed = with("confirm", &format!("\"{id}\""));
    assert_eq!(confirmed.authority(), &Authority::Confirm(id.into()));
    assert!(confirmed.proves(None));
    assert!(!confirmed.is_explicit_fleet_home());
    assert_eq!(with("off", "null").authority(), &Authority::Off);
    for (mode, fingerprint) in [
        ("confirm", "null"),
        ("confirm", "\"xyz\""),
        // A mode an earlier vault had, for approvals it took without asking.
        ("development", "\"00000000000000000000000000000000\""),
        ("development", "\"00000000000000000000000000000011\""),
        ("off", "false"),
        ("fleet", "null"),
        ("new_mode", "null"),
    ] {
        let home = with(mode, fingerprint);
        assert_eq!(home.authority(), &Authority::Unreadable, "{mode}");
        assert!(!home.authority().confirms(), "{mode}");
        assert!(!home.is_explicit_fleet_home());
    }
    for malformed in [
        r#", "desktop_approval":null"#,
        r#", "desktop_approval":{"mode":"off"}"#,
        r#", "desktop_approval":{"mode":"off","device_fingerprint":null,"extra":true}"#,
    ] {
        assert_eq!(reply(malformed).authority(), &Authority::Unreadable);
    }
}

#[cfg(test)]
#[test]
fn vault_confirmation_home_decodes_the_vaults_recorded_replies() {
    let reply = |sample: &str| -> Vec<u8> {
        let value: Value = serde_json::from_str(sample).unwrap();
        serde_json::to_vec(&value["reply"]).unwrap()
    };
    let home = |sample: &str| decode(&reply(sample)).unwrap();
    let fingerprint = "00000000000000000000000000000011";
    let confirm = home(fixture!("secret-home-desktop-v1/home.confirm.json"));
    assert_eq!(confirm.authority(), &Authority::Confirm(fingerprint.into()));
    assert_eq!(
        home(fixture!("secret-home-desktop-v1/home.development.json")).authority(),
        &Authority::Unreadable
    );
    let named = home(fixture!("secret-home-desktop-v1/home.self.named.json"));
    assert_eq!(named.authority(), &Authority::Off);
    assert!(named.member.is_some());
    let remote = home(fixture!("secret-home-desktop-v1/home.remote.named.json"));
    assert!(!remote.home && remote.member.is_some());
    assert_eq!(
        home(fixture!("secret-home-desktop-v1/home.off.json")).authority(),
        &Authority::Off
    );
    for refused in [
        fixture!("secret-home-desktop-v1/home.refused.unstamped.json"),
        fixture!("secret-home-desktop-v1/home.refused.invalid_params.json"),
        fixture!("secret-home-desktop-v1/home.refused.unplaceable.json"),
    ] {
        assert!(decode(&reply(refused)).is_none());
    }
}

pub async fn read(consumer: &SubcConsumer) -> Option<Home> {
    let (target, identity, body) = request(Op::VaultSecretHome, &json!({}));
    let reply = consumer
        .call(target, identity, body, call_options())
        .await
        .ok()?;
    let home = decode(&reply);
    match &home {
        Some(home) => crate::log_line!("vault: secret.home: {}", home.for_the_log()),
        None => crate::log_line!("vault: secret.home: no readable answer"),
    }
    home
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    use super::*;

    #[test]
    fn vault_home_decodes_every_served_vector() {
        let vectors: Value =
            serde_json::from_slice(fixture_bytes!("secret-home-vectors-v1/secret-home-v1.json"))
                .unwrap();
        let (target, _, body) = request(Op::VaultSecretHome, &json!({}));
        assert_eq!(target, Op::VaultAccessApprove.target());
        let request: Value = serde_json::from_slice(&body).unwrap();
        for case in vectors["cases"].as_array().unwrap() {
            let name = case["case"].as_str().unwrap();
            let bytes = URL_SAFE_NO_PAD
                .decode(case["reply_b64url"].as_str().unwrap())
                .unwrap();
            if name != "list.refused.remote" {
                assert_eq!(request, case["request"], "{name}");
            }
            let expected = match name {
                "home.unset.single" => Some(Home {
                    mode: Mode::Legacy,
                    home: true,
                    member: None,
                    authority: Authority::Unknown,
                }),
                "home.self.named" => Some(Home {
                    mode: Mode::Legacy,
                    home: true,
                    member: Some("fed-computer:00000000000000000000000000000011".into()),
                    authority: Authority::Unknown,
                }),
                "home.remote.named" => Some(Home {
                    mode: Mode::Legacy,
                    home: false,
                    member: Some("fed-computer:00000000000000000000000000000021".into()),
                    authority: Authority::Unknown,
                }),
                "list.refused.remote"
                | "home.refused.unplaceable"
                | "home.refused.not_phone_route" => None,
                _ => panic!("missing expectation for {name}"),
            };
            assert_eq!(decode(&bytes), expected, "{name}");
        }
    }

    /// The desktop's own route answers as the phone's does; an unstamped app's
    /// `not_found` and a refused request prove no home.
    #[test]
    fn vault_home_decodes_the_desktop_route_vectors() {
        let (_, _, body) = request(Op::VaultSecretHome, &json!({}));
        let request: Value = serde_json::from_slice(&body).unwrap();
        let cases: [(&str, &[u8], Option<Home>); 6] = [
            (
                "home.unset.single",
                fixture_bytes!("secret-home-desktop-vectors-v1/home.unset.single.json"),
                Some(Home {
                    mode: Mode::Legacy,
                    home: true,
                    member: None,
                    authority: Authority::Unknown,
                }),
            ),
            (
                "home.self.named",
                fixture_bytes!("secret-home-desktop-vectors-v1/home.self.named.json"),
                Some(Home {
                    mode: Mode::Legacy,
                    home: true,
                    member: Some("fed-computer:00000000000000000000000000000011".into()),
                    authority: Authority::Unknown,
                }),
            ),
            (
                "home.remote.named",
                fixture_bytes!("secret-home-desktop-vectors-v1/home.remote.named.json"),
                Some(Home {
                    mode: Mode::Legacy,
                    home: false,
                    member: Some("fed-computer:00000000000000000000000000000021".into()),
                    authority: Authority::Unknown,
                }),
            ),
            (
                "home.refused.unplaceable",
                fixture_bytes!("secret-home-desktop-vectors-v1/home.refused.unplaceable.json"),
                None,
            ),
            (
                "home.refused.invalid_params",
                fixture_bytes!("secret-home-desktop-vectors-v1/home.refused.invalid_params.json"),
                None,
            ),
            (
                "home.refused.unstamped",
                fixture_bytes!("secret-home-desktop-vectors-v1/home.refused.unstamped.json"),
                None,
            ),
        ];
        for (name, file, expected) in cases {
            let case: Value = serde_json::from_slice(file).unwrap();
            assert_eq!(case["case"], name);
            if name != "home.refused.invalid_params" {
                assert_eq!(request, case["request"], "{name}");
            }
            let bytes = URL_SAFE_NO_PAD
                .decode(case["reply_b64url"].as_str().unwrap())
                .unwrap();
            assert_eq!(decode(&bytes), expected, "{name}");
        }
    }

    #[test]
    fn vault_home_requires_a_complete_reply_and_compares_members_exactly() {
        let home = decode(br#"{"home":true,"home_member_id":null}"#).unwrap();
        assert!(home.proves(None));
        let member = "fed-computer:00000000000000000000000000000011";
        assert!(!home.proves(Some(member)));
        assert!(decode(br#"{"result":{"home":true}}"#).is_none());
        assert!(decode(br#"{"home":true,"home_member_id":"fed-computer:bad"}"#).is_none());
        assert!(decode(br#"{"home":"true","home_member_id":null}"#).is_none());
    }

    #[test]
    fn vault_home_rejects_malformed_explicit_fleet_home() {
        for reply in [
            r#"{"mode":"forwarded","home":true,"home_member_id":null}"#,
            r#"{"mode":"Fleet","home":true,"home_member_id":null}"#,
            r#"{"mode":null,"home":true,"home_member_id":null}"#,
            r#"{"mode":true,"home":true,"home_member_id":null}"#,
            r#"{"mode":1,"home":true,"home_member_id":null}"#,
            r#"{"mode":[],"home":true,"home_member_id":null}"#,
            r#"{"mode":{"mode":"fleet"},"home":true,"home_member_id":null}"#,
            r#"{"mode":"fleet","home":false,"home_member_id":null}"#,
            r#"{"mode":"fleet","home":"true","home_member_id":null}"#,
            r#"{"mode":"fleet","home_member_id":null}"#,
            r#"{"mode":"fleet","home":true}"#,
            r#"{"mode":"fleet","home":true,"home_member_id":"fed-computer:00000000000000000000000000000011"}"#,
            r#"{"mode":"fleet","home":true,"home_member_id":"00000000000000000000000000000011"}"#,
            r#"{"mode":"fleet","home":true,"home_member_id":null,"error":{"code":"not_found"}}"#,
            r#"{"mode":"fleet","home":true,"home_member_id":null,"code":"not_found"}"#,
        ] {
            assert!(decode(reply.as_bytes()).is_none(), "bare: {reply}");
            let wrapped = format!(r#"{{"result":{reply}}}"#);
            assert!(decode(wrapped.as_bytes()).is_none(), "wrapped: {reply}");
        }
    }

    #[test]
    fn vault_home_explicit_fleet_home_does_not_name_a_member() {
        let body = br#"{"mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{"mode":"confirm","device_fingerprint":"00000000000000000000000000000011"}}"#;
        let home = decode(body).unwrap();
        let fingerprint = "00000000000000000000000000000011";
        let member = "fed-computer:00000000000000000000000000000011";
        assert!(home.is_explicit_fleet_home());
        assert!(home.proves(None));
        assert_eq!(home.member(), None);
        assert!(!home.proves(Some(member)));
        assert!(!home.proves(Some(fingerprint)));
        assert_eq!(home.authority(), &Authority::Confirm(fingerprint.into()));
    }

    #[test]
    fn vault_home_fleet_location_does_not_supply_desktop_authority() {
        for declaration in [
            "",
            r#", "desktop_approval":null"#,
            r#", "desktop_approval":{"mode":"confirm"}"#,
            r#", "desktop_approval":{"mode":"off","device_fingerprint":"bad"}"#,
            r#", "desktop_approval":{"mode":"unknown","device_fingerprint":null}"#,
        ] {
            let reply =
                format!(r#"{{"mode":"fleet","home":true,"home_member_id":null{declaration}}}"#);
            for body in [format!(r#"{{"result":{reply}}}"#), reply] {
                let home = decode(body.as_bytes()).unwrap();
                assert!(home.is_explicit_fleet_home());
                assert!(home.proves(None));
                assert_eq!(home.member(), None);
                assert_eq!(home.authority(), &Authority::Unreadable);
                assert!(!home.authority().confirms());
            }
        }
    }
}
