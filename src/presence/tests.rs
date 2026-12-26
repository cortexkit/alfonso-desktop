use super::*;
use alfonso_core::wire::presence::State;

fn recorded(out: &mut Vec<Report>, report: Report) -> SendReport {
    out.push(report);
    let (send, recv) = std::sync::mpsc::channel();
    send.send(Ok(())).unwrap();
    recv
}

fn away(seconds: u64) -> Computer {
    Computer {
        locked: None,
        idle_for: Some(Duration::from_secs(seconds)),
    }
}

/// A look at the state of the app whose computer is watched by the test:
/// what it sends on `looks` is what a look found.
struct Watched {
    look: Look,
    looks: Option<UnboundedSender<Computer>>,
    due: Due,
    start: Instant,
    reports: Vec<Report>,
}

impl Watched {
    fn new() -> Self {
        Self {
            look: Look::default(),
            looks: None,
            due: Due::default(),
            start: Instant::now(),
            reports: Vec::new(),
        }
    }

    fn at(&self, seconds: u64) -> Instant {
        self.start + Duration::from_secs(seconds)
    }

    fn poll(&mut self, seconds: u64, active: bool) {
        let at = self.at(seconds);
        let (looks, held, reports) = (&mut self.looks, &mut self.due, &mut self.reports);
        self.look.poll(
            at,
            active,
            vec!["agent_one".into()],
            |send, due| {
                assert!(looks.replace(send).is_none(), "one watch is enough");
                *held = due;
            },
            |report| Some(recorded(reports, report)),
        );
    }

    fn found(&self, computer: Computer) {
        self.looks.as_ref().unwrap().send(computer).unwrap();
    }

    fn states(&self) -> Vec<State> {
        self.reports.iter().map(|report| report.state).collect()
    }
}

#[test]
fn presence_reports_each_look_that_differs_and_when_the_window_loses_focus() {
    let mut watched = Watched::new();
    watched.poll(0, true);
    assert!(watched.reports.is_empty(), "nothing is known yet");
    watched.found(Computer::default());
    watched.poll(1, true);
    assert_eq!(watched.states(), [State::Active]);
    watched.poll(2, true);
    watched.poll(10, false);
    watched.poll(11, false);
    assert_eq!(watched.states(), [State::Active, State::Background]);
    assert_eq!(watched.reports[0].focus, ["agent_one"]);
    assert!(watched.reports[0].shows_inline.is_empty());
    assert!(watched.reports[1].focus.is_empty());
    watched.found(away(120));
    watched.poll(12, false);
    assert_eq!(watched.states().last(), Some(&State::Idle));
}

/// The same report goes again before the last one lapses, and the task that
/// watches the computer is told when, so that it wakes the app for it.
#[test]
fn presence_tells_the_watch_when_the_same_report_is_due_again() {
    let mut watched = Watched::new();
    watched.poll(0, true);
    assert_eq!(*hold(&watched.due), None, "there is no report yet");
    watched.found(Computer::default());
    watched.poll(1, true);
    assert_eq!(*hold(&watched.due), None, "the report is on its way");
    watched.poll(2, true);
    assert_eq!(*hold(&watched.due), Some(watched.at(31)));
    watched.poll(30, true);
    assert_eq!(watched.reports.len(), 1);
    watched.poll(32, true);
    assert_eq!(watched.reports.len(), 2);
}

#[test]
fn a_look_wakes_the_app_only_for_a_difference_or_a_report_that_is_due() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let (reads, wakes) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (send, mut looks) = unbounded_channel();
    let due = Due::default();
    let window = std::thread::current().id();
    let read = {
        let reads = reads.clone();
        move || {
            assert_ne!(std::thread::current().id(), window, "read on this thread");
            // At the computer for ten looks, and away from then on.
            let read = reads.fetch_add(1, SeqCst);
            away(if read < 10 { read as u64 } else { 200 })
        }
    };
    let woken = wakes.clone();
    let every = Duration::from_millis(1);
    let watch = watch(every, read, send, due.clone(), move || {
        woken.fetch_add(1, SeqCst);
    });
    let task = runtime.spawn(watch);
    let run = |done: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(10);
        runtime.block_on(async {
            while !done() {
                assert!(Instant::now() < end, "the watch stands still");
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        });
    };
    run(&|| reads.load(SeqCst) >= 9);
    assert_eq!(wakes.load(SeqCst), 1, "only the first look woke the app");
    run(&|| reads.load(SeqCst) >= 30);
    assert_eq!(wakes.load(SeqCst), 2, "the person went away once");
    let states = [looks.try_recv(), looks.try_recv()].map(|look| look.unwrap().state());
    assert_eq!(states, [State::Active, State::Idle]);
    assert!(looks.try_recv().is_err());

    *hold(&due) = Some(Instant::now());
    let so_far = reads.load(SeqCst);
    run(&|| reads.load(SeqCst) >= so_far + 20);
    assert_eq!(wakes.load(SeqCst), 3, "a report due wakes the app once");

    drop(looks);
    run(&|| task.is_finished());
}

#[test]
fn presence_names_only_drawn_alfonso_chats_and_claims_no_incomplete_inline_kinds() {
    let mut rt = crate::screen_tests::window();
    let agent = rt.state.model.agents[0].id.clone();
    *rt.state.windows.first_mut().window_active = true;
    assert!(rt.state.chats.contains_key(&agent));
    let key = ("broca".into(), "session".into());
    let drawn = rt.state.presence_chats(
        crate::state::FIRST,
        &[
            (Subject::Alfonso(agent.clone()), key.clone()),
            (Subject::Alfonso("agent_not_in_the_fleet".into()), key),
        ],
    );
    let mut look = Look::default();
    let mut reports = Vec::new();
    look.poll(
        Instant::now(),
        true,
        drawn,
        |looks, _| looks.send(Computer::default()).unwrap(),
        |report| Some(recorded(&mut reports, report)),
    );
    assert_eq!(reports[0].focus, [agent]);
    assert!(reports[0].shows_inline.is_empty());
    assert!(reports[0].params().get("shows_inline").is_none());
}

/// A call dialog shows one call, not its chat's new messages: a chat that
/// only an open call shows counts as shown, so it is read, but it is not
/// reported as an open chat.
#[test]
fn a_chat_only_an_open_call_shows_is_not_reported_open() {
    use alfonso_core::{panes::call_dialog::CallId, wire::transcript::Message};

    let mut rt = crate::screen_tests::window_of((1400., 1000.));
    rt.update(|s, tx| {
        let agent = s.model.agents[0].id.clone();
        s.show_pane_alone(agent.clone(), crate::views::Component::Board);
        let home = serde_json::from_value(serde_json::json!({
            "agentId": agent, "activity": "idle",
            "residence": {"harness": "broca", "session": "presence-call", "state": "active"},
        }))
        .unwrap();
        s.data.residences.rows.insert(agent.clone(), home);
        let key = s.data.chat_of(&agent).unwrap();
        let message: Message = serde_json::from_value(serde_json::json!({
            "messageId": "m1", "ordinal": 1, "role": "assistant",
            "parts": [{"type": "tool", "tool": "read", "status": "completed",
                "input": {"path": "north.csv"}}],
        }))
        .unwrap();
        s.data.hold_messages(&key, &[message]);
        *s.windows.first_mut().window_active = true;
        assert!(
            s.chats.contains_key(&agent),
            "the window holds the chat, which presence names when it is shown"
        );
        let call = CallId {
            message: "m1".into(),
            part: 0,
        };
        assert!(crate::dialog::call::reopen_stored(s, &key, &call, tx));
        let shown = s.shown_chats(crate::state::FIRST);
        assert!(
            shown.iter().any(|(subject, chat)| *chat == key
                && matches!(subject, Subject::Alfonso(id) if *id == agent)),
            "the open call's chat counts as shown"
        );
        assert!(
            !s.presence_chats(crate::state::FIRST, &shown)
                .contains(&agent),
            "a chat only an open call shows was reported open"
        );
    });
}

/// A window a script drives, or one drawn for a picture, holds no look, so
/// nothing watches the computer or reports for it.
#[test]
fn only_a_live_window_looks_at_the_computer() {
    use crate::instance::Run;

    let looks = |run: Run| run.desktop(Look::default).is_some();
    assert!(looks(Run::classify(false, false, false, false, false)));
    assert!(!looks(Run::classify(false, true, false, false, false)));
    assert!(!looks(Run::classify(false, false, true, false, false)));

    let mut rt = crate::screen_tests::window();
    assert!(rt.state.presence.is_none());
    rt.update(|s, _| s.poll_presence());
    assert!(rt.state.presence.is_none());
}

/// A page that takes the whole window hides the chat, so an alert for it isn't
/// held back.
#[test]
fn presence_names_no_chat_behind_a_page_that_takes_the_window() {
    let mut rt = crate::screen_tests::window();
    let agent = rt.state.model.agents[0].id.clone();
    *rt.state.windows.first_mut().window_active = true;
    let shown = [(
        Subject::Alfonso(agent.clone()),
        ("broca".into(), "session".into()),
    )];
    let named = |s: &App| s.presence_chats(crate::state::FIRST, &shown);
    assert_eq!(named(&rt.state), [agent]);
    rt.update(|s, _| {
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 1,
            ready: 1,
        };
        *s.data.copy_refused = Some(alfonso_core::wire::copy_refused::Refusal::read(""));
    });
    assert!(named(&rt.state).is_empty());
}
