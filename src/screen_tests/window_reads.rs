//! What the poll reads follows every open window. Each window adds what it
//! shows, worked out from its own stored state, so a window that draws no
//! frame of its own still gets its reads, frames that alternate between
//! windows start and stop nothing, and closing a window ends only the reads
//! no other window wants.

use std::{cell::RefCell, rc::Rc};

use alfonso_core::{
    chat_levels::{Detail, Level},
    magic_context::place::TITLE,
    views::Node,
    wire::{Op, commands::AppPreviewRequest},
};
use rune::Runtime;
use serde_json::Value;

use super::window_draws::{in_window, two_windows};
use crate::{
    source::magic_context as source,
    state::{App, WindowId},
    views::{Component, NodeView as _},
};

/// The main window. A headless run has no window key, so a handler there
/// names its window `None`.
const A: Option<&str> = None;

/// Every Magic Context call sent, by operation and parameters.
type Sent = Rc<RefCell<Vec<(Op, Value)>>>;

/// Frames in the main window only, as when the other window rests.
fn frames_in_a(rt: &mut Runtime<App>) {
    crate::screen_tests::settle(rt, 3);
}

/// Frames in the shared window `key` only.
fn frames_in(rt: &mut Runtime<App>, key: &str) {
    rt.with_window(key, |window| crate::screen_tests::settle(window, 3))
        .unwrap_or_else(|| panic!("no window {key:?} is open"));
}

/// Two windows whose Magic Context calls are answered from the recorded
/// samples and kept. The first Alfonso works in the sample project.
fn recorded_windows() -> (Runtime<App>, String, Sent) {
    let (mut rt, b) = two_windows();
    let sent = Sent::default();
    let out = sent.clone();
    rt.update(move |s, _| {
        source::record_window(
            s,
            Box::new(move |op, params| {
                out.borrow_mut().push((op, params.clone()));
                source::recorded_call(op, &params)
            }),
        );
        s.model.agents[0].project_id = Some("pj-atlas".into());
    });
    (rt, b, sent)
}

/// Puts a Memories pane on the first Alfonso's project alone on the page
/// the window `key` shows.
fn show_memories_pane(rt: &mut Runtime<App>, key: &str) {
    in_window(rt, key, |s, tx| {
        let agent = s.model.agents[0].id.clone();
        let page = s.view_of(tx.window_key()).id.clone();
        s.edit_page(tx.window_key(), &page, false, |page| {
            page.edit_root(|root| {
                *root = Node::Group {
                    id: 1,
                    agent,
                    root: Box::new(Node::pane(2, Component::Memories)),
                };
                true
            })
            .then_some(())
        })
        .expect("the page takes the Memories pane");
    });
}

/// Whether `read` is a page of the sample project's memories, which only a
/// Memories pane on that project asks for here: the Magic Context page
/// shows You's memories, and reads the project only for its row.
fn for_the_project(read: &(Op, Value)) -> bool {
    read.0 == Op::McMemoriesPage && read.1["owner"] == "pj-atlas"
}

#[test]
fn two_windows_on_different_pages_each_get_their_reads_and_closing_one_ends_only_its_own() {
    let (mut rt, b, sent) = recorded_windows();
    rt.update(|s, tx| s.open_view_keyed(TITLE, tx));
    in_window(&mut rt, &b, |s, tx| s.open_view("Focus", tx));
    show_memories_pane(&mut rt, &b);
    // Only the main window draws: B rests, and its pane is still read.
    frames_in_a(&mut rt);
    let [wanted, _] = source::reads_for_test(&rt.state);
    assert!(
        wanted
            .iter()
            .any(|read| read.0 == Op::McMemoriesPage && !for_the_project(read)),
        "A's Magic Context page is read: {wanted:?}"
    );
    assert!(
        wanted.iter().any(for_the_project),
        "B's Memories pane is read though B drew no frame: {wanted:?}"
    );
    assert!(
        sent.borrow().iter().any(for_the_project),
        "B's pane's reads were sent"
    );

    // Frames that alternate between the windows start nothing and drop
    // nothing.
    frames_in(&mut rt, &b);
    frames_in_a(&mut rt);
    let settled = source::reads_for_test(&rt.state);
    let calls = sent.borrow().len();
    for _ in 0..3 {
        frames_in(&mut rt, &b);
        assert_eq!(
            source::reads_for_test(&rt.state),
            settled,
            "after B's frame"
        );
        frames_in_a(&mut rt);
        assert_eq!(
            source::reads_for_test(&rt.state),
            settled,
            "after A's frame"
        );
    }
    assert_eq!(sent.borrow().len(), calls, "alternating frames sent a read");

    // B closes: its pane's reads end, and A's page is still read.
    assert!(rt.request_close_window(&b));
    frames_in_a(&mut rt);
    let [wanted, _] = source::reads_for_test(&rt.state);
    assert!(
        !wanted.iter().any(for_the_project),
        "B's pane is still read after B closed: {wanted:?}"
    );
    assert!(
        wanted
            .iter()
            .any(|read| read.0 == Op::McMemoriesPage && !for_the_project(read)),
        "A's page lost its reads: {wanted:?}"
    );
}

/// The chat panes the window `which` shows, each with its Alfonso.
fn chat_panes(s: &App, which: impl crate::state::Which) -> Vec<(u64, String)> {
    let root = &s.view_of(which).root;
    s.shown_panes(which)
        .into_iter()
        .filter(|(_, component)| *component == Component::Chat)
        .filter_map(|(pane, _)| Some((pane, root.pane_subject(pane)?.1.to_owned())))
        .collect()
}

/// Sets the level of chat pane `pane` on the page the window `which`
/// shows, in the shared pages alone, as another window's edit would leave
/// it: no window's readers are synced here.
fn set_level(s: &mut App, which: WindowId, pane: u64, level: Level) {
    let page = s.view_of(which).id.clone();
    let detail = Detail {
        level: Some(level),
        ..Detail::default()
    };
    s.edit_page(which, &page, false, |page| {
        page.edit_root(|root| root.set_chat_detail(pane, detail))
            .then_some(())
    })
    .expect("the pane takes the level");
}

/// The level the window `which`'s reader for chat pane `pane` shows.
fn reader_level(s: &App, which: WindowId, pane: u64, agent: &str) -> Option<Level> {
    s.chat_reader(which, pane, agent).map(|reader| reader.level)
}

#[test]
fn each_windows_chat_readers_follow_its_own_panes_and_levels_while_it_rests() {
    let (mut rt, b) = two_windows();
    rt.update(|s, tx| s.open_view("Transcripts", tx));
    in_window(&mut rt, &b, |s, tx| s.open_view("Focus", tx));
    let (a, b_id, a_pane, b_pane) = {
        let s = &rt.state;
        let b_id = s.windows.id_of(Some(b.as_str()));
        let a_pane = chat_panes(s, A)[0].clone();
        let b_pane = chat_panes(s, b_id)[0].clone();
        (s.windows.id_of(A), b_id, a_pane, b_pane)
    };
    rt.update(|s, _| {
        set_level(s, a, a_pane.0, Level::Conversation);
        set_level(s, b_id, b_pane.0, Level::Everything);
    });
    // Only the main window draws: B's reader is built at B's own level.
    frames_in_a(&mut rt);
    assert_eq!(
        reader_level(&rt.state, a, a_pane.0, &a_pane.1),
        Some(Level::Conversation)
    );
    assert_eq!(
        reader_level(&rt.state, b_id, b_pane.0, &b_pane.1),
        Some(Level::Everything),
        "B's reader follows B's pane while B rests"
    );
    // B's pane changes level: B's reader is built again at the new level,
    // and A's stays as it was.
    rt.update(|s, _| set_level(s, b_id, b_pane.0, Level::Work));
    frames_in_a(&mut rt);
    assert_eq!(
        reader_level(&rt.state, b_id, b_pane.0, &b_pane.1),
        Some(Level::Work)
    );
    assert_eq!(
        reader_level(&rt.state, a, a_pane.0, &a_pane.1),
        Some(Level::Conversation),
        "A's reader kept its own pane's level"
    );
}

/// A preview the command list could ask for.
fn preview() -> AppPreviewRequest {
    alfonso_core::magic_context::dreamer::run_now("pj-atlas", "consolidate").1
}

#[test]
fn an_inactive_windows_command_list_asks_no_previews_unless_the_run_only_looks() {
    let (mut rt, b) = two_windows();
    let request = preview();
    let wanted = request.clone();
    in_window(&mut rt, &b, |s, tx| {
        crate::panes::commands::open(s, tx.window_key());
    });
    let b_id = rt.state.windows.id_of(Some(b.as_str()));
    assert!(matches!(
        &*rt.state.windows.get(b_id).dialog,
        Some(crate::dialog::Dialog::Commands(_))
    ));
    rt.update(move |s, _| {
        let window = s.windows.get_mut(b_id);
        *window.palette_previews.borrow_mut() = vec![wanted];
        window.on_screen = true;
        *window.window_active = false;
        let main = s.windows.get_mut(A);
        *main.window_active = true;
        main.on_screen = true;
    });
    assert!(
        rt.state.commands_shown(b_id).1.is_empty(),
        "an inactive window's command list asked for previews"
    );
    rt.update(move |s, _| *s.windows.get_mut(b_id).window_active = true);
    assert_eq!(
        rt.state.commands_shown(b_id).1,
        std::slice::from_ref(&request)
    );
    // A run that only looks asks what every window shows, as it did
    // before there were several windows.
    rt.update(move |s, _| {
        *s.windows.get_mut(b_id).window_active = false;
        s.windows.get_mut(b_id).gate.look_only();
    });
    assert_eq!(rt.state.commands_shown(b_id).1, [request]);
}

/// Gives every Alfonso of the sample a session of its own, as Prefrontal's
/// fleet rows would, so each has a chat to read.
fn give_sessions(s: &mut App) {
    use alfonso_core::wire::residence;
    let rows: Vec<Value> = s
        .model
        .agents
        .iter()
        .map(|agent| {
            serde_json::json!({
                "agentId": agent.id,
                "activity": "idle",
                "pendingAskCount": 0,
                "residence": {"harness": "broca", "session": agent.id, "state": "active"}
            })
        })
        .collect();
    let reply =
        serde_json::json!({"kind": "resync", "cursor": "test:1", "final": true, "agents": rows});
    s.data
        .apply_residences(residence::Update::Notice(residence::notice_for_tests(
            reply.to_string().as_bytes(),
        )));
}

#[test]
fn a_chat_two_windows_show_is_wanted_once_and_each_windows_own_alfonso_is_wanted() {
    let (mut rt, b) = two_windows();
    rt.update(|s, tx| {
        give_sessions(s);
        s.open_view("Transcripts", tx);
    });
    in_window(&mut rt, &b, |s, tx| s.open_view("Transcripts", tx));
    let b_id = rt.state.windows.id_of(Some(b.as_str()));
    let keys = |chats: Vec<(
        crate::chat::subject::Subject,
        alfonso_core::wire::transcript::Key,
    )>| { chats.into_iter().map(|(_, key)| key).collect::<Vec<_>>() };
    let a_chats = rt.state.shown_chats(A);
    assert!(!a_chats.is_empty(), "the page shows chats with sessions");
    assert_eq!(
        keys(rt.state.chats_in_sight()),
        keys(a_chats.clone()),
        "a chat both windows show is wanted once"
    );
    // B shows another Alfonso in the first group, on the same leaf.
    let picked = {
        let s = &mut rt.state;
        let (group, held) = s.page_of(A).root.groups()[0].clone();
        let picked = s
            .model
            .agents
            .iter()
            .map(|agent| agent.id.clone())
            .find(|agent| {
                *agent != held && !a_chats.iter().any(|(subject, _)| subject.key() == agent)
            })
            .expect("a Fonso the page does not show");
        assert!(s.pick_agent(b_id, group, &picked), "B picks another Fonso");
        picked
    };
    let picked_chat = rt.state.data.chat_of(&picked).expect("its session");
    let wanted = keys(rt.state.chats_in_sight());
    for (_, key) in &a_chats {
        assert!(wanted.contains(key), "A's chats are still wanted");
    }
    assert!(wanted.contains(&picked_chat), "B's Fonso's chat is wanted");
    assert_eq!(
        wanted.iter().filter(|key| **key == picked_chat).count(),
        1,
        "each chat once"
    );
    // B closes: only its own Alfonso's chat leaves.
    assert!(rt.request_close_window(&b));
    assert_eq!(keys(rt.state.chats_in_sight()), keys(a_chats));
}
