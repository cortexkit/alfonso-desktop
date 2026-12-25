//! What a saved result says once this computer approves a release here.
//! The Install of the persona keeps its own parts and its list of
//! computers, and says "Needs approval" for this computer, shown and
//! spoken, while the persona itself is unmarked and only its flow is
//! marked; the approval's own receipt lists this computer alone, and
//! neither its loss, its status read nor its success reads another
//! computer's list again. A paired computer that stops sharing leaves the
//! Install's list, and once paired again is read once afresh. A receipt
//! read after a reconnect to another computer of the same name says its
//! status is unknown, and an unnamed computer is called "this computer".

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use alfonso_core::panes::catalog::review::computers::NOT_READY;
use alfonso_core::panes::catalog::review::words;
use alfonso_core::wire::Op;
use alfonso_core::wire::conn::PairedLink;
use serde_json::json;

use super::*;
use crate::panes::catalog::review::results::review_key;
use crate::panes::catalog::review::{ACT, CANCEL, INSTALL};

/// The second flow the recorded Install of the persona brings.
const REMINDER: &str = "@example/flow-remind-at";

/// The paired computers, by the fingerprint their pairing is read over,
/// the box id of the daemon on each, and the display name each was given.
/// The fingerprints and box ids are made up.
const PAIRED: [(&str, &str, &str); 2] = [
    ("test-device-office", "box-office", "Office"),
    ("test-device-workshop", "box-workshop", "Workshop"),
];

/// The recorded unmarked flow row, renamed to the second flow, which no
/// recording lists, with `here` set to `here`.
fn reminder(here: &str) -> Value {
    let mut row = row_of(&mut transition(NEITHER), FLOW).clone();
    row["name"] = json!(REMINDER);
    row["here"] = json!(here);
    row
}

/// What this computer lists once the persona is installed: [`linked`],
/// in which only the flow needs approval here, and the second flow.
fn after_install() -> Value {
    let mut list = linked();
    rows(&mut list).push(reminder("active"));
    list
}

/// What this computer lists once the flow is approved: the recorded list
/// in which neither release needs approval, every release ready to use.
fn after_approval() -> Value {
    let mut list = transition(NEITHER);
    for row in rows(&mut list).iter_mut() {
        row["here"] = json!("active");
    }
    rows(&mut list).push(reminder("active"));
    list
}

/// Pairs Office and Workshop with this computer, each answering its
/// installed list with all three releases ready, every read kept in
/// `reads`. The pairings name no link: links that send nothing would have
/// the app rebuild the fleet from the empty test data and hide Catalog.
fn pair(s: &mut App, reads: &Arc<Mutex<Vec<String>>>) {
    let devices: Vec<Value> = PAIRED
        .iter()
        .map(|(fingerprint, _, name)| {
            json!({
                "fingerprint": fingerprint, "name": name,
                "device_class": "computer", "tunnel": "established",
            })
        })
        .collect();
    let (inventory, errors) = alfonso_core::wire::computers::inventory(
        &serde_json::to_vec(&json!({"devices": devices})).unwrap(),
    )
    .unwrap();
    assert!(errors.is_empty());
    let boxes: Vec<(&str, &str)> = PAIRED
        .iter()
        .map(|(fingerprint, box_id, _)| (*fingerprint, *box_id))
        .collect();
    s.data
        .links
        .stand_in(&boxes, Vec::<(String, Option<Arc<dyn PairedLink>>)>::new());
    s.data.computers.inventory = Some(inventory);
    let kept = Arc::clone(reads);
    Shown::quiet(&mut s.data.cloud_catalog).paired_calls = Some(Arc::new(move |computer| {
        kept.lock().unwrap().push(computer.to_owned());
        Ok(serde_json::to_vec(&after_approval()).unwrap())
    }));
}

/// Connects each paired computer over a link that sends nothing, once the
/// app has taken in the pairings, so their lists are read through the
/// stand-in [`pair`] set up.
fn connect(s: &mut App) {
    let links: Vec<(String, Arc<dyn PairedLink>)> = PAIRED
        .iter()
        .map(|(fingerprint, _, _)| {
            (
                (*fingerprint).to_owned(),
                crate::source::reach::scene_link(),
            )
        })
        .collect();
    Shown::apply(&mut s.data.computer_bindings, |held| {
        !held.resolve(links).is_empty()
    });
}

/// What each computer row of the dialog on top says to a screen reader, in
/// order. The dialog on top comes first in the window's tree; the rows of
/// a result it covers, or of the side, start again from the first.
fn computer_rows(rt: &Runtime<App>) -> Vec<String> {
    let mut rows = Vec::new();
    for e in rt.elements().iter().filter(|e| !e.exiting) {
        let Some(at) = e
            .key
            .as_deref()
            .and_then(|key| key.strip_prefix("catalog-review-computer-"))
            .and_then(|at| at.parse::<usize>().ok())
        else {
            continue;
        };
        if at != rows.len() {
            break;
        }
        rows.push(e.label.clone().unwrap_or_default());
    }
    rows
}

/// Installs the persona from its side as recorded, and waits for the
/// Install's saved result: this computer still has to approve the flow,
/// so its row needs approval, shown and spoken.
fn install_persona(rt: &mut Runtime<App>, here: &Here) {
    pick(rt, PERSONA, Pick::Package(PERSONA.into()));
    let action = format!("catalog-{}-action", pane_of(rt, Component::Package));
    until(rt, "Install", |rt| {
        super::super::control(rt, &action).is_some_and(|e| !e.disabled)
    });
    press(rt, &action);
    until(rt, "Install ready", |rt| approve(rt) == Some(true));
    here.queue_then(
        Op::CatalogReviewApply,
        super::super::recorded(scenes::CTO, "apply"),
        after_install(),
    );
    press(rt, INSTALL);
    until(rt, "the Install's result", |rt| {
        computer_rows(rt).first().map(String::as_str) == Some(NEEDS)
    });
    assert!(shows(rt, "Needs approval"));
}

/// This computer's row of a result while it still has to approve a part.
const NEEDS: &str = "Studio \u{b7} This computer: Needs approval";

/// From the Install's result, this computer's Review… opens the
/// persona's approval; its answer is lost, then its status, read by its
/// own key, says it was saved, and what's installed is read again.
/// Returns the approval's key once its receipt is ready.
fn approve_from_the_result(rt: &mut Runtime<App>, here: &Here) -> String {
    until(rt, "this computer's Review\u{2026}", |rt| {
        super::super::control(rt, &review_key(0)).is_some_and(|e| !e.disabled)
    });
    press(rt, &review_key(0));
    until(rt, "Approve ready", |rt| {
        approve(rt) == Some(true) && shows(rt, &words::approval_heading("Studio", false))
    });
    assert_eq!(
        here.sent(Op::CatalogReviewPrepare)[1],
        json!({"change": {"approve_here": {"name": PERSONA, "version": "1.0.0"}}, "review": "v2"})
    );
    here.queue(Op::CatalogReviewApply, lost());
    press(rt, INSTALL);
    until(rt, "the approval's answer lost", |rt| {
        shows(rt, &lost_words("Studio"))
    });
    let key = attempt_key(rt).expect("the approval sent");
    here.queue_then(Op::CatalogReviewStatus, status_applied(), after_approval());
    press(rt, ACT);
    until(rt, "the receipt, ready", |rt| {
        shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
            && computer_rows(rt) == ["Studio \u{b7} This computer: Ready to use"]
    });
    assert!(shows(rt, "The persona and its flow are ready."));
    assert_eq!(here.status_keys(), std::slice::from_ref(&key));
    key
}

/// The Install of the persona is saved with this computer still to
/// approve its flow, while the persona itself is unmarked: this computer's
/// row needs approval, shown and spoken. The approval opened from that
/// result has a receipt of its own that names the flow alone and lists
/// this computer alone; once it closes, the package's side still shows
/// the Install's own result, of its three releases, now all ready.
#[test]
fn the_install_keeps_its_own_result_and_the_receipt_lists_this_computer_alone() {
    let here = Here::new(list(Vec::new()));
    let mut rt = window(SIZE, &here, vec![public(PERSONA, "persona", "1.0.0")]);
    install_persona(&mut rt, &here);
    assert!(spoken(&rt, NEEDS));
    assert_eq!(computer_rows(&rt).first().map(String::as_str), Some(NEEDS));
    approve_from_the_result(&mut rt, &here);
    press(&mut rt, CANCEL);
    // The receipt covered the Install's result, which shows again.
    until(&mut rt, "the receipt closed", |rt| {
        reviewing(rt) && !shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
    });
    // Nothing here needs approval any more, so the directory that names
    // this computer is no longer followed, and the result calls it this
    // computer.
    until(&mut rt, "the Install's result again", |rt| {
        computer_rows(rt).first().map(String::as_str) == Some("This computer: Ready to use")
    });
    assert!(shows(&rt, "All listed versions are ready."));
    assert!(!shows(&rt, "The persona and its flow are ready."));
    assert_eq!(here.count(Op::CatalogReviewApply), 2);
}

/// The same, with Office and Workshop paired: the Install's result lists
/// each by name, its own list read once. Neither the approval's loss, its
/// status read nor its success reads a paired computer's list again, the
/// receipt lists this computer alone, and the Install's saved result keeps
/// its three releases.
///
/// The computers are paired once the Install's result is open: pairing in
/// a test replaces the sample's fleet behind the dialog, so the Catalog
/// page behind it stops drawing, while the dialog itself goes on.
#[test]
fn the_approval_reads_no_paired_list_again_and_its_receipt_names_no_paired_computer() {
    let here = Here::new(list(Vec::new()));
    let reads = Arc::new(Mutex::new(Vec::new()));
    let mut rt = window(SIZE, &here, vec![public(PERSONA, "persona", "1.0.0")]);
    install_persona(&mut rt, &here);
    let kept = reads.clone();
    rt.update(move |s, _| pair(s, &kept));
    settle(&mut rt, 3);
    rt.update(|s, _| connect(s));
    until(&mut rt, "every computer's row", |rt| {
        computer_rows(rt).len() == 3
    });
    settle(&mut rt, 5);
    assert_eq!(
        computer_rows(&rt),
        [
            NEEDS.to_owned(),
            "Office: Ready to use".to_owned(),
            "Workshop: Ready to use".to_owned(),
        ]
    );
    let mut asked = reads.lock().unwrap().clone();
    asked.sort();
    assert_eq!(asked, ["test-device-office", "test-device-workshop"]);

    let key = approve_from_the_result(&mut rt, &here);
    settle(&mut rt, 5);
    // The receipt on top lists this computer alone; Office and Workshop
    // stay in the Install's result it covers.
    assert_eq!(
        computer_rows(&rt),
        ["Studio \u{b7} This computer: Ready to use"]
    );
    assert_eq!(
        reads.lock().unwrap().len(),
        2,
        "the approval read a paired list"
    );
    let attempts = &rt.state.data.cloud_catalog.reviews.attempts;
    let install = attempts
        .saved_fleet(crate::source::catalog_reads::reviews::HERE, PERSONA)
        .expect("the Install's saved result");
    assert_ne!(
        install.tuple.request(),
        attempts.get(&key).unwrap().tuple.request()
    );
    assert_eq!(
        install.parts,
        [release(FLOW), release(REMINDER)],
        "the Install's own parts"
    );
    assert_eq!(here.count(Op::CatalogReviewApply), 2);
}

/// The flow is approved on Studio, ready there. A reconnect reaches
/// another computer also named Studio, whose list says the same: the
/// receipt keeps its sentence, but its row names Studio alone and says
/// its status is unknown, before and after that computer's list is read.
#[test]
fn a_receipt_after_a_reconnect_to_another_computer_of_the_same_name_says_status_unknown() {
    let mut ready = transition(NEITHER);
    for row in rows(&mut ready).iter_mut() {
        row["here"] = json!("active");
    }
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    ready_review(&mut rt, FLOW, false);
    here.queue_then(Op::CatalogReviewApply, approved(), ready);
    press(&mut rt, INSTALL);
    let receipt = "Approved @example/flow-board-tidy 1.0.0 for Studio.";
    until(&mut rt, "the receipt, ready", |rt| {
        shows(rt, receipt) && computer_rows(rt) == ["Studio \u{b7} This computer: Ready to use"]
    });
    disconnect(&mut rt);
    here.name(Computer {
        machine: OTHER,
        name: Some("Studio"),
    });
    rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(2));
    settle(&mut rt, 3);
    until(&mut rt, "the row's status unknown", |rt| {
        computer_rows(rt) == ["Studio: Status unknown"]
    });
    assert!(shows(&rt, receipt));
    let (_, _, reads) = here.counts();
    rt.update(|s, _| approval_ready_for_test(s));
    until(&mut rt, "the other computer's list read", |rt| {
        here.count(Op::CatalogInstalled) > reads && list_current(rt)
    });
    settle(&mut rt, 10);
    assert_eq!(computer_rows(&rt), ["Studio: Status unknown"]);
    assert!(shows(&rt, receipt));
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert_eq!(here.count(Op::CatalogReviewStatus), 0);
}

/// A computer the directory gives no name is "this computer" throughout:
/// the heading, Approve, and the receipt with its row.
#[test]
fn an_unnamed_computer_is_this_computer_from_review_to_receipt() {
    let here = Here::new(transition(FLOW_ONLY));
    here.name(Computer {
        machine: STUDIO,
        name: None,
    });
    let mut rt = window(SIZE, &here, Vec::new());
    ready_review(&mut rt, FLOW, false);
    assert!(shows(&rt, &words::approval_heading("this computer", false)));
    assert!(spoken(&rt, &words::approve_on("this computer")));
    assert!(
        !super::super::lines(&rt)
            .iter()
            .any(|line| line.contains(STUDIO))
    );
    here.queue(Op::CatalogReviewApply, approved());
    press(&mut rt, INSTALL);
    until(&mut rt, "the receipt", |rt| {
        shows(
            rt,
            "Approved @example/flow-board-tidy 1.0.0 for this computer.",
        )
    });
    let row = computer_rows(&rt);
    assert_eq!(row.len(), 1);
    assert!(row[0].starts_with("This computer: "), "{row:?}");
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
}

/// Shares the paired computers named in `paired` with this computer, each
/// over the link given, as the account's pairings and the app's bindings
/// would: the computers left out stop sharing and are unbound. A computer
/// kept on the same link keeps its binding; a new link is a new binding.
fn share(rt: &mut Runtime<App>, paired: &[(&'static str, Arc<dyn PairedLink>)]) {
    let paired = paired.to_vec();
    rt.update(move |s, _| {
        let shared: Vec<(&str, &str, &str)> = PAIRED
            .iter()
            .filter(|(fingerprint, _, _)| paired.iter().any(|(one, _)| one == fingerprint))
            .copied()
            .collect();
        let devices: Vec<Value> = shared
            .iter()
            .map(|(fingerprint, _, name)| {
                json!({
                    "fingerprint": fingerprint, "name": name,
                    "device_class": "computer", "tunnel": "established",
                })
            })
            .collect();
        let (inventory, errors) = alfonso_core::wire::computers::inventory(
            &serde_json::to_vec(&json!({"devices": devices})).unwrap(),
        )
        .unwrap();
        assert!(errors.is_empty());
        let boxes: Vec<(&str, &str)> = shared
            .iter()
            .map(|(fingerprint, box_id, _)| (*fingerprint, *box_id))
            .collect();
        // The pairings name each computer's link, so the app's own sync of
        // links to computers binds exactly these.
        s.data.links.stand_in(
            &boxes,
            paired
                .iter()
                .map(|(fingerprint, link)| ((*fingerprint).to_owned(), Some(link.clone())))
                .collect::<Vec<_>>(),
        );
        s.data.computers.inventory = Some(inventory);
        let links: Vec<(String, Arc<dyn PairedLink>)> = paired
            .iter()
            .map(|(fingerprint, link)| ((*fingerprint).to_owned(), link.clone()))
            .collect();
        Shown::apply(&mut s.data.computer_bindings, |held| {
            !held.resolve(links).is_empty()
        });
    });
}

/// The words of the row of the computer named `name` in the result shown.
fn row_lines(rt: &Runtime<App>, name: &str) -> Vec<String> {
    let elements = rt.elements();
    let Some(row) = elements.iter().find(|e| {
        !e.exiting
            && e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("catalog-review-computer-"))
            && e.label
                .as_deref()
                .is_some_and(|label| label.starts_with(&format!("{name}: ")))
    }) else {
        return Vec::new();
    };
    elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(&format!("{}/", row.path)))
        .filter_map(|e| e.text.clone())
        .collect()
}

/// With Office and Workshop paired, the Install's result lists both, ready,
/// each read once. Workshop stops sharing: it leaves the list, nothing is
/// read, and Office and this computer's approval stand as they were. Paired
/// again over a new link, Workshop is read once more, alone, and shows what
/// its list says now (the persona waiting there), never what it said before
/// it stopped. None of it sends a write or a prepare, and the approval
/// opened from the result after it reads no paired list.
#[test]
fn a_computer_that_stops_sharing_and_is_paired_again_is_read_once_afresh() {
    const OFFICE: &str = "test-device-office";
    const WORKSHOP: &str = "test-device-workshop";
    let here = Here::new(list(Vec::new()));
    let mut rt = window(SIZE, &here, vec![public(PERSONA, "persona", "1.0.0")]);
    install_persona(&mut rt, &here);
    let reads = Arc::new(Mutex::new(Vec::<String>::new()));
    let lists = Arc::new(Mutex::new(HashMap::from([
        (OFFICE.to_owned(), after_approval()),
        (WORKSHOP.to_owned(), after_approval()),
    ])));
    let (kept, held) = (reads.clone(), lists.clone());
    rt.update(move |s, _| {
        Shown::quiet(&mut s.data.cloud_catalog).paired_calls = Some(Arc::new(move |computer| {
            kept.lock().unwrap().push(computer.to_owned());
            Ok(serde_json::to_vec(&held.lock().unwrap()[computer]).unwrap())
        }));
    });
    let office: Arc<dyn PairedLink> = crate::source::reach::scene_link();
    share(
        &mut rt,
        &[
            (OFFICE, office.clone()),
            (WORKSHOP, crate::source::reach::scene_link()),
        ],
    );
    let both = [
        NEEDS.to_owned(),
        "Office: Ready to use".to_owned(),
        "Workshop: Ready to use".to_owned(),
    ];
    until(&mut rt, "both paired computers ready", |rt| {
        computer_rows(rt) == both
    });
    settle(&mut rt, 5);
    let mut asked = reads.lock().unwrap().clone();
    asked.sort();
    assert_eq!(asked, [OFFICE, WORKSHOP]);
    let sent = here.counts();
    let review_here =
        |rt: &Runtime<App>| super::super::control(rt, &review_key(0)).is_some_and(|e| !e.disabled);
    assert!(review_here(&rt));

    share(&mut rt, &[(OFFICE, office.clone())]);
    until(&mut rt, "Workshop gone", |rt| {
        computer_rows(rt) == both[..2]
    });
    settle(&mut rt, 5);
    assert_eq!(computer_rows(&rt), both[..2]);
    assert!(!shows(&rt, "Workshop"));
    assert_eq!(reads.lock().unwrap().len(), 2, "a list was read");
    assert!(review_here(&rt));
    assert_eq!(here.counts(), sent);

    let mut waiting = after_approval();
    let persona = row_of(&mut waiting, PERSONA);
    persona["here"] = json!("waiting");
    persona["waiting_for"] = json!(["prefrontal"]);
    lists.lock().unwrap().insert(WORKSHOP.to_owned(), waiting);
    share(
        &mut rt,
        &[
            (OFFICE, office),
            (WORKSHOP, crate::source::reach::scene_link()),
        ],
    );
    let workshop_now = format!("Workshop: {NOT_READY}");
    until(&mut rt, "Workshop back, as it is now", |rt| {
        computer_rows(rt).get(2) == Some(&workshop_now)
    });
    settle(&mut rt, 5);
    assert_eq!(
        computer_rows(&rt),
        [NEEDS.to_owned(), both[1].clone(), workshop_now]
    );
    assert!(
        row_lines(&rt, "Workshop")
            .iter()
            .any(|line| line == "Waiting for Agent Coordination."),
        "{:?}",
        row_lines(&rt, "Workshop")
    );
    assert_eq!(
        reads.lock().unwrap()[2..],
        [WORKSHOP],
        "not one read of Workshop alone"
    );
    assert!(review_here(&rt));
    assert_eq!(here.counts(), sent);

    approve_from_the_result(&mut rt, &here);
    settle(&mut rt, 5);
    // The receipt on top lists this computer alone.
    assert_eq!(
        computer_rows(&rt),
        ["Studio \u{b7} This computer: Ready to use"]
    );
    assert_eq!(
        reads.lock().unwrap().len(),
        3,
        "the approval read a paired list"
    );
    assert_eq!(here.count(Op::CatalogReviewApply), 2);
}

/// What this computer's failed build is reported as: the module that uses
/// the packages didn't answer its check.
const FAILED_BUILD: &str = "Automations, which uses these packages, didn\u{2019}t answer its check. It tries again by itself.";

/// The Install of the persona saved, Office and Workshop paired with all
/// three releases ready there, and this computer's list read again after
/// its last attempt to build its packages failed, every release still
/// waiting: returns the window, once this computer's row says it couldn't
/// update, the stand-in for this computer, and the list it holds.
fn failing_here(size: (f32, f32)) -> (Runtime<App>, Here, Value) {
    let here = Here::new(list(Vec::new()));
    let reads = Arc::new(Mutex::new(Vec::new()));
    let mut rt = window(size, &here, vec![public(PERSONA, "persona", "1.0.0")]);
    install_persona(&mut rt, &here);
    let kept = reads.clone();
    rt.update(move |s, _| pair(s, &kept));
    settle(&mut rt, 3);
    rt.update(|s, _| connect(s));
    until(&mut rt, "every computer's row", |rt| {
        computer_rows(rt).len() == 3
    });
    let mut failing = after_approval();
    for row in rows(&mut failing).iter_mut() {
        row["here"] = json!("waiting");
    }
    failing["result"]["pending_error"] =
        json!({"code": "consumer_unavailable", "module_id": "basal"});
    here.set(failing.clone());
    notice(&mut rt);
    until(&mut rt, "this computer couldn't update", |rt| {
        computer_rows(rt)
            .first()
            .is_some_and(|row| row.ends_with(": Couldn\u{2019}t update"))
    });
    (rt, here, failing)
}

/// Once the Install is saved, the dialog names the package by the title its
/// listing gives, and goes on doing so when the listing moves on to another
/// release. The exact name isn't drawn, but a screen reader says it.
#[test]
fn the_result_keeps_the_title_of_the_release_that_was_installed() {
    let (mut rt, _, _) = failing_here(SIZE);
    let mut heads = |version: &'static str| {
        rt.update(move |s, _| {
            let listed = Shown::quiet(&mut s.data.cloud_catalog)
                .packages
                .as_mut()
                .unwrap();
            let listed = listed.iter_mut().find(|one| one.name == PERSONA).unwrap();
            listed.title = Some("Tree Maps".into());
            listed.version = version.into();
        });
        settle(&mut rt, 2);
        let elements = rt.elements();
        let shown = ["Tree Maps", PERSONA].map(|words| {
            elements
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some(words))
        });
        let spoken = elements.iter().any(|e| {
            !e.exiting
                && e.key.as_deref() == Some(crate::panes::catalog::review::META)
                && e.label
                    .as_deref()
                    .is_some_and(|said| said.contains(PERSONA))
        });
        (shown, spoken)
    };
    for version in ["1.0.0", "2.0.0"] {
        assert_eq!(heads(version), ([true, false], true), "{version}");
    }
}

/// This computer's last attempt to build its packages failed while the
/// Install's three releases wait there: its row says it couldn't update and
/// why, once, beside Office and Workshop, ready. The watch's next notice
/// reads the list again, now without the failure: the row is back to
/// waiting and the reason is gone.
#[test]
fn a_failed_build_here_couldnt_update_until_a_read_without_it() {
    let (mut rt, here, mut failing) = failing_here(SIZE);
    let shown = computer_rows(&rt);
    let this = shown[0].split(": ").next().unwrap().to_owned();
    assert_eq!(
        row_lines(&rt, &this)
            .iter()
            .filter(|line| *line == FAILED_BUILD)
            .count(),
        1,
        "{:?}",
        row_lines(&rt, &this)
    );
    assert!(!row_lines(&rt, &this).iter().any(|line| line == NOT_READY));
    assert_eq!(
        shown[1..],
        ["Office: Ready to use", "Workshop: Ready to use"]
    );
    // The build succeeds; the watch's next notice reads the list again.
    failing["result"]
        .as_object_mut()
        .unwrap()
        .remove("pending_error");
    here.set(failing);
    let before = here.count(Op::CatalogInstalled);
    notice(&mut rt);
    until(&mut rt, "this computer waiting again", |rt| {
        computer_rows(rt)
            .first()
            .is_some_and(|row| row.ends_with(&format!(": {NOT_READY}")))
    });
    assert!(here.count(Op::CatalogInstalled) > before);
    assert!(!shows(&rt, FAILED_BUILD));
    assert!(
        !super::super::lines(&rt)
            .iter()
            .any(|line| line.contains("tries again"))
    );
    assert_eq!(
        computer_rows(&rt)[1..],
        ["Office: Ready to use", "Workshop: Ready to use"]
    );
}

/// A picture of the Install's result with this computer's build failed,
/// at 1280 by 800 points, written to `$UPDATE_FAILED_PICTURE_OUT`. Run by
/// hand:
///
/// `UPDATE_FAILED_PICTURE_OUT=<folder> cargo test --bin alfonso-desktop -- \
///  --ignored approving::results::picture_a_failed_build_here`
#[test]
#[ignore = "writes a picture; requires a headless graphics adapter"]
fn picture_a_failed_build_here() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("UPDATE_FAILED_PICTURE_OUT")
            .expect("UPDATE_FAILED_PICTURE_OUT names a folder"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let (mut rt, _, _) = failing_here(SIZE);
    settle(&mut rt, 10);
    let mut pictures = crate::screen_tests::gpu::Pictures::sized(SIZE.0 as u32, SIZE.1 as u32);
    let rgba = pictures.capture(&mut rt);
    rune::render::write_png(
        &dir.join("update-failed-1280x800.png"),
        SIZE.0 as u32,
        SIZE.1 as u32,
        &rgba,
    )
    .unwrap();
}
