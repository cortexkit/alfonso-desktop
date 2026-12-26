//! The Place row of an Alfonso's details: where it stands among the heads
//! that report to one another, drawn as a small tree from the person at the
//! top down to the Alfonsos that report to it, each joined to the line above
//! by an elbow. Open shows a head's page; "+ N" on a report opens that
//! report's details in place of these, a step Back returns from. Change… on
//! the line directly above the Alfonso puts it under another workspace head
//! of its workspace, or under the person: one press on a choice sends
//! Prefrontal's change once, and Prefrontal asks for the check of the
//! computer that holds the Alfonso before it makes it.

use alfonso_core::panes::details_dialog::command_words;
use alfonso_core::panes::details_dialog::elsewhere::Change;
use alfonso_core::panes::heads::{self as rules, PlaceLine};
use alfonso_core::panes::hire::{self as hire_rules, CHANGE as CHANGE_WORDS, Head, OPEN};
use alfonso_core::wire::outbox;
use rune::{El, Tx, col, el, row};

use super::Opened;
use super::draw::{button, line, wrap};
use crate::dialog::{Weight, words};
use crate::source::agent_dialogs::details::Call;
use crate::state::{App, InWindow};
use crate::ui::scale::{S2, S4, S6, S8, S10};
use crate::ui::{REGULAR, SEMIBOLD, avatar};

/// Change… on the line directly above the Alfonso, which opens the menu of
/// whom it may report to.
pub(crate) const CHANGE: &str = "details-place-change";

/// How far each level of the tree stands in from the one above it.
const STEP: f32 = 22.;

pub(crate) fn open_key(id: &str) -> String {
    format!("details-place-open-{id}")
}

pub(crate) fn more_key(id: &str) -> String {
    format!("details-place-more-{id}")
}

/// The lines of `agent`'s Place row; none when it has no head above it and
/// none report to it.
fn lines<'a>(s: &'a App, agent: &str) -> Vec<PlaceLine<'a>> {
    rules::place(agent, &crate::panes::projects::head_members(s))
}

/// The keys the arrows reach in the row, top to bottom: each Open, Change…
/// while it can act, and each "+ N".
pub(super) fn keys(s: &App, opened: &Opened) -> Vec<String> {
    let changes = can_change(s, opened);
    lines(s, opened.agent())
        .into_iter()
        .flat_map(|line| match line {
            PlaceLine::You { change } => (change && changes)
                .then(|| CHANGE.to_owned())
                .into_iter()
                .collect(),
            PlaceLine::Above {
                id, known, change, ..
            } => {
                let mut keys = Vec::new();
                if known && s.agent(id).is_some() {
                    keys.push(open_key(id));
                }
                if change && changes {
                    keys.push(CHANGE.to_owned());
                }
                keys
            }
            PlaceLine::Report { id, more, .. } if s.agent(id).is_some() => {
                let mut keys = Vec::new();
                if more > 0 && super::can_open(s, id) {
                    keys.push(more_key(id));
                }
                keys.push(open_key(id));
                keys
            }
            _ => Vec::new(),
        })
        .collect()
}

/// Open shows the head's page, as the rail would, and leaves the details.
fn show(s: &mut App, id: &str, tx: &mut rune::Tx) {
    if s.agent(id).is_none() {
        return;
    }
    let id = id.to_owned();
    super::window::leave(s, tx, move |s, tx| {
        s.close_dialog(tx.window_key());
        s.show_alfonso(&id, tx);
    });
}

/// The workspace head `agent` reports to now, by id, as its fleet row says;
/// none when it reports to the person.
fn current(s: &App, agent: &str) -> Option<String> {
    s.data
        .residences
        .rows
        .get(agent)
        .and_then(|row| row.reporting.reports_to.as_ref())
        .map(|link| link.agent_id.clone())
}

/// The workspace heads Change… offers after the person, by name.
fn choices(s: &App, agent: &str) -> Vec<Head> {
    let members = crate::panes::projects::head_members(s);
    let heads = crate::panes::projects::workspace_heads_of(s, agent);
    rules::supervisor_choices(agent, &heads, &members)
        .into_iter()
        .map(|head| Head {
            id: head.id.into(),
            name: head.name.into(),
        })
        .collect()
}

/// Whether Change… can act: no change is on its way, there is somewhere
/// else to put the Alfonso, and the computer that confirms a change can be
/// reached when that is another computer.
fn can_change(s: &App, opened: &Opened) -> bool {
    !opened.supervisor.sending()
        && super::elsewhere::can_press(s, opened, Change::ReportsTo)
        && (current(s, opened.agent()).is_some() || !choices(s, opened.agent()).is_empty())
}

/// Change…: a menu of "You" and the workspace heads it may report to, the
/// one it reports to now checked. Picking the one it has changes nothing.
pub(super) fn open_choices(s: &mut App, tx: &mut Tx) {
    let Some(opened) = super::opened(s, tx.window_key()) else {
        return;
    };
    if !can_change(s, opened) {
        return;
    }
    let agent = opened.agent().to_owned();
    let heads = choices(s, &agent);
    let now = current(s, &agent);
    let picked = now.as_ref().map(|id| Head {
        id: id.clone(),
        name: String::new(),
    });
    let (rows, checked) = hire_rules::reports_to_rows(&heads, picked.as_ref());
    let targets = std::iter::once(None).chain(heads.into_iter().map(|head| Some(head.id)));
    let items = rows
        .into_iter()
        .zip(targets)
        .map(|(row, to)| {
            let now = now.clone();
            crate::menu::Item::action(row, move |s: &mut App, tx: &mut Tx| {
                if to != now {
                    change(s, to.as_deref(), tx);
                }
            })
        })
        .collect();
    crate::menu::Opened::new(CHANGE.into(), hire_rules::REPORTS_TO, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// The press on a choice sends the change to it, once; Prefrontal asks for
/// the check of the computer that holds the Alfonso before it makes it,
/// and the row says so meanwhile.
fn change(s: &mut App, to: Option<&str>, tx: &mut Tx) {
    let Some(opened) = super::opened(s, tx.window_key()) else {
        return;
    };
    if !can_change(s, opened) {
        return;
    }
    let Some((operation, request)) = opened
        .supervisor
        .request(opened.agent(), to, outbox::new_id)
    else {
        return;
    };
    let operation = super::bound(s, opened.agent(), operation);
    if !s.allows(CHANGE, &operation, tx) {
        return;
    }
    let opened = super::opened_mut(s, tx.window_key()).expect("the details are open");
    opened.supervisor.start(request.clone());
    super::send(s, Call::Agent(request), tx);
    crate::ui::focus_when_shown(tx, CHANGE);
}

fn open_button(s: &App, id: &str, name: &str, tab: i32) -> El {
    let target = id.to_owned();
    button(s, CHANGE, OPEN, Weight::Plain, true, move |s, tx| {
        show(s, &target, tx)
    })
    .control
    .key(open_key(id))
    .label(format!("{OPEN} {name}"))
    .tab_index(tab)
}

/// "+ N" on a report with reports of its own, which opens that report's
/// details in place of these.
fn more_button(s: &App, id: &str, name: &str, more: usize, tab: i32) -> El {
    let target = id.to_owned();
    let enabled = super::can_open(s, id);
    let words = rules::more_words(more);
    button(s, CHANGE, &words, Weight::Plain, enabled, move |s, tx| {
        super::open(s, &target, tx)
    })
    .control
    .key(more_key(id))
    .label(format!("{words}, {}", command_words(name)))
    .tab_index(tab)
}

/// Change…, which opens the menu of whom the Alfonso may report to; off
/// while a change is on its way, or when there is nowhere else to put it.
fn change_button(s: &InWindow, opened: &Opened, tab: i32) -> El {
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(CHANGE));
    let control = button(
        s,
        CHANGE,
        CHANGE_WORDS,
        Weight::Plain,
        can_change(s, opened),
        open_choices,
    )
    .control
    .label(format!("{}, {CHANGE_WORDS}", hire_rules::REPORTS_TO))
    .tab_index(tab);
    crate::menu::trigger(control, menu_open)
}

/// One line of the tree at `depth`, with an elbow joining it to the line
/// above, then what it shows and its buttons at the right.
fn node(s: &App, depth: usize, face: El, actions: Vec<El>) -> El {
    let elbow = (depth > 0).then(|| {
        el().w(12.)
            .h(14.)
            .mb(12.)
            .ml((depth - 1) as f32 * STEP + 6.)
            .border_sides([0., 0., 1., 1.], s.palette.rule_2)
            .border_layout()
            .a11y_hidden()
    });
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S6)
        .min_h(36.)
        .children(elbow)
        .child(face.grow(1.).shrink().min_w(0.))
        .child(row().gap(S8).center_y().children(actions))
}

/// An Alfonso on a line: its creature when the app holds it, its name, and
/// what it leads under the name.
fn person(s: &App, id: Option<&str>, name: &str, under: Option<&str>, this: bool) -> El {
    let p = &s.palette;
    row()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .children(
            id.and_then(|id| s.agent(id))
                .map(|agent| avatar(s, agent, 22.).a11y_hidden()),
        )
        .child(
            col()
                .min_w(0.)
                .shrink()
                .child(
                    words(name, 13., if this { SEMIBOLD } else { REGULAR }, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(under.map(|under| line(under, 12., p.ink_3))),
        )
}

/// What the row says under its tree, and whether it is a refusal: to
/// confirm while a change waits for the check, or why the last one didn't
/// happen. For an Alfonso on another computer, the check is that
/// computer's, which the row says before a press on Change… too.
fn notice(s: &App, opened: &Opened, lines: &[PlaceLine<'_>]) -> Option<(String, bool)> {
    let there = super::elsewhere::place_words(s, opened);
    if opened.supervisor.sending()
        && let Some((_, confirming)) = &there
    {
        return Some((confirming.clone(), false));
    }
    if let Some((words, refused)) = opened.supervisor.notice() {
        return Some((words.to_owned(), refused));
    }
    let changes = lines.iter().any(|line| {
        matches!(
            line,
            PlaceLine::You { change: true } | PlaceLine::Above { change: true, .. }
        )
    });
    there.filter(|_| changes).map(|(before, _)| (before, false))
}

/// The Alfonso whose details are `opened` among the heads, with what the
/// row says under the tree; none when it has no head above it and none
/// report to it.
pub(super) fn tree(s: &InWindow, opened: &Opened, tab: i32) -> Option<El> {
    let agent = opened.agent();
    let lines = lines(s, agent);
    if lines.is_empty() {
        return None;
    }
    let p = &s.palette;
    Some(
        col()
            .key("details-place-tree")
            .min_w(0.)
            .gap(S2)
            .children(lines.iter().map(|line| {
                match line {
                    PlaceLine::You { change } => node(
                        s,
                        0,
                        words(rules::YOU, 12., REGULAR, p.ink_3).pl(S4),
                        change
                            .then(|| change_button(s, opened, tab))
                            .into_iter()
                            .collect(),
                    ),
                    PlaceLine::Above {
                        id,
                        name,
                        words,
                        depth,
                        change,
                        known,
                    } => {
                        let held = *known && s.agent(id).is_some();
                        let mut actions = Vec::new();
                        if held {
                            actions.push(open_button(s, id, name, tab));
                        }
                        if *change {
                            actions.push(change_button(s, opened, tab));
                        }
                        node(
                            s,
                            *depth,
                            person(s, held.then_some(*id), name, words.as_deref(), false),
                            actions,
                        )
                    }
                    PlaceLine::This { name, words, depth } => node(
                        s,
                        *depth,
                        person(s, Some(agent), name, Some(words.as_str()), true),
                        Vec::new(),
                    ),
                    PlaceLine::Report {
                        id,
                        name,
                        words,
                        depth,
                        more,
                    } => {
                        let held = s.agent(id).is_some();
                        let mut actions = Vec::new();
                        if held && *more > 0 {
                            actions.push(more_button(s, id, name, *more, tab));
                        }
                        if held {
                            actions.push(open_button(s, id, name, tab));
                        }
                        node(
                            s,
                            *depth,
                            person(s, Some(*id), name, words.as_deref(), false),
                            actions,
                        )
                    }
                }
            }))
            .children(notice(s, opened, &lines).map(|(notice, refused)| {
                let draw = |words: &str| {
                    crate::ui::refusal_text(
                        words,
                        !s.windows.get(s.id()).gate.looks_only(),
                        |words| wrap(words, 12., if refused { p.danger } else { p.ink_3 }),
                    )
                    .key("details-place-notice")
                    .pt(S4)
                };
                if refused && opened.supervisor.cannot_ask() {
                    let first = alfonso_core::wire::projects::presence_words(
                        alfonso_core::wire::projects::PRESENCE_UNAVAILABLE,
                    )
                    .unwrap_or("");
                    let line = crate::ui::setup_offer::cannot_ask(s, first, &notice);
                    crate::ui::setup_offer::element(
                        s,
                        "details-place-setup-operator-prompt",
                        &line,
                        draw,
                    )
                } else {
                    draw(&notice)
                }
            })),
    )
}
