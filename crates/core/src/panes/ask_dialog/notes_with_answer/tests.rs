use super::*;
use crate::model::FileVersion;
use crate::panes::document::notes::sending;
use crate::panes::review_send;
use crate::wire::notes::Last;
use crate::wire::reviews::{Kind, MarkState, Passage};

const KEY: &str = "notes/artifact:art_1/ask_1";

fn subject() -> Subject {
    Subject::Artifact {
        artifact: "art_1".into(),
        ask: "ask_1".into(),
        sha256: "a".repeat(64),
    }
}

/// Drafts of one comment for each of `texts`; an empty text is a note that
/// says nothing yet.
fn notes(texts: &[&str]) -> Notes {
    let mut notes = Notes::new(subject());
    for text in texts {
        let id = notes.add(Kind::Comment, None);
        notes.edit(&id, Some((*text).to_owned()), None);
    }
    notes
}

fn taken() -> Sent {
    Sent {
        review: "rv_1".into(),
        notes: Default::default(),
        replies: Vec::new(),
        states: Vec::new(),
        round: Some(1),
        replayed: false,
        detail: None,
    }
}

fn count(notes: usize, replies: usize, marks: usize) -> Waiting {
    Waiting {
        notes,
        replies,
        marks,
        empty: 0,
    }
}

fn file(artifact: &str, earlier: &[&str]) -> Attachment {
    Attachment {
        index: 0,
        title: "handout.md".into(),
        what: Attached::File {
            artifact: artifact.into(),
            mime: Some("text/markdown".into()),
            bytes: Some(637),
            source_path: None,
            attached_at_ms: None,
            earlier: earlier
                .iter()
                .map(|artifact| FileVersion {
                    artifact: (*artifact).into(),
                    byte_count: 1,
                    sha256: None,
                    attached_at_ms: None,
                })
                .collect(),
        },
    }
}

#[test]
fn a_row_counts_what_goes_and_says_apart_what_stays() {
    let row = |notes: &Notes| row_words(Some(notes), None);
    assert_eq!(
        row(&notes(&["One.", "Two."])),
        RowWords {
            unsent: Some("2 notes not sent".into()),
            stays: None,
            earlier: None,
        }
    );
    assert_eq!(
        row(&notes(&["One.", " "])),
        RowWords {
            unsent: Some("1 note not sent".into()),
            stays: Some("1 note can\u{2019}t be sent".into()),
            earlier: None,
        },
        "an empty note isn't counted among those that go"
    );
    let mut mixed = notes(&["One.", "Two."]);
    mixed.reply("rv_1", "n1", "Yes.", 1).unwrap();
    assert!(mixed.mark("rv_1", "n2", MarkState::Done, None));
    assert_eq!(
        row(&mixed).unsent.as_deref(),
        Some("2 notes, 1 reply and 1 mark not sent")
    );
    assert_eq!(row_words(None, None), RowWords::default());
}

/// A passage that isn't found in the text holds no note back: the document's
/// own Send sends it too.
#[test]
fn a_note_on_a_lost_passage_goes_as_it_does_from_the_document() {
    let mut lost = Notes::new(subject());
    let id = lost.add(
        Kind::Comment,
        Some(Passage {
            exact: "words no longer there".into(),
            ..Passage::default()
        }),
    );
    lost.edit(&id, Some("Say this again.".into()), None);
    assert_eq!(row_words(Some(&lost), None).stays, None);
    assert_eq!(ready(Some(&lost)), count(1, 0, 0));
    assert_eq!(rounds(KEY, Some(&lost), false)[0].carries, count(1, 0, 0));
}

/// `texts` as notes on the copy `artifact`, whose content has the checksum
/// `sha256`, of question `ask`.
fn on_copy(ask: &str, artifact: &str, sha256: &str, texts: &[&str]) -> Notes {
    let mut notes = notes(texts);
    notes.subject = Subject::Artifact {
        artifact: artifact.into(),
        ask: ask.into(),
        sha256: sha256.into(),
    };
    notes
}

fn asked(attachments: Vec<Attachment>) -> Ask {
    let mut asked = crate::model::Model::sample(0).asks[0].clone();
    asked.id = "ask_1".into();
    asked.attachments = attachments;
    asked
}

#[test]
fn notes_on_a_replaced_copy_are_named_on_its_row_and_neither_go_nor_count() {
    let attachment = file("art_2", &["art_0", "art_1"]);
    assert_eq!(
        key("ask_1", &attachment).unwrap(),
        "notes/artifact:art_2/ask_1"
    );
    let ask = asked(vec![attachment.clone()]);
    let (older, old) = (
        on_copy("ask_1", "art_0", "a", &["One.", ""]),
        on_copy("ask_1", "art_1", "b", &["Two."]),
    );
    let behind = Behind::of(&ask, [&older]);
    let on = behind.replaced_by(0).unwrap();
    assert_eq!(on.artifact, "art_0");
    assert_eq!(
        row_words(None, Some(on)).earlier.as_deref(),
        Some("1 note is on an earlier version")
    );
    assert_eq!(behind.line(false), None, "the row says it");
    // The newest copy that holds notes is the one its words open, in
    // whichever order the notes are held.
    let now = on_copy("ask_1", "art_2", "c", &["Now.", ""]);
    for held in [[&older, &old, &now], [&now, &old, &older]] {
        let behind = Behind::of(&ask, held);
        let on = behind.replaced_by(0).unwrap();
        assert_eq!(on.artifact, "art_1");
        assert_eq!(
            row_words(Some(&now), Some(on)),
            RowWords {
                unsent: Some("1 note not sent".into()),
                stays: Some("1 note can\u{2019}t be sent".into()),
                earlier: Some("2 notes are on an earlier version".into()),
            }
        );
        assert_eq!(behind.taken_out, Waiting::default());
    }
    assert_eq!(
        keys(&asked(vec![attachment.clone(), attachment])),
        ["notes/artifact:art_2/ask_1"],
        "a file attached twice goes once"
    );
}

/// A file attached again with the same content is a new stored copy, which
/// the question's list of earlier ones leaves out: one ask was recorded with
/// three copies of the first text, of which its list names one.
#[test]
fn notes_on_a_copy_with_the_content_of_an_earlier_one_belong_to_its_row() {
    let mut attachment = file("art_3", &["art_0", "art_2"]);
    let Attached::File { earlier, .. } = &mut attachment.what else {
        panic!("a file")
    };
    earlier[0].sha256 = Some("first".into());
    earlier[1].sha256 = Some("second".into());
    let ask = asked(vec![attachment]);
    let again = on_copy("ask_1", "art_1", "first", &["One."]);
    let behind = Behind::of(&ask, [&again]);
    let on = behind.replaced_by(0).unwrap();
    assert_eq!(on.artifact, "art_1", "the copy that holds the note opens");
    assert_eq!(behind.taken_out, Waiting::default());
}

#[test]
fn notes_on_a_document_taken_out_of_the_question_have_a_line_of_their_own() {
    let ask = asked(vec![file("art_2", &["art_1"])]);
    let gone = on_copy("ask_1", "art_9", "z", &["One.", "Two.", " "]);
    let behind = Behind::of(&ask, [&gone]);
    assert_eq!(behind.replaced_by(0), None);
    assert_eq!(
        behind.line(false).as_deref(),
        Some(
            "2 notes are on an earlier version of a document. \
             Your answer goes without these notes."
        )
    );
    // Beside notes on a copy that was replaced, each says its own.
    let replaced = on_copy("ask_1", "art_1", "b", &["Three."]);
    let behind = Behind::of(&ask, [&gone, &replaced]);
    assert_eq!(behind.taken_out, count(2, 0, 0));
    assert_eq!(behind.replaced_by(0).unwrap().waiting, count(1, 0, 0));
    // Another question's notes, those on a file and on the document carried
    // now, and notes that say nothing are no part of it.
    let mut on_file = notes(&["Four."]);
    on_file.subject = Subject::File {
        path: "/p/handout.md".into(),
        sha256: "z".into(),
        agent: "agent_1".into(),
    };
    let others = [
        on_copy("ask_2", "art_9", "z", &["Five."]),
        on_copy("ask_1", "art_2", "c", &["Six."]),
        on_copy("ask_1", "art_8", "y", &[""]),
        on_file,
    ];
    assert_eq!(Behind::of(&ask, &others), Behind::default());
    assert_eq!(Behind::default().line(true), None);
}

#[test]
fn the_line_and_the_controls_name_what_goes() {
    assert_eq!(goes_with(count(0, 0, 0)), None);
    assert_eq!(
        goes_with(count(1, 0, 0)).as_deref(),
        Some("1 note goes with your answer")
    );
    let both = together([count(1, 0, 0), count(1, 0, 0)]);
    assert_eq!(
        goes_with(both).as_deref(),
        Some("2 notes go with your answer")
    );
    assert_eq!(
        goes_with(count(2, 1, 0)).as_deref(),
        Some("2 notes and 1 reply go with your answer")
    );
    assert_eq!(with_notes("Send answer", count(0, 0, 0)), "Send answer");
    assert_eq!(with_notes("Send answer", both), "Send answer with 2 notes");
    assert_eq!(
        with_notes("Send answers", count(1, 0, 0)),
        "Send answers with 1 note"
    );
    assert_eq!(
        with_notes("Send answer", count(2, 0, 1)),
        "Send answer with your notes"
    );
    assert_eq!(
        with_notes("Press again to answer", both),
        "Press again to answer with 2 notes"
    );
    let asks = "Press again to answer";
    assert_eq!(readied(asks, false, count(0, 0, 0)), asks);
    assert_eq!(readied(asks, false, both), format!("{asks} with 2 notes"));
    assert_eq!(
        readied(asks, true, count(0, 0, 0)),
        "Press again to answer without your text"
    );
    assert_eq!(
        readied(asks, true, both),
        "Press again to answer with 2 notes, not your text"
    );
    let tip = crate::panes::ask_dialog::send_answer_tip;
    let key = crate::input::RETURN;
    assert_eq!(
        tip(count(0, 0, 0), key),
        format!("Send your answer \u{b7} {key}")
    );
    let shifted = format!("Shift+{key}");
    assert_eq!(
        tip(both, &shifted),
        format!("Send your answer with 2 notes \u{b7} {shifted}")
    );
}

/// Each way a round ends, and whether the answer goes on, waits for another
/// try or goes without the notes.
#[test]
fn a_round_that_was_not_taken_leads_to_its_own_words() {
    let round = |ended| receipt(&Err(Failed::Round(ended)));
    assert_eq!(receipt(&Ok(taken())), Receipt::Went);
    for ended in [
        receipt(&Err(Failed::Unsent(sending::NO_LINK.into()))),
        round(NotSent::NotNow("Busy.".into())),
        round(NotSent::Moved("Moved.".into())),
        round(NotSent::Unknown("timed out".into())),
    ] {
        assert_eq!(ended, Receipt::NotYet);
    }
    assert_eq!(
        round(NotSent::Refused("Too long.".into())),
        Receipt::Refused("Too long.".into())
    );
    assert_eq!(
        round(NotSent::NoReview("Gone.".into())),
        Receipt::Refused("Gone.".into())
    );
    assert_eq!(
        round(NotSent::RefusedItem {
            part: "notes".into(),
            index: 0,
            code: "too_large".into(),
            reason: "Too long.".into(),
        }),
        Receipt::Refused("Too long.".into())
    );
}

/// What the question says after each kind of ended try, whether the next
/// answer takes the notes along, and whether answering without them is
/// offered.
#[test]
fn each_standing_says_its_words_and_what_the_next_press_takes() {
    let two = count(2, 0, 0);
    let none = Waiting::default();
    let not_yet = Standing::NotYet;
    assert_eq!(
        not_yet.words(two).as_deref(),
        Some(
            "Your notes couldn\u{2019}t be sent yet, so your answer isn\u{2019}t sent either. Try again."
        )
    );
    assert!(!not_yet.leaves_notes() && not_yet.offers_without(two));
    assert_eq!(not_yet.words(none), None);
    assert!(!not_yet.offers_without(none));

    let refused = Standing::Refused("A note is too long".into());
    assert_eq!(
        refused.words(two).as_deref(),
        Some("A note is too long. Your answer goes without these notes.")
    );
    assert!(refused.leaves_notes() && !refused.offers_without(two));

    let without = Standing::Without;
    assert_eq!(
        without.words(two).as_deref(),
        Some("Your answer goes without these notes.")
    );
    assert!(without.leaves_notes() && !without.offers_without(two));

    let sent = Standing::NotesSent;
    assert_eq!(
        sent.words(none).as_deref(),
        Some("Your notes are sent. Your answer isn\u{2019}t yet.")
    );
    assert_eq!(
        sent.words(two),
        None,
        "notes written since go with it again"
    );
    assert!(!sent.leaves_notes() && !sent.offers_without(none));

    // Nobody knows whether the answer arrived, so nothing is said of it.
    let went = Standing::NotesWent;
    assert_eq!(went.words(none).as_deref(), Some("Your notes are sent."));
    assert_eq!(went.words(two), None);
    assert!(!went.leaves_notes() && !went.offers_without(none));
}

#[test]
fn one_press_names_every_round_and_the_answer() {
    let answer = crate::panes::ask_dialog::answer::answering("ask_1", "Yes");
    assert_eq!(
        operation(answer.clone(), &[]),
        answer,
        "as today without notes"
    );
    let mut all = rounds(KEY, Some(&notes(&["One.", "Two."])), false);
    all.extend(rounds(
        "notes/artifact:b/ask_1",
        Some(&notes(&["Three."])),
        false,
    ));
    let whole = operation(answer, &all);
    assert_eq!((whole.kind, whole.target.as_str()), (KIND, "ask_1"));
    assert_eq!(
        whole.choice,
        "notes/artifact:art_1/ask_1: 2 notes\nnotes/artifact:b/ask_1: 1 note\n\nYes"
    );
    assert!(rounds(KEY, Some(&notes(&[""])), false).is_empty());
    assert!(rounds(KEY, None, false).is_empty());
}

/// Two documents of which the second fails: the first stays sent, and
/// neither the third round nor the answer goes.
#[test]
fn the_answer_waits_for_every_round_and_one_failure_stops_the_rest() {
    let all: Vec<Round> = ["a", "b", "c"]
        .into_iter()
        .flat_map(|key| rounds(key, Some(&notes(&["One."])), false))
        .collect();
    let mut order = Order::new(all.clone());
    assert!(matches!(order.next(None, 0.), Next::Start(round) if round.key == "a"));
    order.start(0.);
    assert_eq!(order.next(None, 1.), Next::Wait);
    assert!(matches!(order.next(Some(Receipt::Went), 2.), Next::Start(round) if round.key == "b"));
    order.start(2.);
    assert_eq!(
        order.next(Some(Receipt::NotYet), 3.),
        Next::Stop(Standing::NotYet)
    );
    assert_eq!(order.left().count(), 2, "b and c are still to go");

    let mut order = Order::new(all[..1].to_vec());
    order.start(10.);
    assert_eq!(order.next(None, 69.9), Next::Wait);
    assert_eq!(order.next(None, 70.), Next::Stop(Standing::NotYet));
    let mut order = Order::new(all[..1].to_vec());
    order.start(0.);
    assert_eq!(
        order.next(Some(Receipt::Refused("No.".into())), 1.),
        Next::Stop(Standing::Refused("No.".into()))
    );
    let mut order = Order::new(all[..1].to_vec());
    order.start(0.);
    assert_eq!(order.next(Some(Receipt::Went), 1.), Next::Answer);
}

/// A document can have several reviews. The replies on each go to it in a
/// round of their own, and the new notes after them to the newest, so one
/// press still sends everything.
#[test]
fn replies_on_two_reviews_go_in_a_round_each() {
    let mut held = notes(&["One."]);
    assert!(held.reply("rv_1", "n1", "On the first.", 1).is_some());
    assert_eq!(rounds(KEY, Some(&held), false)[0].how, How::Fresh);
    assert!(held.reply("rv_2", "n1", "On the second.", 2).is_some());
    let all = rounds(KEY, Some(&held), false);
    let carried: Vec<_> = all.iter().map(|round| round.carries).collect();
    assert_eq!(carried, [count(0, 1, 0), count(0, 1, 0), count(1, 0, 0)]);
    assert_eq!(together(carried), ready(Some(&held)));
    for (round, to) in all.iter().zip(["rv_1", "rv_2", "rv_newest"]) {
        let How::Rest(picked) = &round.how else {
            panic!("each names its drafts")
        };
        assert!(picked.freeze(&mut held));
        let sent = held.round_to_send(Some("rv_newest"), to).unwrap();
        assert_eq!(sent.review(), Some(to));
        held.sent(Ok(taken()), 3);
    }
    assert_eq!(items(ready(Some(&held))), 0);
}

/// A round kept from an unanswered send goes again as it was, and what was
/// written since goes after it in a round of its own.
#[test]
fn a_kept_round_goes_again_first_and_the_later_notes_follow() {
    let mut held = notes(&["One."]);
    let kept = held.round_to_send(None, "send-1").unwrap();
    held.sent(Err(NotSent::Unknown("timed out".into())), 1);
    let id = held.add(Kind::Comment, None);
    held.edit(&id, Some("Two.".into()), None);

    let all = rounds(KEY, Some(&held), false);
    assert_eq!(all.len(), 2);
    assert_eq!((&all[0].how, all[0].carries), (&How::Again, count(1, 0, 0)));
    assert_eq!(all[1].carries, count(1, 0, 0));
    assert_eq!(held.round_to_send(None, "send-2").unwrap(), kept);
    let running = rounds(KEY, Some(&held), true);
    assert_eq!(running[0].how, How::Running);

    held.sent(Ok(taken()), 2);
    let How::Rest(rest) = &all[1].how else {
        panic!("the later note has a round of its own")
    };
    let late = held.add(Kind::Comment, None);
    held.edit(&late, Some("After the press.".into()), None);
    let mut changed = held.clone();
    changed.edit(&id, Some("Two, but else.".into()), None);
    let before = changed.clone();
    assert!(
        !rest.freeze(&mut changed),
        "the note isn't what was pressed"
    );
    assert_eq!(changed, before);

    assert!(rest.freeze(&mut held));
    assert_eq!(held.drafts.len(), 2, "both notes are kept meanwhile");
    let round = held.round_to_send(None, "send-3").unwrap();
    assert_eq!(round.carries, [id]);
    assert_eq!(round.params["notes"][0]["text"], "Two.");
    held.sent(Ok(taken()), 3);
    assert_eq!(held.drafts[0].text, "After the press.");
    assert!(matches!(held.last, Some(Last::Sent { notes: 1, .. })));
    assert_eq!(review_send::waiting(ready(Some(&held))), "1 note not sent");
}
