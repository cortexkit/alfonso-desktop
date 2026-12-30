//! The first Allow on this computer: a press on a request that this
//! computer's own approval key signs, made before that key is registered. It
//! sets approvals up and then answers that very request, without a second
//! press (`alfonso_core::approval_registration::first_allow` holds the rules).
//!
//! One such press runs at a time in the whole app ([`Chain`]). Its set-up is
//! the ordinary one, owned by the surface that was pressed
//! ([`super::owner`]). What the press still allows for the answer is carried
//! here, apart from it, because the two end apart: whatever ends the answer
//! leaves the set-up to finish by itself, and nothing is sent.
//!
//! Between the system's two questions the request is read again, and for a
//! permission the Credential Vault here must have been told of the new key,
//! or the answer would lie there unused. The answer goes on only while the
//! window that was pressed still shows the same opening of the request on
//! top, was not moved, took no other press and lost its place to no other
//! window of Alfonso. The system's own question takes the focus, so an
//! inactive window alone ends nothing: it has a moment to come back. The
//! rules of each request then compare what it shows with what was pressed
//! before its ordinary signature starts.
//!
//! This also remembers that the person turned approvals off here themselves:
//! then a request offers the set-up as a step of its own again.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alfonso_core::approval_registration::LocalNote;
use alfonso_core::approval_registration::first_allow::{
    CHAIN, Carried, FirstAllow, Reviewed, SetupProgress, SetupRun, enabled,
};
use alfonso_core::gate::{DWELL, Press};
use alfonso_core::grant_approval::{self, SlotPhase};
use alfonso_core::panes::approval_key::first_allow::{NOT_CONFIRMED, Step, UNFINISHED, failed};
use alfonso_core::panes::approval_key::turned_off::Choice;
use alfonso_core::panes::approval_key::{self as words};
use alfonso_core::panes::computers::LOCAL_ROW;
use alfonso_core::panes::settings::shared::ReviewedChange;
use alfonso_core::settings_card_approval::{self, RoundState};
use alfonso_core::wire::consent::Card;
use alfonso_core::wire::consent::observation::GrantReadMark;
use rune::{Tx, WakeKey};

use super::card_demand::flight::Outcome;
use super::here_vault::Word;
use super::owner::{self, Seat, Surface};
use super::presence_ui::authorize;
use super::{ApprovalKeys, Registration, grant};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::source::settings_reads::shared::{self, Owner};
use crate::state::{App, WindowId};

/// How long the Credential Vault has to take the new key, and how long the
/// pressed window has to come back after the system's question.
const WAIT: Duration = Duration::from_secs(10);
/// The one timer a running chain keeps in a window.
const WAKE: WakeKey = WakeKey::new(0x4649_5253_5400_0000);

/// What the press still allows, by the kind of request it was made on.
pub(crate) enum Answer {
    Grant(Carried<grant_approval::Reviewed>),
    Settings(Carried<settings_card_approval::Reviewed>),
    /// A limit for all computers, reviewed in Budgets.
    Limit(Carried<ReviewedChange>, Owner),
}

impl Answer {
    fn run(&self) -> &SetupRun {
        match self {
            Self::Grant(carried) => carried.run(),
            Self::Settings(carried) => carried.run(),
            Self::Limit(carried, _) => carried.run(),
        }
    }

    fn overdue(&self, now: Instant) -> bool {
        match self {
            Self::Grant(carried) => carried.overdue(now),
            Self::Settings(carried) => carried.overdue(now),
            Self::Limit(carried, _) => carried.overdue(now),
        }
    }
}

/// The request read again after the registration.
enum Reread {
    /// Not asked for yet: another read of the list is out, or the key store
    /// is at work.
    Due,
    Grant(Outcome),
    /// A settings card, whose answer comes to [`FirstAllows::reread`], or a
    /// limit, whose ordinary review makes its own reads.
    Out,
    Done(Option<Box<Card>>),
}

enum Stage {
    /// The key is made and registered, and what is registered is read.
    SetUp(Answer),
    /// Registered. The request is read again, and the vault told.
    Rereading {
        answer: Answer,
        /// Reads that began after this one count as fresh.
        since: GrantReadMark,
        read: Reread,
        /// Until when the vault may answer; none for a request it has no
        /// part in, and once it did.
        vault: Option<Instant>,
    },
    /// Everything is there but the window, until this moment.
    Returning {
        answer: Answer,
        since: GrantReadMark,
        card: Option<Box<Card>>,
        until: Instant,
    },
    /// Handed on to the request's ordinary signature and answer. Kept only
    /// for what the request says meanwhile.
    Answering,
}

/// One first Allow under way.
struct Chain {
    seat: Seat,
    /// Which opening of the ask dialog was pressed.
    serial: u64,
    /// How many times the window had left a page or covered its dialog, and
    /// the version of its menu, at the press.
    departures: u64,
    menu: u64,
    /// Whether the system asks exactly the two questions: not when this
    /// computer had already asked one for the press itself, and not when the
    /// set-up asks none.
    numbered: bool,
    /// The Credential Vault makes the key and asks the person nothing, so the
    /// request itself is the only question.
    unasked: bool,
    stage: Stage,
}

/// Why a chain ended without its answer going on.
enum End {
    /// The person said no to one of the two questions.
    Declined,
    /// The set-up itself didn't go through.
    SetUp(Option<LocalNote>),
    /// The vault doesn't know the new key.
    Unfinished,
    /// Anything else. Nothing was sent.
    NotSent,
}

/// Why nothing was sent for the last press on one opening of a permission
/// review.
struct Reason {
    window: WindowId,
    serial: u64,
    words: String,
}

#[derive(Default)]
pub(crate) struct FirstAllows {
    chain: Option<Chain>,
    reason: Option<Reason>,
    /// A settings card as it was read again, for the set-up it was read for.
    reread: Option<(SetupRun, Result<Option<Card>, String>)>,
    choice: Choice,
    /// Where the choice is saved; none in a window that saves nothing.
    dir: Option<PathBuf>,
    writes: crate::snapshot_writer::Writes,
    /// Pictures draw the first-time line in a window that can press nothing.
    pub(crate) scene: bool,
}

impl FirstAllows {
    /// The answer handed to the ordinary path belongs to the review opened
    /// as `serial` in `window`.
    pub(super) fn answers_grant(&self, window: WindowId, serial: u64) -> bool {
        self.chain.as_ref().is_some_and(|chain| {
            chain.seat.window == window
                && chain.serial == serial
                && matches!(chain.seat.surface, Surface::Grant { .. })
                && matches!(chain.stage, Stage::Answering)
        })
    }

    /// The person said no to signing the answer of the review opened as
    /// `serial` in `window`.
    pub(super) fn declined_grant(&mut self, window: WindowId, serial: u64) {
        self.chain = None;
        self.reason = Some(Reason {
            window,
            serial,
            words: NOT_CONFIRMED.into(),
        });
    }

    /// What the review opened as `serial` in `window` says of a first Allow
    /// that ended there.
    pub(super) fn reason(&self, window: WindowId, serial: u64) -> Option<&str> {
        self.reason
            .as_ref()
            .filter(|reason| reason.window == window && reason.serial == serial)
            .map(|reason| reason.words.as_str())
    }

    /// [`ApprovalKeys::first_allow_offered`], for keys that only look or not.
    pub(super) fn offered(&self, look_only: bool) -> bool {
        enabled() && !self.choice.turned_off && (!look_only || self.scene)
    }

    /// [`ApprovalKeys::first_allow_step`], as the rules stand in `rules`.
    pub(super) fn step(
        &self,
        rules: &Registration,
        window: WindowId,
        surface: &Surface,
        serial: u64,
    ) -> Option<Step> {
        let chain = self.chain.as_ref().filter(|chain| {
            chain.seat.window == window && chain.seat.surface == *surface && chain.serial == serial
        })?;
        match &chain.stage {
            Stage::SetUp(answer) => match rules.first_allow_progress(answer.run()) {
                SetupProgress::Typed => None,
                _ if chain.unasked => Some(Step::Moment),
                _ => Some(Step::Key {
                    numbered: chain.numbered,
                }),
            },
            Stage::Rereading { .. } | Stage::Returning { .. } => Some(Step::Moment),
            Stage::Answering => Some(Step::Request {
                numbered: chain.numbered,
            }),
        }
    }
}

impl ApprovalKeys {
    /// Whether Allow on a request of this computer's own also sets approvals
    /// up: switched on, and the person hasn't turned approvals off here
    /// themselves.
    pub(crate) fn first_allow_offered(&self) -> bool {
        self.first.offered(self.look_only)
    }

    /// The step the first Allow pressed on `surface` in `window`, in the
    /// opening `serial`, has come to; none while none runs there, and while a
    /// typed confirmation waits, which has its own look.
    pub(crate) fn first_allow_step(
        &self,
        window: WindowId,
        surface: &Surface,
        serial: u64,
    ) -> Option<Step> {
        let _ = self.seen();
        self.first.step(&self.registration, window, surface, serial)
    }

    /// Whether a first Allow pressed on card `id`, in any window, runs and
    /// waits for no typed confirmation, which the card has to take.
    pub(crate) fn first_allow_runs(&self, id: &str) -> bool {
        let _ = self.seen();
        self.first.chain.as_ref().is_some_and(|chain| {
            matches!(&chain.seat.surface, Surface::Card(card) if card == id)
                && match &chain.stage {
                    Stage::SetUp(answer) => {
                        self.registration.first_allow_progress(answer.run()) != SetupProgress::Typed
                    }
                    Stage::Answering => false,
                    _ => true,
                }
        })
    }

    /// Whether the answer of the first Allow pressed on card `id` in
    /// `window` was handed on, for the words of a decline.
    pub(crate) fn first_allow_answering(&self, window: WindowId, id: &str) -> bool {
        self.first.chain.as_ref().is_some_and(|chain| {
            chain.seat.window == window
                && matches!(&chain.seat.surface, Surface::Card(card) if card == id)
                && matches!(chain.stage, Stage::Answering)
        })
    }

    pub(super) fn first_reread(&mut self, run: SetupRun, answer: Result<Option<Card>, String>) {
        self.first.reread = Some((run, answer));
        self.changed();
    }

    /// Reads whether the person turned approvals off here themselves.
    pub(crate) fn load_choice(&mut self, dir: &Path) {
        self.first.dir = Some(dir.to_owned());
        match Choice::load(dir) {
            Ok(choice) => self.first.choice = choice,
            Err(error) => {
                alfonso_core::log_line!("could not read whether approvals are turned off: {error}");
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn test_turned_off(&mut self, turned_off: bool) {
        self.first.choice.turned_off = turned_off;
        self.changed();
    }

    #[cfg(test)]
    pub(crate) fn test_is_turned_off(&self) -> bool {
        self.first.choice.turned_off
    }

    /// The person's own press on Turn off went through.
    pub(super) fn turned_off_here(&mut self) {
        self.choose(|choice| choice.turned_off = true);
    }

    /// The keys that were replaced here, while settings they signed may wait.
    pub(super) fn replaced_keys_kept(&self) -> &[String] {
        &self.first.choice.replaced_keys
    }

    /// The settings of those keys that the person took out.
    pub(super) fn left_alone(&self) -> &std::collections::BTreeSet<String> {
        &self.first.choice.left_alone
    }

    /// Changes what is kept of this computer's approvals, and saves it.
    pub(super) fn choose(&mut self, change: impl FnOnce(&mut Choice)) {
        let mut choice = self.first.choice.clone();
        change(&mut choice);
        if self.first.choice == choice {
            return;
        }
        self.first.choice = choice.clone();
        self.changed();
        let Some(dir) = self.first.dir.clone().filter(|_| !self.look_only) else {
            return;
        };
        let saved = self.first.writes.queue(move || {
            choice
                .write(&dir)
                .inspect_err(|error| {
                    alfonso_core::log_line!(
                        "could not save what is kept of this computer's approvals: {error}"
                    );
                })
                .is_ok()
        });
        if let Err(error) = saved {
            alfonso_core::log_line!("could not start saving whether approvals are off: {error}");
        }
    }
}

/// A press on the Allow drawn from `press`, on `seat` in its dialog's opening
/// `serial`: uses it at the window's gate for the set-up and the answer
/// together, and starts the set-up. Whether it started.
pub(crate) fn begin<A: Reviewed>(
    s: &mut App,
    seat: Seat,
    serial: u64,
    press: FirstAllow<A>,
    kind: Press,
    answer: impl FnOnce(Carried<A>) -> Answer,
) -> bool {
    if s.data.approval_keys.first.chain.is_some()
        || !s.data.approval_keys.first_allow_offered()
        || !authorize(s, seat.window, &seat.control, &press.operation(), kind)
    {
        return false;
    }
    let now = crate::gate::now(s);
    let window = s.windows.get(seat.window);
    let (departures, menu) = (window.departures, Shown::version(&window.menu));
    let unasked = press.kept_by_vault();
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(seat.window).gate;
    let started = keys.registration_changed(|rules| rules.start_first_allow(press, gate, now));
    match started {
        Ok((action, carried)) => {
            keys.started(
                owner::Chain::Here,
                seat.clone(),
                super::here::ticket(&action),
            );
            // A permission's press was checked by this computer before it
            // came here when it wasn't the person's own pointer or keyboard.
            let checked = kind == Press::Assistive && matches!(seat.surface, Surface::Grant { .. });
            keys.first.reason = None;
            keys.first.reread = None;
            keys.first.chain = Some(Chain {
                seat,
                serial,
                departures,
                menu,
                numbered: !checked && !unasked,
                unasked,
                stage: Stage::SetUp(answer(carried)),
            });
            keys.plan_local(Some(action));
            keys.grant.read_started();
            s.wake_for_poll();
            true
        }
        Err(error) => {
            alfonso_core::log_line!("approval key: the first Allow didn't start: {error:?}");
            keys.changed();
            false
        }
    }
}

/// Whether the window that was pressed still shows the very opening it was
/// pressed in, on top, and has shown nothing else since.
fn in_place(s: &App, chain: &Chain) -> bool {
    if !owner::shown(s, &chain.seat, LOCAL_ROW) {
        return false;
    }
    let window = s.windows.get(chain.seat.window);
    let same = match Shown::peek(&window.dialog) {
        Some(Dialog::Ask(opened)) => opened.serial() == chain.serial,
        // A limit's surface names its opening itself.
        _ => true,
    };
    same && window.departures == chain.departures
        && Shown::version(&window.menu) == chain.menu
        && Shown::peek(&window.menu).is_none()
}

/// Whether the pressed window is back: active and unmoved for as long as the
/// gate asks of any press. It is no new press.
fn settled(s: &App, window: WindowId) -> bool {
    let now = crate::gate::now(s);
    s.windows
        .get(window)
        .gate
        .check_press(Press::Assistive, now)
        .is_ok()
}

/// Goes on with the running chain as far as it can, once in each poll.
/// Whether anything a screen shows changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let keys = &mut s.data.approval_keys;
    if keys.first.choice.turned_off && keys.registration.local_on_since_change() {
        keys.choose(|choice| choice.turned_off = false);
    }
    let before = keys.seen();
    if let Some(chain) = keys.first.chain.take() {
        let (window, surface, serial) =
            (chain.seat.window, chain.seat.surface.clone(), chain.serial);
        let was = stage_mark(&chain.stage);
        match advance(s, chain) {
            Ok(Some(chain)) => {
                let changed = stage_mark(&chain.stage) != was;
                if let Some(due) = due(s, &chain) {
                    tx.wake_after_key(WAKE, due);
                }
                let keys = &mut s.data.approval_keys;
                keys.first.chain = Some(chain);
                if changed {
                    keys.grant.read_started();
                    keys.changed();
                }
            }
            Ok(None) => {
                let keys = &mut s.data.approval_keys;
                keys.grant.read_started();
                keys.changed();
            }
            Err(end) => ended(s, window, &surface, serial, end),
        }
    }
    if s.data.approval_keys.seen() == before {
        return false;
    }
    // The review draws from what its own driver last worked out.
    grant::Driver::poll(s, false);
    true
}

fn stage_mark(stage: &Stage) -> u8 {
    match stage {
        Stage::SetUp(_) => 0,
        Stage::Rereading { .. } => 1,
        Stage::Returning { .. } => 2,
        Stage::Answering => 3,
    }
}

/// When the chain has to be looked at again without anything arriving.
fn due(s: &App, chain: &Chain) -> Option<Duration> {
    let now = crate::gate::now(s);
    let left = |until: Instant| {
        until
            .saturating_duration_since(now)
            .max(Duration::from_millis(50))
    };
    match &chain.stage {
        // No answer comes for a set-up that a crashed service never ends;
        // the press then runs out by itself.
        Stage::SetUp(_) => Some(CHAIN),
        Stage::Rereading { vault, .. } => Some(vault.map_or(WAIT, left)),
        Stage::Returning { until, .. } => {
            let active = *s.windows.get(chain.seat.window).window_active;
            Some(if active {
                DWELL.min(left(*until))
            } else {
                left(*until)
            })
        }
        Stage::Answering => None,
    }
}

/// The chain after what has arrived since the last poll: still under way,
/// over with its answer handed on and gone (`None`), or ended.
fn advance(s: &mut App, mut chain: Chain) -> Result<Option<Chain>, End> {
    loop {
        let now = crate::gate::now(s);
        match &chain.stage {
            Stage::Answering => return Ok(answering(s, &chain).then_some(chain)),
            Stage::SetUp(answer)
            | Stage::Rereading { answer, .. }
            | Stage::Returning { answer, .. } => {
                let progress = s
                    .data
                    .approval_keys
                    .registration
                    .first_allow_progress(answer.run());
                match (&chain.stage, progress) {
                    (_, SetupProgress::Declined) => return Err(End::Declined),
                    (Stage::SetUp(_), SetupProgress::Ended) => {
                        let note = s.data.approval_keys.registration.local_note();
                        return Err(End::SetUp(note));
                    }
                    (Stage::SetUp(_), _) | (_, SetupProgress::Registered) => {}
                    _ => return Err(End::NotSent),
                }
                if answer.overdue(now) || !in_place(s, &chain) {
                    return Err(End::NotSent);
                }
                if matches!(chain.stage, Stage::SetUp(_)) && progress != SetupProgress::Registered {
                    return Ok(Some(chain));
                }
            }
        }
        let was = stage_mark(&chain.stage);
        chain.stage = match chain.stage {
            Stage::SetUp(answer) => Stage::Rereading {
                since: s.data.approvals.grant_read_mark(),
                read: Reread::Due,
                vault: matches!(answer, Answer::Grant(_)).then(|| now + WAIT),
                answer,
            },
            Stage::Rereading {
                answer,
                since,
                read,
                vault,
            } => rereading(s, &chain.seat, answer, since, read, vault, now)?,
            Stage::Returning {
                answer,
                since,
                card,
                until,
            } => {
                if settled(s, chain.seat.window) {
                    go(s, &chain.seat, answer, &since, card, now)?;
                    Stage::Answering
                } else if now >= until {
                    return Err(End::NotSent);
                } else {
                    Stage::Returning {
                        answer,
                        since,
                        card,
                        until,
                    }
                }
            }
            Stage::Answering => Stage::Answering,
        };
        if stage_mark(&chain.stage) == was {
            return Ok(Some(chain));
        }
    }
}

/// The request read again and the vault told, each as far as it has come.
fn rereading(
    s: &mut App,
    seat: &Seat,
    answer: Answer,
    since: GrantReadMark,
    read: Reread,
    vault: Option<Instant>,
    now: Instant,
) -> Result<Stage, End> {
    let vault = match (vault, s.data.approval_keys.vault_word()) {
        (None, _) | (_, Word::Told | Word::NotOffered) => None,
        (Some(_), Word::Refused) => return Err(End::Unfinished),
        (Some(until), Word::Waiting) if now < until => Some(until),
        (Some(_), Word::Waiting) => return Err(End::Unfinished),
    };
    let read = match (read, &answer) {
        (Reread::Due, Answer::Grant(_)) => {
            let live = Shown::peek(&s.live).as_ref();
            live.and_then(|live| live.reread_grants_here(&mut s.data))
                .map_or(Reread::Due, Reread::Grant)
        }
        (Reread::Due, Answer::Settings(carried)) => {
            let live = Shown::peek(&s.live).as_ref();
            let run = carried.run().clone();
            let id = card_of(seat).ok_or(End::NotSent)?;
            let sent = live.is_some_and(|live| live.reread_settings_card(&s.data, id, run));
            if !sent {
                return Err(End::NotSent);
            }
            Reread::Out
        }
        (Reread::Due, Answer::Limit(..)) => Reread::Out,
        (Reread::Grant(outcome), _) => match outcome.over() {
            false => Reread::Grant(outcome),
            true => {
                let id = card_of(seat).ok_or(End::NotSent)?;
                // A newer list, sent by itself, may have overtaken this read; it
                // shows the request afresh just as well.
                if !s.data.approvals.grant_read_since(id, &since) {
                    return Err(End::NotSent);
                }
                Reread::Done(None)
            }
        },
        (Reread::Out, Answer::Settings(carried)) => {
            let keys = &mut s.data.approval_keys;
            match keys.first.reread.take_if(|(run, _)| run == carried.run()) {
                None => Reread::Out,
                Some((_, Ok(Some(card)))) => Reread::Done(Some(Box::new(card))),
                Some((_, answer)) => {
                    if let Err(why) = answer {
                        alfonso_core::log_line!("settings approval: not read again: {why}");
                    }
                    return Err(End::NotSent);
                }
            }
        }
        (Reread::Out, Answer::Limit(_, owner)) => match shared::first_review(s, *owner) {
            shared::FirstReview::Reading => Reread::Out,
            shared::FirstReview::Ready => Reread::Done(None),
            shared::FirstReview::Failed => return Err(End::NotSent),
        },
        (read, _) => read,
    };
    Ok(match (read, vault) {
        (Reread::Done(card), None) => Stage::Returning {
            answer,
            since,
            card,
            until: now + WAIT,
        },
        (read, vault) => Stage::Rereading {
            answer,
            since,
            read,
            vault,
        },
    })
}

fn card_of(seat: &Seat) -> Option<&str> {
    match &seat.surface {
        Surface::Grant { id, .. } | Surface::Card(id) => Some(id),
        _ => None,
    }
}

/// Hands the answer to the request's own rules, which compare what is shown
/// now with what was pressed and start its ordinary signature.
fn go(
    s: &mut App,
    seat: &Seat,
    answer: Answer,
    since: &GrantReadMark,
    card: Option<Box<Card>>,
    now: Instant,
) -> Result<(), End> {
    let started = match answer {
        Answer::Grant(carried) => grant::start_carried(s, seat.window, carried, since, now),
        Answer::Settings(carried) => {
            let card = card.ok_or(End::NotSent)?;
            return crate::panes::ask_dialog::start_carried(s, seat.window, carried, &card, now)
                .then_some(())
                .ok_or(End::NotSent);
        }
        Answer::Limit(carried, owner) => shared::publish_carried(s, owner, carried, now),
    };
    started.then_some(()).ok_or(End::NotSent)
}

/// Whether the answer that was handed on is still being confirmed, or for a
/// permission sent, on the very opening that was pressed. From there on the
/// request's ordinary words take over.
fn answering(s: &App, chain: &Chain) -> bool {
    if !in_place(s, chain) {
        return false;
    }
    match &chain.seat.surface {
        Surface::Grant { id, .. } => {
            let keys = &s.data.approval_keys;
            let phase = super::card_demand::local_computer(&s.data)
                .and_then(|computer| keys.grant_phase(computer, id));
            matches!(phase, Some(SlotPhase::Reserved | SlotPhase::Outstanding))
        }
        Surface::Card(id) => s.data.settings_card(id, s.model.now, |_, rules| {
            rules.under_way(id) == Some(RoundState::Checking)
        }),
        Surface::Limit(owner) => shared::first_signing(s, *owner),
        Surface::Row(_)
        | Surface::Dialog(_)
        | Surface::CatalogReview(_)
        | Surface::ConnectionRule(_)
        | Surface::PermissionConfirm(_) => false,
    }
}

/// Says on the pressed request why nothing was sent. The key stays, if it
/// was registered.
fn ended(s: &mut App, window: WindowId, surface: &Surface, serial: u64, end: End) {
    let words = match end {
        End::Declined => NOT_CONFIRMED.to_owned(),
        End::SetUp(note) => failed(&note.unwrap_or(LocalNote::NotConfirmed)).to_owned(),
        End::Unfinished => UNFINISHED.into(),
        End::NotSent => match surface {
            Surface::Grant { .. } => grant::Status::NotSent.words(),
            Surface::Limit(_) => shared::NOT_SENT,
            _ => words::UNSENT,
        }
        .into(),
    };
    match surface {
        Surface::Grant { .. } => {
            s.data.approval_keys.first.reason = Some(Reason {
                window,
                serial,
                words,
            });
        }
        Surface::Card(id) => {
            crate::panes::ask_dialog::first_allow_ended(s, window, id, serial, words)
        }
        Surface::Limit(owner) => shared::first_ended(s, *owner, words),
        Surface::Row(_)
        | Surface::Dialog(_)
        | Surface::CatalogReview(_)
        | Surface::ConnectionRule(_)
        | Surface::PermissionConfirm(_) => {}
    }
    let keys = &mut s.data.approval_keys;
    keys.grant.read_started();
    keys.changed();
    s.wake_for_poll();
}

/// Ends the answer of the running chain, while it hasn't been handed on, if
/// `ends` says so of the window it was pressed in. Its set-up goes on.
fn drop_answer(s: &mut App, ends: impl FnOnce(&App, WindowId) -> bool) {
    let Some(chain) = &s.data.approval_keys.first.chain else {
        return;
    };
    let window = chain.seat.window;
    if matches!(chain.stage, Stage::Answering) || !ends(s, window) {
        return;
    }
    if let Some(chain) = s.data.approval_keys.first.chain.take() {
        ended(s, window, &chain.seat.surface, chain.serial, End::NotSent);
    }
}

/// `window` moved, or another press there was let through: it was told to do
/// something else since the first Allow.
pub(crate) fn window_unsettled(s: &mut App, window: WindowId) {
    drop_answer(s, |_, pressed| pressed == window);
}

/// `window` became active. Another window of this app than the one pressed
/// ends the answer; the system's own question or another app doesn't.
pub(crate) fn window_activated(s: &mut App, window: WindowId) {
    drop_answer(s, |_, pressed| pressed != window);
}

/// `window` closes. The chain has no place left to say anything.
pub(super) fn window_closing(keys: &mut ApprovalKeys, window: WindowId) {
    let first = &mut keys.first;
    if first
        .chain
        .as_ref()
        .is_some_and(|chain| chain.seat.window == window)
    {
        first.chain = None;
    }
    if first
        .reason
        .as_ref()
        .is_some_and(|reason| reason.window == window)
    {
        first.reason = None;
    }
}
