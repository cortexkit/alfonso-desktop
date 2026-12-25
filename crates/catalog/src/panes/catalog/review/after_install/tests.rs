//! What the step after the recorded install of the Gmail plugin asks for,
//! by the saved sign-ins the vault lists and what it says they have.

use serde_json::{Value, json};

use super::super::rescope::tests::{saved, vault};
use super::super::{Answered, Opening};
use super::*;
use crate::wire::Op;
use crate::wire::projects::review::{Reply, review_reply};

const INSTALL: &str = fixture!("catalog-review-v2/google-slack-google-gmail-first-install.json");
const MODIFY: &str = "https://www.googleapis.com/auth/gmail.modify";
const SETTINGS: &str = "https://www.googleapis.com/auth/gmail.settings.basic";

fn approved() -> Reviewed {
    let rows: Vec<Value> = serde_json::from_str(INSTALL).unwrap();
    let bytes = rows[0]["reply_bytes"].as_str().unwrap().as_bytes().to_vec();
    let Reply::Read(review) = review_reply(Op::CatalogReviewPrepare, Ok(bytes)) else {
        panic!("the recorded review reads");
    };
    let opening = Opening {
        route: "here".into(),
        operation: Operation::Add,
        package: "@cortexkit/plugin-google-gmail".into(),
        version: "1.0.0".into(),
        id: 1,
    };
    let answered = Answered {
        route: "here".into(),
        opening: 1,
    };
    Reviewed::new(opening, &answered, review)
}

fn names(step: &Step) -> Vec<&str> {
    step.ask
        .scopes
        .iter()
        .map(|scope| scope.scope.as_str())
        .collect()
}

fn need(approved: &Reviewed) -> Need {
    review_needs(&approved.assessment().connections).remove(0)
}

fn workspace(id: &str, identity: &str, scopes: Option<&[&str]>) -> Value {
    let mut row = saved(id, "google-workspace", Some(identity), None);
    if let Some(scopes) = scopes {
        row["scopes"] = json!(scopes);
    }
    row
}

fn step(rows: Vec<Value>) -> Option<Step> {
    let approved = approved();
    let step = step_after(&approved, &need(&approved), &vault(rows))?;
    assert_eq!(step.phase, Phase::Asks);
    assert!(!step.ask.missing, "nobody says that they are missing");
    Some(step)
}

/// The one saved sign-in is asked to get exactly what the review named for
/// the plugin, unless the vault says it has it all. Not knowing is no
/// reason to say nothing.
#[test]
fn one_saved_sign_in_is_offered_unless_it_is_known_to_have_them_all() {
    let one = |scopes| {
        step(vec![workspace(
            "oauth:google-workspace",
            "ada@example.com",
            scopes,
        )])
    };
    for lacking in [None, Some(&[][..]), Some(&[MODIFY][..])] {
        let step = one(lacking).expect("the step asks");
        assert_eq!(
            step.line,
            "Gmail needs permissions this sign-in may not have yet."
        );
        assert_eq!(names(&step), [MODIFY, SETTINGS]);
        assert_eq!(step.ask.accounts[0].title, "ada@example.com");
        assert!(!step.ask.picks);
    }
    assert_eq!(one(Some(&["openid", MODIFY, SETTINGS])), None);
}

/// Several saved accounts are listed for a pick, without the ones known to
/// have the permissions; none left to ask about ends the step.
#[test]
fn several_accounts_are_listed_without_the_ones_that_have_the_permissions() {
    let all = Some(&[MODIFY, SETTINGS][..]);
    let two = |home, work| {
        step(vec![
            workspace("oauth:google-workspace", "ada@example.com", home),
            workspace("oauth:google-workspace:work", "ada@work.example", work),
        ])
    };
    let ids = |step: &Step| -> Vec<String> {
        step.ask.accounts.iter().map(|one| one.id.clone()).collect()
    };
    let both = two(None, Some(&[MODIFY][..])).expect("the step asks");
    assert!(both.ask.picks);
    assert_eq!(
        both.line,
        "Gmail needs permissions these sign-ins may not have yet."
    );
    assert_eq!(
        ids(&both),
        ["oauth:google-workspace", "oauth:google-workspace:work"]
    );
    let work = two(all, None).expect("the step asks");
    assert!(
        work.ask.picks,
        "one is still picked, never taken for granted"
    );
    assert_eq!(ids(&work), ["oauth:google-workspace:work"]);
    assert_eq!(two(all, all), None);
}

/// Without a saved sign-in of the service, and for a plugin that was
/// installed before, there is nothing to ask.
#[test]
fn nothing_is_asked_without_a_saved_sign_in_or_an_installation() {
    assert_eq!(step(Vec::new()), None);
    assert_eq!(
        step(vec![saved("oauth:slack", "slack", Some("Ada"), None)]),
        None
    );
    let mut other = approved();
    let need = need(&other);
    for part in &mut other.assessment.parts {
        if let super::super::Part::Plugins { plugins, .. } = part {
            plugins[0].change = Some(FleetChange::AlreadyInstalled);
        }
    }
    assert!(asked(&other, &need).is_empty());
}
