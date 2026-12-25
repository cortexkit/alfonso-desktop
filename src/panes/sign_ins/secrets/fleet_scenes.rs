//! Pictures of the Secrets page in fleet mode, drawn from the vault's
//! recorded `secret.list` samples.

use alfonso_core::wire::computers::{Candidate, Candidates};
use serde_json::{Value, json};

use super::scenes::{Preview, show_listing};
use crate::state::App;

const CASES: &str = include_str!("../../../../fixtures/secrets-page-fleet-v1/cases.json");
/// The samples' clock: their local grants' last uses are just before it.
pub(super) const NOW: i64 = 1_766_000_000_000;
/// The paired computer the samples' copies mostly sit on.
pub(super) const TRAVEL: &str = "2222bbbb2222bbbb2222bbbb2222bbbb";
const LONG: &str = "WithAnExtremelyLongUnbrokenNameToCheckThatEveryLineStillHasRoom";

/// The desktop route's recorded reply for the case `name`.
pub(super) fn case(name: &str) -> Value {
    let cases: Value = serde_json::from_str(CASES).expect("the recorded cases");
    cases[name]["desktop"]["reply"].clone()
}

/// The person's computers as Callosum lists them: Travel is paired, the
/// samples' third computer isn't.
pub(super) fn computers(s: &mut App, travel: &str) {
    s.data.computers.read = Some(Ok(Candidates {
        registry: "synced".into(),
        devices: vec![Candidate {
            fingerprint: TRAVEL.into(),
            name: travel.into(),
            platform: "macos".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        }],
        automatic_shares: None,
    }));
}

/// This computer's grants on `deploy-key`; with `states`, the first held and
/// the head with workers being removed.
pub(super) fn own(s: &mut App, states: bool) {
    s.model.now = NOW;
    computers(s, "Travel");
    let mut reply = case("fleet_own_grants");
    if states {
        let grants = &mut reply["result"]["secrets"][0]["fleet_grants"];
        grants[0]["state"] = json!("held");
        grants[3]["state"] = json!("removed");
    }
    show_listing(s, Preview::Fleet, &reply, Some("deploy-key"));
}

/// The copies of every recorded state on `deploy-key`, beside one of this
/// computer's grants, with one copy on a computer that isn't paired here.
pub(super) fn copies(s: &mut App, preview: Preview, long: bool) {
    s.model.now = NOW;
    computers(
        s,
        &if long {
            format!("Travel{LONG}")
        } else {
            "Travel".into()
        },
    );
    let name = if long {
        format!("deploy-key{LONG}")
    } else {
        "deploy-key".into()
    };
    let mut reply = case("fleet_own_grants");
    let own = reply["result"]["secrets"][0]["fleet_grants"][0].clone();
    reply["result"]["secrets"][0]["fleet_grants"] = json!([own]);
    reply["result"]["secrets"][0]["name"] = json!(name);
    let copy =
        |case_name: &str| case(case_name)["result"]["other_computers"][0]["secrets"][0].clone();
    let grants: Vec<Value> = ["copy_live", "copy_unconfirmed", "copy_removed"]
        .iter()
        .flat_map(|case_name| copy(case_name)["fleet_grants"].as_array().unwrap().clone())
        .collect();
    let mut travel = copy("copy_live");
    travel["fleet_grants"] = json!(grants);
    travel["name"] = json!(name);
    let mut differs = copy("two_digests");
    differs.as_object_mut().unwrap().remove("local");
    differs["name"] = json!(name);
    let missing = case("copy_secret_missing_here");
    // Two versions of one grant, on a computer that isn't paired here and
    // hasn't said which key it holds under the name.
    reply["result"]["other_computers"] = json!([
        {"computer": format!("fed-computer:{TRAVEL}"), "secrets": [travel]},
        {"computer": missing["result"]["other_computers"][1]["computer"], "secrets": [differs]},
    ]);
    show_listing(s, preview, &reply, Some(&name));
}

/// A copy on Travel whose removal has started (`removing: true` in the
/// recording), beside another copy on Travel that is still allowed.
pub(super) fn removing(s: &mut App) {
    s.model.now = NOW;
    computers(s, "Travel");
    let mut reply = case("copy_removal_pending");
    let live =
        case("copy_live")["result"]["other_computers"][0]["secrets"][0]["fleet_grants"][0].clone();
    let grants = reply["result"]["other_computers"][0]["secrets"][0]["fleet_grants"]
        .as_array_mut()
        .expect("the recorded copy's grants");
    grants.insert(0, live);
    show_listing(s, Preview::Fleet, &reply, Some("deploy-key"));
}

/// A secret only another computer holds, opened.
pub(super) fn elsewhere(s: &mut App) {
    s.model.now = NOW;
    computers(s, "Travel");
    show_listing(
        s,
        Preview::Fleet,
        &case("copy_secret_missing_here"),
        Some("studio-only-key"),
    );
}

/// Before this computer has caught up, with the secret opened.
pub(super) fn catching_up(s: &mut App) {
    s.model.now = NOW;
    computers(s, "Travel");
    show_listing(
        s,
        Preview::Fleet,
        &case("catch_up_incomplete"),
        Some("deploy-key"),
    );
}
