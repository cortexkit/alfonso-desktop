//! "Update all…" on Settings' Updates page: the dialog that reviews every
//! listed package in one review and approves them with one press. The rules
//! are core's (`alfonso_core::panes::catalog::review::update_all`): this
//! file holds one opening, takes the answers to its reads at its window's
//! poll, and hands each press to core with what the frame drew.
//!
//! Opening asks for a review, and so does a tick; neither approves
//! anything. Update goes out once, at a press on exactly the packages the
//! frame drew, after core checked them again against what this computer has
//! installed and the input gate let the press through. Closing after that
//! cancels nothing: opening the dialog again shows how it stands. One window
//! at most shows it (`dialog::one_holder`). Reviews of several packages go
//! only to this computer's own service.

use alfonso_core::panes::catalog::review::computers::Reading;
use alfonso_core::panes::catalog::review::update_all::{self as rules, Drawn, Offer, View};
use alfonso_core::panes::catalog::review::{Act, AttemptState, Attempts, Inventory, Now};
use alfonso_core::panes::settings::updates::PackageUpdate;
use alfonso_core::wire::outbox;
use rune::Tx;

use crate::dialog::Dialog;
use crate::dialog::one_holder::{By, Held};
use crate::shown::Shown;
use crate::source::catalog_reads::reviews::{self as reads, Arrival, HERE};
use crate::source::catalog_reads::{discovered_updates, review_facts};
use crate::source::project_computers::approval_origin;
use crate::state::{App, WindowId};

pub(crate) use super::draw::update_all::draw;
pub(super) mod sight;

/// The button that approves the update.
pub(crate) const UPDATE: &str = "update-all-update";
/// The button that closes the dialog: Cancel, Close or Done.
pub(crate) const CANCEL: &str = "update-all-cancel";
/// Try again or Check status.
pub(crate) const ACT: &str = "update-all-act";
/// The part that scrolls.
pub(crate) const BODY_KEY: &str = "update-all-body";
pub(crate) const READ_ON: &str = "update-all-read-on";

pub(crate) fn details_key(package: &str) -> String {
    format!("update-all-details-{package}")
}

/// The box that adds `package`, whose access changes, to the update or takes
/// it out again.
pub(crate) fn tick_key(package: &str) -> String {
    format!("update-all-tick-{package}")
}

/// Review update… beside `package`, which isn't in the update.
pub(crate) fn review_key(package: &str) -> String {
    format!("update-all-review-{package}")
}

/// One opening of the dialog, over the window that holds it.
pub struct Opened {
    pub(crate) dialog: rules::Updates,
    /// The rows and footer this opening drew when Update was pressed.
    waiting_update: Option<(View, Drawn)>,
    sight: sight::Sight,
    /// The button that opened it, which has the keyboard back once the
    /// dialog closes.
    pub(crate) return_focus: String,
    /// The Settings pane that button is in.
    pub(crate) pane: u64,
}

impl Opened {
    pub(crate) fn held() -> Held {
        Held::CatalogUpdates
    }

    /// An opening for a scene (a named state of the window, drawn for
    /// pictures and tests), which no button opened.
    pub(crate) fn scene(dialog: rules::Updates) -> Self {
        Self {
            dialog,
            waiting_update: None,
            sight: sight::Sight::default(),
            return_focus: String::new(),
            pane: 0,
        }
    }

    #[cfg(any(feature = "tooling", test))]
    pub(crate) fn scene_waiting(mut self, review: Option<(View, Drawn)>) -> Self {
        self.waiting_update = review;
        self
    }
}

/// The dialog open over the window `window`, if it is.
pub(crate) fn opened(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::UpdateAll(opened) => Some(opened),
        _ => None,
    }
}

/// "Update all…" in the Settings pane `pane`, drawn for `packages`: opens
/// the dialog over this window at once, asking this computer for one review
/// of them, or brings forward the window that already shows it.
pub(crate) fn open(
    s: &mut App,
    pane: u64,
    control: String,
    packages: &[PackageUpdate],
    tx: &mut Tx,
) {
    if tx.key_repeat() || packages.is_empty() {
        return;
    }
    let offers: Vec<Offer> = packages
        .iter()
        .map(|one| Offer {
            package: one.package.clone(),
            name: one.name.clone(),
            from: one.from.clone(),
            to: one.to.clone(),
        })
        .collect();
    let here = s.windows.id_of(tx.window_key());
    let landed = s.open_held(&Opened::held(), By::Press(tx), |s| {
        let id = Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .next_opening();
        let (dialog, asked) =
            rules::Updates::open(HERE, id, offers, &s.data.cloud_catalog.reviews.attempts);
        if let Some(asked) = asked {
            reads::ask_updates(s, id, asked);
        }
        Some(Dialog::UpdateAll(Box::new(Opened {
            dialog,
            waiting_update: None,
            sight: sight::Sight::default(),
            return_focus: control,
            pane,
        })))
    });
    if landed.is_some_and(|landed| landed.window() == here) {
        crate::ui::focus(tx, crate::dialog::SURFACE);
        tx.instant();
    }
}

/// What this computer's own installed list says is ready, for the rows of a
/// saved update.
fn here(s: &App) -> Reading<'_> {
    match &s.data.cloud_catalog.readiness_here {
        Some(Ok(rows)) => Reading::Rows(rows),
        _ => Reading::Unread,
    }
}

/// What the dialog `opened` shows now, and what its frame draws.
pub(crate) fn shown(s: &App, opened: &Opened) -> (View, Drawn) {
    let catalog = &s.data.cloud_catalog;
    let origin = approval_origin(&s.data);
    let (connection, current, revision) = review_facts(catalog);
    let now = Now {
        connection,
        origin: origin.as_ref(),
        inventory: Inventory {
            answer: catalog.installed.as_ref(),
            current,
            revision,
        },
    };
    let attempts = &catalog.reviews.attempts;
    let mut view = opened.dialog.view(attempts, &now, here(s));
    view.use_operator_prompt(s.data.operator_prompt());
    (view, opened.dialog.drawn(attempts, &now))
}

/// Paint the review until the apply gets its first answer. Input checks
/// still use the real attempt and never read this saved frame.
pub(super) fn waiting(s: &App, opened: &Opened) -> Option<(View, Drawn)> {
    let attempts = &s.data.cloud_catalog.reviews.attempts;
    let attempt = attempts.get(opened.dialog.attempt_key()?)?;
    (attempt.state == AttemptState::Sent)
        .then_some(opened.waiting_update.as_ref())
        .flatten()
        .cloned()
}

/// The window's poll step for its dialog: takes the answers to its reads,
/// follows what changed outside it, and sends what that calls for. Returns
/// whether the dialog changed.
pub(crate) fn poll(s: &mut App, tx: &Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window) else {
        return false;
    };
    let id = opened.dialog.id();
    let before = shown(s, opened);
    let arrivals = Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .take_arrivals(id, None);
    // Taken out of the window while the step runs, so it can be read against
    // the whole app; put back before anything is sent.
    let Some(Dialog::UpdateAll(mut opened)) =
        Shown::quiet(&mut s.windows.get_mut(window).dialog).take()
    else {
        return false;
    };
    let mut keys = outbox::new_id;
    let mut asks = Vec::new();
    for arrival in arrivals {
        if let Arrival::Updates(answered, ticket, reply, named) = arrival {
            asks.extend(
                opened
                    .dialog
                    .prepared(&answered, ticket, *reply, &named, &mut keys),
            );
        }
    }
    let catalog = &s.data.cloud_catalog;
    let origin = approval_origin(&s.data);
    let (connection, current, revision) = review_facts(catalog);
    let now = Now {
        connection,
        origin: origin.as_ref(),
        inventory: Inventory {
            answer: catalog.installed.as_ref(),
            current,
            revision,
        },
    };
    asks.extend(opened.dialog.poll(&catalog.reviews.attempts, &now));
    let changed = shown(s, &opened) != before || !asks.is_empty();
    *Shown::quiet(&mut s.windows.get_mut(window).dialog) = Some(Dialog::UpdateAll(opened));
    if changed {
        Shown::apply(&mut s.windows.get_mut(window).dialog, |_| true);
    }
    // Only the last request is sent: it took the place of any before it, and
    // the dialog takes no other's answer.
    if let Some(asked) = asks.pop() {
        reads::ask_updates(s, id, asked);
    }
    changed
}

/// Runs `act` on the dialog over the window `tx` runs in, when it is the
/// opening `id`'s, with the dialog and the session's approvals taken out of
/// the app while it runs, so it can also ask the input gate. The dialog is
/// drawn again afterwards.
fn with_dialog<R>(
    s: &mut App,
    id: u64,
    tx: &Tx,
    act: impl FnOnce(&mut App, &mut rules::Updates, &mut Attempts) -> R,
) -> Option<R> {
    let window = s.windows.id_of(tx.window_key());
    if opened(s, window).map(|opened| opened.dialog.id()) != Some(id) {
        return None;
    }
    let Some(Dialog::UpdateAll(mut opened)) =
        Shown::quiet(&mut s.windows.get_mut(window).dialog).take()
    else {
        return None;
    };
    let mut attempts =
        std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts);
    let answer = act(s, &mut opened.dialog, &mut attempts);
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        held.reviews.attempts = attempts;
        true
    });
    Shown::apply(&mut s.windows.get_mut(window).dialog, |dialog| {
        *dialog = Some(Dialog::UpdateAll(opened));
        true
    });
    Some(answer)
}

/// Update, drawn as `drawn` for the opening `id`: sends exactly that
/// approval, once, when core finds nothing it rested on changed and the
/// input gate lets this press through. Anything else sends nothing, and the
/// next frame draws what stands now.
pub(crate) fn update_pressed(s: &mut App, id: u64, drawn: &Drawn, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let press = s.press_kind(UPDATE, tx);
    let window = s.windows.id_of(tx.window_key());
    let was_drawn = opened(s, window).map(|opened| shown(s, opened));
    let origin = approval_origin(&s.data);
    // Copied, so the gate can be asked while the list is held.
    let installed = s.data.cloud_catalog.installed.clone();
    let (connection, current, revision) = review_facts(&s.data.cloud_catalog);
    let sent = with_dialog(s, id, tx, |s, dialog, attempts| {
        let now = Now {
            connection,
            origin: origin.as_ref(),
            inventory: Inventory {
                answer: installed.as_ref(),
                current,
                revision,
            },
        };
        dialog.dispatch(drawn, &now, attempts, |operation| {
            s.allows_press(window, UPDATE, operation, press)
        })
    });
    match sent {
        Some(Ok(sent)) => {
            if let Some(Dialog::UpdateAll(opened)) = &mut *s.windows.get_mut(window).dialog {
                opened.waiting_update = was_drawn;
                crate::ui::focus(tx, UPDATE);
            }
            reads::send(s, sent);
        }
        Some(Err(why)) => {
            alfonso_core::log_line!("catalog updates: the press on Update sent nothing: {why:?}");
        }
        None => {}
    }
    tx.instant();
}

/// Ticks or unticks `package` in the opening `id`. Nothing is approved: the
/// new set is reviewed first.
pub(crate) fn tick_pressed(s: &mut App, id: u64, package: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let asked = with_dialog(s, id, tx, |_, dialog, _| dialog.toggle(package));
    if let Some(Some(asked)) = asked {
        reads::ask_updates(s, id, asked);
    }
    tx.instant();
}

pub(super) fn details_pressed(s: &mut App, id: u64, package: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    Shown::apply(&mut s.windows.get_mut(window).dialog, |dialog| {
        let Some(Dialog::UpdateAll(opened)) = dialog else {
            return false;
        };
        opened.dialog.id() == id && opened.dialog.disclose(package)
    });
    tx.instant();
}

pub(super) fn read_on(s: &App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some(opened) = opened(s, window) {
        let (view, drawn) = shown(s, opened);
        let pending = view
            .rows
            .iter()
            .filter(|row| row.needs_sight && row.ticked == Some(true))
            .map(|row| row.package.as_str())
            .collect::<Vec<_>>();
        opened.sight.page(drawn.revisions().0, &pending, tx);
    }
}

/// Try again or Check status in the opening `id`, while it still offers
/// that. Neither approves anything or sends an approval again.
pub(crate) fn act_pressed(s: &mut App, id: u64, act: Act, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let origin = approval_origin(&s.data);
    let done = with_dialog(s, id, tx, |_, dialog, attempts| match act {
        Act::TryAgain => (dialog.again(), None),
        Act::CheckStatus => (None, dialog.check_status(attempts, origin.as_ref())),
        Act::ReviewAgain => (None, None),
    });
    if let Some((asked, sent)) = done {
        if let Some(asked) = asked {
            reads::ask_updates(s, id, asked);
        }
        if let Some(sent) = sent {
            reads::send(s, sent);
        }
    }
    tx.instant();
}

/// Review update… beside a package left out, drawn for its update from
/// `from` to `to`: closes this dialog and opens that package's own review,
/// while the service still offers exactly that update. Anything else leaves
/// the dialog as it is.
pub(crate) fn review_pressed(
    s: &mut App,
    id: u64,
    package: &str,
    from: &str,
    to: &str,
    tx: &mut Tx,
) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window).filter(|opened| opened.dialog.id() == id) else {
        return;
    };
    let (pane, control) = (opened.pane, opened.return_focus.clone());
    let choice = discovered_updates(s).and_then(|offers| {
        offers
            .rows()
            .iter()
            .filter_map(|row| row.choice())
            .find(|choice| choice.package == package && choice.from == from && choice.to == to)
            .cloned()
    });
    let Some(choice) = choice.filter(|choice| super::update_current(s, choice)) else {
        return;
    };
    s.close_dialog(tx.window_key());
    super::open_update(s, pane, control, &choice, tx);
}
