//! The vault's recording of one key for one connection reference, replayed
//! step by step: every request is one the form sends, and every answer is
//! the one recorded for it.

use super::*;

/// The recorded steps, taken in order.
struct Recording(std::vec::IntoIter<Value>);

impl Recording {
    /// The next step, whose request must be exactly `sent`.
    fn next(&mut self, sent: &Value) -> Value {
        let step = self.0.next().expect("another recorded step");
        assert_eq!(
            *sent,
            json!({"method": step["method"], "params": step["params"]})
        );
        step
    }
}

fn answer(step: &Value) -> Vec<u8> {
    assert_eq!(step["reply"]["frame"], "Response");
    serde_json::to_vec(&step["reply"]["body"]).unwrap()
}

/// Opens the form and answers that the entry's own name is taken, so that it
/// asks for a name; the press under `name` sends its start.
fn start_named(window: &mut Window, opening: u64, name: &str) -> Value {
    window.open(opening).unwrap();
    window.reply(Ok(&labelled_sample(&["exists", "reply"])));
    window.name(name).unwrap()
}

/// The request that follows the session the vault opened last.
fn watching(window: &Window) -> Value {
    serde_json::from_slice(&window.watches.last().unwrap().request().2).unwrap()
}

/// Plays a recorded watch: its events, then the end of the stream.
fn play(window: &mut Window, step: &Value) {
    for reply in step["replies"].as_array().unwrap() {
        if reply["frame"] == "StreamEnd" {
            let watch = window.watches.last().unwrap().clone();
            window.state.session_watch_ended(&watch);
        } else {
            window.event(&serde_json::to_vec(&reply["body"]).unwrap());
        }
    }
}

/// The recorded step's values, as the form's fields hold them.
fn recorded_values(step: &Value) -> Vec<(String, KeyText)> {
    step["params"]["fields"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, value)| {
            (
                name.clone(),
                KeyText::new(value.as_str().unwrap().to_owned()),
            )
        })
        .collect()
}

fn create_recorded(window: &mut Window, opening: u64, step: &Value) -> Value {
    let label = step["params"]["label"].as_str().unwrap().to_owned();
    window.open(opening);
    window
        .press(|state, input| {
            state.create_flow_key(
                opening,
                &label,
                false,
                || Some(recorded_values(step)),
                input,
            )
        })
        .unwrap()
}

#[test]
fn every_recorded_step_of_one_key_for_a_connection_replays() {
    let steps = bound_steps();
    assert_eq!(steps.len(), 11);
    let creates = steps[8..].to_vec();
    let mut recording = Recording(steps.into_iter());

    // Two apps open a session each before either saves.
    let mut second = Window::showing("openai", "automatic");
    let mut first = Window::showing("openai", "automatic");
    let step = recording.next(&start_named(&mut second, FIRST, "extra"));
    second.reply(Ok(&answer(&step)));
    let step = recording.next(&start_named(&mut first, FIRST, "work"));
    first.reply(Ok(&answer(&step)));

    // The first save is done, and closes its form.
    let watch = recording.next(&watching(&first));
    let step = recording.next(&first.save(Some("<api-key>")).unwrap());
    first.reply(Ok(&answer(&step)));
    play(&mut first, &watch);
    assert!(first.state.flow_key().is_none());

    // The second save is acknowledged too; only the watch says it lost.
    let watch = recording.next(&watching(&second));
    let step = recording.next(&second.save(Some("<api-key>")).unwrap());
    second.reply(Ok(&answer(&step)));
    assert!(second.form().sending());
    play(&mut second, &watch);
    second.assert_final(HAS_KEY);

    // From then on no key step opens, under another name or the saved one.
    for (opening, name) in [(FIRST + 1, "extra"), (FIRST + 2, "work")] {
        let step = recording.next(&start_named(&mut second, opening, name));
        second.reply(Ok(&answer(&step)));
        second.assert_final(HAS_KEY);
    }

    // A key of several values: one saves, then neither label does.
    let mut window = Window::showing("appstoreconnect", "automatic");
    let step = recording.next(&create_recorded(&mut window, FIRST, &creates[0]));
    window.reply(Ok(&answer(&step)));
    assert!(window.state.flow_key().is_none());
    for (opening, create) in [(FIRST + 1, &creates[1]), (FIRST + 2, &creates[2])] {
        let step = recording.next(&create_recorded(&mut window, opening, create));
        window.reply(Ok(&answer(&step)));
        window.assert_final(HAS_KEY);
    }
    assert!(recording.0.next().is_none());
}

/// The vault saved the key but its answer was lost. The recording shows the
/// same request again refused, not taken for the first one. So Try again
/// ends the form on words that allow for the key being the person's own,
/// where a first try refused the same way says that nothing was saved.
#[test]
fn a_lost_create_tried_again_may_be_the_key_the_connection_has() {
    let steps = bound_steps();
    let (saved, again) = (&steps[8], &steps[10]);
    assert_eq!(saved["params"], again["params"]);
    let showing = || Window::showing("appstoreconnect", "automatic");

    // Lost once, or once more on the second try.
    for losses in [1, 2] {
        let mut window = showing();
        let sent = create_recorded(&mut window, FIRST, saved);
        for _ in 0..losses {
            window.reply(Err(&lost()));
            assert_eq!(window.retry(), Some(sent.clone()));
        }
        window.reply(Ok(&answer(again)));
        window.assert_final(MAYBE_SAVED);
    }
    // The automation stopped waiting, as it does once it has its key.
    let mut window = showing();
    create_recorded(&mut window, FIRST, saved);
    window.reply(Err(&lost()));
    window.retry().unwrap();
    window.state.withdraw_flow_key(FIRST);
    window.reply(Ok(&answer(again)));
    window.assert_final(MAYBE_SAVED);

    // A form opened afterwards never lost an answer of its own.
    create_recorded(&mut window, FIRST + 1, again);
    window.reply(Ok(&answer(again)));
    window.assert_final(HAS_KEY);

    // A taken name says the connection had no key then: the one it has now
    // came from elsewhere.
    create_recorded(&mut window, FIRST + 2, saved);
    window.reply(Err(&lost()));
    window.retry().unwrap();
    window.reply(Ok(&token_sample("exists")));
    window.create("extra", false, false).unwrap();
    window.reply(Ok(&answer(&steps[9])));
    window.assert_final(HAS_KEY);
}

/// A request that provably never left saved nothing, so a refusal of the
/// next try is about someone else's key. A request lost before it still may
/// have saved this one.
#[test]
fn a_create_that_never_left_saved_no_key() {
    let steps = bound_steps();
    let (saved, again) = (&steps[8], &steps[10]);
    for (earlier_lost, words) in [(false, HAS_KEY), (true, MAYBE_SAVED)] {
        let mut window = Window::showing("appstoreconnect", "automatic");
        create_recorded(&mut window, FIRST, saved);
        if earlier_lost {
            window.reply(Err(&lost()));
            window.retry().unwrap();
        }
        window.reply(Err(&crate::wire::no_link()));
        window.retry().unwrap();
        window.reply(Ok(&answer(again)));
        window.assert_final(words);
    }
}
