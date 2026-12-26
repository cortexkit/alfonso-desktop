use alfonso_core::wire::answer_history::Failure;
use alfonso_core::wire::answer_history::held::{At, Standing};
use rune::Runtime;
use serde_json::json;

use super::*;
use crate::screen_tests::{click, labelled, rect_of, top_of, window_starting};
use scenes::{PANE, REACHED, offer, page, set_up, show};

fn wait(rt: &mut Runtime<App>, desc: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !ready(rt) {
        assert!(std::time::Instant::now() < deadline, "waiting for {desc}");
        rt.frame(0.);
    }
}

/// The window drawn as the scene `name` sets it up.
fn scene(size: (f32, f32), name: &str) -> Runtime<App> {
    let scenes = scenes::SCENES.iter();
    let (_, set) = *scenes.clone().find(|(scene, _)| *scene == name).unwrap();
    window_starting(size, set)
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn click_key(rt: &mut Runtime<App>, key: &str) {
    wait(rt, key, |rt| rect_of(rt, key).is_some());
    click(rt, rect_of(rt, key).unwrap());
}

fn focused(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|el| el.focused && !el.exiting && el.key.as_deref() == Some(key))
}

fn key_of(computer: At, entry: &str, at_ms: i64) -> rules::Key {
    rules::Key {
        computer,
        entry: entry.into(),
        at_ms,
    }
}

/// The answer to a change of the file `plan.md`, which left a permission
/// behind.
fn lasting() -> rules::Key {
    key_of(None, "acc_9", 1_800_003_600_000)
}

/// One made-up answer for each of `count` seconds.
fn many(count: i64) -> alfonso_core::wire::answer_history::Page {
    let entries: Vec<_> = (0..count)
        .map(|at| {
            json!({"id": at.to_string(), "answeredAtMs": 1_800_010_800_000_i64 - at * 1000,
                   "summary": "Do something", "choice": {"answer": "Allowed once"}})
        })
        .collect();
    page(&json!({"entries": entries, "names": {}}))
}

#[test]
fn history_stands_only_where_approvals_keeps_one() {
    let mut rt = window_starting((980., 640.), |s| {
        set_up(s);
        offer(s, false);
    });
    wait(&mut rt, "standing permissions empty state", |rt| {
        top_of(rt, "No standing permissions").is_some()
    });
    assert!(rect_of(&rt, &part(PANE, "tabs")).is_none());
    assert!(labelled(&rt, "History").is_none());
    rt.update(|s, _| offer(s, true));
    wait(&mut rt, "the tab", |rt| labelled(rt, "History").is_some());
}

#[test]
fn history_filters_start_with_you_and_the_list_follows_them() {
    let mut rt = scene((980., 640.), "permission-history-you");
    wait(&mut rt, "a person's answer", |rt| {
        labelled(rt, "Answered by: You").is_some()
            && rect_of(rt, &row_key(PANE, &lasting())).is_some()
    });
    click_key(&mut rt, &part(PANE, ANSWERED_BY));
    wait(&mut rt, "Everybody in the filter menu", |rt| {
        labelled(rt, "Everybody").is_some()
    });
    let option = labelled(&rt, "Everybody").unwrap();
    click(&mut rt, option);
    wait(&mut rt, "another list, not read yet", |rt| {
        labelled(rt, "Answered by: Everybody").is_some()
            && rect_of(rt, &row_key(PANE, &lasting())).is_none()
    });
}

#[test]
fn history_row_opens_by_keyboard_esc_closes_it_and_lasting_goes_to_allowed_now() {
    let mut rt = scene((980., 700.), "permission-history-you");
    let list = part(PANE, "list");
    wait(&mut rt, "the History tab", |rt| {
        labelled(rt, "History").is_some()
    });
    let tab = labelled(&rt, "History").unwrap();
    click(&mut rt, tab);
    for stop in [part(PANE, ANSWERED_BY), part(PANE, "Fonso"), list] {
        press(&mut rt, Key::Tab);
        wait(&mut rt, &stop, |rt| focused(rt, &stop));
    }
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    let allowed = part(PANE, "allowed");
    wait(&mut rt, "the lasting answer's permissions button", |rt| {
        rect_of(rt, &allowed).is_some()
    });
    assert!(rt.elements().iter().any(|element| {
        let text = element.text.as_deref().unwrap_or_default();
        text.starts_with("A Fonso wants to write 1 path: ") && text.ends_with("/plan.md")
    }));
    press(&mut rt, Key::Escape);
    wait(&mut rt, "the answer closes", |rt| {
        rect_of(rt, &allowed).is_none()
    });
    press(&mut rt, Key::Enter);
    click_key(&mut rt, &allowed);
    wait(&mut rt, "Allowed now in place of the history", |rt| {
        rect_of(rt, &part(PANE, "list")).is_none()
    });
    let window = rt.state.windows.first_id();
    assert_eq!(
        allowed_fonso(&rt.state, window, PANE),
        Some(rt.state.model.agents[1].id.as_str())
    );
}

/// The list an answer led to says whose permissions it shows, and never that
/// nobody has any while others hold some. Its button brings everybody's back,
/// and so does the tab in use.
#[test]
fn one_fonsos_permissions_say_so_and_give_way_to_everybodys() {
    let shows = |rt: &Runtime<App>, words: &str| {
        rt.elements().iter().any(|element| {
            !element.exiting
                && [&element.text, &element.label]
                    .iter()
                    .any(|said| said.as_deref().is_some_and(|said| said.contains(words)))
        })
    };
    let none = "Marble has no standing permissions on this computer.";
    let mut rt = scene((980., 700.), "permission-history-only-none");
    wait(&mut rt, "that Marble has none", |rt| {
        top_of(rt, none).is_some()
    });
    assert!(top_of(&rt, "Only Marble's permissions").is_some());
    assert!(!shows(&rt, "No standing permissions"));
    assert!(!shows(&rt, "Review bot"), "Mika's isn't Marble's");
    click_key(&mut rt, &part(PANE, "show-all"));
    wait(&mut rt, "everybody's permissions", |rt| {
        shows(rt, "Review bot") && !shows(rt, "Only Marble's permissions")
    });
    assert!(top_of(&rt, none).is_none());

    let mut rt = scene((980., 700.), "permission-history-only");
    wait(&mut rt, "Cedar's permissions", |rt| {
        shows(rt, "Orchard bot") && top_of(rt, "Only Cedar's permissions").is_some()
    });
    assert!(!shows(&rt, "Review bot"));
    let tab = labelled(&rt, "Allowed now").expect("the tab in use");
    click(&mut rt, tab);
    wait(&mut rt, "everybody's permissions by the tab", |rt| {
        shows(rt, "Review bot") && !shows(rt, "Only Cedar's permissions")
    });
}

#[test]
fn history_in_a_fonsos_group_asks_for_that_fonso_alone() {
    let mut rt = window_starting((980., 640.), |s| {
        set_up(s);
        show(
            s,
            Answers::You,
            None,
            vec![(None, "Desk", REACHED, vec![many(3)])],
        );
        let cedar = s.model.agents[0].id.clone();
        s.show_pane_alone(cedar, Component::Permissions);
    });
    wait(&mut rt, "the tab of the group's pane", |rt| {
        labelled(rt, "Answered by: You").is_some()
    });
    assert!(rect_of(&rt, &part(PANE, "Fonso")).is_none());
    assert!(
        top_of(&rt, "Do something").is_none(),
        "everybody's list isn't this Fonso's"
    );
    let cedar = rt.state.model.agents[0].id.clone();
    let query = query_of(&Pick::default(), Some(&cedar));
    assert_eq!(query.agent.as_deref(), Some(cedar.as_str()));
}

#[test]
fn history_keeps_the_answer_visible_between_long_names_in_a_narrow_pane() {
    let mut rt = scene((360., 640.), "permission-history-narrow");
    let key = key_of(None, "el_11", 1_800_010_800_000);
    let key = entry_key(PANE, "answer", &key);
    wait(&mut rt, "the answer at narrow width", |rt| {
        rect_of(rt, &key).is_some()
    });
    let [_, _, width, _] = rect_of(&rt, &key).unwrap();
    let expected = rune::text::measure("Not allowed", &[], LABEL, None).0;
    assert!(
        width >= expected,
        "the answer needs {expected} points but gets {width}"
    );
}

#[test]
fn history_window_mounts_only_nearby_rows_and_end_reaches_the_last() {
    let mut rt = window_starting((980., 640.), |s| {
        set_up(s);
        show(
            s,
            Answers::You,
            None,
            vec![(None, "Desk", REACHED, vec![many(300)])],
        );
    });
    let row = |at: i64| {
        let key = key_of(None, &at.to_string(), 1_800_010_800_000 - at * 1000);
        row_key(PANE, &key)
    };
    wait(&mut rt, "the beginning of the history", |rt| {
        rect_of(rt, &row(0)).is_some()
    });
    assert!(rect_of(&rt, &row(299)).is_none());
    let count = rt
        .elements()
        .iter()
        .filter(|el| {
            el.key
                .as_deref()
                .is_some_and(|key| key.starts_with("permission-history-2-row-"))
        })
        .count();
    assert!(
        (1..25).contains(&count),
        "initially mounted {count} of 300 rows"
    );
    rt.update(|_, tx| ui::focus(tx, part(PANE, "list")));
    rt.frame(0.);
    press(&mut rt, Key::End);
    wait(&mut rt, "the oldest answer reached by End", |rt| {
        rect_of(rt, &row(299)).is_some()
    });
    assert!(rect_of(&rt, &row(0)).is_none());
}

#[test]
fn history_try_again_reads_anew_what_failed() {
    let mut rt = window_starting((980., 640.), |s| {
        set_up(s);
        let waiting = vec![(None, "Desk", Standing::Unknown, Vec::new())];
        show(s, Answers::You, None, waiting);
        let query = query_of(&Pick::default(), None);
        Shown::apply(&mut s.data.answer_history, |held| {
            let now = std::time::Instant::now();
            let offered = [(None, REACHED)].into();
            held.lists.demand([query].into(), &offered);
            let start = held.lists.starts(&Default::default(), now).remove(0);
            let failed = Failure::Failed("Approvals isn't running right now.".into());
            held.lists.landed(&start, Err(failed), now)
        });
    });
    wait(&mut rt, "the reason", |rt| {
        top_of(rt, "Approvals isn't running right now.").is_some()
    });
    click_key(&mut rt, &part(PANE, "retry"));
    wait(&mut rt, "the rows to come", |rt| {
        top_of(rt, "Approvals isn't running right now.").is_none()
    });
    assert!(rect_of(&rt, &part(PANE, "retry")).is_none());
}

#[test]
fn history_delete_opens_one_question_and_a_window_without_a_connection_sends_nothing() {
    let mut rt = scene((980., 700.), "permission-history-computers");
    click_key(&mut rt, &part(PANE, "more"));
    wait(&mut rt, "the menu", |rt| {
        labelled(rt, rules::DELETE).is_some()
    });
    let item = labelled(&rt, rules::DELETE).unwrap();
    click(&mut rt, item);
    wait(&mut rt, "the question", |rt| {
        top_of(rt, &rules::delete_words("Desk")).is_some()
    });
    click_key(&mut rt, delete::COMPUTER);
    wait(&mut rt, "the other computer", |rt| {
        labelled(rt, "Studio").is_some()
    });
    let studio = labelled(&rt, "Studio").unwrap();
    click(&mut rt, studio);
    wait(&mut rt, "the question about Studio", |rt| {
        top_of(rt, &rules::delete_words("Studio")).is_some()
    });
    assert!(
        !rt.state
            .data
            .answer_history
            .deleting(&Some("studio".into()))
    );
    press(&mut rt, Key::Escape);
    wait(&mut rt, "the question closes", |rt| {
        top_of(rt, rules::DELETE_TITLE).is_none()
    });
}
