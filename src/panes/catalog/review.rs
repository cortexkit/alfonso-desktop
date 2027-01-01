//! The review of an install or an update from the Catalog place, in the
//! shared dialog frame: the package and version the person chose, from the
//! first frame, while this computer's Fonsos and Projects checks it; then
//! everything the review says beside each package, with Install (or
//! Update) and Cancel; then how the choice saved, and what each computer
//! has ready. The rules are core's (`alfonso_core::panes::catalog::review`):
//! this file holds one opening, takes the answers to its reads at its
//! window's poll, and hands each press to core with what the frame drew.
//!
//! Opening asks for a review, not a change. Install, Update or Approve
//! goes out once, at a press on exactly the approval the frame drew,
//! after core checked it again against what this computer has installed
//! and the input gate let the press through. A pick in a list, a disclosure
//! and Try again, Review again or Check status never approve anything.
//! Closing after the approval went out cancels nothing. One window at most
//! shows a package's review (`dialog::one_holder`): asking for it from
//! another window hands that one review over, and asks for no second.
//!
//! A selected release can still need approval on a particular computer.
//! Here, the pin identifies the daemon connection and the running instance
//! of Fonsos and Projects that prepared the review. Approve needs that same
//! pin and proof of this computer's identity. A paired review uses the other
//! computer's link instead. Until the outcome is known, the Catalog lists it
//! above the packages with
//! View status, which shows it again by its key ([`view_status`]); an
//! approval still pending holds every overlapping review, which says so.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use alfonso_core::panes::catalog::approval;
use alfonso_core::panes::catalog::review::{
    self as rules, Act, AttemptOrigin, Attempts, Drawn, Focus, Inventory, Noun, Now, Opening,
    Operation, Press, ReviewKey, View,
};
use alfonso_core::panes::catalog::selection;
use alfonso_core::panes::catalog::update::service::{Choice, DiscoveryStamp};
use alfonso_core::panes::lasting::{Presented, Signs};
use alfonso_core::wire::cloud_catalog::browse::Package;
use alfonso_core::wire::outbox;
use alfonso_core::wire::projects::kinds::Local;
use alfonso_core::wire::projects::review::{PackageRef, ReviewId, SourceRef};
use rune::{Key, KeyEvent, Mods, Tx};

use crate::dialog::Dialog;
use crate::dialog::one_holder::{By, Held};
use crate::shown::Shown;
use crate::source::catalog_reads::reviews::{self as reads, Arrival, HERE};
use crate::source::catalog_reads::{ApprovalPinState, CheckState, PinContinuity, review_facts};
use crate::source::project_computers::approval_origin;
use crate::state::{App, WindowId};

pub(crate) mod approval_note;
mod draw;
pub(crate) mod remote;
pub(crate) mod results;
mod signed;
pub(crate) mod update_all;

#[cfg(test)]
pub(crate) use draw::META;
#[cfg(test)]
pub(crate) use draw::allow_key;
pub(crate) use draw::draw;
#[cfg(test)]
pub(crate) use draw::{
    FLOW_RUNS_TEST, FLOW_TITLE_TEST, PART_NAME_TEST, PART_VERSION_TEST, PLUGIN_TITLE_TEST,
    ROW_TEST, VALUE_TEST,
};

/// The button that approves: Install, or Update to the version.
pub(crate) const INSTALL: &str = "catalog-review-install";
pub(crate) const SET_UP: &str = "catalog-review-set-up-approvals";
/// The button that closes the dialog: Cancel, Close or Done.
pub(crate) const CANCEL: &str = "catalog-review-cancel";
/// Try again, Review again or Check status.
pub(crate) const ACT: &str = "catalog-review-act";
/// View status, in a review an earlier approval here holds.
pub(crate) const VIEW_STATUS: &str = "catalog-review-view-status";
/// The part that scrolls.
pub(crate) const BODY_KEY: &str = "catalog-review-body";

/// One of the review's disclosures.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Disclosure {
    /// A flow's Details, by its package and version.
    Details(String, String),
    /// A flow's script, by its handle in the review shown.
    Source(SourceRef),
    /// The comparison of a package's two archives.
    Compare(String),
}

/// One opening of the review dialog, over the window that holds it.
pub struct Opened {
    /// What is typed over each list of Fonsos, by the list's key. It only
    /// filters the names shown: the review owns every selection.
    pub(super) queries: BTreeMap<String, rune::TextEdit>,
    pub(crate) dialog: rules::Opened,
    /// The control that opened it, which has the keyboard back once the
    /// review closes.
    pub(crate) return_focus: String,
    /// The Catalog side pane that control is in, which has the keyboard
    /// instead once the control is gone.
    pub(crate) pane: u64,
    /// The Details the person opened, for the review they were opened in:
    /// a new review opens with every Details folded.
    pub(super) details: HashSet<(String, String, String)>,
    /// A replacement review always starts on Changes, even if the previous
    /// review of the same version was open on Details.
    pub(super) details_tab: Option<ReviewId>,
    /// What the last frame drew, as the poll before it saw it: what Return
    /// on the dialog itself approves. A frame is drawn again whenever it
    /// changes.
    pub(crate) drawn: Option<Drawn>,
    /// What this dialog drew just before sending Install. Input checks never
    /// use this saved view to accept a press.
    waiting_install: Option<(View, Drawn)>,
    /// For an approval here, the name the directory gave this computer
    /// when the review opened, which its words use; none when it gave
    /// none ("this computer"). For a paired computer's approval, that
    /// computer's name. For a saved install or update, this computer's name
    /// as its row of the result shows it, followed while the result is on
    /// top: a result another dialog covers keeps the name it showed.
    pub(crate) computer: Option<String>,
    /// What the ticks in the review's lists of Fonsos sign, where those
    /// permissions count on several computers.
    pub(super) signs: Presented<Signs>,
    lasting: signed::Lasting,
}

impl Opened {
    pub(super) fn scene_without_setup(&mut self) {
        self.lasting.scene_without_setup = true;
    }

    /// Whether this computer is asking the person to verify it's them for
    /// what the review installs.
    pub(crate) fn verifies(&self) -> bool {
        self.lasting.verifies()
    }

    /// The package and the computer it is reviewed on, which one window at
    /// most holds.
    pub(crate) fn held(&self) -> Option<Held> {
        let review = self.dialog.review_key()?;
        let attempt = (!self.dialog.opening().operation.is_fleet())
            .then(|| self.dialog.attempt_key().map(str::to_owned))
            .flatten();
        Some(Held::CatalogReview { review, attempt })
    }

    pub(crate) fn opening_id(&self) -> u64 {
        self.dialog.opening().id
    }

    /// An opening a picture draws, opened from no control.
    pub(crate) fn scene(dialog: rules::Opened) -> Self {
        Self {
            queries: Default::default(),
            dialog,
            return_focus: String::new(),
            pane: 0,
            details: HashSet::new(),
            details_tab: None,
            drawn: None,
            waiting_install: None,
            computer: None,
            signs: Presented::default(),
            lasting: Default::default(),
        }
    }

    /// The computer an approval here names: as the directory named it
    /// when the review opened, or "this computer".
    pub(crate) fn computer(&self) -> &str {
        self.computer
            .as_deref()
            .unwrap_or(rules::words::THIS_COMPUTER)
    }
}

/// Where the keyboard goes when the review over the window `which` closes
/// onto the saved result it was opened from: that row's Review…, or the row
/// once it no longer offers one. None for any other dialog.
pub(crate) fn focus_over_result(s: &App, which: WindowId) -> Option<String> {
    let window = s.windows.get(which);
    let Some(Dialog::CatalogReview(review)) = window.dialog.as_ref() else {
        return None;
    };
    let Some((Dialog::CatalogReview(result), _)) = window.covered_dialogs.last() else {
        return None;
    };
    results::focus_after_review(s, which, review, result)
}

/// The review open over the window `window`, if one is.
pub(crate) fn opened(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::CatalogReview(opened) => Some(opened),
        _ => None,
    }
}

pub(crate) fn drop_cannot_ask_refusals(s: &mut App, window: WindowId) -> bool {
    let state = &mut *s.windows.get_mut(window);
    let mut changed = false;
    for dialog in state
        .dialog
        .iter_mut()
        .chain(state.covered_dialogs.iter_mut().map(|(dialog, _)| dialog))
    {
        changed |= match dialog {
            Dialog::CatalogReview(opened) if remote::fingerprint(&opened.dialog).is_none() => {
                opened.dialog.clear_cannot_ask(outbox::new_id)
            }
            Dialog::UpdateAll(opened) => opened.dialog.clear_cannot_ask(),
            _ => false,
        };
    }
    if let Some(super::Open::Remove(package)) = &state.panes.catalog.open {
        let before = crate::shown::write_stamp();
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            held.removals.clear_cannot_ask(package)
        });
        changed |= crate::shown::write_stamp() != before;
    }
    changed
}

/// "Install" or "Review update…" on the Catalog side pane
/// `pane`, for `package` at the version the catalog lists: opens the review
/// over this window at once, asking this computer for the review and for
/// nothing else, or brings forward the window that already shows that
/// package's review.
pub(crate) fn open(
    s: &mut App,
    pane: u64,
    control: String,
    package: &Package,
    operation: Operation,
    tx: &mut Tx,
) {
    let release = PackageRef {
        package: package.name.clone(),
        version: package.version.clone(),
    };
    let noun = Noun::of_catalog(package.kind);
    open_release(s, Some(pane), control, release, noun, operation, tx);
}

/// A skill review covers the picker instead of replacing its search and draft.
pub(crate) fn open_skill(
    s: &mut App,
    control: String,
    release: PackageRef,
    tx: &mut Tx,
) -> Option<u64> {
    open_release(
        s,
        None,
        control,
        release,
        Noun::of_catalog(alfonso_core::wire::cloud_catalog::browse::Kind::Skill),
        Operation::Add,
        tx,
    )
}

/// Keep the button's own key for focus. A press begun before a new read
/// or a different selection must not land on the replacement handler.
pub(crate) fn offer_row(stamp: &DiscoveryStamp, package: &str) -> rune::El {
    rune::row().min_w(0.).key(format!(
        "offer-{}-{}-{}-{package}",
        stamp.generation, stamp.accepted_read, stamp.target
    ))
}

/// Opens the review of updating to exactly the release `choice` offers, the
/// one this computer's Fonsos and Projects found for the package after
/// checking every package that depends on it: by the package's name, its
/// kind and the offered version, never the public list's latest. The
/// control `control` in pane `pane` has the keyboard back once the review
/// closes. No public package is needed, so any place that holds a current
/// offer can open its review. Nothing opens unless `choice` is still
/// current ([`update_current`]): a press drawn before the offer changed
/// opens nothing.
pub(crate) fn open_update(s: &mut App, pane: u64, control: String, choice: &Choice, tx: &mut Tx) {
    if !update_current(s, choice) {
        return;
    }
    let release = PackageRef {
        package: choice.package.clone(),
        version: choice.to.clone(),
    };
    let noun = Noun::of_catalog(choice.kind);
    open_release(s, Some(pane), control, release, noun, Operation::Update, tx);
}

/// Whether `choice` is still the offer to act on, whole. The service's
/// current offers must hold it field for field, read in the same accepted
/// read of what's installed: the same version offered again by a later read
/// doesn't count, since what's installed may have changed between the two.
/// No removal of the package may be out, and the list of what's installed
/// must still select the version it updates from, as a package of its
/// kind. Offers the service hasn't verified yet, and offers held from
/// before the connection dropped or the stream of changes to what's
/// installed was interrupted (so a change may have been missed), hold no
/// choice at all.
pub(crate) fn update_current(s: &App, choice: &Choice) -> bool {
    crate::source::catalog_reads::discovered_updates(s)
        .is_some_and(|offers| offers.revalidate(choice))
        && update_fits(s, choice)
}

/// Whether `choice` fits what's installed here, as [`update_current`] needs
/// too: no removal of the package is out, and the list of what's installed
/// still selects the version it updates from, as a package of its kind.
pub(super) fn update_fits(s: &App, choice: &Choice) -> bool {
    let held = &s.data.cloud_catalog;
    !held.removals.out(&choice.package)
        && selection(&choice.package, held.installed.as_ref())
            .selected()
            .is_some_and(|pin| {
                pin.version == choice.from
                    && Noun::of_review(&pin.kind) == Noun::of_catalog(choice.kind)
            })
}

/// Opens the review of `operation` on the exact `release`, of a package the
/// catalog lists as `noun` (a skill, a flow…), over this window, asking
/// this computer for the review and for nothing else, or brings forward
/// the window that already shows that package's review.
fn open_release(
    s: &mut App,
    pane: Option<u64>,
    control: String,
    release: PackageRef,
    noun: Noun,
    operation: Operation,
    tx: &mut Tx,
) -> Option<u64> {
    if tx.key_repeat() || operation == Operation::ApproveHere {
        return None;
    }
    let held = Held::CatalogReview {
        review: ReviewKey::fleet(HERE, &release.package),
        attempt: None,
    };
    let here = s.windows.id_of(tx.window_key());
    let make = |s: &mut App| {
        let id = Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .next_opening();
        let opening = Opening {
            route: HERE.into(),
            operation,
            package: release.package,
            version: release.version,
            id,
        };
        let (dialog, asked) =
            rules::Opened::open(opening, noun, &s.data.cloud_catalog.reviews.attempts);
        if let Some(asked) = asked {
            reads::ask(s, id, asked);
        }
        Some(Dialog::CatalogReview(Box::new(Opened {
            queries: Default::default(),
            dialog,
            return_focus: control.clone(),
            pane: pane.unwrap_or_default(),
            details: HashSet::new(),
            details_tab: None,
            drawn: None,
            computer: None,
            waiting_install: None,
            signs: Presented::default(),
            lasting: Default::default(),
        })))
    };
    let landed = if pane.is_some() {
        s.open_held(&held, By::Press(tx), make)
    } else {
        open_covering(s, &held, tx, control.clone(), make)
    };
    if landed.is_some_and(|landed| landed.window() == here) {
        crate::ui::focus(tx, crate::dialog::SURFACE);
        tx.instant();
    }
    match landed {
        Some(crate::dialog::one_holder::Landed::Here(window)) => {
            opened(s, window).map(Opened::opening_id)
        }
        _ => None,
    }
}

/// "Review and approve here" for the exact selected release `subject` :
/// opens the review of approving it on this computer over this window,
/// asking this computer for that one review and nothing else, or brings
/// forward the window that already shows it. An approval of it on this
/// computer that hasn't ended is shown instead, with nothing asked.
///
/// From the Catalog side `saved` is none. From a saved Install or Update
/// result it is that result's attempt key, which the dialog over this
/// window shows: the review then covers only the releases that result
/// saved, `subject` must be the one that result offers now, and the new
/// review takes that dialog's place.
///
/// Nothing is asked unless all of these stand now: a complete, current list
/// of what's installed that still offers `subject` , a verified running
/// Fonsos and Projects whose pin this connection holds, an uninterrupted
/// watch of what's installed, and the current directory's proof of which
/// computer this is.
pub(crate) fn open_approval(
    s: &mut App,
    pane: u64,
    control: String,
    subject: &PackageRef,
    saved: Option<&str>,
    tx: &mut Tx,
) {
    if tx.key_repeat() {
        return;
    }
    let here = s.windows.id_of(tx.window_key());
    let catalog = Shown::peek(&s.data.cloud_catalog);
    let ApprovalPinState::Ready(pin) = catalog.approval_pin() else {
        return;
    };
    let Some(origin) = approval_origin(&s.data)
        .filter(|origin| origin.service.is_some() && origin.computer.is_some())
    else {
        return;
    };
    let (_, current, revision) = review_facts(catalog);
    let inventory = Inventory {
        answer: catalog.installed.as_ref(),
        current,
        revision,
    };
    if catalog.approval_read_stamp().is_none() || inventory.affected_approval(subject).is_none() {
        return;
    }
    let limit = match saved {
        None => None,
        Some(key) => {
            let shown = opened(s, here).and_then(|opened| opened.dialog.attempt_key());
            let Some(attempt) = catalog.reviews.attempts.get(key) else {
                return;
            };
            let attempt = opened(s, here).map_or(Cow::Borrowed(attempt), |opened| {
                attempt.of_package(&opened.dialog.opening().package)
            });
            if shown != Some(key) || attempt.approval_subject(&inventory).as_ref() != Some(subject)
            {
                return;
            }
            Some(attempt.releases())
        }
    };
    let Some(noun) = inventory
        .answer
        .and_then(|answer| answer.read())
        .into_iter()
        .flatten()
        .find(|row| {
            row.name == subject.package
                && row.version == subject.version
                && matches!(row.local, Local::Selected(_))
        })
        .map(|row| Noun::of_review(&row.kind))
    else {
        return;
    };
    let computer = super::approval_computer_name(s);
    let held = Held::CatalogReview {
        review: ReviewKey::ApproveHere {
            route: HERE.into(),
            subject: subject.clone(),
            origin: origin.clone(),
        },
        attempt: None,
    };
    let make = |s: &mut App| {
        let id = Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .next_opening();
        let catalog = &s.data.cloud_catalog;
        let (_, current, revision) = review_facts(catalog);
        let inventory = Inventory {
            answer: catalog.installed.as_ref(),
            current,
            revision,
        };
        let opening = Opening {
            route: HERE.into(),
            operation: Operation::ApproveHere,
            package: subject.package.clone(),
            version: subject.version.clone(),
            id,
        };
        let (dialog, asked) = rules::Opened::open_approval(
            opening,
            noun,
            origin,
            computer.clone(),
            &inventory,
            limit,
            &catalog.reviews.attempts,
        )?;
        if let Some(asked) = asked {
            reads::ask_approval(s, id, asked, pin);
        }
        Some(Dialog::CatalogReview(Box::new(Opened {
            dialog,
            queries: Default::default(),
            return_focus: control.clone(),
            pane,
            details: HashSet::new(),
            details_tab: None,
            drawn: None,
            computer,
            waiting_install: None,
            signs: Presented::default(),
            lasting: Default::default(),
        })))
    };
    // From a saved result the review covers it, so closing the review
    // brings back every computer's row and its own Review….
    let landed = if saved.is_some() {
        open_covering(s, &held, tx, control.clone(), make)
    } else {
        s.open_held(&held, By::Press(tx), make)
    };
    if landed.is_some_and(|landed| landed.window() == here) {
        crate::ui::focus(tx, crate::dialog::SURFACE);
        tx.instant();
    }
}

/// Covers the dialog that opened the review, unless another window holds
/// that review. Closing it restores the covered dialog and its focus.
fn open_covering(
    s: &mut App,
    held: &Held,
    tx: &mut Tx,
    focus: String,
    make: impl FnOnce(&mut App) -> Option<Dialog>,
) -> Option<crate::dialog::one_holder::Landed> {
    use crate::dialog::one_holder::{Handed, Landed};
    match s.hand_over(held, By::Press(tx)) {
        Handed::Here(here) => {
            let dialog = make(s)?;
            s.cover_with_reader(here, dialog, Some(focus));
            Some(Landed::Here(here))
        }
        Handed::Moved(here, dialog) => {
            s.cover_with_reader(here, dialog, Some(focus));
            Some(Landed::Moved(here))
        }
        Handed::There(holder) => Some(Landed::There(holder)),
    }
}

/// Only releases saved by this particular Install or Update can be reviewed
/// from it. Neither the selected Catalog row nor a later receipt can replace it.
fn saved_subject(s: &App, opened: &Opened) -> Option<PackageRef> {
    let catalog = &s.data.cloud_catalog;
    let saved = catalog.reviews.attempts.get(opened.dialog.attempt_key()?)?;
    let saved = saved.of_package(&opened.dialog.opening().package);
    let (_, current, revision) = review_facts(catalog);
    saved.approval_subject(&Inventory {
        answer: catalog.installed.as_ref(),
        current,
        revision,
    })
}

/// Review… on this computer's row of the saved result shown by the
/// opening `id`, drawn for `subject`: opens the review of approving it here
/// over that result, while this computer still offers exactly that release
/// from that result. Anything else opens nothing.
pub(super) fn review_here_pressed(
    s: &mut App,
    id: u64,
    control: String,
    subject: &PackageRef,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window).filter(|review| review.opening_id() == id) else {
        return;
    };
    let Some(key) = opened.dialog.attempt_key() else {
        return;
    };
    if tx.key_repeat()
        || !super::approval_enabled(s, window)
        || saved_subject(s, opened).as_ref() != Some(subject)
    {
        return;
    }
    let (key, pane) = (key.to_owned(), opened.pane);
    open_approval(s, pane, control, subject, Some(&key), tx);
}

/// View status, for the approval here sent under `key` whose outcome isn't
/// known yet: on the Catalog's line for it, or in a review it holds. Brings
/// forward the window whose dialog shows that approval, or shows it over
/// this window by its key, asking and sending nothing. `pane` and
/// `control` take the keyboard back once that dialog closes. Once the
/// approval's outcome is known, or for any other key, nothing happens.
pub(crate) fn view_status(s: &mut App, pane: u64, control: String, key: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let Some(attempt) = Shown::peek(&s.data.cloud_catalog)
        .reviews
        .attempts
        .get(key)
        .filter(|attempt| {
            attempt.tuple.operation == Operation::ApproveHere && attempt.state.unresolved()
        })
    else {
        return;
    };
    // An approval here always keeps the link it went out on; the holder is
    // found by its key, which proves the same approval on any link.
    let Some(origin) = attempt.origin.clone() else {
        return;
    };
    let held = Held::CatalogReview {
        review: ReviewKey::ApproveHere {
            route: attempt.tuple.route.clone(),
            subject: attempt.subject(),
            origin,
        },
        attempt: Some(key.to_owned()),
    };
    let computer = attempt.computer_name.clone();
    let here = s.windows.id_of(tx.window_key());
    let landed = s.open_held(&held, By::Press(tx), |s| {
        let id = Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .next_opening();
        let dialog =
            rules::Opened::resume_approval(&s.data.cloud_catalog.reviews.attempts, key, id)?;
        Some(Dialog::CatalogReview(Box::new(Opened {
            dialog,
            queries: Default::default(),
            return_focus: control,
            pane,
            details: HashSet::new(),
            details_tab: None,
            drawn: None,
            computer,
            waiting_install: None,
            signs: Presented::default(),
            lasting: Default::default(),
        })))
    });
    if landed.is_some_and(|landed| landed.window() == here) {
        crate::ui::focus(tx, crate::dialog::SURFACE);
        tx.instant();
    }
}

/// The proof of the link a frame of `dialog` , and a press on it, rest on.
/// An install or an update takes the link's own proof. An approval here
/// takes none while Fonsos and Projects isn't pinned now, or is pinned
/// other than the review was opened on; so it shows no Approve, Return
/// approves nothing and a press sends nothing. Once sent, an approval whose
/// outcome isn't known takes only the proof that lets its status be read on
/// the computer it went to.
pub(crate) fn shown_origin(s: &App, dialog: &rules::Opened) -> Option<AttemptOrigin> {
    if let Some(fingerprint) = remote::fingerprint(dialog) {
        return remote::shown_origin(s, dialog, fingerprint);
    }
    if dialog.opening().operation.is_fleet() {
        return approval_origin(&s.data);
    }
    let catalog = Shown::peek(&s.data.cloud_catalog);
    if let Some(key) = dialog.attempt_key() {
        let unresolved = catalog
            .reviews
            .attempts
            .get(key)
            .is_some_and(|attempt| attempt.state.unresolved());
        // A known outcome needs no pin: only which computer it was on.
        return if unresolved {
            reads::approval_status_origin(s, key)
        } else {
            approval_origin(&s.data)
        };
    }
    let ApprovalPinState::Ready(pin) = catalog.approval_pin() else {
        return None;
    };
    // A review shown is approved only on the pin it was prepared on.
    if dialog.reviewed().is_some()
        && catalog
            .reviews
            .approval_pin_for_opening(dialog.opening().id)
            .is_none_or(|prepared| prepared != pin)
    {
        return None;
    }
    approval_origin(&s.data)
}

/// An earlier approval here that holds the review shown, by the key it
/// went out under, with what the dialog says of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pending {
    pub(crate) key: String,
    pub(crate) words: String,
}

/// The earlier approval here that holds `dialog`'s review now. An install
/// or an update that holds it gives none: its press stays disabled with
/// no words of its own.
pub(super) fn pending_of(
    dialog: &rules::Opened,
    attempts: &Attempts,
    now: &Now<'_>,
) -> Option<Pending> {
    let blocker = dialog.blocking_attempt(attempts, now)?;
    Some(Pending {
        words: approval::pending_words(blocker)?,
        key: blocker.tuple.request_key.clone(),
    })
}

/// What the review `opened` shows now, the earlier approval here that
/// holds it, if one does, and what its frame draws, all on the proof
/// [`shown_origin`] allows. A held review offers View status and Close in
/// place of its button.
pub(crate) fn shown(s: &App, opened: &Opened) -> (View, Option<Pending>, Drawn) {
    let catalog = &s.data.cloud_catalog;
    let (connection, current, revision) = review_facts(catalog);
    let origin = shown_origin(s, &opened.dialog);
    let now = match remote::fingerprint(&opened.dialog) {
        Some(fingerprint) => remote::now(s, fingerprint, origin.as_ref()),
        None => Now {
            origin: origin.as_ref(),
            connection,
            inventory: Inventory {
                answer: catalog.installed.as_ref(),
                current,
                revision,
            },
        },
    };
    let attempts = &catalog.reviews.attempts;
    let mut view = opened.dialog.view(attempts, &now);
    if remote::fingerprint(&opened.dialog).is_none() {
        view.use_operator_prompt(s.data.operator_prompt());
    }
    // What Install would sign has to stand in the review first.
    let signing = signed::signing(s, opened);
    if !signing.allows()
        && let Some(confirm) = &mut view.confirm
    {
        confirm.enabled = false;
        if let Some(words) = signed::waiting(&signing) {
            confirm.words = words.to_owned();
        }
    }
    if view.saved.is_some()
        && crate::panes::sign_ins::connect_after_install_waits(s, &opened.dialog)
    {
        view.close = rules::after_install::NOT_NOW;
    }
    let pending = pending_of(&opened.dialog, attempts, &now);
    if pending.is_some() {
        view.confirm = None;
        view.close = rules::words::CLOSE;
    }
    (view, pending, opened.dialog.drawn(attempts, &now))
}

/// The openings some window's dialog holds, shown or covered.
fn held_openings(s: &App) -> HashSet<u64> {
    let mut held = HashSet::new();
    for window in s.windows.ids() {
        let state = s.windows.get(window);
        for dialog in state
            .dialog
            .iter()
            .chain(state.covered_dialogs.iter().map(|(under, _)| under))
        {
            match dialog {
                Dialog::CatalogReview(opened) => held.insert(opened.opening_id()),
                Dialog::UpdateAll(opened) => held.insert(opened.dialog.id()),
                _ => false,
            };
        }
    }
    held
}

/// The window's poll step for its review: takes the answers to the
/// review's reads, follows what changed outside the dialog (an approval of
/// the package from another window, the installed list, the approval's
/// ending), sends what that calls for, and records what the next frame
/// draws. Answers no open review waits for are dropped. Returns whether the
/// dialog changed.
pub(crate) fn poll(s: &mut App, tx: &Tx) -> bool {
    let held = held_openings(s);
    let reviews = &mut Shown::quiet(&mut s.data.cloud_catalog).reviews;
    let retired: Vec<_> = reviews
        .approval_opening_ids()
        .filter(|id| !held.contains(id))
        .collect();
    for id in retired {
        reviews.retire_approval_opening(id);
    }
    reviews.retire_remote(&held);
    if s.data
        .cloud_catalog
        .reviews
        .arrived
        .iter()
        .any(|arrival| !held.contains(&arrival.opening()))
    {
        Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .arrived
            .retain(|arrival| held.contains(&arrival.opening()));
    }
    let window = s.windows.id_of(tx.window_key());
    reads::retire_picked(s, &held);
    let signed = signed::poll(s, window, &held);
    let Some(opened) = opened(s, window) else {
        return signed;
    };
    if remote::fingerprint(&opened.dialog).is_some() {
        return remote::poll(s, window);
    }
    // Either read can finish first. Leave the review in the inbox while
    // the initial list is on its way. A failed or incomplete list still
    // reaches the normal check, which keeps Update unavailable.
    let catalog = &s.data.cloud_catalog;
    let (connection, current, _) = review_facts(catalog);
    if opened.dialog.awaits_update_review()
        && connection.is_some()
        && !current
        && catalog.installed_check.state == CheckState::Reading
    {
        return false;
    }
    let id = opened.opening_id();
    // Another window may have refreshed the inventory after this reply
    // reached the queue. Check it again at the actual receiving window.
    let stamp = s.data.cloud_catalog.approval_read_stamp();
    let arrivals = Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .take_arrivals(id, stamp.as_ref());
    let mut keys = outbox::new_id;
    let mut asks = Vec::new();
    let mut changed = signed || !arrivals.is_empty();
    // Taken out of the window while the step runs, so what it shows can be
    // read against the whole app; put back before anything is sent.
    let Some(Dialog::CatalogReview(mut opened)) =
        Shown::quiet(&mut s.windows.get_mut(window).dialog).take()
    else {
        return false;
    };
    let catalog = &s.data.cloud_catalog;
    let (connection, current, revision) = review_facts(catalog);
    // Whether the reads before a press may go on rests on the link's own
    // proof; what the frame shows, and a press approves, only on the proof
    // `shown_origin` allows.
    let link = approval_origin(&s.data);
    let full = Now {
        origin: link.as_ref(),
        connection,
        inventory: Inventory {
            answer: catalog.installed.as_ref(),
            current,
            revision,
        },
    };
    let attempts = &catalog.reviews.attempts;
    let local = opened.dialog.opening().operation == Operation::ApproveHere;
    let pin = catalog.reviews.approval_pin_for_opening(id);
    let origin = shown_origin(s, &opened.dialog);
    let shown_now = Now {
        origin: origin.as_ref(),
        ..full
    };
    let before = (
        opened.dialog.view(attempts, &shown_now),
        pending_of(&opened.dialog, attempts, &shown_now),
    );
    let dialog = &mut opened.dialog;
    if local && dialog.attempt_key().is_none() {
        let refusal = catalog.approval_watch_refusal();
        let failed = matches!(
            catalog.installed_check.state,
            CheckState::Failed | CheckState::Incomplete
        );
        let continuity = pin.as_ref().map(|pin| catalog.approval_pin_continuity(pin));
        if refusal.is_none() && matches!(continuity, None | Some(PinContinuity::Replaced)) {
            dialog.approval_service_changed();
        } else {
            asks.extend(dialog.poll_approval_reads(
                &full,
                failed,
                refusal,
                continuity == Some(PinContinuity::Current),
            ));
        }
    }
    // Only a read that actually ends this opening can invalidate the list.
    // Apply and status answers belong to the shared attempt, not the window.
    let reading = local && dialog.ending().is_none() && dialog.attempt_key().is_none();
    for arrival in arrivals {
        asks.extend(match arrival {
            Arrival::Review(answered, ticket, reply) if local => {
                dialog.prepared_approval(&answered, ticket, *reply, &full.inventory, &mut keys);
                None
            }
            Arrival::Review(answered, ticket, reply) => {
                dialog.prepared(&answered, ticket, *reply, attempts, &mut keys)
            }
            Arrival::Script(answered, ticket, reply) => {
                dialog.script_answered(&answered, ticket, *reply, &mut keys)
            }
            Arrival::Comparison(answered, ticket, reply) => {
                dialog.comparison_answered(&answered, ticket, *reply, &mut keys)
            }
            // Several updates are asked for only by their own dialog.
            Arrival::Updates(..) => None,
        });
    }
    let refresh = reading
        && dialog
            .ending()
            .is_some_and(rules::Ending::refresh_inventory);
    if !local || dialog.attempt_key().is_some() {
        asks.extend(dialog.poll(attempts, &full, &mut keys));
    }
    signed::follow(s.data.signs_shared_permissions(), &mut opened);
    let origin = shown_origin(s, &opened.dialog);
    let shown_now = Now {
        origin: origin.as_ref(),
        ..full
    };
    let after = (
        opened.dialog.view(attempts, &shown_now),
        pending_of(&opened.dialog, attempts, &shown_now),
    );
    changed |= after != before || !asks.is_empty();
    // Once the choice is saved the control that opened the review is gone:
    // the keyboard goes back to the package's side pane instead.
    let saved = opened
        .dialog
        .attempt_key()
        .and_then(|key| attempts.get(key))
        .is_some_and(rules::Attempt::is_saved);
    let pane_key = crate::holder::pane_key(opened.pane);
    if saved && opened.return_focus != pane_key {
        opened.return_focus = pane_key;
    }
    let drawn = Some(opened.dialog.drawn(attempts, &shown_now));
    if opened.drawn != drawn {
        opened.drawn = drawn;
        changed = true;
    }
    if saved && opened.dialog.opening().operation.is_fleet() {
        let name = super::approval_computer_name(s);
        if opened.computer != name {
            opened.computer = name;
            changed = true;
        }
    }
    *Shown::quiet(&mut s.windows.get_mut(window).dialog) = Some(Dialog::CatalogReview(opened));
    if refresh {
        crate::source::catalog_reads::approval_read_invalidated_inventory(s);
    }
    if changed {
        Shown::apply(&mut s.windows.get_mut(window).dialog, |_| true);
    }
    for asked in asks {
        if let Some(pin) = &pin {
            reads::ask_approval(s, id, asked, pin.clone());
        } else if !local {
            reads::ask(s, id, asked);
        }
    }
    changed
}

/// Runs `act` on the review over the window `tx` runs in, when it is the
/// opening `id`'s ([`with_review_in`]).
fn with_review<R>(
    s: &mut App,
    id: u64,
    tx: &Tx,
    act: impl FnOnce(&mut App, &mut Opened, &mut rules::Attempts) -> R,
) -> Option<R> {
    let window = s.windows.id_of(tx.window_key());
    with_review_in(s, window, id, act)
}

/// Runs `act` on the review over the window `window`, when it is the
/// opening `id`'s, with the review and the session's approvals taken out of
/// the app while it runs, so it can also ask the input gate. The review is
/// drawn again afterwards, and Return on the dialog waits for the next poll
/// to say what that frame drew.
fn with_review_in<R>(
    s: &mut App,
    window: WindowId,
    id: u64,
    act: impl FnOnce(&mut App, &mut Opened, &mut rules::Attempts) -> R,
) -> Option<R> {
    if opened(s, window).map(Opened::opening_id) != Some(id) {
        return None;
    }
    let Some(Dialog::CatalogReview(mut review)) =
        Shown::quiet(&mut s.windows.get_mut(window).dialog).take()
    else {
        return None;
    };
    let mut attempts =
        std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts);
    let answer = act(s, &mut review, &mut attempts);
    signed::follow(s.data.signs_shared_permissions(), &mut review);
    review.drawn = None;
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        held.reviews.attempts = attempts;
        true
    });
    Shown::apply(&mut s.windows.get_mut(window).dialog, |dialog| {
        *dialog = Some(Dialog::CatalogReview(review));
        true
    });
    // New ticks may call for a read, which the next poll sends.
    s.wake_for_poll();
    Some(answer)
}

/// What a press on `dialog` is checked against now: for a review on a
/// paired computer, that computer's link and list. The installed list is
/// copied, so the gate can be asked while it is held.
fn now_parts(
    s: &App,
    dialog: &rules::Opened,
) -> (
    Option<u64>,
    bool,
    u64,
    Option<
        alfonso_core::wire::projects::kinds::Answer<
            Vec<alfonso_core::wire::projects::kinds::Installed>,
        >,
    >,
) {
    if let Some(fingerprint) = remote::fingerprint(dialog) {
        let now = remote::now(s, fingerprint, None);
        return (
            now.connection,
            now.inventory.current,
            now.inventory.revision,
            now.inventory.answer.cloned(),
        );
    }
    let catalog = &s.data.cloud_catalog;
    let (connection, current, revision) = review_facts(catalog);
    (connection, current, revision, catalog.installed.clone())
}

/// Makes the approval `drawn` drew for the opening `id` the one attempt that
/// goes out, while core finds nothing it rested on changed and `allows` lets
/// its operation through ([`rules::Opened::dispatch`]).
fn approved(
    s: &mut App,
    window: WindowId,
    id: u64,
    drawn: &Drawn,
    allows: impl FnOnce(&mut App, &alfonso_core::gate::Operation) -> bool,
) -> Option<Result<rules::Sent, rules::Held>> {
    let review = opened(s, window).filter(|review| review.opening_id() == id)?;
    let origin = shown_origin(s, &review.dialog);
    let (connection, current, revision, installed) = now_parts(s, &review.dialog);
    with_review_in(s, window, id, |s, review, attempts| {
        let now = Now {
            origin: origin.as_ref(),
            connection,
            inventory: Inventory {
                answer: installed.as_ref(),
                current,
                revision,
            },
        };
        review
            .dialog
            .dispatch(drawn, &now, attempts, |operation| allows(s, operation))
    })
}

/// Install (or Update), drawn as `drawn` for the opening `id`: sends exactly
/// that approval, once, when core finds nothing it rested on changed and
/// the input gate lets this press through. Anything else sends nothing, and
/// the next frame draws what stands now.
///
/// Approve on an approval here also needs, at the press, the pin its review
/// was prepared on, still current, and the same proof of this computer the
/// frame drew; it goes out once over that pin, bound to its opening.
pub(crate) fn install_pressed(s: &mut App, id: u64, drawn: &Drawn, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let press = s.press_kind(INSTALL, tx);
    let window = s.windows.id_of(tx.window_key());
    let Some(review) = opened(s, window).filter(|review| review.opening_id() == id) else {
        tx.instant();
        return;
    };
    if !signed::same_declaration(s, review) {
        return;
    }
    // Permissions that count on several computers go only signed, and a
    // picture's ticks sign nothing.
    let signing = signed::signing(s, review);
    let signs = matches!(signing, signed::Signing::Ready(_));
    if !signing.allows() || matches!(signing, signed::Signing::Sample) {
        tx.instant();
        return;
    }
    let paired = remote::fingerprint(&review.dialog).is_some();
    let local = review.dialog.opening().operation == Operation::ApproveHere && !paired;
    let origin = shown_origin(s, &review.dialog);
    // The computer goes by another name than the review shows: the review
    // ends unsent, whatever the frame drew.
    if remote::renamed(s, review) && review.dialog.attempt_key().is_none() {
        alfonso_core::log_line!(
            "catalog review: the press on Approve sent nothing: the paired computer was renamed"
        );
        with_review(s, id, tx, |_, review, _| {
            review.dialog.approval_target_changed()
        });
        tx.instant();
        return;
    }
    if paired && origin.is_none() {
        alfonso_core::log_line!(
            "catalog review: the press on Approve sent nothing: the paired computer's link changed"
        );
        tx.instant();
        return;
    }
    let catalog = Shown::peek(&s.data.cloud_catalog);
    let pinned = match catalog.approval_pin() {
        ApprovalPinState::Ready(pin)
            if local && catalog.reviews.approval_pin_for_opening(id).as_ref() == Some(&pin) =>
        {
            Some(pin)
        }
        _ => None,
    };
    if local && (pinned.is_none() || origin.is_none()) {
        alfonso_core::log_line!(
            "catalog review: the press on Approve sent nothing: no current pin or proof of this computer"
        );
        tx.instant();
        return;
    }
    if signs {
        let (connection, current, revision, installed) = now_parts(s, &review.dialog);
        let now = Now {
            origin: origin.as_ref(),
            connection,
            inventory: Inventory {
                answer: installed.as_ref(),
                current,
                revision,
            },
        };
        signed::pressed(s, window, id, drawn, &now, press);
        tx.instant();
        return;
    }
    let waiting = (matches!(
        review.dialog.opening().operation,
        Operation::Add | Operation::Update
    ) || paired)
        .then(|| {
            let (view, _, drawn) = shown(s, review);
            (view, drawn)
        });
    let sent = approved(s, window, id, drawn, |s, operation| {
        s.allows_press(window, INSTALL, operation, press)
    });
    match sent {
        Some(Ok(sent)) => match (pinned, origin) {
            (Some(pin), Some(origin)) => reads::send_approval(s, sent, Some(id), pin, origin),
            _ => {
                if waiting.is_some()
                    && let Some(Dialog::CatalogReview(opened)) =
                        &mut *s.windows.get_mut(window).dialog
                {
                    opened.waiting_install = waiting;
                    crate::ui::focus(tx, INSTALL);
                }
                reads::send(s, sent);
            }
        },
        Some(Err(why)) => {
            alfonso_core::log_line!("catalog review: the press on Install sent nothing: {why:?}")
        }
        None => {}
    }
    tx.instant();
}

/// Try again, Review again or Check status, as drawn for the opening `id`:
/// only while the review still offers exactly that. None of them approves
/// anything or sends an approval again. For an approval here, Try again
/// and Review again prepare afresh only over the pin current now, and
/// Check status reads only the computer the approval went to, by its key.
pub(crate) fn act_pressed(s: &mut App, id: u64, act: Act, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(review) = opened(s, window).filter(|review| review.opening_id() == id) else {
        tx.instant();
        return;
    };
    let paired = remote::fingerprint(&review.dialog).is_some();
    let local = review.dialog.opening().operation == Operation::ApproveHere;
    let origin = shown_origin(s, &review.dialog);
    // A new review is never prepared under a name the computer no longer
    // has: the review ends instead. Check status still reads, by the sent
    // approval's key, on the computer it went to.
    if act != Act::CheckStatus
        && remote::renamed(s, review)
        && review.dialog.attempt_key().is_none()
    {
        with_review(s, id, tx, |_, review, _| {
            review.dialog.approval_target_changed()
        });
        tx.instant();
        return;
    }
    // A review on a paired computer rests on that computer's link, not on
    // this computer's pin.
    let pin = match Shown::peek(&s.data.cloud_catalog).approval_pin() {
        ApprovalPinState::Ready(pin) if local && !paired => Some(pin),
        _ => None,
    };
    let (connection, current, revision, installed) = now_parts(s, &review.dialog);
    let asked = with_review(s, id, tx, |_, review, attempts| {
        let now = Now {
            origin: origin.as_ref(),
            connection,
            inventory: Inventory {
                answer: installed.as_ref(),
                current,
                revision,
            },
        };
        let offered = review
            .dialog
            .view(attempts, &now)
            .point
            .and_then(|point| point.act);
        if offered != Some(act) {
            return (None, None);
        }
        match act {
            Act::TryAgain | Act::ReviewAgain if !local => {
                review.queries.clear();
                (review.dialog.again(attempts), None)
            }
            // With no pin to prepare over, the review stays as it is rather
            // than waiting on a request that can't go out.
            Act::TryAgain | Act::ReviewAgain if pin.is_none() && !paired => (None, None),
            Act::TryAgain | Act::ReviewAgain => {
                review.queries.clear();
                (review.dialog.again_approval(attempts, &now), None)
            }
            Act::CheckStatus => (None, review.dialog.check_status_on(attempts, now.origin)),
        }
    });
    if let Some((asked, sent)) = asked {
        if let Some(asked) = asked {
            match pin {
                Some(pin) => reads::ask_approval(s, id, asked, pin),
                None => reads::ask(s, id, asked),
            }
        }
        if let Some(sent) = sent {
            reads::send(s, sent);
        }
    }
    tx.instant();
}

fn select_tab(s: &mut App, id: u64, shown: &ReviewId, details: bool, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    with_review_in(s, window, id, |_, opened, _| {
        if opened.dialog.reviewed().is_some_and(|r| {
            r.opening().operation == Operation::Update && r.review().review_id == *shown
        }) {
            opened.details_tab = details.then(|| shown.clone());
            tx.scroll_to_y("dialog-content", 0.);
        }
    });
}

/// Opens or folds `fold` in the review of the opening `id` over the window
/// `window`. A script or a comparison is read only when its disclosure
/// opens, and only once.
pub(super) fn toggle(s: &mut App, window: WindowId, id: u64, fold: Disclosure) {
    let asked = with_review_in(s, window, id, |_, review, _| {
        let dialog = &mut review.dialog;
        match &fold {
            Disclosure::Details(package, version) => {
                let shown = dialog.reviewed()?;
                let key = (
                    shown.review().review_id.to_string(),
                    package.clone(),
                    version.clone(),
                );
                if !review.details.remove(&key) {
                    review.details.insert(key);
                }
                None
            }
            Disclosure::Source(source_ref) => {
                let open = dialog
                    .reviewed()
                    .is_some_and(|shown| shown.script(source_ref) != rules::Disclosure::Closed);
                if open {
                    dialog.close_script(source_ref);
                    None
                } else {
                    dialog.open_script(source_ref)
                }
            }
            Disclosure::Compare(package) => {
                let open = dialog
                    .reviewed()
                    .is_some_and(|shown| shown.comparison(package) != rules::Disclosure::Closed);
                if open {
                    dialog.close_comparison(package);
                    None
                } else {
                    dialog.open_comparison(package)
                }
            }
        }
    });
    if let Some(Some(asked)) = asked {
        reads::ask(s, id, asked);
    }
}

/// Try again inside an open disclosure whose read got no answer: the same
/// read once more.
pub(super) fn retry(s: &mut App, id: u64, fold: Disclosure, tx: &mut Tx) {
    let asked = with_review(s, id, tx, |_, review, _| match &fold {
        Disclosure::Source(source_ref) => review.dialog.retry_script(source_ref),
        Disclosure::Compare(package) => review.dialog.retry_comparison(package),
        Disclosure::Details(..) => None,
    });
    if let Some(Some(asked)) = asked {
        reads::ask(s, id, asked);
    }
    tx.instant();
}

/// Picks or unpicks option `option` of the list `list` in the review of
/// the opening `id`. Nothing is sent and the review stays; only what
/// Install would approve changes, so a press drawn before is refused.
pub(super) fn pick(s: &mut App, id: u64, list: &str, option: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    with_review(s, id, tx, |_, review, attempts| {
        signed::toggle(review, |dialog| {
            dialog.toggle_pick(list, option, attempts, &mut outbox::new_id)
        })
    });
    tx.instant();
}

/// Allows the new access of the flow `package` in the review of the opening
/// `id`, or takes that back. As with [`pick`], nothing is sent.
pub(super) fn allow(s: &mut App, id: u64, package: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    with_review(s, id, tx, |_, review, attempts| {
        review
            .dialog
            .toggle_access(package, attempts, &mut outbox::new_id)
    });
    tx.instant();
}

/// Try again, under a list whose permissions couldn't be prepared, in the
/// review of the opening `id`. It approves nothing.
pub(super) fn signs_again(s: &mut App, id: u64, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    with_review(s, id, tx, |_, review, _| {
        signed::again(review);
    });
    tx.instant();
}

/// Return on the dialog itself approves what the last frame drew, as Install
/// would; on any of its controls it is that control's own press, which the
/// control takes. Every other key is left to the dialog.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods == Mods::default()
        && ev.key == Key::Enter
        && crate::panes::sign_ins::card_setup_shown(s, s.windows.id_of(tx.window_key()))
    {
        // A sign-in step stands in the review's place: Return never
        // approves the review under it.
        return tx.focused() == Some(crate::dialog::SURFACE);
    }
    if ev.key != Key::Enter || ev.mods != Mods::default() {
        return false;
    }
    if tx.focused() != Some(crate::dialog::SURFACE) {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(review) = opened(s, window) else {
        return false;
    };
    let id = review.opening_id();
    if let Some(offer) = review.lasting.setup_drawn.offer() {
        if let Some(step) = offer.step {
            signed::setup_pressed(s, id, &step, tx);
        }
        return true;
    }
    let Some(drawn) = review.drawn.clone() else {
        return true;
    };
    let (view, _, _) = shown(s, review);
    if view.on_return(Focus::Surface) == Some(Press::Confirm) {
        install_pressed(s, id, &drawn, tx);
    }
    true
}
