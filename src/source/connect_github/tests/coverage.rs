//! Whether somebody hears about the repository of the project's page, with
//! the recorded replies of Service Connections.

use alfonso_core::wire::connections::coverage as wire;
use serde_json::{Value, json};

use super::*;

const NAME: &str = "ada-example/bakery-orders";
const NOT_HEARD: &str = "Your Fonsos don't hear about issues and pull requests here yet.";

macro_rules! recorded_reply {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/github-coverage-v1/",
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

/// The row at `at` of a recorded reply, given for the page's repository.
fn answer(rt: &mut Runtime<App>, sample: &str, at: usize) {
    let sample: Value = serde_json::from_str(sample).unwrap();
    let mut row = sample["reply"]["body"]["repositories"][at].clone();
    row["repository"] = json!(NAME);
    let body = serde_json::to_vec(&json!({ "repositories": [row] })).unwrap();
    reply(rt, wire::reply(Ok(body)));
}

fn reply(rt: &mut Runtime<App>, rows: Option<Vec<(String, Coverage)>>) {
    rt.update(|s, _| {
        let driver = quiet(s);
        let number = driver.asking.under_way().expect("a question");
        let _ = driver.send.send(Arrived::Coverage(number, rows));
    });
    settle(rt, 4);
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

    // Repositories chosen on GitHub: the page asks again, and the line goes.
    click_on(&mut rt, "Choose repositories…");
    say(&mut rt, recorded!("added-repositories.jsonl"));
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
