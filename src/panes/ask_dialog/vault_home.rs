//! Reads the local vault once per open card; a late reply cannot prove a later opening.
//!
//! A fleet card on this computer's own list also takes its Allow's
//! authority from that read ([`fleet_review`]), but only from a read
//! answered over the connection that is current now: a reply that crossed
//! a reconnect, or a read from before one, proves nothing, and the card is
//! asked about again on the new connection.

use alfonso_core::fleet_secret_card::local::{self, Facts, Review, Serving};
use alfonso_core::fleet_secret_card::{Refusal, Route, allow_eligibility};
use alfonso_core::wire::vault_approval::Authority;
use alfonso_core::wire::vault_cards::home::Home;

use super::{Dialog, Opened, sender};
use crate::source::VaultHomeReply;
use crate::state::{App, Which};

pub(super) enum Read {
    Due,
    Asked(u64),
    Settled(Option<Home>),
}

impl Read {
    pub(super) fn proves(&self, computer: Option<&str>) -> bool {
        matches!(self, Self::Settled(Some(home)) if home.proves(computer))
    }

    /// What the vault says about approvals from this computer: unknown
    /// until it answers, and when its answer was refused or unreadable.
    pub(super) fn authority(&self) -> &Authority {
        match self {
            Self::Settled(Some(home)) => home.authority(),
            _ => &Authority::Unknown,
        }
    }

    /// What the vault said about its home, once it has answered: `None`
    /// inside when its reply was refused or unreadable.
    pub(super) fn settled(&self) -> Option<Option<&Home>> {
        match self {
            Self::Settled(home) => Some(home.as_ref()),
            _ => None,
        }
    }

    pub(super) fn remote_home(&self, expected: Option<&str>) -> Option<Option<&str>> {
        match self {
            Self::Settled(Some(home))
                if !matches!(home.authority(), Authority::Unknown | Authority::Unreadable)
                    && !home.proves(expected) =>
            {
                Some(home.member())
            }
            _ => None,
        }
    }

    /// Whether this computer can approve: only once the vault answered that
    /// it asks the person here to confirm, and that it is the one `expected`.
    pub(super) fn allows(&self, expected: Option<&str>) -> bool {
        self.authority().confirms() && self.remote_home(expected).is_none()
    }
}

/// Which connection to this computer an opening's home read went over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Over {
    /// The connection's epoch when the read was asked for.
    asked: Option<u64>,
    /// The epoch the settled answer holds for, and that read's serial;
    /// none when the connection changed while the read was on its way.
    settled: Option<(u64, u64)>,
}

/// The current connection's epoch, none while there is no connection.
fn current_epoch(s: &App) -> Option<u64> {
    s.data.sign_ins_transport_epoch.filter(|epoch| *epoch != 0)
}

/// The home `opened` read over the connection at `epoch`, with its read's
/// serial: none before it answered there, or when it answered over another.
fn current_home(opened: &Opened, epoch: Option<u64>) -> Option<(&Home, u64)> {
    match (&opened.vault_home, opened.home_over.settled) {
        (Read::Settled(Some(home)), Some((at, serial))) if Some(at) == epoch => {
            Some((home, serial))
        }
        _ => None,
    }
}

/// A fleet card keeps its Allow in place only for reads due on this
/// connection. An old answer or a window that cannot read can't prove it.
pub(super) fn fleet_read_pending(
    s: &App,
    which: crate::state::WindowId,
    opened: &Opened,
    refusal: Refusal,
) -> bool {
    let Some(epoch) = current_epoch(s) else {
        return false;
    };
    if s.sample() || s.windows.get(which).gate.looks_only() {
        return false;
    }
    let home_pending = if opened.home_over.asked == Some(epoch) {
        matches!(opened.vault_home, Read::Asked(_))
    } else {
        #[cfg(test)]
        let test_read = s.panes.ask_dialog.vault_home_read.is_some();
        #[cfg(not(test))]
        let test_read = false;
        test_read || s.live.as_ref().is_some_and(|live| live.has_consumer())
    };
    if refusal == Refusal::Home {
        return home_pending;
    }
    if refusal != Refusal::Machine || !s.data.approval_keys.local_description_pending(epoch) {
        return false;
    }
    // A description still due can't repair a filing that has no usable
    // machine or a home that has already refused to confirm for its member.
    s.data.approvals.cards.get(&opened.id).is_some_and(|card| {
        allow_eligibility(card, Route::Local).is_ok_and(|fleet| {
            home_pending
                || current_home(opened, Some(epoch)).is_some_and(|(home, _)| {
                    local::home_confirms(home, &fleet.item.decoded.member_id)
                })
        })
    })
}

/// Whether `opened` holds a fleet card from this computer's own list, the
/// only list whose fleet cards this computer's vault is asked about.
fn local_fleet(s: &App, opened: &Opened) -> bool {
    let approvals = &s.data.approvals;
    approvals
        .cards
        .get(&opened.id)
        .is_some_and(|card| card.fleet.is_some() && approvals.computer_of(&card.id).is_none())
}

/// The Allow the fleet card open in `opened` may take on this computer's
/// list at `now_ms`, from what the app trusts now: the card as the list
/// holds it, the round the dialog opened on, this computer's machine id on
/// the current connection (from its own description, never from the
/// card), whether a paired computer names that same id, this opening's
/// home read over the current connection, and the duration picked. Where
/// each was observed goes with it ([`Serving`]), so a press acts only on
/// what was drawn under the same.
pub(super) fn fleet_review(s: &App, opened: &Opened, now_ms: i64) -> Result<Review, Refusal> {
    let card = s
        .data
        .approvals
        .cards
        .get(&opened.id)
        .filter(|_| local_fleet(s, opened))
        .ok_or(Refusal::Unreadable)?;
    if opened.closed.is_some() || opened.approval_round != Some(card.round) {
        return Err(Refusal::Unreadable);
    }
    if super::send::answered_by_record(s, card) {
        return Err(Refusal::Unserved);
    }
    let epoch = current_epoch(s);
    // Only a watch delivery over the current connection makes the card
    // something an Allow may act on; a card kept shown from before a
    // reconnect or a lost watch is not.
    if epoch.is_none() || s.data.approvals.fleet_served(&card.id) != epoch {
        return Err(Refusal::Unserved);
    }
    let machine = s.data.approval_keys.local_machine(epoch);
    let collides = machine.is_some_and(|machine| {
        s.data
            .links
            .paired_entries()
            .iter()
            .any(|entry| entry.box_id == Some(machine))
    });
    let home = current_home(opened, epoch);
    let facts = Facts {
        machine,
        collides,
        home: home.map(|(home, _)| home),
        duration: opened.vault.picked_at(opened.taken.vault.as_ref(), now_ms),
        serving: Serving {
            epoch: epoch.unwrap_or_default(),
            list: crate::shown::Shown::version(&s.data.approvals),
            home: home.map_or(0, |(_, serial)| serial),
        },
    };
    local::review(card, &facts, now_ms)
}

/// M as the app trusts it now: this computer's machine id on the current
/// connection, from its own description, when no paired computer names it
/// too; none otherwise. A fleet Decline pressed without it is held against
/// every M ([`local::AttemptKey::decline`]).
pub(super) fn trusted_machine(s: &App) -> Option<&str> {
    s.data
        .approval_keys
        .local_machine(current_epoch(s))
        .filter(|machine| {
            !s.data
                .links
                .paired_entries()
                .iter()
                .any(|entry| entry.box_id == Some(*machine))
        })
}

/// A picture's stand-in for the vault's answer about its home, given over the
/// connection at `epoch`.
pub(super) fn picture(opened: &mut Opened, epoch: u64, home: Option<Home>) {
    opened.vault_home = Read::Settled(home);
    opened.home_over = Over {
        asked: Some(epoch),
        settled: Some((epoch, 1)),
    };
}

/// The machine id of the computer whose list holds card `id`, as the app
/// knows it from that computer and never from the card; none while it doesn't.
pub(super) fn holder<'a>(s: &'a App, id: &str) -> Option<&'a str> {
    let Some(computer) = s.data.approvals.computer_of(id) else {
        return trusted_machine(s);
    };
    let entries = s.data.links.paired_entries();
    let mut entries = entries.iter().filter(|one| one.fingerprint == computer);
    entries.next()?.box_id
}

#[cfg(test)]
pub(super) type TestRead = Box<dyn FnMut(u64) -> Option<VaultHomeReply>>;

#[cfg(all(test, tests_in = "ask_dialog"))]
mod fleet_tests;

pub(super) fn poll(s: &mut App, which: impl Which) -> bool {
    let mut changed = false;
    if !s.data.vault_home_replies.is_empty() {
        // Each reply goes to the window whose ask dialog asked for it.
        for reply in std::mem::take(&mut *s.data.vault_home_replies) {
            changed |= land(s, reply);
        }
    }
    if s.sample() || s.windows.get(which).gate.looks_only() {
        return changed;
    }
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return changed;
    };
    // A fleet card on this computer's list is asked about again on a new
    // connection: its Allow trusts only an answer given over the current one.
    let again = alfonso_core::fleet_secret_card::allow_enabled()
        && current_epoch(s).is_some_and(|epoch| opened.home_over.asked != Some(epoch))
        && local_fleet(s, opened);
    if !(matches!(opened.vault_home, Read::Due) || again)
        || !s.data.approvals.cards.get(&opened.id).is_some_and(|card| {
            (card.kind == alfonso_core::vault_access_view::KIND
                || card.vault.as_ref().is_some_and(Result::is_ok))
                && card.state == "pending"
                // This computer's vault says nothing about a fleet card a
                // paired computer's list holds: that card is never asked
                // about here, readable or not.
                && !(card.fleet.is_some() && s.data.approvals.computer_of(&card.id).is_some())
        })
    {
        return changed;
    }
    let serial = s.panes.ask_dialog.next_vault_home + 1;
    #[cfg(test)]
    if let Some(read) = &mut s.panes.ask_dialog.vault_home_read {
        let reply = read(serial);
        asked(s, which, serial);
        return changed | reply.is_some_and(|reply| land(s, reply));
    }
    if s.live
        .as_ref()
        .is_some_and(|live| live.read_vault_home(serial))
    {
        asked(s, which, serial);
    }
    changed
}

fn asked(s: &mut App, which: impl Which, serial: u64) {
    s.panes.ask_dialog.next_vault_home = serial;
    let epoch = current_epoch(s);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened.vault_home = Read::Asked(serial);
        opened.home_over = Over {
            asked: epoch,
            settled: None,
        };
    }
}

fn land(s: &mut App, reply: VaultHomeReply) -> bool {
    let epoch = current_epoch(s);
    let asked = |opened: &Opened| matches!(opened.vault_home, Read::Asked(serial) if serial == reply.serial);
    if let Some((window, id)) =
        sender::find(s, asked).map(|(window, opened)| (window, opened.id.clone()))
        && let Some(opened) = sender::in_window_mut(&mut s.windows, window, &id)
    {
        opened.vault_home = Read::Settled(reply.home);
        // Only an answer that came back on the connection it was asked on
        // holds for that connection.
        opened.home_over.settled = opened
            .home_over
            .asked
            .filter(|asked| Some(*asked) == epoch)
            .map(|asked| (asked, reply.serial));
        return true;
    }
    false
}

#[cfg(test)]
fn assert_quiet_allow(rt: &mut rune::Runtime<App>, digit: &str, why: &str) {
    use rune::accesskit::Action;
    use rune::{Key, KeyEvent, Mods};

    use crate::screen_tests::{click, settle};

    let key = format!("option-{digit}");
    let row = rt
        .elements()
        .into_iter()
        .find(|row| !row.exiting && row.key.as_deref() == Some(&key))
        .unwrap_or_else(|| panic!("{why}: Allow missing"));
    assert!(row.disabled && !row.focusable, "{why}: Allow is enabled");
    assert!(
        row.label
            .is_some_and(|label| label.ends_with(", unavailable")),
        "{why}: Allow does not say it is unavailable"
    );
    let _ = crate::gate::take_authorized();
    for _ in 0..2 {
        click(rt, row.rect);
        settle(rt, 3);
    }
    assert!(
        crate::gate::take_authorized().is_empty(),
        "{why}: pointer press"
    );
    for (input, via) in [
        (Key::Enter, "Return"),
        (Key::Text(digit.into()), "number key"),
    ] {
        for _ in 0..2 {
            rt.key(KeyEvent {
                key: input.clone(),
                mods: Mods::default(),
            });
            settle(rt, 3);
        }
        assert!(crate::gate::take_authorized().is_empty(), "{why}: {via}");
    }
    for _ in 0..2 {
        let _ = rt.accessibility_action(&key, Action::Click, None);
        settle(rt, 3);
    }
    assert!(
        crate::gate::take_authorized().is_empty(),
        "{why}: accessibility press"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use alfonso_core::panes::ask_dialog::approval::grants::HomeApproval;
    use alfonso_core::wire::vault_cards::home;

    #[test]
    fn fleet_home_requires_desktop_authority_for_vault_cards() {
        for (declaration, allows, approval) in [
            ("", false, HomeApproval::Off),
            (",\"desktop_approval\":{}", false, HomeApproval::Off),
            (
                r#", "desktop_approval":{"mode":"development","device_fingerprint":"00000000000000000000000000000000"}"#,
                false,
                HomeApproval::Off,
            ),
            (
                r#", "desktop_approval":{"mode":"off","device_fingerprint":null}"#,
                false,
                HomeApproval::Off,
            ),
            (
                r#", "desktop_approval":{"mode":"confirm","device_fingerprint":"00000000000000000000000000000011"}"#,
                true,
                HomeApproval::Confirms,
            ),
        ] {
            let reply = format!(
                r#"{{"result":{{"mode":"fleet","home":true,"home_member_id":null{declaration}}}}}"#
            );
            let read = Read::Settled(home::decode(reply.as_bytes()));
            assert!(read.proves(None), "fleet location remains readable");
            assert_eq!(read.allows(None), allows, "{declaration}");
            assert_eq!(HomeApproval::of(read.settled()), approval, "{declaration}");
        }
    }

    #[test]
    fn fleet_home_without_desktop_authority_is_not_remote_location_evidence() {
        let body = br#"{"mode":"fleet","home":true,"home_member_id":null}"#;
        let read = Read::Settled(home::decode(body));
        let expected = Some("fed-computer:00000000000000000000000000000011");
        assert!(!read.proves(expected), "the fleet reply names no member");
        assert!(read.remote_home(expected).is_none());
        assert!(!read.allows(expected));
    }

    mod windows {
        //! A card opened in a window, its answers and this computer's vault
        //! replaced by recorders: how often the vault is asked about its
        //! home, and what each press sends.

        use std::cell::{Cell, RefCell};
        use std::rc::Rc;
        use std::sync::Arc;

        use alfonso_core::gate::Gate;
        use alfonso_core::model::Source;
        use alfonso_core::wire::consent::{self, AnswerRequest, Card, Update};
        use alfonso_core::wire::vault_approval::Authority;
        use rune::{Key, KeyEvent, Mods, Runtime};
        use serde_json::{Value, json};

        use super::{assert_quiet_allow, current_epoch};
        use crate::dialog::one_holder::By;
        use crate::panes::ask_dialog::{open, vault_access_scenes};
        use crate::screen_tests::{settle, window_of};
        use crate::state::App;

        /// A paired computer's list, as this computer holds it.
        const PAIRED: &str = "vm-fingerprint";

        fn served(text: &str) -> Value {
            let frame: Value = serde_json::from_str(text).unwrap();
            let reply = frame["reply"].get("result").unwrap_or(&frame["reply"]);
            reply
                .get("records")
                .map_or_else(|| reply.clone(), |records| records[0].clone())
        }

        fn fleet_card(text: &str) -> Card {
            let card = consent::card(&served(text)).unwrap();
            assert!(card.fleet.is_some() && matches!(card.vault, Some(Ok(_))));
            card
        }

        fn legacy_card() -> Card {
            let card = consent::card(&served(include_str!(
                "../../../fixtures/desktop-dev-cards-v1/secret-use-list.json"
            )))
            .unwrap();
            assert!(card.fleet.is_none() && matches!(card.vault, Some(Ok(_))));
            card
        }

        /// What one window did with a card: how often it asked the vault
        /// about its home, the answers it sent to Approvals, the calls it
        /// made to the vault, and the words and keys it shows at the end.
        struct Seen {
            home_reads: usize,
            answers: Vec<Value>,
            vault_calls: usize,
            texts: Vec<String>,
            keys: Vec<String>,
        }

        impl Seen {
            fn shows(&self, words: &str) -> bool {
                self.texts.iter().any(|text| text.contains(words))
            }

            fn has(&self, key: &str) -> bool {
                self.keys.iter().any(|shown| shown == key)
            }
        }

        fn number(rt: &mut Runtime<App>, digit: &str) {
            rt.key(KeyEvent {
                key: Key::Text(digit.into()),
                mods: Mods::default(),
            });
            settle(rt, 3);
        }

        /// Opens `card`, held on `computer`'s list or this computer's,
        /// presses its first option twice by its number key, as a forced
        /// Allow, and then `then` twice.
        fn opened(card: &Card, computer: Option<&str>, then: Option<&str>) -> Seen {
            let mut presses = vec!["1", "1"];
            presses.extend(then.into_iter().flat_map(|digit| [digit, digit]));
            pressed(card, computer, &presses, |_| {}).0
        }

        /// Opens `card` after `prepare` has run on the app, and presses each
        /// of `presses` in turn by its number key. Also says whether the
        /// dialog then shows only that the card takes no answer here.
        fn pressed(
            card: &Card,
            computer: Option<&str>,
            presses: &[&str],
            prepare: impl FnOnce(&mut App) + 'static,
        ) -> (Seen, bool) {
            pressing(card, computer, presses, false, prepare)
        }

        fn pressing(
            card: &Card,
            computer: Option<&str>,
            presses: &[&str],
            description_pending: bool,
            prepare: impl FnOnce(&mut App) + 'static,
        ) -> (Seen, bool) {
            let mut rt = window_of((1728., 1080.));
            let home_reads = Rc::new(Cell::new(0));
            let answers = Rc::new(RefCell::new(Vec::<Arc<AnswerRequest>>::new()));
            // A fleet card's answers go out raw, beside the vault's calls.
            let wired = Rc::new(RefCell::new(Vec::<Value>::new()));
            let vault_calls = Rc::new(Cell::new(0));
            let replies = Rc::new(RefCell::new(Vec::new()));
            let (reads, sent, calls, fleet_sent) = (
                home_reads.clone(),
                answers.clone(),
                vault_calls.clone(),
                wired.clone(),
            );
            let (card, computer) = (card.clone(), computer.map(str::to_owned));
            let id = card.id.clone();
            rt.update(move |s, _| {
                let at = card.created_at + 60_000;
                s.test_clock = Some(Rc::new(Cell::new(at)));
                s.model.now = at;
                s.model.source = Source::Live;
                *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
                s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
                    sent.borrow_mut().push(request.clone());
                    None
                }));
                s.panes.ask_dialog.vault_home_read = Some(Box::new(move |serial| {
                    reads.set(reads.get() + 1);
                    Some(crate::source::VaultHomeReply {
                        serial,
                        home: alfonso_core::wire::vault_cards::home::decode(
                            vault_access_scenes::CONFIRMED_HOME,
                        ),
                    })
                }));
                s.panes.ask_dialog.vault_wire = Some(Rc::new(move |op, body| {
                    if op == alfonso_core::wire::Op::ConsentAnswer {
                        fleet_sent
                            .borrow_mut()
                            .push(serde_json::from_slice(&body).unwrap());
                        // Left on its way, as an ordinary answer here is.
                        let (reply, answer) = tokio::sync::oneshot::channel();
                        replies.borrow_mut().push(reply);
                        return answer;
                    }
                    calls.set(calls.get() + 1);
                    tokio::sync::oneshot::channel().1
                }));
                prepare(s);
                match &computer {
                    Some(computer) => s
                        .data
                        .approvals
                        .apply_there(computer, Update::All(vec![card])),
                    // This computer's watch serves its card over the
                    // connection the window has.
                    None => {
                        if s.data.sign_ins_transport_epoch.is_none() {
                            crate::source::connection::connection_changed(
                                &mut s.data,
                                subc_client_rs::ConnectionState::Restored { epoch: 1 },
                            );
                        }
                        let epoch = s.data.sign_ins_transport_epoch;
                        s.data
                            .approvals
                            .apply_served(None, epoch, Update::All(vec![card]))
                    }
                };
                s.model.asks = crate::source::model(&s.data, s.model.now).asks;
            });
            settle(&mut rt, 3);
            rt.update(move |s, _| assert!(open(s, By::Itself(s.windows.first_id()), &id)));
            settle(&mut rt, 3);
            if description_pending {
                let epoch = current_epoch(&rt.state).expect("the fleet card's connection");
                assert!(rt.state.data.approval_keys.local_description_pending(epoch));
                assert_quiet_allow(&mut rt, "1", "the fleet card's description is on its way");
                assert!(answers.borrow().is_empty() && wired.borrow().is_empty());
                assert_eq!(vault_calls.get(), 0);
            }
            for digit in presses {
                number(&mut rt, digit);
            }
            let no_answer = crate::screen_tests::top_of(
                &rt,
                alfonso_core::panes::ask_dialog::approval::NO_CHOICE,
            )
            .is_some();
            let shown = rt.elements().into_iter().filter(|node| !node.exiting);
            let (mut texts, mut keys) = (Vec::new(), Vec::new());
            for node in shown {
                texts.extend(node.text);
                keys.extend(node.key);
            }
            let seen = Seen {
                home_reads: home_reads.get(),
                answers: answers
                    .borrow()
                    .iter()
                    .map(|request| serde_json::from_slice(request.body()).unwrap())
                    .chain(wired.borrow().iter().cloned())
                    .collect(),
                vault_calls: vault_calls.get(),
                texts,
                keys,
            };
            (seen, no_answer)
        }

        /// A fleet card's one Decline as it goes to Approvals: the card,
        /// the choice and both fleet features.
        fn decline(id: &str) -> Value {
            json!({"method": "consent.answer", "params": {
                "choiceId": "decline",
                "clientFeatures": ["secret-use-approval", "secret-use-envelope"],
                "elicitationId": id,
            }})
        }

        /// A fleet card a paired computer holds is never asked about here,
        /// whatever is pressed on it; one this computer holds still is,
        /// once, as a legacy vault card is wherever it is held. Neither
        /// fleet card takes an Allow by any press, the switch off or on,
        /// and this computer's takes its Decline. A paired card's Decline
        /// goes over that computer's link, which this window has none of:
        /// `screen_tests::paired_reads::approvals::fleet_cards` sends it.
        #[test]
        fn a_paired_fleet_card_never_reads_this_computers_vault_home() {
            let paired = fleet_card(include_str!(
                "../../../fixtures/secret-use-fleet-statements-v1.9/v4-get.json"
            ));
            let local = fleet_card(include_str!(
                "../../../fixtures/secret-use-fleet-statements-v1.9/local-desktop-v4-get.json"
            ));
            for on in [false, true] {
                let _set = alfonso_core::fleet_secret_card::switched_for_tests(on);
                for (card, computer, reads) in [(&paired, Some(PAIRED), 0), (&local, None, 1)] {
                    let forced = opened(card, computer, None);
                    assert_eq!(forced.home_reads, reads, "{computer:?} on {on}");
                    assert!(forced.answers.is_empty(), "{computer:?}: Allow sent");
                    assert_eq!(forced.vault_calls, 0, "{computer:?}: the vault asked");
                    let declined = opened(card, computer, Some("2"));
                    assert_eq!(declined.home_reads, reads, "{computer:?} on {on}");
                    assert_eq!(declined.vault_calls, 0, "{computer:?}");
                    // This computer's card takes its one Decline here; the
                    // paired card's needs that computer's link, which this
                    // window lacks, so nothing at all is sent for it here.
                    let sent = usize::from(computer.is_none());
                    assert_eq!(declined.answers.len(), sent, "{computer:?}");
                    assert!(declined.answers.iter().all(|one| *one == decline(&card.id)));
                }
            }
            // A legacy vault card's home read is as before, on either list.
            let legacy = legacy_card();
            for computer in [None, Some(PAIRED)] {
                assert_eq!(
                    opened(&legacy, computer, None).home_reads,
                    1,
                    "{computer:?}"
                );
            }
        }

        /// The served local fleet card with its options replaced.
        fn with_options(options: Value) -> Card {
            let mut record = served(include_str!(
                "../../../fixtures/secret-use-fleet-statements-v1.9/local-desktop-v4-get.json"
            ));
            record["options"] = options;
            consent::card(&record).unwrap()
        }

        /// Through the dialog, a fleet card takes no answer kept for an
        /// earlier filing under its id and round, Allow or vault grant;
        /// with two Declines, one unlabelled, it takes none at all and says
        /// so; and its actions are bound by id and effect, so with served
        /// labels swapped the button at the first place is still Decline.
        #[test]
        fn a_fleet_card_takes_no_kept_or_ambiguous_answer_through_the_dialog() {
            use alfonso_core::panes::ask_dialog::approval::grants::VaultSelection;
            use alfonso_core::wire::vault_answer::Stopped;
            let fleet = fleet_card(include_str!(
                "../../../fixtures/secret-use-fleet-statements-v1.9/local-desktop-v4-get.json"
            ));
            // The earlier filing under the same id and round: an ordinary
            // card, whose Allow was sent and kept.
            let mut ordinary = served(include_str!(
                "../../../fixtures/desktop-dev-cards-v1/secret-use-list.json"
            ));
            ordinary.as_object_mut().unwrap().remove("secretUse");
            ordinary["kind"] = json!("consent");
            ordinary["elicitationId"] = json!(fleet.id);
            let ordinary = consent::card(&ordinary).unwrap();
            assert_eq!(
                (ordinary.id.as_str(), ordinary.round),
                (fleet.id.as_str(), fleet.round)
            );
            let kept_allow = Arc::new(AnswerRequest::new(&ordinary, "allow", Vec::new()).unwrap());
            let (seen, _) = pressed(&fleet, None, &["1", "1"], move |s| {
                let kept = &mut s.panes.ask_dialog.approval_requests;
                kept.keep(&ordinary, kept_allow).unwrap();
            });
            assert!(
                seen.answers.is_empty() && seen.vault_calls == 0,
                "a kept Allow went"
            );
            // A vault grant kept for the earlier legacy filing, its commit
            // unconfirmed or its choice unanswered. Nothing of it goes out
            // for the fleet card, its Retry is never drawn, and none of it
            // holds back the fleet card's own Decline, which is drawn and
            // goes once: what was kept stays the legacy filing's alone.
            let mut legacy = legacy_card();
            legacy.id.clone_from(&fleet.id);
            for stopped in [
                Stopped::Unconfirmed,
                Stopped::Unanswered("The answer could not be confirmed.".into()),
            ] {
                let legacy = legacy.clone();
                let shown = format!("{stopped:?}");
                let (seen, _) = pressing(&fleet, None, &["2", "2"], true, move |s| {
                    // This is a new filing. Its own description and home are
                    // still due, regardless of the old grant's final state.
                    s.panes.ask_dialog.vault_home_read = Some(Box::new(|_| None));
                    let Some(Ok(alfonso_core::wire::vault_cards::VaultCard::SecretUse { items })) =
                        &legacy.vault
                    else {
                        panic!("a legacy secret-use card")
                    };
                    let selection = VaultSelection {
                        choice: "allow".into(),
                        included: items.iter().map(|item| item.request_id.clone()).collect(),
                        duration: items[0].decoded.durations.first().copied(),
                    };
                    let held = &mut s.panes.ask_dialog.vault_answers;
                    let confirm = Authority::Confirm("00000000000000000000000000000011".into());
                    let answer = held
                        .begin(&legacy, selection, legacy.created_at, &confirm)
                        .unwrap();
                    held.finish(answer, &Err(stopped), legacy.created_at);
                });
                assert_eq!(seen.vault_calls, 0, "{shown}: a kept vault grant went");
                assert_eq!(seen.answers, [decline(&fleet.id)], "{shown}: the sends");
                assert!(seen.has("option-2"), "{shown}: Decline drawn");
                assert!(!seen.has("option-1"), "{shown}: Allow drawn after Decline");
                assert!(
                    !seen.has(crate::panes::ask_dialog::approval_view::VAULT_RETRY),
                    "{shown}: the legacy Retry drawn for the fleet card"
                );
            }
            // Two Declines, one with no label: nothing at all, and of the
            // card's own words only that it takes no answer, not its line
            // about not answering.
            const LINE: &str = "If nobody answers, the key stays unused.";
            let allow = json!({"id": "allow", "label": "Allow", "effect": "grant"});
            let doubled = with_options(json!([
                allow,
                {"id": "decline", "label": "Decline", "effect": "decline"},
                {"id": "decline", "effect": "decline"},
            ]));
            let mut said = doubled.clone();
            said.no_answer = Some(LINE.into());
            for card in [&doubled, &said] {
                let (seen, no_answer) =
                    pressed(card, None, &["1", "1", "2", "2", "3", "3"], |_| {});
                assert!(seen.answers.is_empty() && seen.vault_calls == 0);
                assert!(no_answer, "the card says it takes no answer");
                assert!(!seen.shows(LINE) && !seen.shows("If you don't answer"));
                assert!(
                    !["option-1", "option-2", "option-3"]
                        .iter()
                        .any(|key| seen.has(key))
                );
            }
            // With its one Decline, the card's own line stays.
            let mut usable = fleet.clone();
            usable.no_answer = Some(LINE.into());
            let (seen, no_answer) = pressed(&usable, None, &[], |_| {});
            assert!(seen.shows(LINE) && !no_answer && seen.has("option-2"));
            // Labels swapped and the order turned: the first button is
            // Decline, by its id and effect, and the second sends nothing.
            let swapped = with_options(json!([
                {"id": "decline", "label": "Allow", "effect": "decline"},
                {"id": "allow", "label": "Decline", "effect": "grant"},
            ]));
            let (seen, no_answer) = pressed(&swapped, None, &["2", "2"], |_| {});
            assert!(seen.answers.is_empty() && seen.vault_calls == 0 && !no_answer);
            let (seen, _) = pressed(&swapped, None, &["1", "1"], |_| {});
            assert_eq!(seen.answers, [decline(&swapped.id)]);
        }

        /// The vault's own request, naming no Fonso, drawn in a window on
        /// this computer's list: the vault asks, in the card's own prompt,
        /// with no Fonso row and no line about which Fonso it covers. The
        /// named card says a Fonso wants it and keeps that line.
        #[test]
        fn a_card_naming_no_fonso_is_drawn_as_the_vaults_own_request() {
            let unnamed = fleet_card(include_str!(
                "../../../fixtures/secret-use-fleet-statements-v1.9/null-agent-v4-get.json"
            ));
            let (seen, _) = pressed(&unnamed, None, &[], |_| {});
            assert!(seen.shows("Credential Vault"));
            assert!(seen.shows("Review the vault's requested access."));
            for wrong in [
                "A Fonso wants to use a secret",
                "Covers only this Fonso",
                "Covers the Fonso",
                "No Fonso was named",
            ] {
                assert!(!seen.shows(wrong), "{wrong}");
            }
            assert!(seen.shows("Issued by") && seen.has("option-2"));
            let named = fleet_card(include_str!(
                "../../../fixtures/secret-use-fleet-statements-v1.9/local-desktop-v4-get.json"
            ));
            let (seen, _) = pressed(&named, None, &[], |_| {});
            assert!(seen.shows("A Fonso wants to use a secret"));
            assert!(seen.shows("Covers only this Fonso, not its workers."));
        }
    }
}
