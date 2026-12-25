//! One opening's temporary preview, against Cingulate's
//! `transient-preview-v1` samples (`fixtures/transient-preview-v1`).

use serde_json::Value;

use super::*;
use crate::wire::consent::{AnswerRequest, card as read_card, transient_preview::opened};

fn sample(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/transient-preview-v1")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The pending card the local desktop lists, as Approvals served it.
fn listed() -> Card {
    let file = sample("local-desktop.json");
    read_card(&file["get"]["reply"]["result"]).unwrap()
}

/// The local desktop's `consent.preview_open` reply for that card.
fn reply(card: &Card) -> Reply {
    let file = sample("local-desktop.json");
    let body = serde_json::to_vec(&file["preview_open"]["reply"]).unwrap();
    opened(&card.id, &body).unwrap()
}

/// Where an open is made from: a window's opening and the connection.
type Place = (u64, u64);

const HERE: Place = (1, 1);
const NOW: i64 = 20_000;

fn opened_from(card: &Card) -> Preview<Place> {
    let mut preview = Preview::default();
    let ticket = preview
        .ask(card, HERE, NOW, &Refused::default())
        .expect("due");
    assert_eq!(
        preview.receive(&ticket, &HERE, Some(card), Ok(reply(card))),
        Landed::Shown
    );
    preview
}

#[test]
fn a_text_opens_once_and_allows_only_once_drawn_whole_from_the_same_place() {
    let card = listed();
    let refused = Refused::default();
    let mut preview = Preview::<Place>::default();
    assert!(matches!(
        preview.shown(&card, Some(&HERE), NOW, false),
        Some(Shown::Opening)
    ));
    let ticket = preview.ask(&card, HERE, NOW, &refused).expect("due");
    // One read: while it is on its way nothing else is asked.
    assert!(preview.ask(&card, HERE, NOW, &refused).is_none());
    assert_eq!(preview.asked(), Some(&ticket));
    assert_eq!(
        preview.receive(&ticket, &HERE, Some(&card), Ok(reply(&card))),
        Landed::Shown
    );
    let Some(Shown::Text(text)) = preview.shown(&card, Some(&HERE), NOW, false) else {
        panic!("the text shows")
    };
    assert!(text.text().starts_with("To: \"Zo\u{eb} Example\""));
    assert!(text.text().contains("\n\tHi Zo\u{eb},\n"));
    // Shown from another place, or with no window in use, it isn't there.
    assert!(matches!(
        preview.shown(&card, Some(&(1, 2)), NOW, false),
        Some(Shown::Opening)
    ));
    assert!(matches!(
        preview.shown(&card, None, NOW, false),
        Some(Shown::Opening)
    ));
    // Allow waits for the whole text to be laid out for this open.
    assert!(preview.allows(&card, Some(&HERE)).is_none());
    assert!(!preview.drawn(preview.open_number() + 1));
    assert!(preview.allows(&card, Some(&HERE)).is_none());
    assert!(preview.drawn(preview.open_number()));
    assert!(!preview.drawn(preview.open_number()));
    let allows = preview.allows(&card, Some(&HERE)).expect("allows");
    assert!(preview.allows(&card, Some(&(2, 1))).is_none());
    // The Allow it makes is the one the sample sends.
    let request = AnswerRequest::previewed(&card, "create_once", Some(allows)).unwrap();
    let approve = &sample("local-desktop.json")["approve"]["params"];
    assert_eq!(
        request.body(),
        crate::wire::request(crate::wire::Op::ConsentAnswer, approve).2
    );
    // What it keeps never says the text or the challenge.
    let said = format!("{preview:?}");
    assert!(!said.contains("Zo"), "{said}");
    assert!(!said.contains("e50b5893"), "{said}");
}

#[test]
fn a_late_or_misplaced_reply_shows_nothing() {
    let card = listed();
    let refused = Refused::default();
    let mut preview = Preview::<Place>::default();
    let first = preview.ask(&card, HERE, NOW, &refused).unwrap();
    // The window stopped being active: the reply that comes later is let go.
    assert!(preview.leave());
    assert_eq!(
        preview.receive(&first, &HERE, Some(&card), Ok(reply(&card))),
        Landed::Ignored
    );
    assert!(!matches!(
        preview.shown(&card, Some(&HERE), NOW, false),
        Some(Shown::Text(_))
    ));
    // Coming back asks afresh; the earlier ticket stays dropped.
    let second = preview.ask(&card, HERE, NOW, &refused).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        preview.receive(&first, &HERE, Some(&card), Ok(reply(&card))),
        Landed::Ignored
    );
    // A reply over another connection than the one asked on goes, and so
    // does what was asked.
    assert_eq!(
        preview.receive(&second, &(1, 2), Some(&card), Ok(reply(&card))),
        Landed::Ignored
    );
    assert!(preview.asked().is_none());
    assert!(preview.due(&card, NOW, &refused));
}

#[test]
fn leaving_drops_the_text_and_coming_back_opens_it_afresh() {
    let card = listed();
    let mut preview = opened_from(&card);
    preview.drawn(preview.open_number());
    assert!(preview.allows(&card, Some(&HERE)).is_some());
    assert!(preview.leave());
    assert!(preview.allows(&card, Some(&HERE)).is_none());
    assert!(matches!(
        preview.shown(&card, Some(&HERE), NOW, false),
        Some(Shown::Opening)
    ));
    assert!(preview.due(&card, NOW, &Refused::default()));
    // The new open is drawn afresh before it allows.
    let ticket = preview.ask(&card, HERE, NOW, &Refused::default()).unwrap();
    preview.receive(&ticket, &HERE, Some(&card), Ok(reply(&card)));
    assert!(preview.allows(&card, Some(&HERE)).is_none());
}

#[test]
fn a_failed_open_waits_for_try_again() {
    let card = listed();
    let refused = Refused::default();
    let mut preview = Preview::<Place>::default();
    let ticket = preview.ask(&card, HERE, NOW, &refused).unwrap();
    let failed = OpenFailed::Refused(Refusal::NotPending);
    assert_eq!(
        preview.receive(&ticket, &HERE, Some(&card), Err(failed)),
        Landed::Failed
    );
    assert!(matches!(
        preview.shown(&card, Some(&HERE), NOW, false),
        Some(Shown::Failed)
    ));
    assert!(!preview.due(&card, NOW, &refused));
    // Leaving and coming back doesn't open it again by itself.
    assert!(!preview.leave());
    assert!(!preview.due(&card, NOW, &refused));
    assert!(preview.retry());
    assert!(!preview.retry());
    assert!(preview.due(&card, NOW, &refused));
    let ticket = preview.ask(&card, HERE, NOW, &refused).unwrap();
    assert_eq!(
        preview.receive(&ticket, &HERE, Some(&card), Err(OpenFailed::Unreadable)),
        Landed::Failed
    );
}

#[test]
fn a_card_filed_again_at_the_same_size_says_it_changed_until_opened_again() {
    let card = listed();
    let mut preview = opened_from(&card);
    preview.drawn(preview.open_number());
    // Filed again under the same id with a marker of the same label and
    // size: another text may wait behind it.
    let mut again = card.clone();
    again.created_at += 1;
    assert!(!preview.follow(Some(&card), NOW));
    assert!(preview.follow(Some(&again), NOW));
    assert!(matches!(
        preview.shown(&again, Some(&HERE), NOW, false),
        Some(Shown::Changed)
    ));
    assert!(preview.allows(&again, Some(&HERE)).is_none());
    assert!(preview.allows(&card, Some(&HERE)).is_none());
    // Nothing opens it by itself; coming back to it does.
    assert!(!preview.due(&again, NOW, &Refused::default()));
    assert!(preview.leave());
    assert!(preview.due(&again, NOW, &Refused::default()));
    // An open on its way for a card that then changes says so too.
    let ticket = preview.ask(&again, HERE, NOW, &Refused::default()).unwrap();
    let mut third = again.clone();
    third.round += 1;
    assert!(preview.follow(Some(&third), NOW));
    assert_eq!(
        preview.receive(&ticket, &HERE, Some(&third), Ok(reply(&third))),
        Landed::Ignored
    );
    assert!(matches!(
        preview.shown(&third, Some(&HERE), NOW, false),
        Some(Shown::Changed)
    ));
}

#[test]
fn a_text_that_does_not_fit_the_listed_card_says_it_changed() {
    let card = listed();
    let file = sample("approve-refusals.json");
    // The text of the card Approvals filed again with another text.
    let other =
        read_card(&file["replaced_cards_challenge_on_new_card"]["reply"]["result"]["elicitation"])
            .unwrap();
    assert_ne!(other.transient_preview, card.transient_preview);
    let mut preview = Preview::<Place>::default();
    let ticket = preview.ask(&card, HERE, NOW, &Refused::default()).unwrap();
    let mut body = sample("local-desktop.json")["preview_open"]["reply"].clone();
    body["result"]["text"] =
        Value::from(format!("{}more", body["result"]["text"].as_str().unwrap()));
    let longer = opened(&card.id, &serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(
        preview.receive(&ticket, &HERE, Some(&card), Ok(longer)),
        Landed::Changed
    );
    assert!(matches!(
        preview.shown(&card, Some(&HERE), NOW, false),
        Some(Shown::Changed)
    ));
    // A card gone by the time its reply comes shows nothing.
    preview.leave();
    let ticket = preview.ask(&card, HERE, NOW, &Refused::default()).unwrap();
    assert_eq!(
        preview.receive(&ticket, &HERE, None, Ok(reply(&card))),
        Landed::Ignored
    );
}

#[test]
fn a_card_refused_as_changed_is_not_read_again_until_listed_anew() {
    let card = listed();
    let mut preview = opened_from(&card);
    preview.drawn(preview.open_number());
    let mut refused = Refused::default();
    refused.note(&card);
    assert!(preview.changed());
    assert!(!preview.changed());
    assert!(preview.allows(&card, Some(&HERE)).is_none());
    // Opening the card again, or coming back to it, still finds the same
    // version listed: it isn't read.
    let mut fresh = Preview::<Place>::default();
    assert!(!fresh.due(&card, NOW, &refused));
    assert!(fresh.ask(&card, HERE, NOW, &refused).is_none());
    assert!(matches!(
        fresh.shown(&card, Some(&HERE), NOW, refused.holds(&card)),
        Some(Shown::Changed)
    ));
    assert!(!refused.follow(|_| Some(&card)));
    let mut again = card.clone();
    again.created_at += 1;
    assert!(refused.follow(|_| Some(&again)));
    assert!(refused.is_empty());
    assert!(fresh.due(&again, NOW, &refused));
}

#[test]
fn an_expired_or_settled_card_drops_its_text() {
    let card = listed();
    let deadline = card.expires_at.unwrap();
    let mut preview = opened_from(&card);
    assert!(!preview.follow(Some(&card), deadline - 1));
    assert!(preview.follow(Some(&card), deadline));
    assert!(preview.shown(&card, Some(&HERE), deadline, false).is_none());
    assert!(!preview.due(&card, deadline, &Refused::default()));
    let mut preview = opened_from(&card);
    let mut settled = card.clone();
    settled.state = "answered".into();
    settled.transient_preview = None;
    assert!(preview.follow(Some(&settled), NOW));
    assert!(preview.shown(&settled, Some(&HERE), NOW, false).is_none());
    let mut preview = opened_from(&card);
    assert!(preview.follow(None, NOW));
    assert!(preview.allows(&card, Some(&HERE)).is_none());
}

#[test]
fn a_card_without_a_readable_marker_opens_nothing() {
    let mut card = listed();
    card.transient_preview = None;
    let mut preview = Preview::<Place>::default();
    assert!(preview.ask(&card, HERE, NOW, &Refused::default()).is_none());
    assert!(preview.shown(&card, Some(&HERE), NOW, false).is_none());
    card.transient_preview = Some(Err("unreadable".into()));
    assert!(preview.ask(&card, HERE, NOW, &Refused::default()).is_none());
    assert!(preview.shown(&card, Some(&HERE), NOW, false).is_none());
}

/// Service Connections files a card for each kind of text that is hard to show.
/// As Approvals serves them, each opens and can be allowed.
#[test]
fn every_text_service_connections_files_opens_and_can_be_allowed() {
    let filed = |name: &str| -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/approval-card-previews-v1-pretag")
            .join(name);
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    };
    let served = |filed: &Value| {
        let file = sample("local-desktop.json");
        let mut card = file["get"]["reply"]["result"].clone();
        for member in ["prompt", "facts", "options"] {
            card[member] = filed[member].clone();
        }
        card
    };
    for name in [
        "short",
        "many-lines",
        "long-line",
        "cut",
        "withheld-word",
        "unseen-characters",
    ] {
        let filed = filed(&format!("{name}.json"));
        let text = &filed["transient_preview"];
        let words = text["text"].as_str().unwrap();
        let mut card = served(&filed);
        card["transientPreview"] =
            serde_json::json!({"label": text["label"], "bytes": words.len()});
        if text["complete"] == true {
            card["transientPreview"]["complete"] = true.into();
        }
        let card = read_card(&card).unwrap();
        assert!(matches!(card.transient_preview, Some(Ok(_))), "{name}");
        let mut open = sample("local-desktop.json")["preview_open"]["reply"].clone();
        open["result"]["label"] = text["label"].clone();
        open["result"]["text"] = words.into();
        let mut preview = Preview::<Place>::default();
        let ticket = preview.ask(&card, HERE, NOW, &Refused::default());
        let ticket = ticket.expect("due");
        let reply = opened(&card.id, &serde_json::to_vec(&open).unwrap()).unwrap();
        let landed = preview.receive(&ticket, &HERE, Some(&card), Ok(reply));
        assert_eq!(landed, Landed::Shown, "{name}");
        let Some(Shown::Text(shown)) = preview.shown(&card, Some(&HERE), NOW, false) else {
            panic!("{name}: the text shows")
        };
        assert_eq!(shown.text(), words, "{name}");
        for id in ["approve", "always_action"] {
            assert!(
                AnswerRequest::previewed(&card, id, Some(shown)).is_ok(),
                "{name}: {id}"
            );
        }
    }
    // A reviewed connection's text is an ordinary one, which Approvals keeps.
    let filed = filed("reviewed-connection.json");
    let mut card = served(&filed);
    card.as_object_mut().unwrap().remove("transientPreview");
    card["preview"] = filed["preview"].clone();
    let card = read_card(&card).unwrap();
    assert!(card.transient_preview.is_none() && card.can_grant());
    assert_eq!(card.preview.unwrap().text, "text: hello\nsecond line");
}
