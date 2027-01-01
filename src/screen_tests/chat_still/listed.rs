//! Chats played from what Chat Views itself said of them, notice by notice
//! (`fixtures/chat-list-played-draft-6`), through a real window: the rows keep
//! their order while the chat goes on, and whoever leaves it after any of the
//! notices and comes back finds it as it was.

use alfonso_chat::list::screens::Reading;
use alfonso_chat::list::shared::{Answer, State, View};
use alfonso_core::views::{Component, Node};
use alfonso_core::wire::transcript::Key;

use super::*;
use crate::chat::served;
use crate::state::FIRST;

const PLAYED: [&str; 9] = [
    "anthropic",
    "antigravity",
    "claude-code",
    "gemini",
    "openai-chat",
    "openai-responses-no-summary",
    "openai-responses",
    "opencode2",
    "pi",
];
/// Messages that stand above the recorded ones, so that there is something to
/// scroll back to and something to push.
const EARLIER: usize = 30;
/// The farthest a row goes in one frame where six rows come together. Each grows
/// by itself, and what stands above them goes by the sum.
const TOGETHER: f32 = 32.;

pub(in crate::screen_tests) struct Played {
    pub(in crate::screen_tests) rt: Runtime<App>,
    pub(in crate::screen_tests) chat: Key,
    pub(in crate::screen_tests) agent: String,
    level: Level,
}

/// A chat in a window that can be played: a Fonso's here, and a quick session's
/// in the tests of those.
pub(in crate::screen_tests) trait Plays {
    fn rt(&mut self) -> &mut Runtime<App>;
    fn drawn(&self) -> &Runtime<App>;
    /// The name the chat's list has.
    fn chat(&self) -> &Key;
    /// The keys of all rows that its pane has.
    fn keys(&self) -> Vec<String>;
    /// Its watch tells of this. The next frame draws it.
    fn hears(&mut self, notice: &Answer);
    /// The window shows something else in the chat's place.
    fn leaves(&mut self);
    /// The window shows the chat again. The next frame draws it.
    fn returns(&mut self);

    /// The rows and words in sight, each with where it stands. What the chat's
    /// end says is no part of it: the Working line turns and counts.
    fn in_sight(&self) -> Vec<Seen> {
        let list = list_of(self.drawn()).expect("the chat is drawn");
        let [_, top, _, height] = list.rect;
        let inside = format!("{}/", list.path);
        let elements = self.drawn().elements().into_iter();
        let seen = elements.filter_map(|element| {
            let row = element.path.strip_prefix(&inside)?;
            let words = element.text.is_some() || !row.contains('/');
            let words = words && !FOOT.contains(&row.split('/').next()?);
            let [_, y, _, h] = element.rect;
            let seen = words && !element.exiting && y + h > top && y < top + height;
            let place = element.rect.map(|at| at.round() as i32);
            seen.then(|| (row.to_owned(), element.text.unwrap_or_default(), place))
        });
        seen.collect()
    }

    /// Scrolls the chat up, away from its end.
    fn scrolls_up(&mut self) {
        let list = list_of(self.drawn()).expect("the chat is drawn");
        let viewport = list.viewport.clone();
        self.rt()
            .update(move |_, tx| tx.scroll_by(viewport, 0., -260.));
        settle(self.rt(), 6);
        assert_eq!(self.drawn().scroll_at_bottom(&list.viewport), Some(false));
    }

    /// Whether a part of the chat is still being written.
    fn writes(&self) -> bool {
        let data = &self.drawn().state.data;
        let list = data.held_chat_list(self.chat()).unwrap();
        let runs = list.held().runs(View::Full);
        let mut entries = runs.iter().flat_map(|run| run.entries.iter());
        entries.any(|entry| entry.state == State::Writing)
    }

    /// Runs until all the words are out and every row has come to rest.
    fn rests(&mut self) {
        let mut before = self.in_sight();
        let mut same = 0;
        for _ in 0..1_200 {
            tick(self.rt());
            let now = self.in_sight();
            same = if now == before { same + 1 } else { 0 };
            if same > 20 {
                return;
            }
            before = now;
        }
        panic!("the chat never comes to rest");
    }
}

impl Plays for Played {
    fn rt(&mut self) -> &mut Runtime<App> {
        &mut self.rt
    }

    fn drawn(&self) -> &Runtime<App> {
        &self.rt
    }

    fn chat(&self) -> &Key {
        &self.chat
    }

    fn keys(&self) -> Vec<String> {
        let reader = self.rt.state.chat_reader(FIRST, 2, &self.agent);
        reader.expect("the pane shows the chat").row_keys()
    }

    fn hears(&mut self, notice: &Answer) {
        let chat = self.chat.clone();
        self.rt.update(|s, _| s.data.hear_chat_list(&chat, notice));
    }

    fn leaves(&mut self) {
        self.shows(Component::Board);
    }

    fn returns(&mut self) {
        self.shows(Component::Chat);
    }
}

/// What the chat itself says of the Fonso, in its own entry.
fn says(entry: &mut Value, activity: &str, run: &str) {
    if !entry["content"].is_object() {
        entry["content"] = json!({});
    }
    entry["content"]["activity"] = json!({"state": activity});
    entry["content"]["lastRun"] = json!({"runId": "r1", "state": run});
}

/// What `name` says at first, with the [`EARLIER`] messages, and its notices.
/// The recordings leave out that the Fonso works, which Chat Views says from a
/// turn's first word to its last. What a level shows of the work goes by it.
pub(in crate::screen_tests) fn recorded(name: &str) -> (Answer, Vec<Answer>) {
    let (mut opened, mut notices) = recorded_values(name);
    for answer in std::iter::once(&mut opened).chain(&mut notices) {
        let entries = answer.get_mut("entries").and_then(Value::as_array_mut);
        let entries = entries.into_iter().flatten();
        for entry in entries.filter(|entry| entry["kind"] == "chat") {
            says(entry, "busy", "active");
        }
    }
    let read = |answer| serde_json::from_value(answer).unwrap();
    (read(opened), notices.into_iter().map(read).collect())
}

fn recorded_values(name: &str) -> (Value, Vec<Value>) {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/chat-list-played-draft-6"
    );
    let whole = std::fs::read(format!("{folder}/{name}.json")).unwrap();
    let whole: Value = serde_json::from_slice(&whole).unwrap();
    let mut opened = whole["opened"].clone();
    let earlier = (1..=EARLIER).map(|at| {
        let text = format!("Earlier message {at}, which says a little about the day.");
        json!({
            "id": format!("earlier-{at}"), "message": format!("earlier-{at}"), "kind": "person",
            "simple": true, "place": format!("0000000000.{at:05}"), "rev": at, "atMs": at * 1000,
            "content": {"text": text, "parts": [{"type": "text", "text": text, "partIndex": 0}]},
        })
    });
    let entries = opened["entries"].as_array_mut().unwrap();
    entries.splice(0..0, earlier);
    let notices = whole["notices"].as_array().unwrap().clone();
    (opened, notices)
}

impl Played {
    pub(in crate::screen_tests) fn new(opened: &Answer, level: Level) -> Self {
        Self::sized(opened, level, (1280., 460.))
    }

    /// The same in a window of `size`.
    pub(super) fn sized(opened: &Answer, level: Level, size: (f32, f32)) -> Self {
        let mut rt = window_of(size);
        crate::chat::pane::ARRIVALS_GLIDE.set(true);
        rt.set_system_reduced_motion(false);
        let agent = rt.state.model.agents[0].id.clone();
        let chat: Key = ("broca".into(), "played".into());
        rt.state.test_reveal_at = Some(std::time::Instant::now());
        rt.update(|s, _| {
            served::lives_in(s, &agent, &chat);
            s.show_alone(agent.clone());
            s.data.hold_chat_as(&chat, opened, 0);
        });
        let mut own = Self {
            rt,
            chat,
            agent,
            level,
        };
        own.shows(Component::Chat);
        settle(&mut own.rt, 6);
        // The control over the chat names the level it is drawn at.
        let elements = own.rt.elements();
        let named = |one: &rune::ElementInfo| {
            one.text.as_deref() == Some(level.name(sentences::Language::English).as_str())
        };
        assert!(elements.iter().any(named), "the pane is at {level:?}");
        own
    }

    /// The window shows this of the Fonso and nothing else.
    fn shows(&mut self, component: Component) {
        let root = Node::Group {
            id: 1,
            agent: self.agent.clone(),
            root: Box::new(Node::pane(2, component)),
        };
        let (agent, level) = (self.agent.clone(), self.level);
        // The level belongs to the pane, so a new one starts without it.
        self.rt.update(|s, _| {
            s.set_shown_root(root);
            s.chat_pick(FIRST, &agent, level);
        });
    }
}

/// A row or its words by path, what they say, and where they stand.
pub(in crate::screen_tests) type Seen = (String, String, [i32; 4]);

/// What waited behind the last word of a text being written is there when the
/// chat is drawn anew. So more can stand at the end, and the rows above went up for
/// it. They keep their order, and none of them is gone. Where a call waited, the
/// words before it are part of a stretch of work now, whose line stands over them.
#[track_caller]
fn goes_on(before: &[Seen], now: &[Seen], what: &str) {
    let rows = |seen: &[Seen]| -> Vec<String> {
        let rows = seen.iter().filter(|(row, ..)| !row.contains('/'));
        rows.map(|(row, ..)| row.clone()).collect()
    };
    let (before, mut now) = (rows(before), rows(now));
    let kept = |row: &String| before.contains(row);
    let over_words = |at: usize, row: &str| {
        let first = row.strip_prefix("run:");
        first.is_some_and(|first| {
            now.get(at + 1)
                .is_some_and(|next| next == first && kept(next))
        })
    };
    let is_new_line = |at: usize| !kept(&now[at]) && over_words(at, &now[at]);
    let lines: Vec<usize> = (0..now.len()).filter(|at| is_new_line(*at)).collect();
    for at in lines.into_iter().rev() {
        now.remove(at);
    }
    let from = before.iter().position(|row| *row == now[0]);
    let from = from.unwrap_or_else(|| panic!("{what}: {before:?} became {now:?}"));
    assert!(
        now.starts_with(&before[from..]),
        "{what}: {before:?} became {now:?}"
    );
}

/// Everything stands where it did and says what it said. A text being written
/// may have its last word by now: that waits for the next one, until the chat is
/// drawn anew, which shows what is there whole.
#[track_caller]
pub(in crate::screen_tests) fn same_place(before: &[Seen], now: &[Seen], what: &str) {
    let alike = before.len() == now.len()
        && before.iter().zip(now).all(|(then, now)| {
            (&then.0, then.2) == (&now.0, now.2) && now.1.starts_with(then.1.trim_end())
        });
    let not_in = |own: &[Seen], other: &[Seen]| -> Vec<Seen> {
        let differs = own.iter().filter(|seen| !other.contains(seen));
        differs.cloned().collect()
    };
    let (then, now) = (not_in(before, now), not_in(now, before));
    assert!(alike, "{what}: {then:?} became {now:?}");
}

/// Plays every recording at every level, and names all that go wrong at once.
pub(in crate::screen_tests) fn every(play: impl Fn(&str, Level)) {
    each_level(|level| {
        let played = PLAYED.iter();
        let faults = played.filter_map(|name| fault(|| play(name, level)));
        faults.collect()
    });
}

/// Runs `play` at every level, and names all that go wrong at once.
pub(in crate::screen_tests) fn at_every_level(play: impl Fn(Level)) {
    each_level(|level| fault(|| play(level)).into_iter().collect());
}

fn each_level(play: impl Fn(Level) -> Vec<String>) {
    let faults = Level::ALL.map(|level| (level, play(level)));
    let all = faults.iter().flat_map(|(level, faults)| {
        let faults = faults.iter();
        faults.map(move |fault| format!("{level:?}: {fault}"))
    });
    let all: Vec<String> = all.collect();
    assert!(all.is_empty(), "{} faults:\n{}", all.len(), all.join("\n"));
}

/// What `play` fails with, if it does.
pub(super) fn fault(play: impl FnOnce()) -> Option<String> {
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(play)).err()?;
    let words = failed.downcast_ref::<String>().cloned();
    let words = words.or_else(|| failed.downcast_ref::<&str>().map(|words| (*words).into()));
    Some(words.unwrap_or_else(|| "it failed without words".into()))
}

/// Plays `name` at `level` in the window that `opens` makes, at the chat's end or
/// scrolled up.
pub(in crate::screen_tests) fn play_list<P: Plays>(
    opens: impl FnOnce(&Answer, Level) -> P,
    name: &str,
    level: Level,
    up: bool,
) {
    let (opened, notices) = recorded(name);
    let mut played = opens(&opened, level);
    if up {
        played.scrolls_up();
    }
    let mut words = Words::default();
    for (at, notice) in notices.iter().enumerate() {
        let what = format!("notice {at} of {name} at {level:?}, scrolled up: {up}");
        played.hears(notice);
        let seen = watch_for(played.rt(), &what, 40, &mut words);
        assert!(
            seen.step <= STEP,
            "{what} moved {} by {} points in one frame",
            seen.row,
            seen.step
        );
        assert!(
            !up || seen.way < 1.,
            "{what} moved the rows by {}",
            seen.way
        );
        assert!(words.faults.is_empty(), "{:?}", words.faults);
        played.rests();
        let left = played.in_sight();
        let writes = played.writes();
        assert!(left.len() > 3, "{what}: {left:?}");
        played.leaves();
        settle(played.rt(), 3);
        assert!(list_of(played.drawn()).is_none(), "{what}: it was left");
        played.returns();
        played.rt().frame(0.);
        let back = played.in_sight();
        if writes {
            goes_on(&left, &back, &what);
        } else {
            same_place(&left, &back, &format!("{what}: the first frame back"));
        }
        settle(played.rt(), 4);
        let later = played.in_sight();
        same_place(&back, &later, &format!("{what}: it moved afterwards"));
    }
}

#[test]
fn a_played_chat_keeps_its_order_and_is_found_as_it_was_left_at_its_end() {
    every(|name, level| play_list(Played::new, name, level, false));
}

#[test]
fn a_played_chat_keeps_its_order_and_is_found_as_it_was_left_scrolled_up() {
    every(|name, level| play_list(Played::new, name, level, true));
}

/// The chat of another Fonso stands at its newest message as soon as its watch
/// answered: what it missed out of sight doesn't run past the person first.
#[test]
fn what_a_chat_missed_out_of_sight_lands_whole_when_it_is_opened_again() {
    for level in Level::ALL {
        let (opened, notices) = recorded("anthropic");
        let mut played = Played::new(&opened, level);
        let (seen, missed) = notices.split_at(2);
        for notice in seen {
            played.hears(notice);
        }
        played.rests();
        let left = played.in_sight();
        played.leaves();
        settle(&mut played.rt, 3);
        let chat = played.chat.clone();
        played.rt.state.data.hold_kept_chat(&chat, true);
        played.returns();
        settle(&mut played.rt, 3);
        for notice in missed {
            played.hears(notice);
        }
        played.rt.state.data.hold_kept_chat(&chat, false);
        tick(&mut played.rt);
        let landed = played.in_sight();
        // It missed thinking, a note between two calls and a housekeeping
        // call, which the two lower levels don't show.
        let shows = matches!(level, Level::Work | Level::Everything);
        assert_eq!(landed != left, shows, "{level:?}: {landed:?}");
        for _ in 0..40 {
            tick(&mut played.rt);
            same_place(
                &landed,
                &played.in_sight(),
                &format!("{level:?}: it still moves"),
            );
        }
    }
}

/// What was drawn of a chat goes when nobody has shown it for a while. Its rows
/// are made anew then, and stand as they were left.
#[test]
fn a_chat_that_was_out_of_sight_for_long_is_found_as_it_was_left() {
    for up in [false, true] {
        let (opened, notices) = recorded("anthropic");
        let mut played = Played::new(&opened, Level::Everything);
        for notice in &notices {
            played.hears(notice);
        }
        played.rests();
        if up {
            played
                .rt
                .update(|s, tx| tx.scroll_by(chat_area(s, 2), 0., -260.));
            settle(&mut played.rt, 6);
        }
        let left = played.in_sight();
        let rows = |played: &Played| {
            let reader = played.rt.state.chat_reader(FIRST, 2, &played.agent);
            reader.expect("the pane keeps its place").row_keys().len()
        };
        let all = rows(&played);
        played.shows(Component::Board);
        settle(&mut played.rt, 3);
        assert_eq!(rows(&played), all, "it was here just now");
        let at = played.rt.state.test_reveal_at.unwrap();
        let later = at + std::time::Duration::from_secs(5 * 60);
        played.rt.state.test_reveal_at = Some(later);
        settle(&mut played.rt, 2);
        assert_eq!(rows(&played), 0, "scrolled up: {up}");

        played.shows(Component::Chat);
        played.rt.frame(0.);
        let back = played.in_sight();
        same_place(&left, &back, &format!("scrolled up: {up}"));
        settle(&mut played.rt, 4);
        same_place(&back, &played.in_sight(), "it moved afterwards");
        assert_eq!(rows(&played), all);
    }
}

/// Since when the Fonso works is found by going over the whole chat. That happens
/// when the chat's list or the Fonso's own row changed, and neither in every frame
/// nor for every word.
#[test]
fn a_frame_or_a_word_doesnt_look_since_when_the_fonso_works() {
    let (opened, notices) = recorded("anthropic");
    let mut played = Played::new(&opened, Level::Everything);
    let looked = |played: &Played| {
        let beside = played.rt.state.chats_beside.of(&Reading::own(&played.chat));
        beside.expect("a chat on the screen").looked_since
    };
    let first = looked(&played);
    assert!(first > 0, "the chat is in a turn");
    settle(&mut played.rt, 30);
    assert_eq!(looked(&played), first);
    played.hears(&notices[0]);
    settle(&mut played.rt, 30);
    assert_eq!(looked(&played), first + 1);

    let mut more = notices[0].clone();
    more.after = Some(more.as_of);
    more.as_of += 1;
    let thought = &mut more.entries[0];
    assert_eq!(thought.state, State::Writing);
    thought.rev = more.as_of;
    let text = json!("Weighing the order. The second one comes first.");
    thought.content.insert("text".into(), text);
    let came = |played: &Played| played.rt.state.data.chat_list_revision(&played.chat);
    let before = came(&played);
    played.hears(&more);
    settle(&mut played.rt, 30);
    assert!(came(&played) > before, "the words are taken in");
    assert_eq!(looked(&played), first + 1, "they are only words");

    let agent = played.agent.clone();
    played.rt.update(|s, _| {
        let mut agents = s.model.agents.iter_mut();
        agents.find(|one| one.id == agent).unwrap().since += 1;
    });
    settle(&mut played.rt, 5);
    assert_eq!(looked(&played), first + 2, "the fleet says something else");
}

/// The last words of a turn and its end come in one notice, as Chat Views tells
/// them. Nothing that stood goes, passes another row or moves more than what
/// arrives does, but for the line that it works.
#[test]
fn nothing_goes_or_changes_its_place_when_a_turn_ends() {
    every(|name, level| plays_to_the_turns_end(Played::new, name, level));
}

/// The rows that went into their stretch's line. A level that keeps the work to
/// one line has the stretch the Fonso is in open under its line, until the turn
/// ends. The line itself stood there and stays, and all that stood under it goes
/// into it together.
fn folded<'a>(before: &'a [String], after: &[String]) -> Vec<&'a str> {
    let mut folded = Vec::new();
    let mut under_a_line = false;
    for key in before {
        if key.starts_with("run:") {
            under_a_line = after.contains(key);
        } else if after.contains(key) {
            under_a_line = false;
        } else if under_a_line {
            folded.push(key.as_str());
        }
    }
    folded
}

pub(in crate::screen_tests) fn plays_to_the_turns_end<P: Plays>(
    opens: impl FnOnce(&Answer, Level) -> P,
    name: &str,
    level: Level,
) {
    let (mut opened, mut notices) = recorded_values(name);
    // The newest version of each entry, by its name.
    let mut last = BTreeMap::new();
    for answer in std::iter::once(&mut opened).chain(&mut notices) {
        let entries = answer.get_mut("entries").and_then(Value::as_array_mut);
        for entry in entries.into_iter().flatten() {
            if entry["kind"] == "chat" {
                says(entry, "busy", "active");
            }
            last.insert(entry["id"].as_str().unwrap().to_owned(), entry.clone());
        }
        for growth in answer["growth"].as_array().into_iter().flatten() {
            let grown: &mut Value = last.get_mut(growth["id"].as_str().unwrap()).unwrap();
            let words = grown["content"]["text"].as_str().unwrap().to_owned();
            let more = growth["text"].as_str().unwrap();
            grown["content"]["text"] = json!(words + more);
        }
    }
    let mut played = opens(&serde_json::from_value(opened).unwrap(), level);
    let mut as_of = 0;
    for notice in notices {
        as_of = notice["asOf"].as_u64().unwrap();
        played.hears(&serde_json::from_value(notice).unwrap());
        for _ in 0..40 {
            tick(played.rt());
        }
    }
    let mut chat = last.remove("chat").unwrap();
    let mut turn = last.values().map(|entry| entry["turn"].clone());
    let turn = turn.rfind(|turn| turn.is_string());
    let closing = |state: Option<&str>| {
        json!({"id": "closing#0", "message": "closing", "kind": "passage", "simple": true,
            "place": "9000000000.00000", "part": "0", "turn": turn, "state": state, "rev": 0,
            "content": {"text": "Everything is done, and both answers stand above."}})
    };
    let mut tells = |played: &mut P, mut entries: Vec<Value>| {
        let after = as_of;
        for entry in &mut entries {
            as_of += 1;
            entry["rev"] = json!(as_of);
            let members = entry.as_object_mut().unwrap();
            members.retain(|_, member| !member.is_null());
        }
        let notice = json!({"after": after, "asOf": as_of, "atMs": 0, "log": "log",
            "view": "full", "entries": entries});
        played.hears(&serde_json::from_value(notice).unwrap());
    };
    tells(&mut played, vec![closing(Some("writing"))]);
    played.rests();
    assert!(rect_of(played.drawn(), "now").is_some(), "{name}: it works");
    let (before, stood) = (played.keys(), rows(played.drawn()));

    let mut ends: Vec<Value> = last.into_values().collect();
    ends.retain(|entry| matches!(entry["state"].as_str(), Some("writing" | "running")));
    for entry in &mut ends {
        entry["state"] = Value::Null;
    }
    ends.push(closing(None));
    says(&mut chat, "idle", "completed");
    chat["content"]["running"] = Value::Null;
    ends.push(chat);
    tells(&mut played, ends);
    let what = format!("the end of the turn of {name} at {level:?}");
    let mut words = Words::default();
    let seen = watch_for(played.rt(), &what, 90, &mut words);
    assert!(
        seen.step <= STEP,
        "{what} moved {} by {} points in one frame",
        seen.row,
        seen.step
    );
    assert!(words.faults.is_empty(), "{:?}", words.faults);
    let after = played.keys();
    let gone: Vec<_> = before.iter().filter(|key| !after.contains(key)).collect();
    let folded = folded(&before, &after);
    let may_go = |key: &str| FOOT.contains(&key) || folded.contains(&key);
    assert!(gone.iter().all(|key| may_go(key)), "{what}: {gone:?} went");
    let stay = |keys: &[String], others: &[String]| -> Vec<String> {
        let keys = keys.iter().filter(|key| others.contains(key));
        keys.cloned().collect()
    };
    assert_eq!(stay(&before, &after), stay(&after, &before), "{what}");
    // What stood in sight still does, or was pushed out at the top.
    let now = rows(played.drawn());
    let [_, top, ..] = list_of(played.drawn()).unwrap().rect;
    for (key, at) in stood {
        let is_pushed_out = at < top + 120.;
        assert!(
            now.contains_key(&key) || may_go(&key) || is_pushed_out,
            "{what}: {key} is out of sight"
        );
    }
}

/// A step is stored while its last words still appear. Its rows keep their
/// names, so what was held back behind the words glides in as any arrival.
#[test]
fn a_step_stored_before_its_last_words_are_out_moves_as_any_arrival() {
    let last = "when they finish.";
    let words = format!("{}It says so {last}", THOUGHT.repeat(2));
    for level in [Level::Work, Level::Everything] {
        let mut early = 0;
        for frames in (1..60).step_by(6) {
            let mut replay = Replay::low("broca", "broca", "sample", &page()).moving();
            let agent = replay.rt.state.model.agents[0].id.clone();
            let first = replay.rt.state.windows.first_id();
            replay.rt.update(|s, _| s.chat_pick(first, &agent, level));
            settle(&mut replay.rt, 4);
            let step = |ended: bool| {
                let mut call = json!({"type": "tool", "order": 1, "callId": "c1", "tool": "read",
                    "input": {"path": "a.rs"}, "startedAtMs": 990});
                if ended {
                    call["finishedAtMs"] = 1_200.into();
                }
                json!({"messageId": "m8", "ordinal": 4, "role": "assistant", "parts": [
                    {"type": "text", "order": 0, "text": words}, call]})
            };
            replay.writes(&step(false));
            let mut seen = Words::default();
            watch_for(&mut replay.rt, "the words", frames, &mut seen);
            let elements = replay.rt.elements();
            let mut texts = elements.iter().filter_map(|e| e.text.as_deref());
            early += usize::from(!texts.any(|text| text.contains(last)));
            replay.stores(&[step(true)]);
            let what = format!("stored after {frames} frames at {level:?}");
            let moved = watch_for(&mut replay.rt, &what, 90, &mut seen);
            assert!(
                moved.step <= TOGETHER,
                "{what}: {} by {}",
                moved.row,
                moved.step
            );
            assert!(seen.faults.is_empty(), "{what}: {:?}", seen.faults);
        }
        assert!(early > 0, "no step was stored early at {level:?}");
    }
}
