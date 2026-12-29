//! The project transfer rules over hand-built computers and the recorded
//! replies of engram's pinned `engram-project-files-v1` sample set. Each
//! frame says which recorded sample it is, or which recorded shape a
//! hand-built one follows.
//!
//! The recording was made on one computer, so its `computers` reply names
//! the source machine as this computer. Here the source is the recorded
//! computer (machine `0123…`, backup id `…01`), and the destination a
//! second machine (`fedc…`, backup id `…02`) whose rosters are the recorded
//! rows with their flags swapped.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::conn::{PairedError, PairedFailure};

const PROJECT: &str = "example-project";
/// The recorded source computer's machine and backup id.
const SOURCE: &str = "0123456789abcdef0123456789abcdef";
const SOURCE_ID: &str = "00000000000000000000000000000001";
const SOURCE_PATH: &str = "/example/source";
/// The destination, hand-built beside the recording.
const DEST: &str = "fedcba9876543210fedcba9876543210";
const DEST_ID: &str = "00000000000000000000000000000002";
const TARGET: &str = "/example/target";
/// A third computer, hand-built.
const LAPTOP: &str = "11111111111111111111111111111111";

fn samples() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/engram-project-files-v1/replies.json");
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// The recorded reply `name` and its frame type.
fn sample(name: &str) -> (String, Value) {
    let record = samples()["samples"][name].clone();
    assert!(record.is_object(), "no sample {name}");
    (
        record["frame"].as_str().unwrap().into(),
        record["reply"].clone(),
    )
}

fn bytes(value: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(value).unwrap())
}

/// The recorded response `name` as the transport hands it over.
fn response(name: &str) -> Result<Vec<u8>, CallError> {
    let (frame, reply) = sample(name);
    assert_eq!(frame, "response", "{name}");
    bytes(&reply)
}

/// A refusal frame as the transport hands it over.
fn module_error(reply: &Value) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(subc_protocol::ErrorBody {
        code: reply["code"].as_str().unwrap().into(),
        message: reply["message"].as_str().unwrap().into(),
        detail: reply.get("detail").cloned(),
    }))
}

/// The recorded error frame `name` as the transport hands it over.
fn error(name: &str) -> Result<Vec<u8>, CallError> {
    let (frame, reply) = sample(name);
    assert_eq!(frame, "error", "{name}");
    module_error(&reply)
}

/// A roster row in the recorded `computers` row's shape.
fn row(computer: &str, machine: Value, this_computer: bool) -> Value {
    json!({
        "addedAt": 1799999940000_i64,
        "computer": computer,
        "machine": machine,
        "name": "Example computer",
        "restorePoints": 2,
        "state": "up_to_date",
        "thisComputer": this_computer,
    })
}

fn roster(rows: Vec<Value>) -> Result<Vec<u8>, CallError> {
    bytes(&json!({"result": {"items": rows}}))
}

/// Hand-built from the recorded `computers` rows: the destination's own row
/// and the source's.
fn matching_roster() -> Result<Vec<u8>, CallError> {
    roster(vec![
        row(DEST_ID, json!(DEST), true),
        row(SOURCE_ID, json!(SOURCE), false),
    ])
}

fn check(result: Result<Vec<u8>, CallError>) -> RosterCheck {
    check_roster(&backup::roster(result), DEST, SOURCE)
}

fn listing(projects: &[(&str, &[&str])]) -> Listing {
    let projects: Vec<Value> = projects
        .iter()
        .map(|(id, roots)| json!({"projectId": id, "name": "Example project", "roots": roots}))
        .collect();
    serde_json::from_value(json!({ "projects": projects })).unwrap()
}

fn offers(offer: Offer) -> Offers {
    Offers {
        listing: offer,
        roster: offer,
        sources: offer,
        preview: offer,
        run: offer,
        bring: offer,
    }
}

/// A link whose catalog stands and shares everything.
fn link(binding: u64) -> Link {
    Link {
        binding,
        catalog: Some(Catalog {
            token: Token::Stands,
            offers: offers(Offer::Shared),
            receipt: binding * 10,
        }),
    }
}

/// A paired computer whose pairing id was read over its latest binding:
/// `link`'s, or binding 1 when it has none.
fn paired(fingerprint: &str, pairing: &str, link: Option<Link>) -> Paired {
    let binding = link.map_or(1, |link| link.binding);
    Paired {
        fingerprint: fingerprint.into(),
        link,
        cached_pairing_id: Some(pairing.into()),
        status_binding: Some(binding),
        last_binding: Some(binding),
    }
}

fn computer<'a>(
    machine: &'a str,
    seen: Seen,
    listing: Option<&'a Listing>,
    saved: Option<&'a [SavedPair]>,
) -> Computer<'a> {
    Computer {
        machine,
        seen,
        listing,
        saved,
    }
}

/// The recorded `sources` reply: one pair from the source into the target.
fn saved() -> Vec<SavedPair> {
    project_files::pairs(response("sources")).unwrap()
}

fn pair() -> Pair {
    Pair {
        project_id: PROJECT.into(),
        from: Source {
            computer: SOURCE_ID.into(),
            path: SOURCE_PATH.into(),
        },
        target_root: TARGET.into(),
    }
}

fn source_listing() -> Listing {
    listing(&[(PROJECT, &[SOURCE_PATH])])
}

fn dest_listing() -> Listing {
    listing(&[(PROJECT, &[TARGET])])
}

/// The source and the destination, both paired and online.
fn pair_of<'a>(
    source: &'a Listing,
    destination: &'a Listing,
    saved: Option<&'a [SavedPair]>,
) -> Vec<Computer<'a>> {
    vec![
        computer(
            SOURCE,
            Seen::Paired(paired("fp-source", "pair-s", Some(link(7)))),
            Some(source),
            None,
        ),
        computer(
            DEST,
            Seen::Paired(paired("fp-dest", "pair-d", Some(link(5)))),
            Some(destination),
            saved,
        ),
    ]
}

fn choice_of(picker: &Picker, source: &str, destination: &str) -> Choice {
    picker
        .choices
        .iter()
        .find(|choice| choice.source.machine == source && choice.destination.machine == destination)
        .cloned()
        .unwrap_or_else(|| panic!("no choice from {source} to {destination}: {picker:?}"))
}

#[test]
fn a_roster_matches_the_source_by_its_machine_alone() {
    assert_eq!(
        check(matching_roster()),
        RosterCheck::Matched {
            source: SOURCE_ID.into()
        }
    );
    // The same rows bare, without the `result` envelope.
    let bare = bytes(
        &json!({"items": [row(DEST_ID, json!(DEST), true), row(SOURCE_ID, json!(SOURCE), false)]}),
    );
    assert_eq!(
        check(bare),
        RosterCheck::Matched {
            source: SOURCE_ID.into()
        }
    );
}

#[test]
fn a_roster_page_with_a_further_one_is_a_read_failure_whatever_it_lacks() {
    // Hand-built: the matching rows, with a further page named.
    let page = bytes(&json!({"result": {
        "items": [row(DEST_ID, json!(DEST), true), row(SOURCE_ID, json!(SOURCE), false)],
        "next": "page-2",
    }}));
    assert_eq!(check(page), RosterCheck::ReadFailed);
    // Hand-built: a page that also lacks the destination's own row is still a
    // read failure, never "no account".
    let page = bytes(&json!({"result": {
        "items": [row(SOURCE_ID, json!(SOURCE), false)],
        "nextCursor": "c-2",
    }}));
    assert_eq!(check(page), RosterCheck::ReadFailed);
    assert!(RosterCheck::ReadFailed.retry_read());
}

#[test]
fn a_complete_roster_that_rejects_the_pair_says_which_way() {
    // The recorded `computers` reply names the source as its own computer,
    // so read as the destination's it is another account's: no account.
    assert_eq!(check(response("computers")), RosterCheck::NoAccount);
    // Read on the recorded computer for a source only its `machine: null`
    // row could be: not in this backup account.
    let only_null = check_roster(
        &backup::roster(response("computers")),
        SOURCE,
        "22222222222222222222222222222222",
    );
    assert_eq!(only_null, RosterCheck::NotInAccount);
    assert!(only_null.retry_read());
    // Hand-built from the recorded rows below.
    let rejected = [
        // No row of the destination's own.
        (
            roster(vec![row(SOURCE_ID, json!(SOURCE), false)]),
            RosterCheck::NoAccount,
        ),
        // Its own row without a machine can't be shown to be the destination.
        (
            roster(vec![
                row(DEST_ID, Value::Null, true),
                row(SOURCE_ID, json!(SOURCE), false),
            ]),
            RosterCheck::NoAccount,
        ),
        // Two rows of its own.
        (
            roster(vec![
                row(DEST_ID, json!(DEST), true),
                row(DEST_ID, json!(DEST), true),
                row(SOURCE_ID, json!(SOURCE), false),
            ]),
            RosterCheck::NoAccount,
        ),
        // The source absent.
        (
            roster(vec![row(DEST_ID, json!(DEST), true)]),
            RosterCheck::NotInAccount,
        ),
        // Only a row without a machine where the source would be.
        (
            roster(vec![
                row(DEST_ID, json!(DEST), true),
                row(SOURCE_ID, Value::Null, false),
            ]),
            RosterCheck::NotInAccount,
        ),
        // Two rows name the source's machine.
        (
            roster(vec![
                row(DEST_ID, json!(DEST), true),
                row(SOURCE_ID, json!(SOURCE), false),
                row("00000000000000000000000000000003", json!(SOURCE), false),
            ]),
            RosterCheck::NotInAccount,
        ),
    ];
    for (read, expected) in rejected {
        assert_eq!(check(read), expected);
    }
    assert!(!RosterCheck::NoAccount.retry_read());
}

/// No folder is brought from a computer that was removed from the backup. Once
/// that computer has joined again, the row it had before doesn't count as a
/// second one for it.
#[test]
fn a_roster_takes_no_removed_computer_for_the_source() {
    let mut removed = row(SOURCE_ID, json!(SOURCE), false);
    removed["removed"] = json!(true);
    let own = row(DEST_ID, json!(DEST), true);
    let read = roster(vec![own.clone(), removed.clone()]);
    assert_eq!(check(read), RosterCheck::NotInAccount);
    removed["computer"] = json!("00000000000000000000000000000003");
    let joined_again = row(SOURCE_ID, json!(SOURCE), false);
    let read = roster(vec![own, joined_again, removed]);
    let source = SOURCE_ID.into();
    assert_eq!(check(read), RosterCheck::Matched { source });
}

#[test]
fn a_refused_or_unreadable_roster_read_offers_only_a_retry() {
    // The recorded `project-run-not-enrolled` code, as the roster's own
    // refusal: no account.
    assert_eq!(
        check(error("project-run-not-enrolled")),
        RosterCheck::NoAccount
    );
    // Hand-built in the recorded refusal shape: an unrecorded code, a
    // missing method, a malformed frame and a lost answer.
    let unknown = module_error(&json!({"code": "mystery", "message": "?"}));
    assert_eq!(check(unknown), RosterCheck::ReadFailed);
    let missing = module_error(&json!({"code": "unknown_method", "message": "?"}));
    assert_eq!(check(missing), RosterCheck::Unsupported);
    assert_eq!(
        check(bytes(&json!({"result": {"rows": []}}))),
        RosterCheck::ReadFailed
    );
    assert_eq!(check(Ok(b"not json".to_vec())), RosterCheck::ReadFailed);
    let lost = Err(CallError::OutcomeUnknown("timed out".into()));
    assert_eq!(check(lost), RosterCheck::ReadFailed);
}

#[test]
fn a_pairing_id_counts_only_when_read_over_the_latest_binding() {
    let mut seen = paired("fp", "pair-1", Some(link(5)));
    assert_eq!(seen.pairing_id(), Some("pair-1"));
    // A new link: the cached id came over the old one, and the read over the
    // new one is pending or failed.
    seen.link = Some(link(6));
    seen.last_binding = Some(6);
    assert_eq!(seen.pairing_id(), None);
    seen.status_binding = Some(6);
    assert_eq!(seen.pairing_id(), Some("pair-1"));
    // Without a link, an id stays known while no newer binding was seen.
    seen.link = None;
    assert_eq!(seen.pairing_id(), Some("pair-1"));
    seen.last_binding = Some(7);
    assert_eq!(seen.pairing_id(), None);
    // Never read at all.
    let unread = Paired {
        cached_pairing_id: None,
        status_binding: None,
        ..paired("fp", "pair-1", Some(link(5)))
    };
    assert_eq!(unread.pairing_id(), None);
}

#[test]
fn a_paired_source_is_away_only_while_it_may_be_reconnecting() {
    let listed = source_listing();
    let sibling = listing(&[(PROJECT, &["/example/sibling"])]);
    let marks = Marks::default();
    let state = |seen: Paired, listing: Option<&Listing>| {
        computer(SOURCE, Seen::Paired(seen), listing, None).source_state(
            PROJECT,
            Some(SOURCE_PATH),
            &marks,
        )
    };
    let with_catalog = |token: Token, offers: Offers| {
        paired(
            "fp",
            "pair-1",
            Some(Link {
                binding: 5,
                catalog: Some(Catalog {
                    token,
                    offers,
                    receipt: 1,
                }),
            }),
        )
    };
    // No binding, a binding with no catalog, and a lapsed session: away.
    assert_eq!(state(paired("fp", "pair-1", None), None), SourceState::Away);
    let no_catalog = paired(
        "fp",
        "pair-1",
        Some(Link {
            binding: 5,
            catalog: None,
        }),
    );
    assert_eq!(state(no_catalog, None), SourceState::Away);
    let lapsed = with_catalog(Token::Lapsed, offers(Offer::Shared));
    assert_eq!(state(lapsed, Some(&listed)), SourceState::Away);
    // Withdrawn, an absent listing offer, and a listing without the path:
    // blocked, even with a listing held.
    let withdrawn = with_catalog(Token::Withdrawn, offers(Offer::Shared));
    assert_eq!(state(withdrawn, Some(&listed)), SourceState::Blocked);
    let absent = with_catalog(
        Token::Stands,
        Offers {
            listing: Offer::Absent,
            ..offers(Offer::Shared)
        },
    );
    assert_eq!(state(absent, Some(&listed)), SourceState::Blocked);
    let online = paired("fp", "pair-1", Some(link(5)));
    assert_eq!(state(online.clone(), Some(&sibling)), SourceState::Blocked);
    assert_eq!(state(online.clone(), Some(&listed)), SourceState::Online);
    assert_eq!(state(online, None), SourceState::Checking);
    let unpaired = computer(SOURCE, Seen::Unpaired, Some(&listed), None);
    assert_eq!(
        unpaired.source_state(PROJECT, Some(SOURCE_PATH), &marks),
        SourceState::Blocked
    );
}

#[test]
fn a_path_mark_holds_until_a_current_listing_contains_the_path_again() {
    let mut marks = Marks::default();
    let sibling = listing(&[(PROJECT, &["/example/sibling"])]);
    // A current listing lacks the path a saved pair from that source names.
    assert!(marks.listed(SOURCE, &sibling, [(PROJECT, SOURCE_PATH)]));
    assert!(marks.covers(SOURCE, PROJECT, SOURCE_PATH));
    // Away now, the saved pair still matches: blocked, not away.
    let pairs = saved();
    let dest = dest_listing();
    let away = vec![
        computer(
            SOURCE,
            Seen::Paired(paired("fp-source", "pair-s", None)),
            None,
            None,
        ),
        computer(DEST, Seen::Here, Some(&dest), Some(pairs.as_slice())),
    ];
    let picker = picker(PROJECT, &away, &marks);
    assert!(picker.choices.is_empty());
    assert_eq!(
        picker.unreached,
        vec![(SOURCE.to_owned(), SourceState::Away)]
    );
    // Another computer's and another project's paths are not covered.
    assert!(!marks.covers(LAPTOP, PROJECT, SOURCE_PATH));
    assert!(!marks.covers(SOURCE, "other-project", SOURCE_PATH));
    // Listed again: cleared.
    assert!(marks.listed(SOURCE, &source_listing(), []));
    assert!(!marks.covers(SOURCE, PROJECT, SOURCE_PATH));
}

#[test]
fn a_listing_withdrawn_before_any_path_was_known_blocks_a_path_learned_later() {
    let mut marks = Marks::default();
    assert!(marks.listing_withdrawn(SOURCE));
    // The link drops; the destination's `sources` then first reveals a saved
    // path from that source.
    let pairs = saved();
    let dest = dest_listing();
    let computers = vec![
        computer(
            SOURCE,
            Seen::Paired(paired("fp-source", "pair-s", None)),
            None,
            None,
        ),
        computer(DEST, Seen::Here, Some(&dest), Some(pairs.as_slice())),
    ];
    assert!(picker(PROJECT, &computers, &marks).choices.is_empty());
    assert!(marks.covers(SOURCE, PROJECT, SOURCE_PATH));
}

#[test]
fn a_listing_mark_unblocks_only_paths_a_current_listing_contains() {
    let mut marks = Marks::default();
    marks.listing_withdrawn(SOURCE);
    // A standing listing holding only a sibling, while `sources` is pending.
    let sibling = listing(&[(PROJECT, &["/example/sibling"])]);
    marks.listed(SOURCE, &sibling, []);
    assert!(!marks.covers(SOURCE, PROJECT, "/example/sibling"));
    // Disconnected; then the saved path arrives: still blocked.
    assert!(marks.covers(SOURCE, PROJECT, SOURCE_PATH));
    // Only a current listing containing it unblocks it.
    let both = listing(&[(PROJECT, &[SOURCE_PATH, "/example/sibling"])]);
    marks.listed(SOURCE, &both, []);
    assert!(!marks.covers(SOURCE, PROJECT, SOURCE_PATH));
    // A later listing lacking it blocks it again.
    marks.listed(SOURCE, &sibling, []);
    assert!(marks.covers(SOURCE, PROJECT, SOURCE_PATH));
    // A new withdrawal forgets every revalidation.
    marks.listed(SOURCE, &both, []);
    assert!(marks.listing_withdrawn(SOURCE));
    assert!(marks.covers(SOURCE, PROJECT, "/example/sibling"));
}

#[test]
fn a_withdrawal_and_a_disconnect_of_the_same_saved_row_differ() {
    let pairs = saved();
    let dest = dest_listing();
    let away = |marks: &Marks| {
        let computers = vec![
            computer(
                SOURCE,
                Seen::Paired(paired("fp-source", "pair-s", None)),
                None,
                None,
            ),
            computer(DEST, Seen::Here, Some(&dest), Some(pairs.as_slice())),
        ];
        picker(PROJECT, &computers, marks)
    };
    // A disconnect only: the saved pair is refreshable from an away source.
    let disconnected = away(&Marks::default());
    let choice = choice_of(&disconnected, SOURCE, DEST);
    assert_eq!(choice.source_state, SourceState::Away);
    assert_eq!(choice.kind, Kind::Refresh(Box::new(pairs[0].clone())));
    assert!(choice.ready());
    // Withdrawn, then the detail sheet left and the link dropped; reopened
    // offline with the same saved row: blocked by the mark, nothing to send.
    let mut marks = Marks::default();
    marks.listing_withdrawn(SOURCE);
    let withdrawn = away(&marks);
    assert!(withdrawn.choices.is_empty());
    assert_eq!(
        withdrawn.unreached,
        vec![(SOURCE.to_owned(), SourceState::Away)]
    );
}

#[test]
fn a_withdrawal_that_arrives_late_ends_an_open_review_for_good() {
    let source = source_listing();
    let dest = dest_listing();
    let none: Vec<SavedPair> = Vec::new();
    let computers = pair_of(&source, &dest, Some(none.as_slice()));
    let marks = Marks::default();
    let choice = choice_of(&picker(PROJECT, &computers, &marks), SOURCE, DEST);
    let (mut review, selection) = Review::open(1, choice, &computers);
    assert!(review.selection_answered(selection, matching_roster()));
    let read = review.press_preview(false).unwrap();
    let (read, _) = review
        .preview_roster_answered(read, matching_roster())
        .unwrap();
    assert!(review.previewed(read, response("preview")));
    assert!(review.bring_write(&computers, &marks).is_some());
    // The source withdraws its listing while the review is open.
    let mut withdrawn = computers.clone();
    withdrawn[0].seen = Seen::Paired(Paired {
        link: Some(Link {
            binding: 7,
            catalog: Some(Catalog {
                token: Token::Withdrawn,
                offers: offers(Offer::Shared),
                receipt: 70,
            }),
        }),
        ..paired("fp-source", "pair-s", None)
    });
    let mut marks = Marks::default();
    marks.listing_withdrawn(SOURCE);
    assert!(review.observe(&withdrawn, &marks));
    assert_eq!(
        review.stop(),
        Some(&Stop::Invalid(Invalid::SourceWithdrawn))
    );
    assert!(review.preview().is_none());
    assert!(review.bring_write(&withdrawn, &marks).is_none());
    // The listing offered again never brings the review back.
    marks.listed(SOURCE, &source, []);
    assert!(!review.observe(&computers, &marks));
    assert!(review.bring_write(&computers, &marks).is_none());
    assert_eq!(review.press_preview(true), None);
}

/// A saved pair hand-built from the recorded `sources` row, from `machine`'s
/// folder `path` into `target`.
fn saved_pair(machine: Option<&str>, path: &str, target: &str) -> SavedPair {
    let mut row = sample("sources").1["result"][0].clone();
    row["from"]["machine"] = json!(machine);
    row["from"]["path"] = json!(path);
    row["targetRoot"] = json!(target);
    serde_json::from_value(row).unwrap()
}

#[test]
fn interleaved_saved_paths_give_the_picker_and_the_review_the_same_answer() {
    let first = saved_pair(Some(SOURCE), "/a", TARGET);
    let second = saved_pair(Some(SOURCE), "/b", TARGET);
    let mut other = first.clone();
    other.from.computer = "00000000000000000000000000000009".into();
    let mut rows = [
        first.clone(),
        second.clone(),
        saved_pair(Some(LAPTOP), "/b", TARGET),
        other,
        saved_pair(Some(SOURCE), "/b", "/another"),
        second.clone(),
        first,
    ];
    for _ in 0..rows.len() {
        let picked = saved_pairs(Some(&rows), SOURCE, TARGET);
        assert_eq!(picked, BTreeMap::from([("/b", &second)]));
        for path in ["/a", "/b", "/missing"] {
            assert_eq!(
                reported(Some(&rows), SOURCE, path, TARGET),
                picked.get(path).copied()
            );
        }
        rows.rotate_left(1);
    }
}

#[test]
fn the_picker_tells_folders_apart_by_machine_and_exact_path_alone() {
    // The same path on two computers is two folders, and a path listed
    // twice on one computer is one.
    let on_source = listing(&[(PROJECT, &["/work/project", "/work/project"])]);
    let on_dest = listing(&[(PROJECT, &["/work/project"])]);
    let computers = vec![
        computer(
            SOURCE,
            Seen::Paired(paired("fp-source", "pair-s", Some(link(7)))),
            Some(&on_source),
            None,
        ),
        computer(DEST, Seen::Here, Some(&on_dest), None),
    ];
    let marks = Marks::default();
    let found = picker(PROJECT, &computers, &marks);
    assert_eq!(found.choices.len(), 2);
    let into_dest = choice_of(&found, SOURCE, DEST);
    assert_eq!(into_dest.source.path, "/work/project");
    assert_eq!(into_dest.destination.path, "/work/project");
    assert_eq!(into_dest.kind, Kind::First);
    assert!(into_dest.ready());
    let into_source = choice_of(&found, DEST, SOURCE);
    assert_eq!(into_source.source_state, SourceState::Online);
    // A machine named twice can't be told apart: neither entry is used.
    let twice = vec![
        computers[0].clone(),
        computers[0].clone(),
        computers[1].clone(),
    ];
    let found = picker(PROJECT, &twice, &marks);
    assert!(found.choices.is_empty());
    assert_eq!(
        found.unreached,
        vec![(SOURCE.to_owned(), SourceState::Blocked)]
    );
    assert_eq!(receivers(PROJECT, &twice), vec![DEST.to_owned()]);
}

#[test]
fn paths_are_compared_exactly_as_each_computer_writes_them() {
    let windows = r"D:\Work\Projects\phrasebook";
    let unix = "/Users/example/Work/Projects/phrasebook";
    let on_source = listing(&[(PROJECT, &[windows])]);
    let on_dest = listing(&[(PROJECT, &[unix])]);
    // Saved pairs naming the Windows folder with its separators rewritten,
    // and with a trailing one: neither is that folder.
    let pairs = vec![
        saved_pair(Some(SOURCE), "D:/Work/Projects/phrasebook", unix),
        saved_pair(Some(SOURCE), r"D:\Work\Projects\phrasebook\", unix),
    ];
    let computers = vec![
        computer(
            SOURCE,
            Seen::Paired(paired("fp-source", "pair-s", Some(link(7)))),
            Some(&on_source),
            None,
        ),
        computer(DEST, Seen::Here, Some(&on_dest), Some(pairs.as_slice())),
    ];
    let mut marks = Marks::default();
    let choice = choice_of(&picker(PROJECT, &computers, &marks), SOURCE, DEST);
    assert_eq!(choice.source.path, windows);
    assert_eq!(choice.destination.path, unix);
    assert_eq!(choice.kind, Kind::First);
    // A mark on another spelling of the path covers nothing.
    marks.path_withdrawn(SOURCE, PROJECT, r"d:\work\projects\phrasebook");
    assert!(!marks.covers(SOURCE, PROJECT, windows));
    assert_eq!(picker(PROJECT, &computers, &marks).choices.len(), 2);
}

#[test]
fn a_source_that_stopped_sharing_its_folders_offers_none() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let pairs = saved();
    let withdrawn = Paired {
        link: Some(Link {
            binding: 7,
            catalog: Some(Catalog {
                token: Token::Withdrawn,
                offers: offers(Offer::Shared),
                receipt: 70,
            }),
        }),
        ..paired("fp-source", "pair-s", None)
    };
    let computers = vec![
        computer(SOURCE, Seen::Paired(withdrawn), Some(&on_source), None),
        computer(DEST, Seen::Here, Some(&on_dest), Some(pairs.as_slice())),
    ];
    let found = picker(PROJECT, &computers, &Marks::default());
    assert!(found.choices.is_empty());
    assert_eq!(
        found.unreached,
        vec![(SOURCE.to_owned(), SourceState::Blocked)]
    );
    // Unpaired: blocked, and never a destination.
    let unpaired = vec![
        computer(SOURCE, Seen::Unpaired, Some(&on_source), None),
        computer(DEST, Seen::Here, Some(&on_dest), Some(pairs.as_slice())),
    ];
    let found = picker(PROJECT, &unpaired, &Marks::default());
    assert!(found.choices.is_empty());
    assert_eq!(receivers(PROJECT, &unpaired), vec![DEST.to_owned()]);
}

#[test]
fn an_unrelated_project_with_the_same_name_holds_no_folder_of_it() {
    // Both rows are named "Example project"; only the id tells them apart.
    let on_source = listing(&[("other-project", &[SOURCE_PATH])]);
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let found = picker(PROJECT, &computers, &Marks::default());
    assert!(found.choices.is_empty());
    assert_eq!(receivers(PROJECT, &computers), vec![DEST.to_owned()]);
    assert_eq!(listed_paths(&on_source, PROJECT), Vec::<String>::new());
}

#[test]
fn a_saved_pair_without_its_source_machine_or_named_twice_is_never_offered() {
    let on_dest = dest_listing();
    let mut other_id = saved_pair(Some(SOURCE), SOURCE_PATH, TARGET);
    other_id.from.computer = "00000000000000000000000000000009".into();
    let cases = [
        // The machine is missing: the pair can't be tied to a computer, even
        // though its backup id and name are the source's.
        vec![saved_pair(None, SOURCE_PATH, TARGET)],
        // Two differing rows for one pair.
        vec![saved_pair(Some(SOURCE), SOURCE_PATH, TARGET), other_id],
        // A pair from another computer of the same name.
        vec![saved_pair(Some(LAPTOP), SOURCE_PATH, TARGET)],
    ];
    for pairs in cases {
        let computers = vec![
            computer(
                SOURCE,
                Seen::Paired(paired("fp-source", "pair-s", None)),
                None,
                None,
            ),
            computer(DEST, Seen::Here, Some(&on_dest), Some(pairs.as_slice())),
        ];
        let found = picker(PROJECT, &computers, &Marks::default());
        assert!(found.choices.is_empty(), "{pairs:?}");
        assert_eq!(
            found.unreached,
            vec![(SOURCE.to_owned(), SourceState::Away)]
        );
    }
    // The same row twice is one pair.
    let twice = vec![saved_pair(Some(SOURCE), SOURCE_PATH, TARGET); 2];
    let computers = vec![
        computer(
            SOURCE,
            Seen::Paired(paired("fp-source", "pair-s", None)),
            None,
            None,
        ),
        computer(DEST, Seen::Here, Some(&on_dest), Some(twice.as_slice())),
    ];
    assert_eq!(
        picker(PROJECT, &computers, &Marks::default()).choices.len(),
        1
    );
}

#[test]
fn two_paired_computers_and_this_one_each_receive_from_the_others() {
    let on_source = source_listing();
    let on_laptop = listing(&[(PROJECT, &["/home/example/phrasebook"])]);
    let on_here = dest_listing();
    let computers = vec![
        computer(
            SOURCE,
            Seen::Paired(paired("fp-source", "pair-s", Some(link(7)))),
            Some(&on_source),
            None,
        ),
        computer(
            LAPTOP,
            Seen::Paired(paired("fp-laptop", "pair-l", Some(link(3)))),
            Some(&on_laptop),
            None,
        ),
        computer(DEST, Seen::Here, Some(&on_here), None),
    ];
    let found = picker(PROJECT, &computers, &Marks::default());
    assert_eq!(found.choices.len(), 6);
    assert!(found.choices.iter().all(Choice::ready));
    for (source, destination) in [
        (SOURCE, LAPTOP),
        (SOURCE, DEST),
        (LAPTOP, SOURCE),
        (LAPTOP, DEST),
        (DEST, SOURCE),
        (DEST, LAPTOP),
    ] {
        choice_of(&found, source, destination);
    }
    assert_eq!(
        receivers(PROJECT, &computers),
        vec![SOURCE.to_owned(), LAPTOP.to_owned(), DEST.to_owned()]
    );
    // Only the two paired computers hold the project's folders: this one is
    // read for nothing and receives nothing.
    let elsewhere = listing(&[("other-project", &[TARGET])]);
    let mut paired_only = computers.clone();
    paired_only[2].listing = Some(&elsewhere);
    assert_eq!(
        receivers(PROJECT, &paired_only),
        vec![SOURCE.to_owned(), LAPTOP.to_owned()]
    );
    let found = picker(PROJECT, &paired_only, &Marks::default());
    assert_eq!(found.choices.len(), 2);
    assert!(
        found
            .choices
            .iter()
            .all(|choice| choice.destination.machine != DEST)
    );
}

#[test]
fn a_receiver_is_ready_only_with_current_offers_for_every_step() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let mut computers = pair_of(&on_source, &on_dest, None);
    let with_offers = |offers: Offers| {
        Seen::Paired(Paired {
            link: Some(Link {
                binding: 6,
                catalog: Some(Catalog {
                    token: Token::Stands,
                    offers,
                    receipt: 60,
                }),
            }),
            ..paired("fp-dest", "pair-d", Some(link(6)))
        })
    };
    // The destination's offers came over link 5, and it is on link 6 now:
    // they say nothing of it, so it receives nothing and is read for
    // nothing until it says again.
    computers[1].seen = Seen::Paired(Paired {
        link: Some(Link {
            binding: 6,
            catalog: None,
        }),
        ..paired("fp-dest", "pair-d", Some(link(6)))
    });
    let found = picker(PROJECT, &computers, &Marks::default());
    assert!(
        found
            .choices
            .iter()
            .all(|choice| choice.destination.machine != DEST)
    );
    assert_eq!(receivers(PROJECT, &computers), vec![SOURCE.to_owned()]);
    // Its catalog stands but hasn't said yet whether it shares the copy's
    // steps: checking.
    computers[1].seen = with_offers(Offers {
        preview: Offer::Unknown,
        bring: Offer::Unknown,
        ..offers(Offer::Shared)
    });
    let choice = choice_of(
        &picker(PROJECT, &computers, &Marks::default()),
        SOURCE,
        DEST,
    );
    assert_eq!(choice.receiver, Receiver::Checking);
    assert!(!choice.ready());
    // Without the copy's own method: unsupported.
    computers[1].seen = with_offers(Offers {
        bring: Offer::Absent,
        ..offers(Offer::Shared)
    });
    let choice = choice_of(
        &picker(PROJECT, &computers, &Marks::default()),
        SOURCE,
        DEST,
    );
    assert_eq!(choice.receiver, Receiver::Unsupported);
    assert!(!choice.ready());
}

#[test]
fn an_offline_source_can_refresh_a_saved_pair_but_not_make_a_first_copy() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let pairs = saved();
    let none: Vec<SavedPair> = Vec::new();
    let away = Seen::Paired(paired("fp-source", "pair-s", None));
    // Away, with the pair the destination reports: a refresh.
    let computers = vec![
        computer(SOURCE, away.clone(), None, None),
        computer(DEST, Seen::Here, Some(&on_dest), Some(pairs.as_slice())),
    ];
    let refresh = choice_of(
        &picker(PROJECT, &computers, &Marks::default()),
        SOURCE,
        DEST,
    );
    assert_eq!(refresh.kind, Kind::Refresh(Box::new(pairs[0].clone())));
    assert_eq!(refresh.source_state, SourceState::Away);
    assert!(refresh.ready());
    // Away with no saved pair: nothing to choose; it must connect once.
    let computers = vec![
        computer(SOURCE, away, None, None),
        computer(DEST, Seen::Here, Some(&on_dest), Some(none.as_slice())),
    ];
    let found = picker(PROJECT, &computers, &Marks::default());
    assert!(found.choices.is_empty());
    assert_eq!(
        found.unreached,
        vec![(SOURCE.to_owned(), SourceState::Away)]
    );
    // Online: a first copy, or a refresh of the reported pair.
    let online = pair_of(&on_source, &on_dest, Some(none.as_slice()));
    assert_eq!(
        choice_of(&picker(PROJECT, &online, &Marks::default()), SOURCE, DEST).kind,
        Kind::First
    );
    let online = pair_of(&on_source, &on_dest, Some(pairs.as_slice()));
    let choice = choice_of(&picker(PROJECT, &online, &Marks::default()), SOURCE, DEST);
    assert_eq!(choice.kind, Kind::Refresh(Box::new(pairs[0].clone())));
    assert_eq!(choice.source_state, SourceState::Online);
}

#[test]
fn a_pairing_made_again_ends_a_review_though_its_fingerprint_stayed() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let marks = Marks::default();
    let choice = choice_of(&picker(PROJECT, &computers, &marks), SOURCE, DEST);
    let (mut review, _) = Review::open(1, choice, &computers);
    // A new link whose status read is still pending: unknown, not changed.
    let mut reconnecting = computers.clone();
    reconnecting[1].seen = Seen::Paired(Paired {
        status_binding: Some(5),
        ..paired("fp-dest", "pair-d", Some(link(6)))
    });
    assert!(!review.observe(&reconnecting, &marks));
    assert_eq!(review.stop(), None);
    // The same fingerprint with a new pairing id, read over the new link,
    // with no gap in the inventory seen: the pairing was made again.
    let mut repaired = computers.clone();
    repaired[1].seen = Seen::Paired(paired("fp-dest", "pair-d2", Some(link(6))));
    assert!(review.observe(&repaired, &marks));
    assert_eq!(review.stop(), Some(&Stop::Invalid(Invalid::Repaired)));
    // Another pairing under the machine: unpaired.
    let (mut review, _) = Review::open(
        2,
        choice_of(&picker(PROJECT, &computers, &marks), SOURCE, DEST),
        &computers,
    );
    let mut replaced = computers.clone();
    replaced[1].seen = Seen::Paired(paired("fp-other", "pair-d", Some(link(6))));
    assert!(review.observe(&replaced, &marks));
    assert_eq!(review.stop(), Some(&Stop::Invalid(Invalid::Unpaired)));
}

/// Review 1 of the choice from the source into the destination, its
/// selection roster matched.
fn open_review(computers: &[Computer<'_>]) -> Review {
    let choice = choice_of(&picker(PROJECT, computers, &Marks::default()), SOURCE, DEST);
    let (mut review, read) = Review::open(1, choice, computers);
    assert!(review.selection_answered(read, matching_roster()));
    assert!(review.backup_ready());
    review
}

/// Presses Preview and answers its roster read with a matching roster.
fn press_preview(review: &mut Review, latest: bool) -> (u64, Request) {
    let read = review.press_preview(latest).unwrap();
    review
        .preview_roster_answered(read, matching_roster())
        .unwrap()
}

fn entry(path: &str) -> Entry {
    Entry {
        path: path.into(),
        copy: None,
    }
}

#[test]
fn a_preview_shows_each_category_with_its_own_names_and_counts() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let mut review = open_review(&computers);
    let (read, request) = press_preview(&mut review, true);
    assert_eq!(request, pair().preview(None));
    assert!(review.previewed(read, response("preview")));
    let preview = review.preview().unwrap();
    assert_eq!(preview.generation(), 2);
    assert_eq!(
        preview.shown(List::NewFiles),
        (&[entry("docs/new-a"), entry("docs/new-b")][..], 2)
    );
    assert_eq!(
        preview.shown(List::Updated),
        (&[entry("docs/updated")][..], 1)
    );
    // A conflict shows the current file next to the incoming name.
    let conflict = Entry {
        path: "docs/conflict".into(),
        copy: Some("docs/conflict.from-Example computer".into()),
    };
    assert_eq!(preview.shown(List::Conflicts), (&[conflict][..], 1));
    // Removed on the source is only reported.
    assert_eq!(
        preview.shown(List::RemovedOnSource),
        (&[entry("docs/removed")][..], 1)
    );
    // Unchanged files are only counted: no list holds them.
    assert_eq!(preview.changes.unchanged_count, 2);
    assert_eq!(List::ALL.len(), 6);
    for list in List::ALL {
        assert!(!preview.more(list));
        assert!(review.clone().show_more(list).is_none());
    }
    let new = review.bring_write(&computers, &Marks::default()).unwrap();
    assert_eq!(
        new.write,
        Write::Bring {
            pair: pair(),
            generation: 2,
            refresh: false
        }
    );
}

/// The recorded `preview`, hand-changed to count 150 new files and give the
/// first 100 of them.
fn long_preview(names: &[String]) -> Result<Vec<u8>, CallError> {
    let mut reply = sample("preview").1;
    reply["result"]["newFiles"] = json!(names[..100]);
    reply["result"]["newFilesCount"] = json!(names.len());
    bytes(&reply)
}

/// A page in the recorded `preview-list` shape.
fn page(generation: u64, names: &[String], next: Option<&str>) -> Result<Vec<u8>, CallError> {
    bytes(&json!({"result": {"generation": generation, "newFiles": names, "next": next}}))
}

fn names(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("docs/new-{n:03}")).collect()
}

#[test]
fn a_category_past_one_hundred_names_is_paged_one_show_more_press_at_a_time() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let mut review = open_review(&computers);
    let (read, _) = press_preview(&mut review, true);
    let names = names(150);
    assert!(review.previewed(read, long_preview(&names)));
    let preview = review.preview().unwrap();
    assert_eq!(preview.shown(List::NewFiles).0.len(), 100);
    assert_eq!(preview.shown(List::NewFiles).1, 150);
    assert!(preview.more(List::NewFiles));
    assert!(!preview.more(List::Updated));
    // The first page starts the list again, without `after`.
    let (first, request) = review.show_more(List::NewFiles).unwrap();
    assert_eq!(request, pair().preview_page(2, List::NewFiles, None));
    // Nothing more is read before that page answers.
    assert!(review.show_more(List::NewFiles).is_none());
    assert!(review.page_answered(first, page(2, &names[..100], Some("docs/new-099"))));
    assert_eq!(review.preview().unwrap().shown(List::NewFiles).0.len(), 100);
    // The next press goes on from the page's own `next`.
    let (second, request) = review.show_more(List::NewFiles).unwrap();
    assert_eq!(
        request,
        pair().preview_page(2, List::NewFiles, Some("docs/new-099"))
    );
    assert!(review.page_answered(second, page(2, &names[100..], None)));
    let preview = review.preview().unwrap();
    let (shown, count) = preview.shown(List::NewFiles);
    assert_eq!((shown.len(), count), (150, 150));
    assert_eq!(shown[149], entry("docs/new-149"));
    assert!(!preview.more(List::NewFiles));
    assert_eq!(review.stop(), None);
    assert!(review.bring_write(&computers, &Marks::default()).is_some());
}

#[test]
fn the_recorded_pages_overlap_the_preview_and_complete_it() {
    let changes = project_files::previewed(response("preview")).unwrap();
    let first = entries(&changes, List::NewFiles);
    let mut pages = Pages::default();
    for name in ["preview-list", "preview-list-next"] {
        let page = project_files::page(response(name), List::NewFiles).unwrap();
        assert_eq!(pages.take(page, 2, &first, 2), Ok(()), "{name}");
    }
    assert!(pages.done);
    assert_eq!(pages.entries, first);
}

#[test]
fn a_page_that_disagrees_with_the_preview_ends_its_review() {
    let first = vec![entry("docs/a"), entry("docs/b")];
    // Hand-built pages in the recorded `preview-list` shape, taken in turn.
    let take = |pages: Vec<(u64, Vec<&str>, Option<&str>)>, count: u64| -> Result<(), PageFault> {
        let mut sequence = Pages::default();
        for (generation, names, next) in pages {
            let page = page_of(generation, &names, next);
            sequence.take(page, 2, &first, count)?;
        }
        Ok(())
    };
    assert_eq!(take(vec![(2, vec!["docs/a", "docs/b"], None)], 2), Ok(()));
    // A name already seen changed, at the start or further on.
    assert_eq!(
        take(vec![(2, vec!["docs/z"], Some("z"))], 2),
        Err(PageFault::Changed)
    );
    assert_eq!(
        take(vec![(2, vec!["docs/a", "docs/c"], None)], 2),
        Err(PageFault::Changed)
    );
    // The completed list is shorter or longer than its count.
    assert_eq!(
        take(vec![(2, vec!["docs/a", "docs/b"], None)], 3),
        Err(PageFault::LengthDiffers)
    );
    assert_eq!(
        take(vec![(2, vec!["docs/a", "docs/b", "docs/c"], None)], 2),
        Err(PageFault::LengthDiffers)
    );
    // A cursor given again, or a page that names nothing and goes on.
    assert_eq!(
        take(
            vec![
                (2, vec!["docs/a"], Some("a")),
                (2, vec!["docs/b"], Some("a"))
            ],
            3
        ),
        Err(PageFault::RepeatedCursor)
    );
    assert_eq!(
        take(vec![(2, vec![], Some("a"))], 2),
        Err(PageFault::RepeatedCursor)
    );
    // A name given twice in the sequence.
    assert_eq!(
        take(
            vec![
                (2, vec!["docs/a", "docs/b"], Some("b")),
                (2, vec!["docs/a"], None)
            ],
            3
        ),
        Err(PageFault::Duplicate)
    );
    // A page of another point.
    assert_eq!(
        take(vec![(3, vec!["docs/a", "docs/b"], None)], 2),
        Err(PageFault::NewGeneration)
    );
    // More names than a page holds.
    let many = names(101);
    assert_eq!(
        take(
            vec![(2, many.iter().map(String::as_str).collect(), None)],
            200
        ),
        Err(PageFault::Oversized)
    );
    // A conflict whose incoming name changed at the same path.
    let conflicts = vec![Entry {
        path: "docs/conflict".into(),
        copy: Some("docs/conflict.from-Example computer".into()),
    }];
    let changed = bytes(&json!({"result": {
        "generation": 2,
        "conflicts": [{"path": "docs/conflict", "copy": "docs/conflict.from-Elsewhere"}],
        "next": null,
    }}));
    let changed = project_files::page(changed, List::Conflicts).unwrap();
    assert_eq!(
        Pages::default().take(changed, 2, &conflicts, 1),
        Err(PageFault::Changed)
    );
}

/// A page of new files, decoded, in the recorded `preview-list` shape.
fn page_of(generation: u64, names: &[&str], next: Option<&str>) -> PreviewPage {
    let reply = json!({"result": {"generation": generation, "newFiles": names, "next": next}});
    project_files::page(bytes(&reply), List::NewFiles).unwrap()
}

#[test]
fn a_page_that_breaks_its_review_leaves_nothing_to_copy() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let names = names(150);
    let mut review = open_review(&computers);
    let (read, _) = press_preview(&mut review, true);
    assert!(review.previewed(read, long_preview(&names)));
    let (first, _) = review.show_more(List::NewFiles).unwrap();
    // Hand-built: the recorded `preview-list` shape without its list.
    let missing = bytes(&json!({"result": {"generation": 2, "next": null}}));
    assert!(review.page_answered(first, missing));
    assert_eq!(review.stop(), Some(&Stop::Pages(PageFault::Unreadable)));
    assert!(review.preview().is_none());
    assert!(review.show_more(List::NewFiles).is_none());
    assert!(review.bring_write(&computers, &Marks::default()).is_none());
    // Only a new preview goes on.
    let (read, _) = press_preview(&mut review, false);
    assert!(review.previewed(read, long_preview(&names)));
    assert!(review.bring_write(&computers, &Marks::default()).is_some());
    // A page that only failed to arrive can be asked for again.
    let (first, _) = review.show_more(List::NewFiles).unwrap();
    let lost = Err(CallError::OutcomeUnknown("timed out".into()));
    assert!(review.page_answered(first, lost));
    assert_eq!(review.stop(), None);
    assert!(review.show_more(List::NewFiles).is_some());
}

#[test]
fn a_stale_page_never_replaces_a_current_one() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let names = names(150);
    let mut review = open_review(&computers);
    let (read, _) = press_preview(&mut review, true);
    assert!(review.previewed(read, long_preview(&names)));
    let (stale, _) = review.show_more(List::NewFiles).unwrap();
    // A fresh preview replaces the one the page was asked for.
    let (read, _) = press_preview(&mut review, true);
    assert!(review.previewed(read, long_preview(&names)));
    let before = review.clone();
    assert!(!review.page_answered(stale, page(2, &names[..100], Some("docs/new-099"))));
    assert_eq!(review, before);
    // A page answered twice is taken once.
    let (current, _) = review.show_more(List::NewFiles).unwrap();
    assert!(review.page_answered(current, page(2, &names[..100], Some("docs/new-099"))));
    let taken = review.clone();
    assert!(!review.page_answered(current, page(2, &names[..100], Some("docs/new-099"))));
    assert_eq!(review, taken);
}

/// The recorded `project-run` receipt: point 1 of the source, backing up
/// the source folder.
fn recorded_run() -> ProjectRun {
    project_files::run(response("project-run")).unwrap()
}

#[test]
fn a_backup_pins_its_point_only_for_the_matched_source_and_its_exact_folder() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let mut review = open_review(&computers);
    assert!(review.ran(&recorded_run()));
    assert_eq!(review.pin(), Some(1));
    let (_, request) = press_preview(&mut review, false);
    assert_eq!(request, pair().preview(Some(1)));
    // Hand-built from the recorded receipt: another computer's run, and a
    // run that lists only a sibling folder. Each shows its result, drops the
    // pin, and falls back to nothing on its own.
    let mut other_computer = recorded_run();
    other_computer.computer.id = DEST_ID.into();
    let mut sibling_only = recorded_run();
    sibling_only.folders[0].path = "/example/sibling".into();
    for run in [other_computer, sibling_only] {
        assert!(review.ran(&recorded_run()));
        assert!(!review.ran(&run));
        assert_eq!(review.pin(), None);
        let read = review.press_preview(false).unwrap();
        let (_, request) = review
            .preview_roster_answered(read, matching_roster())
            .unwrap();
        assert_eq!(request, pair().preview(None));
    }
    // Without a matched selection roster nothing is pinned.
    let choice = review.choice().clone();
    let (mut unmatched, read) = Review::open(2, choice, &computers);
    assert!(unmatched.selection_answered(read, roster(vec![row(DEST_ID, json!(DEST), true)])));
    assert!(!unmatched.backup_ready());
    assert!(unmatched.run_write(&computers).is_none());
    assert!(!unmatched.ran(&recorded_run()));
}

#[test]
fn a_pinned_preview_of_another_point_makes_no_review() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let mut review = open_review(&computers);
    // The recorded run published point 1; the recorded preview answers 2.
    assert!(review.ran(&recorded_run()));
    let (read, request) = press_preview(&mut review, false);
    assert_eq!(request, pair().preview(Some(1)));
    assert!(review.previewed(read, response("preview")));
    assert_eq!(review.stop(), Some(&Stop::PinMismatch));
    assert!(review.preview().is_none());
    assert!(review.show_more(List::NewFiles).is_none());
    assert!(review.bring_write(&computers, &Marks::default()).is_none());
    // Only an explicit preview of the latest point goes on; it drops the pin.
    assert_eq!(review.press_preview(false), None);
    let (read, request) = press_preview(&mut review, true);
    assert_eq!(request, pair().preview(None));
    assert_eq!(review.pin(), None);
    assert!(review.previewed(read, response("preview")));
    assert!(review.bring_write(&computers, &Marks::default()).is_some());
}

#[test]
fn every_event_that_ends_a_pin_drops_it() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let pinned = || {
        let mut review = open_review(&computers);
        assert!(review.ran(&recorded_run()));
        review
    };
    // `generation_unavailable` on the pinned point, recorded for a copy and
    // answered here to the preview: a preview of the latest point is offered.
    let mut review = pinned();
    let (read, _) = press_preview(&mut review, false);
    assert!(review.previewed(read, error("bring-generation-unavailable")));
    assert_eq!((review.pin(), review.stop()), (None, Some(&Stop::Expired)));
    let (_, request) = press_preview(&mut review, false);
    assert_eq!(request, pair().preview(None));
    // An explicit preview of the latest point.
    let mut review = pinned();
    review.press_preview(true);
    assert_eq!(review.pin(), None);
    // A change of the source's link.
    let mut review = pinned();
    let mut relinked = computers.clone();
    relinked[0].seen = Seen::Paired(paired("fp-source", "pair-s", Some(link(8))));
    assert!(review.observe(&relinked, &Marks::default()));
    assert_eq!((review.pin(), review.stop()), (None, None));
    // A pinned preview's own roster that matches another backup id: the pin
    // goes and nothing is previewed.
    let mut review = pinned();
    let read = review.press_preview(false).unwrap();
    let other = roster(vec![
        row(DEST_ID, json!(DEST), true),
        row("00000000000000000000000000000009", json!(SOURCE), false),
    ]);
    assert_eq!(review.preview_roster_answered(read, other), None);
    assert_eq!(
        (review.pin(), review.stop()),
        (None, Some(&Stop::OtherBackupId))
    );
    // A roster that no longer has the source in the account.
    let mut review = pinned();
    let read = review.press_preview(false).unwrap();
    let absent = roster(vec![row(DEST_ID, json!(DEST), true)]);
    assert_eq!(review.preview_roster_answered(read, absent), None);
    assert_eq!(review.pin(), None);
    // A roster read that only failed keeps the pin for its retry.
    let mut review = pinned();
    let read = review.press_preview(false).unwrap();
    let lost = Err(CallError::OutcomeUnknown("timed out".into()));
    assert_eq!(review.preview_roster_answered(read, lost), None);
    assert_eq!(review.pin(), Some(1));
    // Done, Back, Escape, closing the review or the window, leaving the
    // page, and choosing another source or destination all end the review;
    // the one opened next starts with no pin.
    let mut again = open_review(&computers);
    assert_eq!(again.pin(), None);
    let (_, request) = press_preview(&mut again, false);
    assert_eq!(request, pair().preview(None));
}

#[test]
fn only_a_fresh_preview_sets_the_point_a_copy_brings() {
    let on_dest = dest_listing();
    // Hand-built from the recorded `sources` row: the pair last brought
    // point 5. That point is history, never sent.
    let mut pairs = saved();
    pairs[0].generation = Some(5);
    let computers = vec![
        computer(
            SOURCE,
            Seen::Paired(paired("fp-source", "pair-s", None)),
            None,
            None,
        ),
        computer(
            DEST,
            Seen::Paired(paired("fp-dest", "pair-d", Some(link(5)))),
            Some(&on_dest),
            Some(pairs.as_slice()),
        ),
    ];
    let marks = Marks::default();
    let choice = choice_of(&picker(PROJECT, &computers, &marks), SOURCE, DEST);
    assert_eq!(choice.source_state, SourceState::Away);
    let (mut review, read) = Review::open(1, choice, &computers);
    review.selection_answered(read, matching_roster());
    let (read, request) = press_preview(&mut review, false);
    assert_eq!(request, pair().preview(None));
    // Hand-built from the recorded `preview`: point 7, with 150 new files.
    let mut reply = sample("preview").1;
    reply["result"]["generation"] = json!(7);
    reply["result"]["newFiles"] = json!(names(150)[..100]);
    reply["result"]["newFilesCount"] = json!(150);
    assert!(review.previewed(read, bytes(&reply)));
    let (_, request) = review.show_more(List::NewFiles).unwrap();
    assert_eq!(request, pair().preview_page(7, List::NewFiles, None));
    let new = review.bring_write(&computers, &marks).unwrap();
    assert_eq!(
        new.write,
        Write::Bring {
            pair: pair(),
            generation: 7,
            refresh: true
        }
    );
    // A backup's receipt is not a preview: the review previews again before
    // anything can be copied.
    let on_source = source_listing();
    let mut online = computers.clone();
    online[0] = computer(
        SOURCE,
        Seen::Paired(paired("fp-source", "pair-s", Some(link(7)))),
        Some(&on_source),
        None,
    );
    review.ran(&recorded_run());
    assert!(review.bring_write(&online, &marks).is_none());
}

#[test]
fn a_refresh_whose_pair_names_another_backup_id_previews_nothing() {
    let on_dest = dest_listing();
    let mut pairs = saved();
    pairs[0].from.computer = "00000000000000000000000000000009".into();
    let computers = vec![
        computer(
            SOURCE,
            Seen::Paired(paired("fp-source", "pair-s", None)),
            None,
            None,
        ),
        computer(DEST, Seen::Here, Some(&on_dest), Some(pairs.as_slice())),
    ];
    let choice = choice_of(
        &picker(PROJECT, &computers, &Marks::default()),
        SOURCE,
        DEST,
    );
    let (mut review, _) = Review::open(1, choice, &computers);
    let read = review.press_preview(false).unwrap();
    assert_eq!(
        review.preview_roster_answered(read, matching_roster()),
        None
    );
    assert_eq!(review.stop(), Some(&Stop::OtherBackupId));
}

#[test]
fn a_copys_result_is_its_own_receipt_never_the_reviewed_names() {
    let reviewed = project_files::previewed(response("preview")).unwrap();
    let brought = project_files::brought(response("bring-keeps-local-deletion")).unwrap();
    assert_eq!(brought.generation, reviewed.generation);
    assert_eq!(
        entries(&brought, List::KeptLocal),
        vec![entry("docs/deleted-locally"), entry("docs/kept")]
    );
    assert_eq!(brought.new_files_count, 0);
    assert!(entries(&brought, List::NewFiles).is_empty());
    assert_ne!(
        entries(&reviewed, List::NewFiles),
        entries(&brought, List::NewFiles)
    );
    // Hand-built from the recorded `bring`: five new files counted, two
    // given. That list is partial; the others are whole.
    let mut reply = sample("bring").1;
    reply["result"]["newFilesCount"] = json!(5);
    let truncated = project_files::brought(bytes(&reply)).unwrap();
    assert!(truncated.partial(List::NewFiles));
    assert!(
        List::ALL
            .into_iter()
            .filter(|list| *list != List::NewFiles)
            .all(|list| !truncated.partial(list))
    );
}

#[test]
fn a_backups_result_gives_each_skipped_entry_with_its_reason() {
    let run = recorded_run();
    let skipped = run.folders[0].skipped.as_ref().unwrap();
    assert_eq!(skipped[0].path, "/example/source/docs");
    assert!(
        skipped[0]
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("skip-link"))
    );
}

/// What the app observes, as the write rules ask about it.
#[derive(Clone, Default)]
struct World {
    /// By fingerprint: the account's paired inventory.
    paired: BTreeMap<String, Paired>,
    /// By machine: current listings.
    listings: BTreeMap<String, Listing>,
    /// By destination and project: the latest `sources` answers.
    saved: BTreeMap<(String, String), Vec<SavedPair>>,
}

impl Sight for World {
    fn paired(&self, fingerprint: &str) -> Option<Paired> {
        self.paired.get(fingerprint).cloned()
    }

    fn listing(&self, machine: &str) -> Option<&Listing> {
        self.listings.get(machine)
    }

    fn saved(&self, destination: &str, project: &str) -> Option<&[SavedPair]> {
        self.saved
            .get(&(destination.to_owned(), project.to_owned()))
            .map(Vec::as_slice)
    }
}

impl World {
    fn set(&mut self, paired: Paired) {
        self.paired.insert(paired.fingerprint.clone(), paired);
    }
}

/// Both computers paired and online, listing the project's folders, and
/// the destination reporting the recorded pair.
fn world() -> World {
    let mut world = World::default();
    world.set(paired("fp-source", "pair-s", Some(link(7))));
    world.set(paired("fp-dest", "pair-d", Some(link(5))));
    world.listings.insert(SOURCE.into(), source_listing());
    world.listings.insert(DEST.into(), dest_listing());
    world.saved.insert((DEST.into(), PROJECT.into()), saved());
    world
}

fn endpoint(machine: &str, roles: &[Role], fingerprint: &str, pairing: Option<&str>) -> Endpoint {
    Endpoint {
        machine: machine.into(),
        roles: roles.iter().copied().collect(),
        fingerprint: fingerprint.into(),
        pairing_id: pairing.map(str::to_owned),
    }
}

/// A copy of point 2 through the recorded pair, between two paired
/// computers.
fn bring_new(refresh: bool) -> NewWrite {
    NewWrite {
        write: Write::Bring {
            pair: pair(),
            generation: 2,
            refresh,
        },
        source: SOURCE.into(),
        source_backup_id: SOURCE_ID.into(),
        destination: DEST.into(),
        endpoints: vec![
            endpoint(
                DEST,
                &[Role::RequestTarget, Role::RosterDestination],
                "fp-dest",
                Some("pair-d"),
            ),
            endpoint(SOURCE, &[Role::BringSource], "fp-source", Some("pair-s")),
        ],
    }
}

/// A backup of the project's one folder on the paired source, reviewed for
/// the paired destination.
fn run_new() -> NewWrite {
    NewWrite {
        write: Write::Run {
            project: PROJECT.into(),
            folders: [SOURCE_PATH.to_owned()].into(),
        },
        source: SOURCE.into(),
        source_backup_id: SOURCE_ID.into(),
        destination: DEST.into(),
        endpoints: vec![
            endpoint(SOURCE, &[Role::RequestTarget], "fp-source", Some("pair-s")),
            endpoint(DEST, &[Role::RosterDestination], "fp-dest", Some("pair-d")),
        ],
    }
}

const A: Owner = Owner {
    window: 1,
    review: 1,
};
const B: Owner = Owner {
    window: 2,
    review: 2,
};

fn timed_out() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown("timed out".into()))
}

/// The recorded receipt of `new`'s write.
fn receipt(new: &NewWrite) -> Result<Vec<u8>, CallError> {
    match new.write {
        Write::Run { .. } => response("project-run"),
        Write::Bring { .. } => response("bring"),
    }
}

/// Presses `new` in review A and loses its answer.
fn lost(records: &mut Records, new: NewWrite) -> Attempt {
    let attempt = records.press(new, A).unwrap();
    let settled = records.answered(attempt, timed_out()).unwrap();
    assert_eq!(settled.end, End::Lost { held: true });
    attempt
}

#[test]
fn a_write_is_held_against_its_target_with_each_computer_in_its_role() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let marks = Marks::default();
    let mut review = open_review(&computers);
    let run = review.run_write(&computers).unwrap();
    assert_eq!(run, run_new());
    assert_eq!(
        run.target(),
        Target::Run {
            source: SOURCE.into(),
            project: PROJECT.into()
        }
    );
    let (read, _) = press_preview(&mut review, true);
    review.previewed(read, response("preview"));
    let bring = review.bring_write(&computers, &marks).unwrap();
    assert_eq!(bring, bring_new(false));
    assert_eq!(bring.target(), review.bring_target());
    // This computer records nothing.
    let mut here = computers.clone();
    here[1].seen = Seen::Here;
    let local = review.bring_write(&here, &marks).unwrap();
    assert_eq!(local.endpoints, vec![bring_new(false).endpoints[1].clone()]);
    // One record per target; the only send to a held target is Try again.
    let mut records = Records::default();
    let attempt = records.press(bring.clone(), A).unwrap();
    assert_eq!(attempt.number, 1);
    let record = records.get(&bring.target()).unwrap();
    assert_eq!(record.state(), State::Out);
    assert_eq!(record.request_target(), DEST);
    assert_eq!(record.request(), pair().bring(2, record.key()));
    assert!(!record.key().is_empty());
    assert_eq!(records.press(bring, B), None);
    // A backup of the project on the source is another target.
    let run_attempt = records.press(run, B).unwrap();
    assert_ne!(run_attempt.record, attempt.record);
    let record = records.of(run_attempt).unwrap();
    assert_eq!(record.request_target(), SOURCE);
    assert_eq!(
        record.request(),
        project_files::project_run(PROJECT, record.key())
    );
}

#[test]
fn an_answer_settles_releases_or_holds_its_write() {
    // Hand-built in the recorded `bring` shape: a receipt of point 3 for a
    // copy of point 2.
    let mut other_point = sample("bring").1;
    other_point["result"]["generation"] = json!(3);
    let unknown = module_error(&json!({"code": "mystery", "message": "?"}));
    let missing = module_error(&json!({"code": "unknown_method", "message": "?"}));
    let cases: Vec<(NewWrite, Result<Vec<u8>, CallError>, End)> = vec![
        // Refused before it was handed over: the last check, a missing
        // offer or a replaced link.
        (
            bring_new(false),
            Err(PairedError::OperationNotShared.into()),
            End::NotSent { held: false },
        ),
        (
            run_new(),
            Err(PairedError::NotSent(PairedFailure::CannotBeReached).into()),
            End::NotSent { held: false },
        ),
        // Handed over: a failure, a cancel, a timeout or a malformed reply
        // may follow a write that left.
        (
            bring_new(false),
            Err(PairedError::Failed(PairedFailure::CannotBeReached).into()),
            End::Lost { held: true },
        ),
        (run_new(), timed_out(), End::Lost { held: true }),
        (
            bring_new(false),
            Ok(b"{\"result\":".to_vec()),
            End::Lost { held: true },
        ),
        (run_new(), Ok(b"{}".to_vec()), End::Lost { held: true }),
        // A transport's own "not sent" without proof that nothing was
        // forwarded.
        (
            bring_new(false),
            Err(CallError::NotSent("unusable reply".into())),
            End::Lost { held: true },
        ),
        (
            bring_new(false),
            bytes(&other_point),
            End::Lost { held: true },
        ),
    ];
    for (new, result, end) in cases {
        let mut records = Records::default();
        let target = new.target();
        let attempt = records.press(new, A).unwrap();
        let settled = records.answered(attempt, result).unwrap();
        assert_eq!(settled.end, end);
        assert_eq!(settled.owner, A);
        assert_eq!(records.holds(&target), !settled.released());
    }
    // Every decoded error frame settles and releases.
    for (result, class) in [
        (error("bring-busy"), Class::Busy),
        (error("bring-no-operator-key"), Class::SetupNeeded),
        (error("bring-operator-declined"), Class::NotRun),
        (error("bring-generation-unavailable"), Class::Expired),
        (unknown, Class::Unrecorded),
        (missing, Class::Unsupported),
    ] {
        let mut records = Records::default();
        let attempt = records.press(bring_new(false), A).unwrap();
        let settled = records.answered(attempt, result).unwrap();
        let End::Refused(refusal) = &settled.end else {
            panic!("not settled by a refusal: {settled:?}");
        };
        assert_eq!(Class::of_refusal(refusal), class);
        assert!(settled.released());
        assert!(records.iter().next().is_none());
    }
    // A recorded `busy` on a backup too.
    let mut records = Records::default();
    let attempt = records.press(run_new(), A).unwrap();
    let settled = records
        .answered(attempt, error("project-run-busy"))
        .unwrap();
    assert!(
        matches!(&settled.end, End::Refused(refusal) if Class::of_refusal(refusal) == Class::Busy)
    );
    // A copy's receipt of its own point.
    let mut records = Records::default();
    let attempt = records.press(bring_new(false), A).unwrap();
    let settled = records.answered(attempt, response("bring")).unwrap();
    assert!(matches!(&settled.end, End::Brought(changes) if changes.generation == 2));
    // A backup's receipt is success whatever its point: the recorded run's
    // point 1 is never held against the account's later point 2.
    let mut records = Records::default();
    let attempt = records.press(run_new(), A).unwrap();
    let settled = records.answered(attempt, response("project-run")).unwrap();
    assert_eq!(settled.end, End::Ran(recorded_run()));
    assert!(records.iter().next().is_none());
}

#[test]
fn try_again_reads_the_roster_destinations_roster_then_sends_the_stored_write() {
    let marks = Marks::default();
    for new in [bring_new(false), run_new()] {
        let world = world();
        let mut records = Records::default();
        let target = new.target();
        let first = lost(&mut records, new.clone());
        let key = records.get(&target).unwrap().key().to_owned();
        let request = records.get(&target).unwrap().request();
        assert_eq!(
            records.eligibility(&target, &world, &marks),
            Some(Eligibility::Ready)
        );
        // B presses Try again: the record moves to out under B, and only the
        // roster is read until it answers.
        let again = records.try_again(first, B, &world, &marks).unwrap();
        assert_eq!(again.number, 2);
        let record = records.get(&target).unwrap();
        assert_eq!(
            (record.state(), record.owner(), record.roster_destination()),
            (State::Checking, B, DEST)
        );
        assert!(!records.may_send(again));
        assert_eq!(
            records.roster_answered(again, matching_roster()),
            Some(RosterStep::Send)
        );
        assert!(records.may_send(again));
        let record = records.get(&target).unwrap();
        assert_eq!((record.key(), record.request()), (key.as_str(), request));
        // A late answer to A's attempt settles nothing; B's own does, and
        // only B is told.
        assert_eq!(records.answered(first, receipt(&new)), None);
        let settled = records.answered(again, receipt(&new)).unwrap();
        assert_eq!(settled.owner, B);
        assert!(!records.holds(&target));
    }
}

#[test]
fn a_try_again_whose_roster_fails_or_no_longer_matches_sends_nothing() {
    /// Makes a roster answer afresh for each write, since an error can't be
    /// copied.
    type Answer = fn() -> Result<Vec<u8>, CallError>;
    let marks = Marks::default();
    // Hand-built from the recorded rows, but for the recorded refusal.
    let cases: Vec<(Answer, RosterStep)> = vec![
        (timed_out, RosterStep::Lost),
        (
            || {
                bytes(&json!({"result": {
                    "items": [row(DEST_ID, json!(DEST), true), row(SOURCE_ID, json!(SOURCE), false)],
                    "next": "page-2",
                }}))
            },
            RosterStep::Lost,
        ),
        // A roster that matches the source to another backup id: the
        // record's source isn't in this account any more.
        (
            || {
                roster(vec![
                    row(DEST_ID, json!(DEST), true),
                    row("00000000000000000000000000000009", json!(SOURCE), false),
                ])
            },
            RosterStep::Released,
        ),
        (|| error("project-run-not-enrolled"), RosterStep::Released),
        (
            || roster(vec![row(DEST_ID, json!(DEST), true)]),
            RosterStep::Released,
        ),
    ];
    for (answer, step) in cases {
        for new in [bring_new(true), run_new()] {
            let world = world();
            let mut records = Records::default();
            let target = new.target();
            let first = lost(&mut records, new);
            let key = records.get(&target).unwrap().key().to_owned();
            let again = records.try_again(first, B, &world, &marks).unwrap();
            assert_eq!(records.roster_answered(again, answer()), Some(step));
            assert!(!records.may_send(again));
            if step == RosterStep::Lost {
                let record = records.get(&target).unwrap();
                assert_eq!((record.state(), record.key()), (State::Lost, key.as_str()));
                assert_eq!(
                    records.eligibility(&target, &world, &marks),
                    Some(Eligibility::Ready)
                );
            } else {
                assert!(!records.holds(&target));
            }
        }
    }
}

#[test]
fn a_roster_answer_after_the_exit_or_for_an_earlier_attempt_sends_nothing() {
    let world = world();
    let marks = Marks::default();
    let mut records = Records::default();
    let target = bring_new(false).target();
    let first = lost(&mut records, bring_new(false));
    let second = records.try_again(first, A, &world, &marks).unwrap();
    assert_eq!(
        records.roster_answered(second, timed_out()),
        Some(RosterStep::Lost)
    );
    let third = records.try_again(second, A, &world, &marks).unwrap();
    // The answer to the second attempt's roster read comes late.
    assert_eq!(records.roster_answered(second, matching_roster()), None);
    assert_eq!(records.get(&target).unwrap().state(), State::Checking);
    assert_eq!(
        records.roster_answered(third, timed_out()),
        Some(RosterStep::Lost)
    );
    // The exit releases; the third attempt's late roster does nothing.
    assert!(records.exit(third));
    assert_eq!(records.roster_answered(third, matching_roster()), None);
    assert!(!records.holds(&target));
}

#[test]
fn a_try_again_that_never_left_returns_to_lost_with_its_key() {
    let world = world();
    let marks = Marks::default();
    let mut records = Records::default();
    let target = bring_new(false).target();
    let first = lost(&mut records, bring_new(false));
    let key = records.get(&target).unwrap().key().to_owned();
    let again = records.try_again(first, B, &world, &marks).unwrap();
    records.roster_answered(again, matching_roster());
    let refused = Err(PairedError::OperationNotShared.into());
    let settled = records.answered(again, refused).unwrap();
    assert_eq!(settled.end, End::NotSent { held: true });
    let record = records.get(&target).unwrap();
    assert_eq!((record.state(), record.key()), (State::Lost, key.as_str()));
    // A competing write with a new key to the same target sends nothing.
    assert_eq!(records.press(bring_new(false), A), None);
}

#[test]
fn a_press_or_exit_drawn_for_an_earlier_attempt_does_nothing() {
    let world = world();
    let marks = Marks::default();
    let mut records = Records::default();
    let target = bring_new(false).target();
    let first = lost(&mut records, bring_new(false));
    let drawn = records.get(&target).unwrap().try_again_operation();
    // Windows A and B both show the lost record; A's Try again goes first.
    let again = records.try_again(first, A, &world, &marks).unwrap();
    assert_ne!(records.get(&target).unwrap().try_again_operation(), drawn);
    assert_eq!(records.try_again(first, B, &world, &marks), None);
    assert!(!records.exit(first));
    let record = records.get(&target).unwrap();
    assert_eq!((record.attempt(), record.owner()), (again, A));
    // A delayed reply to a released record never settles a newer one for
    // the same target.
    records.roster_answered(again, matching_roster());
    records.answered(again, response("bring"));
    let newer = records.press(bring_new(false), B).unwrap();
    assert_eq!(records.answered(again, timed_out()), None);
    assert_eq!(records.answered(first, response("bring")), None);
    assert_eq!(records.of(newer).unwrap().state(), State::Out);
}

#[test]
fn a_terminal_event_while_a_write_is_out_retires_its_attempt() {
    // A withdrawal for a copy, a sibling folder for a backup, and a
    // pairing made again for either.
    let mut withdrawn = Marks::default();
    withdrawn.listing_withdrawn(SOURCE);
    let mut sibling = world();
    sibling.listings.insert(
        SOURCE.into(),
        listing(&[(PROJECT, &[SOURCE_PATH, "/example/sibling"])]),
    );
    let mut repaired = world();
    repaired.set(paired("fp-dest", "pair-d2", Some(link(5))));
    let cases = [
        (bring_new(false), world(), withdrawn),
        (run_new(), sibling, Marks::default()),
        (bring_new(false), repaired.clone(), Marks::default()),
        (run_new(), repaired, Marks::default()),
    ];
    for (new, after, marks) in cases {
        for (answer, released) in [
            (receipt(&new), true),
            (timed_out(), true),
            (Err(PairedError::OperationNotShared.into()), true),
        ] {
            let mut marks = marks.clone();
            let mut records = Records::default();
            let target = new.target();
            let attempt = records.press(new.clone(), A).unwrap();
            assert!(records.observe(&after, &mut marks).is_empty());
            let record = records.get(&target).unwrap();
            assert!(record.retired());
            // The exclusion holds: B's own press sends nothing, and the
            // attempt itself may not go now.
            assert_eq!(records.press(new.clone(), B), None);
            assert!(!records.may_send(attempt));
            let settled = records.answered(attempt, answer).unwrap();
            assert_eq!(settled.released(), released);
            assert!(!records.holds(&target));
            assert!(!matches!(settled.end, End::Lost { held: true }));
        }
    }
}

/// A paired computer on link `binding` whose standing catalog shares every
/// operation but those `change` sets.
fn sharing(
    fingerprint: &str,
    pairing: &str,
    binding: u64,
    change: impl FnOnce(&mut Offers),
) -> Paired {
    let mut shared = offers(Offer::Shared);
    change(&mut shared);
    Paired {
        link: Some(Link {
            binding,
            catalog: Some(Catalog {
                token: Token::Stands,
                offers: shared,
                receipt: binding * 10,
            }),
        }),
        ..paired(fingerprint, pairing, Some(link(binding)))
    }
}

/// The paired computer `fingerprint` with its link gone, its pairing id
/// still read over its last one.
fn unlinked(fingerprint: &str, pairing: &str, binding: u64) -> Paired {
    Paired {
        link: None,
        ..paired(fingerprint, pairing, Some(link(binding)))
    }
}

/// Whether Try again is offered on `new` lost, as `world` stands.
fn eligibility_of(new: NewWrite, world: &World) -> Eligibility {
    let mut records = Records::default();
    let target = new.target();
    lost(&mut records, new);
    records
        .eligibility(&target, world, &Marks::default())
        .unwrap()
}

#[test]
fn try_again_is_offered_by_each_computers_role() {
    // A lost first copy whose paired source is online and still sharing the
    // folder, though it never offers the copy itself: eligible.
    let mut world = world();
    world.set(sharing("fp-source", "pair-s", 7, |offers| {
        offers.bring = Offer::Absent;
    }));
    assert_eq!(eligibility_of(bring_new(false), &world), Eligibility::Ready);
    // The destination withdrawing the copy's offer ends it.
    let mut world = self::world();
    world.set(sharing("fp-dest", "pair-d", 5, |offers| {
        offers.bring = Offer::Absent;
    }));
    assert_eq!(
        eligibility_of(bring_new(false), &world),
        Eligibility::Ended(Ended::OfferWithdrawn)
    );
    // A lost away refresh stays eligible while its source has no link and
    // the destination still reports the pair.
    let mut world = self::world();
    world.set(unlinked("fp-source", "pair-s", 7));
    world.listings.remove(SOURCE);
    assert_eq!(eligibility_of(bring_new(true), &world), Eligibility::Ready);
    world
        .saved
        .insert((DEST.into(), PROJECT.into()), Vec::new());
    assert_eq!(
        eligibility_of(bring_new(true), &world),
        Eligibility::Waiting
    );
    world.saved.clear();
    assert_eq!(
        eligibility_of(bring_new(true), &world),
        Eligibility::Waiting
    );
    // A lost first copy whose source disconnects, with no saved row:
    // disabled until the source is back listing the path.
    assert_eq!(
        eligibility_of(bring_new(false), &world),
        Eligibility::Waiting
    );
    world.set(paired("fp-source", "pair-s", Some(link(8))));
    assert_eq!(
        eligibility_of(bring_new(false), &world),
        Eligibility::Waiting
    );
    world.listings.insert(SOURCE.into(), source_listing());
    assert_eq!(eligibility_of(bring_new(false), &world), Eligibility::Ready);
    // A lost backup reviewed for a paired destination: the source's own
    // offer alone doesn't enable it.
    let mut world = self::world();
    assert_eq!(eligibility_of(run_new(), &world), Eligibility::Ready);
    world.set(unlinked("fp-dest", "pair-d", 5));
    assert_eq!(eligibility_of(run_new(), &world), Eligibility::Waiting);
    for offer in [Offer::Unknown, Offer::Absent] {
        world.set(sharing("fp-dest", "pair-d", 5, |offers| {
            offers.roster = offer
        }));
        assert_eq!(eligibility_of(run_new(), &world), Eligibility::Waiting);
    }
    world.set(paired("fp-dest", "pair-d2", Some(link(5))));
    assert_eq!(
        eligibility_of(run_new(), &world),
        Eligibility::Ended(Ended::Repaired)
    );
    // A write sent while a pairing id was unknown is never tried again:
    // only its exit is offered.
    let world = self::world();
    let mut unknown = bring_new(false);
    unknown.endpoints[0].pairing_id = None;
    assert_eq!(
        eligibility_of(unknown.clone(), &world),
        Eligibility::ExitOnly
    );
    let mut records = Records::default();
    let first = lost(&mut records, unknown.clone());
    assert_eq!(records.try_again(first, A, &world, &Marks::default()), None);
    assert!(records.exit(first));
    assert!(!records.holds(&unknown.target()));
}

#[test]
fn a_lost_refresh_needs_the_same_unambiguous_pair_as_a_new_refresh() {
    let mut world = world();
    let marks = Marks::default();
    world.set(unlinked("fp-source", "pair-s", 7));
    world.listings.remove(SOURCE);
    let mut records = Records::default();
    let write = bring_new(true);
    let target = write.target();
    let first = lost(&mut records, write);
    let key = records.get(&target).unwrap().key().to_owned();
    let pair = saved_pair(Some(SOURCE), SOURCE_PATH, TARGET);
    let mut another = pair.clone();
    another.from.computer = "00000000000000000000000000000009".into();
    let slot = (DEST.to_owned(), PROJECT.to_owned());
    for conflicting in [
        vec![pair.clone(), another.clone()],
        vec![another, pair.clone()],
    ] {
        world.saved.insert(slot.clone(), conflicting);
        assert_eq!(
            records.try_again(first, B, &world, &marks),
            None,
            "a conflicting saved pair must not start a retry"
        );
        assert_eq!(records.get(&target).unwrap().state(), State::Lost);
    }
    world.saved.insert(slot, vec![pair.clone(), pair]);
    let next = records.try_again(first, B, &world, &marks).unwrap();
    assert!(!records.may_send(next));
    assert_eq!(
        records.roster_answered(next, matching_roster()),
        Some(RosterStep::Send)
    );
    assert_eq!(records.get(&target).unwrap().key(), key);
}

#[test]
fn a_destination_with_two_backup_names_is_not_a_unique_match() {
    let rows = roster(vec![
        row(DEST_ID, json!(DEST), true),
        row(SOURCE_ID, json!(SOURCE), false),
        row("00000000000000000000000000000009", json!(DEST), false),
    ]);
    assert_eq!(check(rows), RosterCheck::ReadFailed);
}

#[test]
fn a_backup_id_cannot_identify_two_different_computers_on_retry() {
    let mut records = Records::default();
    let first = lost(&mut records, bring_new(false));
    let next = records
        .try_again(first, B, &world(), &Marks::default())
        .unwrap();
    let ambiguous = roster(vec![
        row(DEST_ID, json!(DEST), true),
        row(SOURCE_ID, json!(SOURCE), false),
        row(SOURCE_ID, json!(LAPTOP), false),
    ]);
    assert_ne!(
        records.roster_answered(next, ambiguous),
        Some(RosterStep::Send)
    );
    assert!(!records.may_send(next));
}

#[test]
fn a_lost_write_waits_out_a_reconnect_and_no_new_key_goes_meanwhile() {
    let marks = Marks::default();
    for (new, fingerprint, pairing, binding) in [
        (bring_new(false), "fp-dest", "pair-d", 5),
        (run_new(), "fp-source", "pair-s", 7),
    ] {
        let target = new.target();
        let mut world = world();
        let mut records = Records::default();
        let first = lost(&mut records, new.clone());
        let key = records.get(&target).unwrap().key().to_owned();
        let steps = [
            // A poll with no link.
            unlinked(fingerprint, pairing, binding),
            // A new link with no catalog yet.
            Paired {
                link: Some(Link {
                    binding: 9,
                    catalog: None,
                }),
                last_binding: Some(9),
                ..paired(fingerprint, pairing, Some(link(binding)))
            },
            // Offers and folders back, the status read over the new link
            // pending or failed: the old id is unknown now.
            Paired {
                last_binding: Some(9),
                status_binding: Some(binding),
                ..paired(fingerprint, pairing, Some(link(9)))
            },
        ];
        for step in steps {
            world.set(step);
            assert!(records.observe(&world, &mut marks.clone()).is_empty());
            assert_eq!(
                records.eligibility(&target, &world, &marks),
                Some(Eligibility::Waiting)
            );
            assert_eq!(records.try_again(first, A, &world, &marks), None);
            assert_eq!(records.press(new.clone(), A), None);
        }
        // The status read over the new link answers with the same pairing:
        // a plain reconnect. Try again goes, with the same key.
        world.set(paired(fingerprint, pairing, Some(link(9))));
        assert!(records.try_again(first, A, &world, &marks).is_some());
        assert_eq!(records.get(&target).unwrap().key(), key);
    }
}

#[test]
fn a_pairing_made_again_releases_a_lost_write() {
    // The destination paired again alone, the source and every parameter
    // unchanged: released, with nothing sent again.
    for new in [bring_new(false), run_new()] {
        let target = new.target();
        let mut world = world();
        let mut records = Records::default();
        let first = lost(&mut records, new);
        world.set(paired("fp-dest", "pair-d2", Some(link(5))));
        let mut marks = Marks::default();
        assert_eq!(records.observe(&world, &mut marks), vec![target.clone()]);
        assert!(!records.holds(&target));
        assert_eq!(records.try_again(first, A, &world, &marks), None);
    }
    // A pairing gone from the inventory.
    let mut world = world();
    let mut records = Records::default();
    let target = bring_new(false).target();
    lost(&mut records, bring_new(false));
    world.paired.remove("fp-source");
    assert_eq!(records.observe(&world, &mut Marks::default()), vec![target]);
}

#[test]
fn a_lost_backup_whose_source_changed_its_folders_while_away_is_released() {
    let mut world = world();
    let mut records = Records::default();
    let target = run_new().target();
    lost(&mut records, run_new());
    world.set(unlinked("fp-source", "pair-s", 7));
    world.listings.remove(SOURCE);
    let mut marks = Marks::default();
    assert!(records.observe(&world, &mut marks).is_empty());
    world.set(paired("fp-source", "pair-s", Some(link(8))));
    world.listings.insert(
        SOURCE.into(),
        listing(&[(PROJECT, &[SOURCE_PATH, "/example/sibling"])]),
    );
    assert_eq!(records.observe(&world, &mut marks), vec![target]);
}

#[test]
fn a_lost_copy_whose_source_path_was_withdrawn_is_released_unseen() {
    let world = world();
    let mut records = Records::default();
    let target = bring_new(false).target();
    lost(&mut records, bring_new(false));
    let mut marks = Marks::default();
    assert!(records.lost(&target, &marks).is_some());
    marks.listing_withdrawn(SOURCE);
    assert!(records.lost(&target, &marks).is_none());
    assert_eq!(records.observe(&world, &mut marks), vec![target.clone()]);
    // The source's listing stays shared but drops the path: it is marked,
    // and the record released.
    let mut world = self::world();
    world
        .listings
        .insert(SOURCE.into(), listing(&[(PROJECT, &["/example/sibling"])]));
    let mut records = Records::default();
    lost(&mut records, bring_new(true));
    let mut marks = Marks::default();
    assert_eq!(records.observe(&world, &mut marks), vec![target]);
    assert!(marks.covers(SOURCE, PROJECT, SOURCE_PATH));
}

#[test]
fn an_account_change_releases_lost_writes_and_retires_those_out() {
    let mut records = Records::default();
    lost(&mut records, run_new());
    let out = records.press(bring_new(false), A).unwrap();
    assert_eq!(records.account_changed(), vec![run_new().target()]);
    assert!(records.of(out).unwrap().retired());
    let settled = records.answered(out, timed_out()).unwrap();
    assert_eq!(settled.end, End::Lost { held: false });
    assert!(records.iter().next().is_none());
}

#[test]
fn any_review_reaching_a_lost_writes_target_shows_that_record() {
    let mut records = Records::default();
    lost(&mut records, bring_new(false));
    lost(&mut records, run_new());
    let marks = Marks::default();
    // Window B opens the same destination folder from another source, with
    // no saved pair and its own point: it sees the record's own source,
    // path and point.
    let on_laptop = listing(&[(PROJECT, &["/home/example/phrasebook"])]);
    let on_dest = dest_listing();
    let none: Vec<SavedPair> = Vec::new();
    let computers = vec![
        computer(
            LAPTOP,
            Seen::Paired(paired("fp-laptop", "pair-l", Some(link(3)))),
            Some(&on_laptop),
            None,
        ),
        computer(
            DEST,
            Seen::Paired(paired("fp-dest", "pair-d", Some(link(5)))),
            Some(&on_dest),
            Some(none.as_slice()),
        ),
    ];
    let choice = choice_of(&picker(PROJECT, &computers, &marks), LAPTOP, DEST);
    let (review, _) = Review::open(2, choice, &computers);
    let record = records.lost(&review.bring_target(), &marks).unwrap();
    assert_eq!(record.source(), SOURCE);
    assert_eq!(*record.write(), bring_new(false).write);
    // Window B opens a backup from another folder of the same source: it
    // sees the record's backup of every folder, with no point.
    let both = listing(&[(PROJECT, &[SOURCE_PATH, "/example/sibling"])]);
    let computers = vec![
        computer(
            SOURCE,
            Seen::Paired(paired("fp-source", "pair-s", Some(link(7)))),
            Some(&both),
            None,
        ),
        computer(DEST, Seen::Here, Some(&on_dest), None),
    ];
    let sibling = picker(PROJECT, &computers, &marks)
        .choices
        .into_iter()
        .find(|choice| choice.source.path == "/example/sibling")
        .unwrap();
    let (review, _) = Review::open(3, sibling, &computers);
    let record = records.lost(&review.run_target(), &marks).unwrap();
    assert_eq!(*record.write(), run_new().write);
}

#[test]
fn a_refusal_leaves_only_a_review_holding_the_writes_own_state_valid() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let marks = Marks::default();
    let mut review = open_review(&computers);
    let (read, _) = press_preview(&mut review, true);
    review.previewed(read, response("preview"));
    let mut records = Records::default();
    let attempt = records
        .press(review.bring_write(&computers, &marks).unwrap(), A)
        .unwrap();
    let settled = records.answered(attempt, error("bring-busy")).unwrap();
    assert!(review.still_holds(&settled.write, &computers));
    // A review without that preview must preview first.
    let fresh = open_review(&computers);
    assert!(!fresh.still_holds(&settled.write, &computers));
    // A backup's refusal, with the source's folders since changed.
    let run = review.run_write(&computers).unwrap().write;
    assert!(review.still_holds(&run, &computers));
    let both = listing(&[(PROJECT, &[SOURCE_PATH, "/example/sibling"])]);
    let changed = pair_of(&both, &on_dest, None);
    assert!(!review.still_holds(&run, &changed));
}

#[test]
fn each_press_authorizes_only_the_operation_it_was_drawn_for() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let marks = Marks::default();
    let previewed = |id: u64| {
        let choice = choice_of(&picker(PROJECT, &computers, &marks), SOURCE, DEST);
        let (mut review, read) = Review::open(id, choice, &computers);
        review.selection_answered(read, matching_roster());
        let (read, _) = press_preview(&mut review, true);
        review.previewed(read, response("preview"));
        review
    };
    let review = previewed(1);
    let bring = review.bring_operation(&computers, &marks).unwrap();
    assert_eq!(bring.kind, Op::ProjectFilesBring.name());
    assert_eq!(
        review.bring_operation(&computers, &marks),
        Some(bring.clone())
    );
    // Another review of the same names and paths.
    assert_ne!(
        previewed(2).bring_operation(&computers, &marks),
        Some(bring.clone())
    );
    // The destination's catalog replaced, or its pairing id unknown again.
    let mut changed = computers.clone();
    changed[1].seen = Seen::Paired(sharing("fp-dest", "pair-d", 5, |_| {}));
    if let Seen::Paired(paired) = &mut changed[1].seen {
        paired
            .link
            .as_mut()
            .unwrap()
            .catalog
            .as_mut()
            .unwrap()
            .receipt = 51;
    }
    assert_ne!(
        review.bring_operation(&changed, &marks),
        Some(bring.clone())
    );
    let mut unknown = computers.clone();
    unknown[1].seen = Seen::Paired(Paired {
        status_binding: None,
        ..paired("fp-dest", "pair-d", Some(link(5)))
    });
    assert_ne!(review.bring_operation(&unknown, &marks), Some(bring));
    // The backup press, against a sibling folder added and the source's link
    // replaced.
    let run = review.run_operation(&computers).unwrap();
    assert_eq!(run.kind, Op::BackupProjectRun.name());
    let both = listing(&[(PROJECT, &[SOURCE_PATH, "/example/sibling"])]);
    let sibling = pair_of(&both, &on_dest, None);
    assert_ne!(review.run_operation(&sibling), Some(run.clone()));
    let mut relinked = computers.clone();
    relinked[0].seen = Seen::Paired(paired("fp-source", "pair-s", Some(link(8))));
    assert_ne!(review.run_operation(&relinked), Some(run));
}

#[test]
fn a_terminal_event_during_try_agains_roster_step_releases_at_once() {
    let mut world = world();
    let marks = Marks::default();
    let mut records = Records::default();
    let target = bring_new(false).target();
    let first = lost(&mut records, bring_new(false));
    let again = records.try_again(first, A, &world, &marks).unwrap();
    world.set(paired("fp-dest", "pair-d2", Some(link(5))));
    assert_eq!(records.observe(&world, &mut Marks::default()), vec![target]);
    assert_eq!(records.roster_answered(again, matching_roster()), None);
}

/// Hand-built from the recorded `computers` rows: the source's backup id
/// given by a second machine's row too.
fn ambiguous_roster() -> Result<Vec<u8>, CallError> {
    roster(vec![
        row(DEST_ID, json!(DEST), true),
        row(SOURCE_ID, json!(SOURCE), false),
        row(SOURCE_ID, json!(LAPTOP), false),
    ])
}

#[test]
fn a_backup_id_on_two_rows_makes_a_roster_a_failed_read_both_ways() {
    const OTHER_ID: &str = "00000000000000000000000000000009";
    // Hand-built from the recorded `computers` rows.
    let cases = [
        ambiguous_roster(),
        // The source's id on a row without a machine too.
        roster(vec![
            row(DEST_ID, json!(DEST), true),
            row(SOURCE_ID, json!(SOURCE), false),
            row(SOURCE_ID, Value::Null, false),
        ]),
        // The destination's id on another machine's row.
        roster(vec![
            row(DEST_ID, json!(DEST), true),
            row(SOURCE_ID, json!(SOURCE), false),
            row(DEST_ID, json!(LAPTOP), false),
        ]),
        // The source and the destination giving one id.
        roster(vec![
            row(DEST_ID, json!(DEST), true),
            row(DEST_ID, json!(SOURCE), false),
        ]),
    ];
    for read in cases {
        let answer = check(read);
        assert_eq!(answer, RosterCheck::ReadFailed);
        assert!(answer.retry_read());
    }
    // A third computer's id given twice says nothing of these two.
    let unrelated = roster(vec![
        row(DEST_ID, json!(DEST), true),
        row(SOURCE_ID, json!(SOURCE), false),
        row(OTHER_ID, json!(LAPTOP), false),
        row(OTHER_ID, Value::Null, false),
    ]);
    assert_eq!(
        check(unrelated),
        RosterCheck::Matched {
            source: SOURCE_ID.into()
        }
    );
}

#[test]
fn a_review_takes_a_backup_id_on_two_rows_as_a_failed_read() {
    let on_source = source_listing();
    let on_dest = dest_listing();
    let computers = pair_of(&on_source, &on_dest, None);
    let choice = choice_of(
        &picker(PROJECT, &computers, &Marks::default()),
        SOURCE,
        DEST,
    );
    // The selection roster: the backup press stays disabled, and only the
    // read is offered again.
    let (mut review, read) = Review::open(1, choice, &computers);
    assert!(review.selection_answered(read, ambiguous_roster()));
    assert_eq!(review.selection(), Some(&RosterCheck::ReadFailed));
    assert!(!review.backup_ready());
    assert!(review.run_write(&computers).is_none());
    assert!(review.run_operation(&computers).is_none());
    let read = review.read_selection_again().unwrap();
    assert!(review.selection_answered(read, matching_roster()));
    assert!(review.backup_ready());
    // A pinned preview's roster: nothing is previewed, and the pin stays for
    // the retry.
    assert!(review.ran(&recorded_run()));
    let read = review.press_preview(false).unwrap();
    assert_eq!(
        review.preview_roster_answered(read, ambiguous_roster()),
        None
    );
    assert_eq!(review.stop(), Some(&Stop::Roster(RosterCheck::ReadFailed)));
    assert_eq!(review.pin(), Some(1));
    assert!(review.preview().is_none());
    let (_, request) = press_preview(&mut review, false);
    assert_eq!(request, pair().preview(Some(1)));
}

#[test]
fn a_try_again_whose_roster_gives_a_backup_id_twice_stays_lost_with_its_key() {
    let marks = Marks::default();
    for new in [bring_new(false), bring_new(true), run_new()] {
        let world = world();
        let mut records = Records::default();
        let target = new.target();
        let first = lost(&mut records, new);
        let key = records.get(&target).unwrap().key().to_owned();
        let next = records.try_again(first, B, &world, &marks).unwrap();
        assert_eq!(
            records.roster_answered(next, ambiguous_roster()),
            Some(RosterStep::Lost)
        );
        assert!(!records.may_send(next));
        let record = records.get(&target).unwrap();
        assert_eq!((record.state(), record.key()), (State::Lost, key.as_str()));
        assert_eq!(
            records.eligibility(&target, &world, &marks),
            Some(Eligibility::Ready)
        );
    }
}

/// The source away and the destination paired, reporting `saved`.
fn refresh_from<'a>(on_dest: &'a Listing, saved: &'a [SavedPair]) -> Vec<Computer<'a>> {
    vec![
        computer(
            SOURCE,
            Seen::Paired(unlinked("fp-source", "pair-s", 7)),
            None,
            None,
        ),
        computer(
            DEST,
            Seen::Paired(paired("fp-dest", "pair-d", Some(link(5)))),
            Some(on_dest),
            Some(saved),
        ),
    ]
}

#[test]
fn a_refresh_review_never_keeps_a_pair_the_destination_no_longer_reports() {
    let on_dest = dest_listing();
    let marks = Marks::default();
    let pair = saved_pair(Some(SOURCE), SOURCE_PATH, TARGET);
    let mut another = pair.clone();
    another.from.computer = "00000000000000000000000000000009".into();
    let mut later = pair.clone();
    later.generation = Some(3);
    let first = vec![pair.clone()];
    let computers = refresh_from(&on_dest, &first);
    let choice = choice_of(&picker(PROJECT, &computers, &marks), SOURCE, DEST);
    let (mut review, read) = Review::open(1, choice.clone(), &computers);
    review.selection_answered(read, matching_roster());
    let (read, _) = press_preview(&mut review, false);
    assert!(review.previewed(read, response("preview")));
    assert!(review.bring_write(&computers, &marks).is_some());
    // After a copy through it, the destination reports the same pair at a
    // later point: the review keeps it as now reported.
    let after = vec![later.clone()];
    let reread = refresh_from(&on_dest, &after);
    assert!(review.observe(&reread, &marks));
    assert_eq!(review.choice().kind, Kind::Refresh(Box::new(later)));
    assert!(review.bring_write(&reread, &marks).is_some());
    // Differing rows for the pair: no copy goes from the pair held before,
    // and once seen the review ends.
    let conflicting = vec![pair.clone(), another.clone()];
    let now = refresh_from(&on_dest, &conflicting);
    assert!(review.bring_write(&now, &marks).is_none());
    assert!(review.observe(&now, &marks));
    assert_eq!(review.stop(), Some(&Stop::Invalid(Invalid::PairChanged)));
    // Another backup id alone, or no pair at all, ends a review too.
    for saved in [vec![another], Vec::new()] {
        let (mut review, _) = Review::open(2, choice.clone(), &computers);
        assert!(review.observe(&refresh_from(&on_dest, &saved), &marks));
        assert_eq!(review.stop(), Some(&Stop::Invalid(Invalid::PairChanged)));
    }
    // Copies of one row are one pair.
    let twice = vec![pair.clone(), pair];
    let (mut review, _) = Review::open(3, choice, &computers);
    assert!(!review.observe(&refresh_from(&on_dest, &twice), &marks));
    assert_eq!(review.stop(), None);
}
