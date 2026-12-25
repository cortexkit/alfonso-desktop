//! Temporary previews read, opened and answered against Cingulate's
//! `transient-preview-v1` samples (`fixtures/transient-preview-v1`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::super::{
    AnswerRequest, AnswerRequests, Answered, Card, Item, UNSUPPORTED_INPUT, answered, card, item,
    page,
};
use super::*;
use crate::wire::request;

mod once;

const SET: &str = "transient-preview-v1";
/// The SHA-256 of the set's `SHA256SUMS`, as `PROVENANCE.md` gives it.
const MANIFEST: &str = "fb26be03292820dd1f8b4aa1cc54e8c59d1742d9cc8d8e58893f9c132ec9ec69";

/// Every sample the operator side of the app reads.
const FILES: [&str; 10] = [
    "phone.json",
    "paired-desktop.json",
    "local-desktop.json",
    "approve-refusals.json",
    "two-devices.json",
    "old-reader.json",
    "settled-reads.json",
    "restart.json",
    "cut-notice.json",
    "mail-sized.json",
];

/// The routes of a device that reads and answers cards, as opposed to the
/// module that files them.
const DEVICES: [&str; 4] = ["phone", "second_phone", "paired_desktop", "local_desktop"];

fn folder() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(SET)
}

fn raw(name: &str) -> Vec<u8> {
    std::fs::read(folder().join(name)).unwrap()
}

/// A sample's bytes, once the manifest is the pinned one and the sample is
/// the one it lists.
fn published(name: &str) -> Vec<u8> {
    let manifest = String::from_utf8(raw("SHA256SUMS")).unwrap();
    assert_eq!(hex::encode(Sha256::digest(&manifest)), MANIFEST);
    let digest = manifest
        .lines()
        .find_map(|line| {
            let (digest, listed) = line.split_once("  ")?;
            (listed == name).then_some(digest)
        })
        .unwrap_or_else(|| panic!("{name} is not in the manifest"));
    let bytes = raw(name);
    assert_eq!(hex::encode(Sha256::digest(&bytes)), digest, "{name}");
    bytes
}

fn sample(name: &str) -> Value {
    serde_json::from_slice(&published(name)).unwrap()
}

/// The named steps of a sample that are exchanges, leaving out its notes
/// (sizes, the notices a restart sends).
fn steps(file: &Value) -> impl Iterator<Item = (&String, &Value)> {
    file.as_object()
        .unwrap()
        .iter()
        .filter(|(_, step)| step.get("route").is_some())
}

fn on_device(step: &Value) -> bool {
    DEVICES.contains(&step["route"].as_str().unwrap())
}

fn declares_feature(step: &Value) -> bool {
    step["params"]["clientFeatures"]
        .as_array()
        .is_some_and(|features| features.contains(&json!(FEATURE)))
}

fn body(reply: &Value) -> Vec<u8> {
    serde_json::to_vec(reply).unwrap()
}

/// The card as `phone.json`'s `consent.get` serves it, pending with its
/// marker.
fn phone_card() -> Card {
    card(&sample("phone.json")["get"]["reply"]).unwrap()
}

/// `phone.json`'s open of that card, as it comes back, before a hold has
/// checked it.
fn phone_open() -> Reply {
    let file = sample("phone.json");
    opened("el_1", &body(&file["preview_open"]["reply"])).unwrap()
}

/// A hold that opened `card` and kept `reply`, the open's reply body.
fn holding(card: &Card, reply: &[u8]) -> Hold {
    let mut hold = Hold::default();
    let ticket = hold.ask(card).unwrap();
    assert!(hold.receive(&ticket, Some(card), opened(&card.id, reply).unwrap()));
    hold
}

/// A hold that opened the phone card and kept its text.
fn phone_hold() -> Hold {
    let file = sample("phone.json");
    holding(&phone_card(), &body(&file["preview_open"]["reply"]))
}

/// The steps the samples record as refused, with the refusal each reads as.
fn refusals() -> BTreeMap<(String, String), Refusal> {
    use Refusal::*;
    [
        (
            ("approve-refusals.json", "without_challenge"),
            PreviewRequired,
        ),
        (
            ("approve-refusals.json", "another_cards_challenge"),
            CardChanged,
        ),
        (
            ("approve-refusals.json", "another_devices_challenge"),
            CardChanged,
        ),
        (
            ("approve-refusals.json", "decline_with_challenge"),
            InvalidAnswer,
        ),
        (
            (
                "approve-refusals.json",
                "replaced_cards_challenge_on_new_card",
            ),
            CardChanged,
        ),
        (("approve-refusals.json", "approve_after_expiry"), Conflict),
        (("approve-refusals.json", "open_after_expiry"), NotPending),
        (("restart.json", "approve_after_restart"), Conflict),
        (("restart.json", "preview_open_after_restart"), NotPending),
        (
            ("two-devices.json", "phone_replaced_challenge"),
            CardChanged,
        ),
        (
            ("two-devices.json", "second_phone_with_phones_challenge"),
            CardChanged,
        ),
        (("old-reader.json", "get"), NotFound),
        (("old-reader.json", "answer"), FeatureRequired),
        (("old-reader.json", "preview_open"), FeatureRequired),
        (
            ("settled-reads.json", "preview_open_after_settlement"),
            NotPending,
        ),
        (("settled-reads.json", "different_choice"), Conflict),
    ]
    .into_iter()
    .map(|((file, step), refusal)| ((file.to_owned(), step.to_owned()), refusal))
    .collect()
}

/// The set is its producer's bytes: `SHA256SUMS` lists every file but
/// itself and this app's provenance note, and each matches.
#[test]
fn the_pinned_samples_are_the_tags_bytes() {
    let manifest = String::from_utf8(raw("SHA256SUMS")).unwrap();
    assert_eq!(hex::encode(Sha256::digest(&manifest)), MANIFEST);
    let listed: BTreeSet<_> = manifest
        .lines()
        .map(|line| line.split_once("  ").unwrap().1.to_owned())
        .collect();
    for name in &listed {
        published(name);
    }
    let held: BTreeSet<_> = std::fs::read_dir(folder())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !matches!(name.as_str(), "SHA256SUMS" | "PROVENANCE.md"))
        .collect();
    assert_eq!(held, listed);
    assert_eq!(listed.len(), 13);
}

/// Every exchange a device makes in the samples reads: lists, reads and
/// watch items carry the marker on a pending card and nothing once it has
/// settled, opens give a label, a text of the marker's size and a
/// challenge, answers are taken, and every refusal is a typed one.
#[test]
fn every_device_step_of_every_sample_reads() {
    let mut expected = refusals();
    let mut opens = 0;
    for name in FILES {
        let file = sample(name);
        let mut markers = BTreeMap::new();
        for (step_name, step) in steps(&file).filter(|(_, step)| on_device(step)) {
            let at = format!("{name} {step_name}");
            let reply = &step["reply"];
            if let Some(error) = reply.get("error") {
                let refusal = Refusal::of_code(error["code"].as_str().unwrap());
                assert_eq!(
                    refusal,
                    expected.remove(&(name.to_owned(), step_name.clone())),
                    "{at}"
                );
                continue;
            }
            let cards: Vec<Card> = match step["method"].as_str() {
                Some("consent.list_pending") => {
                    let (cards, next, unreadable) = page(&body(reply)).unwrap();
                    assert!(unreadable.is_empty() && next.is_none(), "{at}");
                    if !declares_feature(step) {
                        // A reader without the feature never sees the card.
                        assert!(cards.iter().all(|card| card.id != "el_1"), "{at}");
                    }
                    cards
                }
                Some("consent.get") => vec![card(reply).unwrap()],
                Some("consent.preview_open") => {
                    let id = step["params"]["elicitationId"].as_str().unwrap();
                    let opened = opened(id, &body(reply)).unwrap();
                    assert_eq!(opened.label, "Draft", "{at}");
                    assert_eq!(opened.text, reply["result"]["text"], "{at}");
                    if let Some(bytes) = markers.get(id) {
                        assert_eq!(opened.bytes(), *bytes, "{at}");
                    }
                    opens += 1;
                    continue;
                }
                Some("consent.answer") => match Refusal::of_answer(&body(reply)) {
                    Some((refusal, card)) => {
                        assert_eq!(
                            Some(refusal),
                            expected.remove(&(name.to_owned(), step_name.clone())),
                            "{at}"
                        );
                        // A refused approve leaves the card waiting with its
                        // marker; a conflict returns it settled, without one.
                        let card = card.unwrap();
                        assert_eq!(
                            card.transient_preview.is_some(),
                            refusal != Refusal::Conflict,
                            "{at}"
                        );
                        vec![card]
                    }
                    None => {
                        let (outcome, card) = answered(&body(reply)).unwrap();
                        assert_eq!(outcome, Answered::Taken, "{at}");
                        vec![card.unwrap()]
                    }
                },
                None => step["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|bytes| match item(&body(bytes)).unwrap() {
                        Item::Reread => None,
                        Item::Changed { card, .. } => Some(*card),
                        other => panic!("{at}: {other:?}"),
                    })
                    .collect(),
                Some(other) => panic!("{at}: {other}"),
            };
            for card in cards {
                match card.state.as_str() {
                    "pending" => {
                        let marker = card.transient_preview.clone();
                        let Some(Ok(marker)) = marker else {
                            // Only the later card, filed without a preview.
                            assert_eq!((name, card.id.as_str()), ("old-reader.json", "el_2"));
                            continue;
                        };
                        assert_eq!(marker.label, "Draft", "{at}");
                        markers.insert(card.id.clone(), marker.bytes);
                    }
                    _ => assert_eq!(card.transient_preview, None, "{at}"),
                }
            }
        }
    }
    assert!(expected.is_empty(), "never met: {expected:?}");
    assert_eq!(opens, 14);
}

/// Each approve a device sends with a challenge its own recorded open of the
/// same card returned is the very request this app builds from that open,
/// byte for byte; each decline is the one it builds with none. An approve
/// with another card's challenge is one it never builds.
#[test]
fn answers_are_the_samples_requests() {
    let (mut rebuilt, mut refused) = (0, 0);
    for name in FILES {
        let file = sample(name);
        // The latest pending card the file shows for each id, and each
        // open's reply by the challenge it gave.
        let mut cards = BTreeMap::new();
        let mut opens = BTreeMap::new();
        for (_, step) in steps(&file).filter(|(_, step)| on_device(step)) {
            let reply = &step["reply"];
            match step["method"].as_str() {
                Some("consent.get") if reply.get("result").is_some() => {
                    let read = card(reply).unwrap();
                    if read.state == "pending" {
                        cards.insert(read.id.clone(), read);
                    }
                }
                Some("consent.answer") => {
                    if let Some((_, Some(read))) = Refusal::of_answer(&body(reply))
                        && read.state == "pending"
                    {
                        cards.insert(read.id.clone(), read);
                    }
                }
                Some("consent.preview_open") if reply.get("result").is_some() => {
                    let id = step["params"]["elicitationId"].as_str().unwrap();
                    opens.insert(
                        reply["result"]["challenge"].as_str().unwrap().to_owned(),
                        (id.to_owned(), body(reply)),
                    );
                }
                _ => {}
            }
        }
        for (step_name, step) in steps(&file).filter(|(_, step)| on_device(step)) {
            if step["method"] != "consent.answer" || !declares_feature(step) {
                continue;
            }
            let params = &step["params"];
            let id = params["elicitationId"].as_str().unwrap();
            let choice = params["choiceId"].as_str().unwrap();
            let Some(card) = cards.get(id) else {
                continue;
            };
            let grant = card
                .options
                .iter()
                .any(|option| option.id == choice && option.effect == "grant");
            let open = params["previewChallenge"]
                .as_str()
                .and_then(|challenge| opens.get(challenge));
            // The open is held for the card it was asked about, which may be
            // another card with the same text.
            let asked = open.map(|(opened_id, reply)| {
                let mut asked = card.clone();
                asked.id = opened_id.clone();
                let hold = holding(&asked, reply);
                (asked, hold)
            });
            let opened = asked.as_ref().map(|(asked, hold)| hold.get(asked).unwrap());
            let built = AnswerRequest::previewed(card, choice, opened);
            match (grant, open) {
                // An approve with an open of this very card, or a decline
                // without a challenge.
                (true, Some((opened_id, _))) if opened_id == id => {}
                (false, None) => {}
                (true, Some(_)) => {
                    assert!(built.is_err(), "{name} {step_name}");
                    refused += 1;
                    continue;
                }
                // A decline with a challenge, or an approve without one,
                // is refused below, not built.
                _ => continue,
            }
            assert_eq!(
                String::from_utf8(built.unwrap().body().to_vec()).unwrap(),
                String::from_utf8(request(Op::ConsentAnswer, params).2).unwrap(),
                "{name} {step_name}"
            );
            rebuilt += 1;
        }
    }
    assert_eq!((rebuilt, refused), (11, 1));
}

/// An Allow of a card with a temporary preview can't be built before its
/// text is open: not without an open, not with another card's open, and
/// not with an open of an older text. With the open it carries the open's
/// challenge, and a decline carries none, open or not.
#[test]
fn an_approve_without_the_challenge_is_refused_by_the_builder() {
    let card = phone_card();
    assert_eq!(
        AnswerRequest::new(&card, "create_once", Vec::new()).err(),
        Some(UNSUPPORTED_INPUT.to_owned()),
        "an Allow built without the challenge"
    );
    assert!(AnswerRequest::previewed(&card, "create_once", None).is_err());
    let file = sample("approve-refusals.json");
    let mut other = card.clone();
    other.id = "el_2".into();
    let other_hold = holding(&other, &body(&file["open_b"]["reply"]));
    let other_open = other_hold.get(&other).unwrap();
    assert!(AnswerRequest::previewed(&card, "create_once", Some(other_open)).is_err());
    let mut longer = card.clone();
    longer.transient_preview = Some(Ok(Marker {
        label: "Draft".into(),
        bytes: 120,
        complete: false,
        once: None,
    }));
    let hold = phone_hold();
    let open = hold.get(&card).unwrap();
    assert!(AnswerRequest::previewed(&longer, "create_once", Some(open)).is_err());

    let approve = AnswerRequest::previewed(&card, "create_once", Some(open)).unwrap();
    let sent: Value = serde_json::from_slice(approve.body()).unwrap();
    assert_eq!(sent["params"], sample("phone.json")["approve"]["params"]);
    for opened in [None, Some(open)] {
        let decline = AnswerRequest::previewed(&card, "deny", opened).unwrap();
        let sent: Value = serde_json::from_slice(decline.body()).unwrap();
        assert_eq!(
            sent["params"],
            json!({"choiceId": "deny", "clientFeatures": [FEATURE], "elicitationId": "el_1"})
        );
    }
}

/// A danger choice on such a card also declares the danger group's
/// feature, which Approvals requires for it.
#[test]
fn a_danger_choice_declares_both_features() {
    let mut card = phone_card();
    card.options[0].danger = true;
    let file = sample("phone.json");
    let hold = holding(&card, &body(&file["preview_open"]["reply"]));
    let approve = AnswerRequest::previewed(&card, "create_once", hold.get(&card)).unwrap();
    let sent: Value = serde_json::from_slice(approve.body()).unwrap();
    assert_eq!(
        sent["params"]["clientFeatures"],
        json!(["option-group", FEATURE])
    );
}

/// A marker that can't be read leaves the card to be declined.
#[test]
fn an_unreadable_marker_blocks_the_allow() {
    let mut served = sample("phone.json")["get"]["reply"]["result"].clone();
    served["transientPreview"] = json!({"label": "Draft"});
    let card = card(&served).unwrap();
    assert!(matches!(card.transient_preview, Some(Err(_))));
    assert!(!card.can_grant());
    let hold = phone_hold();
    let open = hold.get(&phone_card()).unwrap();
    assert!(AnswerRequest::previewed(&card, "create_once", Some(open)).is_err());
    assert!(AnswerRequest::previewed(&card, "deny", None).is_ok());
}

/// A kept Allow is sent again only with the challenge it was made on: one
/// made on an earlier open is another answer, which a new one replaces.
#[test]
fn a_kept_allow_follows_the_open_it_was_made_on() {
    let card = phone_card();
    let file = sample("two-devices.json");
    let first_hold = holding(&card, &body(&file["phone_open"]["reply"]));
    let again_hold = holding(&card, &body(&file["phone_reopen"]["reply"]));
    let (first, again) = (
        first_hold.get(&card).unwrap(),
        again_hold.get(&card).unwrap(),
    );
    let mut kept = AnswerRequests::default();
    let made = |opened| {
        std::sync::Arc::new(AnswerRequest::previewed(&card, "create_once", Some(opened)).unwrap())
    };
    kept.keep(&card, made(first)).unwrap();
    assert!(kept.previewed(&card, "create_once", Some(first)).is_some());
    assert!(kept.previewed(&card, "create_once", Some(again)).is_none());
    assert!(kept.previewed(&card, "create_once", None).is_none());
    let replaced = kept.keep(&card, made(again)).unwrap();
    assert!(String::from_utf8_lossy(replaced.body()).contains(again.challenge()));
}

/// A reply that isn't a label, a text and a challenge of 64 lowercase hex
/// digits is unreadable, bare or wrapped alike.
#[test]
fn an_open_reply_is_read_bare_or_wrapped_and_whole() {
    let reply = sample("phone.json")["preview_open"]["reply"]["result"].clone();
    assert_eq!(opened("el_1", &body(&reply)).unwrap().bytes(), 119);
    let broken = |key: &str, value: Value| {
        let mut reply = reply.clone();
        reply[key] = value;
        opened("el_1", &body(&json!({ "result": reply })))
    };
    assert!(broken("label", json!("Draft")).is_ok());
    for (key, value) in [
        (
            "challenge",
            json!("E50B5893F50A11604973DED81107326DF49AC16A3F5731450B05DBCBACD784B5"),
        ),
        ("challenge", json!("e50b")),
        ("challenge", json!(7)),
        ("text", json!("")),
        ("label", Value::Null),
    ] {
        assert!(
            matches!(broken(key, value), Err(OpenFailed::Unreadable)),
            "{key}"
        );
    }
    assert!(matches!(opened("el_1", b"{"), Err(OpenFailed::Unreadable)));
}

/// The held text is one card's, from its latest open, and is dropped when
/// the card closes, the window stops being active, or the card goes,
/// settles or carries another marker. A reply to an older open, or one that
/// doesn't match the card, is never held.
#[test]
fn the_held_preview_lasts_only_while_its_card_is_open_and_unchanged() {
    let card = phone_card();
    let held = |hold: &Hold| hold.get(&card).is_some();
    let open_now = |hold: &mut Hold| {
        let ticket = hold.ask(&card).unwrap();
        assert!(hold.receive(&ticket, Some(&card), phone_open()));
    };

    let mut hold = Hold::default();
    open_now(&mut hold);
    assert!(held(&hold));
    assert_eq!(hold.get(&card).unwrap().text(), phone_open().text);
    hold.close();
    assert!(!held(&hold));

    open_now(&mut hold);
    hold.inactive();
    assert!(!held(&hold));

    // A reply after the card closed, or after a newer open, is dropped.
    let ticket = hold.ask(&card).unwrap();
    hold.close();
    assert!(!hold.receive(&ticket, Some(&card), phone_open()));
    let older = hold.ask(&card).unwrap();
    let newer = hold.ask(&card).unwrap();
    assert!(!hold.receive(&older, Some(&card), phone_open()));
    assert!(hold.receive(&newer, Some(&card), phone_open()));

    // A text of another size than the marker says is not this card's.
    let mut changed = card.clone();
    changed.transient_preview = Some(Ok(Marker {
        label: "Draft".into(),
        bytes: 141,
        complete: false,
        once: None,
    }));
    let ticket = hold.ask(&changed).unwrap();
    assert!(!hold.receive(&ticket, Some(&changed), phone_open()));
    // Nor is the reply for a card that changed while it was opened.
    let ticket = hold.ask(&card).unwrap();
    assert!(!hold.receive(&ticket, Some(&changed), phone_open()));

    for now in [None, Some(&changed)] {
        open_now(&mut hold);
        hold.follow(|_| now);
        assert!(!held(&hold));
    }
    let mut settled = card.clone();
    settled.state = "answered".into();
    settled.transient_preview = None;
    open_now(&mut hold);
    hold.follow(|_| Some(&settled));
    assert!(!held(&hold));
    open_now(&mut hold);
    hold.follow(|_| Some(&card));
    assert!(held(&hold));

    // A card without a readable marker, or no longer pending, isn't opened.
    assert!(hold.ask(&settled).is_none());
    assert!(!held(&hold));
}

/// The text and the challenge reach neither a Debug nor a log line: an
/// open's and the hold's Debug show the label and the size, and the line
/// logged for a reply that doesn't fit its card names only its size.
#[test]
fn the_text_never_reaches_debug_or_the_log() {
    for name in ["phone.json", "mail-sized.json"] {
        let file = sample(name);
        let reply = &file["preview_open"]["reply"];
        let text = reply["result"]["text"].as_str().unwrap();
        let challenge = reply["result"]["challenge"].as_str().unwrap();
        let card = card(&file["get"]["reply"]).unwrap();
        let mut seen = Vec::new();
        let lines = crate::log::capture(|| {
            let open = opened("el_1", &body(reply)).unwrap();
            seen.push(format!("{open:?}"));
            seen.push(format!("{card:?}"));
            let mut longer = card.clone();
            longer.transient_preview = Some(Ok(Marker {
                label: "Draft".into(),
                bytes: open.bytes() + 1,
                complete: false,
                once: None,
            }));
            let mut hold = Hold::default();
            let ticket = hold.ask(&longer).unwrap();
            assert!(!hold.receive(&ticket, Some(&longer), open));
            let ticket = hold.ask(&card).unwrap();
            let open = opened("el_1", &body(reply)).unwrap();
            assert!(hold.receive(&ticket, Some(&card), open));
            seen.push(format!("{hold:?}"));
            let refused = file["approve"]["reply"].clone();
            seen.push(format!("{:?}", answered(&body(&refused))));
        });
        assert!(
            lines.iter().any(|line| line.contains("didn't match")),
            "{lines:?}"
        );
        assert!(seen[0].contains("Draft") && seen[0].contains(&text.len().to_string()));
        // Checked whole, and piece by piece between the characters a Debug
        // escapes, so a piece written escaped is still found.
        let parts: Vec<&str> = text
            .split(['\n', '\t', '"', '\\'])
            .filter(|part| part.len() > 8)
            .chain([text, challenge])
            .collect();
        for written in seen.iter().chain(&lines) {
            for part in &parts {
                assert!(!written.contains(part), "{name}: {written}");
            }
        }
    }
}

/// The phone card as filed again under the same id: same marker, but a
/// later round or filing time, so its text may be another of the same size.
fn refiled(card: &Card, round: u64, created_at: i64) -> Card {
    let mut card = card.clone();
    card.round += round;
    card.created_at += created_at;
    card
}

/// Each ask is its own open, even another hold's for the same card: a
/// ticket from one hold is never another's, and a fresh one is kept.
#[test]
fn tickets_are_one_open_each_across_holds() {
    let card = phone_card();
    let (mut first, mut second) = (Hold::default(), Hold::default());
    let first_ticket = first.ask(&card).unwrap();
    let second_ticket = second.ask(&card).unwrap();
    assert_ne!(first_ticket, second_ticket);
    assert!(
        !second.receive(&first_ticket, Some(&card), phone_open()),
        "another hold's ticket was taken"
    );
    assert!(second.receive(&second_ticket, Some(&card), phone_open()));
    assert!(first.receive(&first_ticket, Some(&card), phone_open()));
    assert!(first.get(&card).is_some() && second.get(&card).is_some());
}

/// A reply uses up its ticket whether it is kept or not: after a reply that
/// didn't fit, the same ticket keeps nothing, and only a new open does.
#[test]
fn a_reply_uses_up_its_ticket() {
    let card = phone_card();
    let mut hold = Hold::default();
    let ticket = hold.ask(&card).unwrap();
    assert!(!hold.receive(&ticket, None, phone_open()));
    assert!(
        !hold.receive(&ticket, Some(&card), phone_open()),
        "a ticket was taken twice"
    );
    assert!(hold.get(&card).is_none());
    let fresh = hold.ask(&card).unwrap();
    assert!(hold.receive(&fresh, Some(&card), phone_open()));
    assert!(hold.get(&card).is_some());
}

/// A reply for another card is not the asked card's text, even when that
/// card carries the same label and size.
#[test]
fn another_card_with_the_same_marker_is_not_the_one_asked_about() {
    let card = phone_card();
    let mut other = card.clone();
    other.id = "el_2".into();
    let reply = body(&sample("phone.json")["preview_open"]["reply"]);
    let mut hold = Hold::default();
    let ticket = hold.ask(&card).unwrap();
    assert!(
        !hold.receive(&ticket, Some(&other), opened("el_2", &reply).unwrap()),
        "another card's text was kept"
    );
    assert!(hold.get(&other).is_none() && hold.get(&card).is_none());
    let fresh = hold.ask(&other).unwrap();
    assert!(hold.receive(&fresh, Some(&other), opened("el_2", &reply).unwrap()));
    assert!(hold.get(&other).is_some() && hold.get(&card).is_none());
}

/// A card filed again under the same id, with a text of the same size, is
/// another version: an open asked before is dropped, a text held from
/// before no longer fits, and a stale reply never replaces the new one.
#[test]
fn a_changed_round_or_filing_time_drops_the_text() {
    let card = phone_card();
    for changed in [refiled(&card, 1, 0), refiled(&card, 0, 1)] {
        let at = format!("round {} filed {}", changed.round, changed.created_at);
        let mut hold = Hold::default();
        // Pending: the reply comes back after the card changed.
        let ticket = hold.ask(&card).unwrap();
        assert!(
            !hold.receive(&ticket, Some(&changed), phone_open()),
            "{at}: kept for a changed card"
        );
        // Pending: the change is followed before the reply.
        let ticket = hold.ask(&card).unwrap();
        hold.follow(|_| Some(&changed));
        assert!(!hold.receive(&ticket, Some(&card), phone_open()), "{at}");
        // Held: the text no longer fits the changed card, and is dropped.
        let ticket = hold.ask(&card).unwrap();
        assert!(hold.receive(&ticket, Some(&card), phone_open()), "{at}");
        assert!(
            hold.get(&changed).is_none(),
            "{at}: held for a changed card"
        );
        hold.follow(|_| Some(&changed));
        assert!(hold.get(&card).is_none(), "{at}: kept after the change");
        // A stale reply of the same length never replaces the new one.
        let stale = hold.ask(&card).unwrap();
        let fresh = hold.ask(&changed).unwrap();
        assert!(!hold.receive(&stale, Some(&changed), phone_open()), "{at}");
        assert!(hold.receive(&fresh, Some(&changed), phone_open()), "{at}");
        assert!(hold.get(&changed).is_some(), "{at}");
        assert!(hold.get(&card).is_none(), "{at}");
    }
}

/// A marker and an open reply are read only within the bounds Approvals
/// files: a label of 1 to 120 characters and a text of 1 to 81,920 bytes.
#[test]
fn the_published_bounds_hold_at_decode() {
    let served = sample("phone.json")["get"]["reply"]["result"].clone();
    let marker = |label: String, bytes: u64| {
        let mut served = served.clone();
        served["transientPreview"] = json!({"label": label, "bytes": bytes});
        card(&served).unwrap().transient_preview.unwrap()
    };
    let longest = "é".repeat(120);
    let too_long = "é".repeat(121);
    assert!(marker(longest.clone(), 81_920).is_ok());
    assert!(marker("Draft".into(), 1).is_ok());
    assert!(
        marker(too_long.clone(), 119).is_err(),
        "a 121-character label"
    );
    assert!(
        marker("Draft".into(), 81_921).is_err(),
        "an 81,921-byte text"
    );
    assert!(marker("Draft".into(), 0).is_err());

    let reply = sample("phone.json")["preview_open"]["reply"]["result"].clone();
    let open = |label: &str, text: String| {
        let mut reply = reply.clone();
        reply["label"] = json!(label);
        reply["text"] = json!(text);
        opened("el_1", &body(&reply))
    };
    assert!(open(&longest, "a".repeat(81_920)).is_ok());
    assert!(
        matches!(open(&too_long, "a".into()), Err(OpenFailed::Unreadable)),
        "a 121-character label"
    );
    assert!(
        matches!(
            open("Draft", "a".repeat(81_921)),
            Err(OpenFailed::Unreadable)
        ),
        "an 81,921-byte text"
    );
    // Bytes of UTF-8, not characters: 40,961 two-byte characters are over.
    assert!(matches!(
        open("Draft", "é".repeat(40_961)),
        Err(OpenFailed::Unreadable)
    ));
}

/// A kept Allow of a card with a temporary preview goes again only through
/// `previewed`, with the text it was made on still open and fitting the
/// card, and only while the card carries the marker it was made on. A kept
/// decline goes again while the marker is the same.
#[test]
fn a_kept_preview_answer_goes_again_only_while_it_fits() {
    let card = phone_card();
    let mut hold = Hold::default();
    let ticket = hold.ask(&card).unwrap();
    assert!(hold.receive(&ticket, Some(&card), phone_open()));
    let open = hold.get(&card).unwrap();
    let mut kept = AnswerRequests::default();
    let grant =
        std::sync::Arc::new(AnswerRequest::previewed(&card, "create_once", Some(open)).unwrap());
    kept.keep(&card, grant).unwrap();
    assert!(kept.previewed(&card, "create_once", Some(open)).is_some());
    assert!(
        kept.get(&card, "create_once").is_none(),
        "a preview grant was handed out for a plain retry"
    );
    assert!(
        kept.picked(&card, "create_once", &Default::default())
            .is_none()
    );
    // The same open, but the card was filed again with a same-size text.
    assert!(
        kept.previewed(&refiled(&card, 0, 1), "create_once", Some(open))
            .is_none(),
        "a grant went again for a changed card"
    );

    // An Allow kept from before the card had a marker isn't its answer now.
    let mut unmarked = card.clone();
    unmarked.transient_preview = None;
    let mut kept = AnswerRequests::default();
    let plain = std::sync::Arc::new(AnswerRequest::new(&unmarked, "create_once", vec![]).unwrap());
    kept.keep(&unmarked, plain).unwrap();
    assert!(kept.get(&unmarked, "create_once").is_some());
    assert!(
        kept.previewed(&card, "create_once", Some(open)).is_none(),
        "an unmarked grant went again for a marked card"
    );
    assert!(kept.get(&card, "create_once").is_none());

    // A kept decline goes again while the marker is the one it was made on.
    let mut kept = AnswerRequests::default();
    let decline = std::sync::Arc::new(AnswerRequest::previewed(&card, "deny", None).unwrap());
    kept.keep(&card, decline).unwrap();
    assert!(kept.previewed(&card, "deny", None).is_some());
    assert!(kept.previewed(&card, "deny", Some(open)).is_some());
    assert!(kept.get(&card, "deny").is_some());
    let mut remarked = card.clone();
    remarked.transient_preview = Some(Ok(Marker {
        label: "Draft".into(),
        bytes: 141,
        complete: false,
        once: None,
    }));
    assert!(kept.previewed(&remarked, "deny", None).is_none());
    assert!(kept.get(&remarked, "deny").is_none());
}

/// A kept decline of a card with a temporary preview goes again, with no
/// open needed, only while the card is pending as filed when it was made: not
/// for the same id and round filed again with an equal marker, and not for a
/// settled card. A fresh decline of the card as it is now needs no open
/// either. An answer to a card without a marker is kept as before.
#[test]
fn a_kept_decline_goes_again_only_for_the_same_filing() {
    let card = phone_card();
    let mut kept = AnswerRequests::default();
    let decline =
        |card: &Card| std::sync::Arc::new(AnswerRequest::previewed(card, "deny", None).unwrap());
    kept.keep(&card, decline(&card)).unwrap();
    assert!(kept.get(&card, "deny").is_some());
    assert!(kept.previewed(&card, "deny", None).is_some());

    let again = refiled(&card, 0, 1);
    assert_eq!(
        (&again.id, again.round, &again.transient_preview),
        (&card.id, card.round, &card.transient_preview)
    );
    assert!(
        kept.get(&again, "deny").is_none(),
        "a decline went again for a card filed again"
    );
    assert!(kept.previewed(&again, "deny", None).is_none());

    let mut settled = card.clone();
    settled.state = "answered".into();
    assert!(
        kept.get(&settled, "deny").is_none(),
        "a decline went again for a settled card"
    );
    assert!(kept.previewed(&settled, "deny", None).is_none());
    settled.transient_preview = None;
    assert!(kept.get(&settled, "deny").is_none());
    assert!(kept.previewed(&settled, "deny", None).is_none());

    // A fresh decline of the card filed again replaces the old one.
    let fresh = kept.keep(&again, decline(&again)).unwrap();
    assert!(String::from_utf8_lossy(fresh.body()).contains("\"deny\""));
    assert!(kept.get(&again, "deny").is_some());
    assert!(kept.previewed(&again, "deny", None).is_some());
    assert!(kept.get(&card, "deny").is_none());

    let mut plain = card.clone();
    plain.transient_preview = None;
    let mut kept = AnswerRequests::default();
    let plain_decline = std::sync::Arc::new(AnswerRequest::new(&plain, "deny", vec![]).unwrap());
    kept.keep(&plain, plain_decline).unwrap();
    assert!(kept.get(&refiled(&plain, 0, 1), "deny").is_some());
}
