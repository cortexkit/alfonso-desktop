//! What the Device approvals pane shows about requests to join or remove a device.

use crate::clock::Zone;
use crate::model::{clock, day};
use crate::panes::empty::Empty;
use crate::wire::device_approvals::{
    Answer, Card, Decision, DeviceApprovals, Kind, UNCONFIRMED, typed_code,
};

pub mod dialog;

/// This app's own request to join the account, while it waits. The app made
/// the request and holds its code, so the card that is this request can be
/// approved here without the person typing the code: the code proves that
/// the request approved is the one on the other screen, and here both are
/// this app. The computer's own check (Touch ID, Windows Hello or the
/// password), which Callosum asks for on every approval, is the person's
/// consent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnRequest {
    /// The account's id for the request, which Callosum gives as the card's
    /// id.
    pub id: String,
    /// The approval fingerprint of this app's device keys. Callosum
    /// recomputes it from the keys the account holds before it lists a card.
    pub fingerprint: String,
    /// The 12 digits the account library derived from that fingerprint.
    pub code: String,
}

impl OwnRequest {
    /// The request as the account library holds it, or none when a part is
    /// missing: without its id and fingerprint no card can be known for
    /// certain to be this request, and without a 12-digit code it can't be
    /// approved here.
    pub fn new(id: &str, fingerprint: &str, code: Option<&str>) -> Option<Self> {
        let code = typed_code(code?)?;
        (!id.is_empty() && !fingerprint.is_empty()).then(|| Self {
            id: id.into(),
            fingerprint: fingerprint.into(),
            code,
        })
    }

    /// Whether `card` is this request: a join carrying exactly this id, and
    /// this fingerprint when the card carries one. Callosum leaves the
    /// fingerprint off join cards, because a join's 12-digit code is derived
    /// from it and any local program could read it there; the account gives
    /// each request its own id, so the id alone then names this request. Its
    /// name never counts, since whoever asks to join chooses the name, and
    /// neither does the code.
    pub fn is(&self, card: &Card) -> bool {
        card.kind == Kind::Join
            && card.id == self.id
            && (card.fingerprint.is_empty() || card.fingerprint == self.fingerprint)
    }
}

/// Whether `card` is this app's own request to join.
pub fn own(card: &Card, request: Option<&OwnRequest>) -> bool {
    request.is_some_and(|request| request.is(card))
}

/// The label of the button that approves this app's own request, naming the
/// check this computer asks for.
pub fn approve_here() -> &'static str {
    crate::panes::computer_check::TO_APPROVE
}

/// Where this app's own request stands in this computer's Device approvals,
/// for the account card in Computers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnStanding {
    /// No card here is the request, or no read has answered.
    Absent,
    /// This computer lists the request, so it can approve it.
    Listed,
    /// The account took this computer's approval. The app's account library
    /// learns of it at its next status read, which may be a minute away.
    Approved,
}

/// Where `request` stands among the cards and answers `held`.
pub fn standing(held: &DeviceApprovals, request: Option<&OwnRequest>) -> OwnStanding {
    let Some(request) = request else {
        return OwnStanding::Absent;
    };
    match held.answers.get(&request.id) {
        Some((card, Answer::Taken(Decision::Approve))) if request.is(card) => OwnStanding::Approved,
        _ if pending(held).iter().any(|card| request.is(card)) => OwnStanding::Listed,
        _ => OwnStanding::Absent,
    }
}

/// "computer" for a desktop platform, "device" for anything else.
fn noun(card: &Card) -> &'static str {
    match card.platform.as_str() {
        "macos" | "linux" | "windows" => "computer",
        _ => "device",
    }
}

fn platform(card: &Card) -> String {
    match card.platform.as_str() {
        "macos" => "macOS".into(),
        "linux" => "Linux".into(),
        "windows" => "Windows".into(),
        "ios" => "iOS".into(),
        other => other.to_string(),
    }
}

/// The code in groups of four, as callosum's command line shows it.
fn grouped(code: &str) -> String {
    code.as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

fn when(at: i64, zone: Zone) -> String {
    format!("{} {}", day(at, zone), clock(at, zone))
}

/// "Joins at Tue 14:30 unless cancelled". While the account holds the
/// request the time is only the earliest, and the line says so.
pub(super) fn deadline(card: &Card, now: i64, zone: Zone) -> Option<String> {
    let at = card.due_at?;
    let lead = match card.kind {
        Kind::Join => "Joins",
        Kind::Removal => "Removes its access",
    };
    Some(if card.hold.is_some() {
        format!(
            "{lead} at {} at the earliest, unless cancelled",
            when(at, zone)
        )
    } else if at <= now {
        format!(
            "{lead} soon unless cancelled. It was due at {}",
            when(at, zone)
        )
    } else {
        format!("{lead} at {} unless cancelled", when(at, zone))
    })
}

/// How an answer from here ended, for a card no longer listed.
fn ended_words(card: &Card, answer: &Answer) -> String {
    match (card.kind, answer) {
        (Kind::Join, Answer::Taken(Decision::Approve)) => "You approved it.".into(),
        (Kind::Join, Answer::Taken(Decision::Cancel)) => {
            "You cancelled it. It won\u{2019}t join your account.".into()
        }
        (Kind::Removal, Answer::Taken(Decision::Approve)) => "You approved the removal.".into(),
        (Kind::Removal, Answer::Taken(Decision::Cancel)) => {
            "You cancelled the removal. It keeps its access.".into()
        }
        (_, Answer::Unknown(_)) => {
            "It is no longer waiting, so your answer most likely reached your account.".into()
        }
        (_, Answer::Unconfirmed) => UNCONFIRMED.into(),
        (_, Answer::Sending { .. } | Answer::Refused(_) | Answer::RefusedSetup(_)) => String::new(),
    }
}

/// What the pane says before the first read answers.
pub const READING: &str = "Reading…";

/// The device's name as its card and answer dialog show it. Whoever
/// enrolled it chose the name, so it is quoted rather than presented as
/// the app's own words. A name that could hold a join's code isn't shown.
pub fn quoted(card: &Card) -> String {
    if name_hidden(card) {
        "The new device".into()
    } else {
        format!("“{}”", card.device_name)
    }
}

/// The device's name inside a sentence.
pub(crate) fn quoted_within(card: &Card) -> String {
    if name_hidden(card) {
        "the new device".into()
    } else {
        quoted(card)
    }
}

/// Whether a join's name is kept off the screen. The person types a join's
/// 12 digits from the new device itself, which proves that it is the device
/// asking. A device knows its own code and chooses its own name, so a name
/// with as many digits, whatever stands between them, could hand the code to
/// the person here.
pub fn name_hidden(card: &Card) -> bool {
    card.kind == Kind::Join
        && card.device_name.chars().filter(|c| c.is_numeric()).count() >= CODE_DIGITS
}

/// The digits of a device's code.
const CODE_DIGITS: usize = 12;

/// What a removal says while the same device waits to join.
pub const JOINS_AGAIN: &str =
    "This device is also asking to join your account. Answer that request first.";

/// Whether the device that `card` removes is also waiting to join with the
/// same key. Both requests then have the same code, so the removal, which
/// shows its code to be typed, would show the one the person must read from
/// the joining device.
pub fn joins_again(card: &Card, held: &DeviceApprovals) -> bool {
    card.kind == Kind::Removal
        && pending(held)
            .iter()
            .any(|other| other.kind == Kind::Join && other.fingerprint == card.fingerprint)
}

/// Whether the person may be asked `decision` on `card` now.
pub fn offers(card: &Card, decision: Decision, held: &DeviceApprovals) -> bool {
    answerable(card, held) && !(decision == Decision::Approve && joins_again(card, held))
}

/// Shortcuts particular to device approvals, apart from navigation.
pub enum Key {
    /// Opens the answer dialog for the card reached, if it can be answered.
    Decide(Decision),
    /// Asks for a fresh read, even if one was done recently.
    CheckAgain,
}

/// Resolves a device approval shortcut by its unmodified key name. The
/// window uses `r` to change what the pane shows, so checking again is `t`.
pub fn key(key: &str) -> Option<Key> {
    match key {
        "a" => Some(Key::Decide(Decision::Approve)),
        "c" => Some(Key::Decide(Decision::Cancel)),
        "t" => Some(Key::CheckAgain),
        _ => None,
    }
}

fn pending(held: &DeviceApprovals) -> &[Card] {
    held.pending_cards()
}

/// Whether an answer can be offered for this card. If an earlier answer
/// may already have landed, a fresh read must list the card first.
pub fn answerable(card: &Card, held: &DeviceApprovals) -> bool {
    !matches!(
        held.answers.get(&card.id),
        Some((
            _,
            Answer::Sending { .. } | Answer::Unknown(_) | Answer::Unconfirmed
        ))
    )
}

/// The card the cursor reached, if it can be answered. No cursor means no
/// answer, even when there is only one card on the screen.
pub fn picked(held: &DeviceApprovals, cursor: Option<usize>) -> Option<&Card> {
    pending(held)
        .get(cursor?)
        .filter(|card| answerable(card, held))
}

/// Moves among the waiting cards, including ones whose answers are on
/// their way. The smallest and largest steps go to the ends.
pub fn step(held: &DeviceApprovals, cursor: Option<usize>, by: isize) -> Option<usize> {
    super::asks::step(cursor, pending(held).len(), by).or(cursor)
}

/// The Device approvals pane has one list form, with a notice before any
/// reply is held. Even an empty successful reply draws its list and count.
pub enum View {
    /// No read has answered.
    Reading,
    /// The read's reason, with no earlier list to show.
    Failed(String),
    /// The waiting cards as last read, and any answers that ended here.
    List(List),
}

/// The ordered contents of the full device approvals list.
pub struct List {
    /// The header counts only waiting cards, not answers that ended here.
    pub count: String,
    pub cards: Vec<CardView>,
    /// Waiting requests that require a newer reader.
    pub unreadable: Option<String>,
    /// What the list says when the read found no devices waiting for
    /// approval.
    pub empty: Option<Empty>,
    /// Answers sent from this computer, after their cards leave the list.
    pub ended: Option<Ended>,
    /// A note after the list when the latest read failed.
    pub stale: Option<&'static str>,
}

/// The heading and lines under the pane's record of its earlier answers.
pub struct Ended {
    pub heading: &'static str,
    pub lines: Vec<String>,
}

/// What is safe to show on one pending card. This contains no device
/// fingerprint, and a join's code is never copied into it.
pub struct CardView {
    /// Position among waiting cards, for the keyboard cursor.
    pub index: usize,
    /// The keyboard cursor is on this card.
    pub reached: bool,
    /// What is asked: a device joining the account, or one being removed.
    pub title: String,
    /// The device's name, in quotes as the person gave it.
    pub name: String,
    /// Platform and, when supplied, the time the request was made.
    pub facts: String,
    /// The removal code in groups of four; never a join code.
    pub code: Option<String>,
    /// How the person gets or uses the code to answer. This app's own
    /// request needs no code, so it has none.
    pub instructions: Option<String>,
    /// When the request takes effect or ends by itself, in words.
    pub deadline: Option<String>,
    /// Explains why the request may happen later than its given time.
    pub hold: Option<&'static str>,
    /// The warning shown when approving would also remove another device.
    pub replacement: Option<String>,
    /// What approving a computer that joins with one sign-in also allows.
    pub reach: Option<&'static str>,
    /// The account's reason for refusing the last answer.
    pub refusal: Option<String>,
    /// Whether that refusal's reason was `setup_required` (this computer's
    /// check setup is missing).
    pub refusal_setup_required: bool,
    /// This is this app's own request to join: its approval sends at once,
    /// with the app's own code, from the card's button.
    pub own: bool,
    pub actions: Actions,
}

/// The controls or status at the foot of a pending request.
pub enum Actions {
    /// The answer is on its way; show the same buttons without their presses.
    Sending(Vec<Control>),
    /// The answer may already have landed, so offer a fresh read instead.
    CheckAgain {
        /// Explains why the card needs another read before answering.
        reason: String,
        /// The visible and spoken button label.
        label: &'static str,
    },
    /// The request can be answered, with Cancel before Approve. A removal
    /// whose device waits to join as well offers only Cancel.
    Decide(Vec<Control>),
}

/// One answer button on a device approval card.
pub struct Control {
    /// The visible and spoken button label.
    pub label: &'static str,
    pub decision: Decision,
}

/// Builds the list from the last good read, current answer states, and
/// `now` in Unix milliseconds for the deadline wording. `own` is this app's
/// own request to join, while it waits.
pub fn view(
    held: &DeviceApprovals,
    cursor: Option<usize>,
    now: i64,
    zone: Zone,
    own: Option<&OwnRequest>,
) -> View {
    let list = match &held.read {
        None => return View::Reading,
        Some(Err(reason)) => return View::Failed(reason.clone()),
        Some(Ok(list)) => list,
    };
    let cards = &list.cards;
    let unreadable = match list.unreadable {
        None | Some(0) => None,
        Some(1) => Some("1 more request needs a newer Alfonso to be shown.".into()),
        Some(n) => Some(format!(
            "{n} more requests need a newer Alfonso to be shown."
        )),
    };
    let ended = held.ended();
    View::List(List {
        count: cards.len().to_string(),
        cards: cards
            .iter()
            .enumerate()
            .map(|(index, card)| {
                let answer = held.answers.get(&card.id).map(|(_, answer)| answer);
                let shown = Shown {
                    index,
                    reached: cursor == Some(index),
                    own: self::own(card, own),
                    again: joins_again(card, held),
                };
                card_view(card, shown, answer, now, zone)
            })
            .collect(),
        empty: (cards.is_empty() && unreadable.is_none()).then(|| {
            Empty::new(
                "Nothing waits for approval",
                "A device that asks to join your account shows here.",
                "No devices are waiting for approval.",
            )
        }),
        unreadable,
        ended: (!ended.is_empty()).then(|| Ended {
            heading: "Answered here",
            lines: ended
                .iter()
                .map(|(card, answer)| format!("{}: {}", quoted(card), ended_words(card, answer)))
                .collect(),
        }),
        stale: held
            .failed
            .is_some()
            .then_some("Showing the requests as last read. The latest read failed."),
    })
}

/// Where a card stands in the list, and whether it is this app's own request.
struct Shown {
    index: usize,
    reached: bool,
    own: bool,
    /// The device this card removes waits to join as well.
    again: bool,
}

fn card_view(card: &Card, shown: Shown, answer: Option<&Answer>, now: i64, zone: Zone) -> CardView {
    let Shown {
        index,
        reached,
        own,
        again,
    } = shown;
    let noun = noun(card);
    let name = quoted(card);
    let title = match card.kind {
        Kind::Join if own => "This app\u{2019}s own request".into(),
        Kind::Join if card.computer_pair => "A computer wants to join your account".into(),
        // A join reports the platform of the computer it runs on, so an app
        // on a computer and the computer itself look the same here.
        Kind::Join => "A device wants to join your account".into(),
        Kind::Removal => format!("A {noun} is being removed from your account"),
    };
    let mut facts = vec![platform(card)];
    facts.extend(
        card.created_at
            .map(|at| format!("asked {}", when(at, zone))),
    );
    let instructions = match card.kind {
        Kind::Join if own => None,
        Kind::Join if name_hidden(card) => Some("Type the code shown on the new device.".into()),
        Kind::Join => Some(format!(
            "To answer, type the 12-digit code {name} shows on its own screen."
        )),
        Kind::Removal if again => Some(JOINS_AGAIN.into()),
        Kind::Removal => Some("Type this code to answer.".into()),
    };
    let (cancel, approve) = match card.kind {
        Kind::Join if own => ("Cancel request", approve_here()),
        Kind::Join => ("Cancel request", "Approve"),
        Kind::Removal => ("Cancel removal", "Remove now"),
    };
    let controls = || {
        let mut controls = vec![Control {
            label: cancel,
            decision: Decision::Cancel,
        }];
        if !again {
            controls.push(Control {
                label: approve,
                decision: Decision::Approve,
            });
        }
        controls
    };
    let actions = match answer {
        Some(Answer::Sending { .. }) => Actions::Sending(controls()),
        Some(Answer::Unknown(reason)) => Actions::CheckAgain {
            reason: reason.clone(),
            label: "Check again",
        },
        Some(Answer::Unconfirmed) => Actions::CheckAgain {
            reason: UNCONFIRMED.into(),
            label: "Check again",
        },
        _ => Actions::Decide(controls()),
    };
    let (refusal, refusal_setup_required) = match answer {
        Some(Answer::Refused(reason)) => (Some(reason.clone()), false),
        Some(Answer::RefusedSetup(reason)) => (Some(reason.clone()), true),
        Some(Answer::Sending {
            refusal: Some((reason, setup)),
        }) => (Some(reason.clone()), *setup),
        _ => (None, false),
    };
    CardView {
        index,
        reached,
        title,
        name,
        facts: facts.join(" · "),
        // The person must get a join's code from the device itself.
        code: card
            .code
            .as_deref()
            .filter(|_| card.kind == Kind::Removal && !again)
            .map(grouped),
        instructions,
        deadline: deadline(card, now, zone),
        hold: card
            .hold
            .is_some()
            .then_some("This is the earliest time. It may be later."),
        replacement: card
            .replaces
            .then(|| format!("Approving also removes the {noun} it replaces.")),
        reach: card
            .computer_pair
            .then_some("Approving lets it use your account and connect to your other devices."),
        refusal,
        refusal_setup_required,
        own,
        actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::device_approvals::tests::{OWN_FINGERPRINT, sample_cards};

    #[test]
    fn a_held_join_says_its_time_is_the_earliest_and_a_late_one_says_soon() {
        let mut cards = sample_cards();
        let due = cards[0].due_at.unwrap();
        assert!(
            deadline(&cards[0], due - 1, crate::clock::Zone::Local)
                .unwrap()
                .ends_with("at the earliest, unless cancelled")
        );
        cards[0].hold = None;
        assert!(
            deadline(&cards[0], due + 1, crate::clock::Zone::Local)
                .unwrap()
                .starts_with("Joins soon unless cancelled")
        );
        assert!(
            deadline(&cards[1], due - 1, crate::clock::Zone::Local)
                .unwrap()
                .starts_with("Removes its access at ")
        );
        assert_eq!(grouped("877037854794"), "8770 3785 4794");
        assert_eq!(noun(&cards[0]), "computer");
    }
    #[test]
    fn a_card_whose_answer_may_have_landed_is_not_offered_again_before_a_read() {
        let cards = sample_cards();
        let mut held = DeviceApprovals::default();
        held.landed(Ok((cards.clone().into(), vec![])));
        held.answers.insert(
            cards[0].id.clone(),
            (cards[0].clone(), Answer::Unknown("lost".into())),
        );
        assert!(
            !answerable(&cards[0], &held),
            "an answer that may have landed blocks another"
        );
        assert!(answerable(&cards[1], &held));
        held.want_recheck();
        held.ask_now();
        assert!(
            !answerable(&cards[0], &held),
            "checking again waits for a read to show it still waiting"
        );
        held.landed(Ok((cards.clone().into(), vec![])));
        assert!(answerable(&cards[0], &held));
    }

    #[test]
    fn the_shown_join_does_not_carry_its_code() {
        let mut cards = sample_cards();
        // The producer normally omits it. If a reply carries it, the card
        // must still leave it out: approval needs the other device's screen.
        cards[0].code = Some("111122223333".into());
        let mut held = DeviceApprovals::default();
        held.landed(Ok((cards.into(), vec![])));
        let View::List(list) = view(&held, None, 0, crate::clock::Zone::Local, None) else {
            panic!("the read should show a list");
        };
        assert_eq!(list.cards[0].code, None, "never show a join code");
        assert_eq!(list.cards[1].code.as_deref(), Some("8770 3785 4794"));
    }

    #[test]
    fn device_approvals_distinguish_first_read_failure_empty_and_stale() {
        let mut held = DeviceApprovals::default();
        assert!(matches!(
            view(&held, None, 0, crate::clock::Zone::Local, None),
            View::Reading
        ));
        let reason = "The account didn’t answer in time.";
        held.landed(Err(reason.into()));
        assert!(
            matches!(view(&held, None, 0, crate::clock::Zone::Local, None), View::Failed(words) if words == reason)
        );
        held.landed(Ok((vec![].into(), vec![])));
        assert!(
            matches!(view(&held, None, 0, crate::clock::Zone::Local, None), View::List(list) if list.count == "0" && list.stale.is_none() && list.empty == Some(Empty::new(
                "Nothing waits for approval",
                "A device that asks to join your account shows here.",
                "No devices are waiting for approval.",
            )))
        );
        let cards = sample_cards();
        held.landed(Ok((cards.clone().into(), vec![])));
        held.answered(cards[0].clone(), Answer::Taken(Decision::Cancel));
        held.landed(Ok((vec![cards[1].clone()].into(), vec![])));
        held.landed(Err(reason.into()));
        let View::List(list) = view(&held, Some(0), 0, crate::clock::Zone::Local, None) else {
            panic!("the last good list should stay on screen");
        };
        assert_eq!(list.count, "1");
        assert!(list.cards[0].reached);
        assert_eq!(
            list.stale,
            Some("Showing the requests as last read. The latest read failed.")
        );
        let ended = list.ended.unwrap();
        assert_eq!(
            ended.lines,
            [format!(
                "{}: You cancelled it. It won’t join your account.",
                quoted(&cards[0])
            )]
        );
    }

    fn own_request(card: &Card) -> OwnRequest {
        OwnRequest::new(&card.id, OWN_FINGERPRINT, Some("4182-0796-3551")).unwrap()
    }

    fn list(held: &DeviceApprovals, own: Option<&OwnRequest>) -> List {
        let View::List(list) = view(held, None, 0, crate::clock::Zone::Local, own) else {
            panic!("the read should show a list");
        };
        list
    }

    #[test]
    fn only_a_join_with_the_same_id_and_any_fingerprint_it_carries_is_this_apps_own_request() {
        let cards = sample_cards();
        let request = own_request(&cards[0]);
        assert_eq!(
            request.code, "418207963551",
            "the code is sent as 12 digits"
        );
        assert!(own(&cards[0], Some(&request)));
        assert!(!own(&cards[0], None));

        let mut namesake = cards[0].clone();
        namesake.id = "01ARZ3NDEKTSV4RRFFQ69G5FAZ".into();
        assert!(
            !own(&namesake, Some(&request)),
            "another device with the same name and key is not this request"
        );
        let mut other_key = cards[0].clone();
        other_key.fingerprint = "0".repeat(64);
        assert!(
            !own(&other_key, Some(&request)),
            "the same id with other keys is not this request"
        );
        // Callosum leaves the fingerprint off join cards. The approval still
        // sends the 12 digits from this app's own keys, which Callosum checks
        // against the keys the account holds for the card.
        let mut unkeyed = cards[0].clone();
        unkeyed.fingerprint = String::new();
        assert!(
            own(&unkeyed, Some(&request)),
            "a join card without a fingerprint is this request by its id"
        );
        let mut unkeyed_other = unkeyed.clone();
        unkeyed_other.id = "01ARZ3NDEKTSV4RRFFQ69G5FAZ".into();
        assert!(
            !own(&unkeyed_other, Some(&request)),
            "a join card without a fingerprint and with another id is not this request"
        );
        let mut removal = cards[1].clone();
        removal.id = cards[0].id.clone();
        assert!(!own(&removal, Some(&request)), "only a join can be it");

        let card = &cards[0];
        assert!(OwnRequest::new("", OWN_FINGERPRINT, Some("418207963551")).is_none());
        assert!(OwnRequest::new(&card.id, "", Some("418207963551")).is_none());
        assert!(OwnRequest::new(&card.id, OWN_FINGERPRINT, None).is_none());
        assert!(OwnRequest::new(&card.id, OWN_FINGERPRINT, Some("41820796355")).is_none());
    }

    #[test]
    fn approving_the_apps_own_request_asks_to_verify_its_you_on_every_system() {
        assert_eq!(approve_here(), "Verify it\u{2019}s you to approve");
    }

    #[test]
    fn the_apps_own_card_asks_for_no_code_and_other_joins_still_do() {
        let cards = sample_cards();
        let request = own_request(&cards[0]);
        let mut held = DeviceApprovals::default();
        held.landed(Ok((cards.clone().into(), vec![])));

        let shown = list(&held, Some(&request));
        let card = &shown.cards[0];
        assert!(card.own);
        assert_eq!(card.title, "This app\u{2019}s own request");
        assert_eq!(card.name, "\u{201c}Office computer\u{201d}");
        assert_eq!(card.code, None);
        assert_eq!(card.instructions, None, "no instruction to type a code");
        let Actions::Decide(controls) = &card.actions else {
            panic!("the own card can be answered");
        };
        let [cancel, approve] = &controls[..] else {
            panic!("the own card has both answers");
        };
        assert_eq!(
            (cancel.label, cancel.decision),
            ("Cancel request", Decision::Cancel)
        );
        assert_eq!(
            (approve.label, approve.decision),
            (approve_here(), Decision::Approve)
        );
        assert!(!shown.cards[1].own, "a removal is never the own request");

        let shown = list(&held, None);
        let card = &shown.cards[0];
        assert!(!card.own);
        assert_eq!(card.title, "A device wants to join your account");
        assert_eq!(
            card.instructions.as_deref(),
            Some(
                "To answer, type the 12-digit code \u{201c}Office computer\u{201d} shows on its own screen."
            )
        );
        assert!(
            matches!(&card.actions, Actions::Decide(controls) if controls[1].label == "Approve")
        );
        assert_eq!(
            shown.cards[1].title,
            "A computer is being removed from your account"
        );
    }

    /// A device that is being removed and asks to join again with its old
    /// key has one code in both requests. The person must read it from the
    /// device, so no card here may show it while the join waits.
    #[test]
    fn a_removal_hides_its_code_while_the_same_device_waits_to_join() {
        let mut cards = sample_cards();
        cards[1].fingerprint = cards[0].fingerprint.clone();
        let mut held = DeviceApprovals::default();
        held.landed(Ok((cards.clone().into(), vec![])));

        let shown = list(&held, None);
        let removal = &shown.cards[1];
        assert_eq!(removal.code, None);
        assert_eq!(removal.instructions.as_deref(), Some(JOINS_AGAIN));
        let Actions::Decide(controls) = &removal.actions else {
            panic!("the removal can still be cancelled");
        };
        let offered: Vec<_> = controls.iter().map(|c| (c.label, c.decision)).collect();
        assert_eq!(offered, [("Cancel removal", Decision::Cancel)]);
        assert!(!offers(&cards[1], Decision::Approve, &held));
        assert!(offers(&cards[1], Decision::Cancel, &held));
        assert!(offers(&cards[0], Decision::Approve, &held));

        // Once the join was answered, the removal is as before.
        held.landed(Ok((vec![cards[1].clone()].into(), vec![])));
        let shown = list(&held, None);
        assert!(shown.cards[0].code.is_some());
        assert!(offers(&cards[1], Decision::Approve, &held));
    }

    #[test]
    fn a_joins_name_that_could_hold_its_code_is_not_shown() {
        let mut cards = sample_cards();
        for (name, hidden) in [
            ("Laptop 1234 5678 9012", true),
            ("1a2b3c4d5e6f7g8h9i0j1k2", true),
            (
                "\u{0661}\u{0662}\u{0663}\u{0664}\u{0665}\u{0666}\u{0667}\u{0668}\u{0669}\u{0660}\u{0661}\u{0662}",
                true,
            ),
            ("Laptop 1234 5678 901", false),
        ] {
            cards[0].device_name = name.into();
            assert_eq!(name_hidden(&cards[0]), hidden, "{name}");
            let mut held = DeviceApprovals::default();
            held.landed(Ok((cards.clone().into(), vec![])));
            let shown = list(&held, None);
            let card = &shown.cards[0];
            assert_eq!(card.name.contains(name), !hidden);
            if hidden {
                assert_eq!(card.name, "The new device");
                assert_eq!(
                    card.instructions.as_deref(),
                    Some("Type the code shown on the new device.")
                );
                for decision in [Decision::Approve, Decision::Cancel] {
                    let asked = dialog::prompt(&cards[0], decision, None, false);
                    assert!(!asked.title.contains(name) && !asked.instructions.contains(name));
                }
            }
        }
        // A removal's own code is on its card anyway, and a person must be
        // able to tell which device goes.
        cards[1].device_name = "Laptop 1234 5678 9012".into();
        assert!(!name_hidden(&cards[1]));
    }

    /// Requests that this app can't show are counted, so the page never says that
    /// nothing waits while something does.
    #[test]
    fn callosum_recordings_unreadable_counts_do_not_claim_no_requests_are_waiting() {
        use crate::wire::device_approvals::Listing;

        for (unreadable, expected) in [
            (None, None),
            (Some(0), None),
            (
                Some(1),
                Some("1 more request needs a newer Alfonso to be shown."),
            ),
            (
                Some(3),
                Some("3 more requests need a newer Alfonso to be shown."),
            ),
        ] {
            let mut held = DeviceApprovals::default();
            held.landed(Ok((
                Listing {
                    cards: vec![],
                    unreadable,
                },
                vec![],
            )));
            let shown = list(&held, None);
            assert_eq!(shown.unreadable.as_deref(), expected);
            assert_eq!(shown.empty.is_some(), expected.is_none());
        }
    }

    /// A computer joining with one sign-in says it is a computer and what
    /// approving it allows, and is answered like any join.
    #[test]
    fn a_computer_joining_with_one_sign_in_says_what_approving_allows() {
        let cards = crate::wire::device_approvals::cards(
            &crate::wire::device_approvals::tests::case("pair_read_marks_a_computer")["reply"],
        )
        .unwrap()
        .0;
        let mut held = DeviceApprovals::default();
        held.landed(Ok((cards, vec![])));
        let shown = list(&held, None);
        let pair = &shown.cards[2];
        assert_eq!(pair.title, "A computer wants to join your account");
        assert_eq!(
            pair.reach,
            Some("Approving lets it use your account and connect to your other devices.")
        );
        assert_eq!(pair.code, None);
        assert_eq!(
            pair.instructions.as_deref(),
            Some(
                "To answer, type the 12-digit code \u{201c}Studio computer\u{201d} shows on its own screen."
            )
        );
        assert_eq!(shown.cards[0].title, "A device wants to join your account");
        assert_eq!(shown.cards[0].reach, None);
    }

    #[test]
    fn the_own_request_is_listed_until_this_computers_approval_is_taken() {
        let cards = sample_cards();
        let request = own_request(&cards[0]);
        let mut held = DeviceApprovals::default();
        assert_eq!(standing(&held, Some(&request)), OwnStanding::Absent);
        held.landed(Ok((cards.clone().into(), vec![])));
        assert_eq!(standing(&held, None), OwnStanding::Absent);
        assert_eq!(standing(&held, Some(&request)), OwnStanding::Listed);
        // Join cards carry no fingerprint, so the id alone tells this request.
        let mut other = request.clone();
        other.id = "01ARZ3NDEKTSV4RRFFQ69G5FAZ".into();
        assert_eq!(standing(&held, Some(&other)), OwnStanding::Absent);

        held.sending(&cards[0]);
        assert_eq!(standing(&held, Some(&request)), OwnStanding::Listed);
        held.answered(cards[0].clone(), Answer::Refused("no".into()));
        assert_eq!(standing(&held, Some(&request)), OwnStanding::Listed);
        held.answered(cards[0].clone(), Answer::Taken(Decision::Approve));
        assert_eq!(standing(&held, Some(&request)), OwnStanding::Approved);
        held.landed(Ok((vec![cards[1].clone()].into(), vec![])));
        assert_eq!(
            standing(&held, Some(&request)),
            OwnStanding::Approved,
            "the approval outlives its card until the account library catches up"
        );
        held.answered(cards[0].clone(), Answer::Taken(Decision::Cancel));
        assert_eq!(standing(&held, Some(&request)), OwnStanding::Absent);
    }
}
