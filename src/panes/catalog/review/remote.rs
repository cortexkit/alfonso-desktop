//! The review of approving a release on a paired computer, from that
//! computer's row in a saved Installation result.
//!
//! It is the same dialog as an approval on this computer, with the same
//! rules in core, over that computer's own link: its review is prepared and
//! read there, its Approve goes there once through this window's input
//! gate, and Check status reads the status there by the approval's key.
//! What the dialog checks a press against is that computer's own installed
//! list, read over the same link; this computer's list never stands in for
//! it. A link that drops or comes back, or a pairing that changes, retires
//! the review and its press: the dialog says the review is out of date, and
//! nothing is sent again.

use std::collections::HashSet;

use alfonso_core::panes::catalog::review::{
    self as rules, AttemptOrigin, Inventory, Noun, Now, Opening, Operation, ReviewKey,
};
use alfonso_core::wire::outbox;
use alfonso_core::wire::projects::kinds::Local;
use alfonso_core::wire::projects::review::PackageRef;
use rune::Tx;

use super::{Opened, opened, pending_of};
use crate::dialog::Dialog;
use crate::dialog::one_holder::Held;
use crate::shown::Shown;
use crate::source::catalog_reads::reviews::{self as reads, Arrival, remote as link};
use crate::state::{App, WindowId};

/// The paired computer `dialog` reviews an approval on; none for one on
/// this computer, and for an install or an update.
pub(crate) fn fingerprint(dialog: &rules::Opened) -> Option<&str> {
    let opening = dialog.opening();
    (opening.operation == Operation::ApproveHere)
        .then(|| link::fingerprint(&opening.route))
        .flatten()
}

/// The name a paired computer's row and its review give it: the label the
/// Projects place gives it ([`link::identity`]), which adds the start of
/// its machine id where another computer has the same name or it has
/// none. While the computer can't be told apart, the name it was paired
/// under, or "another computer"; it then offers no approval.
pub(crate) fn name(s: &App, fingerprint: &str) -> String {
    if let Some((_, label)) = link::identity(s, fingerprint) {
        return label;
    }
    s.data
        .computer_label(fingerprint)
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != fingerprint)
        .unwrap_or("another computer")
        .to_owned()
}

/// Whether the paired computer `opened` reviews an approval on is no
/// longer shown as the review shows it: it can't be told apart any more,
/// its link now reaches another machine, or its label changed (renamed,
/// or another computer now has its name or no longer does). The review
/// names the computer it approves for; once that label stands for another
/// computer, or this one goes by another, it no longer says plainly which
/// computer it covers.
pub(crate) fn renamed(s: &App, opened: &Opened) -> bool {
    let route = &opened.dialog.opening().route;
    let Some((fingerprint, machine)) = fingerprint(&opened.dialog).and(link::target(route)) else {
        return false;
    };
    link::identity(s, fingerprint).is_none_or(|(now, label)| {
        now != machine || opened.computer.as_deref() != Some(label.as_str())
    })
}

/// The facts a frame of a review on `fingerprint`, and a press on it, rest
/// on: the computer's link now, by its number, and its installed list.
pub(super) fn now<'a>(s: &'a App, fingerprint: &str, origin: Option<&'a AttemptOrigin>) -> Now<'a> {
    Now {
        connection: link::origin(s, fingerprint).map(|origin| origin.connection),
        origin,
        inventory: link::inventory(s, fingerprint),
    }
}

/// The proof of the link a frame of `dialog`, a review on `fingerprint`,
/// and a press on it rest on: the computer's link now. An approval sent
/// whose outcome isn't known takes it only while it is the same computer
/// the approval went to.
pub(super) fn shown_origin(
    s: &App,
    dialog: &rules::Opened,
    fingerprint: &str,
) -> Option<AttemptOrigin> {
    let current = link::origin(s, fingerprint)?;
    if let Some(key) = dialog.attempt_key() {
        let attempt = s.data.cloud_catalog.reviews.attempts.get(key)?;
        if !attempt.is_on(Some(&current)) {
            return None;
        }
    }
    Some(current)
}

/// What a paired computer's Review… offers, as it was drawn: the release
/// to approve, the link's number, and the machine id and label the
/// computer was shown by. A press opens a review only while all four are
/// still so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) subject: PackageRef,
    pub(crate) number: u64,
    pub(crate) machine: String,
    pub(crate) label: String,
}

/// The release `fingerprint` can approve now from the saved result under
/// `saved`, and the link, list and identity that offer rests on: none
/// unless the computer can be told apart from every other, its link is up
/// and its complete list, read over that link, still offers one.
pub(crate) fn offer(s: &App, fingerprint: &str, saved: &str) -> Option<Offer> {
    let (machine, label) = link::identity(s, fingerprint)?;
    let origin = link::origin(s, fingerprint)?;
    let inventory = link::inventory(s, fingerprint);
    if !inventory.current {
        return None;
    }
    let attempt = s.data.cloud_catalog.reviews.attempts.get(saved)?;
    // A result of several updates has no one release to approve there.
    if !attempt.moved.is_empty() {
        return None;
    }
    let subject = attempt.approval_subject(&inventory)?;
    inventory.affected_approval(&subject)?;
    Some(Offer {
        subject,
        number: origin.connection,
        machine,
        label,
    })
}

/// The kind of `subject` as `inventory` lists its selected row.
fn noun(inventory: &Inventory<'_>, subject: &PackageRef) -> Option<Noun> {
    inventory
        .answer?
        .read()?
        .iter()
        .find(|row| {
            row.name == subject.package
                && row.version == subject.version
                && matches!(row.local, Local::Selected(_))
        })
        .map(|row| Noun::of_review(&row.kind))
}

/// Review… on `fingerprint`'s row of the saved result under `saved`, drawn
/// as `drawn`: opens the review of approving its release on that computer
/// over the result, asking that computer for that one review and nothing
/// else. A press drawn for another link, another machine or label, or a
/// release the computer no longer offers, opens nothing.
pub(crate) fn open(
    s: &mut App,
    pane: u64,
    control: String,
    fingerprint: &str,
    drawn: &Offer,
    saved: &str,
    tx: &mut Tx,
) {
    let subject = &drawn.subject;
    if tx.key_repeat() {
        return;
    }
    let here = s.windows.id_of(tx.window_key());
    if opened(s, here).and_then(|opened| opened.dialog.attempt_key()) != Some(saved)
        || offer(s, fingerprint, saved).as_ref() != Some(drawn)
    {
        return;
    }
    let Some(origin) = link::origin(s, fingerprint) else {
        return;
    };
    let Some(limit) = s
        .data
        .cloud_catalog
        .reviews
        .attempts
        .get(saved)
        .map(rules::Attempt::releases)
    else {
        return;
    };
    let Some(noun) = noun(&link::inventory(s, fingerprint), subject) else {
        return;
    };
    let route = link::route(fingerprint, &drawn.machine);
    let held = Held::CatalogReview {
        review: ReviewKey::ApproveHere {
            route: route.clone(),
            subject: subject.clone(),
            origin: origin.clone(),
        },
        attempt: None,
    };
    let computer = drawn.label.clone();
    let mut first = None;
    let landed = super::open_covering(s, &held, tx, control.clone(), |s| {
        let id = Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .next_opening();
        let opening = Opening {
            route,
            operation: Operation::ApproveHere,
            package: subject.package.clone(),
            version: subject.version.clone(),
            id,
        };
        let (dialog, asked) = rules::Opened::open_approval(
            opening,
            noun,
            origin,
            Some(computer.clone()),
            &link::inventory(s, fingerprint),
            Some(limit),
            &s.data.cloud_catalog.reviews.attempts,
        )?;
        Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .open_remote(id, fingerprint);
        first = asked.map(|asked| (id, asked));
        Some(Dialog::CatalogReview(Box::new(Opened {
            dialog,
            queries: Default::default(),
            return_focus: control,
            pane,
            details: HashSet::new(),
            details_tab: None,
            drawn: None,
            waiting_install: None,
            computer: Some(computer),
            signs: Default::default(),
            lasting: Default::default(),
        })))
    });
    // The read goes out once the dialog that waits for it is in place.
    if let Some((id, asked)) = first {
        reads::ask(s, id, asked);
    }
    if landed.is_some_and(|landed| landed.window() == here) {
        crate::ui::focus(tx, crate::dialog::SURFACE);
        tx.instant();
    }
}

/// The window's poll step for a review on a paired computer: retires the
/// review once the computer's link is not the one it was opened on, takes
/// the answers to its reads, follows its approval's ending, sends what that
/// calls for over that link, and records what the next frame draws.
/// Returns whether the dialog changed.
pub(super) fn poll(s: &mut App, window: WindowId) -> bool {
    let Some(opened) = opened(s, window) else {
        return false;
    };
    let id = opened.opening_id();
    let Some(fingerprint) = fingerprint(&opened.dialog).map(str::to_owned) else {
        return false;
    };
    let arrivals = Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .take_arrivals(id, None);
    let Some(Dialog::CatalogReview(mut opened)) =
        Shown::quiet(&mut s.windows.get_mut(window).dialog).take()
    else {
        return false;
    };
    let mut keys = outbox::new_id;
    let mut asks = Vec::new();
    let mut changed = !arrivals.is_empty();
    let link_now = link::origin(s, &fingerprint);
    let renamed = renamed(s, &opened);
    let failed = link::list_failed(s, &fingerprint);
    let attempts = &s.data.cloud_catalog.reviews.attempts;
    let full = now(s, &fingerprint, link_now.as_ref());
    let origin_shown = shown_origin(s, &opened.dialog, &fingerprint);
    let shown_now = Now {
        origin: origin_shown.as_ref(),
        ..full
    };
    let before = (
        opened.dialog.view(attempts, &shown_now),
        pending_of(&opened.dialog, attempts, &shown_now),
    );
    let dialog = &mut opened.dialog;
    if dialog.attempt_key().is_none() {
        // A review not sent yet ends for good once its computer goes by
        // another name; an approval already sent keeps its computer.
        if renamed {
            dialog.approval_target_changed();
        }
        asks.extend(dialog.poll_approval_reads(&full, failed, None, true));
    }
    for arrival in arrivals {
        asks.extend(match arrival {
            Arrival::Review(answered, ticket, reply) => {
                dialog.prepared_approval(&answered, ticket, *reply, &full.inventory, &mut keys);
                None
            }
            Arrival::Script(answered, ticket, reply) => {
                dialog.script_answered(&answered, ticket, *reply, &mut keys)
            }
            Arrival::Comparison(answered, ticket, reply) => {
                dialog.comparison_answered(&answered, ticket, *reply, &mut keys)
            }
            // Only this computer's own service reviews several updates.
            Arrival::Updates(..) => None,
        });
    }
    if dialog.attempt_key().is_some() {
        asks.extend(dialog.poll(attempts, &full, &mut keys));
    }
    let origin_shown = shown_origin(s, &opened.dialog, &fingerprint);
    let shown_now = Now {
        origin: origin_shown.as_ref(),
        ..full
    };
    let after = (
        opened.dialog.view(attempts, &shown_now),
        pending_of(&opened.dialog, attempts, &shown_now),
    );
    changed |= after != before || !asks.is_empty();
    let drawn = Some(opened.dialog.drawn(attempts, &shown_now));
    if opened.drawn != drawn {
        opened.drawn = drawn;
        changed = true;
    }
    *Shown::quiet(&mut s.windows.get_mut(window).dialog) = Some(Dialog::CatalogReview(opened));
    if changed {
        Shown::apply(&mut s.windows.get_mut(window).dialog, |_| true);
    }
    for asked in asks {
        reads::ask(s, id, asked);
    }
    changed
}
