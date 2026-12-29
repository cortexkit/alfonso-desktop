//! Whether somebody hears about the repository of the project's page, with
//! the recorded replies of Service Connections.

use alfonso_core::wire::connections::coverage::{self as wire, Coverage};
use serde_json::{Value, json};

use super::*;

const NAME: &str = "ada-example/bakery-orders";
const NOT_HEARD: &str = "Your Fonsos don't hear about issues and pull requests here yet.";

macro_rules! recorded_reply {
    ($name:literal) => {
        recorded_reply!("github-coverage-v1", $name)
    };
    ($set:literal, $name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/",
            $set,
            "/",
            $name
        ))
    };
}

/// The page of the sample project bakery-orders, whose connection's state is
/// `status`, with nothing known of its repository yet.
fn project_page(status: &'static str) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == "projects-github-choose")
        .unwrap()
        .1;
    rt.update(|s, _| {
        show(s);
        s.data.github_connection.state = State::Unknown;
        s.data.github_connection.coverage.clear();
        quiet(s).script = Some(Script {
            statuses: [status].into(),
            ..Script::default()
        });
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 8);
    rt
}

/// The row at `at` of a recorded reply, given for the page's repository. The
/// recording's two projects are the page's own and shop-signs.
fn answer(rt: &mut Runtime<App>, sample: &str, at: usize) {
    let sample: Value = serde_json::from_str(sample).unwrap();
    let mut row = sample["reply"]["body"]["repositories"][at].clone();
    row["repository"] = json!(NAME);
    if row.get("projects").is_some() {
        assert_eq!(row["projects"], json!(["project-1", "project-2"]));
        row["projects"] = json!(["bakery-orders", "shop-signs"]);
    }
    let body = serde_json::to_vec(&json!({ "repositories": [row] })).unwrap();
    reply(rt, wire::reply(Ok(body)));
}

fn reply(rt: &mut Runtime<App>, rows: Option<Vec<(String, wire::Known)>>) {
    rt.update(|s, _| {
        let driver = quiet(s);
        let number = driver.asking.under_way().expect("a question");
        let _ = driver.send.send(Arrived::Coverage(number, rows));
    });
    settle(rt, 4);
}

#[test]
fn connect_github_distinguishes_an_ended_account_from_an_unchosen_repository() {
    let sample = recorded_reply!("github-coverage-v1.3", "account-disconnected.json");
    let mut rt = project_page(CONNECTED);
    // The sample's first repository belongs to the account that disconnected.
    let sample = sample.replace("example-org", "ada-example");
    answer(&mut rt, &sample, 0);
    assert!(shows(
        &rt,
        "CortexKit's GitHub app is no longer connected to ada-example, because you are no longer an administrator there. An administrator of ada-example can connect it."
    ));
    assert!(!shows(&rt, "Choose repositories…"));
    let mut rt = project_page(CONNECTED);
    answer(&mut rt, &sample, 1);
    assert!(shows(&rt, NOT_HEARD));
    assert!(shows(&rt, "Choose repositories…"));
}

#[test]
fn connect_github_a_projects_page_asks_once_and_says_why_nobody_hears() {
    let mut rt = project_page(CONNECTED);
    assert_eq!(script(&rt).asked, [[NAME]]);
    assert!(!shows(&rt, NOT_HEARD), "nothing is said before the answer");
    answer(&mut rt, recorded_reply!("repository-not-readable.json"), 0);
    assert!(shows(&rt, NOT_HEARD));
    settle(&mut rt, 20);
    rt.frame(120.);
    settle(&mut rt, 4);
    assert_eq!(script(&rt).asked.len(), 1, "it isn't asked on a timer");

    // Repositories chosen on GitHub: once the person is back, the page asks
    // again, and the line goes.
    click_on(&mut rt, "Choose repositories…");
    assert_eq!(rt.take_url_requests(), [INSTALLATIONS]);
    settle(&mut rt, 4);
    assert_eq!(script(&rt).asked.len(), 1);
    for active in [false, true] {
        rt.update(|s, _| *s.windows.first_mut().window_active = active);
        settle(&mut rt, 4);
    }
    assert_eq!(script(&rt).asked.len(), 2);
    answer(&mut rt, recorded_reply!("several-repositories.json"), 0);
    assert!(!shows(&rt, NOT_HEARD));
}

#[test]
fn connect_github_nobody_knowing_keeps_what_stood_and_asks_again() {
    let mut rt = project_page(CONNECTED);
    answer(&mut rt, recorded_reply!("unknown.json"), 1);
    assert!(!shows(&rt, NOT_HEARD), "unknown is not \"not covered\"");
    rt.frame(30.);
    settle(&mut rt, 3);
    assert_eq!(script(&rt).asked.len(), 1);
    rt.frame(31.);
    settle(&mut rt, 3);
    assert_eq!(script(&rt).asked.len(), 2);
    answer(&mut rt, recorded_reply!("no-github-sign-in.json"), 0);
    assert!(shows(&rt, NOT_HEARD));
    // The same again over a line that stands: it stays.
    rt.update(|s, _| quiet(s).asking.all_due());
    settle(&mut rt, 3);
    answer(&mut rt, recorded_reply!("unknown.json"), 1);
    assert!(shows(&rt, NOT_HEARD));
}

#[test]
fn connect_github_an_older_service_connections_leaves_the_page_as_it_was() {
    let mut rt = project_page(NOT_CONNECTED);
    reply(&mut rt, None);
    assert!(!shows(&rt, NOT_HEARD));
    rt.frame(120.);
    settle(&mut rt, 4);
    assert_eq!(script(&rt).asked.len(), 1);
}

/// Service Connections' next version covers a repository that two projects
/// have, and the page says whose Fonsos hear about it as well. The version
/// before it covers none, and keeps its words.
#[test]
fn connect_github_a_repository_of_two_projects_names_the_other_one() {
    const ALSO: &str = "GitHub events also reach the Fonsos of shop-signs.";
    const NEITHER: &str = "This repository belongs to two projects, so no Fonso hears about its issues and pull requests. The other one is shop-signs.";
    let mut rt = project_page(CONNECTED);
    answer(&mut rt, recorded_reply!("several-repositories.json"), 2);
    assert!(shows(&rt, NEITHER) && !shows(&rt, ALSO));
    let next = recorded_reply!("github-coverage-v1.1", "several-repositories.json");
    rt.update(|s, _| quiet(s).asking.all_due());
    settle(&mut rt, 3);
    answer(&mut rt, next, 2);
    assert!(shows(&rt, ALSO) && !shows(&rt, NEITHER));
    // A project whose own folder isn't counted yet doesn't hear "also", and a
    // repository that no other project has says nothing.
    let known = |projects: &[&str]| wire::Known {
        projects: projects.iter().map(|&id| id.into()).collect(),
        ..Coverage::Covered.into()
    };
    for projects in [&["shop-signs", "trail-maps"][..], &[]] {
        rt.update(|s, _| quiet(s).asking.all_due());
        settle(&mut rt, 3);
        reply(&mut rt, Some(vec![(NAME.into(), known(projects))]));
        assert!(!shows(&rt, ALSO), "{projects:?}");
    }
}

/// The name that the folder's Git settings still have stands over the one that
/// GitHub has now, whether anybody hears about the repository or not.
#[test]
fn connect_github_a_renamed_repository_shows_both_names() {
    const NOW: &str = "On GitHub it\u{2019}s called example-org/omega now.";
    let renamed = recorded_reply!("github-coverage-v1.1", "renamed.json");
    let mut rt = project_page(CONNECTED);
    let old = |rt: &Runtime<App>| {
        let elements = rt.elements().into_iter();
        let mut texts = elements.filter(|e| !e.exiting && e.text.as_deref() == Some(NAME));
        let now = top_of(rt, NOW)?;
        texts.find(|e| (0. ..8.).contains(&(now - e.rect[1] - e.rect[3])))
    };
    assert!(!shows(&rt, NOW));
    answer(&mut rt, renamed, 0);
    assert!(old(&rt).is_some(), "the old name stands right over it");
    assert!(!shows(&rt, NOT_HEARD));
    let mut unheard: Value = serde_json::from_str(renamed).unwrap();
    let row = &mut unheard["reply"]["body"]["repositories"][0];
    row["covered"] = json!(false);
    row["reason"] = json!("repository_not_chosen");
    rt.update(|s, _| quiet(s).asking.all_due());
    settle(&mut rt, 3);
    answer(&mut rt, &unheard.to_string(), 0);
    assert!(old(&rt).is_some());
    assert!(top_of(&rt, NOW) < top_of(&rt, NOT_HEARD));
}
