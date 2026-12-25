//! Opens a step in a reader with its session's steps beside it. A quick
//! session's step is shown from the copy its chat holds: opening it, or
//! picking another, asks nothing of anyone.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use alfonso_core::history::StepReading;
use alfonso_core::step_log::{self, Line};
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::{El, GrowthSpec, Key, KeyEvent, Mods, Tx, col, el, row};

use super::{Dialog, Foot, Frame, Ground, Head, Hint, head_icon_button, head_tile};
use crate::icons;
use crate::panes::step_log::{self as log, Log, draw};
use crate::shown::Shown;
use crate::source::quick_sessions::area::{self, visit::At};
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{S2, S4, S8, S12, S16};
use crate::ui::{BOLD, REGULAR};

const LIST: &str = "step-dialog-list";
const DETAIL: &str = "step-dialog-detail";
const LIST_W: f32 = 320.;
const ROW_H: f32 = 30.;
const HINTS: [Hint; 3] = [
    (&["↑", "↓"], "Pick step"),
    (&["c"], "Copy id"),
    (&["o"], "Show outputs whole"),
];

pub struct Opened {
    pub(crate) pane: u64,
    pub(crate) log: Log,
    /// The visit whose Step log opened it, for a quick session's step.
    at: Option<At>,
    origin: String,
    id: String,
    name: String,
    reveal: bool,
    full: HashSet<String>,
    outputs: HashMap<String, HashSet<usize>>,
    /// Whether the step was opened over a run's transcript from Analytics'
    /// Runs, whose steps each name their sender ([`step_log::run_line`]).
    run: bool,
}

impl Opened {
    fn new(pane: u64, log: Log, at: Option<At>, id: String, name: String) -> Self {
        Self {
            pane,
            log,
            at,
            origin: id.clone(),
            id,
            name,
            reveal: true,
            full: HashSet::new(),
            outputs: HashMap::new(),
            run: false,
        }
    }

    pub(super) fn origin(&self) -> String {
        log::head_key(self.pane, &self.origin)
    }

    /// The quick session's visit that opened it, if one did.
    pub(super) fn at(&self) -> Option<At> {
        self.at
    }

    /// How history shows the dialog again: the step it opened on, and the
    /// step picked now. A quick session's step is in no page's history.
    pub(super) fn reading(&self) -> Option<alfonso_core::history::Shown> {
        Some(alfonso_core::history::Shown::Step(StepReading {
            pane: self.pane,
            chat: self.log.chat()?.clone(),
            origin: self.origin.clone(),
            name: self.name.clone(),
            pick: self.id.clone(),
        }))
    }

    fn expanded(&self, part: usize) -> bool {
        self.full.contains(&self.id)
            || self
                .outputs
                .get(&self.id)
                .is_some_and(|p| p.contains(&part))
    }
}

/// The chats that the steps open in the window `which` keep whole and
/// counted: not a quick session's, which is held for its visit, and whose
/// harness and session may be another chat's too.
pub(crate) fn held_chats(s: &App, which: impl Which) -> impl Iterator<Item = &ChatKey> {
    held(s, which).filter_map(|view| view.log.chat())
}

/// Every step of a page's or a dialog's log open in the window `which`.
pub(crate) fn held(s: &App, which: impl Which) -> impl Iterator<Item = &Opened> {
    s.windows
        .get(which)
        .dialog
        .iter()
        .chain(s.windows.get(which).covered_dialogs.iter().map(|(d, _)| d))
        .filter_map(|dialog| match dialog {
            Dialog::Step(view) if view.at.is_none() => Some(view.as_ref()),
            _ => None,
        })
}

fn active(s: &App, which: impl Which) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Step(view)) => Some(view),
        _ => None,
    }
}

fn active_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::Step(view)) => Some(view),
        _ => None,
    }
}

pub(crate) fn stage(
    s: &mut App,
    which: impl Which,
    pane: u64,
    key: ChatKey,
    id: String,
    name: String,
) {
    let which = s.windows.id_of(which);
    let run = matches!(
        &*s.windows.get(which).dialog,
        Some(Dialog::RunTranscript(_))
    );
    let opened = Opened {
        run,
        ..Opened::new(pane, Log::Chat(key), None, id, name)
    };
    s.cover_with_reader(which, Dialog::Step(Box::new(opened)), None);
}

/// Opens step `id` of quick session `chat` from the log in `pane` of the
/// visit window `tx` shows.
pub(crate) fn open_quick(
    s: &mut App,
    pane: u64,
    chat: &QuickChatKey,
    id: &str,
    name: &str,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    let Some(at) = area::visit(s, which)
        .filter(|visit| visit.holds(pane) && visit.shown.chat == *chat)
        .map(area::visit::Visit::at)
    else {
        return;
    };
    let log = Log::Quick(chat.clone());
    if !holds_step(s, &log, id) {
        return;
    }
    let opened = Opened::new(pane, log, Some(at), id.to_owned(), name.to_owned());
    s.cover_with_reader(which, Dialog::Step(Box::new(opened)), None);
    crate::ui::focus(tx, super::SURFACE);
    tx.instant();
}

fn holds_step(s: &App, log: &Log, id: &str) -> bool {
    log.transcript(s).is_some_and(|chat| {
        step_log::steps_of(&chat.messages).any(|(_, step)| step.message_id == id)
    })
}

pub(crate) fn open(s: &mut App, pane: u64, key: ChatKey, id: String, name: String, tx: &mut Tx) {
    if !holds_step(s, &Log::from(&key), &id) {
        return;
    }
    s.read_step_exact(&key, &id);
    stage(s, tx.window_key(), pane, key, id, name);
    crate::ui::focus(tx, super::SURFACE);
    tx.instant();
}

/// Reads the whole message of each open step again when nothing of that read
/// is left: the connection to its computer was replaced while it was under
/// way, or wasn't there yet as the step opened. A read that failed is kept, so
/// it goes again only as the person opens the step.
pub(crate) fn read_cut_off(s: &mut App) {
    if s.sample()
        || !s
            .live
            .as_ref()
            .is_some_and(|live| live.here_conn().is_some())
    {
        return;
    }
    for window in s.windows.ids() {
        let Some((key, id)) = active(s, window)
            .and_then(|view| Some((view.log.chat()?, &view.id)))
            .filter(|(key, id)| s.data.exact_steps.of(key, id).is_none())
            .map(|(key, id)| (key.clone(), id.clone()))
        else {
            continue;
        };
        s.read_step_exact(&key, &id);
    }
}

/// Opens the dialog again as going back or forward reaches it, on the step
/// it was opened on, then picks the step the person had picked. Returns
/// whether it opened: a step the chat no longer holds opens nothing.
pub(crate) fn reopen(s: &mut App, reading: &StepReading, tx: &mut Tx) -> bool {
    let StepReading {
        pane,
        chat,
        origin,
        name,
        pick,
    } = reading.clone();
    open(s, pane, chat.clone(), origin.clone(), name, tx);
    if !active(s, tx.window_key()).is_some_and(|view| view.log == chat && view.origin == origin) {
        return false;
    }
    select(s, &pick, tx);
    true
}

pub(crate) fn show_output(s: &mut App, which: impl Which, part: usize) {
    if let Some(view) = active_mut(s, which) {
        view.outputs
            .entry(view.id.clone())
            .or_default()
            .insert(part);
    }
}

fn select(s: &mut App, id: &str, tx: &mut Tx) {
    let Some(view) = active(s, tx.window_key()) else {
        return;
    };
    if view.id == id {
        return;
    }
    let log = view.log.clone();
    if let Some(view) = active_mut(s, tx.window_key()) {
        view.id = id.into();
    }
    if let Some(key) = log.chat() {
        s.read_step_exact(key, id);
    }
    tx.scroll_into_view_in(LIST, list_row_key(id));
    tx.scroll_to_instant(DETAIL, 0., 0.);
    crate::ui::focus(tx, super::SURFACE);
    tx.instant();
}

fn move_pick(s: &mut App, by: isize, tx: &mut Tx) {
    let Some(view) = active(s, tx.window_key()) else {
        return;
    };
    let Some(chat) = view.log.transcript(s) else {
        return;
    };
    let ids: Vec<_> = step_log::steps_of(&chat.messages)
        .map(|(_, m)| m.message_id.as_str())
        .collect();
    let Some(at) = ids.iter().position(|&id| id == view.id) else {
        return;
    };
    let next = at.saturating_add_signed(by).min(ids.len() - 1);
    let id = ids[next].to_owned();
    let log = view.log.clone();
    select(s, &id, tx);
    // At the first loaded row, use the log's read so an in-flight request
    // isn't sent twice. The message id keeps the pick when the page arrives.
    // A quick session's older steps are read only for the log under this.
    if by < 0
        && next == 0
        && let Some(key) = log.chat()
    {
        s.read_older_steps(key);
    }
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match &ev.key {
        Key::Up => move_pick(s, -1, tx),
        Key::Down => move_pick(s, 1, tx),
        Key::Text(letter) if letter == "c" => {
            if let Some(view) = active(s, tx.window_key()) {
                crate::panes::document::copy_text(s, view.id.clone(), tx);
            }
        }
        Key::Text(letter) if letter == "o" => {
            if let Some(view) = active_mut(s, tx.window_key())
                && !view.full.remove(&view.id)
            {
                view.full.insert(view.id.clone());
            }
        }
        _ => return false,
    }
    true
}

pub(super) fn draw(s: &InWindow, view: &Opened, [wide, high]: [f32; 2]) -> Frame {
    let window = s.id();
    let p = &s.palette;
    let width = alfonso_core::panes::ask_dialog::width_in(None, 1240., wide);
    let height = alfonso_core::panes::work_side::dialog_height(high);
    let step = log::step(s, &view.log, &view.id, view.run, |part| view.expanded(part));
    let line = step.as_ref().map(|(line, _)| line);
    let title = line.map_or_else(|| "Step".to_owned(), |line| line.label.clone());
    let mut head = Head::new(s, title.clone());
    head.subtitle = line.map(|line| {
        format!(
            "{} · {}",
            view.name,
            line.dated(s.fleet_model().now, s.zone())
        )
    });
    let reasoning = line.is_some_and(|line| line.reasoning.is_some());
    head.tile = Some(head_tile(
        if reasoning {
            &icons::BRAIN
        } else {
            &icons::SQUARE_TERMINAL
        },
        p.sheet_2,
        p.ink_2,
    ));
    if let Some(figures) = line.and_then(|line| line.figures.as_ref()) {
        head.commands.push(
            draw::words(figures.tokens.clone(), 12., REGULAR, p.ink_3)
                .role("label")
                .label(figures.tokens_label.clone())
                .nowrap()
                .mr(6.),
        );
    }
    let list = steps_list(s, view);
    if let Some((at, total)) = list.position {
        let older = |key| s.data.transcripts.older_request(key).is_some();
        let earlier = at > 0 || view.log.chat().is_some_and(older);
        head.commands.push(
            row()
                .gap(S2)
                .center_y()
                .child(head_icon_button(
                    s,
                    "step-before",
                    "The step before",
                    &icons::CHEVRON_LEFT,
                    !earlier,
                    |s, tx| move_pick(s, -1, tx),
                ))
                .child(
                    draw::words(format!("{} of {total}", at + 1), 12., REGULAR, p.ink_3)
                        .mx(4.)
                        .nowrap(),
                )
                .child(head_icon_button(
                    s,
                    "step-after",
                    "The step after",
                    &icons::CHEVRON_RIGHT,
                    at + 1 == total,
                    |s, tx| move_pick(s, 1, tx),
                )),
        );
    }
    let around = draw::Around {
        pane: view.pane,
        key: &view.log,
        id: &view.id,
        p,
    };
    let detail = match step {
        Some((_, Some(body))) => draw::body(body, &around),
        Some((line, None)) => draw::words(line.text, 13., REGULAR, p.danger)
            .wrap()
            .padding(S16),
        None => draw::words("Reading…", 13., REGULAR, p.ink_3).padding(S16),
    };
    Frame {
        width,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head,
        body: row()
            .key("step-dialog")
            .w_full()
            .h(height)
            .min_h(0.)
            .shrink()
            .child(
                col()
                    .key(LIST)
                    .w(LIST_W)
                    .max_w(width * 0.5)
                    .h_full()
                    .min_h(0.)
                    .role("group")
                    .label("Steps")
                    .scroll(rune::ScrollSpec::default())
                    .on_layout_tx(reveal_selection)
                    .child(list.rows),
            )
            .child(el().w(1.).h_full().fill(p.rule))
            .child(
                col()
                    .key(DETAIL)
                    .grow(1.)
                    .min_w(0.)
                    .h_full()
                    .min_h(0.)
                    .fill(p.sheet_2)
                    .role("group")
                    .label("Step details")
                    .selection_enabled(!s.windows.get(window).gate.looks_only())
                    .scroll(rune::ScrollSpec::default())
                    .child(col().w_full().py(S8).child(detail)),
            ),
        foot: Foot::new(HINTS),
    }
}

fn reveal_selection(s: &mut App, _: [f32; 4], tx: &mut Tx) {
    let Some(view) = active(s, tx.window_key()).filter(|view| view.reveal) else {
        return;
    };
    tx.scroll_into_view_in(LIST, list_row_key(&view.id));
    if let Some(Dialog::Step(view)) = Shown::quiet(&mut s.windows.get_mut(tx.window_key()).dialog) {
        view.reveal = false;
    }
}

fn list_row_key(id: &str) -> String {
    format!("step-dialog-row-{id}")
}

struct List {
    rows: El,
    position: Option<(usize, usize)>,
}

fn steps_list(s: &InWindow, view: &Opened) -> List {
    let window = s.id();
    let list = col().w_full().py(S4);
    let Some(chat) = view.log.transcript(s) else {
        return List {
            rows: list,
            position: None,
        };
    };
    let at = Arc::new(
        step_log::steps_of(&chat.messages)
            .map(|(at, _)| at)
            .collect::<Vec<_>>(),
    );
    let count = at.len();
    let position = at
        .iter()
        .position(|&i| chat.messages[i].message_id == view.id)
        .map(|i| (i, count));
    let by_key = at.clone();
    let keys = view.log.clone();
    let build = view.log.clone();
    // A row shows its step's time alone under a line naming the step's day,
    // so the rows are built again when today becomes another day.
    let today = alfonso_core::panes::room::day_of(s.fleet_model().now, s.zone());
    let version = (view.log.clone(), chat.revision(), today);
    let run = view.run;
    let rows = list.child(
        col()
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                ROW_H,
                move |s: &App, row| {
                    Cow::Owned(
                        keys.transcript(s)
                            .and_then(|chat| chat.messages.get(by_key[row]))
                            .map(|message| list_row_key(&message.message_id))
                            .unwrap_or_default(),
                    )
                },
                move |s: &App, row| {
                    // Rune builds the rows in sight later, handing each the app.
                    let s = &InWindow::new(s, window);
                    let Some(chat) = build.transcript(s) else {
                        return el();
                    };
                    let index = at[row];
                    let Some(message) = chat.messages.get(index) else {
                        return el();
                    };
                    let (messages, in_turn, zone) = (&chat.messages, chat.in_turn(), s.zone());
                    let line = if run {
                        step_log::run_line(messages, index, in_turn, None, zone)
                    } else {
                        step_log::line(messages, index, in_turn, None, zone)
                    };
                    let Some(line) = line else {
                        return el();
                    };
                    let day =
                        step_log::day_line(&chat.messages, index, s.fleet_model().now, s.zone());
                    let step = list_row(s, line, &message.message_id);
                    match day {
                        Some(day) => col()
                            .w_full()
                            .child(draw::day_line(day, &s.palette))
                            .child(step),
                        None => step,
                    }
                },
            )
            .virtual_rows_version(version)
            .virtual_overscan(0., 0.),
    );
    List { rows, position }
}

fn list_row(s: &InWindow, line: Line, id: &str) -> El {
    let window = s.id();
    let p = &s.palette;
    let picked = active(s, window).is_some_and(|view| view.id == id);
    let id = id.to_owned();
    row()
        .w_full()
        .min_w(0.)
        .shrink()
        .h(ROW_H)
        .px(S12)
        .gap(S8)
        .center_y()
        .role("button")
        .label(format!("{} · {}", line.time, line.label))
        .focusable(true)
        .tab_index(-1)
        .focus_selected(picked)
        .fill(if picked { p.neutral_wash } else { p.sheet })
        .hover(if picked { p.neutral_wash } else { p.sheet_2 })
        .on_press(move |s: &mut App, tx: &mut Tx| select(s, &id, tx))
        .child(draw::mono(line.time, 11.5, REGULAR, p.ink_3).nowrap())
        .children(
            line.reasoning
                .map(|_| crate::ui::icon(&icons::BRAIN, 12., p.reasoning)),
        )
        .children(
            line.from
                .map(|from| draw::words(from, 12.5, BOLD, p.ink).nowrap()),
        )
        .child(
            draw::words(line.text, 12.5, REGULAR, p.ink)
                .min_w(0.)
                .shrink()
                .grow(1.)
                .truncate(),
        )
}
