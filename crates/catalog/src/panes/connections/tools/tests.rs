use serde_json::json;

use super::*;
use crate::wire::connections::tools::list_reply;

/// A revision in the form Service Connections writes.
pub(super) const REVISION: &str =
    "sha256:0e75a384110cec7fcc7bb203d5ad28c4bc06203581c4c442227c61656172a79f";
/// Another revision of the same tool.
pub(super) const LATER: &str =
    "sha256:f39ced352f812a08ee4c0c52f586f7998436dcc1a1f723b2626caf24fbd36979";

/// A well-formed row named `name` with every value known and no reason.
pub(super) fn tool(name: &str, status: Status, reason: Option<HeldReason>) -> Tool {
    Tool {
        name: name.into(),
        title: format!("Title of {name}"),
        description: Some(format!("What {name} does")),
        revision: REVISION.into(),
        status,
        label: Label::Write,
        label_source: LabelSource::Server,
        tags: Vec::new(),
        held_reason: reason,
        not_offered: None,
        view_only: false,
    }
}

/// The recorded change of a service that replaced its whole list, and the ways
/// its counts and its day can differ.
#[test]
fn a_changed_tool_list_is_said_with_its_day_and_the_counts_there_are() {
    let body = include_bytes!(
        "../../../../../../fixtures/connections-app-v1.17/overview-tools-changed.json"
    );
    let overview = crate::wire::connections::decode_overview(body).unwrap();
    let recorded = overview.connections[0].tools.unwrap().last_change.unwrap();
    let day = 86_400_000;
    let later = recorded.at_ms + 5 * day;
    let said = |change: &ToolListChange, now| list_changed("Linear", change, now, Zone::Utc);
    assert_eq!(
        said(&recorded, later).as_deref(),
        Some("Linear changed its tools on 21 December: 135 new, 81 gone.")
    );
    assert_eq!(
        said(&recorded, recorded.at_ms + 30 * day).as_deref(),
        Some("Linear changed its tools on 21 December 2026: 135 new, 81 gone.")
    );
    let counts = |added, changed, removed| ToolListChange {
        added,
        changed,
        removed,
        ..recorded
    };
    for (change, words) in [
        (counts(1, 2, 3), "1 new, 2 changed, 3 gone"),
        (counts(0, 1_204, 0), "1,204 changed"),
        (counts(0, 0, 1), "1 gone"),
    ] {
        assert_eq!(
            said(&change, later),
            Some(format!("Linear changed its tools on 21 December: {words}."))
        );
    }
    assert_eq!(said(&counts(0, 0, 0), later), None);
    let never = ToolListChange {
        at_ms: i64::MAX,
        ..recorded
    };
    assert_eq!(said(&never, later), None);
}

const NO_OFFER: Offer = Offer {
    review: false,
    turn_off: false,
    turn_on: false,
    label: false,
};

fn offers(review: bool, turn_off: bool, turn_on: bool, label: bool) -> Offer {
    Offer {
        review,
        turn_off,
        turn_on,
        label,
    }
}

/// Every pairing of a state and a hold reason the wire can give.
fn every_state_and_reason() -> Vec<(Status, Option<HeldReason>)> {
    let states = [Status::Active, Status::Held, Status::Off, Status::Unknown];
    let reasons = [
        None,
        Some(HeldReason::NewTool),
        Some(HeldReason::Changed),
        Some(HeldReason::ReturnsCredentials),
        Some(HeldReason::Unknown),
    ];
    states
        .into_iter()
        .flat_map(|status| reasons.into_iter().map(move |reason| (status, reason)))
        .collect()
}

/// A table row: the state and reason, the words, the lines under them and
/// the controls.
type TableRow = (
    Status,
    Option<HeldReason>,
    &'static str,
    &'static [&'static str],
    Offer,
);

#[test]
fn every_row_of_the_actions_table_reads_and_offers_as_specified() {
    use HeldReason::{Changed, NewTool, ReturnsCredentials};
    let cases: [TableRow; 7] = [
        (
            Status::Active,
            None,
            ON,
            &[],
            offers(false, true, false, true),
        ),
        (
            Status::Held,
            Some(NewTool),
            NEEDS_APPROVAL,
            &[],
            offers(true, true, false, true),
        ),
        (
            Status::Held,
            Some(Changed),
            NEEDS_APPROVAL,
            &[],
            offers(true, true, false, true),
        ),
        (
            Status::Held,
            Some(ReturnsCredentials),
            BLOCKED,
            &[RETURNS_CREDENTIALS],
            offers(false, true, false, false),
        ),
        (
            Status::Off,
            None,
            OFF,
            &[],
            offers(false, false, true, true),
        ),
        (
            Status::Off,
            Some(NewTool),
            OFF,
            &[],
            offers(false, false, true, true),
        ),
        (
            Status::Off,
            Some(ReturnsCredentials),
            OFF,
            &[RETURNS_CREDENTIALS],
            NO_OFFER,
        ),
    ];
    for (status, reason, words, notes, offer) in cases {
        let face = face(&tool("remove", status, reason));
        assert_eq!(face.status, words, "{status:?} {reason:?}");
        assert_eq!(face.notes, notes, "{status:?} {reason:?}");
        assert_eq!(face.offer, offer, "{status:?} {reason:?}");
    }
    // A tool held for a change and then switched off reads as one held for
    // a new tool does.
    assert_eq!(
        face(&tool("remove", Status::Off, Some(Changed))),
        face(&tool("remove", Status::Off, Some(NewTool)))
    );
}

/// The recorded list of a server with three tools that no Fonso gets. Each is
/// "active" all the same, so the row must not say it is on.
#[test]
fn a_tool_no_fonso_is_offered_says_so_and_why() {
    let sample: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../../fixtures/connections-app-v1.22/tools-not-offered.json"
    ))
    .unwrap();
    let list = list_reply(Ok(sample["tools"]["reply"]["body"]
        .to_string()
        .into_bytes()))
    .unwrap();
    let rows: Vec<_> = (list.tools.iter())
        .map(|tool| (tool.name.as_str(), face(tool)))
        .collect();
    let said: Vec<_> = (rows.iter())
        .map(|(name, face)| (*name, face.status, face.notes.as_slice()))
        .collect();
    assert_eq!(
        said,
        [
            (
                "choose",
                NOT_OFFERED,
                &[
                    "No Fonso can use this tool: it describes its arguments in a form that can\u{2019}t be used."
                ][..]
            ),
            (
                "docs/list",
                NOT_OFFERED,
                &["No Fonso can use this tool: its name can\u{2019}t be used."]
            ),
            (
                "docs_find",
                NOT_OFFERED,
                &["No Fonso can use this tool: another tool has the same name."]
            ),
            ("search", ON, &[]),
        ]
    );
    for (name, face) in &rows[..3] {
        assert_eq!(
            face.state_control(),
            StateControl::Words(NOT_OFFERED),
            "{name}"
        );
        assert!(face.turn_off_in_details(), "{name}");
    }
}

#[test]
fn a_tool_waiting_or_off_also_says_that_no_fonso_could_use_it() {
    for (status, reason, words) in [
        (Status::Held, Some(HeldReason::NewTool), NEEDS_APPROVAL),
        (Status::Off, None, OFF),
    ] {
        let known = tool("remove", status, reason);
        let unusable = Tool {
            not_offered: Some(NotOffered::Unknown),
            ..known.clone()
        };
        let shown = face(&unusable);
        assert_eq!(shown.status, words);
        assert_eq!(shown.notes, ["No Fonso can use this tool."]);
        assert_eq!(shown.offer, face(&known).offer);
    }
}

#[test]
fn blocked_offers_only_turn_off_and_off_rows_never_offer_review() {
    let blocked = face(&tool(
        "remove",
        Status::Held,
        Some(HeldReason::ReturnsCredentials),
    ));
    assert_eq!(blocked.status, BLOCKED);
    assert_eq!(blocked.offer, offers(false, true, false, false));
    for (status, reason) in every_state_and_reason() {
        let face = face(&tool("remove", status, reason));
        if status == Status::Off {
            assert!(!face.offer.review, "Review on an off row: {reason:?}");
        }
        // Switching on never shows on a row that isn't off, nor switching
        // off on one that is.
        if face.offer.turn_on {
            assert_eq!(status, Status::Off);
        }
        if face.offer.turn_off {
            assert_ne!(status, Status::Off);
        }
    }
}

#[test]
fn rows_that_contradict_themselves_offer_nothing_and_read_as_status_unavailable() {
    let cases = [
        (Status::Held, None, &[][..]),
        (
            Status::Held,
            Some(HeldReason::Unknown),
            &[SOME_DETAILS_UNAVAILABLE][..],
        ),
        (Status::Active, Some(HeldReason::NewTool), &[][..]),
        (Status::Active, Some(HeldReason::Changed), &[][..]),
        (
            Status::Active,
            Some(HeldReason::ReturnsCredentials),
            &[][..],
        ),
        (
            Status::Active,
            Some(HeldReason::Unknown),
            &[SOME_DETAILS_UNAVAILABLE][..],
        ),
    ];
    for (status, reason, notes) in cases {
        // Every other value is known and well formed.
        let face = face(&tool("remove", status, reason));
        assert_eq!(face.status, STATUS_UNAVAILABLE, "{status:?} {reason:?}");
        assert_eq!(face.notes, notes, "{status:?} {reason:?}");
        assert!(face.offer.none(), "{status:?} {reason:?}");
        assert_eq!(face.label, CHANGES_DATA);
        assert_eq!(face.source, LABEL_FROM_SERVER);
    }
    // Off stays Off whatever the reason, but offers nothing for one this
    // app doesn't know.
    let off = face(&tool("remove", Status::Off, Some(HeldReason::Unknown)));
    assert_eq!(off.status, OFF);
    assert_eq!(off.notes, [SOME_DETAILS_UNAVAILABLE]);
    assert!(off.offer.none());
}

#[test]
fn an_unknown_state_reads_as_status_unavailable_whatever_its_reason() {
    for (status, reason) in every_state_and_reason() {
        if status != Status::Unknown {
            continue;
        }
        let face = face(&tool("remove", status, reason));
        assert_eq!(face.status, STATUS_UNAVAILABLE, "{reason:?}");
        assert!(face.offer.none(), "{reason:?}");
    }
}

#[test]
fn an_unknown_label_source_or_tag_makes_any_row_view_only() {
    for (status, reason) in every_state_and_reason() {
        let mut unlabelled = tool("remove", status, reason);
        unlabelled.label = Label::Unknown;
        let shown = face(&unlabelled);
        assert_eq!(shown.label, LABEL_UNAVAILABLE);
        assert!(shown.offer.none(), "{status:?} {reason:?}");

        let mut unsourced = tool("remove", status, reason);
        unsourced.label_source = LabelSource::Unknown;
        let shown = face(&unsourced);
        assert_eq!(shown.source, SOURCE_UNAVAILABLE);
        assert!(shown.offer.none(), "{status:?} {reason:?}");

        let mut tagged = tool("remove", status, reason);
        tagged.tags = vec![Tag::Unknown, Tag::Repeatable, Tag::Unknown];
        let shown = face(&tagged);
        assert_eq!(shown.tags, [REPEATABLE]);
        assert_eq!(
            shown
                .notes
                .iter()
                .filter(|note| **note == SOME_DETAILS_UNAVAILABLE)
                .count(),
            1,
            "said once: {status:?} {reason:?}"
        );
        assert!(shown.offer.none(), "{status:?} {reason:?}");
    }
}

#[test]
fn a_row_the_wire_marks_view_only_offers_nothing_but_keeps_its_words() {
    for (status, reason) in every_state_and_reason() {
        let mut shared_name = tool("remove", status, reason);
        shared_name.view_only = true;
        let view_only = face(&shared_name);
        let readable = face(&tool("remove", status, reason));
        assert!(view_only.offer.none(), "{status:?} {reason:?}");
        assert_eq!(view_only.status, readable.status);
        assert_eq!(view_only.notes, readable.notes);
    }
}

#[test]
fn a_null_description_offers_controls_and_a_missing_one_none() {
    let reply = list_reply(Ok(serde_json::to_vec(&json!({
        "tools": [
            {
                "name": "null", "title": "Null", "description": null,
                "revision": REVISION, "status": "active", "label": "read",
                "label_source": "server", "tags": [],
            },
            {
                "name": "missing", "title": "Missing",
                "revision": REVISION, "status": "active", "label": "read",
                "label_source": "server", "tags": [],
            },
            {
                "name": "twin", "title": "Twin", "description": "One",
                "revision": REVISION, "status": "active", "label": "read",
                "label_source": "server", "tags": [],
            },
            {
                "name": "twin", "title": "", "description": "A malformed twin",
                "revision": REVISION, "status": "active", "label": "read",
                "label_source": "server", "tags": [],
            },
        ],
    }))
    .unwrap()))
    .unwrap();
    let faces: Vec<Offer> = reply.tools.iter().map(|tool| face(tool).offer).collect();
    assert_eq!(
        faces,
        [offers(false, true, false, true), NO_OFFER, NO_OFFER],
        "the null description acts; the missing one and the surviving twin don't"
    );
    assert_eq!(face(&reply.tools[1]).status, ON, "its words still show");
}

#[test]
fn unknown_values_from_the_wire_never_show_as_written() {
    let reply = list_reply(Ok(serde_json::to_vec(&json!({
        "tools": [{
            "name": "odd", "title": "Odd", "description": null,
            "revision": REVISION, "status": "paused-by-admin",
            "label": "hazardous-ish", "label_source": "imported-elsewhere",
            "tags": ["sometimes-slow"], "held_reason": "quarantined-for-audit",
        }],
    }))
    .unwrap()))
    .unwrap();
    let face = face(&reply.tools[0]);
    assert_eq!(
        face,
        Face {
            status: STATUS_UNAVAILABLE,
            label: LABEL_UNAVAILABLE,
            source: SOURCE_UNAVAILABLE,
            tags: Vec::new(),
            notes: vec![SOME_DETAILS_UNAVAILABLE],
            detail_note: None,
            offer: NO_OFFER,
        }
    );
    let shown = format!("{face:?}");
    for raw in [
        "paused",
        "hazardous",
        "imported",
        "sometimes",
        "quarantined",
    ] {
        assert!(!shown.contains(raw), "{raw} shown in {shown}");
    }
}

#[test]
fn every_status_label_source_and_tag_has_its_words() {
    assert_eq!(
        [ON, NEEDS_APPROVAL, BLOCKED, OFF],
        ["On", "Needs approval", "Blocked", "Off"]
    );
    let labels = [
        Label::Read,
        Label::Write,
        Label::Destructive,
        Label::Unclassified,
        Label::Unknown,
    ]
    .map(label_words);
    assert_eq!(
        labels,
        [
            "Read only",
            "Changes data",
            "Destructive",
            "Not classified",
            "Label unavailable"
        ]
    );
    let sources = [
        LabelSource::Server,
        LabelSource::Reviewed,
        LabelSource::You,
        LabelSource::Unknown,
    ]
    .map(source_words);
    assert_eq!(
        sources,
        [
            "Label from server",
            "Reviewed label",
            "Your label",
            "Source unavailable"
        ]
    );
    assert_eq!(
        [Tag::Repeatable, Tag::External, Tag::Unknown].map(tag_words),
        [Some("Repeatable"), Some("External"), None]
    );
    assert_eq!(STATUS_UNAVAILABLE, "Status unavailable");
    assert_eq!(SOME_DETAILS_UNAVAILABLE, "Some details are unavailable.");
    assert_eq!(
        RETURNS_CREDENTIALS,
        "This tool can return credentials. It can\u{2019}t be approved."
    );
    assert_eq!(
        HELD_UNDERNEATH,
        "Turning this tool on won\u{2019}t approve it. You\u{2019}ll still need to review it."
    );
    assert_eq!(
        CONFIRM_SENTENCE,
        "This computer asks you to verify it\u{2019}s you. Using the tool may still need separate approval."
    );
    assert_eq!(
        DELETION_SENTENCE,
        "This computer asks you to verify it\u{2019}s you. Each deletion still needs separate approval."
    );
    assert_eq!(
        [REVIEW, APPROVE, TURN_OFF, TURN_ON, CHANGE_LABEL],
        [
            "Review\u{2026}",
            "Approve\u{2026}",
            "Turn off",
            "Turn on\u{2026}",
            "Change label\u{2026}"
        ]
    );
    for words in [RETURNS_CREDENTIALS, HELD_UNDERNEATH] {
        assert!(!words.contains('\''), "a straight apostrophe in {words}");
    }
}

#[test]
fn the_deletion_sentence_shows_only_in_a_destructive_tools_review() {
    for label in [
        Label::Read,
        Label::Write,
        Label::Destructive,
        Label::Unclassified,
        Label::Unknown,
    ] {
        let mut row = tool("remove", Status::Held, Some(HeldReason::NewTool));
        row.label = label;
        let expected = if label == Label::Destructive {
            DELETION_SENTENCE
        } else {
            CONFIRM_SENTENCE
        };
        assert_eq!(review_sentence(&row), expected, "{label:?}");
    }
}

#[test]
fn the_label_editor_offers_three_labels_and_never_not_classified() {
    assert_eq!(
        CHOICES.map(Choice::words),
        [READ_ONLY, CHANGES_DATA, DESTRUCTIVE]
    );
    assert!(
        CHOICES
            .iter()
            .all(|choice| choice.label() != Label::Unclassified)
    );
    assert_eq!(Choice::of(Label::Unclassified), None);
    assert_eq!(Choice::of(Label::Unknown), None);
    for choice in CHOICES {
        assert_eq!(Choice::of(choice.label()), Some(choice));
    }
}
