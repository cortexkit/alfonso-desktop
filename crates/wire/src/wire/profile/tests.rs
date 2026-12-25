use super::*;
use crate::chat_levels::Detail;
use crate::wire::request;
use serde_json::json;
use subc_protocol::RouteTarget;

const EMPTY: &str = include_str!("../../../../../fixtures/user-profile-v1.2/get-empty.json");
const SET: &str =
    include_str!("../../../../../fixtures/user-profile-v1.2/set-computer-savviness.json");
const UNCHANGED: &str =
    include_str!("../../../../../fixtures/user-profile-v1.2/get-unchanged.json");

fn bytes(sample: &str) -> String {
    serde_json::from_str::<Value>(sample).unwrap()["reply"]["reply_bytes"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn user_get_uses_entorhinals_local_management_surface_and_optional_token() {
    for (token, params) in [(None, json!({})), (Some("held"), json!({"token": "held"}))] {
        let (target, _, body) = request(Op::UserGet, &Request { token });
        assert!(
            matches!(target, RouteTarget::ManagementSurface { module_id } if module_id == "entorhinal")
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"method": "user.get", "params": params})
        );
    }
}

#[test]
fn the_pinned_profile_replies_supply_their_level_and_opaque_tokens() {
    assert_eq!(
        reply(bytes(EMPTY).as_bytes()).unwrap(),
        Reply::Updated {
            token: "u1:a0dffa9f9e8f2a9b4077cbf3d6aa5e3e40cc041303771adf321cdb3b3bb934bf".into(),
            level: Level::Activity,
            savviness: None,
        }
    );
    assert_eq!(
        reply(bytes(SET).as_bytes()).unwrap(),
        Reply::Updated {
            token: "u1:7d9e7c93a1b4e97fbc2b89d0eab96833eed2a87e758d9f20a6add3c9592525a9".into(),
            level: Level::Everything,
            savviness: Some(Savviness::Technical),
        }
    );
    assert_eq!(
        reply(bytes(UNCHANGED).as_bytes()).unwrap(),
        Reply::Unchanged {
            token: "u1:b4094acde24170503278f0cb3eafdcda16d5146369be73c7bd912895e0d7c682".into(),
        }
    );
}

#[test]
fn the_technical_level_maps_only_the_three_known_values() {
    let mut body: Value = serde_json::from_str(&bytes(SET)).unwrap();
    let mut profile = Profile::default();
    assert_eq!(profile.level(), Level::Activity);
    for (savviness, level, given) in [
        (1, Level::Conversation, Some(Savviness::Starting)),
        (2, Level::Activity, Some(Savviness::Comfortable)),
        (3, Level::Everything, Some(Savviness::Technical)),
        (0, Level::Activity, None),
        (4, Level::Activity, None),
        (-1, Level::Activity, None),
    ] {
        body["result"]["user"]["computer_savviness"] = json!(savviness);
        profile.apply(Some(reply(&serde_json::to_vec(&body).unwrap()).unwrap()));
        assert_eq!(profile.level(), level, "technical level {savviness}");
        assert_eq!(profile.savviness(), given, "technical level {savviness}");
    }
    body["result"].as_object_mut().unwrap().remove("user");
    assert!(reply(&serde_json::to_vec(&body).unwrap()).is_err());
}

#[test]
fn a_failed_read_falls_back_and_a_later_unchanged_reply_restores_the_level() {
    let mut profile = Profile::default();
    profile.apply(Some(reply(bytes(SET).as_bytes()).unwrap()));
    let held = profile.token().unwrap().to_owned();
    profile.apply(None);
    assert_eq!(profile.level(), Level::Activity);
    // A failed read says nothing of the person's level.
    assert_eq!(profile.savviness(), None);
    assert_eq!(profile.token(), Some(held.as_str()));
    let mut body: Value = serde_json::from_str(&bytes(UNCHANGED)).unwrap();
    body["result"]["token"] = json!(held);
    profile.apply(Some(reply(&serde_json::to_vec(&body).unwrap()).unwrap()));
    assert_eq!(profile.level(), Level::Everything);
    assert_eq!(profile.savviness(), Some(Savviness::Technical));
}

#[test]
fn picking_a_level_overrides_the_profile_until_the_pick_is_cleared() {
    let mut detail = Detail::default();
    assert_eq!(detail.resolve(Level::Everything).level, Level::Everything);
    detail.level = Some(Level::Activity);
    assert_eq!(detail.resolve(Level::Everything).level, Level::Activity);
    assert_eq!(detail.resolve(Level::Conversation).level, Level::Activity);
    detail.level = None;
    assert_eq!(
        detail.resolve(Level::Conversation).level,
        Level::Conversation
    );
}

#[test]
fn reads_are_due_on_connection_activation_or_a_newly_shown_follower() {
    let mut demand = Demand::default();
    demand.observe(false, false, HashSet::from([1]));
    assert!(!demand.take());
    demand.observe(true, false, HashSet::from([1]));
    assert!(demand.take());
    demand.observe(true, true, HashSet::from([1]));
    demand.observe(true, true, HashSet::from([1]));
    assert!(demand.take(), "another poll must preserve a reason to read");
    demand.observe(true, true, HashSet::new());
    assert!(!demand.take());
    demand.observe(true, true, HashSet::from([1]));
    assert!(
        demand.take(),
        "a pane coming back into view triggers a read"
    );
    demand.observe(true, true, HashSet::from([1, 2]));
    assert!(demand.take(), "a second visible pane triggers a read");
    demand.observe(true, true, HashSet::from([1, 2]));
    assert!(!demand.take(), "steady visibility does not trigger a read");
}
