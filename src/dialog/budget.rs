//! Budgets' dialogs, each drawn in the window that opened it. Budget
//! rules holds the two rules' choices in the draft on Done, and never
//! saves. Review shows each value the draft changes, from what this
//! computer's settings hold to what they would hold, and how saving goes
//! as the daemon's plan says; only its Apply, pressed for the plan it
//! shows, saves. The shared review compares a single limit and sends it only
//! after this computer confirms the change.

use alfonso_core::panes::settings::review::PlanId;
use alfonso_core::panes::settings::words as settings_words;
use alfonso_core::panes::spending::editors::{Rule, Ticket};
use alfonso_core::panes::spending::foot::Saving;
use alfonso_core::panes::spending::named_maps::Category;
use alfonso_core::panes::spending::review::{self as words, Change, Field};
use alfonso_core::panes::spending::{self as rules, Scope, Span, Spent, day_start};
use rune::{El, Tx, col, el, row};

use super::{Dialog, Foot, Frame, Ground, Head, Weight, foot_action, form_button};
use crate::panes::analytics::{
    budget_draw, budget_edit, budget_media, budget_media_edit, budget_named,
    budget_shared::{
        self,
        restore::{self, Own},
    },
    budgets,
};
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow};
use crate::ui::choice_card::{Card, Mark, choice_card};
use crate::ui::scale::{BUDGETS_DIALOG, HEADING, PAGE, S2, S4, S8, S12, S16, S24, TEXT, TITLE};

pub(crate) mod check;
mod facts;
pub(crate) mod media;
pub(crate) mod named;
mod shared;

/// The room between a shared budget review's words and the dialog's sides:
/// one small step wider than the room above and below them, so the words
/// sit clear of the dialog's rounded corners and line up under its title.
const REVIEW_INSET_X: f32 = S16 + S4;

/// Which of Budgets' dialogs is open, and what it was opened for.
pub enum Opened {
    /// Budget rules, for the dialog the shared record opened with
    /// `ticket`, and why its last Done held nothing.
    Rules {
        ticket: Ticket,
        pane: u64,
        refused: Option<String>,
    },
    /// The review of `plan`, which only this window's Apply can save.
    /// `media` is the media rule whose Done opened it, which Back opens
    /// the media rule dialog on again.
    Review {
        plan: PlanId,
        pane: u64,
        media: Option<String>,
    },
    /// An ordinary local review of removing one override.
    Restore {
        plan: PlanId,
        pane: u64,
    },
    /// The media rule dialog, for the dialog the shared record opened.
    Media(Box<media::Form>),
    /// A media rule's facts, by the rule's id.
    Facts {
        rule: String,
        pane: u64,
    },
    /// Check an Alfonso.
    Check(Box<check::Form>),
    /// A review that says more than the draft holds: one that switched a
    /// list back to the shared one, or that replaced a stale review.
    Named(Box<named::Form>),
    Shared(SharedOpened),
}

impl Opened {
    /// Whether one of the two dialogs that change a rule holds a choice that
    /// its Done hasn't put into the budgets' draft. The reviews show that
    /// draft, which stays on the page.
    pub(super) fn holds_changes(&self, s: &App) -> bool {
        match self {
            Self::Rules { .. } => budget_edit::rules_changed(s),
            Self::Media(_) => {
                let media = budget_edit::editors(s).media();
                media
                    .is_some_and(alfonso_core::panes::spending::media::editor::MediaDialog::changed)
            }
            Self::Review { .. }
            | Self::Restore { .. }
            | Self::Facts { .. }
            | Self::Check(_)
            | Self::Named(_)
            | Self::Shared(_) => false,
        }
    }
}

pub enum SharedOpened {
    Review(crate::source::settings_reads::shared::Owner),
    Results { pane: u64 },
}

impl Opened {
    /// Whether the computer is asking the person to verify it's them for the
    /// shared limit this reviews.
    pub(crate) fn verifies(&self, s: &App) -> bool {
        matches!(self, Self::Shared(SharedOpened::Review(owner))
            if crate::source::settings_reads::shared::verifies(s, *owner))
    }

    pub(crate) fn review(plan: PlanId, pane: u64) -> Self {
        Self::Review {
            plan,
            pane,
            media: None,
        }
    }

    pub(crate) fn rules(ticket: Ticket, pane: u64) -> Self {
        Self::Rules {
            ticket,
            pane,
            refused: None,
        }
    }

    /// Whether this is the review of a limit for all computers that `owner`
    /// names.
    pub(crate) fn reviews_limit(
        &self,
        owner: crate::source::settings_reads::shared::Owner,
    ) -> bool {
        matches!(self, Self::Shared(SharedOpened::Review(current)) if *current == owner)
    }

    /// The review the dialog shows, for Review.
    pub(crate) fn review_plan(&self) -> Option<&PlanId> {
        match self {
            Self::Review { plan, .. } | Self::Restore { plan, .. } => Some(plan),
            Self::Named(form) => Some(&form.plan),
            _ => None,
        }
    }
}

/// The review's controls.
pub(crate) const APPLY: &str = "budget-review-apply";
pub(crate) const BACK: &str = "budget-review-back";
/// The rules dialog's controls.
pub(crate) const RULES_DONE: &str = "budget-rules-done";
pub(crate) const RULES_CANCEL: &str = "budget-rules-cancel";

/// The key of one choice of a rule in the rules dialog.
pub(crate) fn choice_key(path: &str, choice: &str) -> String {
    let rule = path.rsplit('/').next().unwrap_or(path);
    format!("budget-rule-{rule}-{choice}")
}

/// Window `tx`'s Budgets dialog is closing, by Back, Cancel, its close
/// button or Escape: a review not sent yet is given back, and the rules'
/// or the media rule's unconfirmed choices go. The draft stays as it is,
/// except that a switch back to a shared amount or list made by the dialog
/// closing goes with it.
pub(super) fn closing(s: &mut App, tx: &Tx) {
    enum Held {
        Review(PlanId),
        Restore(PlanId),
        Named(PlanId, Option<Category>),
        Rules(Ticket),
        Media(Ticket),
        Shared(crate::source::settings_reads::shared::Owner),
        Nothing,
    }
    let held = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Budget(opened)) => match &**opened {
            Opened::Review { plan, .. } => Held::Review(plan.clone()),
            Opened::Restore { plan, .. } => Held::Restore(plan.clone()),
            Opened::Named(form) => Held::Named(form.plan.clone(), form.restore),
            Opened::Rules { ticket, .. } => Held::Rules(*ticket),
            Opened::Media(form) => Held::Media(form.ticket),
            Opened::Shared(SharedOpened::Review(owner)) => Held::Shared(*owner),
            Opened::Facts { .. }
            | Opened::Check(_)
            | Opened::Shared(SharedOpened::Results { .. }) => Held::Nothing,
        },
        _ => return,
    };
    match held {
        Held::Review(plan) => budget_edit::release(s, &plan, tx),
        Held::Restore(plan) => {
            budget_edit::release(s, &plan, tx);
            restore::release(s, &plan);
        }
        Held::Named(plan, restore) => {
            budget_edit::release(s, &plan, tx);
            if let Some(category) = restore {
                budget_named::clear_restore(s, tx.window_key(), category);
            }
        }
        Held::Rules(ticket) => budget_edit::cancel_rules(s, ticket, tx),
        Held::Media(ticket) => budget_media_edit::cancel(s, tx.window_key(), ticket),
        Held::Shared(owner) => crate::source::settings_reads::shared::close(s, owner),
        Held::Nothing => {}
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    match opened {
        Opened::Review { plan, pane, media } => review(s, plan, *pane, media.as_deref(), None),
        Opened::Restore { plan, .. } => restore_review(s, plan),
        Opened::Named(form) => review(s, &form.plan, form.pane, None, Some(form)),
        Opened::Rules {
            ticket,
            refused,
            pane,
        } => rules_dialog(s, *ticket, *pane, refused.as_deref()),
        Opened::Media(form) => media::draw(s, form),
        Opened::Facts { rule, pane } => facts::draw(s, rule, *pane),
        Opened::Check(form) => check::draw(s, form),
        Opened::Shared(SharedOpened::Review(owner)) => shared::draw(s, *owner),
        Opened::Shared(SharedOpened::Results { pane }) => {
            shared::results::draw(s, *pane, None, None)
        }
    }
}

fn restore_review(s: &InWindow, plan: &PlanId) -> Frame {
    let p = &s.palette;
    let title = words::title(1);
    let (saving, ready) = saving(s, plan);
    let current = restore::can_apply(s, plan);
    let mut body = col().w_full().min_w(0.).px(REVIEW_INSET_X).py(S16).gap(S16);
    // The setting that goes back to the shared one: whose it is, its name,
    // what this computer uses now and would use, and what that means.
    let going = restore::held(s, plan).map(|own| match own {
        Own::Limit(preview) => {
            let period = budget_shared::period(preview.span());
            let mut detail = format!(
                "This computer will follow the shared {}, including future changes.",
                period.to_lowercase()
            );
            let (other, unchanged) = preview.other();
            if let Some(cents) = unchanged.filter(|_| current) {
                detail.push_str(&format!(
                    " The {} stays at {}.",
                    budget_shared::period(other).to_lowercase(),
                    rules::money::dollars(cents)
                ));
            }
            (
                format!(
                    "This computer · {}",
                    budget_shared::scope_words(preview.scope())
                ),
                period,
                rules::money::dollars(preview.local()),
                rules::money::dollars(preview.shared()),
                "Remove the override on this computer.",
                detail,
            )
        }
        Own::Zone(zones) => {
            let (now, shared) = zones.own().unwrap_or_default();
            (
                words::THIS_COMPUTER_ONLY.to_owned(),
                day_start::TITLE,
                now.to_owned(),
                shared.to_owned(),
                day_start::REMOVE_OWN,
                day_start::FOLLOWS.to_owned(),
            )
        }
    });
    if let Some((place, title, now, new, lead, detail)) = going {
        // Both columns grow from nothing, so they share the width equally
        // and New starts at the same place whatever either value says.
        let value = |label, value: String| {
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S4)
                .child(words_in(label, TEXT, p.ink_3).wrap())
                .child(words_in(value, PAGE, p.ink).wrap())
        };
        body = body
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S4)
                    .child(
                        col()
                            .w_full()
                            .min_w(0.)
                            .gap(S12)
                            .child(words_in(place, TEXT, p.ink_3).wrap())
                            .child(words_in(title, TITLE, p.ink).wrap())
                            .child(
                                row()
                                    .w_full()
                                    .min_w(0.)
                                    .gap(S24)
                                    .flex_wrap()
                                    .child(value("Current", now))
                                    .child(value("New", new)),
                            ),
                    )
                    .child(el().w_full().h(1.).fill(p.rule)),
            )
            .child(
                col()
                    .min_w(0.)
                    .gap(S2)
                    .child(words_in(lead, TITLE, p.ink).wrap())
                    .child(words_in(detail, TEXT, p.ink_3).wrap()),
            );
    }
    let note = if !current && !Driver::level_review(&s.data).locked(&plan.key) {
        Some(settings_words::PLAN_BASE_CHANGED.into())
    } else if matches!(saving, Saving::Ready { .. }) {
        None
    } else {
        words::note(&saving, &budget_edit::changes(s), 0)
    };
    body = body.children(note.map(|note| {
        words_in(note.clone(), TEXT, p.ink_3)
            .role("status")
            .label(note)
            .min_w(0.)
            .wrap()
    }));
    let back = plan.clone();
    let mut foot = Foot::new([]);
    foot.actions.push(form_button(
        s,
        BACK,
        words::BACK,
        Weight::Plain,
        move |s, tx| {
            if budget_edit::review_on_top(s, tx.window_key(), &back) {
                crate::dialog::close(s, tx);
            }
        },
    ));
    if ready && current {
        let plan = plan.clone();
        foot.actions.push(form_button(
            s,
            APPLY,
            words::APPLY,
            Weight::Primary,
            move |s, tx| {
                budget_edit::apply(s, &plan, APPLY, tx);
            },
        ));
    }
    foot.escape_action(words::BACK);
    Frame {
        width: BUDGETS_DIALOG,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    }
}

/// Where saving `plan` is, from the shared review, and whether Apply may
/// be pressed for it now.
fn saving(s: &App, plan: &PlanId) -> (Saving, bool) {
    let review = Driver::level_review(&s.data);
    let state = &s.data.settings;
    let reads = Driver::level_reads(&s.data);
    let key = &plan.key;
    if review.locked(key) {
        // A lost answer keeps the draft locked until a fresh read says what
        // happened, and Apply is never offered again for it.
        if let Some(why) = review.notice(key) {
            return (Saving::Blocked(why.into()), false);
        }
        let asks = review
            .open_plan(state, reads, key, plan.owner)
            .is_none_or(|open| open.asks());
        return (Saving::Waiting { asks }, false);
    }
    if review.planning(key) && review.unsent() == Some(plan) {
        return (Saving::Checking, false);
    }
    // Apply was pressed on a change that starts a new one-off amount: the
    // plan with the press's time as its start is being made and checked.
    if review.chained().is_some_and(|(pressed, _)| pressed == plan) {
        return (Saving::Checking, false);
    }
    let card = review
        .card(state, reads, key, plan.owner)
        .filter(|card| card.id == *plan);
    let Some(card) = card else {
        let why = review
            .notice(key)
            .or(review.set_aside(key))
            .unwrap_or(settings_words::REVIEW_DRAFT_CHANGED);
        return (Saving::Blocked(why.into()), false);
    };
    if !card.refusals.is_empty() {
        return (Saving::Refused(card.refusals.join(" ")), false);
    }
    if card.approve.is_none() {
        return (Saving::Blocked(card.sentence.into()), false);
    }
    if review.declined(key) {
        return (Saving::Declined, true);
    }
    if let Some(failed) = review.notice(key) {
        return (Saving::Failed(failed.into()), true);
    }
    match review.open_plan(state, reads, key, plan.owner) {
        Some(open) => (
            Saving::Ready {
                tightening_only: open.tightening_only,
                unstamped: open.unstamped,
            },
            true,
        ),
        None => (Saving::Checking, false),
    }
}

fn words_in(value: impl Into<String>, style: rune::TextStyle, ink: rune::Color) -> El {
    rune::text(value.into()).font(style).color(ink)
}

/// One change: its value's name, then what is saved now and what it would
/// be, side by side.
fn change_block(s: &App, change: &Change) -> El {
    let p = &s.palette;
    let side = |label: &str, value: &str| {
        col()
            .grow(1.)
            .min_w(0.)
            .gap(S4)
            .child(words_in(label, TEXT, p.ink_3))
            .child(words_in(value, PAGE, p.ink).min_w(0.).wrap())
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .role("text")
        .label(format!(
            "{}. {}: {}. {}: {}.",
            change.field.label(),
            words::CURRENT,
            change.current,
            words::NEW,
            change.new
        ))
        .child(
            words_in(change.field.label(), HEADING, p.ink)
                .role("heading")
                .min_w(0.)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S16)
                .child(side(words::CURRENT, &change.current))
                .child(side(words::NEW, &change.new)),
        )
}

/// The row a limit belongs to, as the page shows it.
fn row_of<'a>(page: &'a rules::Page, scope: &Scope) -> Option<&'a rules::Row> {
    match page {
        rules::Page::Shown(shown) => shown.rows().find(|row| row.scope == *scope),
        _ => None,
    }
}

/// How much of a period's spending counts toward the one limit a review
/// changes, as the Spending Tracker reports it, and what that amount is known
/// to leave out.
fn counts(page: &rules::Page, change: &Change) -> Option<(String, Option<String>)> {
    let Field::Period(span) = change.field else {
        return None;
    };
    let row = row_of(page, change.scope.as_ref()?)?;
    let cell = match span {
        Span::Day => &row.day,
        Span::Month => &row.month,
    };
    match cell.spent {
        Spent::Cents(cents) if !cell.waiting => {
            Some((words::counts_toward(span, cents), row.without.clone()))
        }
        _ => None,
    }
}

/// The review of the draft. A review the shared list changed under says
/// what changed instead; a copy of a list, or a switch back, alone in the
/// draft takes its own words. Otherwise each value, media rule and list the
/// draft changes is shown once, with what saving asks for.
fn review(
    s: &InWindow,
    plan: &PlanId,
    pane: u64,
    media: Option<&str>,
    form: Option<&named::Form>,
) -> Frame {
    if let Some(frame) = named::stale(s, plan, pane) {
        return frame;
    }
    if media.is_none()
        && let Some(frame) = named::sole(s, plan, pane, form)
    {
        return frame;
    }
    let p = &s.palette;
    let changes = budget_edit::changes(s);
    let rules = budget_media::reviews(s);
    let lists = named::listed(s, form, false);
    let page = budgets::page(s);
    let name = |change: &Change| {
        change
            .scope
            .as_ref()
            .and_then(|scope| row_of(&page, scope))
            .map(|row| row.name.clone())
    };
    let (saving, can_apply) = saving(s, plan);
    // A whole list is worded as a media rule is: the line says only whether
    // saving asks for this computer's check.
    let note = words::note(&saving, &changes, rules.len() + lists.len());
    let count = if lists.is_empty() {
        changes.len() + rules.len()
    } else {
        budget_edit::change_count(s)
    };
    let title = words::title(count);
    let mut head = Head::new(s, title.clone());
    let mut body = col().w_full().min_w(0.).padding(S16).gap(S16);
    if let ([one], [], []) = (changes.as_slice(), rules.as_slice(), lists.as_slice()) {
        let place = match name(one) {
            Some(name) => format!("{name} \u{b7} {}", words::THIS_COMPUTER_ONLY),
            None => words::THIS_COMPUTER_ONLY.into(),
        };
        body = body.child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(words_in(place, TEXT, p.ink_3).min_w(0.).wrap())
                .child(change_block(s, one)),
        );
    } else {
        if !changes.is_empty() || !lists.is_empty() {
            head.subtitle = Some(words::THIS_COMPUTER_ONLY.into());
        }
        body = body.children(changes.iter().map(|change| {
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .children(name(change).map(|name| words_in(name, TEXT, p.ink_3).min_w(0.).wrap()))
                .child(change_block(s, change))
        }));
    }
    body = body.children(rules.iter().map(|rule| media::review_block(s, rule)));
    body = body.children(lists.iter().map(|listed| named::block(s, listed)));
    let counted = match (changes.as_slice(), lists.is_empty()) {
        ([one], true) => counts(&page, one),
        _ => None,
    };
    // A list the current read can't show can't be approved.
    let can_apply = can_apply && lists.iter().all(|listed| listed.said.is_ok());
    body = body
        .child(el().w_full().h(1.).fill(p.rule))
        .children(counted.map(|(words, without)| {
            let without = without.map(|words| words_in(words, TEXT, p.ink_3).min_w(0.).wrap());
            col()
                .w_full()
                .min_w(0.)
                .gap(S2)
                .child(words_in(words, TITLE, p.ink).min_w(0.).wrap())
                .children(without)
        }))
        .children(note.map(|words| {
            words_in(words.clone(), TEXT, p.ink_3)
                .role("status")
                .label(words)
                .min_w(0.)
                .wrap()
        }));
    let mut foot = Foot::new([]);
    let back = plan.clone();
    let staged = media.map(str::to_owned);
    foot.actions.push(form_button(
        s,
        BACK,
        words::BACK,
        Weight::Plain,
        move |s, tx| {
            // A press from this review while another dialog covers it
            // closes nothing.
            if budget_edit::review_on_top(s, tx.window_key(), &back) {
                crate::dialog::close(s, tx);
                match &staged {
                    // Back to the media rule the review was opened from,
                    // as the draft now holds it.
                    Some(rule) => budget_media_edit::reopen(s, pane, rule, tx),
                    None => crate::ui::focus_when_shown(tx, budgets::review_key(pane)),
                }
            }
        },
    ));
    foot.actions.push(if can_apply {
        let plan = plan.clone();
        form_button(s, APPLY, words::APPLY, Weight::Primary, move |s, tx| {
            budget_edit::apply(s, &plan, APPLY, tx)
        })
    } else {
        foot_action(s, APPLY, words::APPLY, Weight::Preparing)
            .bind(|button| button.disabled(true).focusable(false))
    });
    Frame {
        width: BUDGETS_DIALOG,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// One rule's section: its title, a line when its saved choice is one this
/// app doesn't offer, and its two choices. A rule the settings don't let
/// this computer change shows its choice and can't be changed.
fn rule_section(s: &App, ticket: Ticket, rule: &Rule, title: &str) -> El {
    let p = &s.palette;
    let unknown = rule
        .opened
        .as_deref()
        .filter(|word| words::choice_title(word).is_none())
        .filter(|_| rule.picked == rule.opened);
    let path = rule.path;
    let choices = rule.choices.map(|choice| {
        let detail = [words::choice_about(choice).to_owned()];
        let card = choice_card(
            s,
            Card {
                key: choice_key(path, choice),
                label: words::choice_title(choice).unwrap_or(choice),
                detail: &detail,
                mark: Mark::Radio(rule.picked.as_deref() == Some(choice)),
                current: false,
                aside: None,
                note: None,
                danger: false,
            },
            move |s, tx| budget_edit::pick(s, ticket, path, choice, tx),
        );
        if rule.editable {
            card
        } else {
            card.disabled(true)
        }
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            words_in(title, HEADING, p.ink)
                .role("heading")
                .min_w(0.)
                .wrap(),
        )
        .children(unknown.map(|_| words_in(words::UNRECOGNIZED, TEXT, p.page_warning)))
        .children(choices)
}

fn rules_dialog(s: &InWindow, ticket: Ticket, pane: u64, refused: Option<&str>) -> Frame {
    let p = &s.palette;
    let dialog = budget_edit::editors(s)
        .rules()
        .filter(|dialog| dialog.ticket == ticket);
    let mut body = col().w_full().min_w(0.).padding(S16).gap(S16);
    if let Some(dialog) = dialog {
        body = body
            .child(rule_section(s, ticket, &dialog.at_limit, words::AT_A_LIMIT))
            .children(
                dialog
                    .when_unreachable
                    .as_ref()
                    .map(|rule| rule_section(s, ticket, rule, words::WHEN_UNREACHABLE)),
            );
    }
    body = body
        .child(words_in(words::RULES_NOTE, TEXT, p.ink_3).min_w(0.).wrap())
        .children(refused.map(|why| {
            words_in(why, TEXT, p.danger)
                .role("status")
                .label(why)
                .min_w(0.)
                .wrap()
        }));
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.actions.push(form_button(
        s,
        RULES_CANCEL,
        words::CANCEL,
        Weight::Plain,
        move |s, tx| {
            // A press from this dialog while another covers it closes
            // nothing.
            if budget_edit::rules_on_top(s, tx.window_key(), ticket) {
                crate::dialog::close(s, tx);
                if !crate::dialog::discard::asks(s, tx.window_key()) {
                    crate::ui::focus_when_shown(tx, budget_draw::rules_key(pane));
                }
            }
        },
    ));
    foot.actions.push(form_button(
        s,
        RULES_DONE,
        rules::DONE,
        Weight::Primary,
        move |s, tx| {
            if !budget_edit::rules_on_top(s, tx.window_key(), ticket) {
                return;
            }
            match budget_edit::rules_done(s, ticket, tx) {
                Ok(()) => {
                    crate::dialog::close_now(s, tx);
                    crate::ui::focus_when_shown(tx, budget_draw::rules_key(pane));
                }
                Err(why) => {
                    if let Some(Dialog::Budget(opened)) =
                        &mut *s.windows.get_mut(tx.window_key()).dialog
                        && let Opened::Rules { refused, .. } = &mut **opened
                    {
                        *refused = Some(why);
                    }
                }
            }
        },
    ));
    Frame {
        width: BUDGETS_DIALOG,
        label: words::RULES_TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, words::RULES_TITLE),
        body,
        foot,
    }
}
