//! An Alfonso's Shells pane: the commands it runs and those its delegated
//! workers run, under two tabs, the ones still going first, then those
//! that ended in the last hour, as AFT's shell watch lists them
//! ([`crate::source::shells`]). Pressing a row, or Return on it, opens the
//! call that ran the command, which shows the command's output live. The
//! rules and words are in [`alfonso_core::panes::shells`].

use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use alfonso_core::model::{Agent, Work};
use alfonso_core::panes::shells::{self as rules, Body, Line, State as Glyph, Tab, Under};
use alfonso_core::wire::shells::Row;
use alfonso_core::wire::stop::StopControl;
use rune::{
    Align, Color, Cursor, El, GrowthSpec, Key, KeyEvent, Mods, ScrollFade, ScrollSpec, TextStyle,
    Tx, col, el, row, text,
};

use super::Drawn;
use crate::chat::subject::Subject;
use crate::dialog::call::ShellCall;
use crate::holder::pane_key;
use crate::icons;
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::scale::{RADIUS_CARD, S6, S10};
use crate::ui::{REGULAR, icon, kit};
use crate::views::Component;

pub(crate) mod scenes;
pub(crate) mod stop;
#[cfg(test)]
mod tests;

const GUTTER: f32 = 14.;
const ROW_X: f32 = 8.;
const END: f32 = 14.;
const FADE: f32 = 18.;
/// The room a row takes, its gap under it included, before it is laid out.
const ROW_H: f32 = 52.;
const ROW_GAP: f32 = 2.;
/// The command and its place sit under the description, past the glyph.
const UNDER_GLYPH: f32 = 23.;
const TIME_W: f32 = 30.;
/// The widest the title of a worker's delegated work runs beside the
/// description.
const WORKER_W: f32 = 180.;
const TITLE: TextStyle = TextStyle::new(12.5, REGULAR).lh(18.);
const SMALL: TextStyle = TextStyle::new(11., REGULAR).lh(16.);
/// Stop on a row: smaller than the chat's, to sit within a row of two
/// lines.
const STOP_SIZE: f32 = 24.;

/// Each pane keeps its own tab and cursor, even beside another Shells
/// pane. Each window keeps its own, in its `PaneViews`, with the row its
/// pointer is over and a screen reader's readied Stop.
#[derive(Default)]
pub struct State {
    panes: HashMap<u64, Selection>,
    /// The row the pointer is over, by pane and command: a running one
    /// shows its Stop.
    pointed: Option<(u64, String)>,
    /// The Stop a screen reader activated once, in this window.
    ready: rules::StopReady,
    /// A picture's hold on a command's Stop, by command and how far it has
    /// come: a picture's window takes no press, so it can't hold one.
    preview_hold: Option<(String, f32)>,
}

#[derive(Clone, Copy, Default)]
struct Selection {
    tab: Tab,
    cursor: Option<usize>,
}

impl State {
    fn selection(&self, pane: u64) -> Selection {
        self.panes.get(&pane).copied().unwrap_or_default()
    }

    /// Switching tabs drops the cursor, so the next arrow starts at an end
    /// of the other list rather than at a row of this one.
    pub(crate) fn show(&mut self, pane: u64, tab: Tab) {
        self.panes.insert(pane, Selection { tab, cursor: None });
    }

    /// Puts pane `pane`'s cursor on row `at` of `tab`, for a picture.
    pub(crate) fn pick(&mut self, pane: u64, tab: Tab, at: usize) {
        self.panes.insert(
            pane,
            Selection {
                tab,
                cursor: Some(at),
            },
        );
    }

    /// Draws `task`'s Stop held to `progress`, for a picture.
    pub(crate) fn preview(&mut self, task: &str, progress: f32) {
        self.preview_hold = Some((task.to_owned(), progress));
    }

    pub(crate) fn ready(&self) -> &rules::StopReady {
        &self.ready
    }

    pub(crate) fn ready_mut(&mut self) -> &mut rules::StopReady {
        &mut self.ready
    }

    /// How far a picture shows `task`'s Stop held.
    pub(crate) fn preview_hold(&self, task: &str) -> Option<f32> {
        self.preview_hold
            .as_ref()
            .and_then(|(held, progress)| (held == task).then_some(*progress))
    }

    fn points_at(&self, pane: u64, task: &str) -> bool {
        self.pointed
            .as_ref()
            .is_some_and(|(at, pointed)| *at == pane && pointed == task)
    }
}

fn viewport_key(pane: u64) -> String {
    format!("shells-scroll-{pane}")
}

fn row_key(pane: u64, task: &str) -> String {
    format!("shell-{pane}-{task}")
}

/// What one row shows: its words, how pressing it opens its call, when the
/// call's chat can be named, and its Stop while the command runs.
struct Shown {
    task: String,
    line: Line,
    open: Option<Rc<ShellCall>>,
    stop: Option<RowStop>,
}

/// A running row's Stop: whom it stops, how it looks, and whether it shows
/// now. It shows on the row the pointer is over or the keyboard reached,
/// while a hold on it runs, and while a stop of it is on its way.
struct RowStop {
    target: stop::Target,
    look: stop::Look,
    shown: bool,
}

/// Whether any shell of the Fonso's was read.
pub(super) fn lists_any(s: &InWindow, agent: &Agent) -> bool {
    let (listed, _) = s.data.shells.for_pane(&agent.id);
    listed.is_some_and(|listed| !listed.rows().is_empty())
}

/// The pane's content for `agent`, in pane `pane`.
pub fn pane(s: &InWindow, pane: u64, agent: &Agent) -> Option<Drawn> {
    let (listed, unreachable) = s.data.shells.for_pane(&agent.id);
    let selection = s.window().panes.shells.selection(pane);
    let rows = match rules::body(
        listed,
        unreachable,
        s.data.elsewhere(&agent.id),
        selection.tab,
    ) {
        Body::Line(words) => return Some(super::notice(s, pane, Component::Shells, words)),
        Body::Empty(empty) => Err(empty),
        Body::Rows(rows) => Ok(rows),
    };
    let p = &s.palette;
    let key = viewport_key(pane);
    let count = rows.as_ref().ok().and_then(|rows| rules::head(rows));
    let content = match rows {
        Err(empty) => {
            // The empty look stands in the scrolling viewport, inside the
            // list's gutters and its padding at the end.
            let room = super::empty_room(pane, &key, [2. * GUTTER, END]);
            col().w_full().px(GUTTER).pb(END).child(super::empty(
                p,
                &icons::TERMINAL,
                &empty,
                room,
                |short| note(short, p),
            ))
        }
        Ok(rows) => list(s, pane, agent, &rows, selection),
    };
    let viewport = col()
        .key(key)
        .role("list")
        .label(rules::TITLE)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .scroll_fade(ScrollFade::strength(FADE).linear().full_at(0.5))
        .child(content);
    Some(Drawn {
        recessed: false,
        column: None,
        body: viewport,
        count,
        bare: false,
        trailing: Some(switch(s, pane, selection.tab)),
    })
}

/// The tab's rows. Only those near sight are built: a busy Alfonso and its
/// workers can run many commands in an hour.
fn list(s: &InWindow, pane: u64, agent: &Agent, rows: &[&Row], selection: Selection) -> El {
    let now = s.fleet_model().now;
    let work = s.agent_model(&agent.id).work();
    let home = s.data.chat_of(&agent.id);
    let stops = s.data.shells.stops();
    // The row the arrows reached shows its ring only while the pane holds
    // the keyboard.
    let ring = super::ringed(s, pane, selection.cursor);
    let state = &s.window().panes.shells;
    let shown: Rc<Vec<Shown>> = Rc::new(
        rows.iter()
            .enumerate()
            .map(|(at, row)| {
                let line = rules::line(row, now, work, stops.of(&row.task_id));
                let stop = line.stop.map(|control| {
                    let look = stop::Look::of(s, &row.task_id, control);
                    RowStop {
                        shown: control == StopControl::Stopping
                            || look.progress.is_some()
                            || look.ready
                            || ring == Some(at)
                            || state.points_at(pane, &row.task_id),
                        look,
                        target: stop::Target {
                            agent: agent.id.clone(),
                            task: row.task_id.clone(),
                            in_dialog: false,
                        },
                    }
                });
                Shown {
                    task: row.task_id.clone(),
                    line,
                    open: opening(agent, row, home.as_ref(), work.unwrap_or_default()).map(Rc::new),
                    stop,
                }
            })
            .collect(),
    );
    let palette = *s.palette;
    let keys = shown.clone();
    col()
        .w_full()
        .min_w(0.)
        .px(GUTTER - ROW_X)
        .pb(END)
        .growth(GrowthSpec::default())
        .virtual_rows(
            shown.len(),
            ROW_H,
            move |_: &App, at| {
                keys.get(at).map_or(Cow::Borrowed(""), |item| {
                    Cow::Owned(row_key(pane, &item.task))
                })
            },
            move |_: &App, at| match shown.get(at) {
                Some(item) => shell_row(pane, item, ring == Some(at), &palette),
                // The list changed between its count and this row's build.
                None => el(),
            },
        )
}

/// What opens the call that ran `row`'s command, for `agent`'s pane, when
/// the call's chat can be named: the Alfonso's own chat (`home`) for its
/// own command, or the session its worker ran in, as `work` lists it.
fn opening(
    agent: &Agent,
    row: &Row,
    home: Option<&(String, String)>,
    work: &[Work],
) -> Option<ShellCall> {
    let chat = rules::chat(row, home, work)?;
    let key = row.call_id.clone()?;
    let subject = match rules::worker_item(row, work) {
        Some(item) => Subject::work(&agent.id, &item.id, &chat, &item.kind),
        None => Subject::Alfonso(agent.id.clone()),
    };
    Some(ShellCall {
        chat,
        key,
        started_ms: row.started_at_ms,
        subject,
        agent: agent.id.clone(),
        author: agent.name.clone(),
    })
}

fn words(words: impl Into<String>, style: TextStyle, colour: Color) -> El {
    text(words.into()).font(style).color(colour)
}

fn note(said: &str, p: &Palette) -> El {
    el().px(ROW_X).py(S10).child(
        words(said, TextStyle::new(12.5, REGULAR).lh(18.), p.ink_3)
            .wrap()
            .w_full(),
    )
}

fn glyph(state: Glyph, p: &Palette) -> El {
    let (glyph, tint) = match state {
        Glyph::Running => (&icons::LOADER_CIRCLE, p.ink_2),
        Glyph::Done => (&icons::CIRCLE_CHECK, p.ink_3),
        Glyph::Failed => (&icons::CIRCLE_X, p.danger),
        Glyph::Ended => (&icons::CIRCLE_MINUS, p.ink_3),
    };
    // The row's spoken label says the state in words.
    icon(glyph, 13., tint).a11y_hidden()
}

fn shell_row(pane: u64, item: &Shown, reached: bool, p: &Palette) -> El {
    let line = &item.line;
    let head = row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S10)
        .child(glyph(line.state, p))
        .child(
            words(&line.description, TITLE, p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(line.worker.as_ref().map(|worker| {
            // Capped, so a long title of the work leaves the command's own
            // description room beside it.
            words(worker, SMALL, p.ink_3)
                .max_w(WORKER_W)
                .min_w(0.)
                .shrink()
                .truncate()
        }))
        .child(
            words(&line.time, SMALL, p.ink_3)
                .min_w(TIME_W)
                .align(Align::End)
                .nowrap(),
        );
    let under = row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .pl(UNDER_GLYPH)
        .child(
            words(&line.command, SMALL.mono(), p.ink_3)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(
            words(
                &line.place,
                SMALL,
                if line.failed { p.danger } else { p.ink_3 },
            )
            .nowrap(),
        );
    // A line under the row about the person's stop: why it didn't go
    // through, in the ink of a failed write, or that its end wasn't
    // confirmed, in red.
    let note = line.under.as_ref().map(|under| {
        let ink = match under {
            Under::Unconfirmed => p.danger,
            Under::Failed(reason) => p.write_failure(reason),
        };
        words(under.words(), SMALL, ink)
            .w_full()
            .min_w(0.)
            .pl(UNDER_GLYPH)
            .wrap()
    });
    let lines = col()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(1.)
        .child(head)
        .child(under)
        .children(note);
    let card = row()
        .key(format!("shell-card-{pane}-{}", item.task))
        .w_full()
        .min_w(0.)
        .px(ROW_X)
        .py(S6)
        .gap(S10)
        .center_y()
        .radius(RADIUS_CARD)
        .border(
            1.,
            if reached {
                p.picked_rule
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
        .label(&line.label)
        .child(lines)
        .children(item.stop.as_ref().filter(|stop| stop.shown).map(|stop| {
            stop::control(
                p,
                &stop_key(pane, &item.task),
                STOP_SIZE,
                &stop.target,
                &stop.look,
                pane,
                stop::Keys::None,
            )
        }));
    let card = match &item.stop {
        Some(stop) => {
            let task = item.task.clone();
            // A running row is pressed for its Stop even when its call
            // can't be opened, so it takes the pane's hover fill too.
            let card = card
                .hover_fill(p.sheet_2)
                .hover_tracks_bounds()
                .on_hover_change(move |s: &mut App, inside, tx| point(s, pane, &task, inside, tx));
            if stop.look.control.accepts_press() {
                // A screen reader finds Stop on the row itself, though the
                // control shows only where the pointer or the keyboard is.
                let target = stop.target.clone();
                card.a11y_action(
                    "stop",
                    if stop.look.ready {
                        rules::STOP_READY
                    } else {
                        stop.look.control.label()
                    },
                    move |s: &mut App, tx| stop::activate(s, pane, &target, tx),
                )
            } else {
                card
            }
        }
        None => card,
    };
    let card = match &item.open {
        Some(call) => {
            let call = call.clone();
            card.role("button")
                .cursor(Cursor::Pointer)
                .hover_fill(p.sheet_2)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    // The dialog gives the keyboard back to the pane on close.
                    crate::ui::focus(tx, pane_key(pane));
                    open(s, &call, tx);
                })
        }
        // A row whose call can't be found is read, not pressed.
        None => card.role("label"),
    };
    // The list keys this wrapper by the row ([`row_key`]).
    el().w_full().min_w(0.).pb(ROW_GAP).child(card)
}

/// The key of the Stop on `task`'s row in pane `pane`.
fn stop_key(pane: u64, task: &str) -> String {
    format!("shell-stop-{pane}-{task}")
}

/// The pointer went onto or off `task`'s row in pane `pane`: the row it is
/// over shows its Stop. Written only when it changes, since the write
/// builds the pane again.
fn point(s: &mut App, pane: u64, task: &str, inside: bool, tx: &mut Tx) {
    let which = tx.window_key();
    let points = s.windows.get(which).panes.shells.points_at(pane, task);
    if inside && !points {
        s.windows.get_mut(which).panes.shells.pointed = Some((pane, task.to_owned()));
    } else if !inside && points {
        s.windows.get_mut(which).panes.shells.pointed = None;
    }
}

fn open(s: &mut App, call: &ShellCall, tx: &mut Tx) {
    crate::dialog::call::open_shell(s, call.clone(), tx);
}

/// The switch between the Alfonso's own commands and its workers', at the
/// far end of the pane header.
fn switch(s: &App, pane: u64, tab: Tab) -> El {
    let choices = Tab::ALL.map(|tab| kit::Choice::text(tab.words()));
    kit::choice(
        s,
        format!("shells-switch-{pane}"),
        rules::SWITCH_LABEL,
        &choices,
        tab.index(),
        move |s, index, tx| {
            let picked = Tab::at(index);
            let shells = &s.windows.get(tx.window_key()).panes.shells;
            if shells.selection(pane).tab != picked {
                s.windows
                    .get_mut(tx.window_key())
                    .panes
                    .shells
                    .show(pane, picked);
            }
            if tx.press_point().is_some() {
                crate::ui::focus(tx, pane_key(pane));
            }
        },
    )
}

/// The rows the tab lists for `agent`, as the pane draws them, or none while
/// it draws a line or its empty look in their place.
fn listed<'a>(s: &'a App, agent: &str, tab: Tab) -> Vec<&'a Row> {
    let followed = crate::shown::Shown::peek(&s.data.shells).of(agent);
    match rules::body(
        followed.map(|followed| followed.listed()),
        followed.and_then(|followed| followed.unreachable()),
        s.data.elsewhere(agent),
        tab,
    ) {
        Body::Rows(rows) => rows,
        Body::Line(_) | Body::Empty(_) => Vec::new(),
    }
}

/// A key pressed while the pane holds the keyboard. Returns whether the
/// pane took it: the arrows move between rows, Return opens the call of
/// the row reached, and the switch's letter shows the other tab.
pub fn key(s: &mut App, pane: u64, agent: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let which = tx.window_key();
    let selection = s.windows.get(which).panes.shells.selection(pane);
    let by = match &ev.key {
        Key::Enter => {
            let Some(at) = selection.cursor else {
                return false;
            };
            let Some(agent) = s.agent(agent).cloned() else {
                return false;
            };
            let call = {
                let rows = listed(s, &agent.id, selection.tab);
                let work = s.model.work.get(&agent.id).map(Vec::as_slice);
                let home = s.data.chat_of(&agent.id);
                rows.get(at)
                    .and_then(|row| opening(&agent, row, home.as_ref(), work.unwrap_or_default()))
            };
            // A row whose call can't be found opens nothing.
            let Some(call) = call else {
                return true;
            };
            crate::dialog::call::open_shell(s, call, tx);
            return true;
        }
        Key::Down | Key::Right => 1,
        Key::Up | Key::Left => -1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::Text(letter) => match letter.as_str() {
            rules::SWITCH_KEY => {
                let shells = &mut s.windows.get_mut(which).panes.shells;
                shells.show(pane, selection.tab.other());
                return true;
            }
            // Held on the row the arrows reached, Stop's key stops its
            // command once the hold runs its course.
            rules::STOP_KEY => {
                let Some(at) = selection.cursor else {
                    return false;
                };
                let task = listed(s, agent, selection.tab)
                    .get(at)
                    .map(|row| row.task_id.clone());
                if let Some(task) = task
                    && !tx.key_repeat()
                {
                    let target = stop::Target {
                        agent: agent.to_owned(),
                        task,
                        in_dialog: false,
                    };
                    let press = s.key_press(tx);
                    s.begin_shell_stop(
                        pane,
                        target,
                        Some(rules::STOP_KEY.to_owned()),
                        pane_key(pane),
                        press,
                        tx,
                    );
                }
                return true;
            }
            "j" | "l" => 1,
            "k" | "h" => -1,
            _ => return false,
        },
        _ => return false,
    };
    let rows = listed(s, agent, selection.tab);
    let Some(next) = rules::step(selection.cursor, by, rows.len()) else {
        return true;
    };
    let task = rows[next].task_id.clone();
    if selection.cursor != Some(next) {
        let shells = &mut s.windows.get_mut(which).panes.shells;
        shells.panes.insert(
            pane,
            Selection {
                tab: selection.tab,
                cursor: Some(next),
            },
        );
    }
    tx.scroll_into_view_in(viewport_key(pane), row_key(pane, &task));
    true
}
