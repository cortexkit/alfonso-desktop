//! The permissions that a review's ticks give, for a Fonso to use a plugin on
//! all of the person's computers: what stands under the lists, the read that
//! follows the ticks, and the one press on Install that signs them and sends
//! them with the approval. Core's rules (`alfonso_core::permission_sign::review`)
//! decide each step from the bytes that get signed.
//!
//! Nothing outlives the dialog's place on top of its window: closing it, or
//! covering it with another one, ends a check that is still open, and
//! nothing is sent.

use std::collections::HashSet;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::catalog::review::{Drawn, Held, Now, Reviewed};
use alfonso_core::panes::computer_check;
use alfonso_core::panes::lasting::{self as words, At, Blocked, Presented, Signs};
use alfonso_core::permission_sign::answer::NotPicked;
use alfonso_core::permission_sign::permission::Known;
use alfonso_core::permission_sign::review::{self as rules, Attempt, Current, Install, Picked};
use alfonso_core::permission_sign::{Refusal, SignError};
use alfonso_core::wire::projects::review as wire;

use super::{INSTALL, Opened, SET_UP, with_review_in};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::source::approval_key::lasting::Asker;
use crate::source::approval_key::presence_ui::authorize;
use crate::source::approval_key::{local_setup, owner::Surface};
use crate::source::catalog_reads::reviews as reads;
use crate::state::{App, WindowId};

/// What the ticks of one opening of a review sign, beside the block that says
/// it.
#[derive(Default)]
pub(super) struct Lasting {
    /// What is prepared for the ticks as they stand.
    picked: Option<Picked>,
    /// The number of the preparation to ask for at the next poll.
    due: Option<u64>,
    /// What the Install drawn last would sign. A press signs only this, and
    /// only while it is still so.
    drawn: std::cell::RefCell<Option<Install>>,
    declaration: std::cell::Cell<u64>,
    /// What Return on the dialog would do instead of Install.
    pub(super) setup_drawn: local_setup::Drawn,
    /// The comparison picture without a setup control.
    pub(in crate::panes::catalog) scene_without_setup: bool,
    /// The press whose check of the person is open.
    checking: Option<Checking>,
    /// Why the last press came to nothing.
    note: Option<String>,
}

struct Checking {
    attempt: Attempt,
    drawn: Drawn,
    /// The approval that goes out once it is signed.
    apply: Operation,
}

/// What Install does about the ticks now.
pub(super) enum Signing {
    /// Nothing ticked signs, or nothing ticked needs a permission.
    Nothing,
    /// A picture's ticks, which nothing can sign.
    Sample,
    /// What they sign is being prepared, or couldn't be.
    Waits,
    /// It can't be signed now, for the reason in these words.
    Blocked(Blocked, Refusal),
    /// The person is being asked.
    Checking,
    Ready(Box<Install>),
}

impl Signing {
    /// Whether Install can be pressed, as far as the ticks go.
    pub(super) fn allows(&self) -> bool {
        matches!(self, Self::Nothing | Self::Sample | Self::Ready(_))
    }

    /// Whether the press asks this computer to check that it's the person.
    pub(super) fn checks(&self) -> bool {
        !matches!(self, Self::Nothing)
    }
}

/// Has what `opened` shows of its lasting permissions follow the review and
/// the ticks as they stand.
pub(super) fn follow(signs_here: bool, opened: &mut Opened) {
    let Some(reviewed) = opened.dialog.reviewed() else {
        return;
    };
    let review = reviewed.review();
    let lists: Vec<&str> = rules::lists(review).filter(|_| signs_here).collect();
    if !opened.signs.is_sample() {
        let same = |signs: &Signs| signs.is_for(lists.iter().copied());
        if lists.is_empty() {
            if opened.signs.get().is_some() {
                opened.signs = Presented::default();
                opened.lasting = Lasting {
                    declaration: opened.lasting.declaration.clone(),
                    ..Lasting::default()
                };
            }
            return;
        }
        if !opened.signs.get().is_some_and(same) {
            let lists = lists.iter().map(|list| (*list).to_owned());
            opened.signs = Presented::real(Signs::new(lists));
            opened.lasting = Lasting {
                declaration: opened.lasting.declaration.clone(),
                ..Lasting::default()
            };
        }
    }
    let sample = opened.signs.is_sample();
    let id = review.review_id.to_string();
    let Some(signs) = opened.signs.get_mut() else {
        return;
    };
    if signs.is_ticked(&id, reviewed.picked()) {
        return;
    }
    let number = signs.choose(&id, reviewed.picked());
    if sample {
        return;
    }
    opened.lasting.note = None;
    opened.lasting.checking = None;
    opened.lasting.due = number;
    if number.is_none() {
        opened.lasting.picked = None;
    }
}

/// Ticks or unticks an option by `toggle`, unless that would tick more than
/// one press can sign.
pub(super) fn toggle(
    opened: &mut Opened,
    mut toggle: impl FnMut(&mut alfonso_core::panes::catalog::review::Opened) -> bool,
) {
    let count = |opened: &Opened| {
        let signs = opened.signs.get()?;
        Some(signs.count(opened.dialog.reviewed()?.picked()))
    };
    let before = count(opened);
    if !toggle(&mut opened.dialog) {
        return;
    }
    let over = opened
        .signs
        .get()
        .zip(before)
        .zip(opened.dialog.reviewed())
        .is_some_and(|((signs, before), now)| signs.one_too_many(before, now.picked()));
    if over {
        toggle(&mut opened.dialog);
    }
}

/// Try again, after what the ticks sign couldn't be prepared.
pub(super) fn again(opened: &mut Opened) {
    let number = opened.signs.get_mut().and_then(Signs::again);
    if number.is_some() && !opened.signs.is_sample() {
        opened.lasting.due = number;
    }
}

/// The block under the lists, in the words this app has now.
pub(super) fn block(s: &App, opened: &Opened) -> Option<Signs> {
    let mut signs = opened.signs.get()?.clone();
    if let Some(picked) = opened.lasting.picked.as_ref().filter(|_| signs.ready()) {
        signs.says(said(s, picked));
    }
    Some(signs)
}

fn said(s: &App, picked: &Picked) -> Vec<words::Said> {
    let known = Known {
        fonso: &|id: &str| s.lasting_fonso(id),
        computer: &|id: &str| s.lasting_computer(id),
    };
    let here = crate::dialog::presence::local_name(s);
    words::said(picked.permissions(), &known, &s.zone(), &here).unwrap_or_default()
}

/// What Install would sign at `now_ms`; none when nothing ticked needs it.
fn install(s: &App, picked: &Picked, now_ms: i64) -> Result<Option<Install>, Refusal> {
    let key = s.lasting_key(None);
    let current = Current {
        key: key.as_ref(),
        known: Known {
            fonso: &|id: &str| s.lasting_fonso(id),
            computer: &|id: &str| s.lasting_computer(id),
        },
        zone: &s.zone(),
        now_ms,
    };
    Install::of(picked, &current)
}

impl Lasting {
    /// Whether this computer is asking the person to verify it's them.
    pub(super) fn verifies(&self) -> bool {
        self.checking.is_some()
    }
}

/// [`install`] for what `opened` holds, when it signs something.
fn signs_now(s: &App, opened: &Opened, now_ms: i64) -> Result<Install, Refusal> {
    let ready = opened.signs.get().is_some_and(Signs::ready);
    let picked = opened.lasting.picked.as_ref().filter(|_| ready);
    let picked = picked.ok_or(Refusal::Changed)?;
    install(s, picked, now_ms)?.ok_or(Refusal::Changed)
}

pub(super) fn signing(s: &App, opened: &Opened) -> Signing {
    if !opened.signs.is_sample() && !s.data.signs_shared_permissions() {
        return Signing::Nothing;
    }
    let Some(signs) = opened.signs.get().filter(|signs| signs.signs()) else {
        return Signing::Nothing;
    };
    if signs.waits() {
        return Signing::Waits;
    }
    if opened.signs.is_sample() {
        if opened.lasting.scene_without_setup || local_setup::scene_blocked(s) {
            return Signing::Blocked(
                Blocked::NotSetUp {
                    once_sets_up: false,
                },
                Refusal::NoKey,
            );
        }
        return Signing::Sample;
    }
    if opened.lasting.checking.is_some() {
        return Signing::Checking;
    }
    let Some(picked) = &opened.lasting.picked else {
        return Signing::Waits;
    };
    match install(s, picked, s.model.now) {
        Ok(None) => Signing::Nothing,
        Ok(Some(install)) => Signing::Ready(Box::new(install)),
        Err(why) => {
            let here = crate::dialog::presence::local_name(s);
            let at = At {
                name: &here,
                key: s.lasting_key_at(None),
            };
            match Blocked::before(why, &at) {
                Some(blocked) => Signing::Blocked(blocked, why),
                None => Signing::Waits,
            }
        }
    }
}

pub(super) fn setup(
    s: &App,
    window: WindowId,
    opened: &Opened,
    signing: &Signing,
) -> Option<local_setup::Offer> {
    if opened.dialog.opening().operation != super::Operation::Add
        || super::remote::fingerprint(&opened.dialog).is_some()
        || opened.lasting.scene_without_setup
        || !matches!(signing, Signing::Blocked(_, Refusal::NoKey))
    {
        return None;
    }
    let seat = local_setup::seat(window, Surface::CatalogReview(opened.opening_id()), SET_UP);
    local_setup::offer(s, &seat)
}

pub(super) fn setup_pressed(s: &mut App, id: u64, step: &local_setup::Step, tx: &mut rune::Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = super::opened(s, window).filter(|opened| opened.opening_id() == id) else {
        return;
    };
    if super::shown(s, opened).0.confirm.is_some()
        && setup(s, window, opened, &signing(s, opened))
            .and_then(|offer| offer.step)
            .as_ref()
            == Some(step)
    {
        local_setup::pressed(
            s,
            local_setup::seat(window, Surface::CatalogReview(id), SET_UP),
            step,
            tx,
        );
    }
}

/// Keeps, for a press, what the Install of this draw would sign.
pub(super) fn keep_drawn(s: &App, opened: &Opened, signing: &Signing) {
    opened
        .lasting
        .declaration
        .set(s.data.approval_keys.settings.features().revision);
    let drawn = match signing {
        Signing::Ready(install) => Some((**install).clone()),
        _ => None,
    };
    if *opened.lasting.drawn.borrow() != drawn {
        *opened.lasting.drawn.borrow_mut() = drawn;
    }
}

pub(super) fn same_declaration(s: &App, opened: &Opened) -> bool {
    opened.lasting.declaration.get() == s.data.approval_keys.settings.features().revision
}

/// Beside Install, why it can't sign now, or why the last press came to
/// nothing.
pub(super) fn note(opened: &Opened, signing: &Signing) -> Option<String> {
    match signing {
        Signing::Blocked(why, _) => Some(why.words().to_owned()),
        _ => opened.lasting.note.clone(),
    }
}

/// Under Install, that the service asks as well.
pub(super) fn under(signing: &Signing, reviewed: &Reviewed) -> Option<String> {
    let twice = signing.checks() && reviewed.asks_twice();
    twice.then(|| words::ASKS_TWICE.to_owned())
}

/// Install's words while the person is being asked.
pub(super) fn waiting(signing: &Signing) -> Option<&'static str> {
    matches!(signing, Signing::Checking).then_some(computer_check::WAITING)
}

/// A press on the Install that `drawn` drew, for `install`, in the review of
/// the opening `id`. This computer asks the person before anything is signed,
/// and the approval goes out only with the signed permissions.
pub(super) fn pressed(
    s: &mut App,
    window: WindowId,
    id: u64,
    drawn: &Drawn,
    now: &Now<'_>,
    press: Press,
) {
    let Some(opened) = super::opened(s, window).filter(|opened| opened.opening_id() == id) else {
        return;
    };
    let current = signs_now(s, opened, s.app_clock_ms());
    let Some(install) = opened.lasting.drawn.borrow().clone() else {
        return;
    };
    if current.as_ref() != Ok(&install) || opened.lasting.checking.is_some() {
        alfonso_core::log_line!("catalog review: what Install signs changed before the press");
        return;
    }
    let attempts = &Shown::peek(&s.data.cloud_catalog).reviews.attempts;
    let apply = match opened.dialog.stands(drawn, now, attempts) {
        Ok(apply) => apply,
        Err(why) => {
            alfonso_core::log_line!("catalog review: the press on Install signed nothing: {why:?}");
            if why == Held::Unverified {
                // The review says so and ends; nothing passes the gate.
                with_review_in(s, window, id, |_, review, attempts| {
                    let _ = review.dialog.dispatch(drawn, now, attempts, |_| false);
                });
            }
            return;
        }
    };
    if !authorize(s, window, INSTALL, &install.operation(apply.clone()), press) || s.sample() {
        return;
    }
    let at = crate::gate::now(s);
    let gate = &mut s.windows.get_mut(window).gate;
    let started = rules::start(current, install, apply.clone(), gate, at);
    let started = started.and_then(|(job, attempt)| {
        let signer = s.page_signer(&job);
        let signer = signer.ok_or(Refusal::Unsigned(SignError::Failed))?;
        Ok((job, attempt, signer))
    });
    match started {
        Ok((job, attempt, signer)) => {
            let checking = Checking {
                attempt,
                drawn: drawn.clone(),
                apply,
            };
            change(s, window, |lasting| {
                lasting.note = None;
                lasting.checking = Some(checking);
            });
            s.sign_lasting(job, signer, Asker::Review { window, id });
        }
        Err(why) => refused(s, window, why),
    }
}

/// Changes what the review over `window` holds of its permissions, which
/// draws it again.
fn change(s: &mut App, window: WindowId, change: impl FnOnce(&mut Lasting)) {
    if let Some(Dialog::CatalogReview(opened)) = &mut *s.windows.get_mut(window).dialog {
        change(&mut opened.lasting);
    }
}

/// Says beside Install why a press came to nothing. Nothing was sent.
fn refused(s: &mut App, window: WindowId, why: Refusal) {
    alfonso_core::log_line!("catalog review: nothing was signed or sent: {why:?}");
    let here = crate::dialog::presence::local_name(s);
    let at = At {
        name: &here,
        key: s.lasting_key_at(None),
    };
    let words = words::unsigned(why, &at);
    change(s, window, |lasting| lasting.note = Some(words));
}

/// Asks what is due for the review over `window`, and takes what came back
/// for it. A check whose review left the top of its window ends, and what was
/// signed for a review that no window has any more, by the openings `held`,
/// is dropped. Whether anything changed.
pub(super) fn poll(s: &mut App, window: WindowId, held: &HashSet<u64>) -> bool {
    drop(s.lasting_signed(|asker| matches!(asker, Asker::Review { id, .. } if !held.contains(id))));
    let mut changed = false;
    for other in s.windows.ids() {
        let covered = &s.windows.get(other).covered_dialogs;
        let checks = |dialog: &Dialog| matches!(dialog, Dialog::CatalogReview(one) if one.lasting.checking.is_some());
        if covered.iter().any(|(dialog, _)| checks(dialog)) {
            Shown::apply(&mut s.windows.get_mut(other).covered_dialogs, |covered| {
                for (dialog, _) in covered {
                    if let Dialog::CatalogReview(one) = dialog {
                        one.lasting.checking = None;
                    }
                }
                true
            });
            changed = true;
        }
    }
    let Some(opened) = super::opened(s, window) else {
        return changed;
    };
    let id = opened.opening_id();
    if !s.data.signs_shared_permissions() {
        drop(reads::take_picked(s, id));
        drop(
            s.lasting_signed(|asker| matches!(asker, Asker::Review { id: own, .. } if *own == id)),
        );
        return changed;
    }
    if let Some(number) = opened.lasting.due
        && let Some(reviewed) = opened.dialog.reviewed()
    {
        let review = reviewed.review();
        let request = wire::picked_grants(
            &review.review_id,
            &review.review_digest,
            &reviewed.selections(),
        );
        Shown::quiet(&mut s.windows.get_mut(window).dialog)
            .as_mut()
            .into_iter()
            .for_each(|dialog| {
                if let Dialog::CatalogReview(opened) = dialog {
                    opened.lasting.due = None;
                }
            });
        reads::ask_picked(s, id, number, request);
    }
    for (number, reply) in reads::take_picked(s, id) {
        changed |= prepared(s, window, number, reply.as_deref());
    }
    let ours = |asker: &Asker| matches!(asker, Asker::Review { id: own, .. } if *own == id);
    let signed = s.lasting_signed(ours);
    for result in signed {
        changed = true;
        let Some(Dialog::CatalogReview(opened)) = &mut *s.windows.get_mut(window).dialog else {
            break;
        };
        // One whose review closed or changed meanwhile signs nothing.
        let Some(checking) = opened.lasting.checking.take() else {
            continue;
        };
        let Some(result) = result else {
            refused(s, window, Refusal::Unsigned(SignError::Failed));
            continue;
        };
        let current = match super::opened(s, window) {
            Some(opened) => signs_now(s, opened, s.app_clock_ms()),
            None => Err(Refusal::Changed),
        };
        let Checking {
            attempt,
            drawn,
            apply,
        } = checking;
        match attempt.signed(current, *result) {
            Ok(grants) => {
                // The press on Install let exactly this approval through.
                let sent =
                    super::approved(s, window, id, &drawn, |_, operation| *operation == apply);
                match sent {
                    Some(Ok(mut sent)) => {
                        sent.request = wire::with_grants(sent.request, &grants);
                        reads::send(s, sent);
                    }
                    Some(Err(why)) => {
                        alfonso_core::log_line!(
                            "catalog review: what was signed didn't go out: {why:?}"
                        );
                        refused(s, window, Refusal::Changed);
                    }
                    None => {}
                }
            }
            Err(why) => refused(s, window, why),
        }
    }
    changed
}

/// Takes the answer to preparation `number`. An answer for earlier ticks
/// changes nothing.
fn prepared(
    s: &mut App,
    window: WindowId,
    number: u64,
    reply: Result<&[u8], &subc_client_rs::CallError>,
) -> bool {
    let Some(reviewed) = super::opened(s, window).and_then(|opened| opened.dialog.reviewed())
    else {
        return false;
    };
    let picked = rules::picked(reviewed.review(), &reviewed.selections(), reply);
    let said = picked
        .as_ref()
        .map_or_else(|_| Vec::new(), |own| said(s, own));
    let Some(Dialog::CatalogReview(opened)) = &mut *s.windows.get_mut(window).dialog else {
        return false;
    };
    let Some(signs) = opened.signs.get_mut() else {
        return false;
    };
    match picked {
        Ok(picked) => {
            let landed = signs.answered(number, Some(said));
            if landed {
                opened.lasting.picked = Some(picked);
            }
            landed
        }
        Err(NotPicked::TooMany) => signs.refused(number, words::TOO_MANY),
        Err(NotPicked::Failed) => signs.answered(number, None),
    }
}
