//! "Speech model on this computer": the dialog in which the person picks the
//! model that turns their voice messages into text, downloads it, stops the
//! download and removes a model. What it says and offers for every state is
//! core's ([`alfonso_core::panes::speech_model`]); what is known of the models
//! stands in the app ([`crate::source::speech_models`]), so closing the dialog
//! ends no download and loses nothing.
//!
//! The arrows mark a model, Return presses the marked model's button, and Tab
//! goes round the controls. Every press that changes something passes the
//! input gate as the one operation its button was drawn for: a press on a
//! button that says another size by then sends nothing.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::{Rc, Weak};
use std::time::Instant;

use alfonso_core::gate::DWELL;
use alfonso_core::panes::speech_model::{self as rules, Act, Body, Question, Row, View};
use alfonso_core::phrases::Sentences as _;
use rune::{Color, Cursor, El, HasPopup, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};

use super::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, MARGIN, SURFACE};
use super::{Weight, foot_action};
use crate::icons;
use crate::menu::{self, Item};
use crate::source::speech_models as source;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{self, Painted, Size};
use crate::ui::icon;
use crate::ui::scale::{BODY, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S8, S10, S12, S16, TEXT, TITLE};
use crate::ui::tick::{MARK, level_with, round_mark};

pub(crate) mod scenes;
#[cfg(test)]
mod tests;

/// Wide enough that the longest sentence under a failed download stands on one
/// line, with Try again beside it.
const WIDTH: f32 = 640.;
/// The line a model's name and its state stand on.
const NAME_LINE: f32 = 20.;
const NAME: TextStyle = TITLE.lh(NAME_LINE);
/// A line of the smaller words under it.
const LINE: f32 = 17.;
const SMALL: TextStyle = TEXT.lh(LINE);
/// The side of the button for a model's menu. Its column stands beside every
/// model, so that nothing moves when a model is installed and gets one.
const MORE_SIDE: f32 = 24.;
const MORE_ICON: f32 = 16.;
/// The bar of a download, as high as every other one in the app.
const BAR: f32 = 6.;
/// The line round the list.
const RULE: f32 = 1.;
/// The list's height while it is awaited: what two models take, so the dialog
/// doesn't jump when they come.
const AWAITED: f32 = 231.;

/// The button that closes the dialog, whatever it says.
pub(crate) const CLOSE: &str = "speech-model-close";
/// The foot's one button for the marked model.
pub(crate) const MAIN: &str = "speech-model-main";
/// The question before a model is removed, and its two buttons.
pub(crate) const QUESTION: &str = "speech-model-question";
pub(crate) const CANCEL: &str = "speech-model-cancel";
pub(crate) const REMOVE: &str = "speech-model-remove";
const MODELS: &str = "speech-models";

/// The model `id`, as the arrows and a press pick it.
pub(crate) fn row_key(id: &str) -> String {
    format!("speech-model-{id}")
}

pub(crate) fn stop_key(id: &str) -> String {
    format!("speech-model-stop-{id}")
}

/// Try again, or Look again, at the end of a model's row.
pub(crate) fn again_key(id: &str) -> String {
    format!("speech-model-again-{id}")
}

pub(crate) fn more_key(id: &str) -> String {
    format!("speech-model-more-{id}")
}

/// The button that shows all of a model's languages, or fewer again.
pub(crate) fn languages_key(id: &str) -> String {
    format!("speech-model-languages-{id}")
}

/// A fresh read can have the same model and different settings under it.
/// The button must then take a fresh press, even if its label hasn't changed.
#[derive(PartialEq, Eq)]
struct Action {
    act: Act,
    opening: u64,
    choice: Option<u64>,
}

impl Action {
    fn new(s: &App, opening: u64, act: &Act) -> Self {
        let choice = match act {
            Act::Choose { .. } | Act::Download { .. } | Act::Remove { .. } => {
                source::choice_revision(s)
            }
            Act::Stop { .. } | Act::Look => None,
        };
        Self {
            act: act.clone(),
            opening,
            choice,
        }
    }
}

/// A button and what it was last drawn for ([`Painted`]).
#[derive(Default)]
struct Bound {
    last: Weak<Painted<Action>>,
    revision: u64,
}

#[derive(Default)]
pub struct Opened {
    pub(crate) opening: u64,
    /// The model the person marked here. None while the dialog marks the
    /// chosen one, or the first that can run.
    picked: Option<String>,
    /// The model the open question is about.
    asks: Option<String>,
    /// The models whose languages all stand in sight.
    all_languages: BTreeSet<String>,
    /// The control that opened it, for the keyboard once it closes.
    return_focus: Option<String>,
    /// When the models, or why there are none, first stood here. A key that
    /// was on its way to something else then does nothing.
    settled: Cell<Option<Instant>>,
    buttons: RefCell<BTreeMap<String, Bound>>,
}

impl Opened {
    /// The control that takes the keyboard once the dialog closes.
    pub(super) fn return_focus(&self) -> Option<String> {
        self.return_focus.clone()
    }

    fn view(&self, s: &App) -> View {
        source::shown(s, self.picked.as_deref(), self.asks.as_deref())
    }

    /// The button keyed `key` as it is drawn now, for `act`.
    fn bind(&self, s: &App, key: &str, act: &Act) -> Rc<Painted<Action>> {
        let mut buttons = self.buttons.borrow_mut();
        let Bound { last, revision } = buttons.entry(key.to_owned()).or_default();
        Painted::bind(last, revision, Action::new(s, self.opening, act), "act")
    }

    /// The button keyed `key`, if it is in sight.
    fn drawn(&self, key: &str) -> Option<Rc<Painted<Action>>> {
        self.buttons.borrow().get(key)?.last.upgrade()
    }
}

/// Opens the dialog over the window `tx` runs in, for a press on the control
/// keyed `from`. A form open there stays under it.
pub(crate) fn open(s: &mut App, from: &str, tx: &mut Tx) {
    open_at(s, from, None, tx);
}

/// A shortcut in the model picker only highlights the intended download.
/// Its size and confirmation still belong to this dialog.
pub(crate) fn open_at(s: &mut App, from: &str, picked: Option<String>, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    source::opening(s);
    let dialog = Dialog::SpeechModel(Box::new(Opened {
        opening: super::next_opening(),
        picked,
        return_focus: Some(from.to_owned()),
        ..Opened::default()
    }));
    if s.windows.get(window).dialog.is_some() {
        s.cover_with_reader(window, dialog, Some(from.to_owned()));
    } else {
        s.open_dialog(window, dialog);
    }
    tx.instant();
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::SpeechModel(opened)) => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::SpeechModel(opened)) => Some(opened),
        _ => None,
    }
}

/// Marks the model `id`. An open question about removing one goes.
fn pick(s: &mut App, id: &str, tx: &mut Tx) {
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.picked = Some(id.to_owned());
        opened.asks = None;
    }
    tx.instant();
}

/// Asks before the model `id` is removed.
fn ask(s: &mut App, id: &str, tx: &mut Tx) {
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.asks = Some(id.to_owned());
    }
    // On the dialog itself and on no button, so that a Return meant for the
    // menu removes nothing.
    crate::ui::focus(tx, SURFACE);
    tx.instant();
}

/// Takes the question away and gives the keyboard back to the menu it came
/// from.
fn keep(s: &mut App, tx: &mut Tx) {
    let asked = opened_mut(s, tx.window_key()).and_then(|opened| opened.asks.take());
    if let Some(id) = asked {
        crate::ui::focus(tx, more_key(&id));
    }
    tx.instant();
}

/// A press on the button keyed `key`, drawn as `drawn`. It does what the
/// button said when it was last in sight, or nothing where the dialog doesn't
/// offer exactly that any more.
fn press(s: &mut App, key: &str, drawn: &Painted<Action>, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let now = crate::gate::now(s);
    let act = drawn.action.act.clone();
    let stands = !tx.key_repeat()
        && drawn.painted()
        && opened(s, window).is_some_and(|opened| {
            let settled = opened.settled.get();
            settled.is_some_and(|at| now.saturating_duration_since(at) >= DWELL)
                && opened.opening == drawn.action.opening
                && opened.view(s).offers(&act)
        });
    if !stands {
        return;
    }
    if drawn.action != Action::new(s, drawn.action.opening, &act) {
        source::want_choice(s);
        return;
    }
    if let Some(operation) = act.operation()
        && !s.allows(key, &operation, tx)
    {
        return;
    }
    match act {
        Act::Download { id, chooses, .. } => {
            let fresh = alfonso_core::wire::outbox::new_id;
            if source::send(s, &id, |models| models.download(&id, fresh)) && chooses {
                source::choose(s, window, drawn.action.opening, &id);
            }
            pick(s, &id, tx);
        }
        Act::Choose { id } => {
            source::choose(s, window, drawn.action.opening, &id);
            pick(s, &id, tx);
        }
        Act::Stop { id, .. } => {
            source::send(s, &id, |models| models.stop(&id));
        }
        Act::Remove { id, .. } => {
            source::send(s, &id, |models| models.remove(&id));
            if let Some(opened) = opened_mut(s, window) {
                opened.asks = None;
            }
        }
        Act::Look => source::look_again(s),
    }
    // The button that was pressed is gone, so the dialog holds the keyboard.
    crate::ui::focus(tx, SURFACE);
    tx.instant();
}

/// The keys while the dialog itself or one of its models has the keyboard. On
/// a button they are the button's own.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window).filter(|_| ev.mods == Mods::default()) else {
        return false;
    };
    let surface = tx.focused() == Some(SURFACE);
    if opened.asks.is_some() {
        // Return on the dialog itself was meant for what stood here before, so
        // it only takes the question away, as it does with every question.
        let leaves = ev.key == Key::Escape || surface && ev.key == Key::Enter;
        if leaves && !tx.key_repeat() {
            keep(s, tx);
        }
        return leaves;
    }
    let view = opened.view(s);
    let on_a_model = |id: &str| tx.focused() == Some(row_key(id).as_str());
    let Some(marked) = view.marked() else {
        return surface && ev.key == Key::Enter && press_main(s, window, &view, tx);
    };
    if !surface && !view.rows().iter().any(|row| on_a_model(&row.id)) {
        return false;
    }
    match ev.key {
        Key::Down | Key::Up => {
            let next = view.beside(ev.key == Key::Down);
            let id = next.unwrap_or(&marked.id).to_owned();
            pick(s, &id, tx);
            crate::ui::focus(tx, row_key(&id));
            true
        }
        Key::Enter => press_main(s, window, &view, tx),
        _ => false,
    }
}

/// Return: presses the marked model's button, wherever it stands. Whether
/// there is one.
fn press_main(s: &mut App, window: WindowId, view: &View, tx: &mut Tx) -> bool {
    let Some(act) = view.on_return() else {
        return false;
    };
    let key = match (&view.main, view.marked()) {
        (None, Some(row)) => again_key(&row.id),
        _ => MAIN.to_owned(),
    };
    let drawn = opened(s, window).and_then(|opened| opened.drawn(&key));
    if let Some(drawn) = drawn.filter(|drawn| drawn.action.act == *act) {
        press(s, &key, &drawn, tx);
    }
    true
}

pub(super) fn draw(s: &InWindow, opened: &Opened, window: f32) -> Frame {
    let p = &s.palette;
    let view = opened.view(s);
    if opened.settled.get().is_none() && !matches!(view.body, Body::Reading { .. }) {
        opened.settled.set(Some(crate::gate::now(s)));
    }
    let width = WIDTH.min((window - 2. * MARGIN).max(0.));
    let body = match &view.body {
        // What isn't said yet has its room, too.
        Body::Reading { slow } => col()
            .w_full()
            .h(AWAITED)
            .children(slow.then(|| paragraph(rules::READING, p.ink_3).role("status"))),
        Body::Unread => col()
            .w_full()
            .child(paragraph(rules::UNREAD, p.ink_2).role("status")),
        Body::Nothing(lines) => {
            let first = lines.first().map(|line| paragraph(line, p.ink));
            col()
                .w_full()
                .gap(S8)
                .children(first)
                .children(lines.iter().skip(1).map(|line| paragraph(line, p.ink_2)))
        }
        Body::Models(rows) => list(s, opened, rows, width),
    };
    let mut head = Head::new(s, rules::TITLE);
    head.subtitle = Some(rules::ABOUT.into());
    Frame {
        width: WIDTH,
        label: rules::TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head,
        body: col().w_full().min_w(0.).padding(S16).child(body),
        foot: foot(s, opened, &view),
    }
}

fn paragraph(words: &str, ink: Color) -> El {
    text(words.to_owned())
        .font(BODY)
        .color(ink)
        .w_full()
        .min_w(0.)
        .wrap()
}

fn foot(s: &InWindow, opened: &Opened, view: &View) -> Foot {
    let mut foot = Foot::new([]);
    // Escape does what the first button does, which says it.
    foot.hide_escape_hint();
    if let Some(question) = &view.question {
        foot.over = Some(asked(s, question));
        foot.actions = vec![
            leaves(s, CANCEL, rules::CANCEL, keep),
            acts(
                s,
                opened,
                REMOVE,
                rules::REMOVE,
                Weight::Danger,
                &question.act,
            ),
        ];
        return foot;
    }
    foot.note = if source::saving(s) {
        Some("Saving the choice…".into())
    } else if source::choice_failure(s) {
        Some("Couldn’t confirm the choice. Check Voice and Media settings.".into())
    } else {
        view.note.map(str::to_owned)
    };
    foot.actions = vec![leaves(s, CLOSE, view.leave, super::close_pressed)];
    foot.actions.extend(
        view.main
            .as_ref()
            .map(|(label, act)| acts(s, opened, MAIN, label, Weight::Primary, act)),
    );
    foot
}

fn asked(s: &App, question: &Question) -> El {
    let p = &s.palette;
    col()
        .key(QUESTION)
        .role("status")
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(paragraph(&question.title, p.ink).font(NAME))
        .children((!question.words.is_empty()).then(|| paragraph(&question.words, p.ink_2)))
}

/// A button of the foot that changes nothing.
fn leaves(s: &App, key: &'static str, label: &str, press: fn(&mut App, &mut Tx)) -> FootAction {
    foot_action(s, key, label, Weight::Plain).bind(|control| {
        crate::ui::pressable(
            control
                .focusable(true)
                .keyboard_focus_only()
                .cursor(Cursor::Pointer)
                .tab_index(BODY_TAB),
            press,
        )
    })
}

/// A button of the foot that does `act`.
fn acts(
    s: &App,
    opened: &Opened,
    key: &'static str,
    label: &str,
    weight: Weight,
    act: &Act,
) -> FootAction {
    foot_action(s, key, label, weight)
        .bind(|control| bound(s, opened, control, key.to_owned(), act))
}

/// `control` as the button that does `act`. Its parent is another one for each
/// thing it does: a press that began on what stood here before then ends on
/// nothing.
fn bound(s: &App, opened: &Opened, control: El, key: String, act: &Act) -> El {
    let drawn = opened.bind(s, &key, act);
    let parent = format!("{key}-{}-{}", opened.opening, drawn.revision);
    let control = control
        .drawn_rect_into(&drawn.rect)
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .tab_index(BODY_TAB)
        .press_on_return()
        .on_press(move |s: &mut App, tx: &mut Tx| press(s, &key, &drawn, tx));
    row().key(parent).shrink_by(0.).child(control)
}

/// A small button at the end of a model's row. One without an `act` keeps its
/// place while it can't be pressed.
fn small(s: &App, opened: &Opened, key: String, label: &str, act: Option<&Act>) -> El {
    let enabled = act.is_some();
    let button = action::button(&s.palette, label, Weight::Plain, Size::Compact, enabled);
    match act {
        Some(act) => bound(s, opened, button.key(key.clone()), key, act),
        None => row().shrink_by(0.).child(button.key(key)),
    }
}

fn list(s: &InWindow, opened: &Opened, rows: &[Row], width: f32) -> El {
    let p = &s.palette;
    // What is left for the words of a model: its row's room and the columns of
    // its mark and its menu are gone.
    let room = width - 2. * (S16 + RULE + S12) - (MARK + S10) - (S10 + MORE_SIDE);
    col()
        .key(MODELS)
        .role("radiogroup")
        .label(rules::TITLE)
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CARD)
        .fill(p.raised)
        .border(RULE, p.rule_2)
        .border_layout()
        // Cut to the inside of the line round the list, which the rows' own
        // colour would else cover at the corners.
        .child(
            col()
                .w_full()
                .min_w(0.)
                .clip_rounded(RADIUS_CARD - RULE)
                .children(
                    rows.iter()
                        .enumerate()
                        .map(|(at, row)| model(s, opened, row, at > 0, room)),
                ),
        )
}

/// One model: what picks it, and under that what belongs to it.
fn model(s: &InWindow, opened: &Opened, model: &Row, ruled: bool, room: f32) -> El {
    let p = &s.palette;
    let under = [
        (!model.languages.is_empty()).then(|| languages(s, opened, model, room)),
        model.download.as_ref().map(|runs| {
            col()
                .w_full()
                .min_w(0.)
                .pt(S8)
                .gap(S8)
                .child(super::setup::draw::bar(p, runs.share, BAR))
                .child(line(
                    &runs.says,
                    if runs.warns { p.page_warning } else { p.ink_3 },
                    Some(small(
                        s,
                        opened,
                        stop_key(&model.id),
                        rules::STOP,
                        runs.stop.as_ref(),
                    )),
                ))
        }),
        model.says.as_ref().map(|says| {
            let button = says
                .button
                .as_ref()
                .map(|(label, act)| small(s, opened, again_key(&model.id), label, Some(act)));
            let ink = if says.warns { p.page_warning } else { p.ink_2 };
            line(&says.words, ink, button).pt(S4)
        }),
    ];
    let separator = if ruled { RULE } else { 0. };
    let card = row()
        .key(format!("{}-card", row_key(&model.id)))
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S10)
        .px(S12)
        .py(S12)
        .fill(if model.marked { p.sheet_2 } else { p.raised })
        .border_sides([separator, 0., 0., 0.], p.rule)
        .border_layout()
        .child(choice(model, separator))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .child(words(s, model))
                .child(
                    col()
                        .w_full()
                        .min_w(0.)
                        .pl(MARK + S10)
                        .gap(S2)
                        .children(under.into_iter().flatten()),
                ),
        )
        .child(more(s, model));
    if !model.runs {
        return card;
    }
    // A press on the row's edge marks it, too.
    let id = model.id.clone();
    card.cursor(Cursor::Pointer)
        .hover(p.sheet_2)
        .on_press(move |s: &mut App, tx: &mut Tx| pick(s, &id, tx))
}

/// What picks a model, by the keyboard and for a screen reader. It lies under
/// the whole row and draws nothing itself, so the keyboard's ring goes round
/// the row, while its buttons stay controls of their own.
fn choice(model: &Row, separator: f32) -> El {
    let reason = model
        .says
        .as_ref()
        .filter(|_| !model.runs)
        .map(|says| says.words.as_str());
    let spoken = [
        Some(model.name.as_str()),
        Some(model.state.as_str()),
        model.note.as_deref(),
        reason,
    ];
    let spoken: Vec<&str> = spoken.into_iter().flatten().collect();
    let control = el()
        .key(row_key(&model.id))
        .role("radio")
        .label(spoken.sentences())
        .checked(model.marked)
        .disabled(!model.runs)
        .focusable(model.runs)
        .keyboard_focus_only()
        // Tab stops at the marked model alone, as in every group of choices,
        // so Return is always about the model that has the keyboard.
        .tab_index(if model.marked { BODY_TAB } else { -1 })
        .radius(RADIUS_CONTROL)
        // The whole card accepts a press. Rune measures the inset from
        // inside the border, but the separator is part of the target too.
        .pin(Some(0.), Some(-separator), Some(0.), Some(0.));
    if !model.runs {
        return control.cursor(Cursor::Default);
    }
    let id = model.id.clone();
    control
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| pick(s, &id, tx))
}

/// A model's mark, name, state and note.
fn words(s: &InWindow, model: &Row) -> El {
    let p = &s.palette;
    let (name_ink, note_ink) = if model.runs {
        (p.ink, p.page_note)
    } else {
        (p.ink_3, p.ink_3)
    };
    // A download's words change every second, which nobody wants read out.
    let counts = model
        .download
        .as_ref()
        .is_some_and(|runs| runs.share > 0. && runs.share < 1.);
    let state = text(model.state.clone())
        .font(SMALL)
        .color(p.ink_2)
        .nowrap()
        .shrink_by(0.);
    let state = if counts || model.state.is_empty() {
        state.a11y_hidden()
    } else {
        state.role("status")
    };
    let name = row()
        .w_full()
        .min_w(0.)
        .items_baseline()
        .gap(S10)
        .child(
            text(model.name.clone())
                .font(NAME)
                .color(name_ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .child(state);
    let note = model.note.as_ref().map(|note| {
        text(note.clone())
            .font(SMALL)
            .color(note_ink)
            .w_full()
            .min_w(0.)
            .wrap_anywhere()
            .a11y_hidden()
    });
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S10)
        .child(level_with(
            round_mark(p, model.marked, model.runs),
            NAME_LINE,
        ))
        .child(col().grow(1.).min_w(0.).shrink().child(name).children(note))
}

/// Words that wrap, with a small button beside them on their baseline.
fn line(words: &str, ink: Color, button: Option<El>) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_baseline()
        .gap(S10)
        .child(
            text(words.to_owned())
                .font(SMALL)
                .color(ink)
                .role("status")
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap(),
        )
        .children(button)
}

/// What a model understands, on two lines at most until the rest is opened.
/// Each name is an element of its own, so that the button that opens the rest
/// stands right after the last one.
fn languages(s: &InWindow, opened: &Opened, model: &Row, room: f32) -> El {
    let p = &s.palette;
    let measure = |words: &str| rune::text::measure(words, &[], SMALL, None).0;
    let space = measure("a a") - measure("aa");
    let names = &model.languages;
    // Every word brings the space after it, the last one of a line too.
    let fits = rules::names_in_sight(names, space, room - space, measure);
    let all = opened.all_languages.contains(&model.id);
    let shown = if all { names.len() } else { fits };
    let ink = if model.runs { p.page_note } else { p.ink_3 };
    let words = rules::pieces(names, shown).into_iter().map(|piece| {
        text(piece)
            .font(SMALL)
            .color(ink)
            .nowrap()
            .pr(space)
            .a11y_hidden()
    });
    let folds = fits < names.len();
    let button = folds.then(|| {
        let label = if all {
            rules::FEWER.to_owned()
        } else {
            rules::and_more(names.len() - shown)
        };
        let id = model.id.clone();
        crate::ui::pressable(
            row()
                .key(languages_key(&model.id))
                .role("button")
                .label(label.clone())
                .expanded(all)
                .focusable(true)
                .keyboard_focus_only()
                .tab_index(BODY_TAB)
                .cursor(Cursor::Pointer)
                .child(
                    text(label)
                        .font(SMALL)
                        .color(p.link_ink)
                        .nowrap()
                        .a11y_hidden(),
                ),
            move |s: &mut App, tx: &mut Tx| {
                if let Some(opened) = opened_mut(s, tx.window_key())
                    && !opened.all_languages.remove(&id)
                {
                    opened.all_languages.insert(id.clone());
                }
                tx.instant();
            },
        )
    });
    row()
        .role("group")
        .label(rules::pieces(names, names.len()).join(" "))
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .children(words)
        .children(button)
}

/// The "…" of a model that can be removed, or its room.
fn more(s: &InWindow, model: &Row) -> El {
    let space = el().size(MORE_SIDE, MORE_SIDE).shrink_by(0.);
    if !model.remove {
        return space;
    }
    let p = &s.palette;
    let key = more_key(&model.id);
    let open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    let id = model.id.clone();
    let button = row()
        .key(key.clone())
        .role("button")
        .label(format!("More for {}", model.name))
        .size(MORE_SIDE, MORE_SIDE)
        .shrink_by(0.)
        .center()
        .radius(RADIUS_CONTROL)
        .hover(p.sheet_3)
        .focusable(true)
        .keyboard_focus_only()
        .tab_index(BODY_TAB)
        .cursor(Cursor::Pointer)
        .has_popup(HasPopup::Menu)
        .child(icon(&icons::ELLIPSIS, MORE_ICON, p.ink_2).a11y_hidden());
    let button = menu::trigger(
        crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
            let asked = id.clone();
            let remove = Item::action(rules::REMOVE_MORE, move |s, tx| ask(s, &asked, tx));
            menu::Opened::new(key.clone(), "Speech model", vec![remove]).show(s, tx);
        }),
        open,
    );
    // Level with the name and the state beside it.
    level_with(button, NAME_LINE)
}
