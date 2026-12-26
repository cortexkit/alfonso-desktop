//! What a saved choice is like on each computer: the package at the version
//! saved, and each other package the review brought, from that computer's
//! own installed list. This computer's list is the Catalog's own read; each
//! paired computer's is read over its own connection while a result is
//! shown. A computer with no connection now reads as offline; one whose
//! list hasn't answered, or couldn't be read, as status unknown. No
//! computer's list ever stands in for another's.
//!
//! The same list stands in the review dialog once the choice is saved and
//! on the package's side pane after it closes. In the dialog, each computer
//! that still needs an approval has its own Review…, which opens the review
//! of approving there, over that computer's own connection, so it is always
//! clear which computer a review covers. An approval has a separate
//! receipt, never a new choice for the other computers.

use alfonso_core::panes::catalog::approval;
use alfonso_core::panes::catalog::review::Attempt;
use alfonso_core::panes::catalog::review::computers::{self, Reading, Ready};
use alfonso_core::wire::projects::review::PackageRef;
use rune::{Cursor, El, Tx, col, row};

use super::Opened;
use crate::icons;
use crate::panes::ask_dialog::approval_view::{self as sheet, sections};
use crate::source::catalog_reads::reviews::Listed;
use crate::source::catalog_reads::reviews::remote as link;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, PACKAGE_ICON, PACKAGE_STATUS_ICON, S4, S6, S8, S10, S12, TEXT, TITLE,
};

/// The caption over the computers.
pub(crate) const COMPUTERS: &str = "Computers";
#[cfg(test)]
pub(crate) const THIS_COMPUTER: &str = "This computer";
/// The button on a computer's row that opens the review of approving there.
pub(crate) const REVIEW: &str = "Review\u{2026}";

/// The key of the row of the `at`th computer in the dialog.
pub(crate) fn row_key(at: usize) -> String {
    format!("catalog-review-computer-{at}")
}

/// The key of the same row on the package's side. The dialog stands over the
/// side, and the keyboard comes back to a row by its key: under one key for
/// both it would go to the one behind the dialog.
pub(crate) fn side_row_key(at: usize) -> String {
    format!("catalog-side-computer-{at}")
}

/// The key of the `at`th computer's Review….
pub(crate) fn review_key(at: usize) -> String {
    format!("catalog-review-computer-{at}-review")
}

/// Which computer a row is of: this one, or the paired computer with this
/// fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    Here,
    Paired(String),
}

/// One computer's name and what it says of the saved choice.
struct Shown {
    place: Place,
    name: String,
    /// The name its review gives it: "Review for Workshop".
    called: String,
    status: Ready,
    reasons: Vec<String>,
}

/// What each computer says of the last choice of `package` saved from the
/// computer `route` names: this computer first, then the paired computers
/// that still need approval, then the others, then those offline, each
/// group by name. None before a choice of it was saved this session.
///
/// `here` is this computer's name as the directory gives it, or none.
fn fleet(s: &App, attempt: &Attempt, here: Option<String>) -> Vec<Shown> {
    let catalog = &s.data.cloud_catalog;
    let root = attempt.subject();
    let parts = &attempt.parts;
    let mut list = Vec::new();
    let shown = |place, name: String, called: String, reading| {
        computers::computer(reading, &root, parts).map(|computer| Shown {
            reasons: computer.fleet_reasons(reading, &root),
            place,
            name,
            called,
            status: computer.fleet_status().clone(),
        })
    };
    let name = here;
    list.extend(shown(
        Place::Here,
        approval::here_label(name.as_deref()),
        name.unwrap_or_else(|| alfonso_core::panes::catalog::review::words::THIS_COMPUTER.into()),
        local_reading(s),
    ));
    let mut paired: Vec<(String, String)> = s
        .data
        .links
        .paired_computers()
        .into_iter()
        .map(|computer| (super::remote::name(s, &computer), computer))
        .collect();
    paired.sort();
    let mut others = Vec::new();
    for (name, fingerprint) in paired {
        let reading = if s.data.computer_bindings.get(&fingerprint).is_none() {
            Reading::Offline
        } else {
            match catalog.reviews.paired.get(&fingerprint) {
                Some((_, Listed::Read(rows))) => Reading::Rows(rows),
                _ => Reading::Unread,
            }
        };
        others.extend(shown(
            Place::Paired(fingerprint),
            name.clone(),
            name,
            reading,
        ));
    }
    // A stable sort keeps each group in name order.
    others.sort_by_key(|row| match row.status {
        Ready::NeedsApproval => 0,
        Ready::Offline => 2,
        _ => 1,
    });
    list.extend(others);
    list
}

fn local_reading(s: &App) -> Reading<'_> {
    match &s.data.cloud_catalog.readiness_here {
        Some(Ok(rows)) => Reading::Rows(rows),
        _ => Reading::Unread,
    }
}

/// The computers' results under their caption; none before a choice was
/// saved.
pub(crate) fn list(s: &InWindow, route: &str, package: &str) -> Option<El> {
    let attempt = s
        .data
        .cloud_catalog
        .reviews
        .attempts
        .saved_fleet(route, package)?;
    let here = super::super::approval_computer_name(s);
    Some(rows(s, &fleet(s, attempt, here), None, false))
}

/// A dialog reports only its own attempt, even if a newer result exists. A
/// saved choice's result offers each computer that still needs approval its
/// own Review…, for the dialog `opened` that shows it.
///
/// Below the narrow breakpoint (`narrow`) each computer's row sits closer.
pub(crate) fn attempt(
    s: &InWindow,
    opened: &Opened,
    attempt: &Attempt,
    narrow: bool,
) -> Option<El> {
    if !attempt.is_saved() {
        return None;
    }
    if attempt.tuple.operation.is_fleet() {
        return Some(rows(
            s,
            &fleet(s, attempt, opened.computer.clone()),
            Some(opened),
            narrow,
        ));
    }
    if let Some(fingerprint) = link::fingerprint(&attempt.tuple.route) {
        return Some(sheet::panel(&s.palette).child(paired_receipt(
            s,
            attempt,
            fingerprint,
            narrow,
        )));
    }
    let (_, current, revision) = crate::source::catalog_reads::review_facts(&s.data.cloud_catalog);
    let reading = if current {
        local_reading(s)
    } else {
        Reading::Unread
    };
    // The saved sentence and this row must name the same computer, even
    // after a reconnect to a different computer with the same display name.
    let origin = super::approval_origin(&s.data);
    let receipt = computers::receipt(attempt, origin.as_ref(), revision, reading)?;
    let row = Shown {
        place: Place::Here,
        name: if receipt.this_computer {
            approval::here_label(attempt.computer_name.as_deref())
        } else {
            receipt.name.into()
        },
        called: receipt.name.into(),
        status: receipt.status,
        reasons: receipt.reasons,
    };
    Some(sheet::panel(&s.palette).child(computer_row(s, row_key(0), &row, None, narrow)))
}

/// The receipt's one row for an approval saved on the paired computer
/// `fingerprint`: its readiness from its own list read after the approval
/// was saved, and only while that computer is the one it went to.
fn paired_receipt(s: &App, attempt: &Attempt, fingerprint: &str, narrow: bool) -> El {
    let current = link::origin(s, fingerprint);
    let inventory = link::inventory(s, fingerprint);
    let reading = match s.data.cloud_catalog.reviews.paired.get(fingerprint) {
        Some((_, Listed::Read(rows))) if inventory.current => Reading::Rows(rows),
        _ if current.is_none() => Reading::Offline,
        _ => Reading::Unread,
    };
    let name = approval::computer_of(attempt).to_owned();
    let (status, reasons) =
        match computers::receipt(attempt, current.as_ref(), inventory.revision, reading) {
            Some(receipt) => (receipt.status, receipt.reasons),
            None => (Ready::Unknown, Vec::new()),
        };
    let (status, reasons) = match reading {
        Reading::Offline => (Ready::Offline, vec![computers::OFFLINE_ASIDE.into()]),
        _ => (status, reasons),
    };
    let row = Shown {
        place: Place::Paired(fingerprint.to_owned()),
        called: name.clone(),
        name,
        status,
        reasons,
    };
    computer_row(s, row_key(0), &row, None, narrow)
}

fn rows(s: &InWindow, computers: &[Shown], opened: Option<&Opened>, narrow: bool) -> El {
    let p = &s.palette;
    let mut rows = col().w_full().min_w(0.);
    for (at, one) in computers.iter().enumerate() {
        let review = opened.and_then(|opened| {
            (one.status == Ready::NeedsApproval).then(|| review_button(s, opened, at, one))
        });
        let key = if opened.is_some() {
            row_key(at)
        } else {
            side_row_key(at)
        };
        let line = computer_row(s, key, one, review, narrow);
        rows = rows.child(if at == 0 {
            line
        } else {
            sections::divide(line, p)
        });
    }
    col()
        .key("catalog-review-computers")
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(sheet::caption(s, COMPUTERS))
        .child(sheet::panel(p).child(rows))
        .children(
            computers
                .iter()
                .any(|row| row.status == Ready::NeedsApproval)
                .then(|| {
                    sheet::words(s, approval::EACH_COMPUTER, BODY, p.ink_2)
                        .px(super::draw::LINE_INSET)
                        .key("catalog-review-each-computer")
                }),
        )
}

/// Review… on the `at`th computer's row, `one`, of the result `opened`
/// shows: pressable while that computer offers exactly one release to
/// approve from that result now, and acting only for that computer, its
/// connection as drawn and that release. Its spoken label names the
/// computer.
fn review_button(s: &InWindow, opened: &Opened, at: usize, one: &Shown) -> El {
    let p = &s.palette;
    let id = opened.opening_id();
    let pane = opened.pane;
    let control = review_key(at);
    let offer = offer_of(s, s.id(), opened, one);
    let saved = opened.dialog.attempt_key().map(str::to_owned);
    let button = super::super::command(p, REVIEW, Weight::Plain, Size::Form, offer.is_some())
        .key(control.clone())
        .tab_index(crate::dialog::BODY_TAB)
        .label(format!("Review for {}", one.called));
    match (offer, saved) {
        (Some((subject, place)), Some(saved)) => crate::ui::pressable(
            button.cursor(Cursor::Pointer),
            move |s: &mut App, tx: &mut Tx| {
                review_pressed(s, id, pane, &control, &subject, place.as_ref(), &saved, tx)
            },
        ),
        _ => button.disabled(true),
    }
}

/// What `one`'s Review… would open now, in the result `opened` shows over
/// the window `window`: the release to approve, and for a paired computer
/// its fingerprint and what its Review… was drawn for. None while it can't
/// be pressed.
type Offer = (PackageRef, Option<(String, super::remote::Offer)>);

fn offer_of(s: &App, window: WindowId, opened: &Opened, one: &Shown) -> Option<Offer> {
    if one.status != Ready::NeedsApproval {
        return None;
    }
    match &one.place {
        Place::Here => super::saved_subject(s, opened)
            .filter(|_| super::super::approval_enabled(s, window))
            .map(|subject| (subject, None)),
        Place::Paired(fingerprint) => opened
            .dialog
            .attempt_key()
            .and_then(|key| super::remote::offer(s, fingerprint, key))
            .map(|offer| (offer.subject.clone(), Some((fingerprint.clone(), offer)))),
    }
}

/// Where the keyboard goes once the review `review` opened from a row of
/// the result `result` closes over the window `window`: back to that row's
/// Review… while it can still be pressed, or else to the row itself.
pub(crate) fn focus_after_review(
    s: &App,
    window: WindowId,
    review: &Opened,
    result: &Opened,
) -> Option<String> {
    // Only a review opened from a row's Review… goes back to a row. Rows
    // stand in status order, so the row is found by the computer the review
    // was for, not where its Review… stood.
    review
        .return_focus
        .strip_prefix("catalog-review-computer-")?
        .strip_suffix("-review")?;
    let place = match link::fingerprint(&review.dialog.opening().route) {
        Some(fingerprint) => Place::Paired(fingerprint.to_owned()),
        None => Place::Here,
    };
    let attempt = s
        .data
        .cloud_catalog
        .reviews
        .attempts
        .get(result.dialog.attempt_key()?)?;
    if !attempt.tuple.operation.is_fleet() {
        return None;
    }
    let attempt = attempt.of_package(&result.dialog.opening().package);
    let rows = fleet(s, &attempt, result.computer.clone());
    let (at, one) = rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.place == place)?;
    Some(if offer_of(s, window, result, one).is_some() {
        review_key(at)
    } else {
        row_key(at)
    })
}

/// A press on a row's Review…, as drawn: for this computer, or for the
/// paired computer as its Review… was drawn.
#[allow(clippy::too_many_arguments)]
fn review_pressed(
    s: &mut App,
    id: u64,
    pane: u64,
    control: &str,
    subject: &PackageRef,
    paired: Option<&(String, super::remote::Offer)>,
    saved: &str,
    tx: &mut Tx,
) {
    match paired {
        None => super::review_here_pressed(s, id, control.to_owned(), subject, tx),
        Some((fingerprint, drawn)) => {
            super::remote::open(s, pane, control.to_owned(), fingerprint, drawn, saved, tx)
        }
    }
}

/// One computer: its name, why it says what it says, its status, and its
/// Review… when it has one.
fn computer_row(s: &App, key: String, one: &Shown, review: Option<El>, narrow: bool) -> El {
    let p = &s.palette;
    let status = &one.status;
    let (mark, ink) = match status {
        Ready::Ready => (&icons::CIRCLE_CHECK, p.ok),
        Ready::NeedsApproval => (&icons::CIRCLE_ALERT, p.page_warning),
        Ready::Unavailable => (&icons::CIRCLE_ALERT, p.page_warning),
        // It didn't work, which the clock of a version on its way wouldn't
        // say, but the computer tries again by itself: a warning colour
        // would tell the person to do something.
        Ready::Failed(_) => (&icons::CIRCLE_ALERT, p.ink_3),
        Ready::Waiting(_) => (&icons::CLOCK, p.ink_3),
        Ready::Unknown => (&icons::CIRCLE_QUESTION_MARK, p.ink_3),
        Ready::Offline => (icons::module_icon(Some("wifi-off")), p.ink_3),
    };
    row()
        .key(key)
        // The keyboard comes back here once a review this row opened
        // closes and the row no longer offers one; Tab passes it by.
        .focusable(true)
        .tab_index(-1)
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S12)
        .px(S12)
        .py(if narrow { S6 } else { S10 })
        .role("group")
        .label(format!("{}: {}", one.name, status.words()))
        .child(icon(&icons::MONITOR, PACKAGE_ICON, p.ink_3).a11y_hidden())
        .child(
            col()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .gap(S4)
                .child(sheet::words(s, &one.name, TITLE, p.ink))
                .children(
                    one.reasons
                        .iter()
                        .map(|line| sheet::words(s, line, BODY, p.ink_3)),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(S4)
                .child(icon(mark, PACKAGE_STATUS_ICON, ink).a11y_hidden())
                .child(sheet::words(s, status.words(), TEXT, ink)),
        )
        .children(review)
}
