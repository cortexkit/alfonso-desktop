//! The card of an installed program that changed and waits to be accepted: the
//! one press, and what the page says of each answer. Service Connections'
//! recording (`fixtures/connections-local-mcp-v1.6/
//! accept-change.json`) is played from the press to the tools; the other rows
//! are invented in its form.

use alfonso_core::panes::catalog::add_server::stdio::side::change as words;

use super::*;

const ACCEPT: &str = "connections.accept_mcp_change";
const OVERVIEW: &str = "connections.overview";
const RULES: &str = "policies.list";
const RECORDING: &str =
    include_str!("../../../../../../fixtures/connections-local-mcp-v1.6/accept-change.json");
const FIRST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SECOND: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// The row of a program that runs `command` now, with the digest `digest`.
fn changed(command: &str, digest: &str) -> Value {
    json!({
        "state": "degraded",
        "start_error": "server_changed",
        "command": command,
        "args": ["notes.py"],
        "server_digest": digest,
        "change": {
            "reviewed": { "command": "python3", "args": ["notes.py"], "env_names": [] },
            "differs": ["command"],
        },
    })
}

/// The page with the card, its tools unread.
fn waiting() -> Runtime<App> {
    let mut rt = picked(&changed("/usr/bin/python3", FIRST));
    answer_list(&mut rt, RECORDED);
    answer_show(&mut rt, Some(settings(GENERATION, &online(), &json!({}))));
    answer(&mut rt, TOOLS, lost());
    rt
}

/// The same with Accept the change… pressed.
fn accepting(by: By) -> Runtime<App> {
    let mut rt = waiting();
    let accept = accept_key(pane(&rt));
    by.press(&mut rt, &accept);
    settle(&mut rt);
    let requests = sent(ACCEPT);
    assert_eq!(requests.len(), 1, "{by:?}");
    assert_eq!(
        requests[0]["params"],
        json!({ "connection_id": ID, "server_digest": FIRST })
    );
    assert!(!on(&rt, &accept), "one press at a time");
    rt
}

#[test]
fn the_card_stands_in_place_of_the_old_sentence_and_of_every_retry() {
    let rt = waiting();
    for words in [
        words::WAITS,
        words::TITLE,
        words::LINE,
        words::ACCEPTED,
        "python3 notes.py",
        words::NOW,
        "/usr/bin/python3 notes.py",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    for never in [rules::TOOLS_WAIT, rules::RETRY, "Try again", "Running"] {
        assert!(!shows(&rt, never), "{never}");
    }
    assert!(on(&rt, &accept_key(pane(&rt))) && on(&rt, &change_key(pane(&rt))));
    assert!(
        on(&rt, &remove_key(pane(&rt))),
        "it can be removed all the same"
    );
    nothing_written(&rt);
}

#[test]
fn one_press_accepts_and_the_page_waits_for_the_overview() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = accepting(by);
        let reads = count(OVERVIEW);
        answer(
            &mut rt,
            ACCEPT,
            body(json!({ "result": { "outcome": "accepted" } })),
        );
        assert!(shows(&rt, words::READING_TOOLS) && !shows(&rt, words::TITLE));
        assert_eq!(count(OVERVIEW), reads + 1);
        answer(&mut rt, OVERVIEW, overview_with(&json!({})));
        assert!(!shows(&rt, words::WAITS));
        assert!(shows(&rt, words::READING_TOOLS), "until its tools are read");
        answer(&mut rt, TOOLS, tools_of("tools_before"));
        assert!(!shows(&rt, words::READING_TOOLS) && shows(&rt, "Read note"));
        assert_eq!(count(ACCEPT), 1, "{by:?}");
    }
}

/// Both recorded corrections, each step as the window reads it.
#[test]
fn the_recorded_corrections_play_from_the_press_to_the_tools() {
    let recorded: Value = serde_json::from_str(RECORDING).unwrap();
    for case in [
        "corrected_after_tools_were_listed",
        "corrected_before_the_first_list",
    ] {
        let case = &recorded[case];
        let mut rt = picked(&case["before"]["row"]);
        let id = case["before"]["row"]["connection_id"].as_str().unwrap();
        rt.update(|s, _| {
            s.windows.first_mut().panes.catalog.pick = Some(Pick::LocalServer(id.into()));
            s.wake_for_poll();
        });
        settle(&mut rt);
        answer(&mut rt, TOOLS, body(case["before"]["tools"].clone()));
        assert!(shows(&rt, words::TITLE) && shows(&rt, words::WAITS));
        assert!(
            !shows(&rt, "Tools on this computer"),
            "they are all held for the change"
        );
        let accept = accept_key(pane(&rt));
        press(&mut rt, &accept);
        settle(&mut rt);
        assert_eq!(sent(ACCEPT), std::slice::from_ref(&case["request"]));
        answer(
            &mut rt,
            ACCEPT,
            body(json!({ "result": case["reply"]["body"] })),
        );
        assert!(shows(&rt, words::READING_TOOLS) && !shows(&rt, words::TITLE));
        for (at, reading) in [("while_reading", true), ("after", false)] {
            if at == "after" {
                // The watch names the digest that the read tools moved.
                rt.update(|s, _| {
                    crate::source::connections::read_overview_again(s);
                    s.wake_for_poll();
                });
                settle(&mut rt);
            }
            answer(&mut rt, OVERVIEW, overview_with(&case[at]["row"]));
            answer(&mut rt, TOOLS, body(case[at]["tools"].clone()));
            assert_eq!(shows(&rt, words::READING_TOOLS), reading, "{at}");
        }
        assert!(shows(&rt, "Read note") && shows(&rt, "Write note"));
        assert!(!shows(&rt, words::WAITS));
        assert_eq!(count(ACCEPT), 1);
    }
}

/// A row without a `change`, as every released Service Connections sends it,
/// keeps today's page. While the changed program's list can't be read, no tool
/// has anything to review, so the page doesn't lead to a review either.
#[test]
fn without_a_change_the_tools_of_a_failed_list_have_no_review() {
    let recorded: Value = serde_json::from_str(RECORDING).unwrap();
    let before = &recorded["corrected_after_tools_were_listed"]["before"];
    let mut rt = picked(&json!({ "state": "degraded", "start_error": "server_changed" }));
    answer_list(&mut rt, RECORDED);
    answer(&mut rt, TOOLS, body(before["tools"].clone()));
    assert!(shows(&rt, rules::TOOLS_UNREAD) && !shows(&rt, rules::TOOLS_WAIT));
    assert!(!shows(&rt, words::TITLE) && !shows(&rt, "Try again"));
    assert!(shows(&rt, "Read note") && shows(&rt, "Not read yet"));
    assert!(rect_of(&rt, &tools_key(pane(&rt))).is_none());
}

#[test]
fn an_entry_that_was_accepted_already_says_that_nothing_changed() {
    let recorded: Value = serde_json::from_str(RECORDING).unwrap();
    let mut rt = accepting(By::Pointer);
    answer(
        &mut rt,
        ACCEPT,
        body(recorded["unchanged"]["reply"]["body"].clone()),
    );
    assert!(shows(&rt, words::UNCHANGED) && !shows(&rt, words::TITLE));
    answer(&mut rt, OVERVIEW, overview_with(&json!({})));
    assert!(shows(&rt, words::UNCHANGED) && !shows(&rt, words::READING_TOOLS));
}

/// The line about the rules comes under the buttons, so none of them moves.
#[test]
fn a_rule_that_accepting_ends_is_said_before_the_press() {
    let mut rt = waiting();
    let asked = sent(RULES);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["params"], json!({ "connection_id": ID }));
    assert!(!shows(&rt, words::RULES_END));
    let accept = accept_key(pane(&rt));
    assert!(on(&rt, &accept), "it waits for no rule");
    let before = rect_of(&rt, &accept).unwrap();
    answer(
        &mut rt,
        RULES,
        body(json!({ "result": { "policies": [], "rules": [{
            "id": "1", "action": "read_note", "effect": "allow",
            "holder": { "kind": "any_local" },
        }] } })),
    );
    assert!(shows(&rt, words::RULES_END));
    assert_eq!(rect_of(&rt, &accept).unwrap(), before);
}

#[test]
fn a_declined_change_leaves_the_card_and_one_that_changed_again_is_shown_anew() {
    let mut rt = accepting(By::Pointer);
    answer(&mut rt, ACCEPT, body(json!({ "outcome": "declined" })));
    assert!(shows(&rt, words::TITLE));
    assert!(element(&rt, "catalog-program-accept-said").is_none());
    assert!(on(&rt, &accept_key(pane(&rt))));

    let mut rt = accepting(By::Pointer);
    answer(&mut rt, ACCEPT, refusal("server_changed", None));
    answer(
        &mut rt,
        OVERVIEW,
        overview_with(&changed("/opt/python3", SECOND)),
    );
    assert!(shows(&rt, words::CHANGED_AGAIN) && shows(&rt, "/opt/python3 notes.py"));
    assert_eq!(count(ACCEPT), 1);
    let accept = accept_key(pane(&rt));
    press(&mut rt, &accept);
    settle(&mut rt);
    assert_eq!(sent(ACCEPT)[1]["params"]["server_digest"], SECOND);
}

#[test]
fn a_lost_acceptance_is_read_back_and_never_sent_again() {
    for (read, said) in [
        (
            overview_with(&changed("/usr/bin/python3", FIRST)),
            words::NOT_ACCEPTED,
        ),
        (lost(), words::CANT_TELL),
    ] {
        let mut rt = accepting(By::Pointer);
        answer(&mut rt, ACCEPT, lost());
        assert!(shows(&rt, words::ASKING));
        answer(&mut rt, OVERVIEW, read);
        assert!(shows(&rt, said), "{said}");
        assert_eq!(count(ACCEPT), 1);
    }
}

#[test]
fn a_look_only_window_accepts_nothing() {
    let mut rt = waiting();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let accept = accept_key(pane(&rt));
    press(&mut rt, &accept);
    settle(&mut rt);
    assert_eq!(count(ACCEPT), 0);
    nothing_written(&rt);
}
