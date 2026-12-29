//! A started folder job, or an Add whose answer never came, as the form
//! shows it in place of its fields: the title, what the folder is made
//! from and where it goes, its progress, and what is left to press. The
//! words are core's (`folders::progress`); nothing here infers progress
//! from time passing.

use alfonso_core::gate::Press;
use alfonso_core::panes::projects::folders::{
    destination,
    jobs::{Cancel, JobView, Shown as Stage, View, cancellable},
    progress::{self, Received},
    root::Root,
    vault,
};
use alfonso_core::wire::projects::folder_jobs::JobState;
use rune::{Cursor, El, Key, Mods, Phase, PhysicalInput, col, el, row};

use super::super::computers::words;
use super::super::draw::{Tone, button};
use super::draw::{field, named_path, notice, path_box};
use super::*;
use crate::state::InWindow;
use crate::ui::scale::{
    CONTROL_REGULAR, HEADING, LABEL, RADIUS_CHIP, RADIUS_CONTROL, S2, S4, S8, S10, S12, S16, TEXT,
};

/// The job page the form open in `pane` shows instead of its fields, when
/// its workspace and computer have a job or an unanswered Add.
pub(in crate::panes::projects) fn page(s: &InWindow, pane: u64, form: &Form) -> Option<El> {
    let (principal, view) = super::shown_job(s, form)?;
    let (_, workspace) = super::workspace(form)?;
    let label = super::computer_label(s, form);
    let attempt = view.attempt;
    let source = attempt.source();
    let status = match view.shown {
        Stage::Job(job) => job.status,
        Stage::Sending | Stage::Unresolved { .. } => None,
    };
    let state = status.map(|status| &status.state);
    let title = match state {
        Some(JobState::Done(_)) => progress::DONE.to_owned(),
        Some(JobState::Cancelled) => progress::cancelled_title(source).to_owned(),
        _ => progress::title(source, attempt.name()),
    };
    let p = &s.palette;
    let head = col()
        .key("projects-head")
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(words(title, HEADING, p.ink).min_w(0.).wrap_anywhere())
        .child(
            words(progress::subtitle(workspace, &label), TEXT, p.ink_3)
                .min_w(0.)
                .wrap_anywhere(),
        );
    let made_from = source
        .repository()
        .map_or_else(|| attempt.name().to_owned(), str::to_owned);
    let to = match state {
        Some(JobState::Done(added)) => added.path.clone(),
        _ => match super::root(s, form) {
            Root::Present(root) => {
                let to = destination(root, attempt.name());
                format!("{}{}{}", to.root, to.separator, to.name)
            }
            Root::Missing | Root::Unknown => attempt.name().to_owned(),
        },
    };
    let mut body = col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .child(field(
            s,
            progress::source_label(source),
            path_box(s, &made_from, false),
        ))
        .child(field(
            s,
            "Folder",
            named_path(s, &to, Some(attempt.name()), false),
        ));
    let review = form.review;
    let (said, actions) = match view.shown {
        Stage::Sending => (None, Vec::new()),
        Stage::Unresolved { retrying } => {
            body = body.child(notice(s, &note(progress::NOT_HEARD)));
            let pause = super::source_pause(s, &principal, source);
            if let Some(pause) = pause {
                body = body.child(notice(s, &draft::rate_limited(Some(pause.delay))));
            }
            (
                None,
                vec![button(
                    s,
                    pane,
                    progress::TRY_AGAIN,
                    Action::FolderTryAgain(review),
                    Tone::Strong,
                    !retrying && pause.is_none(),
                )],
            )
        }
        Stage::Job(job) => {
            let (more, said, actions) = job_rows(s, pane, form, &view, &job, &label);
            body = body.children(more);
            (said, actions)
        }
    };
    let said = match said {
        Some(said) => words(said, TEXT, p.ink_3)
            .min_w(0.)
            .grow(1.)
            .shrink()
            .wrap_anywhere(),
        None => row().min_w(0.).grow(1.),
    };
    let foot = row()
        .key(format!("projects-review-{}-{}", form.number, review))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        // Space over the buttons, on top of the rows' own gap.
        .pt(S10)
        .child(said)
        .children(actions);
    Some(
        col()
            .key("projects-folder-job")
            .w_full()
            .min_w(0.)
            .gap(S16)
            .child(head)
            .child(body.child(foot)),
    )
}

fn note(title: &str) -> Note {
    Note {
        title: title.into(),
        body: None,
        warning: true,
    }
}

/// A started job's rows under its folder, the line in its foot and the
/// buttons there.
fn job_rows(
    s: &InWindow,
    pane: u64,
    form: &Form,
    view: &View<'_>,
    job: &JobView<'_>,
    label: &str,
) -> (Vec<El>, Option<String>, Vec<El>) {
    let p = &s.palette;
    let source = view.attempt.source();
    let review = form.review;
    let mut rows = Vec::new();
    if job.unreadable {
        rows.push(notice(s, &note("The folder’s progress couldn’t be read.")));
        return (
            rows,
            None,
            vec![
                button(
                    s,
                    pane,
                    progress::BACK_TO_FORM,
                    Action::BackToForm(review),
                    Tone::Plain,
                    true,
                ),
                button(
                    s,
                    pane,
                    vault::CHECK_AGAIN,
                    Action::JobCheckAgain(review),
                    Tone::Strong,
                    true,
                ),
            ],
        );
    }
    let Some(status) = job.status else {
        if job.progress_failed {
            rows.push(notice(s, &note(progress::PROGRESS_FAILED)));
        }
        return (rows, None, Vec::new());
    };
    match &status.state {
        JobState::Done(_) => {
            rows.extend(progress::contents(status.contents).map(|note| notice(s, &note)));
            let mut actions = Vec::new();
            if job.list_failed {
                rows.push(notice(s, &note(progress::LIST_NOT_UPDATED)));
                actions.push(button(
                    s,
                    pane,
                    alfonso_core::panes::projects::folders::vault::CHECK_AGAIN,
                    Action::JobCheckAgain(review),
                    Tone::Plain,
                    true,
                ));
            }
            actions.push(button(
                s,
                pane,
                progress::VIEW_PROJECT,
                Action::ViewProject(review),
                Tone::Strong,
                job.project.is_some(),
            ));
            (rows, Some(progress::created_on(label)), actions)
        }
        JobState::Cancelled => {
            rows.push(notice(s, &progress::cancelled(source, label)));
            let back = button(
                s,
                pane,
                progress::BACK_TO_FORM,
                Action::BackToForm(review),
                Tone::Plain,
                true,
            );
            (rows, None, vec![back])
        }
        // A job that failed shows the form again, with why.
        JobState::Failed(_) => (rows, None, Vec::new()),
        state => {
            let received = Received::of(status);
            // While objects arrive, the title and Receiving objects already say what is
            // happening; the phase is said only without a count that makes sense.
            if received.is_none() {
                let phase = progress::phase(state).unwrap_or_default();
                rows.push(words(phase, TEXT, p.ink_2).min_w(0.).wrap_anywhere());
            }
            rows.extend(
                progress::state_line(state)
                    .map(|line| words(line, TEXT, p.ink_3).min_w(0.).wrap_anywhere()),
            );
            if let Some(received) = received {
                rows.push(bar(s, received));
            }
            if job.progress_failed {
                rows.push(notice(s, &note(progress::PROGRESS_FAILED)));
            }
            let mut actions = Vec::new();
            match job.cancel {
                Cancel::Pending => rows.push(
                    words(progress::WAITING_FOR_CANCEL, TEXT, p.ink_3)
                        .min_w(0.)
                        .wrap_anywhere(),
                ),
                Cancel::Unconfirmed { .. } => {
                    rows.push(notice(s, &note(progress::CANCEL_UNCONFIRMED)));
                    actions.push(button(
                        s,
                        pane,
                        alfonso_core::panes::projects::folders::vault::CHECK_AGAIN,
                        Action::JobCheckAgain(review),
                        Tone::Plain,
                        true,
                    ));
                }
                Cancel::None => {}
            }
            if source.clones() && cancellable(state) {
                actions.push(cancel_clone(s, pane));
            }
            let said = source.clones().then(|| progress::COPY_FOOT.to_owned());
            (rows, said, actions)
        }
    }
}

/// Receiving objects, the count, and the bar it fills.
fn bar(s: &App, received: Received) -> El {
    let p = &s.palette;
    let ratio = received.ratio();
    col()
        .w_full()
        .min_w(0.)
        // More room over the bar than between rows, and a little under it before its
        // count.
        .pt(S10)
        .gap(S8)
        .child(
            row()
                .w_full()
                .h(S4)
                .radius(RADIUS_CHIP)
                .fill(p.neutral_wash)
                .clip_rounded(RADIUS_CHIP)
                .a11y_hidden()
                .children([
                    el().grow(ratio.max(0.001)).h_full().fill(p.ink),
                    el().grow((1. - ratio).max(0.001)).h_full(),
                ]),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .justify_between()
                .child(words(progress::RECEIVING, TEXT, p.ink_2))
                .child(words(received.words(), TEXT, p.ink_2)),
        )
}

/// Cancel clone, held to its end by pointer or key on the window's shared
/// hold: only a hold that runs its whole course sends the cancel, once.
fn cancel_clone(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let target = super::folder_cancel(s, s.id(), pane);
    let progress = target
        .as_ref()
        .and_then(|target| s.window().holds.progress(&target.hold_key()));
    let shown = col()
        .key(super::CANCEL_CLONE)
        .role("button")
        .label(progress::CANCEL_CLONE)
        .h(CONTROL_REGULAR)
        .px(S12)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .clip_rounded(RADIUS_CONTROL)
        .children(progress.map(|progress| {
            row()
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .a11y_hidden()
                .children([
                    el().grow(progress.max(0.001)).h_full().fill(p.sheet_2),
                    el().grow((1. - progress).max(0.001)).h_full(),
                ])
        }))
        .child(words(
            progress::CANCEL_CLONE,
            LABEL,
            if target.is_some() {
                p.ink
            } else {
                p.faint_words()
            },
        ));
    let Some(target) = target else {
        return shown.disabled(true);
    };
    let pressed = target.clone();
    let held = target;
    shown
        .focusable(true)
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut App, drag, tx| match drag.phase {
            Phase::Down => s.begin_folder_cancel(
                pane,
                pressed.clone(),
                None,
                Press::of_pointer(false, drag.clicks as usize),
                tx,
            ),
            Phase::Up => {
                s.release_folder_cancel(None, tx);
            }
            Phase::Move => {}
        })
        .on_key(move |s: &mut App, ev, tx| {
            let Some(input) = held_input(&ev.key) else {
                return false;
            };
            if ev.mods == Mods::default() && !tx.key_repeat() {
                let press = s.key_press(tx);
                s.begin_folder_cancel(pane, held.clone(), Some(input.to_owned()), press, tx);
            }
            true
        })
        .on_key_up(|s: &mut App, ev, tx| {
            held_input(&ev.key).is_some_and(|input| s.release_folder_cancel(Some(input), tx))
        })
        .on_physical_input(|s: &mut App, input, tx| {
            if matches!(input, PhysicalInput::FocusLost) {
                s.reset_focus_lost(tx);
            }
            false
        })
}

/// The keys that hold Cancel clone while it has the keyboard.
fn held_input(key: &Key) -> Option<&'static str> {
    match key {
        Key::Enter => Some("Enter"),
        Key::Text(text) if text == " " => Some("Space"),
        _ => None,
    }
}

/// The job page's controls, in the order Tab reaches them.
pub(super) fn controls(
    s: &App,
    form: &Form,
    view: &View<'_>,
    keys: &mut Vec<(String, Option<Action>)>,
) {
    let entry = |action: Action| (action.id(), Some(action));
    let review = form.review;
    match view.shown {
        Stage::Sending => {}
        Stage::Unresolved { retrying } => {
            if !retrying
                && !super::clone_blocked(s, view.attempt.principal(), view.attempt.source())
            {
                keys.push(entry(Action::FolderTryAgain(review)));
            }
        }
        Stage::Job(job) => {
            if job.unreadable {
                keys.push(entry(Action::BackToForm(review)));
                keys.push(entry(Action::JobCheckAgain(review)));
                return;
            }
            let state = job.status.map(|status| &status.state);
            match state {
                Some(JobState::Done(_)) => {
                    if job.list_failed {
                        keys.push(entry(Action::JobCheckAgain(review)));
                    }
                    if job.project.is_some() {
                        keys.push(entry(Action::ViewProject(review)));
                    }
                }
                Some(JobState::Cancelled) => keys.push(entry(Action::BackToForm(review))),
                Some(state) if !state.ended() => {
                    if matches!(job.cancel, Cancel::Unconfirmed { .. }) {
                        keys.push(entry(Action::JobCheckAgain(review)));
                    }
                    if view.attempt.source().clones()
                        && super::folder_cancel(s, form.window, form.pane).is_some()
                    {
                        keys.push((super::CANCEL_CLONE.into(), None));
                    }
                }
                _ => {}
            }
        }
    }
}
