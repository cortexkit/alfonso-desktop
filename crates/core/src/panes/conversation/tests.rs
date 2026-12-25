use super::*;
use crate::wire::peers::Refusal;

const PARTIES: Parties<'static> = Parties {
    own_id: "own",
    own: "Clio",
    other: "Abel",
};
const NOON: i64 = 1_795_867_200_000;
const DAY: i64 = 86_400_000;

fn message(id: &str, from: &str, at: i64, reply: Option<&str>) -> Message {
    Message {
        id: id.into(),
        from_agent_id: from.into(),
        to_agent_id: if from == "own" { "other" } else { "own" }.into(),
        body: format!("Words of {id}"),
        urgency: Urgency::Medium,
        sent_at: at,
        read: false,
        read_at: None,
        reply_to_id: reply.map(str::to_owned),
    }
}

fn page(messages: Vec<Message>, next: Option<&str>) -> Result<Page, Failure> {
    Ok(Page {
        messages,
        next: next.map(str::to_owned),
        newer: None,
    })
}

fn receive(c: &mut Conversation, id: &str, next: Option<&str>) -> bool {
    c.complete(page(vec![message(id, "own", NOON, None)], next))
}

#[test]
fn conversation_empty_reply_is_neither_refused_nor_not_read_yet() {
    let mut c = Conversation::new(None);
    assert_eq!(c.notice(), Some(Notice::Reading));
    c.complete(page(vec![], None));
    assert_eq!(c.notice(), Some(Notice::Empty));
    assert_eq!(
        c.notice().unwrap().words(),
        "There are no messages in their conversation."
    );
    let failure = Failure::Refused(Refusal {
        code: "invalid_request".into(),
        message: "Bad cursor".into(),
    });
    c.refresh();
    c.complete(Err(failure.clone()));
    assert_eq!(c.notice(), Some(Notice::Failed(&failure)));
}

#[test]
fn conversation_opens_around_the_card_and_holds_both_cursors() {
    let mut c = Conversation::new(Some("older".into()));
    let request = c.reading().unwrap().request("other", "own");
    assert_eq!(request.limit, Some(50));
    assert_eq!(request.position, Some(Position::Around("older")));
    assert!(c.complete(Ok(Page {
        messages: vec![
            message("newer", "own", NOON, None),
            message("older", "other", NOON, None)
        ],
        next: Some("before".into()),
        newer: Some("after".into()),
    })));
    assert_eq!(c.position(), Some(0));
    assert!(c.row(0, &PARTIES, NOON, crate::clock::Zone::Local).ringed);
    assert_eq!(c.copies(), Some("Words of older"));
    assert!(c.reading().is_none());
    assert!(c.has_older());
    assert!(c.has_later());
}

// A sent message's card seldom holds its id, so the dialog finds it by who
// sent it and its words, among the newest messages only.
#[test]
fn conversation_finds_a_sent_message_by_its_words_among_the_newest() {
    let mut c = Conversation::new(None).finding("own", "Words of mine");
    // Newest first, as the read gives them: the other Alfonso wrote the
    // same words last, and this one wrote them twice before that.
    assert!(
        c.complete(page(
            vec![
                message("theirs", "other", NOON, None),
                message("mine", "own", NOON, None),
                message("mine-first", "own", NOON, None),
                message("unlike", "own", NOON, None),
            ]
            .into_iter()
            .map(|mut m| {
                if m.id != "unlike" {
                    m.body = "Words of mine".into();
                }
                m
            })
            .collect(),
            Some("a")
        ))
    );
    // The newest of its own with those words is the card's message.
    assert_eq!(c.selected(), Some("mine"));
    assert!(c.is_card_message("mine"));
    assert!(c.reading().is_none(), "nothing further back is read");
}

#[test]
fn conversation_opens_at_its_newest_when_the_sent_words_are_not_among_them() {
    let mut c = Conversation::new(None).finding("own", "Words nobody wrote");
    assert!(c.complete(page(
        vec![
            message("newer", "other", NOON, None),
            message("older", "own", NOON, None)
        ],
        Some("a")
    )));
    assert_eq!(c.selected(), Some("newer"));
    assert!(!c.is_card_message("newer"));
    assert_eq!(c.notice(), None, "no line says a message is missing");
    assert!(c.reading().is_none(), "nothing further back is read");
}

#[test]
fn a_sent_message_cut_short_on_its_card_is_found_by_its_start() {
    let whole = "The release notes are ready for review, and the build is on the server.";
    let cut = "The release notes are ready for review, and the bui\u{2026}";
    let mut c = Conversation::new(None).finding("own", cut);
    let mut sent = message("long", "own", NOON, None);
    sent.body = whole.into();
    assert!(c.complete(page(vec![sent], None)));
    assert!(c.is_card_message("long"));
    // A few words with an ellipsis could start many messages.
    let mut c = Conversation::new(None).finding("own", "The release\u{2026}");
    let mut sent = message("long", "own", NOON, None);
    sent.body = whole.into();
    assert!(c.complete(page(vec![sent], None)));
    assert!(!c.is_card_message("long"));
    // With the message's id, the words are not used.
    let c = Conversation::new(Some("pm_1".into())).finding("own", whole);
    assert!(c.is_card_message("pm_1"));
}

#[test]
fn conversation_not_found_lands_at_newest_and_offers_fallback_even_if_empty() {
    for has_messages in [true, false] {
        let mut c = Conversation::new(Some("missing".into()));
        assert!(!c.complete(Err(Failure::Refused(Refusal {
            code: "not_found".into(),
            message: "Unknown message".into(),
        }))));
        assert_eq!(c.reading(), Some(&Read::Newest));
        assert!(
            c.reading()
                .unwrap()
                .request("other", "own")
                .position
                .is_none()
        );
        if has_messages {
            assert!(receive(&mut c, "newest", Some("older")));
            assert_eq!(c.position(), Some(0));
            assert!(!c.row(0, &PARTIES, NOON, crate::clock::Zone::Local).ringed);
            assert!(c.has_older());
        } else {
            assert!(c.complete(page(vec![], None)));
            assert_eq!(c.position(), None);
        }
        assert_eq!(
            c.notice().unwrap().words(),
            "This message is not in their conversation."
        );
        assert!(c.notice().unwrap().shows_fallback());
        assert!(c.reading().is_none());
    }
}

#[test]
fn conversation_quotes_held_replies_but_only_labels_missing_ones() {
    let mut c = Conversation::new(None);
    c.complete(page(
        vec![
            message("lost", "other", NOON, Some("unknown")),
            message("answer", "own", NOON, Some("question")),
            message("question", "other", NOON, None),
        ],
        None,
    ));
    let question = c.row(0, &PARTIES, NOON, crate::clock::Zone::Local);
    let answer = c.row(1, &PARTIES, NOON, crate::clock::Zone::Local);
    assert!(!question.own_side);
    assert!(answer.own_side);
    assert_eq!(answer.quote, Some(Quote::Held(question.message)));
    assert_eq!(
        c.row(2, &PARTIES, NOON, crate::clock::Zone::Local).quote,
        Some(Quote::Earlier)
    );
    assert!(answer.label.starts_with("Clio, "));
    assert!(answer.label.ends_with(": Words of answer"));
}

#[test]
fn conversation_has_day_lines_between_days_and_steps_only_messages() {
    let mut c = Conversation::new(None);
    c.complete(page(
        vec![
            message("third", "own", NOON, None),
            message("second", "other", NOON, None),
            message("first", "own", NOON - 2 * DAY, None),
        ],
        None,
    ));
    assert!(
        c.row(0, &PARTIES, NOON, crate::clock::Zone::Local)
            .day_line
            .is_some()
    );
    assert_eq!(
        c.row(1, &PARTIES, NOON, crate::clock::Zone::Local)
            .day_line
            .as_deref(),
        Some("Today")
    );
    assert_eq!(
        c.row(2, &PARTIES, NOON, crate::clock::Zone::Local).day_line,
        None
    );
    assert_eq!(c.copies(), Some("Words of third"));
    assert!(!c.step(false));
    assert!(c.step(true));
    assert_eq!(c.copies(), Some("Words of second"));
    assert!(c.step(true));
    assert_eq!(c.copies(), Some("Words of first"));
    assert!(!c.step(true));
    assert!(c.step(false));
    assert!(c.row(1, &PARTIES, NOON, crate::clock::Zone::Local).ringed);
}

#[test]
fn conversation_older_pages_do_not_reorder_or_duplicate_held_messages() {
    let mut c = Conversation::new(None);
    c.complete(page(
        vec![
            message("pm_04", "own", NOON, None),
            message("pm_03", "other", NOON, None),
        ],
        Some("older"),
    ));
    c.older();
    assert_eq!(c.reading(), Some(&Read::Older("older".into())));
    assert!(!c.complete(page(
        vec![
            message("pm_03", "other", NOON, None),
            message("pm_02", "own", NOON, None),
            message("pm_01", "other", NOON, None)
        ],
        None
    )));
    assert_eq!(
        c.messages()
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        ["pm_01", "pm_02", "pm_03", "pm_04"]
    );
    assert_eq!(c.selected(), Some("pm_04"));
}

#[test]
fn conversation_refresh_joins_newest_and_updates_held_copies_without_moving_ring() {
    let mut c = Conversation::new(Some("old".into()));
    c.complete(page(
        vec![
            message("recent", "own", NOON, None),
            message("old", "other", NOON, None),
        ],
        Some("older"),
    ));
    c.refresh();
    assert_eq!(c.reading(), Some(&Read::Refresh));
    assert_eq!(c.reading().unwrap().request("other", "own").position, None);
    let mut updated = message("recent", "own", NOON, None);
    updated.read = true;
    updated.read_at = Some(NOON + 1);
    assert!(!c.complete(page(
        vec![message("new", "other", NOON + 1, None), updated.clone()],
        Some("ignore")
    )));
    assert_eq!(c.selected(), Some("old"));
    assert_eq!(c.position(), Some(0));
    assert_eq!(c.messages()[1], updated);
    assert_eq!(c.messages()[2].id, "new");
    assert!(c.reading().is_none());
    c.older();
    assert_eq!(c.reading(), Some(&Read::Older("older".into())));
}

#[test]
fn conversation_refresh_replaces_a_disconnected_page_and_clears_the_old_ring() {
    let mut c = Conversation::new(Some("old".into()));
    receive(&mut c, "old", Some("old cursor"));
    c.refresh();
    assert!(receive(&mut c, "new", Some("new cursor")));
    assert_eq!(c.messages().len(), 1);
    assert_eq!(c.messages()[0].id, "new");
    assert_eq!(c.selected(), None);
    assert_eq!(c.notice().unwrap().words(), "Showing the newest messages.");
    c.older();
    assert_eq!(c.reading(), Some(&Read::Older("new cursor".into())));
}

#[test]
fn conversation_refusal_does_not_retry_on_its_own_and_refresh_reads_newest() {
    let mut c = Conversation::new(Some("target".into()));
    let refusal = Failure::Refused(Refusal {
        code: "invalid_request".into(),
        message: "Wrong pair".into(),
    });
    assert!(!c.complete(Err(refusal.clone())));
    assert_eq!(c.notice(), Some(Notice::Failed(&refusal)));
    assert_eq!(c.reading(), None);
    c.refresh();
    assert_eq!(c.reading(), Some(&Read::Refresh));
    assert!(receive(&mut c, "newer", Some("older")));
    assert_eq!(c.reading(), None);
    assert_eq!(c.notice(), None);
}

#[test]
fn conversation_later_pages_join_after_held_messages_and_leave_older_cursor_alone() {
    let mut c = Conversation::new(Some("pm_03".into()));
    c.complete(Ok(Page {
        messages: vec![
            message("pm_03", "own", NOON, None),
            message("pm_02", "other", NOON, None),
        ],
        next: Some("older".into()),
        newer: Some("later".into()),
    }));
    c.later();
    assert_eq!(
        c.reading().unwrap().request("other", "own").position,
        Some(Position::After("later"))
    );
    assert!(!c.complete(Ok(Page {
        messages: vec![
            message("pm_05", "own", NOON, None),
            message("pm_04", "own", NOON, None),
            message("pm_03", "other", NOON, None)
        ],
        next: None,
        newer: Some("last".into()),
    })));
    assert_eq!(
        c.messages()
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        ["pm_02", "pm_03", "pm_04", "pm_05"],
        "later messages must follow held messages in order"
    );
    assert_eq!(c.selected(), Some("pm_03"));
    c.older();
    assert_eq!(c.reading(), Some(&Read::Older("older".into())));
    receive(&mut c, "pm_01", None);
    c.refresh();
    assert_eq!(c.reading(), Some(&Read::Later("last".into())));
    assert!(!receive(&mut c, "pm_06", None));
    assert_eq!(c.reading(), None, "refresh reads only one later page");
    assert_eq!(c.messages().last().unwrap().id, "pm_06");
    c.refresh();
    assert_eq!(c.reading(), Some(&Read::Refresh));
}

#[test]
fn conversation_marks_and_announces_only_high_urgency() {
    for urgency in [
        Urgency::High,
        Urgency::Medium,
        Urgency::Low,
        Urgency::Unknown,
    ] {
        let mut message = message("anchor", "other", NOON, None);
        message.urgency = urgency;
        let mut c = Conversation::new(None);
        c.complete(page(vec![message], None));
        let row = c.row(0, &PARTIES, NOON, crate::clock::Zone::Local);
        assert_eq!(row.urgent, urgency == Urgency::High);
        assert_eq!(row.label.contains(", urgent:"), row.urgent);
    }
}
