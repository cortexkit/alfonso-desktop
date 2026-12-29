//! Drafts for the All computers budget view. These never enter the local
//! settings editor or its plan, even when both edit the same period.

use std::collections::BTreeMap;

use alfonso_core::{
    panes::spending::{
        self, Scope, Span, money, settings as limits,
        shared::{Change, Input, Row, SharedEdit, StagedEdit},
    },
    wire::settings::{Schema, ShowPair},
};
use rune::{Color, El, Key, TextEdit, Tx, col, el, row, text_input};

use super::budgets::{self, Column, Layout, styled};
use crate::{
    dialog::{Dialog, budget::Opened},
    icons,
    shown::{self, Shown},
    source::settings_reads::{
        Driver,
        shared::{self, Owner},
    },
    state::{App, WindowId},
    ui::{
        icon,
        scale::{
            BODY, CONTROL_REGULAR, LABEL, RADIUS_CARD, RADIUS_CONTROL, S4, S6, S8, S10, S12, TEXT,
            TITLE,
        },
    },
};

const SCOPES: [Scope; 2] = [Scope::Overall, Scope::EveryAlfonso];
const SPANS: [Span; 2] = [Span::Day, Span::Month];

mod day_line;
#[cfg(test)]
tests_in! { analytics: mod draft_controls; }
pub(crate) mod restore;
pub(crate) use day_line::apart;
pub(super) use day_line::{DayStarts, elsewhere, said as day_start_said};

#[derive(Default)]
pub(crate) struct Drafts {
    next: u64,
    rows: BTreeMap<Scope, Draft>,
    last_editor: BTreeMap<Scope, u64>,
    restore: Option<restore::Pending>,
    /// The review of a zone that was picked to start the day everywhere. The
    /// pick lives as long as that review: nothing of it waits on the page.
    zone: Option<Owner>,
}

impl Drafts {
    /// Whether any limit holds a change that isn't applied.
    pub(crate) fn unapplied(&self) -> bool {
        !self.rows.is_empty()
    }

    fn next(&mut self) -> u64 {
        self.next = self
            .next
            .checked_add(1)
            .expect("budget edit revisions exhausted");
        self.next
    }

    fn edit_target(&self, scope: &Scope) -> EditTarget {
        match self.rows.get(scope) {
            Some(draft) => EditTarget::Held(draft.revision),
            None => EditTarget::Empty(self.last_editor.get(scope).copied()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditTarget {
    Held(u64),
    // An empty row after cancelling an editor isn't the original empty row.
    Empty(Option<u64>),
}

struct Draft {
    window: WindowId,
    pane: u64,
    // Identifies the controls that may change the row. Cancelling an editor
    // restores its staged operation, not the revision of the old controls.
    revision: u64,
    form: Option<Box<Form>>,
    staged: Option<StagedEdit>,
}

impl Draft {
    fn reviewable(&self) -> Option<&StagedEdit> {
        if self.form.is_none() {
            self.staged.as_ref()
        } else {
            None
        }
    }
}

struct Form {
    schema: Schema,
    pair: ShowPair,
    seed: [String; 2],
    text: [String; 2],
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct View {
    picked: BTreeMap<u64, bool>,
    inputs: BTreeMap<(u64, usize), TextEdit>,
}

fn row_at<'a>(s: &'a App, scope: &Scope) -> Option<Row<'a>> {
    if !SCOPES.contains(scope) {
        return None;
    }
    let (schema, pair) = shared::current_pair(&s.data, &limits::key())?;
    Row::read(scope, Some(schema), Some(pair)).ok()
}

/// Whether the amounts `reviewed` was made on are ones the page has really
/// read and still holds.
pub(crate) fn still_read(s: &App, reviewed: &SharedEdit) -> bool {
    let reviewed = match reviewed {
        SharedEdit::Limit(limit) => limit,
        SharedEdit::DayStart(zone) => return shared::zones(s).as_ref() == Some(zone.held()),
    };
    let span = reviewed.span();
    row_at(s, reviewed.scope()).is_some_and(|row| row.amounts(span) == reviewed.amounts(span))
        && (reviewed.day_start().is_none() || shared::first_zone(s).is_some())
}

pub(crate) fn result_override(s: &App, scope: &Scope, span: Span) -> Option<u64> {
    row_at(s, scope)?.amounts(span).local_override
}

pub(crate) fn selected(s: &App, window: WindowId, pane: u64) -> bool {
    s.windows.get(window).panes.budgets.shared.picked.get(&pane) == Some(&true)
}

pub(crate) fn holds(s: &App, owner: Owner, reviewed: &SharedEdit) -> bool {
    let SharedEdit::Limit(reviewed) = reviewed else {
        return s.data.budget_shared.zone == Some(owner);
    };
    s.data
        .budget_shared
        .rows
        .get(reviewed.scope())
        .is_some_and(|draft| {
            let reviewed = reviewed.review_draft();
            (draft.window, draft.pane) == (owner.window, owner.pane)
                && draft.reviewable().is_some_and(|staged| {
                    let staged = staged.review_draft();
                    staged.revision == reviewed.revision && staged.edit == reviewed.edit
                })
        })
}

fn in_pane(s: &App, window: WindowId, pane: u64) -> bool {
    s.windows.has(window)
        && budgets::shown_in(s, window)
        && s.shown_panes(window)
            .iter()
            .any(|(id, component)| *id == pane && *component == crate::views::Component::Analytics)
}

fn initial_scope(s: &App) -> Option<bool> {
    let rows: Vec<_> = SCOPES.iter().filter_map(|scope| row_at(s, scope)).collect();
    (!rows.is_empty()).then(|| {
        !rows.iter().any(|row| {
            SPANS
                .iter()
                .any(|span| row.amounts(*span).local_override.is_some())
        })
    })
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let before = shown::write_stamp();
    let window = s.windows.id_of(tx.window_key());
    let panes: Vec<_> = s
        .shown_panes(window)
        .iter()
        .filter_map(|(id, component)| {
            (*component == crate::views::Component::Analytics && budgets::shown_in(s, window))
                .then_some(*id)
        })
        .collect();
    let initial = initial_scope(s);
    Shown::apply(&mut s.windows.get_mut(window).panes.budgets, |views| {
        let held = views.shared.picked.len();
        views.shared.picked.retain(|pane, _| panes.contains(pane));
        let mut changed = views.shared.picked.len() != held;
        if let Some(initial) = initial {
            for pane in panes {
                if let std::collections::btree_map::Entry::Vacant(pick) =
                    views.shared.picked.entry(pane)
                {
                    pick.insert(initial);
                    changed = true;
                }
            }
        }
        changed
    });
    let gone: Vec<_> = s
        .data
        .budget_shared
        .rows
        .iter()
        .filter(|(_, draft)| !s.windows.has(draft.window))
        .map(|(scope, _)| scope.clone())
        .collect();
    if !gone.is_empty() {
        let rows = &mut s.data.budget_shared.rows;
        for scope in gone {
            rows.remove(&scope);
        }
    }
    let revisions: Vec<_> = s
        .data
        .budget_shared
        .rows
        .values()
        .filter(|draft| draft.window == window && draft.form.is_some())
        .map(|draft| draft.revision)
        .collect();
    Shown::apply(&mut s.windows.get_mut(window).panes.budgets, |views| {
        let before = views.shared.inputs.len();
        views
            .shared
            .inputs
            .retain(|(revision, _), _| revisions.contains(revision));
        before != views.shared.inputs.len()
    });
    shared::poll(s, tx) | (before != shown::write_stamp())
}

fn button(
    s: &App,
    key: String,
    words: &str,
    primary: bool,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    gated(flat(s, words, primary), key, action)
}

/// The look of one of the page's buttons: filled for the primary one,
/// outlined otherwise.
fn flat(s: &App, words: &str, primary: bool) -> El {
    crate::dialog::foot_action(
        s,
        "budget-shared-control",
        words,
        if primary {
            crate::dialog::Weight::Primary
        } else {
            crate::dialog::Weight::Plain
        },
    )
    .into_control()
}

/// `face` as a control under `key` that Tab reaches and Return presses.
/// A press acts only once the window's input gate accepts it, whatever
/// the control looks like.
fn gated(face: El, key: String, action: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let key_for_event = key.clone();
    face.key(key)
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if tx.key_repeat() || !tx.window_visible() {
                return;
            }
            let press = s.press_kind(&key_for_event, tx);
            let window = s.windows.id_of(tx.window_key());
            if s.windows
                .get(window)
                .gate
                .check_press(press, crate::gate::now(s))
                .is_ok()
            {
                action(s, tx);
            }
        })
}

/// One side of the choice between this computer's limits and the shared
/// ones, drawn as Analytics draws its tabs: the picked side in an outlined
/// capsule, the other flat.
fn scope_choice(
    s: &App,
    key: String,
    glyph: &'static rune::Icon,
    words: &str,
    picked: bool,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let p = &s.palette;
    let ink = if picked { p.ink } else { p.page_note };
    let face = row()
        .role("button")
        .label(words)
        .h(CONTROL_REGULAR)
        .px(S10)
        .gap(S6)
        .center_y()
        .radius(RADIUS_CONTROL)
        .border(1., if picked { p.rule_2 } else { Color::TRANSPARENT })
        .border_layout()
        .fill(if picked { p.sheet } else { Color::TRANSPARENT })
        .child(icon(glyph, 14., ink).a11y_hidden())
        .child(styled(words, LABEL, ink).nowrap());
    gated(face, key, action)
}

/// Over the list: which limits the page shows, all computers' or this
/// computer's, with what goes with that choice at the line's end, then
/// what the choice means here, and on All computers the one override this
/// computer keeps when there is just one.
///
/// `titled` says that the page's title names the hour at which the day resets.
pub(super) fn scope_pick(s: &App, window: WindowId, pane: u64, titled: bool) -> Option<El> {
    let pick = s
        .windows
        .get(window)
        .panes
        .budgets
        .shared
        .picked
        .get(&pane)?;
    let control = |value, glyph, label| {
        scope_choice(
            s,
            format!("budget-scope-{pane}-{value}"),
            glyph,
            label,
            *pick == value,
            move |s, tx| {
                if s.windows.id_of(tx.window_key()) == window
                    && in_pane(s, window, pane)
                    && selected(s, window, pane) != value
                    && s.windows.get(window).dialog.is_none()
                {
                    s.windows
                        .get_mut(window)
                        .panes
                        .budgets
                        .shared
                        .picked
                        .insert(pane, value);
                }
            },
        )
    };
    let top = (!*pick).then(|| top_note(s)).flatten();
    let action = if *pick {
        result_link(s, window, pane)
    } else {
        top.as_ref()
            .and_then(|preview| restore_link(s, window, pane, preview.span()))
    };
    let note = if *pick {
        Some("These limits apply unless a computer has its own.".into())
    } else if let Some(preview) = &top {
        Some(format!(
            "{} overridden here. The shared limit is {}. This computer uses {}.",
            period(preview.span()),
            money::dollars(preview.shared()),
            money::dollars(preview.local())
        ))
    } else if initial_scope(s) == Some(true) {
        Some(
            "This computer uses the shared limits. An edit here affects this computer only.".into(),
        )
    } else {
        None
    };
    let warning = (*pick).then(|| top_override(s, window, pane)).flatten();
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .pb(S8)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .flex_wrap()
                    .center_y()
                    .gap(S8)
                    .child(styled("Limits for", TEXT, s.palette.ink_3).wrap())
                    .child(
                        row()
                            .center_y()
                            .gap(S4)
                            .child(control(true, &icons::GLOBE, "All computers"))
                            .child(control(false, &icons::MONITOR, "This computer")),
                    )
                    .children(action.as_ref().map(|_| el().grow(1.).min_w(0.)))
                    .children(action),
            )
            .children(note.map(|words| styled(words, TEXT, s.palette.ink_3).min_w(0.).wrap()))
            .children(if *pick {
                day_line::everywhere(s, window, pane)
            } else {
                day_line::here(s, window, pane, titled)
            })
            .children(warning),
    )
}

/// On All computers, the one override [`top_restore`] finds, with its View
/// override, said once under the note rather than under Overall's name.
fn top_override(s: &App, window: WindowId, pane: u64) -> Option<El> {
    let span = top_restore(s)?;
    let local = row_at(s, &Scope::Overall)?.amounts(span).local_override?;
    Some(
        row()
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .center_y()
            .gaps(S8, S12)
            .child(budgets::warning(own_words(span, local), &s.palette).shrink())
            .child(view_override_button(s, window, pane, &Scope::Overall, span)),
    )
}

fn result_link(s: &App, window: WindowId, pane: u64) -> Option<El> {
    use crate::source::settings_reads::shared::delivery::{self, Link};
    let link = delivery::page_link(s);
    let (words, role) = match link {
        Link::Open => ("Where it applies", "link"),
        Link::Retry => ("Check again", "button"),
        Link::Hidden => return None,
    };
    let ink = s.palette.link_ink;
    // The chevron says the link leads on to the delivery results.
    let chevron =
        matches!(link, Link::Open).then(|| icon(&icons::CHEVRON_RIGHT, 14., ink).a11y_hidden());
    Some(budgets::pressable(
        row()
            .center_y()
            .gap(S4)
            .role(role)
            .label(words)
            .child(styled(words, TEXT, ink))
            .children(chevron),
        format!("budget-where-it-applies-{pane}"),
        move |s, tx| {
            if !tx.key_repeat() && s.windows.id_of(tx.window_key()) == window {
                delivery::page_press(s, window, pane, link);
            }
        },
    ))
}

pub(super) fn columns(s: &App, data: &spending::Row, lay: Layout, key: &str) -> [Column; 2] {
    let row = row_at(s, &data.scope);
    [
        (Span::Day, &data.day, spending::TODAY, "day"),
        (Span::Month, &data.month, spending::THIS_MONTH, "month"),
    ]
    .map(|(span, reported, label, suffix)| {
        let amounts = row.as_ref().map(|row| row.amounts(span));
        if let Some(cell) = amounts.and_then(|a| a.comparison(reported)) {
            return Column::new(&cell, label, format!("{key}-{suffix}"), lay, &s.palette);
        }
        // A missing shared setting is not a promise of unlimited spending.
        // Keep the known half of a partial read without drawing a meter.
        let mut words = amounts.map_or_else(|| "—".into(), |a| current(a.shared));
        let mut view = col()
            .w(lay.amount)
            .min_w(0.)
            .a11y_hidden()
            .gap(S4)
            .child(styled(period(span), LABEL, s.palette.ink_3).wrap())
            .child(styled(&words, TITLE, s.palette.ink).wrap());
        if let spending::Spent::Cents(cents) = reported.spent {
            let spent = money::dollars(cents);
            view = view.child(styled(format!("{label}: {spent}"), TEXT, s.palette.ink_3).wrap());
            words = format!("{spent}, {}: {words}", period(span));
        }
        Column {
            view,
            words,
            reached: false,
        }
    })
}

pub(super) fn supports_scope(scope: &Scope) -> bool {
    SCOPES.contains(scope)
}

pub(super) fn exception(
    s: &App,
    window: WindowId,
    pane: u64,
    scope: &Scope,
    shared: bool,
) -> Option<El> {
    let projected = row_at(s, scope)?;
    // The one override the line over the list already speaks for, with the
    // shared amount under This computer and with View override under All
    // computers, isn't said again under Overall's name.
    let said_above = |span| {
        *scope == Scope::Overall
            && top_restore(s) == Some(span)
            && (shared || top_note(s).is_some())
    };
    let exceptions: Vec<_> = SPANS
        .into_iter()
        .filter(|span| !said_above(*span))
        .filter_map(|span| {
            let amounts = projected.amounts(span);
            let local = amounts.local_override?;
            let field = period(span).to_lowercase();
            let (note, action) = if shared {
                (
                    budgets::alert(own_words(span, local), &s.palette),
                    Some(view_override_button(s, window, pane, scope, span)),
                )
            } else {
                let words = format!("Shared {field}: {}", current(amounts.shared));
                let control = if *scope == Scope::Overall && top_restore(s) == Some(span) {
                    None
                } else {
                    restore_button(s, window, pane, scope, span)
                };
                (
                    styled(words, TEXT, s.palette.ink_3).min_w(0.).wrap(),
                    control,
                )
            };
            Some(col().min_w(0.).gap(S4).child(note).children(action))
        })
        .collect();
    (!exceptions.is_empty()).then(|| col().min_w(0.).gap(S4).children(exceptions))
}

/// What a warning says of this computer's own amount `local` for `span`.
fn own_words(span: Span, local: u64) -> String {
    format!(
        "This computer uses its own {} of {}.",
        period(span).to_lowercase(),
        money::dollars(local)
    )
}

/// View override for this computer's own amount for `span` of `scope`,
/// which turns the page to This computer at that row.
fn view_override_button(s: &App, window: WindowId, pane: u64, scope: &Scope, span: Span) -> El {
    let scope = scope.clone();
    let label = format!(
        "View override: {}, {}",
        scope_words(&scope),
        period(span).to_lowercase()
    );
    button(
        s,
        format!("budget-override-{pane}-{scope:?}-{span:?}"),
        "View override",
        false,
        move |s, tx| view_override(s, window, pane, &scope, span, tx),
    )
    .label(label)
}

fn view_override(s: &mut App, window: WindowId, pane: u64, scope: &Scope, span: Span, tx: &mut Tx) {
    if s.windows.id_of(tx.window_key()) != window
        || !in_pane(s, window, pane)
        || !selected(s, window, pane)
        || s.windows.get(window).dialog.is_some()
        || row_at(s, scope).is_none_or(|row| row.amounts(span).local_override.is_none())
    {
        return;
    }
    s.windows
        .get_mut(window)
        .panes
        .budgets
        .shared
        .picked
        .insert(pane, false);
    restore::focus_row(tx, pane, scope);
}

pub(super) fn has_override(s: &App, scope: &Scope) -> bool {
    row_at(s, scope).is_some_and(|row| {
        SPANS
            .into_iter()
            .any(|span| row.amounts(span).local_override.is_some())
    })
}

fn top_restore(s: &App) -> Option<Span> {
    let overall = row_at(s, &Scope::Overall)?;
    let mut overridden = SPANS
        .into_iter()
        .filter(|span| overall.amounts(*span).local_override.is_some());
    let span = overridden.next()?;
    (overridden.next().is_none() && !has_override(s, &Scope::EveryAlfonso)).then_some(span)
}

/// The override [`top_restore`] finds, when the note over the list can
/// say both its amount and the shared one.
fn top_note(s: &App) -> Option<restore::Preview> {
    restore::preview(s, &Scope::Overall, top_restore(s)?)
}

fn restore_button(s: &App, window: WindowId, pane: u64, scope: &Scope, span: Span) -> Option<El> {
    restore_control(s, window, pane, scope, span, |words| flat(s, words, false))
}

/// The shortcut over the list back to the shared amount for Overall's
/// `span`, in link ink.
fn restore_link(s: &App, window: WindowId, pane: u64, span: Span) -> Option<El> {
    restore_control(s, window, pane, &Scope::Overall, span, |words| {
        row()
            .center_y()
            .role("button")
            .child(styled(words, TEXT, s.palette.link_ink))
    })
}

/// The control that reviews removing this computer's own amount for
/// `span` of `scope`, drawn by `face` from its words, while a restore can
/// start from this window.
fn restore_control(
    s: &App,
    window: WindowId,
    pane: u64,
    scope: &Scope,
    span: Span,
    face: impl FnOnce(&'static str) -> El,
) -> Option<El> {
    let shown = restore::preview(s, scope, span)?;
    if !restore::available(s, window) {
        return None;
    }
    let words = match span {
        Span::Day => "Use shared daily limit…",
        Span::Month => "Use shared monthly limit…",
    };
    let label = format!("{words} {}", scope_words(scope));
    Some(
        gated(
            face(words),
            format!("budget-restore-{pane}-{scope:?}-{span:?}"),
            move |s, tx| restore::from_page(s, window, pane, &shown, tx),
        )
        .label(label),
    )
}

pub(super) fn edit_button(s: &App, window: WindowId, pane: u64, scope: &Scope) -> Option<El> {
    row_at(s, scope)?;
    if Driver::read_only(s, window)
        || s.data.budget_shared.rows.get(scope).is_some_and(|draft| {
            draft.window == window && draft.pane == pane && draft.form.is_some()
        })
    {
        return None;
    }
    let scope = scope.clone();
    let displayed = s.data.budget_shared.edit_target(&scope);
    Some(button(
        s,
        edit_key(pane, &scope, displayed),
        "Edit budget",
        false,
        move |s, tx| edit(s, window, pane, &scope, displayed, tx),
    ))
}

fn edit(
    s: &mut App,
    window: WindowId,
    pane: u64,
    scope: &Scope,
    displayed: EditTarget,
    tx: &mut Tx,
) {
    let held = s.data.budget_shared.rows.get(scope);
    if !on_budget(s, window, pane, tx)
        || s.data.budget_shared.edit_target(scope) != displayed
        || held.is_some_and(|draft| {
            draft.form.is_some() && (draft.window, draft.pane) == (window, pane)
        })
    {
        return;
    }
    if let Some(draft) = held.filter(|draft| draft.window != window || draft.pane != pane) {
        if s.windows.has(draft.window) {
            crate::dialog::one_holder::raise(tx, s.windows.key(draft.window));
        }
        return;
    }
    let staged = held.and_then(|draft| draft.staged.clone());
    let Some((schema, pair)) = shared::current_pair(&s.data, &limits::key()) else {
        return;
    };
    let Ok(row) = Row::read(scope, Some(schema), Some(pair)) else {
        return;
    };
    let seed = SPANS.map(|span| {
        row.amounts(span)
            .shared
            .map_or_else(String::new, money::typed)
    });
    let mut text = seed.clone();
    if let Some(staged) = &staged {
        text[usize::from(staged.span() == Span::Month)] = match staged.change() {
            Change::Set(cents) => money::typed(cents),
            Change::Remove => String::new(),
        };
    }
    let form = Box::new(Form {
        schema: schema.clone(),
        pair: pair.clone(),
        seed,
        text,
        error: None,
    });
    let revision = s.data.budget_shared.next();
    s.data
        .budget_shared
        .last_editor
        .insert(scope.clone(), revision);
    s.data.budget_shared.rows.insert(
        scope.clone(),
        Draft {
            window,
            pane,
            revision,
            form: Some(form),
            staged,
        },
    );
    crate::ui::focus_when_shown(tx, field_key(revision, 0));
}

fn edit_key(pane: u64, scope: &Scope, displayed: EditTarget) -> String {
    format!("budget-shared-edit-{pane}-{scope:?}-{displayed:?}")
}

fn field_key(revision: u64, field: usize) -> String {
    format!("budget-shared-field-{revision}-{field}")
}

fn on_budget(s: &App, window: WindowId, pane: u64, tx: &Tx) -> bool {
    s.windows.id_of(tx.window_key()) == window
        && in_pane(s, window, pane)
        && selected(s, window, pane)
        && !Driver::read_only(s, window)
        && s.windows.get(window).dialog.is_none()
}

fn owns(s: &App, window: WindowId, pane: u64, scope: &Scope, revision: u64, tx: &Tx) -> bool {
    on_budget(s, window, pane, tx)
        && s.data.budget_shared.rows.get(scope).is_some_and(|draft| {
            (draft.window, draft.pane, draft.revision) == (window, pane, revision)
        })
}

fn done(s: &mut App, window: WindowId, pane: u64, scope: &Scope, revision: u64, tx: &mut Tx) {
    if !owns(s, window, pane, scope, revision, tx) {
        return;
    }
    let Some(form) = s
        .data
        .budget_shared
        .rows
        .get(scope)
        .and_then(|draft| draft.form.as_ref())
    else {
        return;
    };
    let stage = Row::read(scope, Some(&form.schema), Some(&form.pair))
        .ok()
        .map(|row| {
            let [day, month] = [0, 1].map(|at| {
                if form.text[at] == form.seed[at] {
                    Input::Unchanged
                } else {
                    Input::Typed(&form.text[at])
                }
            });
            row.stage(revision, day, month)
        });
    match stage {
        Some(Ok(Some(staged))) if row_at(s, scope).is_some() => {
            if let Some(draft) = s.data.budget_shared.rows.get_mut(scope) {
                draft.staged = Some(staged);
                draft.form = None;
            }
            focus_edit(s, pane, scope, tx);
        }
        Some(Ok(None)) => {
            s.data.budget_shared.rows.remove(scope);
            focus_edit(s, pane, scope, tx);
        }
        rejected => {
            let words = rejected.and_then(Result::err).map_or_else(
                || "This limit can’t be shared right now.".to_owned(),
                |why| why.words(),
            );
            if let Some(form) = s
                .data
                .budget_shared
                .rows
                .get_mut(scope)
                .and_then(|draft| draft.form.as_mut())
            {
                form.error = Some(words);
            }
        }
    }
}

fn escape(
    s: &mut App,
    window: WindowId,
    pane: u64,
    scope: &Scope,
    revision: u64,
    tx: &mut Tx,
) -> bool {
    if !owns(s, window, pane, scope, revision, tx) {
        return false;
    }
    let Some(draft) = s
        .data
        .budget_shared
        .rows
        .get(scope)
        .filter(|draft| draft.form.is_some())
    else {
        return false;
    };
    if draft.staged.is_some() {
        s.data
            .budget_shared
            .rows
            .get_mut(scope)
            .expect("owned draft")
            .form = None;
    } else {
        s.data.budget_shared.rows.remove(scope);
    }
    focus_edit(s, pane, scope, tx);
    true
}

fn focus_edit(s: &App, pane: u64, scope: &Scope, tx: &mut Tx) {
    if row_at(s, scope).is_some() {
        crate::ui::focus_when_shown(
            tx,
            edit_key(pane, scope, s.data.budget_shared.edit_target(scope)),
        );
    }
}

pub(super) fn fields(
    s: &App,
    window: WindowId,
    pane: u64,
    scope: &Scope,
    lay: Layout,
) -> Option<El> {
    let draft = s
        .data
        .budget_shared
        .rows
        .get(scope)
        .filter(|draft| draft.window == window && draft.pane == pane)?;
    let form = draft.form.as_ref()?;
    let revision = draft.revision;
    let fields = SPANS.into_iter().enumerate().map(|(at, span)| {
        let seed = form.text[at].clone();
        let fresh = TextEdit::new(&seed);
        let input = s
            .windows
            .get(window)
            .panes
            .budgets
            .shared
            .inputs
            .get(&(revision, at))
            .unwrap_or(&fresh);
        let changed_scope = scope.clone();
        let submit_scope = scope.clone();
        let escape_scope = scope.clone();
        col()
            .w(lay.amount)
            .min_w(0.)
            .gap(S4)
            .child(
                styled(format!("{} ($)", period(span)), LABEL, s.palette.ink_3)
                    .wrap()
                    .a11y_hidden(),
            )
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .h(CONTROL_REGULAR)
                    .px(S8)
                    .center_y()
                    .radius(RADIUS_CONTROL)
                    .fill(s.palette.raised)
                    .border(1., s.palette.control_rule)
                    .border_layout()
                    .focus_visible_within_ring(2., 0., s.palette.control_ring)
                    .child(
                        text_input(input, BODY)
                            .key(field_key(revision, at))
                            .label(format!("{} in dollars", period(span)))
                            .color(s.palette.ink)
                            .caret(s.palette.ink, s.palette.text_selection)
                            .min_w(0.)
                            .grow(1.)
                            .single_line()
                            .on_edit(move |s: &mut App| {
                                s.windows
                                    .get_mut(window)
                                    .panes
                                    .budgets
                                    .shared
                                    .inputs
                                    .entry((revision, at))
                                    .or_insert_with(|| TextEdit::new(&seed))
                            })
                            .on_input_change(move |s: &mut App, tx| {
                                if !owns(s, window, pane, &changed_scope, revision, tx) {
                                    return;
                                }
                                let text = s
                                    .windows
                                    .get(window)
                                    .panes
                                    .budgets
                                    .shared
                                    .inputs
                                    .get(&(revision, at))
                                    .map(|input| input.text.clone());
                                if let Some(text) = text
                                    && let Some(form) = s
                                        .data
                                        .budget_shared
                                        .rows
                                        .get_mut(&changed_scope)
                                        .and_then(|draft| draft.form.as_mut())
                                {
                                    form.text[at] = text;
                                    form.error = None;
                                }
                            })
                            .on_submit(move |s: &mut App, tx| {
                                done(s, window, pane, &submit_scope, revision, tx)
                            })
                            .on_input_key(move |s: &mut App, ev, tx| {
                                ev.key == Key::Escape
                                    && escape(s, window, pane, &escape_scope, revision, tx)
                            }),
                    ),
            )
    });
    let done_scope = scope.clone();
    let p = &s.palette;
    let done_button = button(
        s,
        format!("budget-shared-done-{revision}"),
        "Done",
        false,
        move |s, tx| done(s, window, pane, &done_scope, revision, tx),
    );
    // The editor lines up with the row's summary over it: what the fields
    // change where the row's name is, each field under its amount, and
    // Done in the action column.
    let names = col()
        .min_w(0.)
        .gap(S4)
        .child(
            styled(
                "All computers · A local override still wins.",
                TEXT,
                p.ink_3,
            )
            .min_w(0.)
            .wrap(),
        )
        .children(form.error.as_ref().map(|why| {
            styled(why, TEXT, p.danger)
                .role("status")
                .label(why)
                .min_w(0.)
                .wrap()
        }));
    let action = row().w(lay.action).justify_end().child(done_button);
    let line = if lay.wrapped {
        col().w_full().min_w(0.).gap(S8).child(names).child(
            row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .gaps(S8, lay.gap)
                .items_end()
                .children(fields)
                .child(action),
        )
    } else {
        row()
            .w_full()
            .min_w(0.)
            .gap(lay.gap)
            .items_end()
            .child(names.self_start().grow(1.).shrink())
            .children(fields)
            .child(action)
    };
    Some(
        col()
            .w_full()
            .min_w(0.)
            .child(el().w_full().h(1.).fill(p.rule))
            .child(line.px(lay.pad).py(S12)),
    )
}

pub(super) fn foot(s: &App, window: WindowId, pane: u64) -> Option<El> {
    let (scope, draft, staged) = s
        .data
        .budget_shared
        .rows
        .iter()
        .filter_map(|(scope, draft)| draft.reviewable().map(|staged| (scope, draft, staged)))
        .min_by_key(|(_, draft, _)| draft.window != window || draft.pane != pane)?;
    let revision = draft.revision;
    let owner = draft.window;
    let owned = owner == window && pane == draft.pane;
    let comparison = format!(
        "{} · {}: {} → {}",
        scope_words(scope),
        period(staged.span()),
        current(staged.amounts(staged.span()).shared),
        new_value(staged.change())
    );
    let review_scope = scope.clone();
    let discard_scope = scope.clone();
    // Nothing can be applied any more, and Alfonso waits for this change to go
    // before it opens again.
    let reopens = crate::module_health::recovery::restarted::stands(s);
    let words = if reopens {
        vec![styled(
            alfonso_core::service_restart::DISCARD_FIRST,
            TITLE,
            s.palette.ink,
        )]
    } else {
        let zone = shared::first_zone(s);
        let changes = staged.changes_with(zone.as_deref());
        let comparison = match zone {
            Some(zone) if changes > 1 => format!("{comparison} · Start of the day: {zone}"),
            _ => comparison,
        };
        vec![
            styled(
                format!(
                    "{} · All computers",
                    alfonso_core::panes::spending::review::unsaved(changes)
                ),
                TITLE,
                s.palette.ink,
            ),
            styled(comparison, TEXT, s.palette.ink_3).min_w(0.),
        ]
    };
    let review_button = button(
        s,
        format!("budget-shared-review-{revision}"),
        "Review…",
        true,
        move |s, tx| review(s, window, pane, &review_scope, revision, tx),
    );
    // Rounded as the bar for this computer's own changes is, and kept as
    // far from the pane's foot.
    Some(
        col().w_full().min_w(0.).pb(S12).child(
            row()
                .w_full()
                .min_w(0.)
                .px(S12)
                .py(S8)
                .gap(S8)
                .flex_wrap()
                .center_y()
                .radius(RADIUS_CARD)
                .fill(s.palette.raised)
                .border(1., s.palette.control_rule)
                .border_layout()
                .child(
                    col()
                        .min_w(0.)
                        .grow(1.)
                        .shrink()
                        .gap(S4)
                        .children(words.into_iter().map(El::wrap)),
                )
                .children(owned.then(|| {
                    button(
                        s,
                        format!("budget-shared-discard-{revision}"),
                        "Discard",
                        false,
                        move |s, tx| discard(s, window, pane, &discard_scope, revision, tx),
                    )
                }))
                .child(if reopens {
                    review_button.disabled(true)
                } else {
                    review_button
                }),
        ),
    )
}

fn discard(s: &mut App, window: WindowId, pane: u64, scope: &Scope, revision: u64, tx: &mut Tx) {
    if owns(s, window, pane, scope, revision, tx)
        && s.data
            .budget_shared
            .rows
            .get(scope)
            .and_then(Draft::reviewable)
            .is_some()
    {
        s.data.budget_shared.rows.remove(scope);
        focus_edit(s, pane, scope, tx);
    }
}

fn review(s: &mut App, window: WindowId, pane: u64, scope: &Scope, revision: u64, tx: &mut Tx) {
    if !on_budget(s, window, pane, tx) {
        return;
    }
    let Some(draft) = s
        .data
        .budget_shared
        .rows
        .get(scope)
        .filter(|draft| draft.revision == revision)
    else {
        return;
    };
    let Some(staged) = draft.reviewable() else {
        return;
    };
    if (draft.window, draft.pane) != (window, pane) {
        if s.windows.has(draft.window) {
            crate::dialog::one_holder::raise(tx, s.windows.key(draft.window));
        }
        return;
    }
    // The first limit for all computers also has their day start at one
    // midnight, or their amounts would never add up across time zones.
    let zone = shared::first_zone(s);
    let staged = staged.clone().starting_day_in(zone.as_deref());
    open_review(s, window, pane, SharedEdit::Limit(Box::new(staged)));
}

fn open_review(s: &mut App, window: WindowId, pane: u64, edit: SharedEdit) {
    let owner = Owner {
        window,
        pane,
        opening: s.data.budget_shared.next(),
    };
    if matches!(edit, SharedEdit::DayStart(_)) {
        s.data.budget_shared.zone = Some(owner);
    }
    let opened = crate::dialog::budget::SharedOpened::Review(owner);
    s.open_dialog(window, Dialog::Budget(Box::new(Opened::Shared(opened))));
    if shared::on_top(s, owner) {
        shared::open(s, owner, edit);
        s.wake_for_poll();
    }
}

pub(super) fn shortcut(s: &mut App, window: WindowId, pane: u64, tx: &mut Tx) {
    if !on_budget(s, window, pane, tx) {
        return;
    }
    let owned = s
        .data
        .budget_shared
        .rows
        .iter()
        .filter(|(_, draft)| (draft.window, draft.pane) == (window, pane));
    if let Some((_, draft)) = owned.clone().find(|(_, draft)| draft.form.is_some()) {
        crate::ui::focus_when_shown(tx, field_key(draft.revision, 0));
    } else if let Some((scope, revision)) = owned
        .filter_map(|(scope, draft)| draft.reviewable().map(|_| (scope.clone(), draft.revision)))
        .next()
    {
        review(s, window, pane, &scope, revision, tx);
    }
}

pub(crate) fn rebased(s: &mut App, owner: Owner, staged: &StagedEdit) {
    let revision = staged.review_draft().revision;
    Shown::apply(&mut s.data.budget_shared, |drafts| {
        let Some(draft) = drafts.rows.get_mut(staged.scope()) else {
            return false;
        };
        if (draft.window, draft.pane) != (owner.window, owner.pane)
            || draft
                .reviewable()
                .is_none_or(|current| current.review_draft().revision != revision)
        {
            return false;
        }
        draft.staged = Some(staged.clone());
        true
    });
}

pub(crate) fn published(s: &mut App, owner: Owner, revision: u64) {
    Shown::apply(&mut s.data.budget_shared, |drafts| {
        let before = drafts.rows.len();
        drafts.rows.retain(|_, draft| {
            !(draft.window == owner.window
                && draft.pane == owner.pane
                && draft
                    .reviewable()
                    .is_some_and(|staged| staged.review_draft().revision == revision))
        });
        before != drafts.rows.len()
    });
}

pub(crate) use alfonso_core::panes::spending::shared::scope_words;
pub(crate) fn current(amount: Option<u64>) -> String {
    amount.map_or_else(|| "Not set".into(), money::dollars)
}
pub(crate) fn new_value(change: Change) -> String {
    match change {
        Change::Set(cents) => money::dollars(cents),
        Change::Remove => "Remove shared limit".into(),
    }
}
pub(crate) fn period(span: Span) -> &'static str {
    match span {
        Span::Day => spending::DAILY_LIMIT,
        Span::Month => spending::MONTHLY_LIMIT,
    }
}
pub(crate) fn override_words(span: Span, amount: Option<u64>) -> Option<String> {
    Some(format!(
        "This computer keeps its own {} of {}.",
        period(span).to_lowercase(),
        money::dollars(amount?)
    ))
}
