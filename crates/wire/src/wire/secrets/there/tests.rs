use super::super::{Listing, SecretState, decode_list};
use super::*;
use serde_json::json;

const SAMPLES: &str = fixture!("secret-list-other-computers-v1-pretag/samples.json");
const STUDIO: &str = "fed-computer:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const GONE: &str = "fed-computer:cccccccccccccccccccccccccccccccc";

/// The vault's two recorded replies: before its switch to fleet permissions,
/// and after it with a catch-up that isn't complete.
fn replies() -> [Value; 2] {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    [
        "before_the_switch_to_fleet_permissions",
        "fleet_permissions",
    ]
    .map(|name| samples["replies"][name].clone())
}

/// What a reply reads as, with the lines it logged.
fn read(reply: &Value) -> (Listing, Vec<String>) {
    let mut listing = None;
    let lines = crate::log::capture(|| {
        listing = Some(decode_list(reply.to_string().as_bytes()).unwrap());
    });
    (listing.unwrap(), lines)
}

#[test]
fn every_recorded_list_gives_the_other_computers_password_apart_from_this_ones() {
    for reply in replies() {
        let (listing, lines) = read(&reply);
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!(
            read(&json!({"result": reply})).0,
            listing,
            "bare and wrapped"
        );
        let [own] = listing.secrets.as_slice() else {
            panic!("{:?}", listing.secrets);
        };
        assert_eq!(
            (own.name.as_str(), own.state),
            ("sudo", SecretState::Active)
        );
        let [there] = listing.there.as_slice() else {
            panic!("{:?}", listing.there);
        };
        assert_eq!(there.computer, STUDIO);
        let [password] = there.passwords.as_slice() else {
            panic!("{:?}", there.passwords);
        };
        assert_eq!(password.name, "sudo");
        assert_eq!(password.targets[0].user, "root");
        let [value] = password.sync.items.as_slice() else {
            panic!("{:?}", password.sync);
        };
        assert_eq!((value.item_id.as_str(), value.version), ("<item_id>", 1));
        assert_eq!(value.owner, "a".repeat(32));
        assert_ne!(
            Some(&password.sync),
            own.sync.as_ref(),
            "each is its own computer's value"
        );
    }
}

/// The recorded request asks for the list with nothing in it, as this app does.
#[test]
fn the_recorded_request_is_the_one_this_app_sends() {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    let (_, _, body) = super::super::list_request();
    let sent: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(sent["params"], samples["request"]);
}

#[test]
fn a_list_without_the_member_has_no_other_computers_passwords() {
    for mut reply in replies() {
        reply
            .as_object_mut()
            .unwrap()
            .remove("programs_elsewhere")
            .unwrap();
        let (listing, lines) = read(&reply);
        assert!(listing.there.is_empty());
        assert_eq!(listing.secrets.len(), 1);
        assert!(lines.is_empty(), "{lines:?}");
    }
}

/// What this app can't read is left out with a line in the log. Its
/// neighbours, the other computers and this computer's own secrets stay.
#[test]
fn what_cannot_be_read_costs_only_itself() {
    let [mut reply, _] = replies();
    let good = reply["programs_elsewhere"][0]["secrets"][0].clone();
    let broken = |change: fn(&mut Value)| {
        let mut row = good.clone();
        row["name"] = json!("broken");
        change(&mut row);
        row
    };
    reply["programs_elsewhere"] = json!([
        {"computer": STUDIO, "secrets": [
            broken(|row| row["targets"] = json!("root")),
            broken(|row| { row.as_object_mut().unwrap().remove("sync"); }),
            broken(|row| row["sync"]["items"] = json!([])),
            broken(|row| row["kind"] = json!("agent_api_key")),
            broken(|row| row["program"] = json!("ssh")),
            broken(|row| row["use"] = json!("something_new")),
            json!("a word"),
            good.clone(),
        ]},
        {"computer": "no member id", "secrets": [good.clone()]},
        {"computer": 7, "secrets": [good.clone()]},
        {"computer": GONE, "secrets": [good.clone()]},
    ]);
    let (listing, lines) = read(&reply);
    let read_back: Vec<_> = listing
        .there
        .iter()
        .map(|there| (there.computer.as_str(), there.passwords.len()))
        .collect();
    assert_eq!(read_back, [(STUDIO, 1), (GONE, 1)]);
    assert_eq!(listing.secrets.len(), 1);
    assert_eq!(lines.len(), 9, "{lines:#?}");

    reply["programs_elsewhere"] = json!({"computer": STUDIO});
    let (listing, lines) = read(&reply);
    assert!(listing.there.is_empty());
    assert_eq!((listing.secrets.len(), lines.len()), (1, 1));
}

/// Two computers of the person saved different values: the row is one like
/// any other, with both of them.
#[test]
fn a_password_with_values_that_differ_is_read_with_all_of_them() {
    let [mut reply, _] = replies();
    let row = &mut reply["programs_elsewhere"][0]["secrets"][0];
    let mut second = row["sync"]["items"][0].clone();
    second["item_id"] = json!("another");
    second["version"] = json!(4);
    row["sync"]["items"].as_array_mut().unwrap().push(second);
    row["sync_conflict"] = json!({"candidates": row["sync"]["items"]});
    let (listing, lines) = read(&reply);
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!(listing.there[0].passwords[0].sync.items.len(), 2);
}
