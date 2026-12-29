//! A quick session's chat in a real window, driven as a person drives it:
//! its row pressed in the Sessions list, its box typed in and sent, Stop
//! held, files attached, Back pressed. The session's computer is a
//! recording link standing in for a paired computer
//! (`source::quick_sessions::recorders`), ready for quick-session
//! interactions only over that recording; every request the chat makes is
//! answered from the runners' recordings and captured there.
//!
//! `sends` covers later messages, `stops` Stop's hold, `files` the files a
//! message carries, and `apart` the chats of two computers with one harness
//! and session, the ordinary chat beside them, an app restart and a chat
//! that can't be reached. `visits` covers what a window keeps of each showing
//! of a session, and the ways out of it; `panes` the pane it is drawn in,
//! while the page that pane was taken from changes; `proof` what happens once
//! the session's row no longer names one chat; `holds` which computers' lists
//! are held for the sessions shown; and `departures` what becomes of a
//! message or a stop once its window shows something else, or its session is
//! gone. `readers` covers what the panes beside the Chat read of the session,
//! and the dialogs they open; `cache` the Cache pane, which only some sessions
//! have; `calls` the page a pressed call opens; `links` the files its words
//! name; `model` the change of the session's model; `played` whole recorded chats,
//! told notice by notice; `layout` those panes' tabs, dividers and zoom,
//! and how a context map leads to a message in the Chat; `navigation` the
//! mode in which keys move between those panes and resize them; and `keys` a
//! whole chat with no pointer.

use std::sync::Arc;

use alfonso_chat::list::shared::{Kind as Is, View};
use alfonso_core::wire::quick_chat::QuickChatKey;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{SESSIONS, click_key, click_row, element, press_switch};
use crate::screen_tests::settle;
use crate::source::quick_sessions::area::{self, visit::Visit};
use crate::source::quick_sessions::recorders::{Archive, Kind, Recorder, row_of};
use crate::source::quick_sessions::tests::{A, Rig, row_key};
use crate::state::{App, FIRST, Which};

pub(super) mod apart;
pub(super) mod cache;
mod calls;
mod departures;
mod dictation;
pub(super) mod files;
mod holds;
mod keys;
mod layout;
mod links;
mod model;
mod navigation;
pub(super) mod panes;
tests_in! { screens_chat: mod played; }
pub(super) mod proof;
pub(super) mod readers;
mod receipts;
mod replies;
pub(super) mod sends;
tests_in! { screens: mod still; }
mod stops;
mod visits;

/// A runner whose recorded quick session a test replays: its recordings'
/// prefix, and the open receipt whose row names that runner and harness.
#[derive(Clone, Copy, Debug)]
pub(super) enum Runner {
    ModelRunner,
    OpenCode,
}

pub(super) const RUNNERS: [Runner; 2] = [Runner::ModelRunner, Runner::OpenCode];

impl Runner {
    pub(super) fn prefix(self) -> &'static str {
        match self {
            Self::ModelRunner => "model-runner",
            Self::OpenCode => "opencode2",
        }
    }

    pub(super) fn receipt(self) -> &'static str {
        match self {
            Self::ModelRunner => "open-chat",
            Self::OpenCode => "open-code-web",
        }
    }

    /// The reply the runner's recorded chat ends with.
    pub(super) fn reply(self) -> &'static str {
        match self {
            Self::ModelRunner => "The sample shelf is ready.",
            Self::OpenCode => "PROBE_DONE",
        }
    }

    /// The size in bytes of the picture this runner's recordings upload.
    pub(super) fn picture_size(self) -> usize {
        match self {
            Self::ModelRunner => 3592,
            Self::OpenCode => 70,
        }
    }

    /// The recording `name` of this runner.
    pub(super) fn sample(self, name: &str) -> String {
        format!("{}-{name}", self.prefix())
    }
}

/// A window showing a quick session's chat, and the recording link of the
/// computer that owns it.
pub(super) struct Chat {
    pub(super) rig: Rig,
    pub(super) a: Arc<Recorder>,
    pub(super) chat: QuickChatKey,
}

/// Queues on `recorder` what `runner`'s chat is read with: the recorded page as
/// the chat's list, whose watch stays open, and its details, from `details`'
/// set.
pub(super) fn queue_chat(recorder: &Recorder, runner: Runner, details: Archive) {
    queue_chat_with(recorder, runner, details, |_| {});
}

/// The recorded page of `runner`'s chat with `change` made to it.
pub(super) fn recorded_page(runner: Runner, change: fn(&mut Value)) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/phone-reader-quick-session-v1")
        .join(runner.sample("01-page.json"));
    let mut page = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    change(&mut page);
    page
}

/// The messages the window holds of `chat`, each once, in order.
pub(super) fn messages(rig: &Rig, chat: &QuickChatKey) -> Vec<String> {
    let data = &rig.rt.state.data;
    let Some(follow) = data.held_chat_list(&chat.listed()) else {
        return Vec::new();
    };
    let runs = follow.held().runs(View::Full);
    let entries = runs.iter().flat_map(|run| &run.entries);
    let names = entries.filter(|entry| entry.kind != Is::Chat);
    let mut names: Vec<String> = names.filter_map(|entry| entry.message.clone()).collect();
    names.dedup();
    names
}

/// How many messages the window holds of `chat`.
pub(super) fn held(rig: &Rig, chat: &QuickChatKey) -> usize {
    messages(rig, chat).len()
}

/// [`queue_chat`], with `change` made to the recorded page.
pub(super) fn queue_chat_with(
    recorder: &Recorder,
    runner: Runner,
    details: Archive,
    change: fn(&mut Value),
) {
    let script = &recorder.script;
    script.queue_list(&recorded_page(runner, change));
    script.queue_reply(details, &runner.sample("02-details"));
}

/// A window connected to this computer's stand-in daemon, with the design
/// sample's Fonsos as its live fleet, so the page is drawn rather than the
/// notice that the app has no link, offering Sessions and showing them.
pub(super) fn connected(size: (f32, f32)) -> Rig {
    let mut rig = Rig::with_service_sized(size);
    rig.rt.update(|s, _| {
        crate::screen_tests::paired_reads::live_sample_fleet(s);
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
    });
    settle(&mut rig.rt, 2);
    press_switch(&mut rig, SESSIONS);
    assert!(rig.rt.state.windows.first().quick_sessions.sessions);
    rig
}

/// Window 1 offering Sessions, with paired computer A (Studio) listing its
/// one session `qs_a`, `runner`'s recorded row, and ready for quick-session
/// interactions over its recording alone. The chat is not shown yet.
pub(super) fn listed(runner: Runner) -> (Rig, Arc<Recorder>) {
    let mut rig = connected((1280., 800.));
    let a = rig.pair("fa", A);
    a.script
        .set_rows(vec![row_of(runner.receipt(), A, "Studio", "qs_a")]);
    rig.until("Studio's row listed", |rig| rig.rows(1, A) == ["qs_a"]);
    rig.ready_paired(A, &a);
    rig.until("the list notes a ready computer", |rig| {
        rig.rail(1).is_some_and(|rail| rail.ready)
    });
    (rig, a)
}

/// Studio also lists `row` from now on, and says so by notice `version` of
/// its watch; waits until window 1's list holds it.
pub(super) fn also_listed(rig: &mut Rig, a: &Recorder, version: u64, row: Value) {
    let id = row["id"].as_str().unwrap().to_owned();
    a.script.add_row(row);
    a.notice(&json!({"version": version, "changed": [id]}));
    rig.until("the new row listed", |rig| rig.rows(1, A).contains(&id));
    rig.frames(3);
}

/// The row of a second session of Studio's, `qs_b`, a chat of its own.
pub(super) fn second_row() -> Value {
    let mut row = row_of(Runner::ModelRunner.receipt(), A, "Studio", "qs_b");
    row["session"] = json!("another-session");
    row["title"] = json!("The other one");
    row
}

/// Presses the row of Studio's session `id`, whose chat is read from the
/// recordings, and waits until it is drawn with what it lets the app do.
pub(super) fn open(rig: &mut Rig, a: &Recorder, id: &str) -> QuickChatKey {
    queue_chat(a, Runner::ModelRunner, Archive::ChatV2);
    click_row(&mut rig.rt, A, id);
    let chat = shown(rig).expect("the row's chat shows");
    until_followed(rig, &chat);
    chat
}

/// Waits until `chat` is read and drawn, with what it lets the app do.
pub(super) fn until_followed(rig: &mut Rig, chat: &QuickChatKey) {
    rig.until("the chat's details", |rig| {
        rig.host().chats.details(chat).is_some()
    });
    until_drawn(rig, Runner::ModelRunner.reply());
}

/// [`listed`], with Studio's row pressed and its chat read and drawn, its
/// details from `details`' set.
pub(super) fn opened(runner: Runner, details: Archive) -> Chat {
    let (mut rig, a) = listed(runner);
    queue_chat(&a, runner, details);
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).expect("the row's chat shows");
    rig.until("the chat read, with its details", |rig| {
        held(rig, &chat) > 0 && rig.host().chats.details(&chat).is_some()
    });
    until_drawn(&mut rig, runner.reply());
    assert!(element(&rig.rt, &rows(&rig.rt)).is_some());
    Chat { rig, a, chat }
}

/// How the held copy of `chat` shows the reply saying `words`: as the
/// answer to the person, or as a note on the work, or not at all.
pub(super) fn shown_as(rig: &Rig, chat: &QuickChatKey, words: &str) -> Option<&'static str> {
    use crate::chat::items::Item;
    use crate::chat::rows::Thing;
    let of = alfonso_chat::list::screens::Reading::own(&chat.listed());
    let drawn = &rig.rt.state.data.chat_drawn;
    let items = drawn.things(&of).filter_map(|thing| match thing {
        Thing::Item(item) => Some(&**item),
        Thing::Entry(_) => None,
    });
    items.into_iter().find_map(|item| match item {
        Item::Commentary { text, .. } if text.contains(words) => Some("note"),
        Item::Reply(said) | Item::Said(said) if said.markdown.contains(words) => Some("answer"),
        _ => None,
    })
}

/// The chat window 1 shows, if it shows one.
pub(super) fn shown(rig: &Rig) -> Option<QuickChatKey> {
    shown_in(&rig.rt.state, FIRST)
}

/// The chat window `which` shows, if it shows one.
pub(super) fn shown_in(s: &App, which: impl Which) -> Option<QuickChatKey> {
    area::visit(s, which).map(|visit| visit.shown.chat.clone())
}

/// The visit window 1 shows its session in.
pub(super) fn visit(rt: &Runtime<App>) -> &Visit {
    area::visit(&rt.state, FIRST).expect("window 1 shows a session")
}

/// The pane window 1 draws its session's Chat in.
pub(super) fn pane(rt: &Runtime<App>) -> u64 {
    visit(rt).chat_pane()
}

/// The keys of what the ordinary Chat pane draws for window 1's session:
/// the pane, the list of its rows, and its message box.
pub(super) fn sheet(rt: &Runtime<App>) -> String {
    crate::holder::pane_key(pane(rt))
}
pub(super) fn rows(rt: &Runtime<App>) -> String {
    crate::chat::subject::Subject::quick(&visit(rt).shown.chat).viewport(pane(rt))
}
pub(super) fn prompt(rt: &Runtime<App>) -> String {
    crate::chat::pane::prompt_key(pane(rt))
}

/// The key of the last field of window 1's message box over `chat`.
pub(super) fn field(rt: &Runtime<App>, chat: &QuickChatKey) -> String {
    crate::chat::composer::chat_words_key(pane(rt), crate::chat::chat_ref::ChatRef::Quick(chat))
}

/// Everything drawn in `rt` says, in its text or its spoken label, without
/// the marks the text renderer isolates literal text with.
pub(super) fn drawn_texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .flat_map(|e| [e.text, e.label].into_iter().flatten())
        .map(|words| words.replace(['\u{2066}', '\u{2069}'], ""))
        .collect()
}

/// Whether some element drawn in `rt` says `words`.
pub(super) fn drawn_text(rt: &Runtime<App>, words: &str) -> bool {
    drawn_texts(rt).iter().any(|drawn| drawn == words)
}

/// Polls until some element drawn in `rig` says `words`, within a few
/// seconds; else fails, naming what was drawn.
#[track_caller]
pub(super) fn until_drawn(rig: &mut Rig, words: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !drawn_text(&rig.rt, words) {
        assert!(
            std::time::Instant::now() < deadline,
            "{words:?} not drawn; drawn: {:?}",
            drawn_texts(&rig.rt)
        );
        rig.rt.frame(1. / 60.);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The name window 1's header gives its session, as it is spoken: with its
/// computer, folder and persona, and whether it is only the last known.
pub(super) fn identity(rt: &Runtime<App>) -> String {
    element(rt, crate::chat::quick::IDENTITY)
        .expect("the session's name in the header")
        .label
        .expect("a spoken name")
        .replace(['\u{2066}', '\u{2069}'], "")
}

/// The requests of a chat's own that `recorder` carried since last asked,
/// reads and writes, by method. The lists' own are left out.
pub(super) fn chat_requests(recorder: &Recorder) -> Vec<String> {
    recorder
        .take_captured()
        .into_iter()
        .map(|got| {
            let body: Value = serde_json::from_slice(&got.body).unwrap();
            body["method"].as_str().unwrap().to_owned()
        })
        .filter(|method| {
            !crate::source::quick_sessions::recorders::SESSION_METHODS.contains(&method.as_str())
                && (method.starts_with("session.") || method.starts_with("upload."))
        })
        .collect()
}

/// The requests `recorder` carried as writes since last asked, each as its
/// method and params, with a chunk's bytes.
pub(super) fn writes(recorder: &Recorder) -> Vec<(String, Value, Option<Vec<u8>>)> {
    recorder
        .take_captured()
        .into_iter()
        .filter_map(|got| {
            let payload = match got.kind {
                Kind::Change(payload) => payload,
                Kind::Call | Kind::Watch => return None,
            };
            let body: Value = serde_json::from_slice(&got.body).unwrap();
            Some((
                body["method"].as_str().unwrap().to_owned(),
                body["params"].clone(),
                payload,
            ))
        })
        .collect()
}

/// `request`, recorded for the runner's own session, as the chat named
/// `chat` sends it: with the chat's session id in the recording's place.
/// Everything else is the recording's, byte for byte.
pub(super) fn for_chat(mut request: Value, chat: &QuickChatKey) -> Value {
    assert_eq!(request["params"]["harness"], chat.harness());
    request["params"]["session"] = chat.session().into();
    request
}

/// Settles window 1's input gate, as a window long active and unmoved is.
pub(super) fn settle_gate(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
}

/// Puts window 1 in front, as a hold runs only in the window the person
/// has in front.
pub(super) fn in_front(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().window_active = true);
}

/// Polls until window 1's box over `chat` is empty, as an accepted message
/// leaves it, within a few seconds; else fails, saying how the box and its
/// messages stand.
#[track_caller]
pub(super) fn until_accepted(rig: &mut Rig, chat: &QuickChatKey, what: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while box_words(rig, chat).as_deref() != Some("") {
        if std::time::Instant::now() >= deadline {
            let chats = &rig.host().chats;
            let draft = chats.draft(1, chat);
            panic!(
                "did not see {what}: words {:?}, outcome {:?}, possibly received {:?}, \
                 pending {}, sending {}, held back {}, away {}",
                box_words(rig, chat),
                draft.map(|draft| draft.outcome.clone()),
                draft.map(|draft| draft.possibly_received()),
                chats.pending(chat).count(),
                chats.sending(1, chat),
                crate::source::quick_sessions::chats::send::held_back(
                    &rig.rt.state,
                    crate::state::FIRST,
                    chat
                ),
                crate::source::quick_sessions::chats::away(&rig.rt.state, chat),
            );
        }
        rig.rt.frame(1. / 60.);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Types `words` into the chat's box, as a person does once the box has
/// the keyboard.
pub(super) fn type_words(rt: &mut Runtime<App>, chat: &QuickChatKey, words: &str) {
    let field = field(rt, chat);
    rt.update(move |_, tx| tx.focus(field, true));
    settle(rt, 2);
    rt.key(KeyEvent {
        key: Key::Text(words.into()),
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// Return in the chat's box, which then has the keyboard: a second press
/// of Send by pointer at the same place soon after the first would read as
/// a double click, which acts once.
pub(super) fn return_in_box(rt: &mut Runtime<App>, chat: &QuickChatKey) {
    let field = field(rt, chat);
    rt.update(move |_, tx| tx.focus(field, true));
    settle(rt, 2);
    crate::screen_tests::physical_return(rt);
}

/// What window 1's box over `chat` holds.
pub(super) fn box_words(rig: &Rig, chat: &QuickChatKey) -> Option<String> {
    rig.host()
        .chats
        .draft(1, chat)
        .map(|draft| draft.words.after.text.clone())
}

/// Puts a turn that can be stopped, run `run`, in `chat`, as the watch of its
/// list on `a` says one began.
#[track_caller]
pub(super) fn running(rig: &mut Rig, a: &Recorder, chat: &QuickChatKey, run: &str) {
    a.tells(|list| {
        list.stands(json!({
            "activity": {"state": "busy"}, "lastRun": {"runId": run, "state": "active"},
        }))
    });
    let listed = chat.listed();
    rig.until("the turn begun", |rig| {
        let run_now = rig.rt.state.data.chat_stoppable(&listed);
        run_now.as_deref() == Some(run)
    });
    rig.frames(3);
}

/// Checks that window 1, settled on a session, asks for no other frame. The
/// clock is fixed and no poll runs, as in a picture: whatever still asked
/// for a frame would be something drawn. The one wake left is the minute's,
/// set while the window was live.
#[track_caller]
pub(super) fn draws_no_frame(rig: &mut Rig) {
    let mut live = None;
    rig.rt.update(|s, _| {
        live = s.live.take();
        s.test_layout_only = true;
    });
    rig.rt.frame(2.);
    settle(&mut rig.rt, 12);
    assert!(element(&rig.rt, &sheet(&rig.rt)).is_some());
    let mut now = 0.;
    rig.rt.update(|_, tx| now = tx.clock());
    let due = rig.rt.wake_deadline();
    assert!(
        due.is_none_or(|due| due > now + 45.),
        "due at {due:?}, now {now}"
    );
    assert!(!rig.rt.frame(1. / 60.), "a session at rest has a frame due");
    rig.rt.update(|s, _| {
        *s.live = live;
        s.test_layout_only = false;
        s.wake_for_poll();
    });
}

#[test]
fn choosing_a_session_shows_its_chat_with_the_chat_panes_rows_and_back_restores_the_page() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    let page = rig.rt.state.windows.first().pages.shown.clone();
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).expect("the chat shows");
    assert_eq!(
        chat,
        QuickChatKey::of_row(rig.host().engine().row(&row_key(A, "qs_a")).unwrap())
    );
    until_drawn(&mut rig, "The sample shelf is ready.");
    let sheet = sheet(&rig.rt);
    assert!(element(&rig.rt, &sheet).is_some());
    assert!(element(&rig.rt, &prompt(&rig.rt)).is_some());
    // The chat's rows are the chat pane's own, under the chat's own subject.
    let subject = crate::chat::subject::Subject::quick(&chat);
    let pane = pane(&rig.rt);
    let reader = rig.rt.state.chat_reader(FIRST, pane, subject.key());
    assert!(reader.is_some());
    // The header names the computer, the folder and the persona.
    assert!(
        drawn_texts(&rig.rt)
            .iter()
            .any(|words| words.ends_with(" \u{b7} Studio \u{b7} /Projects/Example \u{b7} Chat"))
    );

    // So does the window's title, by the session's own.
    let known = visit(&rig.rt).known.as_ref().expect("the row's words");
    assert_eq!(
        crate::shown::Shown::peek(&rig.rt.state.window_place).title(1),
        Some(format!("Alfonso \u{2014} {}", known.title).as_str())
    );

    // Back: the page the window showed, as it was.
    back(&mut rig.rt);
    assert_eq!(shown(&rig), None);
    assert!(rig.rt.state.windows.first().quick_sessions.area.is_none());
    assert_eq!(rig.rt.state.windows.first().pages.shown, page);
    assert!(element(&rig.rt, &sheet).is_none());
}

/// The window's Back key, pressed with the session's message box holding
/// the keyboard, which is where a person writing there presses it.
pub(super) fn back(rt: &mut Runtime<App>) {
    let field = field(rt, &visit(rt).shown.chat);
    super::focus(rt, &field);
    super::entry::history_back(rt);
    settle(rt, 3);
}

#[test]
fn return_on_a_row_shows_its_chat_too() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    super::focus(&mut rig.rt, &super::key_of(A, "qs_a"));
    super::press(&mut rig.rt, Key::Enter);
    assert!(shown(&rig).is_some());
    until_drawn(&mut rig, "The sample shelf is ready.");
}

/// A shown chat is drawn once across whole polls that change nothing. It stays
/// held once no window shows it, for whoever comes back, and asks for nothing.
#[test]
fn a_shown_chat_survives_steady_polls_and_is_there_when_a_window_comes_back() {
    let Chat { mut rig, a, chat } = opened(Runner::ModelRunner, Archive::ChatV1);
    let of = alfonso_chat::list::screens::Reading::own(&chat.listed());
    rig.settle();
    let drawn = |rig: &Rig| rig.rt.state.data.chat_drawn.newest_number(&of);
    let made = drawn(&rig);
    rig.settle();
    assert_eq!(drawn(&rig), made, "a steady poll made the chat again");
    back(&mut rig.rt);
    rig.settle();
    assert_eq!(held(&rig, &chat), 2, "what was read is gone");
    a.script.queue_list_again();
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-02-details");
    click_row(&mut rig.rt, A, "qs_a");
    assert!(
        drawn_text(&rig.rt, Runner::ModelRunner.reply()),
        "the chat isn't there at once"
    );
}

#[test]
fn quick_session_drafts_survive_quit_but_a_loading_file_keeps_alfonso_open() {
    use crate::module_health::recovery::restarted::{replaces_view, tests::holds_until};
    use alfonso_core::app_update::Unfinished;
    let dir = crate::approvals_under_way::folder::Folder::new("quick-session-loading");
    let mut chat = opened(Runner::ModelRunner, Archive::ChatV1);
    chat.rig
        .rt
        .update(|s, _| *s.drafts = crate::drafts::DraftsFile::open(Some(dir.path())));
    type_words(&mut chat.rig.rt, &chat.chat, "Not sent yet");
    let key = chat.chat.clone();
    chat.rig.rt.update(|s, _| {
        s.keep_chat_files();
        assert!(!crate::drafts::lost_by_closing(s));
        assert!(crate::unfinished::before_closing(s, None).is_empty());
        assert!(
            s.drafts
                .held()
                .messages
                .values()
                .any(|d| d.text == "Not sent yet")
        );
        let window = s.windows.number(FIRST);
        s.data
            .quick_sessions
            .chats
            .draft_mut(window, &key)
            .files
            .begin_reading(&["example.txt".into()]);
    });
    let state = &chat.rig.rt.state;
    let shown = &crate::source::quick_sessions::area::visit(state, FIRST)
        .unwrap()
        .shown;
    let name = crate::source::quick_sessions::chats::head(state, shown)
        .unwrap()
        .title;
    holds_until(
        &mut chat.rig.rt,
        Unfinished::Loading {
            place: format!("Quick session “{name}”"),
            count: 1,
        },
        |rt| {
            assert!(!replaces_view(&rt.state, FIRST));
            assert!(drawn_text(rt, "Not sent yet"));
            rt.update(|s, _| {
                let window = s.windows.number(FIRST);
                let chats = &mut s.data.quick_sessions.chats;
                chats.draft_mut(window, &key).files.give_up_all();
            });
        },
    );
}
