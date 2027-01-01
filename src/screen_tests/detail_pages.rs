use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

use alfonso_core::{model::Source, wire::details};
use rune::Runtime;
use serde_json::{Value, json};

use super::{click, labelled, rect_of, settle, top_of, window_of};
use crate::panes::work::scenes::{FIRST, OLDER, pinned_reply};
use crate::source::agent_reads::Page;
use crate::state::App;
use crate::views::Component;

const CAMPAIGN: &str = "Delegation tree";
const EMPTY_KIND: &str = "No delegated work of this kind.";

fn read(result: Value) -> details::Read {
    let body = json!({"result": result}).to_string();
    details::details(body.as_bytes()).expect("stand-in details reply")
}

fn work_page(prefix: &str, count: usize, more: Option<&str>) -> details::Read {
    let rows: Vec<_> = (0..count)
        .map(|i| {
            let title = format!("{prefix} {i}");
            json!({"kind": "mason", "id": title, "title": title, "status": "settled"})
        })
        .collect();
    read(json!({"work": rows, "statusHistory": [], "closedAsks": [], "workCursor": more}))
}

fn project(s: &mut App, agent: &str) {
    s.model
        .work
        .insert(agent.into(), s.data.details.listed(agent));
    s.model
        .closed_asks
        .insert(agent.into(), s.data.details.closed_asks(agent));
}

fn list(component: Component, first: details::Read) -> (Runtime<App>, String, Arc<AtomicUsize>) {
    let mut rt = window_of((800., 460.));
    let agent = rt.state.windows.first().focus.clone();
    let wakes = Arc::new(AtomicUsize::new(0));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        s.model.source = Source::Live;
        s.data.details.apply(agent.clone(), Ok(first));
        project(s, &agent);
        s.show_pane_alone(agent.clone(), component);
        let count = wakes.clone();
        s.test_poll_waker = Some(Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        }));
    });
    settle(&mut rt, 3);
    (rt, agent, wakes)
}

fn record(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.data.detail_pages.calls = Some(Vec::new()));
    settle(rt, 2);
}

fn calls(rt: &Runtime<App>) -> &[(Page, Value)] {
    rt.state.data.detail_pages.calls.as_deref().unwrap()
}

fn answer(rt: &mut Runtime<App>, page: &Page, reply: Result<details::Read, (String, bool)>) {
    rt.update(|s, _| {
        page.apply(&mut s.data, reply);
        project(s, page.agent());
    });
    settle(rt, 3);
}

fn bottom(rt: &mut Runtime<App>, viewport: &str) {
    rt.update(|_, tx| tx.scroll_to_bottom_instant(viewport));
    settle(rt, 3);
}

#[test]
fn campaigns_requests_its_own_page_and_draws_the_reply() {
    let (mut rt, agent, _) = list(Component::Work, pinned_reply(FIRST));
    record(&mut rt);
    assert!(
        calls(&rt).is_empty(),
        "the All list is still far from the end"
    );
    let campaigns = labelled(&rt, "Campaigns").expect("Campaigns filter");
    click(&mut rt, campaigns);
    settle(&mut rt, 3);
    let page = Page::Work(agent.clone(), Some("spec_campaign"));
    assert_eq!(calls(&rt).len(), 1, "Campaigns must ask for older work");
    let (actual, params) = &calls(&rt)[0];
    assert_eq!(actual, &page);
    assert_eq!(params["agentId"], agent);
    assert_eq!(params["kinds"], json!(["spec_campaign"]));
    assert!(
        params.get("workCursor").is_none(),
        "a kind starts without the All cursor"
    );
    assert!(
        top_of(&rt, EMPTY_KIND).is_none(),
        "the first filtered page is still on its way"
    );
    assert!(top_of(&rt, CAMPAIGN).is_none());

    let mut reply = pinned_reply(OLDER);
    reply.0.more = None;
    answer(&mut rt, &page, Ok(reply));
    assert!(top_of(&rt, CAMPAIGN).is_some());
    assert_eq!(calls(&rt).len(), 1, "the filtered reply has no next page");
}

#[test]
fn work_filters_keep_the_drawn_list_until_the_chosen_first_page_settles() {
    let rows = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.path.contains("work-rows-2"))
            .filter(|e| e.key.is_some() || e.text.is_some())
            .map(|e| (e.path, e.rect, e.text))
            .collect::<Vec<_>>()
    };
    let opacity = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("work-list-2"))
            .unwrap()
            .opacity
    };
    for words in ["Campaigns", "Sidekicks"] {
        let (mut rt, agent, _) = list(Component::Work, work_page("Newest", 30, Some("next")));
        record(&mut rt);
        let before = rows(&rt);
        assert!(before.len() > 5);
        let choice = labelled(&rt, words).expect("the filter chip");
        click(&mut rt, choice);
        settle(&mut rt, 3);
        let page = Page::Work(
            agent.clone(),
            Some(if words == "Campaigns" {
                "spec_campaign"
            } else {
                "sidekick"
            }),
        );
        assert_eq!(calls(&rt).len(), 1);
        assert_eq!(calls(&rt)[0].0, page);
        assert_eq!(rows(&rt), before);
        assert_eq!(opacity(&rt), 1.);
        rt.frame(0.25);
        settle(&mut rt, 3);
        assert_eq!(rows(&rt), before);
        assert_eq!(opacity(&rt), 0.55);

        if words == "Campaigns" {
            let mut reply = pinned_reply(OLDER);
            reply.0.more = None;
            answer(&mut rt, &page, Ok(reply));
            assert!(top_of(&rt, CAMPAIGN).is_some());
        } else {
            answer(
                &mut rt,
                &page,
                Err(("Agent Coordination didn’t answer.".into(), true)),
            );
            assert!(top_of(&rt, "Couldn’t read older work: Agent Coordination didn’t answer. It is read again shortly.").is_some());
            assert!(top_of(&rt, EMPTY_KIND).is_none());
        }
        assert_eq!(opacity(&rt), 1.);
        let after = rows(&rt);
        assert_ne!(after, before);
        settle(&mut rt, 3);
        assert_eq!(rows(&rt), after);
    }
}

#[test]
fn scrolling_all_reads_one_page_until_the_new_end_is_near() {
    let (mut rt, agent, _) = list(Component::Work, work_page("Newest", 40, Some("first")));
    record(&mut rt);
    assert!(calls(&rt).is_empty());
    bottom(&mut rt, "work-list-2");
    let page = Page::Work(agent, None);
    assert_eq!(calls(&rt).len(), 1);
    assert_eq!(calls(&rt)[0].0, page);
    assert_eq!(calls(&rt)[0].1["workCursor"], "first");
    assert!(calls(&rt)[0].1.get("kinds").is_none());
    settle(&mut rt, 5);
    assert_eq!(
        calls(&rt).len(),
        1,
        "nothing new while the page is in flight"
    );

    answer(&mut rt, &page, Ok(work_page("Earlier", 40, Some("second"))));
    assert_eq!(calls(&rt).len(), 1, "the appended page moved the end away");
    bottom(&mut rt, "work-list-2");
    assert_eq!(calls(&rt).len(), 2);
    assert_eq!(calls(&rt)[1].1["workCursor"], "second");
}

/// The pages a person scrolled in stay while anything draws from the list and
/// for a minute after, so a look at another pane loses nothing. Then only the
/// first page is left, and scrolling down reads the next one again.
#[test]
fn older_work_goes_a_minute_after_its_list_left_sight() {
    let (mut rt, agent, _) = list(Component::Work, work_page("Newest", 40, Some("first")));
    record(&mut rt);
    bottom(&mut rt, "work-list-2");
    let page = Page::Work(agent.clone(), None);
    answer(&mut rt, &page, Ok(work_page("Earlier", 40, Some("second"))));
    let held = |rt: &Runtime<App>| rt.state.data.details.listed(&agent).len();
    let now = Instant::now();
    let at = |rt: &mut Runtime<App>, seconds: u64| {
        let at = now + Duration::from_secs(seconds);
        rt.update(|s, _| s.data.detail_pages.at = Some(at));
        settle(rt, 2);
    };
    let show = |rt: &mut Runtime<App>, component: Component| {
        let agent = agent.clone();
        rt.update(|s, _| s.show_pane_alone(agent, component));
        settle(rt, 3);
    };
    at(&mut rt, 600);
    assert_eq!(held(&rt), 80, "the list is in sight");
    show(&mut rt, Component::Timeline);
    at(&mut rt, 659);
    assert_eq!(held(&rt), 80, "a look at another pane");
    show(&mut rt, Component::Shells);
    at(&mut rt, 1_200);
    assert_eq!(held(&rt), 80, "the Shells pane names its rows by this work");
    show(&mut rt, Component::Timeline);
    at(&mut rt, 1_261);
    assert_eq!(held(&rt), 40, "a minute out of sight");

    let asked = calls(&rt).len();
    rt.update(|s, _| project(s, &agent));
    show(&mut rt, Component::Work);
    bottom(&mut rt, "work-list-2");
    assert_eq!(calls(&rt).len(), asked + 1);
    assert_eq!(calls(&rt)[asked].1["workCursor"], "first");
}

#[test]
fn failed_work_page_leaves_rows_and_waits_before_retrying() {
    let (mut rt, agent, _) = list(Component::Work, work_page("Newest", 1, Some("first")));
    record(&mut rt);
    let page = Page::Work(agent, None);
    assert_eq!(calls(&rt).len(), 1);
    let now = Instant::now();
    rt.update(|s, _| s.data.detail_pages.at = Some(now));
    answer(&mut rt, &page, Err(("No answer.".into(), true)));
    let words = "Couldn’t read older work: No answer. It is read again shortly.";
    assert!(top_of(&rt, words).unwrap() > top_of(&rt, "Newest 0").unwrap());

    rt.update(|s, _| s.data.detail_pages.at = Some(now + Duration::from_secs(29)));
    settle(&mut rt, 3);
    assert!(top_of(&rt, words).is_some());
    assert_eq!(calls(&rt).len(), 1, "still inside core's wait");
    rt.update(|s, _| s.data.detail_pages.at = Some(now + Duration::from_secs(30)));
    settle(&mut rt, 4);
    assert!(top_of(&rt, words).is_none());
    assert_eq!(calls(&rt).len(), 2);
    assert_eq!(calls(&rt)[0], calls(&rt)[1], "retry the failed cursor");
}

#[test]
fn a_pane_out_of_sight_does_not_start_an_older_read() {
    let (mut rt, agent, _) = list(Component::Work, work_page("Newest", 1, Some("first")));
    assert_eq!(
        crate::panes::detail_end::near(&rt.state, crate::state::FIRST).len(),
        1,
        "the old tab saw its end"
    );
    rt.update(|s, _| {
        // Keep the pane and Alfonso, but replace what it shows before the
        // connection becomes available. Only the active component matters.
        s.show_pane_alone(agent.clone(), Component::Timeline);
        s.data.detail_pages.calls = Some(Vec::new());
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, "work-list-2").is_none());
    assert!(calls(&rt).is_empty(), "the hidden work list must not ask");

    rt.update(|s, _| s.show_pane_alone(agent, Component::Work));
    settle(&mut rt, 3);
    assert_eq!(calls(&rt).len(), 1, "the visible list can still ask");
}

#[test]
fn closed_asks_read_the_next_page_near_the_end() {
    let rows: Vec<_> = (0..30)
        .map(|i| {
            json!({"askId": format!("recent-{i}"), "question": format!("Recent question {i}?"),
            "outcome": "answered", "answer": "Yes", "closedAtMs": 1000 - i})
        })
        .collect();
    let first = read(
        json!({"work": [], "statusHistory": [], "closedAsks": rows, "asksCursor": "older-asks"}),
    );
    assert_eq!(first.0.closed_asks.len(), 30);
    let (mut rt, agent, _) = list(Component::Asks, first);
    record(&mut rt);
    assert!(
        calls(&rt).is_empty(),
        "the open list doesn't read older asks"
    );
    let closed = labelled(&rt, "Closed").unwrap();
    click(&mut rt, closed);
    settle(&mut rt, 3);
    assert!(
        calls(&rt).is_empty(),
        "the end of the closed list is still far"
    );
    bottom(&mut rt, "asks-scroll-2");
    let page = Page::ClosedAsks(agent);
    assert_eq!(calls(&rt).len(), 1);
    assert_eq!(calls(&rt)[0].0, page);
    assert_eq!(calls(&rt)[0].1["asksCursor"], "older-asks");
    assert!(calls(&rt)[0].1.get("workCursor").is_none());

    let next = pinned_reply(include_str!(
        "../../fixtures/agent-details-v1/closed-asks-next.json"
    ));
    answer(&mut rt, &page, Ok(next));
    bottom(&mut rt, "asks-scroll-2");
    assert!(rect_of(&rt, "closed-ask_expired").is_some());
    assert_eq!(calls(&rt).len(), 1, "the closed list has reached its end");
}

#[test]
fn a_page_that_lands_after_an_alfonso_switch_stays_with_its_alfonso() {
    let (mut rt, agent, _) = list(Component::Work, work_page("Newest", 1, Some("first")));
    record(&mut rt);
    let page = Page::Work(agent.clone(), None);
    assert_eq!(calls(&rt).len(), 1);
    let other = rt
        .state
        .model
        .agents
        .iter()
        .find(|row| row.id != agent)
        .unwrap()
        .id
        .clone();
    rt.update(|s, _| {
        s.data
            .details
            .apply(other.clone(), Ok(work_page("Other Fonso's work", 1, None)));
        project(s, &other);
        s.show_pane_alone(other, Component::Work);
    });
    answer(
        &mut rt,
        &page,
        Ok(work_page("Late work", 1, Some("another"))),
    );
    assert!(top_of(&rt, "Late work 0").is_none());
    assert!(top_of(&rt, "Other Fonso's work 0").is_some());
    assert_eq!(
        calls(&rt).len(),
        1,
        "no further read for the departed Fonso"
    );
    assert!(
        rt.state
            .data
            .details
            .listed(&agent)
            .iter()
            .any(|work| work.title == "Late work 0")
    );
}

#[test]
fn the_work_list_at_rest_asks_for_no_frame() {
    let (mut rt, _, wakes) = list(Component::Work, work_page("Newest", 1, Some("first")));
    let ready = wakes.load(Ordering::Relaxed);
    assert!(ready > 0, "the waker heard the end becoming ready");
    record(&mut rt);
    assert_eq!(calls(&rt).len(), 1);
    let page = calls(&rt)[0].0.clone();
    answer(&mut rt, &page, Ok(work_page("Last page", 1, None)));
    let settled = wakes.load(Ordering::Relaxed);
    assert_eq!(rt.wake_deadline(), None);
    settle(&mut rt, 12);
    assert_eq!(
        wakes.load(Ordering::Relaxed),
        settled,
        "the drawn end requested no more wakes"
    );
    assert_eq!(rt.wake_deadline(), None);
    assert_eq!(calls(&rt).len(), 1);
}
