//! The served bot-grant samples (fixtures/bot-grants-served-v1) answered
//! through the window's own grant driver, over a paired computer's recorded
//! link: the single-row proposal and the 37-row migration, each answered
//! once either way, and one edited copy of a sample for each other kind of
//! card the answer rules tell apart. What each kind offers is written down
//! here, case by case, not worked out from the rules under test.
//!
//! Every count is taken where it happens: answers and every other write at
//! the link, the key store's checks of the person at the key store, and
//! spent presses at the input gate.

use alfonso_core::grant_review::edit_fixture;
use rune::{Key, PhysicalKeyCode};
use serde::Deserialize;
use serde_json::value::RawValue;
use subc_client_rs::{AppConfirmAction, AppConfirmTargets};

use super::signing::prompt;
use super::*;
use crate::panes::permissions::tests::hardware_key;

/// The served samples, as their producer wrote them.
const SUITE: &str = include_str!("../../../../../../fixtures/bot-grants-served-v1/cases.json");

const FEATURES: [&str; 2] = ["grant-card", "grant-card-groups"];

/// What a read of a permission card declares, whatever the card needs.
const READ_FEATURES: [&str; 6] = [
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-batch",
    "grant-card-alternatives",
    "served-time",
];

#[derive(Deserialize)]
struct Suite<'a> {
    #[serde(borrow)]
    cases: Vec<RawCase<'a>>,
}

#[derive(Deserialize)]
struct RawCase<'a> {
    #[serde(borrow)]
    paired_desktop_list: RawReply<'a>,
}

#[derive(Deserialize)]
struct RawReply<'a> {
    #[serde(borrow)]
    reply: &'a RawValue,
}

/// One of the two served card cases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Case {
    /// The single-row `use` card on one computer.
    Proposal,
    /// The 37-row `keep_existing` card on two computers.
    Migration,
}

impl Case {
    fn index(self) -> usize {
        match self {
            Self::Proposal => 0,
            Self::Migration => 1,
        }
    }

    /// Everything the producer recorded for this case.
    pub(super) fn recorded(self) -> Value {
        let mut suite: Value = serde_json::from_str(SUITE).unwrap();
        let case = suite["cases"][self.index()].take();
        assert_eq!(
            case["case"],
            match self {
                Self::Proposal => "proposal",
                Self::Migration => "migration",
            }
        );
        case
    }

    /// The paired desktop's recorded list reply, byte for byte.
    pub(super) fn list_body(self) -> Vec<u8> {
        let suite: Suite<'static> = serde_json::from_str(SUITE).unwrap();
        suite.cases[self.index()]
            .paired_desktop_list
            .reply
            .get()
            .as_bytes()
            .to_vec()
    }

    /// The one pending record that list holds.
    pub(super) fn record(self) -> Value {
        let mut case = self.recorded();
        case["paired_desktop_list"]["reply"]["result"]["records"][0].take()
    }

    /// The card's answer deadline: its delivery deadline.
    pub(super) fn deadline(self) -> i64 {
        self.record()["expiresAtMs"].as_i64().unwrap()
    }

    /// When the window's clock stands for this case: a second after the
    /// card was filed, long before any of its deadlines.
    pub(super) fn at(self) -> i64 {
        self.record()["createdAtMs"].as_i64().unwrap() + 1_000
    }

    /// What the key store asks the person to confirm for an Allow: the
    /// card's computers by the names it shows, and its question with the
    /// number of permissions reviewed.
    fn confirmation(self) -> AppConfirmAction {
        let (names, summary) = match self {
            Self::Proposal => (
                vec!["Unknown computer ‹00000000›"],
                "Allow this access? (1 permission)",
            ),
            Self::Migration => (
                vec!["Unknown computer ‹10000000›", "Unknown computer ‹20000000›"],
                "Keep what your bots can do today? (37 permissions)",
            ),
        };
        AppConfirmAction::ApproveGrant {
            targets: AppConfirmTargets::Names(names.into_iter().map(Into::into).collect()),
            summary: summary.into(),
        }
    }
}

/// A list reply holding `record` alone.
pub(in super::super) fn list_of(record: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {"records": [record]}})).unwrap()
}

/// Shows the pending list reply `body` as read over the current route to
/// `origin` (a paired computer, or this computer for None), as the pending
/// list reader applies a reply. Gives the id of the one card it holds.
pub(super) fn list_reply(s: &mut App, origin: Option<&str>, body: &[u8]) -> String {
    apply_list(s, origin, body);
    let listed: Value = serde_json::from_slice(body).unwrap();
    let id = listed["result"]["records"][0]["elicitationId"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(s.data.approvals.computer_of(&id), origin);
    id
}

/// Applies the pending list reply `body` as read over the current route to
/// `origin`. Whether it changed what is shown.
pub(in super::super) fn apply_list(s: &mut App, origin: Option<&str>, body: &[u8]) -> bool {
    let data = &mut s.data;
    let keys = &data.approval_keys;
    let device = keys.current_device();
    let routes = s.live.as_ref().unwrap().routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    let route = match origin {
        Some(computer) => routes.paired(computer),
        None => routes.here(),
    }
    .expect("a current route for the listing");
    let conn = route.conn().unwrap();
    let start = data
        .approvals
        .begin_read(&route, conn, ReadKind::List, &routes, &keys.registration)
        .unwrap();
    let parsed = start.parse_list(&[body]).unwrap();
    let changed = data
        .approvals
        .apply_observed(&route, conn, start, parsed, &routes, &keys.registration)
        .expect("the reply counts");
    sync_asks(s);
    changed
}

/// Gives the first window a gate that has been active and unmoved for the
/// dwell under the window's own number, as a person's would be.
pub(super) fn settle_gate(w: &mut Window) {
    w.rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::default();
        crate::gate::focus(s, true, tx);
    });
    w.rt.frame(DWELL.as_secs_f64() + 0.1);
    w.rt.frame(0.);
}

/// A window whose clock stands at `at`, reviewing the card the list reply
/// `body` holds, filed on paired computer A.
pub(super) fn review_of(at: i64, body: &[u8]) -> (Window, Arc<Recorder>, String) {
    let (mut w, a, _) = Window::paired(false);
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(at));
    let mut id = String::new();
    w.rt.update(|s, _| id = list_reply(s, Some(A), body));
    w.open(&id);
    settle_gate(&mut w);
    (w, a, id)
}

/// The filing computer's reply once this desktop's `choice` is final there.
pub(super) fn answered_here(record: &Value, choice: &str, at: i64) -> Vec<u8> {
    let mut record = record.clone();
    record["state"] = json!("answered");
    record["answeredChoiceId"] = json!(choice);
    record["answeredAtMs"] = json!(at);
    record["answeredDevice"] = json!(TEST_DEVICE_FINGERPRINT);
    serde_json::to_vec(&json!({
        "result": {"ok": true, "alreadyAnswered": false, "elicitation": record}
    }))
    .unwrap()
}

/// Every write the link was asked for, by method.
pub(super) fn writes(link: &Recorder) -> Vec<String> {
    link.asked()
        .into_iter()
        .filter(|call| call.write)
        .map(|call| call.method)
        .collect()
}

pub(super) fn decline_of(id: &str) -> Value {
    json!({"elicitationId": id, "choiceId": "decline", "clientFeatures": FEATURES})
}

/// Draws frames until the review closes, as an answer this desktop sent
/// and the filing computer accepted closes it, and says what the review
/// draws if it never does.
#[track_caller]
pub(super) fn closes(w: &mut Window, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while opened_serial(w.state()) != 0 {
        assert!(
            Instant::now() < deadline,
            "{what}: the review never closed; it draws {:?} with the footer {:?}",
            drawn(w.state()),
            status(w)
        );
        w.rt.frame(0.);
        thread::sleep(Duration::from_millis(2));
    }
}

/// Draws frames until the review's footer is `want`, and says what the
/// review draws if it never is.
#[track_caller]
pub(super) fn shows_status(w: &mut Window, what: &str, want: Status) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while drawn(w.state()).is_none_or(|d| d.status != Some(want)) {
        assert!(
            Instant::now() < deadline,
            "{what}: never {want:?}; the review draws {:?}, open as {}",
            drawn(w.state()),
            opened_serial(w.state())
        );
        w.rt.frame(0.);
        thread::sleep(Duration::from_millis(2));
    }
}

/// Draws frames for a while, so anything the window would do by itself
/// has been done.
pub(super) fn idle(w: &mut Window) {
    for _ in 0..20 {
        w.rt.frame(0.);
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn each_served_card_answers_once_to_its_filing_computer_either_way() {
    for case in [Case::Proposal, Case::Migration] {
        for allow in [true, false] {
            let what = format!("{case:?}, {}", if allow { "Allow" } else { "Decline" });
            let (mut w, a, id) = review_of(case.at(), &case.list_body());
            w.until(&what, |s| {
                drawn(s).is_some_and(|drawn| drawn.allow.is_some() && drawn.decline.is_some())
            });
            w.rt.frame(0.);
            assert!(answers(&a).is_empty(), "{what}: showing sends nothing");
            assert_eq!(w.state().data.approvals.cards[&id].state, "pending");
            let prompt = prompt(&mut w);
            let _ = crate::gate::take_authorized();
            let choice = if allow { "approve" } else { "decline" };
            a.reply_when(
                ANSWER,
                json!({}),
                answered_here(&case.record(), choice, case.at()),
            );
            if allow {
                read(&mut w);
            }
            press(
                &mut w,
                if allow {
                    "permission-answer-1"
                } else {
                    "permission-answer-2"
                },
            );
            if allow {
                w.until("the key store’s check", |_| prompt.asked() == 1);
                prompt.answer(alfonso_approval_key::CheckOutcome::Approved);
            }
            closes(&mut w, "the accepted answer closes the review");
            assert!(
                !w.state().data.approvals.cards.contains_key(&id),
                "{what}: still listed after acceptance without a watch"
            );
            idle(&mut w);

            let sent = answers(&a);
            let [answer] = &sent[..] else {
                panic!("{what}: one answer, not {sent:?}")
            };
            let mut unsigned = answer.clone();
            let signature = unsigned.as_object_mut().unwrap().remove("grantSignature");
            if allow {
                // The recorded answer from the producer, less its signature,
                // which the test signer made and this desktop's key never
                // could.
                let mut recorded = case.recorded()["approve"]["params"].take();
                let recorded_signature = recorded
                    .as_object_mut()
                    .unwrap()
                    .remove("grantSignature")
                    .unwrap();
                assert_eq!(unsigned, recorded, "{what}");
                let signature = signature.expect("a signed Allow");
                let fields = |v: &Value| {
                    let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
                    keys.sort();
                    keys
                };
                assert_eq!(fields(&signature), fields(&recorded_signature), "{what}");
                assert_eq!(signature["signer"], w.approval.as_str(), "{what}");
                let bytes = base64::Engine::decode(
                    &base64::engine::general_purpose::URL_SAFE_NO_PAD,
                    signature["signature_b64url"].as_str().unwrap(),
                )
                .unwrap();
                assert_eq!(bytes.first(), Some(&0x30), "{what}: a DER signature");
                assert_eq!(prompt.actions(), vec![case.confirmation()], "{what}");
            } else {
                assert!(signature.is_none(), "{what}");
                assert_eq!(unsigned, decline_of(&id), "{what}");
                assert_eq!(prompt.asked(), 0, "{what}: Decline asks no one");
            }
            assert_eq!(writes(&a), [ANSWER], "{what}: the one write");
            assert_eq!(
                crate::gate::take_authorized().len(),
                1,
                "{what}: one press spent"
            );
        }
    }
}

/// The served review of 37 permissions goes on below the edge. Its Allow takes
/// neither the pointer nor a press that still reaches the driver, asks nobody
/// and sends nothing before the review's end was in sight; its number key reads
/// on until then. After that one press asks the person.
#[test]
fn a_long_review_is_allowed_only_after_its_end_was_in_sight() {
    use crate::gate::take_authorized;
    use crate::source::approval_key::grant::GrantPress;
    use crate::source::screen_reader::perform_grant;
    use alfonso_core::gate::Press;
    use alfonso_core::panes::ask_dialog::approval::sight::READ_FIRST;

    const ALLOW: &str = "permission-answer-1";
    let label = |w: &Window| {
        let row = w.rt.elements().into_iter();
        let mut row = row.filter(|e| !e.exiting && e.key.as_deref() == Some(ALLOW));
        row.next()
            .and_then(|row| row.label)
            .expect("Allow is drawn")
    };
    let case = Case::Migration;
    for size in [(1280., 820.), (1000., 620.)] {
        let (mut w, a, _) = review_of(case.at(), &case.list_body());
        w.rt.set_viewport(size, 1.);
        w.until("both answers", |s| {
            drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
        });
        idle(&mut w);
        // The new size has the gate wait again. It has to take presses here, or
        // it would refuse them whatever was in sight.
        settle_gate(&mut w);
        let prompt = prompt(&mut w);
        let _ = take_authorized();
        let nothing = |w: &mut Window, what: &str| {
            idle(w);
            assert_eq!(prompt.asked(), 0, "{size:?}, {what}: nobody is asked");
            assert!(answers(&a).is_empty(), "{size:?}, {what}: nothing is sent");
            assert!(take_authorized().is_empty(), "{size:?}, {what}");
        };
        assert!(label(&w).ends_with(READ_FIRST), "{}", label(&w));
        press(&mut w, ALLOW);
        nothing(&mut w, "a click");
        for press in [Press::Direct, Press::Assistive] {
            w.rt.update(move |s, tx| {
                let binding = drawn(s).and_then(|drawn| drawn.allow).unwrap();
                let window = s.windows.number(s.windows.first_id());
                perform_grant(s, tx, press, GrantPress { window, binding });
            });
            nothing(&mut w, &format!("{press:?}"));
        }
        let mut pages = 0;
        while label(&w).ends_with(READ_FIRST) {
            super::keys::physical_number(&mut w, '1');
            nothing(&mut w, "its key");
            pages += 1;
            assert!(pages < 60, "{size:?}: the end never came into sight");
        }
        assert!(pages > 1, "{size:?}: read page by page");
        super::keys::physical_number(&mut w, '1');
        w.until("the key store’s check", |_| prompt.asked() == 1);
        prompt.answer(alfonso_approval_key::CheckOutcome::CancelledOrDeclined);
        idle(&mut w);
        assert!(answers(&a).is_empty(), "{size:?}");
    }
}

/// What a kind of card offers to answer with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Offers {
    /// Allow and Decline.
    Both,
    /// Decline alone, with "Approval isn't available.".
    DeclineOnly,
    /// Neither.
    Nothing,
}

/// One kind of card: a served sample, perhaps edited, whether the window's
/// clock has passed the card's deadline once it is open, and what the card
/// offers, written down by hand.
struct Kind {
    name: &'static str,
    case: Case,
    edit: fn(&mut Value),
    expired: bool,
    offers: Offers,
}

fn unedited(_: &mut Value) {}

fn another_name_source(record: &mut Value) {
    record["grant"]["card"]["rows"][0]["holder"]["name_source"] = json!("another");
}

fn changed_title(record: &mut Value) {
    record["grant"]["card"]["title"] = json!("Changed title");
}

pub(super) fn unknown_payload(record: &mut Value) {
    edit_fixture(record, |payload, _, _| {
        payload["kind"] = json!("grant-payload/v99")
    });
}

pub(super) fn unreadable_record(record: &mut Value) {
    record["grant"]["record_b64url"] = json!("broken!");
}

/// A second row, for a computer rather than a bot, beside the bot's row:
/// a payload the rules never answer.
fn mixed(record: &mut Value) {
    edit_fixture(record, |payload, card, _| {
        let mut row = payload["rows"][0].clone();
        row["holder"] = json!({"kind": "computer"});
        payload["rows"].as_array_mut().unwrap().push(row);
        let served = card["rows"][0].clone();
        card["rows"].as_array_mut().unwrap().push(served);
    });
}

fn mixed_with_another_name_source(record: &mut Value) {
    mixed(record);
    another_name_source(record);
}

fn computer_holder(record: &mut Value) {
    edit_fixture(record, |payload, _, _| {
        payload["rows"][0]["holder"] = json!({"kind": "computer"})
    });
}

fn install(record: &mut Value) {
    edit_fixture(record, |payload, _, _| {
        payload["decision"] = json!("install")
    });
}

fn another_requester(record: &mut Value) {
    record["requesterLabel"] = json!("reserved:plexus");
}

fn kinds() -> Vec<Kind> {
    let kind = |name: &'static str, edit: fn(&mut Value), offers: Offers| Kind {
        name,
        case: Case::Proposal,
        edit,
        expired: false,
        offers,
    };
    vec![
        kind("proposal", unedited, Offers::Both),
        Kind {
            name: "migration",
            case: Case::Migration,
            edit: unedited,
            expired: false,
            offers: Offers::Both,
        },
        // Only the ID says whose a permission is, so a name is shown whatever
        // source gave it.
        kind(
            "a name from a source this version doesn’t know",
            another_name_source,
            Offers::Both,
        ),
        kind(
            "a card that the service words in another way",
            changed_title,
            Offers::Both,
        ),
        kind(
            "an unknown payload kind",
            unknown_payload,
            Offers::DeclineOnly,
        ),
        kind(
            "an unreadable record",
            unreadable_record,
            Offers::DeclineOnly,
        ),
        kind("a mixed payload", mixed, Offers::Nothing),
        kind(
            "a mixed payload with a name from another source",
            mixed_with_another_name_source,
            Offers::Nothing,
        ),
        kind(
            "a computer’s own permission",
            computer_holder,
            Offers::Nothing,
        ),
        kind("an installation", install, Offers::Nothing),
        kind("another requester", another_requester, Offers::Nothing),
        Kind {
            name: "past its deadline",
            case: Case::Proposal,
            edit: unedited,
            expired: true,
            offers: Offers::Nothing,
        },
    ]
}

/// Whether the filing computer's reply to a Decline, which echoes the card
/// as it was served, shows the rules that this desktop's answer was taken,
/// written down for each card with Decline alone. A card whose record
/// can't be read isn't matched to that reply, so its answer is followed by
/// the one card read it gets by itself, as any answer whose fate is
/// unknown is.
fn reply_shows_the_decline(kind: &str) -> bool {
    kind != "an unreadable record"
}

/// What the review draws once it has settled: Decline comes at once, and
/// both answers once this computer's registration is proven. A card with
/// no review never has that proven for it, so it is given frames enough
/// for anything it would draw.
fn settled_offer(w: &mut Window, expected: Offers) -> Option<Drawn> {
    let both = |s: &App| drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some());
    match expected {
        Offers::Both => w.until("both answers", both),
        Offers::DeclineOnly => {
            w.until("Decline", |s| drawn(s).is_some_and(|d| d.decline.is_some()));
        }
        Offers::Nothing => {}
    }
    idle(w);
    idle(w);
    drawn(w.state())
}

#[test]
fn each_kind_of_card_offers_what_is_written_for_it_and_sends_only_that() {
    for kind in kinds() {
        let name = kind.name;
        let mut record = kind.case.record();
        (kind.edit)(&mut record);
        let at = kind.case.at();
        let (mut w, a, id) = review_of(at, &list_of(&record));
        let at = if kind.expired {
            // The clock passes the deadline with the review open. Touching
            // the list stands for any later arrival that has the driver
            // look again.
            let deadline = kind.case.deadline();
            w.rt.update(|s, _| {
                s.test_clock.as_ref().unwrap().set(deadline);
                Shown::touch(&s.data.approvals);
            });
            deadline
        } else {
            at
        };
        let prompt = prompt(&mut w);
        let found = settled_offer(&mut w, kind.offers);
        w.rt.frame(0.);
        let rows = (
            rect_of(&w.rt, "permission-answer-1").is_some(),
            rect_of(&w.rt, "permission-answer-2").is_some(),
        );
        let offered = match found
            .as_ref()
            .map(|d| (d.allow.is_some(), d.decline.is_some()))
        {
            Some((true, true)) => Offers::Both,
            Some((false, true)) => Offers::DeclineOnly,
            None | Some((false, false)) => Offers::Nothing,
            Some((true, false)) => panic!("{name}: Allow without Decline"),
        };
        assert_eq!(offered, kind.offers, "{name}");
        let _ = crate::gate::take_authorized();
        match kind.offers {
            Offers::Both => assert_eq!(rows, (true, true), "{name}"),
            Offers::DeclineOnly => {
                assert_eq!(rows, (false, true), "{name}");
                assert_eq!(
                    status(&w).as_deref(),
                    Some(Status::DeclineOnly.words()),
                    "{name}"
                );
                // Allow's key does nothing on a card with no Allow.
                hardware_key(&mut w.rt, Key::Text("1".into()), PhysicalKeyCode::Digit1);
                idle(&mut w);
                assert!(writes(&a).is_empty(), "{name}");
                a.reply_when(ANSWER, json!({}), answered_here(&record, "decline", at));
                press(&mut w, "permission-answer-2");
                if reply_shows_the_decline(name) {
                    closes(&mut w, name);
                } else {
                    // With no card read answered, the answer stays
                    // unconfirmed after the one read it gets by itself.
                    shows_status(&mut w, name, Status::Unconfirmed);
                    assert_eq!(
                        super::lost::gets(&a),
                        [json!({"elicitationId": id, "clientFeatures": READ_FEATURES})],
                        "{name}"
                    );
                }
                idle(&mut w);
                assert_eq!(answers(&a), [decline_of(&id)], "{name}");
                assert_eq!(writes(&a), [ANSWER], "{name}");
                assert_eq!(crate::gate::take_authorized().len(), 1, "{name}");
            }
            Offers::Nothing => {
                assert_eq!(rows, (false, false), "{name}");
                for (key, code) in [
                    ("1", PhysicalKeyCode::Digit1),
                    ("2", PhysicalKeyCode::Digit2),
                ] {
                    hardware_key(&mut w.rt, Key::Text(key.into()), code);
                }
                idle(&mut w);
                assert!(writes(&a).is_empty(), "{name}: nothing sent");
                assert!(crate::gate::take_authorized().is_empty(), "{name}");
            }
        }
        assert_eq!(prompt.asked(), 0, "{name}: no signature asked");
    }
}

/// The served migration on this computer's own list, answered over the
/// offline daemon's connection. The daemon writes the answer down and
/// loses its reply, so the answer may have arrived; the one card read that
/// follows by itself finds this computer's answer final.
#[test]
fn the_served_migration_on_this_computers_own_list_answers_once_either_way() {
    let case = Case::Migration;
    for allow in [true, false] {
        let what = if allow { "Allow" } else { "Decline" };
        let choice = if allow { "approve" } else { "decline" };
        let mut answered = case.record();
        answered["state"] = json!("answered");
        answered["answeredChoiceId"] = json!(choice);
        answered["answeredAtMs"] = json!(case.at());
        answered["answeredSurface"] = json!("operator_app");
        let runtime = daemon_runtime();
        let mut w = Window::new();
        let daemon = StatusService::with_gets(
            &runtime,
            json!({"registered": true, "fingerprint": w.approval, "registered_at_ms": 100}),
            vec![Some(
                serde_json::to_vec(&json!({"result": answered})).unwrap(),
            )],
        );
        let epoch = daemon.consumer.current_epoch();
        w.rt.update(|s, _| {
            install_local(s, &daemon);
            report(s, epoch);
        });
        w.await_proof(None);
        w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(case.at()));
        let mut id = String::new();
        w.rt.update(|s, _| id = list_reply(s, None, &case.list_body()));
        w.open(&id);
        settle_gate(&mut w);
        w.until(what, |s| {
            drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
        });
        let prompt = prompt(&mut w);
        let _ = crate::gate::take_authorized();
        if allow {
            read(&mut w);
        }
        press(
            &mut w,
            if allow {
                "permission-answer-1"
            } else {
                "permission-answer-2"
            },
        );
        if allow {
            w.until("the key store’s check", |_| prompt.asked() == 1);
            prompt.answer(alfonso_approval_key::CheckOutcome::Approved);
        }
        let deadline = Instant::now() + Duration::from_secs(8);
        while daemon.asked(ANSWER) == 0 {
            assert!(Instant::now() < deadline, "{what}: the answer never went");
            w.rt.frame(0.);
            thread::sleep(Duration::from_millis(2));
        }
        daemon.lose_answer();
        w.until("the answer settled by its one card read", |s| {
            s.data.approval_keys.grant_phase(HERE, &id)
                == Some(alfonso_core::grant_approval::SlotPhase::Settled)
        });
        idle(&mut w);

        let sent = daemon.params(ANSWER);
        let [answer] = &sent[..] else {
            panic!("{what}: one answer, not {sent:?}")
        };
        let mut unsigned = answer.clone();
        let signature = unsigned.as_object_mut().unwrap().remove("grantSignature");
        if allow {
            let mut recorded = case.recorded()["approve"]["params"].take();
            recorded.as_object_mut().unwrap().remove("grantSignature");
            assert_eq!(unsigned, recorded, "{what}");
            assert_eq!(
                signature.expect("a signed Allow")["signer"],
                w.approval.as_str(),
                "{what}"
            );
            assert_eq!(prompt.actions(), vec![case.confirmation()], "{what}");
        } else {
            assert!(signature.is_none(), "{what}");
            assert_eq!(unsigned, decline_of(&id), "{what}");
            assert_eq!(prompt.asked(), 0, "{what}");
        }
        let mut read = case.recorded()["local_desktop_get"]["params"].take();
        read["clientFeatures"] = json!(READ_FEATURES);
        assert_eq!(
            daemon.params("consent.get"),
            vec![read],
            "{what}: the one card read, as the local desktop's recorded read"
        );
        let operations = daemon.operations();
        let consent: Vec<_> = operations
            .iter()
            .filter(|op| op.starts_with("consent."))
            .collect();
        assert_eq!(consent, [ANSWER, "consent.get"], "{what}");
        assert!(
            operations.iter().all(|op| matches!(
                op.as_str(),
                LOCAL
                    | ANSWER
                    | "consent.get"
                    | "route.open"
                    | "server.describe"
                    | DEVICES
                    | COMPUTERS
            )),
            "{what}: unexpected local operations: {operations:?}"
        );
        assert_eq!(
            crate::gate::take_authorized().len(),
            1,
            "{what}: one press spent"
        );
    }
}
