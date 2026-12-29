//! The question, hold control and answer for stopping what an Alfonso started.

use alfonso_core::gate::Operation;
use alfonso_core::panes::stop_all::{self as rules, ResultLine, Stop, Turn};
use alfonso_core::wire::stop_all::{StopAllFailed, StoppedAll, Tone};
use alfonso_core::wire::transcript::Key as Session;
use rune::{
    Cursor, El, Key, KeyEvent, Mods, Phase, PhysicalInput, TextStyle, Tx, col, el, row, text,
};

use super::one_holder::By;
use super::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Hint, words};
use crate::source::agent_dialogs;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{RADIUS_CONTROL, S4, S12, S16};
use crate::ui::{REGULAR, SEMIBOLD};

pub(crate) const BUTTON: &str = "stop-all-hold";

/// How the stop button is held, so only that press's release lets it go.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Input {
    Pointer,
    Enter,
    Space,
}

impl Input {
    fn of_key(key: &Key) -> Option<Self> {
        let (name, input) = match key {
            Key::Enter => ("enter", Self::Enter),
            Key::Text(text) if text == " " => ("space", Self::Space),
            _ => return None,
        };
        rules::hold_key(name).then_some(input)
    }
}

/// One open question and the outcome of a stop made from it.
pub struct Opened {
    pub(crate) key: Session,
    at: crate::source::reach::ChatAt,
    /// Whose work this stops, by id.
    agent: String,
    name: String,
    pub(super) stop: Stop,
    // A picture can show the hold's progress without starting a hold.
    pub(super) preview: Option<f32>,
}

/// Opens the question for `agent`, or brings the window already asking it
/// to the person ([`App::open_dialog_by`]).
pub(crate) fn open(s: &mut App, by: By<'_>, agent: &str) {
    if s.data.out_of_hand(agent) {
        return;
    }
    let Some(key) = s.data.chat_of(agent) else {
        return;
    };
    let name = s
        .agent(agent)
        .map_or_else(|| agent.to_owned(), |a| a.name.clone());
    let at = s.data.chat_at(agent);
    s.open_dialog_by(
        Dialog::StopEverything(Box::new(Opened {
            key,
            at,
            agent: agent.to_owned(),
            name,
            stop: Stop::default(),
            preview: None,
        })),
        by,
    );
}

impl Opened {
    pub(super) fn agent(&self) -> &str {
        &self.agent
    }

    pub(super) fn left(&self, s: &App) -> bool {
        self.at != s.data.chat_at(&self.agent)
    }

    fn offered(&self, s: &App) -> bool {
        let now = s.data.chat_now(&self.key);
        rules::takes(
            &self.key.0,
            now.as_ref().and_then(|now| now.sender.as_ref()),
        )
    }
}

pub(crate) fn still_offered(s: &App, which: impl Which) -> bool {
    matches!(s.windows.get(which).dialog.as_ref(),
        Some(Dialog::StopEverything(opened)) if !opened.left(s) && opened.offered(s))
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::StopEverything(opened) => Some(opened),
        _ => None,
    }
}

/// The newest turn of the chat, as far as the app has read it.
fn turn(s: &App, key: &Session) -> Option<Turn> {
    let now = s.data.chat_now(key)?;
    let (run, goes_on) = now.newest_run()?;
    Some(Turn {
        run: run.to_owned(),
        goes_on,
    })
}

/// Fixes what a press of the button in the window `which` stops, and says what
/// it names to the gate and which hold it is. It names the running turn, if the
/// chat says it can be stopped, so that a stop that arrives late can't end a
/// newer reply.
pub(crate) fn aim(s: &mut App, which: impl Which) -> Option<(String, Operation)> {
    let Some(Dialog::StopEverything(opened)) = s.windows.get(which).dialog.as_ref() else {
        return None;
    };
    if opened.left(s) || !opened.offered(s) {
        return None;
    }
    let key = opened.key.clone();
    let (run, turn) = (s.data.chat_stoppable(&key), turn(s, &key));
    let opened = opened_mut(s, which)?;
    let operation = opened.stop.press(&key, run, turn)?;
    Some((Stop::hold_id(&key), opened.at.operation(operation)))
}

fn down(s: &mut App, input: Input, press: alfonso_core::gate::Press, tx: &mut Tx) {
    let window = s.windows.get(tx.window_key());
    // A second press beside a hold, such as Return while the pointer is down,
    // must not change what that hold was allowed to stop.
    let holding = window.holds.is_holding();
    if !holding && let Some((id, operation)) = aim(s, tx.window_key()) {
        s.begin_stop_everything(&id, operation, input, press, tx);
    }
}

fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(input) = Input::of_key(&event.key) else {
        return false;
    };
    if event.mods == Mods::default() && !tx.key_repeat() {
        let press = s.press_kind(BUTTON, tx);
        down(s, input, press, tx);
    }
    true
}

fn released_key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(input) = Input::of_key(&event.key)
        && s.release_stop_everything(tx.window_key(), input)
    {
        tx.instant();
        return true;
    }
    false
}

/// Sends what the press that began the hold was for, after the window timer has
/// consumed the gate's authorization.
pub(crate) fn send(s: &mut App, which: impl Which) {
    let (key, agent) = match s.windows.get(which).dialog.as_ref() {
        Some(Dialog::StopEverything(opened)) if !opened.left(s) && opened.offered(s) => {
            (opened.key.clone(), opened.agent.clone())
        }
        _ => return,
    };
    let now = turn(s, &key);
    if let Some(request) = opened_mut(s, which).and_then(|opened| opened.stop.start(now.as_ref())) {
        agent_dialogs::stop(s, &agent, &key, request.run, request.id);
    }
}

/// Whether `dialog` is the Stop everything dialog whose request `id` is.
pub(super) fn sent(dialog: &Dialog, id: &str) -> bool {
    matches!(dialog, Dialog::StopEverything(opened) if opened.stop.request_id() == Some(id))
}

/// The answer to the request the dialog in the window `which` sent.
pub(super) fn finished(
    s: &mut App,
    which: WindowId,
    id: &str,
    result: Result<StoppedAll, StopAllFailed>,
) -> bool {
    opened_mut(s, which).is_some_and(|opened| opened.stop.finish(id, result))
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let window = s.id();
    let p = &s.palette;
    let title = rules::title(&opened.name);
    let progress = s
        .windows
        .get(window)
        .holds
        .progress(&Stop::hold_id(&opened.key))
        .or(opened.preview);
    let turn = turn(s, &opened.key);
    let label = opened.stop.button(progress, turn.as_ref());
    let chat = s.data.chat_now(&opened.key);
    let sender = chat.as_ref().and_then(|now| now.sender.as_ref());
    let takes = rules::takes(&opened.key.0, sender);
    let ready = takes && opened.stop.ready();
    let button_width = 220.;
    // Outlined in the danger colour, never filled as the frame's primary
    // action is: stopping everything can't be taken back.
    let button = row()
        .key(BUTTON)
        .role("button")
        .label(label)
        .size(button_width, 28.)
        .px(S12)
        .radius(RADIUS_CONTROL)
        .clip_rounded(6.)
        .fill(if ready { p.sheet } else { p.sheet_2 })
        .border(1., if ready { p.danger.alpha(0.6) } else { p.rule })
        .border_layout()
        .center()
        .focusable(ready)
        .tab_index(BODY_TAB)
        .autofocus()
        .disabled(!ready)
        .cursor(if ready {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .children(progress.map(|held| {
            row()
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .a11y_hidden()
                .child(
                    el().grow(held.max(0.001))
                        .h_full()
                        .fill(p.danger.alpha(0.3)),
                )
                .child(el().grow((1. - held).max(0.001)).h_full())
        }))
        .child(super::frame_text(
            label,
            12.,
            16.,
            crate::ui::MEDIUM,
            if ready { p.danger } else { p.ink_3 },
        ));
    // Rune gives an assistive activation as the same one-shot press as a
    // tap of Return. That press has no matching release, so listening for
    // it here could stop everything after a single tap.
    let button = if ready {
        button
            .on_drag(move |s: &mut App, drag, tx| match drag.phase {
                Phase::Down => down(
                    s,
                    Input::Pointer,
                    alfonso_core::gate::Press::of_pointer(false, drag.clicks as usize),
                    tx,
                ),
                Phase::Up => {
                    s.release_stop_everything(tx.window_key(), Input::Pointer);
                    tx.instant();
                }
                Phase::Move => {}
            })
            .on_key(key)
            .on_key_up(released_key)
            .on_focus_change(move |s: &mut App, focused, tx| {
                if !focused {
                    s.release_stop_everything(tx.window_key(), Input::Enter);
                    s.release_stop_everything(tx.window_key(), Input::Space);
                }
            })
            .on_physical_input(move |s: &mut App, ev, tx| {
                // A hidden window may not report a blur, but Rune sends FocusLost
                // to the control that held the keyboard even in that case.
                if matches!(ev, PhysicalInput::FocusLost) {
                    s.cancel_stop_everything(tx.window_key());
                }
                false
            })
    } else {
        button
    };
    let answer = match opened.stop.result(turn.as_ref()) {
        Some(ResultLine::Answer { heading, lines }) => Some(
            col()
                .key("stop-all-answer")
                .gap(S4)
                .child(words(heading, 13., SEMIBOLD, p.ink))
                .children(lines.into_iter().map(|(tone, line)| {
                    line_words(
                        line,
                        match tone {
                            Tone::StillRunning => p.danger,
                            Tone::Paused | Tone::Done => p.ink_2,
                        },
                    )
                })),
        ),
        Some(ResultLine::Failure(reason)) => {
            let ink = p.write_failure(&reason);
            Some(words(reason, 12.5, REGULAR, ink).wrap_anywhere())
        }
        Some(ResultLine::Ended(words)) => Some(line_words(words, p.ink_2)),
        None => None,
    };
    let hints: [Hint; 1] = [(&["Return", "Space"], rules::KEY_HINT)];
    let mut foot = Foot::new(hints.into_iter().filter(|_| ready));
    if takes {
        foot.actions.push(FootAction::fixed(button, button_width));
    }
    Frame {
        width: rules::WIDTH,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: !ready,
        scroll: true,
        head: Head::new(s, title),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S12)
            .child(match takes {
                true => line_words(rules::EXPLANATION, p.ink_2),
                false => line_words(rules::cannot(&opened.name, &opened.key.0, sender), p.ink_2),
            })
            .children(answer),
        foot,
    }
}

fn line_words(line: impl Into<String>, ink: rune::Color) -> El {
    text(line.into())
        .font(TextStyle::new(12.5, REGULAR).lh(18.))
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}
