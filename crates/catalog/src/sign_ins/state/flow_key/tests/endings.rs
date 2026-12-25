//! How a form ends without an answer: a lost one, a withdrawn target, a
//! connection that went, and the person leaving.

use super::*;

const OUT_OF_TIME: &str = "The vault didn’t answer in time.";
const UNSURE_SAVED: &str = "The vault didn’t answer, so it may not have saved the key.";

/// A form with its key sent and the answer pending.
fn saving() -> Window {
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST);
    window.opened();
    window.save(Some(KEY));
    window
}

/// A form with its values sent and the answer pending.
fn creating() -> Window {
    let mut window = Window::showing("appstoreconnect", "automatic");
    window.open(FIRST);
    window.create("", false, true);
    window
}

#[test]
fn after_a_lost_save_the_open_watch_still_decides() {
    // Done and a failure, before the lost answer and after it.
    for early in [true, false] {
        let mut window = saving();
        if early {
            window.event(&ending("done_without_notes"));
        }
        window.reply(Err(&lost()));
        if !early {
            let form = window.form();
            assert_eq!(form.step(), FlowStep::Saving);
            assert_eq!(form.problem(), Some(OUT_OF_TIME));
            assert_eq!((form.retry_label(), form.leave_label()), (None, "Close"));
            assert_eq!(window.save(Some(KEY)), None);
            window.event(&ending("done_without_notes"));
        }
        assert!(window.state.flow_key().is_none());

        let mut window = saving();
        if early {
            window.event(&ending("store_error"));
        }
        window.reply(Err(&lost()));
        if !early {
            window.event(&ending("store_error"));
        }
        assert_eq!(
            window.form().problem(),
            Some("The vault couldn’t save it. Nothing was changed. Try again.")
        );
        assert_eq!(window.sent(), 2, "nothing is sent again by itself");
        assert!(window.reads.is_empty());
    }
}

#[test]
fn a_watch_that_ends_without_saying_is_a_lost_answer() {
    let end = |window: &mut Window| {
        let watch = window.watches.last().unwrap().clone();
        window.state.session_watch_ended(&watch);
        window.poll();
    };
    // The save's own answer was lost already, or was only acknowledged.
    let mut window = saving();
    window.reply(Err(&lost()));
    end(&mut window);
    window.assert_final(OUT_OF_TIME);
    let mut window = saving();
    window.acknowledged();
    end(&mut window);
    window.assert_final(UNSURE_SAVED);

    // The save is still unanswered: only a refusal can tell now.
    let mut window = saving();
    end(&mut window);
    assert_eq!(window.form().problem(), Some(UNSURE_SAVED));
    window.reply(Ok(&bound_reply("login.start")));
    window.assert_final(HAS_KEY);
    let mut window = saving();
    end(&mut window);
    window.reply(Ok(&action_sample(&["login.complete"])));
    window.assert_final(UNSURE_SAVED);

    // No key was sent yet, so nothing can have been saved.
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST);
    window.opened();
    end(&mut window);
    window.assert_final(words::UNKNOWN_ENDING);

    // An event the app can't read ends nothing while the watch is open.
    let mut window = saving();
    window.event(br#"{"event":"future"}"#);
    window.event(br#"{}"#);
    assert_eq!(window.form().step(), FlowStep::Saving);
    window.event(&ending("done_without_notes"));
    assert!(window.state.flow_key().is_none());
}

#[test]
fn a_lost_or_unreadable_start_is_left_with_close_only() {
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST);
    window.reply(Err(&lost()));
    window.assert_final(OUT_OF_TIME);
    window.open(FIRST + 1);
    window.reply(Ok(b"{}"));
    window.assert_final("The vault can’t be reached right now.");
    // The vault opened another step than a key's.
    window.open(FIRST + 2);
    window.reply(Ok(&action_sample(&["login.start", "loopback"])));
    window.assert_final(CANT_FINISH);
    assert_eq!(window.sent(), 3);
}

#[test]
fn closing_a_sent_save_sends_nothing_and_its_late_events_touch_no_newer_form() {
    let mut window = saving();
    window.reply(Err(&lost()));
    let old = window.watches.last().unwrap().clone();
    assert_eq!(window.close(), None);
    assert!(window.state.flow_key().is_none());
    assert_eq!(window.open(FIRST + 1), Some(start("apikey:openai")));
    for late in ["done_without_notes", "exists", "key_rejected"] {
        window.state.session_reply(&old, Ok(&ending(late)));
        window.state.session_watch_ended(&old);
        assert_eq!(window.form().step(), FlowStep::Starting);
    }
    // The recorded sessions share one id; the start tells them apart.
    window.opened();
    window.state.session_reply(&old, Ok(&ending("exists")));
    assert_eq!(window.form().step(), FlowStep::Key);
    assert_eq!(window.sent(), 3);
}

#[test]
fn a_lost_create_is_tried_again_unchanged_or_dropped() {
    let mut window = creating();
    for body in [Err(&lost()), Ok(b"{}".as_slice())] {
        let first = window.writes.last().unwrap().2.clone();
        window.reply(body);
        let form = window.form();
        assert_eq!(form.step(), FlowStep::Fields);
        assert_eq!(form.retry_label(), Some("Try again"));
        assert_eq!(window.create("", false, true), None, "only Try again sends");
        let refused = window.press_as(Press::Refused, |state, input| {
            state.retry_flow_key(FIRST, input)
        });
        assert_eq!(refused, None);
        window.retry().unwrap();
        assert_eq!(window.writes.last().unwrap().2, first, "the same bytes");
    }
    // The first write's late answer isn't the last one's.
    let (id, kind, _) = window.writes[0].clone();
    window.reply_to(id, kind, Ok(&token_sample("create")));
    assert!(window.form().sending());
    // The answer to the retry is read as the first one's would be.
    window.reply(Ok(&token_sample("exists")));
    assert!(window.form().asks_name() && window.form().holds_typed());
    window.create("work", false, false).unwrap();
    window.reply(Err(&lost()));
    assert_eq!(window.close(), None);
    assert!(window.state.flow_key().is_none());
    window.open(FIRST + 1);
    assert_eq!(window.retry(), None, "Close dropped the request");
    window.create("", false, true).unwrap();
    window.reply(Ok(&bound_reply("key.create")));
    window.assert_final(HAS_KEY);
}

#[test]
fn a_target_that_goes_before_a_save_closes_the_form_and_sends_nothing() {
    // The start is on its way; its late answer opens nothing.
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST);
    window.state.withdraw_flow_key(FIRST + 1);
    assert_eq!(window.form().step(), FlowStep::Starting, "another form's");
    window.state.withdraw_flow_key(FIRST);
    assert!(window.state.flow_key().is_none());
    window.reply(Ok(&action_sample(&["login.start", "key"])));
    assert!(window.state.flow_key().is_none() && window.watches.is_empty());
    assert_eq!(window.sent(), 1);

    // The session is open; the session is refused; a name is asked for.
    let steps: [fn(&mut Window); 3] = [
        |window| window.opened(),
        |window| {
            window.reply(Ok(&action_sample(&[
                "login_refusals",
                "login_session_limit",
            ])))
        },
        |window| window.reply(Ok(&labelled_sample(&["exists", "reply"]))),
    ];
    for step in steps {
        window.open(FIRST).unwrap();
        let sent = window.sent();
        step(&mut window);
        window.state.withdraw_flow_key(FIRST);
        assert!(window.state.flow_key().is_none());
        assert_eq!(window.sent(), sent, "not even a cancel");
    }
    let mut window = Window::showing("appstoreconnect", "automatic");
    window.open(FIRST);
    window.state.withdraw_flow_key(FIRST);
    assert!(window.state.flow_key().is_none());
    assert_eq!(window.sent(), 0);
}

#[test]
fn a_save_on_its_way_outlives_its_target_and_then_offers_close_only() {
    let exists = "This is already in the vault. Nothing was changed.";
    // Success closes the form.
    let mut window = saving();
    window.state.withdraw_flow_key(FIRST);
    window.show(&[]);
    assert_eq!(window.form().step(), FlowStep::Saving);
    window.event(&ending("done_without_notes"));
    assert!(window.state.flow_key().is_none());
    let mut window = creating();
    window.show(&[]);
    window.reply(Ok(&token_sample("create")));
    assert!(window.state.flow_key().is_none());

    for (event, words) in [
        (ending("exists"), exists),
        (bound_event(), HAS_KEY),
        (
            ending("key_rejected"),
            "OpenAI (API Key) refused this key, so nothing was saved. Check the key and try again.",
        ),
    ] {
        let mut window = saving();
        window.show(&[]);
        window.event(&event);
        window.assert_final(words);
        assert!(window.reads.is_empty(), "no name is suggested any more");
    }
    let mut window = creating();
    window.state.withdraw_flow_key(FIRST);
    window.reply(Ok(&token_sample("exists")));
    window.assert_final(exists);
    let mut window = creating();
    window.state.withdraw_flow_key(FIRST);
    window.reply(Ok(b"{}"));
    window.assert_final(UNSURE_SAVED);
    // The answer was lost first, and Try again goes with the target.
    let mut window = creating();
    window.reply(Err(&lost()));
    window.state.withdraw_flow_key(FIRST);
    window.assert_final(OUT_OF_TIME);
}

#[test]
fn a_connection_that_goes_makes_a_sent_save_a_lost_answer() {
    for (mut window, words) in [
        (saving(), "The vault can’t be reached right now."),
        (creating(), UNSURE_SAVED),
    ] {
        let (id, kind, _) = window.writes.last().unwrap().clone();
        let effects = window.state.reconnect();
        window.keep(effects);
        window.poll();
        assert_eq!(window.form().step(), FlowStep::Final(FlowEnding::Other));
        // The old connection's answer can't land on the new one.
        window.reply_to(id, kind, Ok(&token_sample("create")));
        window.assert_final(words);
    }
    // Nothing was saved yet, so nothing is left to say.
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST);
    window.opened();
    window.state.route_lost();
    assert!(window.state.flow_key().is_none());
    assert_eq!(window.sent(), 1);
}

#[test]
fn leaving_before_a_save_cancels_an_open_session() {
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST);
    assert_eq!(window.close(), None, "no session is open yet");
    window.reply(Ok(&action_sample(&["login.start", "key"])));
    assert!(window.state.flow_key().is_none() && window.watches.is_empty());

    window.open(FIRST).unwrap();
    window.opened();
    // Only the form's own number leaves it, and only a press the gate takes.
    window.press(|state, input| state.close_flow_key(FIRST + 1, Close::Escape, input));
    let refused = window.press_as(Press::Refused, |state, input| {
        state.close_flow_key(FIRST, Close::Escape, input)
    });
    assert_eq!(refused, None);
    assert_eq!(window.form().step(), FlowStep::Key);
    assert_eq!(window.close(), Some(cancel()));
    assert!(window.state.flow_key().is_none());
    window.reply(Ok(&action_sample(&[
        "login_refusals",
        "login_session_unknown",
    ])));
    assert!(window.reads.is_empty());

    // The pane goes whether or not the gate takes its press.
    window.open(FIRST).unwrap();
    window.opened();
    let refused = window.press_as(Press::Refused, |state, input| {
        state.close_flow_key(FIRST, Close::Place, input)
    });
    assert_eq!(refused, None);
    assert!(window.state.flow_key().is_none());
}

#[test]
fn no_line_of_the_log_holds_any_of_the_key() {
    let log = crate::log::capture(|| {
        let mut window = saving();
        window.event(&ending("exists"));
        window.name("key-2").unwrap();
        window.opened();
        window.save(None).unwrap();
        window.reply(Err(&lost()));
        window.event(&ending("key_rejected"));
        let mut window = creating();
        window.reply(Ok(&token_sample("invalid_key_id")));
        window.create("", false, true).unwrap();
        window.reply(Ok(&bound_reply("key.create")));
    });
    assert!(!log.is_empty());
    assert!(!log.iter().any(|line| line.contains("SECRET-MARKER")));
}
