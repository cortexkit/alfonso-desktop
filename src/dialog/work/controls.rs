//! The actions belong to one execution. A later attempt has its own
//! session and execution id, even when the title has not changed.

use super::{App, Dialog, Foot, Frame, Ground, Head, InWindow, Opened, WindowId, col, row, text};
use crate::source::{
    screen_reader::{self, Target},
    worker_control::{self, Attempt},
};
use crate::ui::{
    action::{self, Size, Weight},
    scale::{BODY, S8, S16, TITLE},
};
use alfonso_core::gate::{Operation, Press};
use alfonso_core::wire::worker_control::{Action, CancelLoses, State, Status};
use rune::{El, Tx};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Review {
    at: Attempt,
    opening: u64,
    revision: u64,
    title: String,
    losses: Option<CancelLoses>,
}

#[derive(Clone)]
pub(super) struct Preview {
    status: Option<Status>,
    words: Option<&'static str>,
    target: Option<Review>,
    pub review: bool,
}

pub(super) fn view(s: &App, opened: &Opened) -> Option<Preview> {
    if let Some(sample) = &opened.controls {
        return Some(sample.clone());
    }
    let at = opened.attempt(s)?;
    let row = s.data.worker_controls.row(&at)?;
    let target = at.writable.then(|| Review {
        at,
        opening: opened.opening,
        revision: row.revision,
        title: opened.work.title.clone(),
        losses: row.status.as_ref().and_then(|status| status.cancel_loses),
    });
    let review = opened.cancelling.is_some()
        && opened.cancelling == target
        && row
            .status
            .as_ref()
            .is_some_and(|status| status.permits(Action::Cancel));
    Some(Preview {
        status: row.status.clone(),
        target,
        words: row.words,
        review,
    })
}

pub(super) fn expire(s: &mut App, tx: &mut Tx) -> bool {
    let Some(opened) = super::opened(s, tx.window_key()) else {
        return false;
    };
    opened.cancelling.is_some()
        && !view(s, opened).is_some_and(|v| v.review)
        && super::back_from_cancel(s, tx)
}

impl Review {
    fn offered(&self, s: &App, window: WindowId, action: Action, confirm: bool) -> bool {
        super::opened(s, window)
            .and_then(|opened| view(s, opened))
            .is_some_and(|v| {
                v.review == confirm
                    && v.target.as_ref() == Some(self)
                    && v.status.is_some_and(|status| status.permits(action))
            })
    }

    fn act(&self, s: &mut App, tx: &mut Tx, action: Action, confirm: bool, key: &str) {
        let window = s.windows.id_of(tx.window_key());
        if !self.offered(s, window, action, confirm) {
            return;
        }
        let press = s.press_kind(key, tx);
        if action == Action::Cancel && !confirm {
            if press != Press::Refused
                && let Some(Dialog::Work(opened)) = &mut *s.windows.get_mut(window).dialog
            {
                opened.cancelling = Some(self.clone());
                crate::ui::focus(tx, "worker-back");
                tx.instant();
            }
            return;
        }
        let operation = Operation {
            kind: alfonso_core::wire::Op::CoreWorkerControl.name(),
            target: format!("{:?}", self),
            choice: action.as_str().into(),
        };
        let (current, arrived, change) = (self.clone(), self.clone(), self.clone());
        let verb = match action {
            Action::Pause => "Pause",
            Action::Resume => "Resume",
            Action::Cancel => "Cancel",
        };
        screen_reader::perform(
            s,
            tx,
            "worker-control",
            format!("{verb} the worker: {}", self.title),
            press,
            Target::new(
                move |s, w| {
                    current
                        .offered(s, w, action, confirm)
                        .then(|| operation.clone())
                },
                move |data, _| {
                    arrived.at.valid(data)
                        && data
                            .worker_controls
                            .row(&arrived.at)
                            .is_some_and(|r| r.revision == arrived.revision)
                },
            ),
            move |s, tx| {
                if change.offered(s, window, action, confirm)
                    && worker_control::change(s, change.at, change.revision, action)
                {
                    super::back_from_cancel(s, tx);
                    tx.instant();
                }
            },
        );
    }
}

impl Preview {
    pub(super) fn sample(status: Status, review: bool) -> Self {
        Self {
            status: Some(status),
            review,
            words: None,
            target: None,
        }
    }

    fn button(&self, button: El, action: Action, confirm: bool) -> El {
        let key = if confirm {
            "worker-confirm".to_owned()
        } else {
            format!("worker-{}", action.as_str())
        };
        let button = button.key(key.clone());
        let Some(target) = self.target.clone() else {
            return button;
        };
        let rect = rune::Live::new([0.; 4]);
        // A held click belongs to one opening and one set of choices. The
        // stable child key keeps keyboard focus across identical redraws.
        let parent = format!("{key}-{}-{}", target.opening, target.revision);
        row().key(parent).child(
            button
                .focusable(true)
                .tab_index(super::BODY_TAB)
                .press_on_return()
                .drawn_rect_into(&rect)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    let [_, _, w, h] = rect.get();
                    if w > 0. && h > 0. {
                        target.act(s, tx, action, confirm, &key);
                    }
                }),
        )
    }

    pub(super) fn commands(&self, s: &InWindow, head: &mut Head) {
        if let Some(words) = self.words {
            head.subtitle = Some(words.into());
            return;
        }
        let Some(status) = &self.status else { return };
        let p = &s.palette;
        head.subtitle = Some(
            match status.state {
                State::Running => "Running",
                State::Paused => "Paused",
                State::Resuming => "Resuming…",
                State::Cancelled => "Cancelled",
                State::Finished => "Finished",
            }
            .into(),
        );
        if self.target.is_none() && super::opened(s, s.id()).is_none_or(|o| o.controls.is_none()) {
            return;
        }
        let buttons = [
            (Action::Pause, "Pause", Weight::Plain),
            (Action::Resume, "Resume", Weight::Plain),
            (Action::Cancel, "Cancel…", Weight::PlainDanger),
        ];
        head.commands.extend(
            buttons
                .into_iter()
                .filter(|(action, _, _)| status.permits(*action))
                .map(|(action, label, weight)| {
                    self.button(
                        action::draw(p, label, weight, Size::Form, None, 144.).0,
                        action,
                        false,
                    )
                }),
        );
    }

    pub(super) fn question(&self, s: &InWindow, title: &str, width: f32) -> Frame {
        let p = &s.palette;
        let summary = match self.status.as_ref().and_then(|status| status.cancel_loses) {
            Some(CancelLoses {
                commits: 0,
                uncommitted: false,
            }) => None,
            Some(CancelLoses {
                commits: 0,
                uncommitted: true,
            }) => Some("This worker has uncommitted changes.".to_owned()),
            Some(CancelLoses {
                commits,
                uncommitted,
            }) => {
                let noun = if commits == 1 { "commit" } else { "commits" };
                let more = if uncommitted {
                    " and uncommitted changes"
                } else {
                    ""
                };
                Some(format!(
                    "This worker has {commits} {noun} on its own branch{more}."
                ))
            }
            None => Some("Alfonso couldn’t check what the worker has changed.".to_owned()),
        };
        let body = col().w_full().min_w(0.).px(S16).py(S16).gap(S8)
            .child(text(title.to_owned()).font(TITLE).color(p.ink).w_full().min_w(0.).wrap_anywhere())
            .children(summary.map(|line| text(line).font(BODY).color(p.ink).w_full().min_w(0.).wrap_anywhere()))
            .child(text("The worker will stop. Its changes will be kept separately, except for files Git ignores.").font(BODY).color(p.ink).w_full().min_w(0.).wrap_anywhere())
            .child(row().w_full().pt(S8).gap(S8)
                .child(rune::el().grow(1.))
                .child(action::draw(p, "Go back", Weight::Plain, Size::Form, None, 160.).0.key("worker-back").focusable(true).tab_index(super::BODY_TAB).press_on_return().on_press(|s: &mut App, tx: &mut Tx| {super::back_from_cancel(s, tx);}))
                .child(self.button(action::draw(p, "Cancel worker", Weight::Danger, Size::Form, None, 160.).0, Action::Cancel, true)));
        Frame {
            width: width.min(448.),
            label: "Cancel this worker?".into(),
            ground: Ground::Flat(p.sheet),
            scroll: true,
            focus_surface: false,
            head: Head::new(s, "Cancel this worker?"),
            body,
            foot: Foot::new([]),
        }
    }
}
