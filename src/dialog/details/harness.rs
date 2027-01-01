//! The Harness row of the details dialog: the harness and model the Alfonso
//! runs on, the choice of where to move it, the move's steps and how it
//! ended. Core decides every word and what each press authorises
//! (`alfonso_core::panes::details_dialog::harness`); this file draws them
//! and sends each press's one operation once the input gate admits it.

use alfonso_core::model::Agent;
use alfonso_core::panes::details_dialog::Page;
use alfonso_core::panes::details_dialog::elsewhere::Change;
use alfonso_core::panes::details_dialog::harness::{
    self as rules, Action, Chooser, DestinationLists, Mark, ModelRow, Shown, StepLine, TargetsRead,
    Tone,
};
use alfonso_core::panes::details_dialog::window;
use alfonso_core::panes::paid_fold::{Heading, Line};
use alfonso_core::wire::agent_details::{Failure, Request};
use alfonso_core::wire::harness_switch::{self as wire, ModelRef, StartFailure, Started, Switch};
use alfonso_core::wire::head_model::Choices;
use rune::{Color, Cursor, El, Key, KeyEvent, Tx, col, el, row};
use rune_kit::Loader;

use super::draw::{button, line, wrap};
use super::window::cards::{fact, fact_of, glyph, harness_mark, title, under};
use super::{Opened, opened, opened_mut, send};
use crate::dialog::{BODY_TAB, FootAction, Weight, words};
use crate::icons;
use crate::source::agent_dialogs::details::Call;
use crate::source::agent_dialogs::switch::{self, Moves};
use crate::state::{App, Which, WindowId};
use crate::ui::scale::{DETAILS_CARD_PAD, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12, S16};
use crate::ui::setup_offer;
use crate::ui::{MEDIUM, REGULAR, icon};

pub(crate) const MOVE: &str = "details-harness-move";
pub(crate) const START: &str = "details-harness-start";
pub(crate) const CANCEL: &str = "details-harness-cancel";
pub(crate) const STOP: &str = "details-harness-stop";
pub(crate) const TRY_AGAIN: &str = "details-harness-try-again";
pub(crate) const READ_AGAIN: &str = "details-harness-read-again";
pub(crate) const SET_UP_PROMPT: &str = "details-harness-setup-operator-prompt";
const ROW: &str = "details-harness-row";
pub(super) const TILES: &str = "details-harness-tiles";
const MODELS: &str = "details-harness-models";
pub(super) const MODELS_OPEN: &str = "details-harness-models-open";
pub(super) const TO_READ: &str = "details-harness-to-read";

pub(crate) fn tile_key(at: usize) -> String {
    format!("details-harness-tile-{at}")
}

pub(crate) fn model_key(at: usize) -> String {
    format!("details-harness-model-{at}")
}

/// The heading the models paid per use fold under. Its key starts as the
/// model rows' do, so the arrows' focus follows onto it as onto them.
pub(crate) const PAID: &str = "details-harness-model-paid";

fn line_key(line: Line) -> String {
    match line {
        Line::Model(at) => model_key(at),
        Line::Heading(_) => PAID.into(),
    }
}

/// The Alfonso's model now, as the runner hosting it reports it.
fn current(s: &App, agent: &str) -> Option<ModelRef> {
    let (_, selection) = s.data.details.by_agent.get(agent)?.head.as_ref()?;
    Some(ModelRef {
        provider: selection.provider.clone(),
        model: selection.model.clone(),
    })
}

fn record<'a>(s: &'a App, opened: &Opened) -> Option<&'a Switch> {
    s.data.moves.record(opened.agent())
}

/// The row shows for an Alfonso Prefrontal lists somewhere to move to (or,
/// before its list is known, one a move can start from by the app's own
/// rule), and for one whose move this dialog follows, so an ending stays
/// in sight.
pub(super) fn shows(s: &App, opened: &Opened, agent: &Agent) -> bool {
    opened.targets.targets().shows(&agent.harness)
        || opened.started.is_some()
        || record(s, opened).is_some()
}

/// The row's own control the dialog's ↑ and ↓ step to, when it shows one.
pub(super) fn control(s: &App, opened: &Opened, agent: &Agent) -> Option<&'static str> {
    if !shows(s, opened, agent) {
        return None;
    }
    match row_rules(s, opened, agent, &None).shown() {
        Shown::Rest { .. } | Shown::Stopped { .. } => Some(MOVE),
        Shown::Moving {
            action: Some(Action::Stop),
            ..
        } => Some(STOP),
        Shown::Moving {
            action: Some(Action::TryAgain),
            ..
        } => Some(TRY_AGAIN),
        _ => None,
    }
}

fn row_rules<'a>(
    s: &'a App,
    opened: &'a Opened,
    agent: &'a Agent,
    current: &'a Option<ModelRef>,
) -> rules::Row<'a> {
    rules::Row {
        name: &agent.name,
        harness: &agent.harness,
        model: current.as_ref(),
        record: record(s, opened),
        started: opened.started.as_deref(),
        presses: &opened.presses,
        names: &s.data.model_names,
        now: s.model.now,
        zone: s.zone(),
    }
}

fn refusal_note(s: &App, opened: &Opened, cannot_ask: bool, note: String, size: f32) -> El {
    use alfonso_core::wire::projects::{PRESENCE_UNAVAILABLE, presence_words};

    let line = if cannot_ask && super::local_agent(s, opened.agent()) {
        setup_offer::cannot_ask(s, presence_words(PRESENCE_UNAVAILABLE).unwrap_or(""), &note)
    } else {
        setup_offer::OfferedLine::unchanged(note)
    };
    setup_offer::element(s, SET_UP_PROMPT, &line, |note| {
        wrap(note, size, s.palette.danger).key("details-harness-notice")
    })
}

/// Opens the row in place to choose where the Alfonso moves.
pub(super) fn open(s: &mut App, tx: &mut Tx) {
    let Some(held) = opened(s, tx.window_key()) else {
        return;
    };
    if !super::elsewhere::can_press(s, held, Change::Harness) {
        return;
    }
    let agent = s.agent(held.agent()).unwrap_or(&held.original);
    let (harness, name) = (agent.harness.clone(), agent.name.clone());
    let current = current(s, held.agent());
    let opened = opened_mut(s, tx.window_key()).expect("the harness row is open");
    if !opened.targets.targets().movable(&harness) {
        return;
    }
    let tiles = opened.targets.targets().tiles(&harness, &name);
    let chooser = Chooser::new(tiles, current, &mut opened.destinations);
    let first = chooser.tile_at().unwrap_or(0);
    opened.change_page(Page::Harness(chooser));
    crate::ui::focus_when_shown(tx, tile_key(first));
    tx.instant();
}

fn chooser_mut(s: &mut App, which: impl Which) -> Option<&mut Chooser> {
    chooser_and_lists(s, which).map(|(chooser, _)| chooser)
}

fn chooser_and_lists(
    s: &mut App,
    which: impl Which,
) -> Option<(&mut Chooser, &mut DestinationLists)> {
    let opened = opened_mut(s, which)?;
    match &mut opened.page {
        Page::Harness(chooser) => Some((chooser, &mut opened.destinations)),
        _ => None,
    }
}

/// ← and → pick the harness, ↑ and ↓ the model. On the heading over the
/// models paid per use, → opens it and ← closes it instead.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some((chooser, lists)) = chooser_and_lists(s, tx.window_key()) else {
        return false;
    };
    match ev.key {
        Key::Left | Key::Right if tx.focused() == Some(PAID) && chooser.on_heading() => {
            if chooser.open_paid(ev.key == Key::Right) {
                tx.instant();
            }
            true
        }
        Key::Left | Key::Right => {
            let by = if ev.key == Key::Left { -1 } else { 1 };
            if chooser.step_tile(by, lists) {
                let at = chooser.tile_at().unwrap_or(0);
                if tx
                    .focused()
                    .is_some_and(|key| key.starts_with("details-harness-tile-"))
                {
                    crate::ui::focus_when_shown(tx, tile_key(at));
                }
                tx.scroll_to_instant(MODELS, 0., 0.);
                tx.instant();
            }
            true
        }
        Key::Up | Key::Down => {
            let by = if ev.key == Key::Up { -1 } else { 1 };
            if let Some(line) = chooser.step_model(by) {
                if tx
                    .focused()
                    .is_some_and(|key| key.starts_with("details-harness-model-"))
                {
                    crate::ui::focus_when_shown(tx, line_key(line));
                }
                tx.scroll_into_view_in(MODELS, line_key(line));
                tx.instant();
            }
            true
        }
        _ => false,
    }
}

pub(super) fn reads_due(opened: &Opened) -> bool {
    opened.status_due || opened.targets.due() || opened.destinations.due()
}

pub(super) fn begin_reads(opened: &mut Opened, calls: &mut Vec<(Call, usize)>) {
    let phase = opened.phase;
    if std::mem::take(&mut opened.status_due) {
        opened.status_reading = true;
        calls.push((Call::Agent(wire::status(opened.agent())), phase));
    }
    if opened.targets.start() {
        calls.push((Call::Agent(wire::targets(opened.agent())), phase));
    }
    for (harness, runner) in opened.destinations.start_reads() {
        calls.push((Call::Models(harness, runner), phase));
    }
}

/// The catalog ids whose names the choice of where to move shows: the
/// models of the picked harness's list and the model a refused start names,
/// while that choice is open in the details dialog the window `which` shows
/// on top. None while the dialog shows its rows or another page, sits under
/// another dialog, or is closed.
pub(crate) fn named_ids(s: &App, which: impl Which) -> Vec<String> {
    match opened(s, which).map(|opened| &opened.page) {
        Some(Page::Harness(chooser)) => chooser.catalog_ids(),
        _ => Vec::new(),
    }
}

/// The row's reads on a new binding: where it may move and the model lists
/// are the holding computer's, so both are read again from the one that
/// holds it now, the open choice showing them as being read; a read of the
/// move still on its way is made again.
pub(super) fn rebound(opened: &mut Opened) {
    opened.targets = TargetsRead::default();
    opened.destinations = DestinationLists::default();
    if let Page::Harness(chooser) = &mut opened.page {
        chooser.retarget(Vec::new(), &mut opened.destinations);
    }
    if std::mem::take(&mut opened.status_reading) {
        opened.status_due = true;
    }
}

/// Prefrontal's list of where the Alfonso may move, for the dialog in the
/// window `which`. It belongs to the opening, whichever page shows: the
/// model list of each harness it offers is read next, and an open choice
/// takes its tiles.
pub(super) fn targets_read(
    s: &mut App,
    which: WindowId,
    result: Result<Vec<wire::Target>, wire::TargetsFailure>,
) -> bool {
    let Some(held) = opened(s, which) else {
        return false;
    };
    let agent = s.agent(held.agent()).unwrap_or(&held.original);
    let (from, name) = (agent.harness.clone(), agent.name.clone());
    let opened = opened_mut(s, which).expect("the dialog taking its targets");
    if !opened.targets.finish(result) {
        return false;
    }
    let tiles = opened.targets.targets().tiles(&from, &name);
    opened.destinations.want(&tiles);
    if let Page::Harness(chooser) = &mut opened.page {
        chooser.retarget(tiles, &mut opened.destinations);
    }
    true
}

/// Read again, under a list of targets that couldn't be read: the poll
/// reads it once more.
fn read_again(s: &mut App, tx: &mut Tx) {
    if let Some(opened) = opened_mut(s, tx.window_key())
        && opened.targets.read_again()
    {
        if let Page::Harness(chooser) = &mut opened.page {
            chooser.retarget(Vec::new(), &mut opened.destinations);
        }
        tx.instant();
    }
}

pub(super) fn listed(
    opened: &mut Opened,
    harness: &str,
    result: Result<Choices, String>,
    new_program: bool,
    now: std::time::Instant,
    hand_over: bool,
    tx: &mut Tx,
) -> bool {
    use alfonso_core::panes::empty_models::RETRY;
    use alfonso_core::wire::head_model::EmptyReason;
    if let Err(reason) = &result {
        alfonso_core::log_line!("harness move: routing's models for {harness}: {reason}");
    }
    if result.as_ref().is_ok_and(|choices| {
        choices.empty_reason == Some(EmptyReason::ListPending)
            || new_program && choices.lacks_a_sign_in()
    }) {
        opened
            .destinations
            .retry_pending(harness, Some(now + RETRY));
        tx.wake_after(RETRY);
    }
    let changed = opened.destinations.finish_read(harness, result);
    if changed && let Page::Harness(chooser) = &mut opened.page {
        chooser.list_changed(harness, &opened.destinations);
        if hand_over && let Some(at) = chooser.picked_model_at() {
            let key = model_key(at);
            crate::ui::focus_when_shown(tx, &key);
            tx.scroll_into_view_in(MODELS, key);
        }
    }
    changed
}

pub(super) fn pending_retry(opened: &Opened, now: std::time::Instant) -> Option<String> {
    let Page::Harness(chooser) = &opened.page else {
        return None;
    };
    let harness = &chooser.tile()?.harness;
    (opened.destinations.pending_at(harness)? <= now).then(|| harness.clone())
}

fn start(s: &mut App, tx: &mut Tx) {
    let Some(held) = opened(s, tx.window_key()) else {
        return;
    };
    let Page::Harness(chooser) = &held.page else {
        return;
    };
    let Some((operation, req)) = chooser.request(held.agent()) else {
        return;
    };
    if !super::elsewhere::can_press(s, held, Change::Harness) {
        return;
    }
    let operation = super::bound(s, held.agent(), operation);
    if !s.allows(START, &operation, tx) {
        return;
    }
    let opened = opened_mut(s, tx.window_key()).expect("the choice is open");
    if let Page::Harness(chooser) = &mut opened.page {
        opened.starting = chooser.tile().map(|tile| tile.harness.clone());
        chooser.start();
    }
    send(s, Call::Agent(req), tx);
}

fn stop(s: &mut App, tx: &mut Tx) {
    press(s, STOP, rules::stop, tx);
}

fn try_again(s: &mut App, tx: &mut Tx) {
    press(s, TRY_AGAIN, rules::retry, tx);
}

/// Sends the one operation a press on a move's control authorises.
fn press(
    s: &mut App,
    key: &'static str,
    request: fn(&str, &Switch) -> Option<(alfonso_core::gate::Operation, Request)>,
    tx: &mut Tx,
) {
    let Some(held) = opened(s, tx.window_key()) else {
        return;
    };
    if held.presses.sending {
        return;
    }
    let Some((operation, req)) = record(s, held).and_then(|record| request(held.agent(), record))
    else {
        return;
    };
    if !super::elsewhere::can_press(s, held, Change::Harness) {
        return;
    }
    let operation = super::bound(s, held.agent(), operation);
    if !s.allows(key, &operation, tx) {
        return;
    }
    let opened = opened_mut(s, tx.window_key()).expect("the move's row is open");
    opened.presses.send();
    send(s, Call::Agent(req), tx);
}

/// Prefrontal's answer to a start, from the choice or from Try again, for
/// the dialog in the window `which`, whose frame takes it.
pub(super) fn moved(
    s: &mut App,
    which: WindowId,
    result: Result<Started, StartFailure>,
    tx: &mut Tx,
) -> bool {
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    let agent = opened.agent().to_owned();
    let id = result
        .as_ref()
        .ok()
        .map(|started| started.switch_id.clone());
    if let Some(harness) = opened.starting.take() {
        // A start from the choice.
        if let Err(refused) = &result {
            opened.targets.outdated(refused);
        }
        if let Page::Harness(chooser) = &mut opened.page {
            chooser.finish(result);
        }
        if id.is_some() {
            opened.started = Some(harness);
            opened.presses = rules::Presses::default();
            if matches!(opened.page, Page::Harness(_)) {
                opened.change_page(Page::Rows);
                super::rest_focus(opened, tx);
            }
        }
    } else if opened.presses.sending {
        opened.presses.retried(result);
    } else {
        return false;
    }
    if let Some(id) = id {
        Moves::started(&mut s.data, &agent, id);
    }
    true
}

/// Prefrontal's answer to a stop. Too late to stop reads the move once
/// more, so the steps show where it got to.
pub(super) fn stopped(
    s: &mut App,
    which: WindowId,
    result: Result<Option<Switch>, Failure>,
) -> bool {
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    let agent = opened.agent().to_owned();
    if rules::stopped(&mut opened.presses, &result) {
        opened.status_due = true;
    }
    if let Ok(Some(record)) = result {
        let at_ms = s.app_clock_ms();
        switch::apply(&mut s.data, &agent, Some(record), at_ms);
    }
    true
}

pub(super) fn status(
    s: &mut App,
    which: WindowId,
    result: Result<Option<Switch>, Failure>,
) -> bool {
    let Some(agent) = opened(s, which).map(|opened| opened.agent().to_owned()) else {
        return false;
    };
    if let Ok(record) = result {
        let at_ms = s.app_clock_ms();
        switch::apply(&mut s.data, &agent, record, at_ms);
    }
    true
}

/* ------------------------------------------------------------- drawing */

pub(super) fn section(s: &App, opened: &Opened, agent: &Agent, tab: i32) -> El {
    let p = &s.palette;
    let model = current(s, opened.agent());
    let shown = row_rules(s, opened, agent, &model).shown();
    let targets = opened.targets.targets();
    let movable = targets.movable(&agent.harness)
        && !opened.presses.sending
        && super::elsewhere::can_press(s, opened, Change::Harness);
    let again = |s: &App| {
        button(s, MOVE, window::SWITCH, Weight::Plain, movable, open)
            .control
            .label(rules::MOVE)
            .tab_index(tab)
    };
    match shown {
        // The row also says what an Alfonso with nowhere to move to runs on.
        Shown::Rest { harness, model } => {
            let blocked = targets
                .blocked(&agent.harness, &agent.name)
                .map(|why| wrap(why, 12., p.ink_3).key("details-harness-blocked"));
            if let Some((target, label)) = crate::dialog::import049::chat_action(s, &agent.id) {
                let action = |view: El| {
                    let id = agent.id.clone();
                    let target = target.clone();
                    crate::ui::pressable(
                        view.key("details-import-model")
                            .role("button")
                            .label(label)
                            .help(label)
                            .focusable(true)
                            .tab_index(tab)
                            .keyboard_focus_only()
                            .cursor(Cursor::Pointer),
                        move |s, tx| crate::dialog::import049::open_chat_row(s, &id, &target, tx),
                    )
                };
                let heading = title(s, harness);
                let (heading, model) = match model {
                    Some(model) => (heading, Some(action(under(s, model)))),
                    None => (action(heading), None),
                };
                return fact_of(
                    ROW,
                    glyph(s, harness_mark(&agent.harness)),
                    heading,
                    model.into_iter().chain(blocked),
                    shows(s, opened, agent).then(|| again(s)),
                );
            }
            fact(
                s,
                ROW,
                glyph(s, harness_mark(&agent.harness)),
                harness,
                model
                    .map(|model| under(s, model))
                    .into_iter()
                    .chain(blocked),
                shows(s, opened, agent).then(|| again(s)),
            )
        }
        Shown::Moving {
            title,
            alert,
            steps,
            action,
            note,
        } => {
            framed(
                ROW,
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .child(heading(s, "details-harness-title", title))
                    .children(alert.map(|alert| stuck(s, "details-harness-stuck", alert)))
                    .children(
                        steps.iter().enumerate().map(|(at, step)| {
                            step_line(s, format!("details-harness-step-{at}"), step)
                        }),
                    )
                    .children(note.map(|note| {
                        refusal_note(s, opened, opened.presses.cannot_ask(), note, 12.)
                    }))
                    .children(action.map(|action| controls(s, opened, action, tab))),
            )
        }
        Shown::Done { title, banner } => framed(
            ROW,
            col()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .child(heading(s, "details-harness-title", title))
                .child(done_banner(s, "details-harness-done", banner)),
        ),
        Shown::Stopped {
            title,
            first,
            second,
        } => framed(
            ROW,
            col()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .child(heading(s, "details-harness-title", title))
                .child(note_banner(
                    s,
                    "details-harness-stopped",
                    (&icons::CIRCLE_ALERT, p.ink, p.neutral_wash),
                    first,
                    second,
                ))
                .child(row().w_full().justify_end().child(again(s))),
        ),
    }
}

/// A block that takes the row's whole width: a move's steps, or how it
/// ended. The Computer row draws its move in the same.
pub(super) fn framed(key: &'static str, body: El) -> El {
    col()
        .key(key)
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(DETAILS_CARD_PAD)
        .child(body)
}

/// The green box that says where the Alfonso arrived.
pub(super) fn done_banner(s: &App, key: &'static str, banner: String) -> El {
    let p = &s.palette;
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .px(14.)
        .py(S12)
        .gap(S10)
        .center_y()
        .radius(8.)
        .fill(p.ok.alpha(0.10))
        .child(icon(&icons::CIRCLE_CHECK, 16., p.ok))
        .child(wrap(banner, 13., p.ok).grow(1.))
}

/// A box with a sign, a first line and an optional quieter second one: how
/// a stopped move left the Alfonso, or what the person should know about a
/// move. `sign` is the icon, its colour and the box's fill.
pub(super) fn note_banner(
    s: &App,
    key: &'static str,
    sign: (&'static rune::Icon, Color, Color),
    first: String,
    second: Option<String>,
) -> El {
    let p = &s.palette;
    let (sign, ink, fill) = sign;
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .px(14.)
        .py(S12)
        .gap(S10)
        .items_start()
        .radius(8.)
        .fill(fill)
        .child(el().pt(1.).child(icon(sign, 16., ink)))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .child(wrap(first, 13., p.ink))
                .children(second.map(|second| wrap(second, 12., p.ink_3))),
        )
}

pub(super) fn heading(s: &App, key: &'static str, title: String) -> El {
    words(title, 13., MEDIUM, s.palette.ink)
        .min_w(0.)
        .wrap_anywhere()
        .key(key)
}

/// The red line over a move's steps while a hold stops it.
pub(super) fn stuck(s: &App, key: &'static str, alert: String) -> El {
    let p = &s.palette;
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(9.)
        .gap(S8)
        .items_start()
        .radius(6.)
        .fill(p.danger.alpha(0.08))
        .child(el().pt(1.).child(icon(&icons::CIRCLE_ALERT, 14., p.danger)))
        .child(wrap(alert, 12.5, p.danger).grow(1.))
}

fn tone_ink(s: &App, tone: Tone) -> Color {
    match tone {
        Tone::Quiet => s.palette.ink_3,
        Tone::Waiting => s.palette.page_warning,
        Tone::Failed => s.palette.danger,
    }
}

pub(super) fn step_line(s: &App, key: String, step: &StepLine) -> El {
    let p = &s.palette;
    let (sign, ink) = match step.mark {
        Mark::Done => (icon(&icons::CIRCLE_CHECK, 14., p.ok), p.ink),
        Mark::Running => (Loader::new().size(13.).color(p.ink_3).build(&s.kit), p.ink),
        Mark::Waiting => (icon(&icons::CLOCK, 14., p.warn), p.ink),
        Mark::NotStarted => (
            el().w(13.)
                .h(13.)
                .radius(6.5)
                .border(1.2, p.ink_4)
                .border_layout(),
            p.ink_3,
        ),
        Mark::Failed => (icon(&icons::CIRCLE_ALERT, 14., p.danger), p.ink),
    };
    let tint = tone_ink(s, step.tone);
    let top = row().w_full().min_w(0.).gap(S10);
    let mark = row().w(S16).h(S16).center().child(sign);
    let title = wrap(step.words.clone(), 12.5, ink);
    let note = step.note.clone().map(|note| wrap(note, 12., tint));
    // A wait can name a whole service. Keep the clock beside the step and
    // give its explanation the same text width, even on a narrow screen.
    let top = if step.mark == Mark::Waiting {
        top.items_start().child(mark).child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(title)
                .children(note)
                .children(step.why.clone().map(|why| wrap(why, 12., p.ink_2))),
        )
    } else {
        top.center_y()
            .child(mark)
            .child(title.grow(1.).shrink())
            .children(note.map(|note| note.shrink()))
    };
    col()
        .key(key)
        .label(step.spoken())
        .w_full()
        .min_w(0.)
        .gap(5.)
        .child(top)
        .children(step.bar.map(|figures| {
            let fill = if figures.total == 0 {
                0.
            } else {
                (figures.done as f32 / figures.total as f32).clamp(0., 1.)
            };
            el().w_full().h(4.).radius(2.).fill(p.sheet_3).child(
                el().w_frac(fill)
                    .h_full()
                    .radius(2.)
                    .fill(if step.tone == Tone::Waiting {
                        p.warn
                    } else {
                        p.info
                    }),
            )
        }))
}

fn controls(s: &App, opened: &Opened, action: Action, tab: i32) -> El {
    let p = &s.palette;
    let enabled =
        !opened.presses.sending && super::elsewhere::can_press(s, opened, Change::Harness);
    let control = match action {
        Action::Stop => button(s, STOP, rules::STOP, Weight::Plain, enabled, stop)
            .control
            .tab_index(tab),
        Action::TryAgain => button(
            s,
            TRY_AGAIN,
            alfonso_core::panes::details_dialog::TRY_AGAIN,
            Weight::Primary,
            enabled,
            try_again,
        )
        .control
        .tab_index(tab),
        Action::NotStoppable => {
            return wrap(rules::NOT_STOPPABLE, 12., p.ink_3).key("details-harness-not-stoppable");
        }
    };
    control_row(control)
}

/// The row a move's Stop or Try again stands in, at its right.
pub(super) fn control_row(control: El) -> El {
    row().w_full().justify_end().pt(S4).child(control)
}

/// Where the Alfonso may move and on which model; what the person has to have
/// read before they start it, and why the last start was refused; and the
/// buttons that go back or start it. The list of models scrolls once it is
/// `tallest`.
pub(super) fn choice(
    s: &App,
    opened: &Opened,
    chooser: &Chooser,
    name: &str,
    tallest: f32,
) -> (El, Vec<El>, Vec<FootAction>) {
    let p = &s.palette;
    let names = &s.data.model_names;
    let targets = opened.targets.targets();
    // While Prefrontal's list is read, or after it couldn't be, one line
    // stands in the tiles' place; nothing else stands in for the list.
    let tiles = match targets.notice().filter(|_| chooser.tiles().is_empty()) {
        Some((notice, failed)) => wrap(notice, 12.5, if failed { p.danger } else { p.ink_3 })
            .key("details-harness-targets-notice")
            .px(S4),
        None => {
            let common_refusal = chooser.common_refusal();
            let drawn: Vec<El> = chooser
                .tiles()
                .iter()
                .enumerate()
                .map(|(at, tile)| {
                    let picked = chooser.tile_at() == Some(at);
                    let under = tile.under().filter(|_| common_refusal.is_none());
                    let words = (tile.name(), under.map(str::to_owned));
                    let drawn = tile_with(s, tile_key(at), words, picked, tile.offered(), true);
                    // A dimmed tile takes no press: Prefrontal wouldn't move it there.
                    if !tile.offered() {
                        return drawn;
                    }
                    drawn.on_press(move |s: &mut App, tx: &mut Tx| {
                        if chooser_and_lists(s, tx.window_key())
                            .is_some_and(|(chooser, lists)| chooser.pick_tile(at, lists))
                        {
                            tx.scroll_to_instant(MODELS, 0., 0.);
                            tx.instant();
                        }
                    })
                })
                .collect();
            // Side by side, more than three would cut their names.
            let beside = if drawn.len() > 3 {
                2
            } else {
                drawn.len().max(1)
            };
            let mut drawn = drawn.into_iter().peekable();
            let rows = std::iter::from_fn(|| {
                drawn.peek()?;
                let mut tiles: Vec<El> = drawn.by_ref().take(beside).collect();
                // The last one alone keeps the width of the others.
                tiles.resize_with(beside, || el().w(0.).grow(1.));
                Some(row().w_full().min_w(0.).gap(S6).children(tiles))
            });
            col()
                .key(TILES)
                .role("radiogroup")
                .label(rules::HARNESS)
                .w_full()
                .min_w(0.)
                .gap(S6)
                .children(common_refusal.map(|reason| wrap(reason, 12., p.ink_3).px(S4)))
                .children(rows)
        }
    };
    // The models show for a harness that is picked; none is while every
    // tile is dimmed or none is known yet.
    let computer = match s.data.shown_source(opened.agent()) {
        alfonso_core::panes::details_dialog::shown_source::ShownSource::Local => None,
        alfonso_core::panes::details_dialog::shown_source::ShownSource::Paired(holder) => {
            Some(holder.name.unwrap_or_else(|| "the paired computer".into()))
        }
        _ => Some("the paired computer".into()),
    };
    let list = chooser.tile().map(|_| {
        if let Some(notice) = chooser.empty_models(computer.as_deref()) {
            use alfonso_core::panes::empty_models::Open;
            let action = notice.open.filter(|page| *page == Open::SignIns);
            let sentence = if action.is_some() {
                notice.words
            } else {
                notice.in_full()
            };
            let words = wrap(sentence, 12., p.ink_3).key("details-harness-models-notice");
            let asks = crate::dialog::empty_models::asks(
                s,
                &notice.withheld,
                "details-harness-keys-withheld",
            );
            col()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .px(S4)
                .child(words)
                .children(asks)
                .children(action.map(|page| {
                    crate::ui::action::compact(s, page.label(), None, true, move |s, tx| {
                        if !tx.key_repeat() {
                            s.close_dialog(tx.window_key());
                            crate::dialog::empty_models::open(s, page, tx);
                        }
                    })
                    .key(MODELS_OPEN)
                    .tab_index(BODY_TAB)
                    .press_on_return()
                }))
        } else {
            match chooser.notice() {
                Some((notice, failed)) => wrap(
                    notice.to_owned(),
                    12.,
                    if failed { p.danger } else { p.ink_3 },
                )
                .key("details-harness-models-notice")
                .px(S4),
                None => col()
                    .key(MODELS)
                    .role("radiogroup")
                    .label(rules::MODEL)
                    .w_full()
                    .min_w(0.)
                    .max_h(tallest)
                    .shrink()
                    .padding(S4)
                    .gap(S2)
                    .radius(8.)
                    .fill(p.sheet_2)
                    .scroll(rune::ScrollSpec::default())
                    .children(chooser.rows(names).into_iter().map(|line| match line {
                        Line::Model(model) => model_row(s, model),
                        Line::Heading(heading) => paid_heading(s, heading),
                    })),
            }
        }
    });
    let note = chooser.note(name, names);
    let read_again_offered = *targets == rules::Targets::Failed && chooser.tiles().is_empty();
    let body = col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .child(tiles)
        .children(list.map(|list| {
            col()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .child(words(rules::MODEL.to_uppercase(), 11., MEDIUM, p.ink_3).pt(S2))
                .child(list)
        }))
        .children(
            chooser
                .sentence(name, names)
                .map(|sentence| wrap(sentence, 12.5, p.ink_2).key("details-harness-sentence")),
        );
    let said = chooser
        .to_read()
        .map(|notice| wrap(notice.to_owned(), 12.5, p.ink_2).key(TO_READ))
        .into_iter()
        .chain(note.map(|note| refusal_note(s, opened, chooser.cannot_ask(), note, 12.5)))
        .collect();
    let mut actions = vec![button(
        s,
        CANCEL,
        super::rules::CANCEL,
        Weight::Plain,
        true,
        |s, tx| {
            super::back(s, tx);
        },
    )];
    actions.extend(read_again_offered.then(|| {
        button(
            s,
            READ_AGAIN,
            rules::READ_AGAIN,
            Weight::Primary,
            true,
            read_again,
        )
    }));
    actions.extend(chooser.button().map(|label| {
        button(
            s,
            START,
            &label,
            Weight::Primary,
            chooser.can_start(),
            start,
        )
    }));
    (body, said, actions)
}

/// One tile of a move's choice: where it goes, a line under its name, and
/// an outline while picked. A greyed tile can't be picked; its line says
/// why. Equal tiles: each starts from no width and takes an equal share of
/// the row. A harness this app doesn't know has no line.
/// The tile of a computer, whose name gives way before the id behind it.
pub(super) fn computer_tile(
    s: &App,
    key: String,
    (name, under): (String, String),
    picked: bool,
    enabled: bool,
) -> El {
    let spoken = format!("{}, {under}", crate::ui::computer_spoken(s, &name));
    tile_with(s, key, (name, Some(under)), picked, enabled, false).label(spoken)
}

/// A tile whose line may wrap: a harness's reason it can't be picked is a
/// whole sentence, which a cut would leave unread.
fn tile_with(
    s: &App,
    key: String,
    (name, line_words): (String, Option<String>),
    picked: bool,
    enabled: bool,
    wraps: bool,
) -> El {
    let p = &s.palette;
    let label = match &line_words {
        Some(under) => format!("{name}, {under}"),
        None => name.clone(),
    };
    let tile = col()
        .key(key)
        .role("radio")
        .label(label)
        .checked(picked)
        .w(0.)
        .grow(1.)
        .min_w(0.)
        .shrink()
        .px(14.)
        .py(S10)
        .gap(S2)
        .radius(8.)
        .fill(if picked { p.sheet } else { p.sheet_2 })
        .border(
            1.5,
            if picked {
                p.picked_rule_strong
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout();
    let (tile, name_ink, line_ink) = if enabled {
        (
            tile.cursor(Cursor::Pointer)
                .focusable(true)
                .tab_index(BODY_TAB)
                .keyboard_focus_only()
                .press_on_return(),
            if picked { p.ink } else { p.ink_2 },
            p.ink_3,
        )
    } else {
        // The flat card can't be picked, but its name is still there to read.
        (tile.disabled(true), p.ink_2, p.ink_3)
    };
    tile.child(crate::ui::computer_name(s, &name, |part| {
        line(part, 13., name_ink)
    }))
    .children(line_words.map(|under| {
        if wraps {
            wrap(under, 12., line_ink)
        } else {
            line(under, 12., line_ink)
        }
    }))
}

/// One model of the chosen harness's list, checked while it is picked.
fn model_row(s: &App, model: ModelRow) -> El {
    let p = &s.palette;
    let at = model.at;
    row()
        .key(model_key(at))
        .role("radio")
        .label(model.spoken())
        .checked(model.picked)
        .w_full()
        .min_w(0.)
        .min_h(34.)
        .px(S10)
        .gap(S8)
        .center_y()
        .radius(6.)
        .fill(if model.picked {
            p.sheet
        } else {
            Color::TRANSPARENT
        })
        .border(
            1.,
            if model.picked {
                p.rule
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .press_on_return()
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if chooser_mut(s, tx.window_key()).is_some_and(|chooser| chooser.pick_model(at)) {
                tx.instant();
            }
        })
        .child(line(model.name, 13., p.ink).grow(1.))
        // The side gives way by wrapping, never by cutting the billing off.
        .child(
            words(model.side, 12., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .wrap(),
        )
}

/// The heading the models paid per use fold under, below the plan's: a
/// press, Return or Space opens or closes it, and it is outlined while the
/// arrows stand on it.
fn paid_heading(s: &App, heading: Heading) -> El {
    let p = &s.palette;
    let chevron = if heading.open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    row()
        .key(PAID)
        .role("button")
        .label(heading.spoken())
        .expanded(heading.open)
        .w_full()
        .min_w(0.)
        .h(34.)
        .px(S10)
        .gap(S8)
        .center_y()
        .radius(RADIUS_CONTROL)
        .border(
            1.,
            if heading.held {
                p.picked_rule_strong
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .press_on_return()
        .on_press(|s: &mut App, tx: &mut Tx| {
            if let Some(chooser) = chooser_mut(s, tx.window_key()) {
                chooser.press_heading();
                tx.instant();
            }
        })
        .child(icon(chevron, 12., p.ink_3).a11y_hidden())
        .child(line(heading.words(), 12.5, p.ink_2).grow(1.))
}
