use alfonso_core::panes::approval_key::{
    CONFIRM, System, first_allow::TWICE, shared_settings::EACH,
};
use alfonso_core::panes::spending::{
    Span, day_start,
    shared::{Change, SharedEdit, StagedEdit},
};
use rune::{El, Key, Mods, Phase, Tx, col, el, row};

use super::{
    Foot, Frame, Ground, Head, REVIEW_INSET_X, Weight, foot_action, form_button, words_in,
};
use crate::{
    panes::analytics::budget_shared::{
        self, current, new_value, override_words, period, scope_words,
    },
    source::settings_reads::shared::{self, Action, Frame as State, Gesture, Owner},
    state::{App, InWindow},
    ui::scale::{BUDGETS_DIALOG, PAGE, S2, S4, S8, S12, S16, S24, TEXT, TITLE},
};

pub(super) mod results;

pub(super) fn draw(s: &InWindow, owner: Owner) -> Frame {
    let held = shared::view(s, owner);
    let state = held.map_or(State::Checking, |view| view.frame);
    if state == State::Published {
        let left = shared::day_start_left(s, owner).then_some(day_start::LIMIT_ALONE);
        return results::draw(s, owner.pane, shared::published(s, owner).as_ref(), left);
    }
    let changes = if held
        .and_then(|view| view.draft.limit())
        .and_then(StagedEdit::day_start)
        .is_some()
    {
        "Review 2 changes"
    } else {
        "Review 1 change"
    };
    let (title, back) = match state {
        State::Stale(_) => ("Review again", "Back to editing"),
        State::Offline(_, _) => ("Can’t save the shared budget", "Back to editing"),
        State::Unknown => ("Did the shared budget change?", "Close"),
        State::Saving | State::RetryChecking => (changes, "Close"),
        _ => (changes, "Back"),
    };
    let mut body = col().w_full().min_w(0.).px(REVIEW_INSET_X).py(S16).gap(S16);
    if let Some(shared::View { draft, enabled, .. }) = held {
        body = match state {
            State::Stale(why) => body.child(explained(headline(s, why), [status(s, "Your draft is still here. Compare it with the latest limits before applying it.")])),
            State::Offline(why, _) => {
                let note = match why {
                    "The hub isn’t available." => Some(
                        "Your draft stays here. Nothing will be sent automatically when your main computer reconnects.",
                    ),
                    shared::NOT_SET_UP => Some(
                        "A limit for all computers asks you to verify it\u{2019}s you here. Set that up once in Computers, then review the limit again. Your draft stays here.",
                    ),
                    _ => None,
                };
                body.child(explained(headline(s, why), note.map(|words| status(s, words))))
            }
            State::Unknown => {
                let note = if matches!(enabled, Some((Action::Retry, _))) {
                    status(s, &match draft {
                        SharedEdit::Limit(limit) => lost(limit.span(), limit.change()),
                        SharedEdit::DayStart(zone) => day_start::maybe_set(zone.zone()),
                    })
                } else {
                    status(s, "Check where it applies before making another change.")
                };
                body.child(explained(headline(s, "Your main computer didn’t confirm the change."), [note]))
            }
            _ => {
                // Only the instruction to confirm stands out; a step still
                // under way keeps the quieter status line in the same place.
                let line = match state {
                    State::FirstApply => first_line(s, held.and_then(|view| view.first_reason).unwrap_or(TWICE)),
                    State::First(step) => first_line(s, &step.line()),
                    State::Typed => status(s, &typed(s)),
                    State::Checking | State::RetryChecking => status(s, "Checking the shared budget…"),
                    State::Signing => status(s, "Verify it\u{2019}s you…"),
                    State::Saving => status(s, "Saving the shared budget…"),
                    State::Approvable => confirm(s, approval_of(draft).0),
                    _ => unreachable!("handled other shared review frames"),
                };
                let kept = match draft {
                    SharedEdit::Limit(limit) => {
                        let span = limit.span();
                        override_words(span, limit.amounts(span).local_override)
                    }
                    SharedEdit::DayStart(zone) => {
                        zone.held().local.as_deref().map(day_start::keeps_own)
                    }
                };
                let notes = (state == State::Approvable)
                    .then(|| status(s, approval_of(draft).1))
                    .into_iter()
                    .chain(
                        held.and_then(|view| view.first_reason)
                            .filter(|_| state == State::Approvable)
                            .map(|words| status(s, words)),
                    )
                    .chain(kept.map(|words| status(s, &words)))
                    .chain((state == State::Approvable && asks_twice(s, draft)).then(|| status(s, EACH)));
                body.child(
                    col()
                        .w_full()
                        .min_w(0.)
                        .gap(S4)
                        .child(comparison(s, draft))
                        .children(draft.limit().and_then(StagedEdit::day_start).map(|zone| {
                            let apart = budget_shared::apart(s, zone);
                            words_in(day_start::set_with_limit(zone, &apart), TEXT, s.palette.ink)
                                .min_w(0.)
                                .wrap()
                                .pt(S8)
                                .pb(S4)
                        }))
                        .child(el().w_full().h(1.).fill(s.palette.rule)),
                )
                .child(explained(line, notes))
            }
        };
    } else {
        body = body.child(status(s, "Checking the shared budget…"));
    }
    let mut foot = Foot::new([]);
    foot.escape_action(back);
    foot.actions.push(form_button(
        s,
        "budget-shared-back",
        back,
        Weight::Plain,
        move |s, tx| {
            if s.windows.id_of(tx.window_key()) == owner.window && shared::on_top(s, owner) {
                crate::dialog::close(s, tx);
            }
        },
    ));
    if state == State::Offline(shared::NOT_SET_UP, false) {
        foot.actions.push(form_button(
            s,
            "budget-shared-set-up",
            "Open Computers",
            Weight::Primary,
            move |s, tx| {
                if s.windows.id_of(tx.window_key()) == owner.window && shared::on_top(s, owner) {
                    crate::dialog::close(s, tx);
                    crate::panes::computers::open_here(s, tx);
                }
            },
        ));
    }
    if let State::First(step) = state {
        // The pressed Apply keeps its place, and takes no press.
        foot.actions.push(
            foot_action(
                s,
                "budget-shared-first",
                step.button("Apply"),
                Weight::Preparing,
            )
            .bind(|button| button.disabled(true).focusable(false)),
        );
    }
    if let Some((action, instance)) = held.and_then(|view| view.enabled) {
        let label = match (state, action) {
            (_, Action::Apply) => "Apply",
            (_, Action::Confirm) => CONFIRM,
            (_, Action::Retry) => "Try again",
            (State::Offline(_, _), _) | (_, Action::ReviewAgain) => "Review again",
            (_, Action::Compare) => "Compare changes",
        };
        let key = format!("budget-shared-action-{}-{instance}", owner.opening);
        foot.actions.push(
            foot_action(s, "budget-shared-action", label, Weight::Primary)
                .bind(move |button| bind_action(button, key, owner, action, instance)),
        );
    }
    Frame {
        width: BUDGETS_DIALOG,
        label: title.into(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    }
}

/// A line of an Apply that also sets this computer up, as tall as the one
/// before the press, so no step moves the dialog.
fn first_line(s: &App, words: &str) -> El {
    let room = BUDGETS_DIALOG - 2. * REVIEW_INSET_X - 2.;
    let tall = rune::text::measure(TWICE, &[], TEXT, Some(room)).1;
    status(s, words).min_h(tall)
}

/// What Connected Devices asks to be confirmed, whole.
fn typed(s: &App) -> String {
    let _ = s.data.approval_keys.seen();
    let rules = &s.data.approval_keys.registration;
    rules
        .local_confirmation()
        .map(|(_, summary)| summary.to_owned())
        .unwrap_or_default()
}

/// Whether the system asks once for the limit and once more for the zone it
/// brings, as far as that is known before the press: Windows asks at each
/// signature, and one signature covers both only where a list can be signed.
fn asks_twice(s: &App, draft: &SharedEdit) -> bool {
    draft.limit().and_then(StagedEdit::day_start).is_some()
        && s.data.approval_keys.system == System::Windows
        && !s.data.module_names.can_check_setting_list_readers()
}

fn gesture(key: &Key) -> Option<Gesture> {
    match key {
        Key::Enter => Some(Gesture::Enter),
        Key::Text(text) if text == " " => Some(Gesture::Space),
        _ => None,
    }
}

fn bind_action(button: El, key: String, owner: Owner, action: Action, instance: u64) -> El {
    let keyboard = key.clone();
    button
        .key(key.clone())
        .focusable(true)
        .on_drag(move |s: &mut App, drag, tx| {
            if matches!(drag.phase, Phase::Down) {
                shared::hold(s, owner, action, instance, Gesture::Pointer, tx);
            }
        })
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let pointer = tx.press_point().is_some().then_some(Gesture::Pointer);
            shared::activate(s, owner, action, instance, &key, pointer, tx);
        })
        .on_key(move |s: &mut App, ev, tx| {
            let Some(gesture) = gesture(&ev.key) else {
                return false;
            };
            if ev.mods == Mods::default() {
                shared::hold(s, owner, action, instance, gesture, tx);
            }
            true
        })
        .on_key_up(move |s: &mut App, ev, tx| {
            let Some(gesture) = gesture(&ev.key) else {
                return false;
            };
            shared::activate(s, owner, action, instance, &keyboard, Some(gesture), tx);
            true
        })
        .on_focus_change(move |s: &mut App, focused, _tx| {
            if !focused {
                shared::cancel_hold(s, owner, instance);
            }
        })
}

fn status(s: &App, words: &str) -> El {
    words_in(words, TEXT, s.palette.ink_3)
        .min_w(0.)
        .wrap()
        .role("status")
        .label(words)
}

fn headline(s: &App, words: &str) -> El {
    words_in(words, TITLE, s.palette.ink).min_w(0.).wrap()
}

/// The instruction to confirm, as strong as a headline but still read out
/// as the review's status.
fn confirm(s: &App, words: &str) -> El {
    headline(s, words).role("status").label(words)
}

/// A headline with the lines that explain it, set close together so they
/// read as one block. The lines follow each other at their own line height,
/// as one paragraph's lines would.
fn explained(headline: El, notes: impl IntoIterator<Item = El>) -> El {
    let notes: Vec<El> = notes.into_iter().collect();
    col()
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(headline)
        .children((!notes.is_empty()).then(|| col().w_full().min_w(0.).children(notes)))
}

fn comparison(s: &App, draft: &SharedEdit) -> El {
    // Both columns grow from nothing, so they share the width equally and
    // New starts at the same place whatever either value says.
    let value = |label, words: String| {
        col()
            .min_w(0.)
            .grow(1.)
            .shrink()
            .gap(S4)
            .child(status(s, label))
            .child(words_in(&words, PAGE, s.palette.ink).min_w(0.).wrap())
    };
    let (place, title, now, new) = match draft {
        SharedEdit::Limit(limit) => (
            format!("All computers · {}", scope_words(limit.scope())),
            period(limit.span()),
            current(limit.amounts(limit.span()).shared),
            new_value(limit.change()),
        ),
        SharedEdit::DayStart(zone) => (
            "All computers".to_owned(),
            day_start::TITLE,
            zone.held().shared.clone().unwrap_or_else(|| current(None)),
            zone.zone().to_owned(),
        ),
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .child(status(s, &place))
        .child(headline(s, title))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S24)
                .flex_wrap()
                .child(value("Current", now))
                .child(value("New", new)),
        )
}

const WHEN_THEY_RECONNECT: &str = "Computers that are offline can apply it when they reconnect.";

/// The instruction to confirm `draft`, and what follows it.
fn approval_of(draft: &SharedEdit) -> (&'static str, &'static str) {
    match draft {
        SharedEdit::Limit(limit) => (approval(limit.change()), offline_detail(limit.change())),
        SharedEdit::DayStart(_) => (day_start::VERIFY, WHEN_THEY_RECONNECT),
    }
}

fn approval(change: Change) -> &'static str {
    match change {
        Change::Set(_) => "Verify it\u{2019}s you to save the shared limit.",
        Change::Remove => "Verify it\u{2019}s you to remove the shared limit.",
    }
}

fn offline_detail(change: Change) -> &'static str {
    match change {
        Change::Set(_) => WHEN_THEY_RECONNECT,
        Change::Remove => "Computers that are offline can apply this change when they reconnect.",
    }
}

fn lost(span: Span, change: Change) -> String {
    let field = period(span).to_lowercase();
    let detail = match change {
        Change::Set(_) => format!("The shared {field} may already be {}.", new_value(change)),
        Change::Remove => format!("The shared {field} may already have been removed."),
    };
    format!("{detail} Try again sends the same change. It won’t replace a newer budget.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_budget_first_set_removal_and_override_use_distinct_words() {
        assert_eq!(current(None), "Not set");
        assert_eq!(current(Some(0)), "$0.00");
        assert_eq!(new_value(Change::Set(2_000)), "$20.00");
        assert_eq!(new_value(Change::Remove), "Remove shared limit");
        assert_eq!(
            approval(Change::Set(2_000)),
            "Verify it\u{2019}s you to save the shared limit."
        );
        assert_eq!(
            approval(Change::Remove),
            "Verify it\u{2019}s you to remove the shared limit."
        );
        assert_eq!(
            offline_detail(Change::Remove),
            "Computers that are offline can apply this change when they reconnect."
        );
        assert_eq!(
            override_words(Span::Day, Some(1_500)).as_deref(),
            Some("This computer keeps its own daily limit of $15.00.")
        );
        assert_eq!(override_words(Span::Month, None), None);
        assert_eq!(
            lost(Span::Month, Change::Remove),
            "The shared monthly limit may already have been removed. Try again sends the same change. It won’t replace a newer budget."
        );
        assert_eq!(
            lost(Span::Day, Change::Set(2_000)),
            "The shared daily limit may already be $20.00. Try again sends the same change. It won’t replace a newer budget."
        );
    }
}
