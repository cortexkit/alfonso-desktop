//! The page after the save: it waits for this computer to load the program
//! with reads alone, and one press sends one install.

use alfonso_core::panes::catalog::add_server::local as adopt;
use alfonso_core::panes::catalog::add_server::stdio::install as page;
use alfonso_core::wire::connections::add_mcp::server_digest;

use super::super::local::{NOTES as LISTED, REFUSALS, recorded_in, rows_of};
use super::*;

fn entry() -> Value {
    json!({ "access": "folders_internet", "command": "notes-index" })
}

/// The adapter's recorded list with the program saved here among its rows,
/// running in the sandbox `access`.
fn listing(access: &str) -> Vec<u8> {
    let mut list: Value = serde_json::from_slice(RECORDED).unwrap();
    list["rows"].as_array_mut().unwrap().push(json!({
        "id": format!("mcp:{SLUG}"), "kind": "mcp_server", "transport": "local",
        "category": "other", "name": SLUG, "status": { "state": "ready" },
        "settings": { "module": "mcp-stdio-adapter", "path": format!("/servers/{SLUG}") },
        "access": { "effective": access, "folders": [] },
    }));
    serde_json::to_vec(&list).unwrap()
}

/// A window whose dialog just saved the program: its two reads are out.
fn saved() -> Runtime<App> {
    let mut rt = reviewed(By::Pointer);
    press(&mut rt, keys::SAVE_PROGRAM);
    let plan = exact_plan(&rt);
    answer_plan(&mut rt, plan);
    answer_apply(&mut rt, Answer::Applied(8));
    assert_eq!(shown(&rt), Some(Stdio::Install));
    // The press before may not make the next one a double click.
    rt.frame(1.);
    rt
}

/// The same once both reads show the program.
fn loaded() -> Runtime<App> {
    let mut rt = saved();
    answer_settings(&mut rt, Some(show_entry(&entry())));
    answer_list(&mut rt, &listing("folders_internet"));
    wait(&mut rt, "the program is loaded", |rt| {
        enabled(rt, keys::ADD)
    });
    rt
}

/// What each install sent, oldest first.
fn installs() -> Vec<Value> {
    sent("connections.add_mcp")
        .into_iter()
        .map(|body| body["params"].clone())
        .collect()
}

fn answer_install(rt: &mut Runtime<App>, case: &str) {
    answer(rt, "connections.add_mcp", recorded_in(REFUSALS, case));
}

fn installed() -> Result<Vec<u8>, CallError> {
    body(json!({ "connection_id": "plugin-added__notes_index", "state": "pending" }))
}

/// The page waits for exactly this program in exactly this sandbox, and
/// sends nothing but reads until then.
#[test]
fn install_waits_with_reads_until_the_program_is_loaded() {
    let mut rt = saved();
    assert!(shows(&rt, page::WAITING) && shows(&rt, page::SAVED));
    assert!(!enabled(&rt, keys::ADD));
    assert!(element(&rt, keys::BACK).is_none(), "the program is saved");
    let before = counts(&rt);
    press(&mut rt, keys::ADD);
    answer_settings(&mut rt, Some(show_entry(&entry())));
    assert!(!enabled(&rt, keys::ADD));
    // Neither a list without the program, nor one with another sandbox.
    answer_list(&mut rt, RECORDED);
    for (reads, list) in [
        (1, listing("full")),
        (2, listing("folders_offline")),
        (3, listing("folders_internet")),
    ] {
        assert!(shows(&rt, page::WAITING));
        assert!(!enabled(&rt, keys::ADD));
        rt.update(|s, _| reads::changed_for_test(s));
        settle(&mut rt);
        assert_eq!(
            counts(&rt),
            [before[0] + reads, before[1], before[2], before[3]],
            "each event reads the list once"
        );
        answer_list(&mut rt, &list);
    }
    assert!(enabled(&rt, keys::ADD));
    assert!(!shows(&rt, page::WAITING));
    assert!(shows(&rt, page::SAVED));
    assert!(installs().is_empty());
}

/// The wait ends 30 seconds after the save, and before that when a read
/// fails. Try again only reads, and a program then loaded can be installed
/// with a fresh press.
#[test]
fn the_wait_ends_and_try_again_only_reads() {
    for by in [By::Pointer, By::Keyboard] {
        for failed in [false, true] {
            let case = format!("{by:?}, a failed read: {failed}");
            let mut rt = saved();
            answer_settings(&mut rt, Some(show_entry(&entry())));
            if failed {
                answer(&mut rt, LIST, lost());
            } else {
                answer_list(&mut rt, RECORDED);
                let_pass(&mut rt, 27.);
                settle(&mut rt);
                assert!(shows(&rt, page::WAITING), "{case}");
                let_pass(&mut rt, 3.);
                settle(&mut rt);
            }
            assert!(shows(&rt, page::NOT_LOADED), "{case}");
            assert!(!shows(&rt, page::WAITING), "{case}");
            assert!(!enabled(&rt, keys::ADD), "{case}");
            let before = counts(&rt);
            for reads in 1..=2 {
                by.press(&mut rt, keys::TRY_LOADING);
                settle(&mut rt);
                assert_eq!(
                    counts(&rt),
                    [before[0] + reads, before[1], before[2], before[3]],
                    "{case}: the settings had answered"
                );
                assert!(shows(&rt, page::WAITING), "{case}");
                if reads == 1 {
                    answer_list(&mut rt, RECORDED);
                    assert!(shows(&rt, page::NOT_LOADED), "{case}");
                } else {
                    answer_list(&mut rt, &listing("folders_internet"));
                }
            }
            assert!(installs().is_empty(), "{case}");
            let_pass(&mut rt, 1.);
            by.press(&mut rt, keys::ADD);
            assert_eq!(installs().len(), 1, "{case}");
        }
    }
}

/// With no picks and with two: one install that names the slug, the name as
/// typed and the digest of what the settings hold, and the dialog closes.
#[test]
fn one_press_sends_one_install() {
    let mut held = entry();
    held["args"] = json!([]);
    let digest = server_digest(&held).unwrap();
    for by in [By::Pointer, By::Keyboard] {
        for picked in [0, 2] {
            let mut rt = loaded();
            let ids: Vec<String> = offered(&rt).into_iter().take(picked).collect();
            wait(&mut rt, "the first Alfonso has the keyboard", |rt| {
                focused(rt) == offered(rt).first().map(|id| keys::pick(id))
            });
            for id in &ids {
                by.press(&mut rt, &keys::pick(id));
            }
            let asks = if picked == 0 {
                adopt::NO_PICKS
            } else {
                adopt::WITH_PICKS
            };
            assert!(shows(&rt, asks), "{by:?}, {picked}");
            crate::gate::take_authorized();
            by.press(&mut rt, keys::ADD);
            settle(&mut rt);
            let params = json!({ "name": "Notes index", "picks": ids, "server": SLUG,
                "server_digest": digest });
            assert_eq!(installs(), [params], "{by:?}, {picked}");
            let gate = crate::gate::take_authorized();
            assert_eq!(gate.len(), 1);
            assert_eq!(gate[0].target, SLUG);
            assert!(shows(&rt, words::WAITING_PROGRAM));
            rt.frame(1.);
            by.press(&mut rt, keys::ADD);
            assert_eq!(installs().len(), 1, "{by:?}, {picked}: while it is out");
            answer(&mut rt, "connections.add_mcp", installed());
            wait(&mut rt, "the dialog closes", |rt| opened(rt).is_none());
            settle(&mut rt);
            assert_eq!(installs().len(), 1);
            assert_eq!(sent_so_far(&rt).plans, 1);
        }
    }
}

/// Service Connections can't reach the program yet: nothing more goes until
/// Try again read it and the person pressed once more.
#[test]
fn a_program_not_reached_yet_takes_a_read_and_a_fresh_press() {
    for case in ["server_not_configured", "adapter_unavailable"] {
        let mut rt = loaded();
        press(&mut rt, keys::ADD);
        answer_install(&mut rt, case);
        assert!(shows(&rt, page::NOT_LOADED), "{case}");
        assert!(!shows(&rt, adopt::NOT_CONFIGURED), "{case}");
        assert!(!enabled(&rt, keys::ADD), "{case}");
        let before = counts(&rt);
        for _ in 0..60 {
            rt.frame(1. / 60.);
        }
        assert_eq!(counts(&rt), before, "{case}: nothing by itself");
        press(&mut rt, keys::TRY_LOADING);
        settle(&mut rt);
        assert_eq!(counts(&rt)[0], before[0] + 1, "{case}");
        assert_eq!(installs().len(), 1, "{case}: Try again only reads");
        answer_list(&mut rt, &listing("folders_internet"));
        rt.frame(1.);
        press(&mut rt, keys::ADD);
        let sent = installs();
        assert_eq!(sent.len(), 2, "{case}");
        assert_eq!(sent[0], sent[1], "{case}: the same install");
    }
}

/// A program changed since the save leaves only Close, whether Service
/// Connections says so or the settings do.
#[test]
fn a_changed_program_leaves_only_close() {
    for by in [By::Pointer, By::Keyboard] {
        for refused in [true, false] {
            let mut rt;
            if refused {
                rt = loaded();
                by.press(&mut rt, keys::ADD);
                answer_install(&mut rt, "server_changed");
            } else {
                rt = saved();
                let other = json!({ "access": "full", "command": "notes-index" });
                answer_settings(&mut rt, Some(show_entry(&other)));
            }
            assert!(shows(&rt, page::CHANGED), "{by:?}, {refused}");
            assert!(!shows(&rt, page::SAVED), "it says so already");
            for gone in [keys::ADD, keys::CANCEL, keys::BACK, keys::TRY_LOADING] {
                assert!(element(&rt, gone).is_none(), "{by:?}, {refused}: {gone}");
            }
            wait(&mut rt, "Close has the keyboard", |rt| {
                focused(rt).as_deref() == Some(keys::CLOSE)
            });
            let before = counts(&rt);
            rt.update(|s, _| reads::changed_for_test(s));
            settle(&mut rt);
            assert_eq!(counts(&rt), before, "{by:?}, {refused}: no more reads");
            by.press(&mut rt, keys::CLOSE);
            settle(&mut rt);
            assert!(opened(&rt).is_none(), "{by:?}, {refused}");
            assert_eq!(installs().len(), usize::from(refused));
        }
    }
}

#[test]
fn a_service_connections_too_old_is_told_and_the_program_stays_saved() {
    let mut rt = loaded();
    press(&mut rt, keys::ADD);
    answer(
        &mut rt,
        "connections.add_mcp",
        refusal("unknown_method", None),
    );
    assert!(shows(&rt, words::TOO_OLD));
    assert!(shows(&rt, page::SAVED));
    assert_eq!(sent_so_far(&rt).installs, 1);
    assert_eq!(sent_so_far(&rt).plans, 1);
}

/// A lost answer is settled by one read of the overview. It never leads to
/// another install by itself.
#[test]
fn a_lost_install_is_settled_by_one_overview() {
    for listed in [true, false] {
        let mut rt = loaded();
        press(&mut rt, keys::ADD);
        let before = counts(&rt);
        answer(&mut rt, "connections.add_mcp", lost());
        assert_eq!(counts(&rt)[2], before[2] + 1);
        assert!(shows(&rt, words::UNCERTAIN));
        assert!(!shows(&rt, page::SAVED), "it may be installed");
        let rows = if listed {
            vec![local_row()]
        } else {
            Vec::new()
        };
        answer(&mut rt, "connections.overview", overview(rows));
        assert_eq!(installs().len(), 1);
        if listed {
            assert!(element(&rt, keys::CLOSE).is_some());
            assert!(element(&rt, keys::ADD).is_none());
        } else {
            assert!(shows(&rt, words::MAYBE_NOT_ADDED));
            assert!(enabled(&rt, keys::ADD), "a fresh press may follow");
        }
    }
}

/// An install that never left this computer says so for certain: nothing has
/// to be settled, and nothing is read.
#[test]
fn an_install_that_cant_be_sent_says_that_nothing_was() {
    let mut rt = loaded();
    let before = counts(&rt);
    rt.update(|s, _| {
        let candidates = runtime::candidates(s);
        let link = runtime::link(s);
        let install = super::super::super::opened(s, crate::state::FIRST)
            .and_then(|opened| opened.stdio.install())
            .unwrap();
        let mut approval = install.approval(false, &candidates, link).unwrap();
        // No request is built for a name the rules refuse.
        approval.plan.name = " ".into();
        let attempt = runtime::begin_local(s, &approval).unwrap();
        super::super::super::opened_mut(s, crate::state::FIRST)
            .and_then(|opened| opened.stdio.install_mut())
            .unwrap()
            .pressed(attempt);
        runtime::send_local(s, &approval, attempt);
    });
    settle(&mut rt);
    assert!(!shows(&rt, words::UNCERTAIN) && !shows(&rt, words::MAYBE_NOT_ADDED));
    let install = program(&rt).install().unwrap();
    assert!(matches!(
        install.notice(),
        Some(alfonso_core::panes::catalog::add_server::dialog::Notice::NotSent { .. })
    ));
    assert_eq!(counts(&rt), before, "nothing is read to settle it");
    assert!(installs().is_empty());
    assert!(!runtime::local_held(&rt.state, SLUG));
    assert!(enabled(&rt, keys::ADD));
}

/// The saved program as the overview lists it once it is installed.
fn local_row() -> Value {
    let recorded: Value =
        serde_json::from_str(super::super::local::LOCAL).expect("a recorded overview");
    let mut row = recorded["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "local" && !row["connection_id"].is_null())
        .expect("an installed local server")
        .clone();
    row["plugin"] = json!(format!("@local/plugin-{SLUG}"));
    row["server"] = json!(SLUG);
    row
}

/// What an old daemon link still answers counts for nothing on the new one,
/// where both reads go once more.
#[test]
fn a_new_link_reads_both_again_and_hears_nothing_from_the_old_one() {
    let mut rt = saved();
    let before = counts(&rt);
    relink(&mut rt, None);
    relink(&mut rt, Some(2));
    assert_eq!(
        counts(&rt),
        [before[0] + 1, before[1] + 1, before[2], before[3]]
    );
    answer_settings(&mut rt, Some(show_of(&[SLUG])));
    answer_list(&mut rt, &listing("full"));
    assert!(shows(&rt, page::WAITING), "the old link's answers");
    answer_settings(&mut rt, Some(show_entry(&entry())));
    answer_list(&mut rt, &listing("folders_internet"));
    assert!(enabled(&rt, keys::ADD));
    // A press drawn on the old link sends nothing on the next one.
    let kept = super::super::super::stdio::saving::as_drawn(&rt.state, crate::state::FIRST)
        .expect("Install server can be pressed");
    relink(&mut rt, Some(3));
    answer_settings(&mut rt, Some(show_entry(&entry())));
    answer_list(&mut rt, &listing("folders_internet"));
    assert!(enabled(&rt, keys::ADD));
    rt.update(|s, tx| kept(s, tx));
    settle(&mut rt);
    assert!(installs().is_empty());
}

/// Closing during an install sends nothing more. Its slug stays held until
/// it ends, also for the Catalog's own list, and the late answer closes no
/// other opening.
#[test]
fn closing_during_an_install_sends_nothing_more() {
    let mut rt = loaded();
    press(&mut rt, keys::ADD);
    rt.update(crate::dialog::close);
    settle(&mut rt);
    let before = counts(&rt);
    assert!(runtime::local_held(&rt.state, SLUG));
    open(&mut rt);
    settle(&mut rt);
    let opening = opened(&rt).unwrap().core.opening();
    let overviews = count("connections.overview");
    answer(&mut rt, "connections.add_mcp", lost());
    assert!(!runtime::local_held(&rt.state, SLUG));
    assert_eq!(
        opened(&rt).map(|opened| opened.core.opening()),
        Some(opening)
    );
    assert_eq!(
        count("connections.overview"),
        overviews,
        "nothing settles it"
    );
    assert_eq!(installs().len(), 1);
    assert_eq!(
        counts(&rt),
        before.map(|count| count + 1),
        "one new opening"
    );
}

/// Another window takes the page over: the same program and picks, both
/// reads sent again, and nothing pressed.
#[test]
fn a_second_window_takes_the_page_over() {
    let mut rt = loaded();
    let id = offered(&rt)[0].clone();
    press(&mut rt, &keys::pick(&id));
    let before = counts(&rt);
    rt.update(|s, _| {
        s.open_test_window("b");
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some("b")).gate = Gate::settled(now);
    });
    crate::dialog::one_holder::answer_raises(Activation::Denied);
    rt.set_window_key(Some("b"));
    rt.update(super::super::super::open);
    rt.set_window_key(None);
    settle(&mut rt);
    assert!(opened(&rt).is_none(), "one window at most shows it");
    let moved = super::super::super::opened(&rt.state, Some("b")).expect("it moved");
    let install = moved.stdio.install().expect("the page after the save");
    assert_eq!(install.opening(), moved.core.opening());
    assert_eq!(install.slug(), SLUG);
    assert_eq!(install.picks().len(), 1);
    assert_eq!(install.shows(), page::Shows::Waiting);
    assert_eq!(
        counts(&rt),
        [before[0] + 1, before[1] + 1, before[2], before[3]]
    );
    assert!(installs().is_empty());
}

/// Closing the page keeps the program. The Catalog lists it as not installed
/// only once an overview does; the app adds no row of its own.
#[test]
fn a_program_left_for_later_shows_in_the_catalog_when_the_overview_lists_it() {
    let mut rt = saved();
    assert!(shows(&rt, page::SAVED));
    rt.update(crate::dialog::close);
    settle(&mut rt);
    assert!(opened(&rt).is_none());
    rt.update(|s, _| {
        let (_, scene) = crate::scene_table::picture_scenes()
            .iter()
            .find(|(name, _)| *name == "catalog-mcp-servers")
            .expect("the Catalog's picture");
        scene(s);
    });
    settle(&mut rt);
    let rows = |rt: &Runtime<App>| {
        rows_of(rt, "not-installed")
            .into_iter()
            .filter(|key| key.contains(SLUG))
            .count()
    };
    for (lists_it, seen) in [(false, 0), (true, 1)] {
        let mut listed: Value =
            serde_json::from_slice(&super::super::local::listed_at(&"9".repeat(64)).unwrap())
                .unwrap();
        if lists_it {
            let connections = listed["connections"].as_array_mut().unwrap();
            let mut row = connections.last().unwrap().clone();
            row["server"] = json!(SLUG);
            row["name"] = json!(SLUG);
            connections.push(row);
        }
        rt.update(|s, _| crate::source::connections::read_overview_again(s));
        answer(&mut rt, "connections.overview", body(listed));
        assert_eq!(rows(&rt), seen, "{:?}", rows_of(&rt, "not-installed"));
        assert!(
            rows_of(&rt, "not-installed")
                .iter()
                .any(|key| key.contains(LISTED)),
            "the recorded one is there"
        );
    }
    assert!(installs().is_empty());
}
