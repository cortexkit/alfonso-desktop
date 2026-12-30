//! The asks pane: what waits on the person from one Alfonso, and what closed.
//!
//! The open and closed lists, their cards, and what their keys select.

use crate::model::{Agent, Ask, AskKind, ClosedAsk, Model, Source, Thread, ago, left_phrase};
use crate::panes::ask_dialog::file_news::FileNews;
use crate::panes::empty::{Empty, Quiet};
use crate::phrases::Sentences as _;
use crate::phrases::capitalized;

pub const CAPTION: &str = "Asks";
pub const CLOSED_KEY: &str = "c";

pub fn is_strip(height: f32) -> bool {
    height < 92.
}

pub struct Strip {
    pub count: String,
    pub quiet: bool,
    pub oldest: Option<String>,
}

/// The short form always summarizes the open asks, even when the closed
/// list was selected before the pane shrank.
pub fn strip(asks: &[&Ask], now: i64) -> Strip {
    Strip {
        count: asks.len().to_string(),
        quiet: asks.is_empty(),
        oldest: asks
            .iter()
            .map(|q| q.at)
            .min()
            .map(|at| format!("oldest {}", ago(now, at))),
    }
}

pub fn header_count(count: usize) -> Option<String> {
    (count > 0).then(|| count.to_string())
}

pub fn list_switch(closed: bool) -> [(&'static str, bool); 2] {
    [("Open", !closed), ("Closed", closed)]
}

pub fn closed_choice(index: usize) -> bool {
    index == 1
}

/// Changing lists clears the cursor so the next arrow starts at an end of
/// the new list, rather than moving from a row in the former one.
pub fn show_closed_asks(closed: bool) -> (bool, Option<usize>) {
    (closed, None)
}

pub const EMPTY_OPEN: &str = "Nothing from this Fonso waits on you.";
pub const EMPTY_CLOSED: &str = "No closed asks yet.";

/// What the open list says while nothing from `name` waits on the person,
/// with [`EMPTY_OPEN`] as its one line.
pub fn empty_open(name: &str) -> Empty {
    Empty::new(
        "Nothing waits on you",
        format!("When {name} asks you something, it shows here."),
        EMPTY_OPEN,
    )
}

/// Until the details read completes, closed asks aren't known, not empty.
pub fn empty_closed(rows: Option<&[ClosedAsk]>, live: bool) -> Option<Quiet> {
    match rows {
        None if live => Some(Quiet::Line("Reading the closed asks…")),
        None | Some([]) => Some(Quiet::Empty(Empty::new(
            "No closed asks yet",
            "Asks you’ve answered or dismissed show here.",
            EMPTY_CLOSED,
        ))),
        Some(_) => None,
    }
}

pub fn older_asks_failed(reason: &str) -> String {
    format!("Couldn’t read older asks: {reason} It is read again shortly.")
}

/// The open order comes from the model; closed asks retain the order of the read.
pub struct Lists<'a> {
    pub open: Vec<&'a Ask>,
    pub closed: Option<&'a [ClosedAsk]>,
    live: bool,
}

pub fn lists<'a>(model: &'a Model, agent: &str) -> Lists<'a> {
    Lists {
        open: model.open_asks(Some(agent)),
        closed: model.closed_asks.get(agent).map(Vec::as_slice),
        live: model.source == Source::Live,
    }
}

pub enum Rows<'a> {
    Open {
        rows: Vec<&'a Ask>,
        empty: Option<Empty>,
    },
    Closed {
        rows: &'a [ClosedAsk],
        empty: Option<Quiet>,
    },
}

impl<'a> Lists<'a> {
    /// The closed list or the open one, for the asks of the Alfonso called
    /// `name`, wherever it is held: each computer's open asks are listed
    /// together.
    pub fn shown(self, closed: bool, name: &str) -> Rows<'a> {
        if closed {
            Rows::Closed {
                rows: self.closed.unwrap_or_default(),
                empty: empty_closed(self.closed, self.live),
            }
        } else {
            Rows::Open {
                empty: self.open.is_empty().then(|| empty_open(name)),
                rows: self.open,
            }
        }
    }
}

pub fn count(model: &Model, agent: &str, closed: bool) -> usize {
    if closed {
        model.closed_asks.get(agent).map_or(0, Vec::len)
    } else {
        model.open_asks(Some(agent)).len()
    }
}

pub enum OpenAsk<'a> {
    Open(&'a str),
    Closed(&'a ClosedAsk),
}

/// Enter opens the row of the list the pane currently shows.
pub fn confirm<'a>(model: &'a Model, agent: &str, closed: bool, at: usize) -> Option<OpenAsk<'a>> {
    if closed {
        model.closed_asks.get(agent)?.get(at).map(OpenAsk::Closed)
    } else {
        model
            .open_asks(Some(agent))
            .get(at)
            .map(|ask| OpenAsk::Open(ask.id.as_str()))
    }
}

pub fn step(cursor: Option<usize>, count: usize, by: isize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match (by, cursor) {
        (isize::MIN, _) => 0,
        (isize::MAX, _) => last,
        (by, None) if by > 0 => 0,
        (_, None) => last,
        (by, Some(at)) => at.saturating_add_signed(by).min(last),
    })
}

/// Choose the richest card fitting the caller's measured line heights.
/// A two-line question wins over showing the detail under one line.
pub fn for_height(
    height: f32,
    base: f32,
    question_line: f32,
    detail_with_gap: f32,
) -> (usize, bool) {
    let two = base + 2. * question_line;
    if height >= two + detail_with_gap {
        (2, true)
    } else if height >= two {
        (2, false)
    } else {
        (1, false)
    }
}

/// How much of an ask a card shows, and whether it fills the row's height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardFit {
    pub question_lines: Option<usize>,
    pub detail: bool,
    pub fill: bool,
}

impl CardFit {
    pub const FULL: Self = Self {
        question_lines: None,
        detail: true,
        fill: false,
    };

    // Fixed line heights make the card's height known before it is laid out.
    pub const META: f32 = 16.;
    pub const QUESTION_LINE: f32 = 18.;
    pub const DETAIL_LINE: f32 = 15.;
    pub const GAP: f32 = 5.;

    fn base(padding: f32) -> f32 {
        2. * padding + 2. + Self::META + Self::GAP
    }

    pub fn min_height(padding: f32) -> f32 {
        Self::base(padding) + Self::QUESTION_LINE
    }

    pub fn for_height(height: f32, padding: f32) -> Self {
        let (lines, detail) = for_height(
            height,
            Self::base(padding),
            Self::QUESTION_LINE,
            Self::GAP + Self::DETAIL_LINE,
        );
        Self {
            question_lines: Some(lines),
            detail,
            fill: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Answered,
    Dismissed,
    Expired,
    Other,
}

pub struct ClosedCard {
    pub outcome: Outcome,
    pub when: String,
    pub label: String,
}

pub fn closed_meta(q: &ClosedAsk, now: i64) -> ClosedCard {
    let outcome = match q.outcome.as_str() {
        "answered" => Outcome::Answered,
        "dismissed" => Outcome::Dismissed,
        "expired" => Outcome::Expired,
        _ => Outcome::Other,
    };
    let when = format!("{} · {}", closed_outcome(&q.outcome), ago(now, q.closed_at));
    let question = super::notices_panel::preview_words(&q.question);
    let label = match &q.answer {
        Some(answer) => {
            let answered = format!("{question} Answer: {answer}");
            [answered.as_str(), &when].sentences()
        }
        None => format!("{question} {when}"),
    };
    ClosedCard {
        outcome,
        when,
        label,
    }
}

/// Sentence-case the outcome from the closed-ask read, so a word the app
/// hasn't seen still reads.
fn closed_outcome(outcome: &str) -> String {
    capitalized(&outcome.replace('_', " "))
}

fn ask_age(q: &Ask, now: i64) -> String {
    match (q.kind, q.expires) {
        // The time left is the age of now as seen from the deadline.
        (AskKind::Approval, Some(expires)) => left_phrase(expires, now),
        _ => ago(now, q.at),
    }
}

pub enum ThreadMark {
    Waiting(String),
    Replied(String),
}

pub struct Card<'a> {
    pub asker: Option<&'a Agent>,
    pub asker_name: Option<&'a str>,
    pub label: String,
    pub detail: Option<String>,
    pub age: String,
    pub approval: Option<&'static str>,
    pub thread: Option<ThreadMark>,
    /// "Parked for later" on a question the person parked for later.
    pub kept: Option<&'static str>,
    /// The person's note on a question they kept, in the detail line's
    /// place when nothing else takes it.
    pub note: Option<String>,
}

/// What a card's chip says on a question the person parked for later.
pub const KEPT_FOR_LATER: &str = "Parked for later";

/// The card's line for the note the person kept a question with.
pub fn kept_note(note: &str) -> String {
    format!("Your note: {note}")
}

pub fn ask_card<'a>(
    q: &'a Ask,
    asker: Option<&'a Agent>,
    (thread, news): (&Thread, FileNews<'_>),
    who: bool,
    detail: bool,
    now: i64,
) -> Card<'a> {
    let name = asker.map_or(q.agent.as_str(), |a| a.name.as_str());
    // A reply the person hasn't opened takes the detail line, starting with
    // its first words. Otherwise the approval's label and explanation share it.
    let (mark, reply) = match thread {
        Thread::Quiet => (None, None),
        Thread::Waiting => (
            Some(ThreadMark::Waiting(format!("Waiting for {name}’s reply"))),
            None,
        ),
        Thread::Replied(text) => (
            Some(ThreadMark::Replied(format!("{name} replied"))),
            Some(text.split_whitespace().collect::<Vec<_>>().join(" ")),
        ),
    };
    // A reply in the thread is said first. Notes or a document that the Fonso
    // turned to since are newer than a question it hasn't answered.
    let mark = match mark {
        Some(ThreadMark::Replied(_)) => mark,
        mark => news.on_card(name).map(ThreadMark::Replied).or(mark),
    };
    let question = super::notices_panel::preview_words(&q.q);
    let mut label = match &mark {
        Some(ThreadMark::Waiting(text) | ThreadMark::Replied(text)) => {
            [question.as_str(), text].sentences()
        }
        None => question,
    };
    let note = q.kept.as_ref().and_then(|kept| kept.note.as_deref());
    if q.kept.is_some() {
        label = [label.as_str(), KEPT_FOR_LATER].sentences();
    }
    if let Some(note) = note {
        label = [label, kept_note(note)].sentences();
    }
    let fits_detail = detail;
    let detail = detail
        .then(|| {
            reply.unwrap_or_else(|| {
                [q.label.as_deref(), q.will.as_deref()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
        })
        .filter(|d| !d.is_empty());
    let note = note
        .filter(|_| detail.is_none())
        .map(kept_note)
        .filter(|_| fits_detail);
    Card {
        asker: asker.filter(|_| who),
        asker_name: who.then_some(name),
        label,
        detail,
        age: ask_age(q, now),
        approval: (q.kind == AskKind::Approval).then_some("Approval"),
        thread: mark,
        kept: q.kept.as_ref().map(|_| KEPT_FOR_LATER),
        note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ThreadEntry;

    #[test]
    fn recorded_parked_question_is_open_and_shows_its_note() {
        let recording: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/ask-open-again-v1/list-after-parking.json"
        ))
        .unwrap();
        let (pending, errors) =
            crate::wire::asks::pending(&serde_json::to_vec(&recording["reply"]).unwrap()).unwrap();
        assert!(errors.is_empty());
        let mut model = Model::sample(0);
        model.asks = pending
            .into_iter()
            .map(|row| {
                let mut ask = row.ask;
                ask.agent = row.asker_agent.unwrap();
                ask
            })
            .collect();
        let agent = "<asker-agent>";
        let closed: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/ask-open-again-v1/closed-list.json"
        ))
        .unwrap();
        let (page, errors) =
            crate::wire::details::details(&serde_json::to_vec(&closed["reply"]).unwrap()).unwrap();
        assert!(errors.is_empty());
        model.closed_asks.insert(agent.into(), page.closed_asks);
        let lists = lists(&model, agent);
        assert!(
            lists
                .closed
                .unwrap()
                .iter()
                .any(|row| row.id == "ask-open-again-answered")
        );
        assert!(
            !lists
                .closed
                .unwrap()
                .iter()
                .any(|row| row.id == "ask-open-again-park")
        );
        let ask = lists
            .open
            .iter()
            .find(|ask| ask.id == "ask-open-again-park")
            .unwrap();
        let card = ask_card(
            ask,
            None,
            (&Thread::Quiet, FileNews::default()),
            false,
            true,
            0,
        );
        assert_eq!(card.kept, Some("Parked for later"));
        assert_eq!(card.note.as_deref(), Some("Your note: After review"));
    }

    #[test]
    fn only_height_selects_the_strip_and_the_first_frame_is_full() {
        assert!(!None::<[f32; 2]>.is_some_and(|[_, height]| is_strip(height)));
        assert!(is_strip(91.99));
        assert!(!is_strip(92.));
    }

    #[test]
    fn approvals_come_first_but_the_strip_uses_the_oldest_ask() {
        let now = 10 * 86_400_000;
        let mut model = Model::sample(now);
        let template = model.asks[0].clone();
        let make = |id: &str, agent: &str, kind, age, left: Option<i64>| Ask {
            id: id.into(),
            agent: agent.into(),
            kind,
            at: now - age,
            expires: left.map(|left| now + left),
            ..template.clone()
        };
        model.asks = vec![
            make("new", "one", AskKind::Ask, 86_400_000, None),
            make("later", "one", AskKind::Approval, 120_000, Some(180_000)),
            make("old", "one", AskKind::Ask, 5 * 86_400_000, None),
            make("soon", "one", AskKind::Approval, 60_000, Some(59_999)),
            make("other", "two", AskKind::Ask, 6 * 86_400_000, None),
        ];
        let asks = model.open_asks(Some("one"));
        assert_eq!(
            asks.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(),
            ["soon", "later", "old", "new"]
        );
        assert_eq!(ask_age(asks[0], now), "under 1m left");
        assert_eq!(ask_age(asks[1], now), "3m left");
        assert_eq!(ask_age(asks[2], now), "5d");
        assert_eq!(strip(&asks, now).oldest.as_deref(), Some("oldest 5d"));
        assert_eq!(strip(&[], now).oldest, None);
        assert_eq!(header_count(asks.len()).as_deref(), Some("4"));
        assert_eq!(header_count(0), None);
    }

    #[test]
    fn a_seen_reply_leaves_the_original_detail_and_an_unanswered_question_still_marks_the_card() {
        let mut ask = Model::sample(0).asks.remove(0);
        ask.label = Some("Allow Git".into());
        ask.will = Some("Fetch the changes".into());
        ask.thread = vec![ThreadEntry {
            who: "agent".into(),
            text: "Here are more details".into(),
            at_ms: 1,
            attachments: Vec::new(),
            delivered_ms: None,
        }];
        assert_eq!(
            ask_card(
                &ask,
                None,
                (&Thread::Quiet, FileNews::default()),
                false,
                true,
                0
            )
            .detail
            .as_deref(),
            Some("Allow Git · Fetch the changes")
        );
        assert!(
            ask_card(
                &ask,
                None,
                (&ask.thread_state(Some(i64::MAX)), FileNews::default()),
                false,
                true,
                0
            )
            .thread
            .is_none()
        );
        ask.agent = "Review".into();
        ask.thread[0].who = "user".into();
        let waiting = ask_card(
            &ask,
            None,
            (&ask.thread_state(Some(i64::MAX)), FileNews::default()),
            false,
            true,
            0,
        );
        assert!(
            matches!(waiting.thread, Some(ThreadMark::Waiting(text)) if text == "Waiting for Review’s reply")
        );
        ask.label = None;
        ask.will = None;
        assert_eq!(
            ask_card(
                &ask,
                None,
                (&Thread::Quiet, FileNews::default()),
                false,
                true,
                0
            )
            .detail,
            None
        );
    }

    #[test]
    fn closed_wording_distinguishes_unread_from_empty_and_keeps_new_outcomes() {
        let empty = Quiet::Empty(Empty::new(
            "No closed asks yet",
            "Asks you’ve answered or dismissed show here.",
            "No closed asks yet.",
        ));
        assert_eq!(
            empty_closed(None, true),
            Some(Quiet::Line("Reading the closed asks…"))
        );
        assert_eq!(empty_closed(Some(&[]), true), Some(empty.clone()));
        assert_eq!(empty_closed(None, false), Some(empty));
        let words = |card: ClosedCard| (card.when, card.label);
        let mut ask = ClosedAsk {
            id: "older".into(),
            question: "Which design?".into(),
            outcome: "answered".into(),
            answer: Some("Use the smaller design".into()),
            closed_at: 0,
            ..ClosedAsk::default()
        };
        assert_eq!(closed_meta(&ask, 0).outcome, Outcome::Answered);
        assert_eq!(
            words(closed_meta(&ask, 2 * 3_600_000)),
            (
                "Answered · 2h".into(),
                "Which design? Answer: Use the smaller design. Answered · 2h".into()
            )
        );
        ask.outcome = "proceeded_by_default".into();
        ask.answer = None;
        assert_eq!(closed_meta(&ask, 0).outcome, Outcome::Other);
        assert_eq!(
            words(closed_meta(&ask, 60_000)),
            (
                "Proceeded by default · 1m".into(),
                "Which design? Proceeded by default · 1m".into()
            )
        );
        ask.outcome = "dismissed".into();
        assert_eq!(closed_meta(&ask, 0).outcome, Outcome::Dismissed);
        ask.outcome = "expired".into();
        assert_eq!(closed_meta(&ask, 0).outcome, Outcome::Expired);
    }

    #[test]
    fn the_cursor_starts_at_the_end_it_steps_from_and_does_not_wrap() {
        assert_eq!(step(None, 0, 1), None);
        assert_eq!(step(None, 3, 1), Some(0));
        assert_eq!(step(None, 3, -1), Some(2));
        assert_eq!(step(Some(0), 3, -1), Some(0));
        assert_eq!(step(Some(2), 3, 1), Some(2));
        assert_eq!(step(Some(2), 3, isize::MIN), Some(0));
        assert_eq!(step(Some(0), 3, isize::MAX), Some(2));
    }

    #[test]
    fn switching_lists_resets_selection_and_enter_opens_only_the_shown_row() {
        let mut model = Model::sample(0);
        let agent = model.asks[0].agent.clone();
        assert_eq!(list_switch(false), [("Open", true), ("Closed", false)]);
        assert_eq!(list_switch(true), [("Open", false), ("Closed", true)]);
        assert_eq!(show_closed_asks(closed_choice(1)), (true, None));
        assert_eq!(show_closed_asks(closed_choice(0)), (false, None));
        assert!(
            matches!(confirm(&model, &agent, false, 0), Some(OpenAsk::Open(id)) if id == model.open_asks(Some(&agent))[0].id)
        );
        assert!(confirm(&model, &agent, true, 0).is_none());
        let closed = |id: &str| ClosedAsk {
            id: id.into(),
            question: "Question".into(),
            outcome: "expired".into(),
            answer: None,
            closed_at: 0,
            ..ClosedAsk::default()
        };
        model
            .closed_asks
            .insert(agent.clone(), vec![closed("first"), closed("second")]);
        assert!(
            matches!(lists(&model, &agent).shown(true, "Fonso"), Rows::Closed { rows, empty: None } if rows[0].id == "first")
        );
        assert_eq!(count(&model, &agent, true), 2);
        assert!(
            matches!(confirm(&model, &agent, true, 1), Some(OpenAsk::Closed(row)) if row.id == "second")
        );
        assert!(confirm(&model, &agent, true, 2).is_none());
        assert!(matches!(
            lists(&model, "missing").shown(false, "Fonso"),
            Rows::Open {
                empty: Some(empty),
                ..
            } if empty == Empty::new(
                "Nothing waits on you",
                "When Fonso asks you something, it shows here.",
                "Nothing from this Fonso waits on you.",
            )
        ));
        assert_eq!(
            older_asks_failed("Timed out."),
            "Couldn’t read older asks: Timed out. It is read again shortly."
        );
    }

    #[test]
    fn a_cards_unread_reply_replaces_its_detail_but_still_marks_a_short_card() {
        let model = Model::sample(0);
        let mut ask = model.asks[0].clone();
        ask.q = "Approve?".into();
        ask.label = Some("Original detail".into());
        ask.kind = AskKind::Approval;
        let agent = &model.agents[0];
        let thread = Thread::Replied("It\n is   ready.".into());
        let full = ask_card(
            &ask,
            Some(agent),
            (&thread, FileNews::default()),
            true,
            true,
            0,
        );
        assert_eq!(full.label, format!("Approve? {} replied", agent.name));
        assert_eq!(full.detail.as_deref(), Some("It is ready."));
        assert_eq!(full.approval, Some("Approval"));
        assert_eq!(full.asker_name, Some(agent.name.as_str()));
        assert_eq!(full.asker.map(|agent| &agent.id), Some(&agent.id));
        let short = ask_card(
            &ask,
            Some(agent),
            (&thread, FileNews::default()),
            false,
            false,
            0,
        );
        assert!(short.detail.is_none() && short.asker_name.is_none() && short.asker.is_none());
        assert!(
            matches!(short.thread, Some(ThreadMark::Replied(text)) if text == format!("{} replied", agent.name))
        );
        assert_eq!(for_height(74.99, 39., 18., 20.), (1, false));
        assert_eq!(for_height(75., 39., 18., 20.), (2, false));
        assert_eq!(for_height(94.99, 39., 18., 20.), (2, false));
        assert_eq!(for_height(95., 39., 18., 20.), (2, true));
    }

    /// A question the person parked for later says so on its card, and its
    /// note takes the detail line, after an unread reply and only where the
    /// card has room for a detail line. It stays in the open list, in its
    /// place.
    #[test]
    fn a_kept_question_shows_kept_for_later_and_its_note() {
        let mut model = Model::sample(0);
        let at = model
            .asks
            .iter()
            .position(|q| q.kind == AskKind::Ask)
            .expect("a question");
        let agent = model.asks[at].agent.clone();
        let order: Vec<String> = lists(&model, &agent)
            .open
            .iter()
            .map(|q| q.id.clone())
            .collect();
        model.asks[at].kept = Some(crate::model::KeptForLater {
            note: Some("waits on the birthday cake design".into()),
            at: None,
        });
        let kept: Vec<String> = lists(&model, &agent)
            .open
            .iter()
            .map(|q| q.id.clone())
            .collect();
        assert_eq!(kept, order, "keeping a question moved it in the list");
        let ask = model.asks[at].clone();
        let card = ask_card(
            &ask,
            None,
            (&Thread::Quiet, FileNews::default()),
            false,
            true,
            0,
        );
        assert_eq!(card.kept, Some(KEPT_FOR_LATER));
        assert_eq!(
            card.note.as_deref(),
            Some("Your note: waits on the birthday cake design")
        );
        assert_eq!(
            card.label,
            format!(
                "{} Parked for later. Your note: waits on the birthday cake design",
                ask.q
            )
        );
        let short = ask_card(
            &ask,
            None,
            (&Thread::Quiet, FileNews::default()),
            false,
            false,
            0,
        );
        assert_eq!((short.kept, short.note), (Some(KEPT_FOR_LATER), None));
        let replied = ask_card(
            &ask,
            None,
            (&Thread::Replied("Done".into()), FileNews::default()),
            false,
            true,
            0,
        );
        assert_eq!(
            (replied.detail.as_deref(), replied.note),
            (Some("Done"), None)
        );
        let mut plain = ask.clone();
        plain.kept = None;
        let card = ask_card(
            &plain,
            None,
            (&Thread::Quiet, FileNews::default()),
            false,
            true,
            0,
        );
        assert_eq!(
            (card.kept, card.note, card.label),
            (None, None, plain.q.clone())
        );
    }

    /// An answered review marks the card as a reply in the thread does. A reply
    /// in the thread comes first, and news of the files before a question that
    /// still waits.
    #[test]
    fn a_card_says_that_notes_were_answered_or_the_document_changed() {
        let ask = Model::sample(0).asks.remove(0);
        let name = ask.agent.clone();
        let answered = FileNews {
            answered: true,
            on: Some("plan"),
            changed: false,
        };
        let mark = |thread: &Thread, news| {
            let card = ask_card(&ask, None, (thread, news), false, true, 0);
            match card.thread {
                Some(ThreadMark::Replied(words)) => {
                    assert!(card.label.ends_with(&words), "{}", card.label);
                    Some(words)
                }
                Some(ThreadMark::Waiting(words)) => Some(format!("~{words}")),
                None => None,
            }
        };
        let quiet = FileNews::default();
        assert_eq!(mark(&Thread::Quiet, quiet), None);
        let words = format!("{name} answered your notes");
        assert_eq!(mark(&Thread::Quiet, answered).as_ref(), Some(&words));
        assert_eq!(mark(&Thread::Waiting, answered).as_ref(), Some(&words));
        assert!(mark(&Thread::Waiting, quiet).unwrap().starts_with('~'));
        assert_eq!(
            mark(&Thread::Replied("Yes".into()), answered),
            Some(format!("{name} replied"))
        );
    }
}
