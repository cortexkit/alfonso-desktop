//! Magic Context's summarizer in a live window: its Context pane line, its
//! words in the chat's message box, and the "Summarize history" sheet's
//! progress, each read through this computer's recorder from the pinned
//! samples and read again when the context watch names the chat.

use alfonso_core::gate::Gate;
use alfonso_core::panes::command_sheet as rules;
use alfonso_core::panes::context::summarizer as rules_words;
use alfonso_core::wire::commands;
use alfonso_core::wire::context::SessionRef;
use tokio::sync::mpsc::UnboundedSender;

use super::*;
use crate::dialog::Dialog;
use crate::screen_tests::{rect_of, settle, top_of};
use crate::views::Component;

const METHOD: &str = "session_data.read";
/// The sheet foot's note that closing it doesn't stop the run.
const KEEPS_GOING_NOTE: &str = "command-keeps-going";

const IDLE: &str = include_str!("../../../fixtures/mc-app-read-samples-v33/summarizer-idle.json");
const BACKGROUND: &str =
    include_str!("../../../fixtures/mc-app-read-samples-v33/summarizer-running.json");
const GOING: &str =
    include_str!("../../../fixtures/mc-app-read-samples-v33/summarizer-wrapup-running.json");
const FINISHED: &str =
    include_str!("../../../fixtures/mc-app-read-samples-v33/summarizer-wrapup-finished.json");
const PAUSED: &str =
    include_str!("../../../fixtures/mc-app-read-samples-v33/summarizer-paused.json");
const NOTICE: &str =
    include_str!("../../../fixtures/mc-app-read-samples-v33/watch-summarizer-change.json");

const DETAILS: &[u8] =
    include_bytes!("../../../fixtures/phone-commands-v2/02-details-opencode2.json");
const LIST: &[u8] = include_bytes!("../../../fixtures/phone-commands-v3/01-list-opencode2.json");
const WRAPUP: &[u8] =
    include_bytes!("../../../fixtures/phone-commands-v3/06-preview-wrapup-opencode2.json");
/// Magic Context's acceptance of a run. No sample pins what a "Summarize
/// history" run answers besides its outcome, so this one carries no facts.
const SCHEDULED: &[u8] = br#"{"result":{"outcome":"scheduled"}}"#;

/// A sample's reply as Magic Context sends it live, wrapped in `result`.
fn reply(sample: &str) -> Vec<u8> {
    bytes(&json_of(sample)["response"])
}

fn summarizer_section() -> Value {
    json!({"section": "summarizer"})
}

/// The window, the chat's Magic Context reference, and the context watch's
/// channel for the test's notices.
struct Summarizing {
    w: Paired,
    session: SessionRef,
    notice: UnboundedSender<Vec<u8>>,
}

/// A live window on the focused Alfonso's `component`, whose home is read
/// through this computer: Magic Context answers the summarizer section with
/// `first` and the other context sections from their pinned samples.
fn summarizing(component: Component, first: &str) -> Summarizing {
    let mut found = None;
    let w = window_with_recorder(|s, agent, recorder| {
        s.show_pane_alone(agent.to_owned(), component);
        let home = s.data.chat_of(agent).expect("the fleet names a home chat");
        s.data.scene_head(agent, &home);
        s.data
            .apply_context_runner(home.clone(), Ok(Some("broca".into())), None, Instant::now());
        let session = s.data.runners.context_ref(home).expect("a named home");
        // The chat reads as it does on any computer, so its message box,
        // and the line above it, stand.
        recorder
            .reply(
                "session.transcript_page",
                include_str!(
                    "../../../fixtures/phone-reader-broca-renumber-v1/02-after-newest-page.json"
                ),
            )
            .events("session.transcript_watch", Vec::new())
            .events("session.display_watch", Vec::new())
            .events("session.notices_watch", Vec::new());
        recorder
            .reply("session.details", DETAILS)
            .reply("commands.list", LIST)
            .reply("commands.preview", WRAPUP)
            .reply("commands.run", SCHEDULED);
        recorder
            .reply_when(METHOD, summarizer_section(), reply(first))
            .reply_when(
                METHOD,
                json!({"section": "meta"}),
                reply(include_str!(
                    "../../../fixtures/mc-app-read-samples-v18/meta.json"
                )),
            )
            .reply_when(
                METHOD,
                json!({"section": "token_breakdown"}),
                reply(include_str!(
                    "../../../fixtures/mc-app-read-samples-v18/token-breakdown.json"
                )),
            );
        found = Some((session, recorder.live_events("context.watch")));
    });
    let (session, notice) = found.unwrap();
    Summarizing { w, session, notice }
}

impl Summarizing {
    /// Magic Context's summarizer changes to `sample`, and the watch says
    /// the chat changed, naming nothing else, as it does for any change.
    fn change_to(&mut self, sample: &str) {
        let here = self.w.here.clone();
        self.w.until("the context watch open", |_| {
            here.watching_method("context.watch")
        });
        here.replace_reply_when(METHOD, summarizer_section(), &reply(sample));
        let mut notice = json_of(NOTICE)["response"].clone();
        notice["sessions"] = json!([self.session]);
        self.notice
            .send(bytes(&json!({"result": notice})))
            .expect("the watch still takes notices");
    }

    fn reads(&self) -> usize {
        self.w
            .here
            .asked()
            .iter()
            .filter(|asked| asked.method == METHOD && asked.params["section"] == "summarizer")
            .count()
    }
}

#[test]
fn the_context_pane_line_follows_the_watch_from_a_run_to_its_end() {
    let mut s = summarizing(Component::Context, GOING);
    s.w.until("the run's line under the meter", |rt| {
        drawn(rt, "Summarizing history") && drawn(rt, "40 of 70") && drawn(rt, " · run 3")
    });
    assert!(rect_of(&s.w.rt, "context-summarizer").is_some());
    assert_eq!(s.reads(), 1, "the section is read once, not polled");
    s.w.idle();
    assert_eq!(s.reads(), 1, "nothing reads it again without a notice");

    s.change_to(FINISHED);
    s.w.until("the finished run's line", |rt| {
        drawn(rt, "History summarized at ") && drawn(rt, "70 messages")
    });
    assert!(drawn(
        &s.w.rt,
        "The summaries replace them at the next request."
    ));
    assert!(!drawn(&s.w.rt, "40 of 70"));
    assert_eq!(s.reads(), 2);

    s.change_to(IDLE);
    s.w.until("no line once nothing goes on", |rt| {
        rect_of(rt, "context-summarizer").is_none()
    });
}

/// Summarizing on its own has no total: the line says how many messages wait.
#[test]
fn the_context_pane_counts_what_waits_while_summarizing_on_its_own() {
    let mut s = summarizing(Component::Context, BACKGROUND);
    s.w.until("the line with what waits", |rt| {
        drawn(rt, "Summarizing history") && drawn(rt, "30 waiting")
    });
    assert!(!drawn(&s.w.rt, " of "));
}

#[test]
fn the_chat_line_stands_while_paused_and_goes_when_the_run_ends() {
    let mut s = summarizing(Component::Chat, PAUSED);
    // A paused "Summarize history" run says when Magic Context tries again;
    // the line changes only when Magic Context says the summarizer runs. The
    // message box has room for a few words, and the whole sentence is what a
    // screen reader hears.
    s.w.until("the chat's quiet line", |rt| {
        drawn(rt, "Summarizing failed · tries again at ")
    });
    assert!(spoken(&s.w.rt).is_some_and(|label| {
        label.starts_with("Summarizing older messages paused after a failed run · tries again at ")
    }));

    s.change_to(GOING);
    s.w.until("the running line", |rt| drawn(rt, "Summarizing · 40 of 70"));
    assert_eq!(
        spoken(&s.w.rt).as_deref(),
        Some("Magic Context is summarizing older messages · 40 of 70")
    );
    s.change_to(FINISHED);
    s.w.until("the line gone with the run", |rt| {
        rect_of(rt, "chat-summarizer").is_none()
    });
    assert!(!drawn(&s.w.rt, "Summarizing · "));
}

/// What a screen reader hears for the summarizer's line in the message box.
fn spoken(rt: &rune::Runtime<crate::state::App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some("chat-summarizer"))
        .and_then(|element| element.label)
}

/// Opens "Summarize history" on the focused Alfonso's chat once the chat
/// has been read and its commands are known, and waits until the sheet can
/// run: a change to the chat after it opened would read the preview again.
fn open_summarize_history(w: &mut Paired) {
    w.rt.window_focus(true);
    let home = w.rt.state.data.chat_of(&w.agent).unwrap();
    w.until("the chat read", |rt| {
        rt.state
            .data
            .transcripts
            .of(&home)
            .is_some_and(|chat| !chat.messages.is_empty())
    });
    w.idle();
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w.until("the chat's commands", |rt| {
        crate::source::command_reads::known(&rt.state, &home).is_some()
    });
    let agent = w.agent.clone();
    w.rt.update(|s, _| {
        assert!(crate::dialog::command_sheet::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &home,
            "magic-context",
            "wrapup",
            &agent,
            None
        ));
    });
    w.until("the sheet's preview, ready to run", |rt| {
        drawn(rt, "To summarize")
            && crate::dialog::command_sheet::hold_operation(&rt.state, crate::state::FIRST)
                .is_some()
    });
}

#[test]
fn the_sheet_shows_how_far_its_run_has_got_in_place_of_done() {
    let done = commands::outcome_words("scheduled");
    let mut s = summarizing(Component::Chat, IDLE);
    open_summarize_history(&mut s.w);
    let session = s.session.clone();
    s.w.until("the idle summarizer read", |rt| {
        rt.state.data.summarizer(&session).is_some()
    });
    assert!(!drawn(&s.w.rt, rules_words::ALREADY));
    // Before a run, the foot is as for any command: Escape cancels.
    assert!(top_of(&s.w.rt, "Cancel").is_some());
    assert!(rect_of(&s.w.rt, KEEPS_GOING_NOTE).is_none());
    // Summarize history runs only after a full hold.
    let [x, y, w, h] = rect_of(&s.w.rt, crate::dialog::command_sheet::RUN).expect("the run button");
    let (x, y) = (x + w / 2., y + h / 2.);
    s.w.rt.pointer_move(x, y);
    s.w.rt.pointer_down(x, y);
    s.w.rt.frame(0.);
    assert!(
        s.w.rt.state.windows.first().holds.is_holding(),
        "the press started no hold: window active {}, gate looks only {}",
        *s.w.rt.state.windows.first().window_active,
        s.w.rt.state.windows.first().gate.looks_only()
    );
    settle(&mut s.w.rt, 3);
    s.w.rt.frame(3.2);
    settle(&mut s.w.rt, 3);
    s.w.rt.pointer_up(x, y);
    s.w.rt.frame(0.);
    s.w.until("the run sent", |rt| {
        !rt.state.data.commands.all.attempts.is_empty()
    });
    // Magic Context accepted the run; its summarizer has not said so yet.
    s.w.until("the accepted run", |rt| drawn(rt, done));

    s.change_to(GOING);
    s.w.until("the run's progress", |rt| {
        drawn(rt, "Summarizing 70 messages") && drawn(rt, "40 of 70")
    });
    assert!(!drawn(&s.w.rt, done), "the sheet still says Done");
    assert!(drawn(&s.w.rt, "Run 3. Magic Context writes the summaries"));
    // Escape only closes the sheet now, and the foot's end says the run
    // goes on without it; the body no longer carries that line.
    assert!(top_of(&s.w.rt, "Close").is_some());
    assert!(top_of(&s.w.rt, "Cancel").is_none());
    let [_, foot_y, _, foot_h] = rect_of(&s.w.rt, crate::dialog::FOOT).expect("the foot");
    let [_, note_y, _, _] = rect_of(&s.w.rt, KEEPS_GOING_NOTE).expect("the foot's note");
    assert!((foot_y..foot_y + foot_h).contains(&note_y));
    assert!(rect_of(&s.w.rt, "command-footer-hint").is_none());

    s.change_to(FINISHED);
    s.w.until("the finished run", |rt| {
        drawn(rt, "History summarized: 70 messages") && drawn(rt, "2 runs")
    });
    assert!(!drawn(&s.w.rt, rules::KEEPS_GOING));
    assert!(top_of(&s.w.rt, "Close").is_some());
    assert!(matches!(
        *s.w.rt.state.windows.first().dialog,
        Some(Dialog::CommandSheet(_))
    ));
}

#[test]
fn the_sheet_says_a_run_joins_the_summarizing_already_going_on() {
    let mut s = summarizing(Component::Chat, BACKGROUND);
    open_summarize_history(&mut s.w);
    s.w.until("the notice before Run", |rt| {
        drawn(rt, rules_words::ALREADY) && drawn(rt, rules_words::JOINS)
    });
    assert!(top_of(&s.w.rt, "Cancel").is_some());
    s.change_to(IDLE);
    s.w.until("the notice gone with the summarizing", |rt| {
        !drawn(rt, rules_words::ALREADY)
    });
}
