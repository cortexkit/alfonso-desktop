//! What a sample says of a chat step by step, taken in as an app does. The
//! entries themselves are held to recorded ones in `messages/tests/samples.rs`.

use super::*;
use crate::list::shared::{Held, Taken, View};

/// An app that hears everything a sample says.
struct App {
    sample: Sample,
    held: Held,
}

impl App {
    fn of(page: Value) -> Self {
        let sample = Sample::of_page(&page);
        let mut held = Held::new();
        assert_eq!(held.opened(&sample.opening()), Taken::Done);
        Self { sample, held }
    }

    /// Takes the answer to `step` in, and holds the list to what a watch that
    /// opens now would bring.
    fn hears(&mut self, step: impl FnOnce(&mut Sample) -> Answer) -> Answer {
        let answer = step(&mut self.sample);
        let taken = match answer.after {
            Some(_) => self.held.noticed(&answer),
            None => self.held.read(&answer, self.held.openings()),
        };
        assert_eq!(taken, Taken::Done, "the watch isn't asked for again");
        assert_eq!(self.held.wanted().count(), 0, "no words are missing");
        let mut anew = Held::new();
        anew.opened(&self.sample.opening());
        assert_eq!(self.held.runs(View::Full), anew.runs(View::Full));
        assert_eq!(self.held.chat(), anew.chat());
        answer
    }

    fn writes(&mut self, row: Value) -> Answer {
        self.hears(|sample| sample.writes(&row))
    }

    fn stores(&mut self, row: Value) -> Answer {
        self.hears(|sample| sample.stores(&[row]))
    }

    fn entries(&self) -> Vec<&Entry> {
        let runs = self.held.runs(View::Full);
        assert_eq!(runs.len(), 1, "the list has no hole");
        runs[0].entries.clone()
    }

    fn names(&self) -> Vec<&str> {
        self.entries().iter().map(|entry| &*entry.id).collect()
    }

    fn states(&self) -> Vec<State> {
        self.entries().iter().map(|entry| entry.state).collect()
    }

    /// The names of the entries of each turn.
    fn turns(&self) -> Vec<Vec<&str>> {
        let entries = self.entries();
        let turns = entries.chunk_by(|a, b| a.turn == b.turn);
        turns
            .map(|turn| turn.iter().map(|entry| &*entry.id).collect())
            .collect()
    }
}

fn asks(name: &str, at: u64) -> Value {
    json!({"messageId": name, "ordinal": at, "role": "user", "createdAtMs": at * 1_000,
        "parts": [{"type": "text", "text": format!("Question {at}")}]})
}

fn reply(name: &str, parts: Value) -> Value {
    json!({"messageId": name, "role": "assistant", "parts": parts})
}

fn says(words: &str) -> Value {
    json!({"type": "text", "text": words})
}

fn thinks(words: &str) -> Value {
    json!({"type": "reasoning", "text": words})
}

fn runs(name: &str) -> Value {
    json!({"type": "tool", "tool": "bash", "callId": name, "callKey": name,
        "arguments": r#"{"command":"ls"}"#})
}

fn at(mut row: Value, ordinal: u64) -> Value {
    row["ordinal"] = ordinal.into();
    row["createdAtMs"] = (ordinal * 1_000).into();
    row
}

fn ended(mut call: Value) -> Value {
    call["finishedAtMs"] = 9_000.into();
    call["outputBytes"] = 4.into();
    call
}

#[test]
fn a_step_keeps_its_names_and_places_when_it_is_stored() {
    let mut app = App::of(json!({"result": {"messages": [asks("m1", 1)]}}));
    app.writes(reply("m2", json!([thinks("Let me")])));
    let grown = app.writes(reply("m2", json!([thinks("Let me look")])));
    assert!(grown.entries.is_empty(), "only the new words are told");
    assert_eq!(grown.growth[0].text, " look");
    let step = |call| json!([thinks("Let me look"), says("Looking."), call]);
    app.writes(reply("m2", step(runs("c1"))));
    let live = ["m1", "m2#k0", "m2#k1", "m2#cc1"];
    assert_eq!(app.names(), live);
    let settled = State::Settled;
    assert_eq!(app.states(), [settled, settled, settled, State::Running]);
    let call = app.held.entry("m2#cc1").unwrap();
    assert_eq!((call.ordinal, call.at_ms), (None, None));
    assert_eq!(call.content["input"], json!({"command": "ls"}));
    assert!(!call.content.contains_key("arguments"));
    let place = |app: &App| -> Vec<String> {
        let entries = app.entries();
        entries.iter().map(|entry| entry.place.clone()).collect()
    };
    let places = place(&app);

    // The runner gives it a higher number than the one that was next.
    app.stores(at(reply("m2", step(ended(runs("c1")))), 4));
    assert_eq!((app.names(), place(&app)), (live.to_vec(), places));
    assert_eq!(app.states(), [settled; 4]);
    let call = app.held.entry("m2#cc1").unwrap();
    assert_eq!((call.ordinal, call.at_ms), (Some(4), Some(4_000)));

    // The next step stands below all of that.
    app.writes(reply("m5", json!([says("Done")])));
    assert_eq!(app.names().last(), Some(&"m5#k0"));
    assert_eq!(app.states().last(), Some(&State::Writing));
}

#[test]
fn a_step_that_is_stored_under_another_name_keeps_its_first_one() {
    let mut app = App::of(json!({"messages": [asks("m1", 1)]}));
    app.writes(reply("live-1", json!([says("Hello")])));
    let mut stored = reply("m2", json!([says("Hello")]));
    stored["liveID"] = "live-1".into();
    app.stores(stored);
    assert_eq!(app.names(), ["m1", "live-1#k0"]);
    let entry = app.held.entry("live-1#k0").unwrap();
    assert_eq!(entry.message.as_deref(), Some("m2"));
    assert_eq!(entry.ordinal, Some(2));
    assert!(!entry.content.contains_key("liveID"));
}

#[test]
fn an_attempt_that_begins_anew_takes_back_what_is_no_longer_there() {
    let mut app = App::of(json!({"messages": [asks("m1", 1)]}));
    app.writes(reply("m2", json!([thinks("Hm"), says("One")])));
    app.writes(reply("m2", json!([thinks("Hm")])));
    assert_eq!(app.names(), ["m1", "m2#k0"]);
    assert!(app.held.is_withdrawn("m2#k1"));
    assert_eq!(app.states()[1], State::Writing);

    // Once a later step is written, nothing more comes in this one.
    app.writes(reply("m3", json!([says("Two")])));
    let states = [State::Settled, State::Settled, State::Writing];
    assert_eq!(app.states(), states);
}

#[test]
fn how_the_chat_stands_is_what_the_page_says_until_told_otherwise() {
    let mut app = App::of(json!({"messages": [asks("m1", 1)],
        "activity": "busy", "activityAtMs": 5, "version": "v",
        "running": {"callKey": "c", "tool": "bash", "pin": "tp1:x"},
        "lastRun": {"runId": "r", "state": "active"}}));
    let chat = |app: &App| Value::Object(app.held.chat().unwrap().content.clone());
    let active = json!({"runId": "r", "state": "active"});
    let running = json!({"callKey": "c", "tool": "bash", "schemaPin": "tp1:x"});
    let busy = json!({"state": "busy", "atMs": 5});
    let all = json!({"activity": busy, "lastRun": active, "running": running});
    assert_eq!(chat(&app), all);
    let idle = json!({"activity": {"state": "idle"}, "running": null});
    app.hears(|sample| sample.stands(idle));
    let left = json!({"activity": {"state": "idle"}, "lastRun": active});
    assert_eq!(chat(&app), left);
}

#[test]
fn a_page_above_is_read_onto_what_is_held() {
    let mut app = App::of(json!({"nextBeforeOrdinal": 5, "messages": [
        at(reply("m5", json!([says("So")])), 5), asks("m6", 6)]}));
    let from = |app: &App| app.held.runs(View::Full)[0].stretch.from.clone();
    assert_eq!(from(&app).as_deref(), Some("0000000005"));
    app.writes(reply("m7", json!([says("Now")])));

    let above = json!({"result": {"nextBeforeOrdinal": 3, "messages": [
        at(reply("m3", json!([says("Before")])), 3), asks("m4", 4)]}});
    app.hears(|sample| sample.reads_above(&above));
    assert_eq!(from(&app).as_deref(), Some("0000000003"));
    // The question above and the reply that was held are one turn.
    let turns = [vec!["m3#k0"], vec!["m4", "m5#k0"], vec!["m6", "m7#k0"]];
    assert_eq!(app.turns(), turns);

    // Rows without a number are counted back from what is held.
    let first = json!({"messages": [{"messageId": "m2", "role": "user",
        "parts": [says("First")]}]});
    app.hears(|sample| sample.reads_above(&first));
    assert_eq!(from(&app), None, "the chat begins there");
    assert_eq!(app.names()[0], "m2");
    app.stores(asks("m8", 8));
}

#[test]
fn rows_without_a_number_get_the_next_one() {
    let row = |name: &str| json!({"messageId": name, "role": "user", "parts": [says(name)]});
    let numbers = |page: Value| -> Vec<(String, Option<u64>)> {
        let app = App::of(page);
        let entries = app.entries();
        let numbers = entries
            .iter()
            .map(|entry| (entry.id.clone(), entry.ordinal));
        numbers.collect()
    };
    let own = |name: &str, at: u64| (name.to_owned(), Some(at));
    let none = json!({"messages": [row("a"), row("b")]});
    assert_eq!(numbers(none), [own("a", 1), own("b", 2)]);
    // Only one has room above the second message of the history. The other is
    // from before the chat moved to its runner.
    let some = json!({"messages": [row("a"), row("b"), asks("c", 2), row("d")]});
    assert_eq!(numbers(some), [own("b", 1), own("c", 2), own("d", 3)]);
}

/// A host can store several messages of the person's in one, each a part of it.
#[test]
fn messages_that_a_host_stored_in_one_are_entries_of_their_own() {
    let mut row = asks("m1", 1);
    row["parts"] = json!([says("One"), says("Two")]);
    row["parts"][0]["partKey"] = "0".into();
    row["parts"][1]["partKey"] = "1".into();
    row["hostFrames"] = json!([{"code": "x", "partKey": "0", "clientMessageId": "c-1"},
        {"code": "x", "partKey": "1"}]);
    let app = App::of(json!({"messages": [row]}));
    assert_eq!(app.names(), ["c-1", "m1#k1"]);
    let texts = app.entries().into_iter().map(|entry| entry.text().unwrap());
    assert_eq!(texts.collect::<Vec<_>>(), ["One", "Two"]);
}
