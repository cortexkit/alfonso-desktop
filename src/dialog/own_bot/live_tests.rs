use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use rune::Runtime;
use serde_json::json;

use super::*;
use crate::dialog::details;
use crate::screen_tests::{click, rect_of, settle, top_of};

const BOT: &str = "mira-alfonso";
const SIZE: (f32, f32) = (1440., 1100.);

fn settled_click(rt: &mut Runtime<App>, key: &str) {
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    click(rt, rect_of(rt, key).unwrap_or_else(|| panic!("no {key}")));
    settle(rt, 3);
}

fn at(rt: &Runtime<App>) -> Option<rules::Step> {
    bot(&rt.state, rt.state.windows.first_id())?
        .run
        .as_ref()
        .map(|one| one.at)
}

fn window() -> (Runtime<App>, String) {
    let mut rt = crate::screen_tests::buttons::scene("own-bot-question", SIZE);
    let mut agent = String::new();
    rt.update(|s, _| {
        agent = opened(s, s.windows.first_id()).unwrap().original.id.clone();
        s.model.source = Source::Live;
        s.set_run(crate::instance::Run::classify(
            false, false, false, true, false,
        ));
        source::record(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    (rt, agent)
}

#[test]
fn own_bot_two_windows_share_the_run_even_after_the_first_sheet_closes() {
    let (mut rt, id) = window();
    rt.update(|s, _| s.open_test_window("second"));
    rt.set_window_key(Some("second"));
    rt.update(|s, tx| {
        super::super::details::open(s, &id, tx);
        super::super::details::window::open_bot(s, tx);
    });
    rt.set_window_key(None);
    settled_click(&mut rt, CONTINUE);
    assert_eq!(source::starts(&rt.state).len(), 1);
    assert_eq!(at(&rt), Some(rules::Step::Create));
    assert_eq!(opened(&rt.state, Some("second")).unwrap().original.id, id);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt, 3);
    assert!(opened(&rt.state, rt.state.windows.first_id()).is_none());
    assert!(source::running(&rt.state, &id));
    rt.set_window_key(Some("second"));
    rt.update(|s, tx| {
        let before = source::starts(s).len();
        go_on(s, None, tx);
        assert_eq!(source::starts(s).len(), before);
    });
    rt.set_window_key(None);
    assert_eq!(source::starts(&rt.state).len(), 1);
}

#[test]
fn own_bot_secret_page_is_redacted_and_never_part_of_the_sheet() {
    let (mut rt, id) = window();
    settled_click(&mut rt, CONTINUE);
    let secret = format!("http://{}:{}/start", "127.0.0.1", 49152);
    rt.update(|s, _| {
        source::output(
            s,
            &id,
            &json!({"event":"open", "step":"create", "sensitive":true, "url":secret}),
        )
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, &secret).is_none());
    // The test opener records the actual argument in memory, not in the log.
    let requests = rt.take_url_requests();
    assert!(requests.len() == 1 && requests[0] == secret);
    settled_click(&mut rt, button_key(RunButton::OpenPageAgain));
    assert!(rt.take_url_requests() == requests, "opens the same page");
    assert_eq!(source::starts(&rt.state).len(), 1);
}

#[test]
fn own_bot_missing_continuation_does_not_start_creation() {
    let (mut rt, id) = window();
    rt.update(|s, _| {
        let bot = s.data.own_bots.bots.get_mut(&id).unwrap();
        let mut run = Run::at(rules::Step::Repositories);
        let mut end = rules::End::new("install_not_finished");
        end.slug = Some(BOT.into());
        run.end = Some(end);
        bot.run = Some(run);
    });
    settle(&mut rt, 3);
    settled_click(&mut rt, button_key(RunButton::Continue));
    assert_eq!(
        source::starts(&rt.state)[0].1,
        [
            "auth",
            "github-app",
            "create",
            "--agent",
            &id,
            "--continue",
            BOT,
            "--json"
        ]
    );
    rt.update(|s, _| {
        source::finish(
            s,
            &id,
            &json!({"event":"refused", "code":"not_found", "message":"missing"}),
        );
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "The Credential Vault doesn’t have this bot any more. Look on GitHub’s page of your apps first.").is_some());
    assert_eq!(source::starts(&rt.state).len(), 1);
    assert!(rt.take_url_requests().is_empty());
}

#[test]
fn own_bot_screen_reader_must_confirm_the_exact_owner() {
    let (mut rt, id) = window();
    crate::source::screen_reader::played::person_agrees(&mut rt);
    assert!(rt.accessibility_action(CONTINUE, rune::accesskit::Action::Click, None));
    settle(&mut rt, 3);
    assert!(source::starts(&rt.state).is_empty());
    let attempts = crate::gate::take_attempted();
    let first = attempts
        .last()
        .expect("the assistive press reached the gate");
    assert_eq!(
        (first.kind, first.target.as_str()),
        ("own_bot.create", id.as_str())
    );
    assert_eq!(
        first.choice.lines().next(),
        Some("your own account, ada-example")
    );
    assert!(rt.accessibility_action(CONTINUE, rune::accesskit::Action::Click, None));
    settle(&mut rt, 3);
    assert_eq!(source::starts(&rt.state).len(), 1);
    assert_eq!(crate::gate::take_authorized(), std::slice::from_ref(first));
}

#[test]
fn own_bot_reads_at_details_open_and_only_at_later_steps() {
    let (mut rt, id) = window();
    rt.update(|s, tx| super::super::details::open(s, &id, tx));
    settle(&mut rt, 3);
    assert_eq!(source::test_reads(&rt.state), [id.as_str()]);
    rt.update(|s, _| source::reply(s, &id, json!({"result":{"state":"none"}})));
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.data.own_bots.bots[&id].standing,
        Some(rules::Standing::NoBot { key: false })
    );
    rt.update(super::super::details::window::open_bot);
    settle(&mut rt, 3);
    settled_click(&mut rt, CONTINUE);
    rt.frame(4.);
    assert_eq!(
        source::test_reads(&rt.state).len(),
        1,
        "step 1 does not read"
    );
    rt.update(|s, _| {
        source::output(
            s,
            &id,
            &json!({"event":"created", "name": "Mira", "slug":BOT}),
        )
    });
    settle(&mut rt, 3);
    rt.frame(4.);
    assert_eq!(source::test_reads(&rt.state).len(), 2);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt, 3);
    rt.frame(4.);
    assert_eq!(
        source::test_reads(&rt.state).len(),
        2,
        "closing stops the reads, not the run"
    );
    assert!(source::running(&rt.state, &id));
}

#[test]
fn own_bot_sample_and_look_only_windows_do_not_start_setup() {
    for sample in [true, false] {
        let (mut rt, _) = window();
        rt.update(|s, _| {
            s.model.source = if sample { Source::Sample } else { Source::Live };
            s.set_run(crate::instance::Run::classify(
                sample, true, true, true, false,
            ));
        });
        settled_click(&mut rt, CONTINUE);
        assert!(source::starts(&rt.state).is_empty());
        assert!(rt.take_url_requests().is_empty());
    }
}

#[test]
fn own_bot_for_a_fonso_that_moved_off_this_computer_starts_nothing_here() {
    let (mut rt, id) = window();
    rt.update(|s, _| {
        let place = serde_json::from_value(json!({
            "agent_id": id, "status":"held_elsewhere", "holder_name":"studio",
            "holder_box": "studio-daemon", "stale":false
        }))
        .unwrap();
        s.data.apply_places(
            vec![(id.clone(), "example-place".into())],
            Some(vec![place]),
        );
    });
    settle(&mut rt, 3);
    settled_click(&mut rt, CONTINUE);
    assert!(source::starts(&rt.state).is_empty());
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Set up its bot in Alfonso on studio.").is_some());
    assert!(rect_of(&rt, details::own_bot::BUTTON).is_none());
    assert!(source::test_reads(&rt.state).is_empty());
}

#[test]
fn own_bot_row_can_retry_notices_without_creating_a_bot_or_opening_a_page() {
    let (mut rt, id) = window();
    rt.update(|s, tx| {
        super::super::details::back(s, tx);
        let bot = s.data.own_bots.bots.get_mut(&id).unwrap();
        bot.connection = Some(alfonso_core::wire::connections::bot::Bot {
            slug: Some(BOT.into()),
            state: alfonso_core::wire::connections::bot::State::Ready {
                repositories: vec!["acme/example".into()],
                waiting: None,
            },
            refused: Vec::new(),
        });
        bot.standing = Some(rules::Standing::Unheard { login: BOT.into() });
        bot.notices = Some(false);
        bot.notice_issue = Some(rules::NoticeIssue::Refused("relay_unavailable".into()));
    });
    settle(&mut rt, 3);
    settled_click(&mut rt, details::own_bot::BUTTON);
    assert_eq!(
        source::starts(&rt.state)[0].1,
        ["auth", "github-app", "relay-retry", "--slug", BOT, "--json"]
    );
    assert_eq!(
        crate::gate::take_authorized()[0].kind,
        "own_bot.relay_retry"
    );
    rt.update(|s, _| source::finish(s, &id, &json!({"event": "done", "slug":BOT})));
    settle(&mut rt, 3);
    assert!(matches!(
        rt.state.data.own_bots.bots[&id].standing,
        Some(rules::Standing::Ready { .. })
    ));
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(source::starts(&rt.state).len(), 1);
}
