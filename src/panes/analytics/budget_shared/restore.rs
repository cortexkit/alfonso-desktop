//! Removing a local amount uses the local draft and its ordinary review.

#[cfg(test)]
tests_in! { analytics: mod tests; }

use alfonso_core::{
    panes::{
        settings::review::PlanId,
        spending::{Scope, Span, day_start::Zones, draft, settings as limits, shared::Amounts},
    },
    wire::settings::{DraftKey, EditAction},
};
use rune::Tx;

use super::{row_at, selected};
use crate::{
    dialog::budget::Opened,
    panes::analytics::{budget_edit, budgets},
    shown::Shown,
    source::settings_reads::Driver,
    state::{App, WindowId},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Preview {
    scope: Scope,
    span: Span,
    local: u64,
    shared: u64,
    other: Amounts,
}

impl Preview {
    pub(crate) fn scope(&self) -> &Scope {
        &self.scope
    }

    pub(crate) fn span(&self) -> Span {
        self.span
    }

    pub(crate) fn local(&self) -> u64 {
        self.local
    }

    pub(crate) fn shared(&self) -> u64 {
        self.shared
    }

    pub(crate) fn other(&self) -> (Span, Option<u64>) {
        (other(self.span), self.other.effective())
    }

    fn current(&self, s: &App) -> bool {
        preview(s, &self.scope, self.span).as_ref() == Some(self)
    }
}

fn other(span: Span) -> Span {
    match span {
        Span::Day => Span::Month,
        Span::Month => Span::Day,
    }
}

/// A checked `user` amount and its exact `fleet` replacement. A results
/// section must independently match its current accepted record to this
/// shared amount before offering a restore.
pub(crate) fn preview(s: &App, scope: &Scope, span: Span) -> Option<Preview> {
    let row = row_at(s, scope)?;
    let amounts = row.amounts(span);
    Some(Preview {
        scope: scope.clone(),
        span,
        local: amounts.local_override?,
        shared: amounts.shared?,
        other: row.amounts(other(span)),
    })
}

/// The value of this computer's own that a restore takes away, beside the
/// shared one that then counts here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Own {
    Limit(Preview),
    /// Its time zone, where a shared one exists.
    Zone(Zones),
}

impl Own {
    fn current(&self, s: &App) -> bool {
        match self {
            Self::Limit(preview) => preview.current(s),
            Self::Zone(zones) => {
                zones.own().is_some()
                    && crate::source::settings_reads::shared::zones(s).as_ref() == Some(zones)
            }
        }
    }

    fn path(&self) -> String {
        match self {
            Self::Limit(preview) => draft::period_path(preview.scope(), preview.span()),
            Self::Zone(_) => limits::TIME_ZONE.to_owned(),
        }
    }
}

pub(super) struct Pending {
    plan: PlanId,
    preview: Own,
    stale: bool,
}

pub(crate) fn reserved(s: &App, key: &DraftKey) -> bool {
    s.data
        .budget_shared
        .restore
        .as_ref()
        .is_some_and(|held| held.plan.key == *key)
}

/// A restore reviews just one removal. It never closes another editor or
/// adds its removal to an existing draft, even one in a different window.
pub(crate) fn available(s: &App, window: WindowId) -> bool {
    let editors = budget_edit::editors(s);
    !s.windows.get(window).gate.looks_only()
        && budget_edit::edit_blocked(s, window).is_none()
        && Driver::level_review(&s.data).chained().is_none()
        && editors.editors().next().is_none()
        && editors.rules().is_none()
        && editors.media().is_none()
        && s.data
            .budget_shared
            .rows
            .values()
            .all(|draft| draft.form.is_none())
        && !s.data.settings.drafts.contains_key(&limits::key())
}

pub(super) fn from_page(s: &mut App, window: WindowId, pane: u64, shown: &Preview, tx: &mut Tx) {
    if on_page(s, window, pane, tx) {
        open(s, pane, shown, tx);
    }
}

fn on_page(s: &App, window: WindowId, pane: u64, tx: &Tx) -> bool {
    s.windows.id_of(tx.window_key()) == window
        && super::in_pane(s, window, pane)
        && !selected(s, window, pane)
        && s.windows.get(window).dialog.is_none()
}

/// Reviews taking this computer's own time zone away, as for a limit.
pub(super) fn zone_from_page(s: &mut App, window: WindowId, pane: u64, shown: &Zones, tx: &mut Tx) {
    let own = Own::Zone(shown.clone());
    if !on_page(s, window, pane, tx) || tx.key_repeat() || !available(s, window) || !own.current(s)
    {
        return;
    }
    let mut staged = false;
    Shown::apply(&mut s.data.settings, |state| {
        staged = draft::use_shared_zone(state, shown) == Ok(true);
        staged
    });
    if staged {
        review(s, pane, own, tx);
    }
}

/// Stages the displayed restore with the existing amount editor ticket, then
/// opens the ordinary local plan. The caller checks that its originating
/// page or results section is still on top before forwarding the press.
pub(crate) fn open(s: &mut App, pane: u64, shown: &Preview, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || !available(s, window) || !shown.current(s) {
        return;
    }

    let owner = Driver::owner(s, window);
    let editors = &mut s.panes.settings.budgets;
    let Ok(ticket) = editors.open(owner, shown.scope(), &s.data.settings) else {
        return;
    };
    let mut staged = false;
    Shown::apply(&mut s.data.settings, |state| {
        staged = editors.use_shared(owner, ticket, state, shown.span(), shown.shared()) == Ok(true);
        staged
    });
    let _ = editors.done(owner, ticket);
    if !staged {
        return;
    }

    review(s, pane, Own::Limit(shown.clone()), tx);
}

/// Opens the ordinary review of the one removal that the draft now holds.
fn review(s: &mut App, pane: u64, preview: Own, tx: &mut Tx) {
    budget_edit::draft_changed(s);
    let opened = budget_edit::open_review(s, pane, tx, None, |plan| Opened::Restore { plan, pane });
    if let Some(plan) = s.panes.settings.budget_review.clone().filter(|_| opened) {
        s.data.budget_shared.restore = Some(Pending {
            plan,
            preview,
            stale: false,
        });
    } else {
        clear_draft(s);
    }
}

pub(crate) fn held<'a>(s: &'a App, plan: &PlanId) -> Option<&'a Own> {
    let held = s.data.budget_shared.restore.as_ref()?;
    (&held.plan == plan).then_some(&held.preview)
}

pub(crate) fn can_apply(s: &App, plan: &PlanId) -> bool {
    s.data.budget_shared.restore.as_ref().is_some_and(|held| {
        let shown = &held.preview;
        held.plan == *plan
            && !held.stale
            && shown.current(s)
            && s.data.settings.drafts.get(&plan.key).is_some_and(|draft| {
                matches!(draft.held(), [edit] if edit.action == EditAction::Remove
                    && edit.path == shown.path())
            })
    })
}

/// The draft was empty when the shortcut opened, and ordinary edit controls
/// stay blocked until the restore is retired. Closing needs no current read
/// to take back that one draft, even if the connection has been lost.
fn clear_draft(s: &mut App) -> bool {
    let key = limits::key();
    if s.data.settings.drafts.contains_key(&key) {
        s.data.settings.drafts.remove(&key);
        budget_edit::draft_changed(s);
        true
    } else {
        false
    }
}

/// Called once the local review has released its plan. A sent Apply is
/// already outside the window's control and keeps its normal lock.
pub(crate) fn release(s: &mut App, plan: &PlanId) -> bool {
    if held(s, plan).is_none() || Driver::level_review(&s.data).locked(&plan.key) {
        return false;
    }
    let _ = clear_draft(s);
    s.data.budget_shared.restore = None;
    true
}

pub(crate) fn reconcile(s: &mut App, plan: Option<&PlanId>) -> bool {
    let Some(held) = s.data.budget_shared.restore.as_ref() else {
        return false;
    };
    if Some(&held.plan) == plan {
        // A missing read pauses Apply. A checked difference retires the
        // comparison, even if a later read restores the same amounts.
        if !held.stale
            && crate::source::settings_reads::shared::current_pair(&s.data, &held.plan.key)
                .is_some()
            && !held.preview.current(s)
        {
            if let Some(held) = s.data.budget_shared.restore.as_mut() {
                held.stale = true;
            }
            return true;
        }
        return false;
    }
    release(s, &held.plan.clone())
}

pub(super) fn focus_row(tx: &mut Tx, pane: u64, scope: &Scope) {
    let key = budgets::row_key(pane, scope);
    tx.scroll_key_to(key.clone(), 0.);
    crate::ui::focus_when_shown(tx, format!("{key}-summary"));
}
