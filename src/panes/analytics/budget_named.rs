//! Budgets' whole lists on the page: the three categories of named limits
//! (Alfonsos, projects and sign-ins) that the settings mark as shared by
//! every computer. Each such section says whether this computer follows
//! the shared list or keeps its own, names the shared amount beside an
//! entry of its own copy that differs, and offers the switch back to the
//! shared list. Editing one entry of a shared list makes a local copy of
//! the whole list, which the open row says.
//!
//! A section says none of this until a current read of this computer's
//! settings and the shared ones agree: it never guesses. The switch back
//! is staged only from an otherwise empty draft with nothing open, and its
//! review opens at once; that review's Cancel, or the review closing any
//! other way before it is applied, takes the switch out again.

use alfonso_core::panes::settings::review::PlanId;
use alfonso_core::panes::spending::named_maps::{self, Category, Kind};
use alfonso_core::panes::spending::review::named::page::{self, Standing};
use alfonso_core::panes::spending::review::named::{self as list, words};
use alfonso_core::panes::spending::{self as rules, Row, Scope};
use rune::{El, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant};

use super::budget_edit::{self, editors};
use super::budgets::{Layout, styled};
use crate::dialog::Dialog;
use crate::dialog::budget::Opened;
use crate::dialog::budget::named::{self as dialog, Form};
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::settings_reads::Driver;
use crate::state::{App, Which, WindowId};
use crate::ui::scale::{HEADING, LABEL, S2, S8, S24, TEXT};

/// The list `category` as the current read shows it; none while the
/// settings don't mark it as shared or no current read agrees.
pub(crate) fn standing(s: &App, category: Category) -> Option<Standing<'_>> {
    page::standing(&s.data.settings, Driver::level_reads(&s.data), category)
}

/// The lists whose sections say how this computer holds them.
pub(super) fn marked(s: &App) -> Vec<Category> {
    [Category::Alfonso, Category::Project, Category::SignIn]
        .into_iter()
        .filter(|category| standing(s, *category).is_some())
        .collect()
}

/// Whether one of `category`'s entries is being edited into a local copy:
/// a row of it open in any window, or the draft holding the copy.
fn editing(s: &App, category: Category) -> bool {
    let draft = s
        .data
        .settings
        .drafts
        .get(&rules::settings::key())
        .and_then(|draft| draft.named_map_intent(category));
    draft.is_some_and(|intent| intent.kind() == Kind::SharedCopy)
        || editors(s)
            .editors()
            .any(|(scope, _)| Category::row(scope).is_some_and(|(of, _)| of == category))
}

/// The key of section `category`'s switch back to the shared list in
/// `pane`.
pub(crate) fn restore_key(pane: u64, category: Category) -> String {
    let part = category.path().rsplit('/').next().unwrap_or_default();
    format!("analytics-{pane}-budgets-{part}-use-shared")
}

/// Why window `which` can't switch `category` back to the shared list
/// now, in words for the person; none when it can. Anything else in the
/// draft, or any editor or Budgets dialog open, holds it off: the switch
/// is reviewed alone and never carries other work along.
pub(crate) fn restore_blocked(s: &App, which: impl Which, category: Category) -> Option<String> {
    let window = s.windows.id_of(which);
    if let Some(why) = budget_edit::edit_blocked(s, window) {
        return Some(why);
    }
    let open = editors(s);
    let idle = open.editors().next().is_none() && open.rules().is_none() && open.media().is_none();
    if !idle || !page::restorable(&s.data.settings, Driver::level_reads(&s.data), category) {
        return Some(words::FINISH_FIRST.into());
    }
    None
}

/// Use shared … budgets… in `pane`: the list goes back to the shared one
/// in the draft and its review opens in this window. It never saves; a
/// review that doesn't open leaves nothing in the draft.
pub(crate) fn restore(s: &mut App, pane: u64, category: Category, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || restore_blocked(s, window, category).is_some() {
        return;
    }
    let mut staged = false;
    Shown::apply(&mut s.data.settings, |state| {
        staged = named_maps::stage_restore(state, category.path()) == Ok(true);
        staged
    });
    if !staged {
        return;
    }
    budget_edit::draft_changed(s);
    let opened = budget_edit::open_review(s, pane, tx, None, move |plan| {
        Opened::Named(Box::new(Form {
            plan,
            pane,
            restore: Some(category),
            since: None,
        }))
    });
    if !opened {
        clear_restore(s, window, category);
    }
}

/// Cancel a switch back to shared limits only if it is the draft's sole
/// change and approval hasn't been sent. Release this window's plan first.
pub(crate) fn clear_restore(s: &mut App, which: impl Which, category: Category) {
    let Some(key) = budget_edit::key(s) else {
        return;
    };
    let window = s.windows.id_of(which);
    let sole = s
        .data
        .settings
        .drafts
        .get(&key)
        .is_some_and(|draft| page::sole_restore(draft, category));
    let review = Driver::level_review(&s.data);
    if !sole || review.locked(&key) {
        return;
    }
    let me = Driver::owner(s, window);
    if let Some(plan) = review
        .unsent()
        .filter(|plan| plan.key == key && plan.owner == me)
        .cloned()
    {
        Driver::update_level_review(s, |review| {
            review.cancel(&plan);
        });
    }
    if Driver::discard_draft(s, window, &key) {
        s.panes.settings.budgets.discarded();
    }
}

/// Drop an abandoned switch back to shared limits once no window shows its
/// review and no request is in flight. Returns true if the draft was removed.
pub(crate) fn reconcile(s: &mut App) -> bool {
    let Some(key) = budget_edit::key(s) else {
        return false;
    };
    let Some(category) = s.data.settings.drafts.get(&key).and_then(|draft| {
        page::sole(draft).filter(|category| page::sole_restore(draft, *category))
    }) else {
        return false;
    };
    let review = Driver::level_review(&s.data);
    if budget_edit::reviewing(s).is_some() || review.locked(&key) || review.unsent().is_some() {
        return false;
    }
    let Some(window) = s
        .windows
        .ids()
        .into_iter()
        .find(|window| super::budgets::shown_in(s, *window) && !Driver::read_only(s, *window))
    else {
        return false;
    };
    clear_restore(s, window, category);
    !s.data.settings.drafts.contains_key(&key)
}

/// Why window `which` can't replace the stale review of `plan` with a new
/// one; none when Review again can.
pub(crate) fn review_again_blocked(s: &App, which: impl Which, plan: &PlanId) -> Option<String> {
    budget_edit::review_blocked_by(s, which, Some(plan))
}

/// Review again in the stale review of `plan`: a new review of the draft
/// over the current read opens in its place, naming what the shared list
/// changed since. It approves nothing: the new review's own plan has to
/// come and its own control be pressed.
pub(crate) fn review_again(s: &mut App, pane: u64, plan: &PlanId, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat()
        || !budget_edit::review_on_top(s, window, plan)
        || review_again_blocked(s, window, plan).is_some()
    {
        return;
    }
    let restore = match &*s.windows.get(window).dialog {
        Some(Dialog::Budget(opened)) => match &**opened {
            Opened::Named(form) => form.restore,
            _ => None,
        },
        _ => None,
    };
    let since = dialog::since(s, plan);
    budget_edit::release(s, plan, tx);
    let opened = budget_edit::open_review(s, pane, tx, Some(plan), move |next| {
        Opened::Named(Box::new(Form {
            plan: next,
            pane,
            restore,
            since,
        }))
    });
    if opened {
        // The stale review's comparison is done with: a later one starts
        // from the read the new review is shown with.
        let owner = Driver::owner(s, window);
        Driver::update_level_review(s, |review| {
            review.close_named_comparison(owner);
        });
    }
}

/// Section `category`'s head: its title, with the switch back to the
/// shared list when this computer keeps its own copy; the line that says
/// which; and the periods over their columns when the rows have amounts.
pub(super) fn head(
    s: &App,
    window: WindowId,
    pane: u64,
    category: Category,
    title: &str,
    columns: bool,
    lay: Layout,
) -> El {
    let p = &s.palette;
    let Some(standing) = standing(s, category) else {
        return el();
    };
    let local = standing.is_local();
    let said = words::explanation(category, local, !local && editing(s, category));
    let restore = local.then(|| restore_button(s, window, pane, category));
    let top = row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(
            styled(title, HEADING, p.ink)
                .role("heading")
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap(),
        )
        .children(restore);
    let explanation = rune::text(said.words())
        .font(TEXT)
        .color(p.page_note)
        .spans(vec![
            rune::Span::new(0, said.lead.len())
                .weight(crate::ui::SEMIBOLD)
                .color(p.ink),
        ])
        .role("text")
        .label(said.words())
        .min_w(0.)
        .wrap();
    col()
        .w_full()
        .min_w(0.)
        .pt(S24)
        .pb(S8)
        .gap(S2)
        .child(top)
        .child(explanation)
        .children((columns && !lay.wrapped).then(|| periods(lay, p)))
}

/// The periods named over their columns, under a list's head.
fn periods(lay: Layout, p: &Palette) -> El {
    let label = |words: &str| {
        row()
            .w(lay.amount)
            .justify_end()
            .child(styled(words, LABEL, p.page_note).nowrap())
    };
    row()
        .w_full()
        .min_w(0.)
        .pt(S8)
        .px(lay.pad)
        .gap(lay.gap)
        .items_end()
        .child(el().grow(1.).min_w(0.))
        .child(label(rules::TODAY))
        .child(label(rules::THIS_MONTH))
        .child(el().w(lay.action))
}

/// The section's switch back to the shared list: off, saying why, while
/// this window can't make it.
fn restore_button(s: &App, window: WindowId, pane: u64, category: Category) -> El {
    let words = words::restore_control(category);
    let blocked = restore_blocked(s, window, category);
    let label = match &blocked {
        Some(why) => format!("{words}, {why}"),
        None => words.clone(),
    };
    Button::new(words.as_str())
        .variant(ButtonVariant::Ghost)
        .disabled(blocked.is_some())
        .on_press(move |s: &mut App, tx: &mut Tx| restore(s, pane, category, tx))
        .build(&s.kit)
        .press_on_return()
        .key(restore_key(pane, category))
        .label(label)
}

/// The line under a row's name: what the page says of it, then where this
/// computer's own copy differs, what the shared list holds.
pub(super) fn about(s: &App, data: &Row) -> Option<String> {
    let detail =
        Category::row(&data.scope).and_then(|(category, id)| standing(s, category)?.detail(id));
    match (&data.about, detail) {
        (Some(about), Some(detail)) => Some(format!("{about} \u{b7} {detail}")),
        (about, detail) => about.clone().or(detail),
    }
}

/// The line over an open row's fields while its list is the shared one:
/// editing makes this computer's own copy of the whole list.
pub(super) fn copy_lead(s: &App, scope: &Scope) -> Option<El> {
    let (category, _) = Category::row(scope)?;
    if standing(s, category)?.is_local() {
        return None;
    }
    let p = &s.palette;
    let rest = words::copy_lead(category);
    Some(
        col()
            .min_w(0.)
            .gap(S2)
            .role("text")
            .label(format!("{}. {rest}", words::THIS_COMPUTER))
            .child(
                rune::text(words::THIS_COMPUTER)
                    .font(TEXT)
                    .color(p.ink)
                    .spans(vec![
                        rune::Span::new(0, words::THIS_COMPUTER.len()).weight(crate::ui::SEMIBOLD),
                    ])
                    .a11y_hidden(),
            )
            .child(
                styled(rest, TEXT, p.page_note)
                    .min_w(0.)
                    .wrap()
                    .a11y_hidden(),
            ),
    )
}

/// Whether the draft holds a whole list.
pub(super) fn holds_lists(s: &App) -> bool {
    s.data
        .settings
        .drafts
        .get(&rules::settings::key())
        .is_some_and(|draft| !page::lists(draft).is_empty())
}

/// The bar's line for a draft whose one change is one period of one list.
pub(super) fn foot_line(s: &App) -> Option<String> {
    let state = &s.data.settings;
    let draft = state.drafts.get(&rules::settings::key())?;
    let category = page::sole(draft)?;
    let review = list::review(state, Driver::level_reads(&s.data), category)?;
    let comparison = review.comparison.ok()?;
    let labels = dialog::labels(s, category, [&comparison], []);
    words::foot_line(&labels, &comparison, page::sides(state, category))
}

/// Whether window `window` shows the review of a switch back to the shared
/// list alone: its bar under the list has nothing to add.
pub(super) fn foot_hidden(s: &App, window: WindowId) -> bool {
    let sole_restore = s
        .data
        .settings
        .drafts
        .get(&rules::settings::key())
        .is_some_and(|draft| {
            page::sole(draft).is_some_and(|category| page::sole_restore(draft, category))
        });
    sole_restore && budget_edit::reviewing(s).is_some_and(|(reviewer, _)| reviewer == window)
}

#[cfg(all(test, tests_in = "analytics"))]
#[path = "budget_named_tests.rs"]
mod tests;
