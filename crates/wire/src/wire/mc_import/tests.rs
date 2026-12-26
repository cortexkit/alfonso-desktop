use std::cell::RefCell;
use std::path::PathBuf;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::*;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mc-import-v1")
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(folder().join(name)).unwrap_or_else(|_| panic!("no sample {name}"))
}

fn sample(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap()
}

fn refusal(name: &str) -> CallError {
    CallError::Module(serde_json::from_value(sample(name)).expect("a recorded refusal"))
}

/// Runs a future whose calls are all answered at once.
fn ready<T>(future: impl Future<Output = T>) -> T {
    use std::task::{Context, Poll, Waker};
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the recorded calls answer at once"),
    }
}

/// Scans with `replies` answering the pages in turn, and gives what the
/// scan found, the params each page was asked with, and the waits it took.
fn scan_with(
    replies: Vec<Result<Vec<u8>, CallError>>,
) -> (Result<Scan, Failure>, Vec<Value>, Vec<Duration>) {
    let replies = RefCell::new(replies.into_iter());
    let asked = RefCell::new(Vec::new());
    let waited = RefCell::new(Vec::new());
    let result = ready(scan_using(
        |params| {
            asked.borrow_mut().push(params);
            std::future::ready(replies.borrow_mut().next().expect("a reply for each page"))
        },
        |wait| {
            waited.borrow_mut().push(wait);
            std::future::ready(())
        },
    ));
    (result, asked.into_inner(), waited.into_inner())
}

/// The set is its producer's bytes: `SHA256SUMS` lists every file but
/// itself, the README and this app's provenance note, and each one matches.
#[test]
fn the_pinned_samples_are_the_tags_bytes() {
    let sums = String::from_utf8(bytes("SHA256SUMS")).unwrap();
    let mut listed = std::collections::BTreeSet::new();
    for line in sums.lines() {
        let (sum, name) = line.split_once("  ").expect("'<sum>  <name>'");
        assert_eq!(hex::encode(Sha256::digest(bytes(name))), sum, "{name}");
        listed.insert(name.to_owned());
    }
    let held: std::collections::BTreeSet<_> = std::fs::read_dir(folder())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !matches!(name.as_str(), "SHA256SUMS" | "README.md" | "PROVENANCE.md"))
        .collect();
    assert_eq!(held, listed);
    assert_eq!(listed.len(), 60);
}

/// The app's request for a page names the operation and members the
/// sample's does, and hands the cursor back exactly as it came.
#[test]
fn a_page_is_asked_for_as_the_sample_asks() {
    let wanted = sample("scan.request.json");
    let cursor = wanted["params"]["cursor"].as_str().unwrap();
    let (_, _, body) = request(Op::McImportScan, &scan_params(Some(cursor)));
    let sent: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(sent["method"], wanted["method"]);
    assert_eq!(sent["params"]["cursor"], wanted["params"]["cursor"]);
    let keys = |value: &Value| {
        value["params"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&sent), keys(&wanted));
    let first: Value =
        serde_json::from_slice(&request(Op::McImportScan, &scan_params(None)).2).unwrap();
    assert_eq!(first["params"], json!({"limit": PAGE}));
}

/// The sample reply, wrapped in `{"result": …}` as Magic Context sends it,
/// reads whole: the store, both listings, the OpenCode 1 count, and each
/// chat's reason, history and earlier import.
#[test]
fn the_sample_scan_reads_whole() {
    let page = page(&bytes("scan.reply.json")).unwrap();
    let scan = &page.scan;
    assert_eq!(scan.store.state, StoreState::Plugin);
    assert_eq!(scan.store.schema, Some(105));
    assert_eq!(scan.listings.thalamus, Listing::Ok);
    assert_eq!(scan.listings.model_runner, Listing::Unavailable);
    assert_eq!(scan.opencode1_chats, Some(3));
    assert_eq!(scan.chats.len(), 4);
    let [history, unsupported, imported, retired] = &scan.chats[..] else {
        unreachable!()
    };
    assert!(history.importable);
    assert_eq!(
        history.history,
        Some(History {
            summaries: 2,
            highest_tag: 33
        })
    );
    assert_eq!(unsupported.reason, Some(Reason::Unsupported));
    assert_eq!(unsupported.code.as_deref(), Some("unproven_version"));
    assert_eq!(imported.subagent, Subagent::Maybe);
    assert_eq!(imported.reason, Some(Reason::Imported));
    assert_eq!(
        imported.imported.as_ref().map(|one| one.agent_id.as_str()),
        Some("agent-existing")
    );
    assert_eq!(retired.reason, Some(Reason::Retired));
    assert!(page.next.is_some());
    // A bare body, without the `{"result": …}` Magic Context wraps every
    // reply in, isn't taken for a scan.
    let bare = serde_json::to_vec(&sample("scan.reply.json")["result"]).unwrap();
    assert!(super::page(&bare).is_err());
}

#[test]
fn an_unknown_conversion_count_keeps_the_other_chats() {
    let mut reply = sample("scan.reply.json");
    reply["result"]["opencode1_chats"] = Value::Null;
    let first = page(&serde_json::to_vec(&reply).unwrap()).expect("null is a valid count");
    assert_eq!(first.scan.opencode1_chats, None);
    assert_eq!(first.scan.chats.len(), 4);
    reply["result"]
        .as_object_mut()
        .unwrap()
        .remove("opencode1_chats");
    assert!(page(&serde_json::to_vec(&reply).unwrap()).is_err());
    for bad in [json!(-1), json!("0"), json!(false), json!(1.5)] {
        reply["result"]["opencode1_chats"] = bad;
        assert!(page(&serde_json::to_vec(&reply).unwrap()).is_err());
    }
}

#[test]
fn one_unknown_conversion_count_stays_unknown_across_pages() {
    for (a, b, expected) in [
        (None, Some(154), None),
        (Some(154), None, None),
        (Some(0), Some(0), Some(0)),
        (Some(3), Some(3), Some(3)),
    ] {
        let mut first = sample("scan.reply.json");
        first["result"]["listings"] = json!({"thalamus":"ok", "model_runner":"ok"});
        let mut last = first.clone();
        first["result"]["opencode1_chats"] = json!(a);
        last["result"]["opencode1_chats"] = json!(b);
        last["result"]["next"] = Value::Null;
        last["result"]["chats"] = json!([]);
        let (scan, asked, _) = scan_with(vec![
            Ok(serde_json::to_vec(&first).unwrap()),
            Ok(serde_json::to_vec(&last).unwrap()),
        ]);
        let scan = scan.unwrap();
        assert_eq!(asked.len(), 2);
        assert_eq!(scan.chats.len(), 4);
        assert_eq!(scan.opencode1_chats, expected, "{a:?}, {b:?}");
    }
}

/// A chat row this app can't read is left out and the rest show; a word it
/// doesn't know is kept as it came.
#[test]
fn one_unreadable_chat_costs_only_itself() {
    let mut reply = sample("scan.reply.json");
    reply["result"]["chats"][0]["messages"] = json!("many");
    reply["result"]["chats"][1]["reason"] = json!("too_new");
    reply["result"]["listings"]["thalamus"] = json!("asleep");
    let page = page(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(page.scan.chats.len(), 3);
    assert_eq!(
        page.scan.chats[0].reason,
        Some(Reason::Other("too_new".into()))
    );
    assert_eq!(page.scan.listings.thalamus, Listing::Other("asleep".into()));
}

/// A scan reads page after page, passing each `next` back as it came, until
/// a page has none; a listing that didn't answer on any page stays so.
#[test]
fn a_scan_reads_every_page() {
    let first = sample("scan.reply.json");
    let mut last = first.clone();
    last["result"]["next"] = Value::Null;
    last["result"]["listings"] = json!({"thalamus": "ok", "model_runner": "ok"});
    last["result"]["chats"] = json!([first["result"]["chats"][0]]);
    let (scan, asked, _) = scan_with(vec![
        Ok(serde_json::to_vec(&first).unwrap()),
        Ok(serde_json::to_vec(&last).unwrap()),
    ]);
    let scan = scan.unwrap();
    assert_eq!(scan.chats.len(), 5);
    assert_eq!(scan.listings.model_runner, Listing::Unavailable);
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].get("cursor"), None);
    assert_eq!(asked[1]["cursor"], first["result"]["next"]);
}

/// A later Magic Context says it for each harness by itself, in replies of
/// its own set.
fn by_harness(name: &str) -> Vec<u8> {
    let folder = folder().join("../mc-import-scan-v4");
    std::fs::read(folder.join(name)).unwrap_or_else(|_| panic!("no sample {name}"))
}

/// The old store can name the projects a chat was in, two where it went from
/// one to another. A chat without the member has none.
#[test]
fn a_chat_names_the_old_projects_it_was_in() {
    let sample = folder().join("../mc-import-scan-v5/scan.old_projects.reply.json");
    let (scan, ..) = scan_with(vec![Ok(std::fs::read(sample).unwrap())]);
    let scan = scan.unwrap();
    assert_eq!(scan.chats.len(), 7);
    let named: Vec<(&str, usize)> = scan
        .chats
        .iter()
        .map(|chat| (chat.session.as_str(), chat.old_projects.len()))
        .filter(|(_, olds)| *olds > 0)
        .collect();
    assert_eq!(named, [("mixed", 2), ("pi-a", 1), ("oc-early", 1)]);
}

/// One that couldn't be listed takes no other harness with it.
#[test]
fn each_harness_goes_by_its_own_status_where_there_is_one() {
    // The page that failed comes back with the same cursor, so it isn't
    // asked a third time.
    let away = || Ok(by_harness("scan.opencode2_unavailable.reply.json"));
    let (scan, asked, _) = scan_with(vec![away(), away()]);
    let scan = scan.unwrap();
    assert_eq!(asked.len(), 2);
    let listings = scan.listings;
    assert_eq!(listings.of(OPENCODE2), Some(&Listing::Unavailable));
    assert_eq!(listings.of(PI), Some(&Listing::Ok));
    assert_eq!(listings.of(OH_MY_PI), Some(&Listing::Ok));
    assert!(!listings.answered());

    let (scan, ..) = scan_with(vec![Ok(by_harness("scan.reply.json"))]);
    let scan = scan.unwrap();
    assert!(scan.listings.answered());
    assert_eq!(scan.chats.len(), 8);
    // It says which release wrote a chat, where that is known.
    let mut chats = scan.chats.into_iter();
    let mut chat = chats.find(|chat| chat.harness == OPENCODE2).unwrap();
    assert_eq!(chat.writer_version.as_deref(), Some("2.4.5"));
    assert!(!chat.from_opencode1());
    chat.writer_version = Some("1.19.6".into());
    assert!(chat.from_opencode1());

    // Only OpenCode 1 was ever here: nothing to pick, and nothing failed.
    let (scan, ..) = scan_with(vec![Ok(by_harness("scan.opencode1_only.reply.json"))]);
    let scan = scan.unwrap();
    assert!(scan.listings.answered() && scan.chats.is_empty());
    assert_eq!(scan.opencode1_chats, Some(2));

    // Once its chats are listed they can be picked like any other, and none
    // is left that has to be converted first.
    let (scan, ..) = scan_with(vec![Ok(by_harness("scan.opencode1_listed.reply.json"))]);
    let scan = scan.unwrap();
    assert!(scan.listings.answered());
    assert_eq!(scan.opencode1_chats, Some(0));
    assert!(scan.chats.iter().all(Chat::from_opencode1));
    let can: Vec<bool> = scan.chats.iter().map(|chat| chat.importable).collect();
    assert_eq!(can, [true, true, false]);
    // Today's reply says it of the module alone.
    let older = page(&bytes("scan.reply.json")).unwrap().scan.listings;
    assert_eq!(older.of(PI), Some(&Listing::Ok));
    assert_eq!(older.of(OH_MY_PI), Some(&Listing::Unavailable));
    assert_eq!(older.of("another"), None);
}

/// The cursor stays at a listing that failed. A later page that lists it
/// brings its chats, so nothing is missing any more.
#[test]
fn a_harness_that_answers_on_a_later_page_is_whole_again() {
    let first = by_harness("scan.opencode2_unavailable.reply.json");
    let mut last: Value = serde_json::from_slice(&by_harness("scan.reply.json")).unwrap();
    last["result"]["chats"]
        .as_array_mut()
        .unwrap()
        .retain(|chat| chat["harness"] == OPENCODE2);
    let (scan, ..) = scan_with(vec![Ok(first), Ok(serde_json::to_vec(&last).unwrap())]);
    let scan = scan.unwrap();
    assert!(scan.listings.answered());
    assert_eq!(scan.chats.len(), 8);
}

/// `busy` is Magic Context's "try again": the page is asked again after the
/// wait it names, a few times, then the scan gives up with the code. Any
/// other refusal ends the scan at once.
#[test]
fn a_busy_scan_waits_and_asks_again() {
    let mut last = sample("scan.reply.json");
    last["result"]["next"] = Value::Null;
    let (scan, asked, waited) = scan_with(vec![
        Err(refusal("scan.refusal.busy.json")),
        Ok(serde_json::to_vec(&last).unwrap()),
    ]);
    assert_eq!(scan.unwrap().chats.len(), 4);
    assert_eq!(asked.len(), 2);
    assert_eq!(waited, vec![Duration::from_millis(2000)]);

    let busy = || Err(refusal("scan.refusal.busy.json"));
    let (scan, asked, _) = scan_with(vec![busy(), busy(), busy(), busy()]);
    assert_eq!(scan, Err(Failure::Refused("busy".into())));
    assert_eq!(asked.len(), 4);

    for (name, code) in [
        ("scan.refusal.caller_forbidden.json", "caller_forbidden"),
        ("scan.refusal.invalid_params.json", "invalid_params"),
    ] {
        let (scan, asked, waited) = scan_with(vec![Err(refusal(name))]);
        assert_eq!(scan, Err(Failure::Refused(code.into())), "{name}");
        assert_eq!((asked.len(), waited.len()), (1, 0), "{name}");
    }
}
