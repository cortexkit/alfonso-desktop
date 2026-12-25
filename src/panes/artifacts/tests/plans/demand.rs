//! How the Artifacts place's reads are shared out among windows: each list
//! read once for every window that shows it, no more than four at once, a
//! read let go once no window shows its list, and the Projects registry
//! read again when a window begins to show the No workspace bucket.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use alfonso_core::wire::Op;
use alfonso_core::wire::artifacts::MAX_READS;

use super::*;

const REGISTRY: &str = include_str!("../../../../../fixtures/projects-place-v1/list.json");

fn projects(ids: &[&str]) -> Vec<Choice> {
    ids.iter().map(|id| project(id)).collect()
}

/// The key of project `id`'s list.
fn of(id: &str) -> String {
    scope(None, Some(id), None)
}

/// How many of the place's reads are under way on this computer.
fn under_way(rt: &Runtime<App>) -> usize {
    rt.state.data.artifacts.place_reads()
}

/// The read of list `key` answers now, with no rows.
fn answer_now(rt: &mut Runtime<App>, key: &str) {
    let key = key.to_owned();
    rt.update(move |s, _| {
        answer(
            &mut |fresh, page| s.data.apply_artifact_page(&key, fresh, Ok(page), &[]),
            false,
            Reply::default(),
        );
    });
}

/// The main window shows projects p3 to p6 and the second window p1 to p4:
/// six lists, of which p3 and p4 are read once for both. Four are read at
/// once; the fifth begins when one answers. When the second window closes,
/// the read of p2, which only it showed, is let go, and those of p3 and p4,
/// which the main window still shows, go on without being asked again.
/// When no window shows the place, every read is let go, and each list is
/// asked again when the place comes back.
#[test]
fn six_lists_in_two_windows_are_read_four_at_a_time_and_a_closed_window_keeps_shared_reads() {
    let (mut rt, b) = two_windows();
    let reads = Reads::default();
    let sent = reads.clone();
    rt.update(|s, tx| {
        live(s);
        s.windows.get_mut(tx.window_key()).rail_list.choices = projects(&["p3", "p4", "p5", "p6"]);
        s.open_view_keyed("Artifacts", tx);
    });
    in_window(&mut rt, &b, |s, tx| {
        s.windows.get_mut(tx.window_key()).rail_list.choices = projects(&["p1", "p2", "p3", "p4"]);
        s.open_view_keyed("Artifacts", tx);
    });
    // The connection stands in once both windows show the place. Nothing
    // answers until the test says.
    rt.update(move |s, _| s.panes.artifacts.place_calls = Some(replying(&sent, |_, _| None)));
    settle(&mut rt, 3);
    let asked = |reads: &Reads| -> Vec<String> {
        reads.borrow().iter().map(|(key, _)| key.clone()).collect()
    };
    assert_eq!(asked(&reads), ["p1", "p2", "p3", "p4"].map(of));
    assert_eq!(under_way(&rt), MAX_READS);
    settle(&mut rt, 3);
    assert_eq!(reads.borrow().len(), MAX_READS, "p5 and p6 wait their turn");

    answer_now(&mut rt, &of("p1"));
    settle(&mut rt, 2);
    assert_eq!(asked(&reads)[MAX_READS..], [of("p5")]);
    assert_eq!(under_way(&rt), MAX_READS);

    assert!(rt.request_close_window(&b));
    settle(&mut rt, 3);
    assert_eq!(
        asked(&reads)[MAX_READS..],
        [of("p5"), of("p6")],
        "p2's turn went to p6, and nothing the main window shows was read again"
    );
    assert_eq!(under_way(&rt), MAX_READS);

    rt.update(|s, tx| s.open_view_keyed("Rooms", tx));
    settle(&mut rt, 2);
    assert_eq!(under_way(&rt), 0, "no window shows the place");
    rt.update(|s, tx| s.open_view_keyed("Artifacts", tx));
    settle(&mut rt, 2);
    assert_eq!(
        asked(&reads)[MAX_READS + 2..],
        ["p3", "p4", "p5", "p6"].map(of),
        "the reads let go are asked again"
    );
}

/// The enumerate reply of the Projects place's samples, where project
/// pj-notes stands in no workspace: whole, or without its workspaces, as a
/// registry that answered only in part.
fn registry(whole: bool) -> Vec<u8> {
    let rows: Vec<Value> = serde_json::from_str(REGISTRY).unwrap();
    let mut reply = rows.into_iter().find(|row| row["case"] == "list").unwrap()["reply"].clone();
    if !whole {
        reply["result"]
            .as_object_mut()
            .unwrap()
            .remove("workspaces");
    }
    serde_json::to_vec(&reply).unwrap()
}

/// The No workspace bucket reads the projects the registry places in no
/// workspace. The registry is read when the first window begins to show
/// it, not again for a second window or as frames pass, and again when a
/// window shows it after none did. Until the registry has answered with
/// both its workspaces and its projects, the list says it may lack rows
/// rather than that it is empty.
#[test]
fn the_registry_is_read_when_no_workspace_comes_into_sight_and_the_list_is_partial_until_whole() {
    const PARTIAL: &str = "Showing the last artifacts read. The latest read failed.";
    let (mut rt, b) = two_windows();
    let reads = Reads::default();
    let sent = reads.clone();
    let enumerated = Arc::new(AtomicUsize::new(0));
    let whole = Arc::new(AtomicBool::new(false));
    let (counted, answered) = (enumerated.clone(), whole.clone());
    rt.update(move |s, tx| {
        live(s);
        s.data.projects.calls = Some(Arc::new(move |request| {
            assert_eq!(request.op(), Op::ProjectsEnumerate);
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(registry(answered.load(Ordering::SeqCst)))
        }));
        s.panes.artifacts.place_calls = Some(replying(&sent, |_, _| Some(Reply::default())));
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![Choice::NoWorkspace];
        s.open_view_keyed("Artifacts", tx);
    });
    settle(&mut rt, 3);
    assert_eq!(enumerated.load(Ordering::SeqCst), 1);
    assert!(
        top_of(&rt, PARTIAL).is_some(),
        "a registry without its workspaces leaves the list partial"
    );
    in_window(&mut rt, &b, |s, tx| {
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![Choice::NoWorkspace];
        s.open_view_keyed("Artifacts", tx);
    });
    settle(&mut rt, 3);
    rt.with_window(&b, |window| settle(window, 3)).unwrap();
    assert_eq!(
        enumerated.load(Ordering::SeqCst),
        1,
        "one read for every window that shows the bucket"
    );

    whole.store(true, Ordering::SeqCst);
    in_window(&mut rt, &b, |s, tx| s.open_view_keyed("Rooms", tx));
    rt.update(|s, tx| s.open_view_keyed("Rooms", tx));
    settle(&mut rt, 3);
    assert_eq!(enumerated.load(Ordering::SeqCst), 1, "no window shows it");
    rt.update(|s, tx| s.open_view_keyed("Artifacts", tx));
    settle(&mut rt, 3);
    assert_eq!(
        enumerated.load(Ordering::SeqCst),
        2,
        "read again on coming back"
    );
    assert!(read(&reads, &of("pj-notes"), false) >= 1);
    assert!(
        top_of(&rt, PARTIAL).is_none(),
        "the registry answered whole"
    );
    settle(&mut rt, 3);
    assert_eq!(enumerated.load(Ordering::SeqCst), 2, "never on a timer");
}
