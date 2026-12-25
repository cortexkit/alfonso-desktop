use std::time::Instant;

use alfonso_core::views::Component;
use alfonso_core::wire::{
    consent::{self, Card, Update},
    transcript::Key,
};
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

use super::*;
use crate::{
    source::reach::fake::Recorder,
    state::{App, Options, WindowId},
};

const AGENT: &str = "agent-a";
const PAIRED: &str = "11111111111111111111111111111111";
const OTHER: &str = "22222222222222222222222222222222";
const NOW: i64 = 20_000;
const SECOND: &str = "waiting-jobs-second-window";

fn recording() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../fixtures/awaited-work-approvals-v1.1/watch.json"
    ))
    .unwrap()
}

fn frame(n: usize) -> Vec<u8> {
    let mut frame = recording()["frames"][n - 1].clone();
    if n == 2 {
        // The recording uses a placeholder module. Keep its recorded job
        // and card IDs, and name Voice and Media as the live watch would.
        frame["rows"][0]["job"]["module"] = json!(Op::ColliculusResult.module());
    }
    serde_json::to_vec(&frame).unwrap()
}

fn card() -> Card {
    let (cards, next, errors) = consent::page(include_bytes!(
        "../../../fixtures/awaited-work-media-v1/phone-list-reply.json"
    ))
    .unwrap();
    assert!(next.is_none() && errors.is_empty());
    let [card]: [Card; 1] = cards.try_into().unwrap();
    card
}

fn chat() -> Key {
    ("opencode".into(), "main-a".into())
}

fn app(here: &Arc<Recorder>) -> App {
    let mut app = App::with_config(
        Options {
            sample: true,
            ..Default::default()
        },
        None,
        true,
    );
    app.pin_sample_time(NOW);
    app.model.agents[0].id = AGENT.into();
    app.show_alone(AGENT.into());
    let window = app.windows.first_id();
    window_visible(&mut app, window);
    let live = Live::for_avatar_benchmark(Arc::new(|| {}));
    live.stand_in_here(here.conn("test-transport-for-this-computer"));
    *app.live = Some(live);
    app
}

fn window_visible(app: &mut App, window: WindowId) {
    let now = crate::gate::now(app);
    let window = app.windows.get_mut(window);
    *window.gate = alfonso_core::gate::Gate::settled(now);
    window.on_screen = true;
}

fn home(app: &mut App, agent: &str) {
    app.data.residences.rows.insert(
        agent.into(),
        serde_json::from_value(json!({
            "agentId": agent, "activity": "idle",
            "residence": {"harness": "opencode", "session": "main-a", "state": "active"}
        }))
        .unwrap(),
    );
}

fn pair(app: &mut App, computer: &Arc<Recorder>, other: &Arc<Recorder>) {
    // Keep consent open; the paired list's settled snapshot is supplied
    // separately, and the watch should not replace it with a refusal.
    computer.events(Op::ConsentWatch.name(), vec![]);
    other.events(Op::ConsentWatch.name(), vec![]);
    app.data.links.stand_in(
        &[(PAIRED, "filing-box"), (OTHER, "another-box")],
        [
            (PAIRED.into(), Some(computer.link())),
            (OTHER.into(), Some(other.link())),
        ],
    );
    Shown::peek(&app.live)
        .as_ref()
        .unwrap()
        .follow_computers(&mut app.data);
}

fn step(app: &mut App) -> bool {
    Shown::peek(&app.live)
        .as_ref()
        .unwrap()
        .take(&mut app.data, &mut app.chat_files)
        | app.poll_media_approvals()
}

fn until(app: &mut App, message: &str, ready: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        step(app);
        if ready(app) {
            return;
        }
        assert!(Instant::now() < deadline, "{message}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn held(app: &App) -> &Held {
    Shown::peek(&app.data.media_approvals)
}

fn asks(computer: &Recorder, expected: usize) {
    let request = &recording()["request"];
    let asks: Vec<_> = computer
        .asked()
        .into_iter()
        .filter(|asked| asked.method == request["method"])
        .collect();
    assert_eq!(asks.len(), expected, "{asks:?}");
    for asked in asks {
        assert!(asked.watch && !asked.write);
        assert_eq!(asked.params, request["params"]);
    }
}

type Press = (Computer, Opening, awaited::Request);

fn links(app: &App, agent: &str, key: &Key) -> Vec<Press> {
    held(app)
        .snapshots
        .iter()
        .filter(|(_, s)| s.opening.is_live())
        .flat_map(|(at, s)| {
            s.jobs
                .media(at.as_deref(), agent, key, &app.data.approvals, NOW)
                .into_iter()
                .map(|request| (at.clone(), s.opening.clone(), request))
        })
        .collect()
}

fn press(app: &App, at: Computer) -> Press {
    let [link]: [Press; 1] = links(app, AGENT, &chat()).try_into().unwrap();
    assert_eq!(link.0, at);
    assert_eq!(link.2.card, "el_sample_spending_01");
    assert_eq!(link.2.task, "voice-media-job");
    link
}

fn wait_for_link(app: &mut App, at: Computer) {
    until(app, "the pinned job and card did not join", |app| {
        links(app, AGENT, &chat()).len() == 1
    });
    press(app, at);
}

fn send_waiting(send: &tokio::sync::mpsc::UnboundedSender<Vec<u8>>) {
    send.send(frame(1)).unwrap();
    send.send(frame(2)).unwrap();
}

fn show_waiting_on(app: &mut App, computer: Option<&str>) {
    let mut stream = awaited::Stream::default();
    stream.frame(&frame(1)).unwrap();
    let (jobs, _) = stream.frame(&frame(2)).unwrap();
    app.data.media_approvals.snapshots.insert(
        computer.map(str::to_owned),
        Snapshot {
            opening: Opening(Arc::new(AtomicBool::new(true))),
            jobs: Arc::new(jobs),
        },
    );
    let update = Update::All(vec![card()]);
    if let Some(computer) = computer {
        app.data.scene_paired(computer);
        app.data.test_approvals_there(computer, update);
    } else {
        app.data.apply_approval(update);
    }
    app.model.asks = vec![alfonso_core::live::tests_approval(&card())];
}

fn show_waiting(app: &mut App) {
    show_waiting_on(app, None);
}

fn chat_window() -> rune::Runtime<App> {
    crate::screen_tests::window_starting((1728., 1080.), |app| {
        app.pin_sample_time(NOW);
        app.model.agents[0].id = AGENT.into();
        app.show_alone(AGENT.into());
        home(app, AGENT);
        // `home` sets the harness and session ID, not the chat's rows.
        // Load one page and leave it unchanged as the card comes in.
        let page = alfonso_core::wire::transcript::page(include_bytes!(
            "../../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json"
        ))
        .unwrap();
        assert!(!page.messages.is_empty());
        let chat = crate::chat::pane::Chat::from_messages(
            &page.messages,
            &app.agent(AGENT).unwrap().name,
            crate::chat::levels::Level::Conversation,
            app.zone(),
        );
        app.chats.insert(AGENT.into(), chat);
    })
}

fn button(rt: &rune::Runtime<App>) -> Option<[f32; 4]> {
    rt.elements()
        .iter()
        .find(|e| {
            !e.exiting
                && e.label
                    .as_deref()
                    .is_some_and(|s| s.starts_with("View request: "))
        })
        .map(|e| e.rect)
}

#[test]
fn view_request_follows_a_fresh_card_even_when_no_message_changed() {
    use crate::dialog::Dialog;
    use crate::screen_tests::{click, settle};
    let mut rt = chat_window();
    settle(&mut rt, 4);
    assert!(button(&rt).is_none());
    crate::gate::take_authorized();
    rt.update(|s, _| show_waiting(s));
    settle(&mut rt, 4);
    assert_eq!(rt.state.data.media_links(AGENT, NOW).len(), 1);
    let [x, y, w, h] = button(&rt).expect("waiting job at end of the chat");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.update(|s, _| show_waiting(s));
    settle(&mut rt, 3);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "old press reached a new opening"
    );
    rt.update(|s, _| {
        s.data.apply_approval(Update::All(Vec::new()));
    });
    settle(&mut rt, 3);
    assert!(
        button(&rt).is_none(),
        "a closed approval still has a chat button"
    );
    rt.update(|s, _| show_waiting(s));
    settle(&mut rt, 3);
    let rect = button(&rt).unwrap();
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.id == card().id)
    );
    assert!(
        crate::gate::take_authorized().is_empty(),
        "viewing a request must not approve it"
    );
}

#[test]
fn the_chat_and_the_bar_open_the_same_paired_request_without_authorizing_an_answer() {
    use crate::dialog::Dialog;
    use crate::screen_tests::{click, rect_of, settle};
    for from_chat in [false, true] {
        let mut rt = chat_window();
        rt.update(|s, _| show_waiting_on(s, Some(PAIRED)));
        settle(&mut rt, 4);
        let _ = crate::gate::take_authorized();
        let rect = if from_chat {
            button(&rt).expect("waiting job at end of the chat")
        } else {
            let trigger = rect_of(&rt, crate::approvals_panel::TRIGGER).unwrap();
            click(&mut rt, trigger);
            settle(&mut rt, 3);
            rect_of(&rt, &format!("approval-ask-{}", card().id)).unwrap()
        };
        click(&mut rt, rect);
        settle(&mut rt, 3);
        let Some(Dialog::Ask(opened)) = &*rt.state.windows.first().dialog else {
            panic!("the request did not open: from chat = {from_chat}");
        };
        assert_eq!(opened.id, card().id);
        assert_eq!(
            rt.state.data.approvals.computer_of(&opened.id),
            Some(PAIRED)
        );
        assert!(crate::gate::take_authorized().is_empty());
    }
}

#[test]
fn two_windows_share_the_filing_computers_watch_until_the_last_chat_hides() {
    let here = Recorder::new();
    let paired = Recorder::new();
    let other = Recorder::new();
    let frames = paired.live_events(Op::CoreAwaitedApprovalsWatch.name());
    let mut app = app(&here);
    pair(&mut app, &paired, &other);
    app.data
        .test_approvals_there(PAIRED, Update::All(vec![card()]));
    assert!(
        !app.poll_media_approvals(),
        "the card arrived before its chat"
    );
    assert!(held(&app).tasks.is_empty());

    home(&mut app, AGENT);
    app.open_test_window(SECOND);
    let second = app.windows.id_of(Some(SECOND));
    window_visible(&mut app, second);
    send_waiting(&frames);
    wait_for_link(&mut app, Some(PAIRED.into()));
    let saved = press(&app, Some(PAIRED.into()));
    asks(&paired, 1);
    asks(&here, 0);
    asks(&other, 0);

    let version = Shown::version(&app.data.media_approvals);
    let first = app.windows.first_id();
    app.windows.get_mut(first).on_screen = false;
    assert!(!app.poll_media_approvals());
    assert_eq!(version, Shown::version(&app.data.media_approvals));
    assert_eq!(saved, press(&app, Some(PAIRED.into())));

    // Queue a valid frame from the closing watch before its last window goes.
    let at = Some(PAIRED.into());
    let serial = held(&app).tasks[&at].serial;
    let mut stream = awaited::Stream::default();
    stream.frame(&frame(1)).unwrap();
    let (jobs, _) = stream.frame(&frame(2)).unwrap();
    Shown::quiet(&mut app.data.media_approvals)
        .inbox
        .push(Arrival {
            serial,
            computer: at,
            snapshot: Some(Snapshot {
                opening: saved.1.clone(),
                jobs: Arc::new(jobs),
            }),
        });
    crate::placement::forget_window(&mut app, Some(SECOND));
    assert!(held(&app).snapshots.is_empty());
    assert!(!saved.1.is_live());
    until(&mut app, "the paired watch did not cancel", |_| {
        frames.is_closed()
    });
    asks(&paired, 1);
}

#[test]
fn local_watch_rejects_an_old_press_after_reconnect_with_equal_cards_and_jobs() {
    let here = Recorder::new();
    let frames = here.live_events(Op::CoreAwaitedApprovalsWatch.name());
    let mut app = app(&here);
    home(&mut app, AGENT);
    app.data.apply_approval(Update::All(vec![]));
    assert!(
        !app.poll_media_approvals(),
        "an ordinary chat is not enough"
    );
    assert!(held(&app).tasks.is_empty());
    app.data.apply_approval(Update::All(vec![card()]));
    send_waiting(&frames);
    wait_for_link(&mut app, None);
    let saved = press(&app, None);
    assert!(links(&app, AGENT, &("opencode".into(), "another-session".into())).is_empty());
    assert!(links(&app, "different-agent", &chat()).is_empty());
    asks(&here, 1);

    crate::source::connection::connection_changed(&mut app.data, ConnectionState::Dropped);
    assert!(held(&app).snapshots.is_empty());
    assert!(!saved.1.is_live());
    until(&mut app, "the local watch did not cancel", |_| {
        frames.is_closed()
    });
    assert!(held(&app).tasks.is_empty());
    asks(&here, 1);

    let reopened = here.live_events(Op::CoreAwaitedApprovalsWatch.name());
    crate::source::connection::connection_changed(
        &mut app.data,
        ConnectionState::Restored { epoch: 2 },
    );
    send_waiting(&reopened);
    wait_for_link(&mut app, None);
    let current = press(&app, None);
    assert_eq!(current.2, saved.2);
    assert_ne!(current.1, saved.1);
    assert!(!links(&app, AGENT, &chat()).contains(&saved));
    asks(&here, 2);

    app.data.apply_approval(Update::Removed(current.2.card));
    assert!(app.poll_media_approvals());
    assert!(held(&app).snapshots.is_empty());
    until(
        &mut app,
        "removing the card did not cancel the watch",
        |_| reopened.is_closed(),
    );
    let back = here.live_events(Op::CoreAwaitedApprovalsWatch.name());
    app.data.apply_approval(Update::All(vec![card()]));
    send_waiting(&back);
    wait_for_link(&mut app, None);
    assert_ne!(
        press(&app, None).1,
        current.1,
        "demand off and on is a new opening"
    );
    asks(&here, 3);
}

#[test]
fn a_replaced_paired_binding_cancels_the_old_watch_and_rejects_its_frames() {
    let here = Recorder::new();
    let old = Recorder::new();
    let new = Recorder::new();
    let other = Recorder::new();
    let frames = old.live_events(Op::CoreAwaitedApprovalsWatch.name());
    let reopened = new.live_events(Op::CoreAwaitedApprovalsWatch.name());
    let mut app = app(&here);
    pair(&mut app, &old, &other);
    home(&mut app, AGENT);
    app.data
        .test_approvals_there(PAIRED, Update::All(vec![card()]));
    send_waiting(&frames);
    let at = Some(PAIRED.into());
    wait_for_link(&mut app, at.clone());
    let saved = press(&app, at.clone());
    let serial = held(&app).tasks[&at].serial;
    let mut received: Value = serde_json::from_slice(&frame(2)).unwrap();
    received["seq"] = json!(3);
    let _ = frames.send(serde_json::to_vec(&received).unwrap());

    pair(&mut app, &new, &other);
    assert!(held(&app).snapshots.is_empty());
    assert!(!saved.1.is_live());
    send_waiting(&reopened);
    wait_for_link(&mut app, at.clone());
    let current = press(&app, at.clone());
    assert_eq!(current.2, saved.2);
    assert_ne!(current.1, saved.1);
    // Even an arrival already forwarded from the old binding cannot clear
    // the replacement watch's jobs.
    Shown::quiet(&mut app.data.media_approvals)
        .inbox
        .push(Arrival {
            serial,
            computer: at.clone(),
            snapshot: None,
        });
    assert!(!app.poll_media_approvals());
    assert_eq!(current, press(&app, at));
    until(&mut app, "the replaced link's watch did not cancel", |_| {
        frames.is_closed()
    });
    asks(&old, 1);
    asks(&new, 1);
    asks(&here, 0);
    asks(&other, 0);
}

#[test]
fn sequence_gap_malformed_snapshot_and_clean_end_all_clear_and_reopen() {
    let here = Recorder::new();
    let mut frames = here.live_events(Op::CoreAwaitedApprovalsWatch.name());
    let mut app = app(&here);
    home(&mut app, AGENT);
    app.data.apply_approval(Update::All(vec![card()]));
    send_waiting(&frames);
    wait_for_link(&mut app, None);

    let mut gap = recording()["frames"][2].clone();
    gap["seq"] = json!(4);
    for (index, bad) in [
        Some(serde_json::to_vec(&gap).unwrap()),
        Some(b"{".to_vec()),
        None,
    ]
    .into_iter()
    .enumerate()
    {
        let saved = press(&app, None);
        let reopened = here.live_events(Op::CoreAwaitedApprovalsWatch.name());
        if let Some(bytes) = bad {
            frames.send(bytes).unwrap();
        }
        drop(frames);
        until(&mut app, "the ended opening still held jobs", |app| {
            held(app).snapshots.is_empty()
        });
        assert!(!saved.1.is_live());
        asks(&here, index + 1);
        send_waiting(&reopened);
        wait_for_link(&mut app, None);
        let current = press(&app, None);
        assert_eq!(current.2, saved.2);
        assert_ne!(current.1, saved.1);
        asks(&here, index + 2);
        frames = reopened;
    }
}

#[test]
fn neither_a_worker_reader_nor_the_cards_filer_demands_the_watch() {
    let here = Recorder::new();
    let mut app = app(&here);
    home(&mut app, AGENT);
    assert!(
        !app.poll_media_approvals(),
        "a visible chat alone does not demand jobs"
    );
    assert!(held(&app).tasks.is_empty());

    let mut orphan = card();
    assert_ne!(orphan.agent.as_deref(), Some(AGENT));
    // Even a visible chat under the filer cannot stand in for the Alfonso
    // named in the spending scope.
    let filer = orphan
        .subject
        .clone()
        .expect("the pinned card labels its filer");
    app.model.agents[1].id = filer.clone();
    app.show_alone(filer.clone());
    home(&mut app, &filer);
    app.data.apply_approval(Update::All(vec![orphan.clone()]));
    assert!(!app.poll_media_approvals());
    assert!(held(&app).tasks.is_empty());

    app.show_alone(AGENT.into());
    orphan.spend_scope.as_mut().unwrap().agent_id = None;
    app.data.apply_approval(Update::All(vec![orphan]));
    assert!(
        !app.poll_media_approvals(),
        "an orphaned card is not enough"
    );
    assert!(held(&app).tasks.is_empty());

    app.show_pane_alone(AGENT.into(), Component::Work);
    let first = app.windows.first_id();
    let worker = serde_json::from_value(json!({
        "id": "worker-1", "type": "Mason", "title": "Review the draft", "state": "running",
        "session": {"runner": "broca", "harness": "broca", "session": "worker-a"}
    }))
    .unwrap();
    assert!(crate::dialog::work::open(&mut app, first, AGENT, &worker));
    assert!(app.shown_chats(first).iter().any(|(subject, _)| {
        matches!(subject, crate::chat::subject::Subject::Work { agent, .. } if agent == AGENT)
    }));
    assert!(!app.poll_media_approvals());
    app.data.apply_approval(Update::All(vec![card()]));
    assert!(
        !app.poll_media_approvals(),
        "the worker reader is not the Alfonso's chat"
    );
    assert!(held(&app).tasks.is_empty());
    asks(&here, 0);
}

#[test]
fn an_identical_snapshot_does_not_publish_and_a_late_refusal_ends_the_opening() {
    use alfonso_core::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};
    use std::sync::Mutex;

    struct Refuses;
    impl PairedLink for Refuses {
        fn call(
            &self,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            panic!("the job watch is not a one-off read")
        }

        fn watch(
            &self,
            _: &'static str,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            let mut duplicate: Value = serde_json::from_slice(&frame(2)).unwrap();
            duplicate["seq"] = json!(3);
            Box::pin(async move {
                Ok(Box::new(Frames(
                    [frame(1), frame(2), serde_json::to_vec(&duplicate).unwrap()].into_iter(),
                )) as Box<dyn PairedStream>)
            })
        }
    }

    struct Frames(std::array::IntoIter<Vec<u8>, 3>);
    impl PairedStream for Frames {
        fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
            Box::pin(std::future::ready(self.0.next().map(Some).ok_or_else(
                || PairedError::Refused {
                    code: "not-shared".into(),
                    message: "unshared route refused".into(),
                    detail: None,
                },
            )))
        }
    }

    let seen = Mutex::new(Vec::new());
    let conn = Conn::Paired {
        fingerprint: PAIRED.into(),
        name: None,
        link: Arc::new(Refuses),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let result = runtime.block_on(one_opening(&conn, &|snapshot| {
        seen.lock().unwrap().push(snapshot);
        true
    }));
    assert_eq!(result, Some((Err("watch refused"), true)));
    let arrivals = seen.into_inner().unwrap();
    let [Some(empty), Some(full), None] = arrivals.as_slice() else {
        panic!("expected only the empty snapshot, the changed snapshot, and invalidation")
    };
    assert_eq!(empty.opening, full.opening);
    assert!(!full.opening.is_live());
}
