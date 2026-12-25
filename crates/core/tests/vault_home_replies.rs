use alfonso_core::wire::{vault_approval::Authority, vault_cards::home::decode};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;

const PHONE_FLEET: &[u8] = include_bytes!("../../../fixtures/phone-fleet-mixed-v1/cases.json");
const HOME_VECTORS: &[u8] =
    include_bytes!("../../../fixtures/secret-home-vectors-v2/secret-home-v2.json");

enum Location<'a> {
    Here(Option<&'a str>),
    Elsewhere(&'a str),
    Fleet,
    Refused,
}

fn assert_location(bytes: &[u8], expected: Location<'_>, computers: [&str; 2], label: &str) {
    let decoded = decode(bytes);
    let (here, member, fleet) = match expected {
        Location::Here(member) => (true, member, false),
        Location::Elsewhere(member) => (false, Some(member), false),
        Location::Fleet => (true, None, true),
        Location::Refused => {
            assert!(
                decoded.is_none(),
                "{label}: a refusal must not prove a home"
            );
            return;
        }
    };
    let decoded = decoded.unwrap_or_else(|| panic!("{label}: missing vault location"));
    assert_eq!(decoded.member(), member, "{label}");
    assert_eq!(decoded.is_explicit_fleet_home(), fleet, "{label}");
    if fleet {
        // The phone's reply proves location only. It cannot authorize a
        // desktop action, even though the vault is on this computer.
        assert_eq!(decoded.authority(), &Authority::Unreadable, "{label}");
    } else {
        assert_eq!(decoded.authority(), &Authority::Unknown, "{label}");
    }
    assert!(!decoded.authority().confirms(), "{label}");
    assert_eq!(decoded.proves(None), here, "{label}");
    for computer in computers {
        assert_eq!(
            decoded.proves(Some(computer)),
            here && member == Some(computer),
            "{label}: {computer}"
        );
    }
}

#[test]
fn vault_home_replays_every_mixed_fleet_phone_reply() {
    enum PhoneHome {
        Forwarded,
        Elsewhere,
        Fleet,
    }
    use PhoneHome::{Elsewhere, Fleet, Forwarded};

    let fixture: Value = serde_json::from_slice(PHONE_FLEET).unwrap();
    let vaults = &fixture["rig"]["vaults"];
    let desk = vaults["desk"]["member_id"].as_str().unwrap();
    let laptop = vaults["laptop"]["member_id"].as_str().unwrap();
    assert_ne!(desk, laptop);
    let cases = fixture["cases"].as_object().unwrap();
    assert_eq!(cases.len(), 5);

    let mut replayed = 0;
    for (name, expected) in [
        (
            "1_laptop_first_refused",
            [("desk", Forwarded), ("laptop", Elsewhere)],
        ),
        (
            "2_desk_switched_catch_up_pending",
            [("desk", Fleet), ("laptop", Elsewhere)],
        ),
        (
            "3_desk_switched_laptop_forwarded",
            [("desk", Fleet), ("laptop", Elsewhere)],
        ),
        (
            "4_studio_unpaired",
            [("desk", Fleet), ("laptop", Elsewhere)],
        ),
        (
            "5_laptop_switched_after_unpair",
            [("laptop", Fleet), ("desk", Fleet)],
        ),
    ] {
        let steps = cases[name]["steps"].as_array().unwrap();
        let replies: Vec<_> = steps
            .iter()
            .filter(|step| step["request"]["method"] == "secret.home")
            .collect();
        assert_eq!(replies.len(), expected.len(), "{name}");
        for (step, (vault, kind)) in replies.into_iter().zip(expected) {
            let label = format!("{name}/{vault}");
            assert_eq!(step["vault"], vault, "{label}");
            assert_eq!(step["route"], "phone", "{label}");
            let reply = &step["reply"];
            let result = reply["result"].as_object().unwrap();
            assert!(!result.contains_key("desktop_approval"), "{label}");
            let expected_mode = matches!(kind, Fleet).then(|| Value::from("fleet"));
            assert_eq!(result.get("mode"), expected_mode.as_ref(), "{label}");
            let expected = match kind {
                Forwarded => Location::Here(Some(desk)),
                Elsewhere => Location::Elsewhere(desk),
                Fleet => Location::Fleet,
            };
            assert_location(
                &serde_json::to_vec(reply).unwrap(),
                expected,
                [desk, laptop],
                &label,
            );
            replayed += 1;
        }
    }
    assert_eq!(replayed, 10);
}

#[test]
fn vault_home_replays_every_v2_home_vector() {
    let fixture: Value = serde_json::from_slice(HOME_VECTORS).unwrap();
    assert_eq!(fixture["v"], "ck-secret-home-vectors/v2");
    let local = fixture["member_ids"]["self"].as_str().unwrap();
    let remote = fixture["member_ids"]["home"].as_str().unwrap();
    assert_ne!(local, remote);
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 6);
    let replies: Vec<_> = cases
        .iter()
        .filter(|case| case["request"]["method"] == "secret.home")
        .collect();
    assert_eq!(replies.len(), 5);
    for (case, (label, expected)) in replies.into_iter().zip([
        ("home.unset.single", Location::Here(None)),
        ("home.self.named", Location::Here(Some(local))),
        ("home.remote.named", Location::Elsewhere(remote)),
        ("home.refused.unplaceable", Location::Refused),
        ("home.refused.not_phone_route", Location::Refused),
    ]) {
        assert_eq!(case["case"], label);
        let reply = &case["reply"];
        let result = reply.get("result").unwrap_or(reply);
        assert!(result.get("mode").is_none(), "{label}");
        assert!(result.get("desktop_approval").is_none(), "{label}");
        match label {
            "home.refused.unplaceable" => {
                assert_eq!(result["error"]["code"], "remote_setup_incomplete");
            }
            "home.refused.not_phone_route" => {
                assert_eq!(case["reply_frame_type"], "error");
                assert_eq!(reply["code"], "operator_carrier_required");
            }
            _ => {}
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(case["reply_b64url"].as_str().unwrap())
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            *reply,
            "{label}"
        );
        assert_location(&bytes, expected, [local, remote], label);
    }
}
