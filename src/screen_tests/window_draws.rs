//! Each window draws its own page, picks and dialogs. Two windows share the
//! app's state, and Rune draws each under its own key; a draw reads only the
//! window it draws, so what one window shows never appears in the other.

use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime, Tx};

use crate::placement::WindowFile;
use crate::state::{App, OPTIONS, Options};

/// The main window, as a handler running in a headless main window names
/// it.
const A: Option<&str> = None;

#[test]
fn picture_timing_is_registered_once_per_window() {
    // Rune's setter replaces a hook; registering status-page diagnostics
    // separately used to leave the timing open even after the picture drew.
    let hooks = |source: &'static str, start: &str, end: &str| {
        let (_, source) = source.split_once(start).expect("window constructor");
        let (body, _) = source.split_once(end).expect("end of window constructor");
        body.lines()
            .map(str::trim)
            .filter(|line| line.starts_with(".on_frame_drawn("))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        hooks(
            include_str!("../main.rs"),
            "fn app_with_state(",
            "\nfn main()"
        ),
        [".on_frame_drawn(windows::frame_drawn)"],
        "the main window must keep the callback that ends picture timing"
    );
    assert_eq!(
        hooks(
            include_str!("../windows.rs"),
            "pub(crate) fn spec(",
            "\npub(crate) fn poll("
        ),
        [".on_frame_drawn(frame_drawn)"],
        "the shared window must keep the callback that ends picture timing"
    );
}

/// The platform's shortcut key with `letter`.
fn shortcut(letter: char) -> KeyEvent {
    KeyEvent {
        key: Key::Command(letter),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    }
}

/// The design sample started as the real start starts it, with a second
/// window opened from the first by ⌘N / Ctrl+N. Returns the second
/// window's key.
pub(crate) fn two_windows() -> (Runtime<App>, String) {
    let _ = OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    crate::windows::let_tests_open_windows();
    let file = WindowFile::chosen(None, Vec::new());
    let app = crate::placement::start(crate::app(), file, &[], false);
    let mut rt = app.headless_runtime((1440., 900.), Env::new(false, 1.));
    rt.set_wheel_glide(false);
    rt.frame(0.);
    rt.key(shortcut('n'));
    crate::screen_tests::settle(&mut rt, 2);
    let keys = rt.shared_window_keys();
    assert_eq!(keys.len(), 1, "\u{2318}N opened one window: {keys:?}");
    let b = keys[0].to_owned();
    (rt, b)
}

/// Runs `act` as a handler of the shared window `key`.
pub(crate) fn in_window(rt: &mut Runtime<App>, key: &str, act: impl FnOnce(&mut App, &mut Tx)) {
    rt.with_window(key, |window| window.update(act))
        .unwrap_or_else(|| panic!("no window {key:?} is open"));
}

/// What the main window draws once it has settled.
fn drawn_in_a(rt: &mut Runtime<App>) -> Vec<ElementInfo> {
    crate::screen_tests::settle(rt, 3);
    rt.elements()
}

/// What the shared window `key` draws once it has settled.
fn drawn_in(rt: &mut Runtime<App>, key: &str) -> Vec<ElementInfo> {
    rt.with_window(key, |window| {
        crate::screen_tests::settle(window, 3);
        window.elements()
    })
    .unwrap_or_else(|| panic!("no window {key:?} is open"))
}

/// The titles of the panes drawn, sorted: each pane's sheet is a group
/// named for what it shows.
fn pane_titles(drawn: &[ElementInfo]) -> Vec<String> {
    let mut titles: Vec<String> = drawn
        .iter()
        .filter(|element| !element.exiting && element.role == "group")
        .filter(|element| {
            element
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("pane-"))
        })
        .filter_map(|element| element.label.clone())
        .collect();
    titles.sort();
    titles
}

/// The titles of the panes on the page the window `key` shows, with its
/// own tabs, sorted.
fn page_titles(s: &App, key: Option<&str>) -> Vec<String> {
    let mut titles: Vec<String> = s
        .view_of(key)
        .root
        .panes()
        .into_iter()
        .map(|(_, component)| component.title().to_string())
        .collect();
    titles.sort();
    titles
}

/// The Alfonso each drawn group's header names, from its remove button.
fn group_names(drawn: &[ElementInfo]) -> Vec<String> {
    drawn
        .iter()
        .filter(|element| !element.exiting)
        .filter(|element| {
            element
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("group-close-"))
        })
        .filter_map(|element| {
            let label = element.label.as_deref()?;
            let name = label
                .strip_prefix("Remove ")?
                .strip_suffix(" from this view")?;
            Some(name.to_owned())
        })
        .collect()
}

/// Whether an element keyed `key` is drawn.
fn has_key(drawn: &[ElementInfo], key: &str) -> bool {
    drawn
        .iter()
        .any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

/// The name of the Alfonso `id`.
fn name_of(s: &App, id: &str) -> String {
    s.agent(id).expect("a Fonso of the sample").name.clone()
}

#[test]
fn two_windows_on_different_pages_each_draw_their_own_page() {
    let (mut rt, b) = two_windows();
    rt.update(|s, tx| s.open_view("Transcripts", tx));
    in_window(&mut rt, &b, |s, tx| s.open_view("Focus", tx));
    let (a_page, b_page) = {
        let s = &rt.state;
        let b_key = Some(b.as_str());
        assert_eq!(s.windows.get(A).pages.shown, "Transcripts");
        assert_eq!(s.windows.get(b_key).pages.shown, "Focus");
        (page_titles(s, A), page_titles(s, b_key))
    };
    assert_ne!(a_page, b_page, "the two pages show different panes");
    // Draw them alternately, so neither draw can take the other's page from
    // whichever window drew last.
    let in_a = drawn_in_a(&mut rt);
    let in_b = drawn_in(&mut rt, &b);
    assert_eq!(pane_titles(&in_a), a_page, "A draws its own page");
    assert_eq!(pane_titles(&in_b), b_page, "B draws its own page");
    let in_a = drawn_in_a(&mut rt);
    assert_eq!(
        pane_titles(&in_a),
        a_page,
        "A still draws its page after B drew"
    );
}

#[test]
fn a_pick_in_one_window_shows_only_in_the_window_that_made_it() {
    let (mut rt, b) = two_windows();
    rt.update(|s, tx| s.open_view("Transcripts", tx));
    in_window(&mut rt, &b, |s, tx| s.open_view("Transcripts", tx));
    let (held, picked) = {
        let s = &mut rt.state;
        let (group, held) = s.page_of(A).root.groups()[0].clone();
        let picked = s
            .model
            .agents
            .iter()
            .map(|agent| agent.id.clone())
            .find(|agent| *agent != held)
            .expect("a second Fonso in the sample");
        assert!(s.pick_agent(A, group, &picked), "A picks another Fonso");
        (name_of(s, &held), name_of(s, &picked))
    };
    let in_a = drawn_in_a(&mut rt);
    let in_b = drawn_in(&mut rt, &b);
    let (a_groups, b_groups) = (group_names(&in_a), group_names(&in_b));
    assert_eq!(
        a_groups.first(),
        Some(&picked),
        "A's first group names A's pick"
    );
    assert_eq!(
        b_groups.first(),
        Some(&held),
        "B's first group names the page's own Fonso"
    );
}

#[test]
fn a_dialog_open_in_one_window_does_not_show_in_the_other() {
    let (mut rt, b) = two_windows();
    // The command list in A, and Rename in B.
    rt.update(|s, _| crate::panes::commands::open(s, A));
    in_window(&mut rt, &b, |s, tx| {
        crate::dialog::rename_page::open(s, tx.window_key());
    });
    let in_a = drawn_in_a(&mut rt);
    let in_b = drawn_in(&mut rt, &b);
    assert!(has_key(&in_a, "command-list"), "A shows its command list");
    assert!(!has_key(&in_b, "command-list"), "B shows no command list");
    assert!(
        has_key(&in_b, crate::dialog::rename_page::FIELD),
        "B shows its Rename"
    );
    assert!(
        !has_key(&in_a, crate::dialog::rename_page::FIELD),
        "A shows no Rename"
    );
    // Closing A's dialog leaves B's open.
    rt.update(|s, _| *s.windows.get_mut(A).dialog = None);
    let in_a = drawn_in_a(&mut rt);
    let in_b = drawn_in(&mut rt, &b);
    assert!(!has_key(&in_a, "command-list"));
    assert!(has_key(&in_b, crate::dialog::rename_page::FIELD));
}

mod pane_views;

/// Two windows on screens of different sharpness. The avatars are shared, and
/// the hatched boxes of a Context map aren't: neither may have the windows
/// draw in turn for ever, each undoing what the other set.
#[test]
fn windows_on_screens_of_different_sharpness_come_to_rest() {
    let size = (1440., 900.);
    let (mut rt, b) = two_windows();
    let polled = |s: &mut App, tx: &mut Tx| crate::windows::poll(s, 0., tx);
    // One round: each window polls, then draws, as a change in the other has
    // it do. Whether a poll found a change, which would wake the other again.
    let round = |rt: &mut Runtime<App>| {
        let mut changed = [false; 2];
        rt.update(|s, tx| changed[0] = polled(s, tx));
        rt.frame(0.);
        rt.with_window(&b, |window| {
            window.update(|s, tx| changed[1] = polled(s, tx));
            window.frame(0.);
        })
        .expect("window b is open");
        changed
    };
    rt.set_viewport(size, 2.);
    rt.with_window(&b, |window| window.set_viewport(size, 1.));
    for _ in 0..6 {
        round(&mut rt);
    }
    for _ in 0..4 {
        assert_eq!(round(&mut rt), [false; 2], "the windows never rest");
        assert_eq!(rt.state.creatures.drawn_scale(), 2., "the sharper screen");
    }

    // The window goes to a sharper screen than the other's, and closes.
    rt.with_window(&b, |window| window.set_viewport(size, 3.));
    round(&mut rt);
    round(&mut rt);
    assert_eq!(rt.state.creatures.drawn_scale(), 3.);
    assert!(rt.request_close_window(&b));
    rt.set_viewport(size, 1.);
    rt.update(|_, _| {});
    rt.frame(0.);
    assert_eq!(rt.state.creatures.drawn_scale(), 1.);
}

/// Two answered questions, one in each window: each dialog keeps what its own
/// read said.
#[test]
fn a_closed_question_keeps_its_text_while_another_one_opens_elsewhere() {
    use crate::dialog::one_holder::By;
    use crate::panes::ask_dialog::{land_closed, open_closed, read_asked};
    use crate::screen_tests::top_of;
    use alfonso_core::model::{ClosedAsk, Closing};
    use alfonso_core::panes::ask_dialog::READING_REST;
    use alfonso_core::wire::asks::listed_closed;

    let row = |id: &str| ClosedAsk {
        id: id.into(),
        question: format!("The short words of {id}"),
        outcome: "dismissed".into(),
        answer: None,
        closed_at: 0,
    };
    let open = |s: &mut App, tx: &mut Tx, id: &str| {
        let agent = s.model.agents[0].id.clone();
        let by = By::Itself(s.windows.id_of(tx.window_key()));
        open_closed(s, by, &agent, &row(id));
        read_asked(s, tx.window_key(), true);
    };
    let whole = |s: &mut App, id: &str| {
        let (mut ask, _) = listed_closed(&s.model.agents[0].id, &row(id));
        ask.q = format!("The whole words of {id}");
        let closing = Closing::Dismissed { at: 0, note: None };
        assert!(land_closed(s, id, Ok(Some((ask, closing)))));
    };
    let (mut rt, b) = two_windows();
    rt.update(|s, tx| {
        open(s, tx, "first");
        whole(s, "first");
    });
    crate::screen_tests::settle(&mut rt, 3);
    assert!(top_of(&rt, "The whole words of first").is_some());

    in_window(&mut rt, &b, |s, tx| open(s, tx, "second"));
    crate::screen_tests::settle(&mut rt, 3);
    assert!(top_of(&rt, "The whole words of first").is_some());
    assert!(top_of(&rt, READING_REST).is_none());
    in_window(&mut rt, &b, |s, _| whole(s, "second"));
    crate::screen_tests::settle(&mut rt, 3);
    assert!(top_of(&rt, "The whole words of first").is_some());
    let other = drawn_in(&mut rt, &b);
    let says = |words: &str| other.iter().any(|e| e.text.as_deref() == Some(words));
    assert!(says("The whole words of second") && !says(READING_REST));
}
