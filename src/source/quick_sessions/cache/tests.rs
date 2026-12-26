//! Which stored model steps are surely a quick session's own: by its runner
//! and harness, by the other sessions its computer's list and the app know
//! of, and by the Alfonsos living there.

use alfonso_core::wire::bindings::LinkAnswer;
use alfonso_core::wire::quick_sessions::Row;

use super::*;
use crate::source::quick_sessions::recorders;
use crate::source::quick_sessions::tests::{A, B, HERE, Rig, key};
use crate::source::reach::tests::elsewhere;

const SESSION: &str = "ses_shared";

fn chat(computer: &str, runner: &str, harness: &str, session: &str) -> QuickChatKey {
    let mut row = recorders::row(computer, "Studio", "qs_a");
    row["runner"] = runner.into();
    row["harness"] = harness.into();
    row["session"] = session.into();
    let row: Row = serde_json::from_value(row).unwrap();
    QuickChatKey::of_row(&row)
}

#[test]
fn only_the_harness_sessions_spending_tracker_reads_have_stored_steps() {
    for (harness, named) in [
        ("claude-code", "claude-code"),
        ("codex", "codex"),
        ("gemini", "gemini"),
        ("kimi", "kimi"),
        ("omp", "omp"),
        ("opencode", "opencode"),
        ("opencode2", "opencode"),
        ("pi", "pi"),
    ] {
        let stored = stored_as(&chat(A, RUNNER, harness, SESSION)).expect(harness);
        assert_eq!((&*stored.harness, &*stored.session), (named, SESSION));
        // The same harness and session, hosted by another program.
        for runner in ["broca", "thalamus-pi"] {
            assert_eq!(stored_as(&chat(A, runner, harness, SESSION)), None);
        }
    }
    for harness in ["broca", "antigravity", "another"] {
        assert_eq!(stored_as(&chat(A, RUNNER, harness, SESSION)), None);
    }
    assert_eq!(stored_as(&chat(A, RUNNER, "opencode", "")), None);
}

/// This computer and Studio, listed and told apart, with one Alfonso at home
/// on this computer as `home` says.
fn rig(home: serde_json::Value) -> (Rig, String) {
    let mut rig = Rig::with_service();
    rig.pair("fa", A);
    rig.show_sessions(1, true);
    rig.until("both computers listed", |rig| {
        let owners = &rig.host().owners;
        owners.on(&key(HERE)) == Some(On::Here) && owners.on(&key(A)) == Some(On::Paired("fa"))
    });
    // The stand-in daemon has none, which emptied the app's.
    let mut sample = crate::screen_tests::window_of((400., 400.)).state;
    let one = sample.model.agents.remove(0);
    let agent = one.id.clone();
    let row = serde_json::json!({
        "agentId": agent, "activity": "idle", "residence": home,
    });
    rig.rt.update(move |s, _| {
        s.model.agents = vec![one];
        apply_rows(s, vec![row]);
    });
    (rig, agent)
}

fn apply_rows(s: &mut App, rows: Vec<serde_json::Value>) {
    use alfonso_core::wire::residence::{Update, notice_for_tests};
    let all = serde_json::json!({
        "kind": "resync", "cursor": "test:1", "final": true, "agents": rows,
    });
    let notice = notice_for_tests(all.to_string().as_bytes());
    s.data.apply_residences(Update::Notice(notice));
}

fn at_home(harness: &str, session: Option<&str>) -> serde_json::Value {
    serde_json::json!({"harness": harness, "session": session, "state": "active"})
}

/// Whether an Alfonso on `owner` has, or may have, the session `opencode2`
/// names there.
fn lived_in(s: &App, owner: &str) -> bool {
    let stored = stored_as(&chat(owner, RUNNER, "opencode2", SESSION)).unwrap();
    lives_there(s, &key(owner), &stored)
}

#[test]
fn a_local_alfonsos_home_is_in_the_way_only_on_this_computer_and_only_if_it_may_be_the_one() {
    for (home, here) in [
        (at_home("opencode2", Some(SESSION)), true),
        (at_home("opencode", Some(SESSION)), true),
        (at_home("opencode2", Some("another")), false),
        (at_home("claude-code", Some(SESSION)), false),
        // Model Runner's sessions have no stored steps to mistake.
        (at_home("broca", Some(SESSION)), false),
        // Its session isn't known.
        (at_home("opencode2", None), true),
        (at_home("opencode2", Some("")), true),
        // It has none.
        (serde_json::Value::Null, false),
    ] {
        let (rig, _) = rig(home.clone());
        assert_eq!(lived_in(&rig.rt.state, HERE), here, "{home}");
        assert!(!lived_in(&rig.rt.state, A), "{home}: on another computer");
    }
}

#[test]
fn an_alfonso_whose_home_isnt_known_yet_is_in_the_way() {
    // No row of its own has come.
    let (mut rig, agent) = rig(at_home("broca", Some("home")));
    rig.rt.update(|s, _| apply_rows(s, Vec::new()));
    assert!(lived_in(&rig.rt.state, HERE));
    // Nor has any row at all.
    rig.rt.update(|s, _| {
        s.model.agents.clear();
        s.data.residences.read = false;
    });
    assert!(lived_in(&rig.rt.state, HERE));

    // Held on Studio: nothing of it is known while Studio's link hasn't
    // answered, nor until Studio says which session it lives in.
    let one = agent.clone();
    rig.rt.update(move |s, _| {
        s.data.residences.read = true;
        let place = elsewhere(&one, A, "Studio");
        s.data.places.by_agent.insert(one.clone(), place);
        let bindings = ShownBy::quiet(&mut s.data.bindings);
        bindings.resolve(&one, Some("fa"), |_| LinkAnswer::NotYet);
    });
    let s = &rig.rt.state;
    assert_eq!((lived_in(s, A), lived_in(s, HERE)), (true, false));
    rig.rt.update(|s, _| {
        s.data.decide_for_test(&agent);
    });
    let s = &rig.rt.state;
    assert_eq!(s.data.chat_of(&agent), None);
    assert_eq!((lived_in(s, A), lived_in(s, HERE)), (true, false));

    for (harness, session, there) in [
        ("opencode2", SESSION, true),
        ("opencode", SESSION, true),
        ("opencode2", "another", false),
        ("broca", SESSION, false),
    ] {
        rig.rt.update(|s, _| {
            s.data.scene_head(&agent, &(harness.into(), session.into()));
        });
        let s = &rig.rt.state;
        assert_eq!(
            (lived_in(s, A), lived_in(s, HERE)),
            (there, false),
            "{harness} {session}"
        );
    }

    // Held on a computer the app has no link to, it is read from here, but
    // that isn't where it lives.
    let one = agent.clone();
    rig.rt.update(move |s, _| {
        let place = elsewhere(&one, B, "Laptop");
        s.data.places.by_agent.insert(one.clone(), place);
        s.data.decide_for_test(&one);
        let home = at_home("opencode2", Some(SESSION));
        let row = serde_json::json!({"agentId": one, "activity": "idle", "residence": home});
        apply_rows(s, vec![row]);
    });
    let s = &rig.rt.state;
    assert_eq!((lived_in(s, A), lived_in(s, HERE)), (false, false));
}

/// A chat the app holds or shows counts, though no list of sessions names it.
#[test]
fn another_held_session_with_those_steps_is_in_the_way() {
    use alfonso_chat::list::sample::Sample;

    let (mut rig, _) = rig(at_home("broca", Some("home")));
    let shown = ShownChat {
        row: crate::source::quick_sessions::tests::row_key(A, "qs_a"),
        chat: chat(A, RUNNER, "opencode2", SESSION),
    };
    let page = serde_json::json!({"messages": []});
    let mut in_the_way = |other: Option<QuickChatKey>| {
        rig.rt.update(|s, _| {
            crate::shown::ShownBy::quiet(&mut s.data.chat_lists).forget_all();
            for held in other.into_iter().chain([shown.chat.clone()]) {
                s.data
                    .hold_chat_list(&held.listed(), &Sample::of_page(&page));
            }
        });
        known_elsewhere(&rig.rt.state, &shown)
    };
    assert!(!in_the_way(None), "its own list");
    assert!(in_the_way(Some(chat(A, RUNNER, "opencode", SESSION))));
    assert!(!in_the_way(Some(chat(A, RUNNER, "opencode", "another"))));
    assert!(!in_the_way(Some(chat(A, RUNNER, "pi", SESSION))));
    assert!(!in_the_way(Some(chat(B, RUNNER, "opencode2", SESSION))));
    // Another program's session has the same name for its list. A window that shows
    // it tells the two apart.
    rig.rt.update(|s, _| {
        let same = chat(A, "broca", "opencode2", SESSION);
        assert_eq!(same.listed(), shown.chat.listed());
        s.data.quick_sessions.chats.show_for_test(&same);
    });
    assert!(known_elsewhere(&rig.rt.state, &shown));
}
