//! The preview itself: Compare and its picker, Sample setup…, a picker
//! over each side and the two sides' instructions, the lines only one side
//! has marked, the note under them, and Done. Against a named Fonso it is
//! one preview, not a pair.

use alfonso_core::panes::persona_authoring::{OpeningToken, ShownPreview, Side};
use alfonso_core::panes::persona_template::preview::{
    ALONE, COMPARE, DONE, FAILED, LEFT, NOT_CONNECTED, NOTE, NOTHING_TO_COMPARE, PREVIEW_AGAIN,
    Pair, RIGHT, SAMPLE_SETUP_BUTTON, Subject, WAITING, lines_only_in, subjects,
};
use alfonso_core::wire::persona_authoring::preview::Preview;
use rune::{El, ScrollSpec, Span, TextStyle, Tx, col, row};

use super::{
    BODY, BUTTON_MAX, MenuItem, Opened, View, ask, dialog_mut, editor_of, editor_under, key, own,
    picker, show_menu, words,
};
use crate::dialog::{BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::RADIUS_CONTROL;
use crate::ui::{REGULAR, SEMIBOLD};

/// The dialog's width: 862 points, and the 24 points a dialog standing over
/// another gives up on each side (`dialog::stack`).
pub(super) const WIDTH: f32 = 910.;
/// The body's insets and the room above its first row.
const INSET: f32 = 21.;
const BODY_ABOVE: f32 = 21.5;
const BODY_BELOW: f32 = 10.;
/// Compare's label and the picker beside it.
const LABEL_SIZE: f32 = 13.;
const LABEL: TextStyle = TextStyle::new(LABEL_SIZE, SEMIBOLD).lh(17.);
const LABEL_ROOM: f32 = 85.;
const COMPARE_WIDTH: f32 = 216.;
/// The two sides: the room above their pickers, between the two, and
/// above the instructions.
const SIDES_ABOVE: f32 = 20.5;
const SIDES_GAP: f32 = 20.;
const BOX_ABOVE: f32 = 10.;
/// A side's instructions: the box's height and the room inside its edge,
/// and the words, as the instructions' field writes them.
const BOX_HEIGHT: f32 = 215.;
const BOX_INSET_X: f32 = 12.;
const BOX_INSET_Y: f32 = 13.;
const TEXT_SIZE: f32 = 14.;
const TEXT: TextStyle = TextStyle::new(TEXT_SIZE, REGULAR).lh(21.);
/// The note under the sides.
const NOTE_ABOVE: f32 = 14.;
const NOTE_SIZE: f32 = 12.5;
const NOTE_STYLE: TextStyle = TextStyle::new(NOTE_SIZE, REGULAR).lh(16.);
/// The room around a marked line's wash.
const MARK_RADIUS: f32 = 2.;

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let (token, serial) = (opened.token, opened.serial);
    let editor = editor_under(s, token);
    let own = editor.map_or(&[][..], |editor| own(&editor.options));
    let window = s.id();
    let compares = opened.setup.as_ref().is_some_and(|setup| setup.compares());
    let compare_words = match (&opened.pair, compares) {
        (_, false) if opened.setup.is_none() => String::new(),
        (_, false) => ALONE.to_owned(),
        (Some(pair), true) => pair.subject().words(),
        (None, true) => NOTHING_TO_COMPARE.to_owned(),
    };
    let compare = if compares {
        picker(
            s,
            key(serial, "compare"),
            COMPARE,
            &compare_words,
            move |s: &mut App, tx: &mut Tx| open_compare(s, window, token, serial, tx),
        )
        .w(COMPARE_WIDTH)
        .min_w(0.)
        .shrink()
    } else {
        words(compare_words, BODY, p.ink_3)
            .min_w(0.)
            .shrink()
            .truncate()
    };
    let sample = action::button(
        p,
        SAMPLE_SETUP_BUTTON,
        Weight::Plain,
        Size::Form,
        opened.setup.is_some(),
    )
    .key(key(serial, "sample-setup"))
    .tab_index(BODY_TAB);
    let sample = if opened.setup.is_some() {
        crate::ui::pressable(sample, move |s: &mut App, _: &mut Tx| {
            open_settings(s, window, token, serial)
        })
    } else {
        sample
    };
    let head = row()
        .w_full()
        .min_w(0.)
        .center_y()
        .justify_between()
        .gap(SIDES_GAP)
        .child(
            row()
                .min_w(0.)
                .shrink()
                .center_y()
                .child(
                    row()
                        .w(LABEL_ROOM)
                        .child(words(COMPARE, LABEL, p.ink).a11y_hidden()),
                )
                .child(compare),
        )
        .child(sample);
    let shown = editor.and_then(|editor| editor.opening.shown_preview());
    let sides = match (&opened.pair, compares) {
        (Some(pair), true) => {
            let [left, right] = side_texts(opened, shown);
            row()
                .w_full()
                .min_w(0.)
                .pt(SIDES_ABOVE)
                .gap(SIDES_GAP)
                .child(side(s, opened, pair, Side::Left, own, left))
                .child(side(s, opened, pair, Side::Right, own, right))
        }
        _ => {
            let text = single_text(opened, shown);
            row()
                .w_full()
                .min_w(0.)
                .pt(SIDES_ABOVE)
                .child(instructions(s, serial, "single", COMPARE, text))
        }
    };
    let show_again = matches!(
        opened.said,
        Some(NOT_CONNECTED | super::OUTDATED | super::BLOCKED)
    ) || failed(shown);
    let again = show_again.then(|| {
        let button = action::button(p, PREVIEW_AGAIN, Weight::Plain, Size::Form, true)
            .key(key(serial, "again"))
            .tab_index(BODY_TAB);
        row().pt(NOTE_ABOVE).child(crate::ui::pressable(
            button,
            move |s: &mut App, _: &mut Tx| again(s, window, token, serial),
        ))
    });
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions.push(done_button(s, serial));
    Frame {
        width: WIDTH,
        label: opened.title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head: Head::new(s, opened.title.clone()),
        body: col()
            .key(key(serial, "preview"))
            .w_full()
            .min_w(0.)
            .px(INSET)
            .pt(BODY_ABOVE)
            .pb(BODY_BELOW)
            .child(head)
            .child(sides)
            .children(again)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .pt(NOTE_ABOVE)
                    .child(words(NOTE, NOTE_STYLE, p.ink_3).min_w(0.).shrink().wrap()),
            ),
        foot,
    }
}

/// What one box shows: the instructions with the lines to mark, or a
/// sentence in their place.
enum Shown<'a> {
    Instructions(&'a str, Vec<std::ops::Range<usize>>),
    Said(&'static str),
}

/// Whether what shows failed to come back.
fn failed(shown: Option<&ShownPreview>) -> bool {
    match shown {
        Some(ShownPreview::Single(read)) => read.is_err(),
        Some(ShownPreview::Pair(pair)) => pair.left().is_err() || pair.right().is_err(),
        None => false,
    }
}

/// A side's answer as one box shows it.
fn read_words<E>(read: &Result<Preview, E>) -> Shown<'_> {
    match read.as_ref().ok().and_then(Preview::instructions) {
        Some(instructions) => Shown::Instructions(instructions, Vec::new()),
        None => Shown::Said(FAILED),
    }
}

/// What each side of the pair shows: both previews with the lines only
/// one has marked, when they may be set side by side; else each side's
/// own answer.
fn side_texts<'a>(opened: &Opened, shown: Option<&'a ShownPreview>) -> [Shown<'a>; 2] {
    if let Some(said) = opened.said {
        return [Shown::Said(said), Shown::Said(said)];
    }
    match shown {
        Some(ShownPreview::Pair(pair)) => match pair.compared() {
            Ok((left, right)) => {
                let (left, right) = (
                    left.instructions().unwrap_or_default(),
                    right.instructions().unwrap_or_default(),
                );
                [
                    Shown::Instructions(left, lines_only_in(left, right)),
                    Shown::Instructions(right, lines_only_in(right, left)),
                ]
            }
            Err(_) => [read_words(pair.left()), read_words(pair.right())],
        },
        _ => [Shown::Said(WAITING), Shown::Said(WAITING)],
    }
}

/// What the one preview shows.
fn single_text<'a>(opened: &Opened, shown: Option<&'a ShownPreview>) -> Shown<'a> {
    if let Some(said) = opened.said {
        return Shown::Said(said);
    }
    match shown {
        Some(ShownPreview::Single(read)) => read_words(read.as_ref()),
        _ => Shown::Said(WAITING),
    }
}

/// One side: its picker over its instructions.
fn side(
    s: &InWindow,
    opened: &Opened,
    pair: &Pair,
    side: Side,
    own: &[alfonso_core::wire::persona_authoring::OptionDef],
    shown: Shown<'_>,
) -> El {
    let (token, serial, window) = (opened.token, opened.serial, s.id());
    let (control, label) = match side {
        Side::Left => ("left", LEFT),
        Side::Right => ("right", RIGHT),
    };
    let picked = pair.words(side, own);
    col()
        .w_full()
        .min_w(0.)
        .shrink()
        .child(picker(
            s,
            key(serial, control),
            label,
            &picked,
            move |s: &mut App, tx: &mut Tx| open_side(s, window, token, serial, side, tx),
        ))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .pt(BOX_ABOVE)
                .child(instructions(s, serial, control, &picked, shown)),
        )
}

/// A box of instructions, scrolling when they are longer than it, with the
/// lines to mark washed as added text is.
fn instructions(s: &InWindow, serial: u64, control: &str, label: &str, shown: Shown<'_>) -> El {
    let p = &s.palette;
    let text_key = key(serial, &format!("{control}-text"));
    let content = match shown {
        Shown::Instructions(text, marked) => {
            let marks = marked
                .into_iter()
                .map(|range| Span::new(range.start, range.end).bg(p.diff_added.0, MARK_RADIUS))
                .collect::<Vec<_>>();
            words(text, TEXT, p.ink)
                .key(text_key)
                .spans(marks)
                .w_full()
                .min_w(0.)
                .wrap()
        }
        Shown::Said(said) => words(said, TEXT, p.ink_3)
            .key(text_key)
            .w_full()
            .min_w(0.)
            .wrap(),
    };
    col()
        .key(key(serial, &format!("{control}-instructions")))
        .w_full()
        .min_w(0.)
        .h(BOX_HEIGHT)
        .px(BOX_INSET_X)
        .py(BOX_INSET_Y)
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .scroll(ScrollSpec::default())
        .focusable(true)
        .tab_index(BODY_TAB)
        .focus_visible_within_ring(2., 0., p.control_ring)
        .role("document")
        .label(format!("{label}, instructions"))
        .child(content)
}

/// Done: closes the preview.
fn done_button(s: &InWindow, serial: u64) -> FootAction {
    let p = &s.palette;
    let (_, width) = action::draw(p, DONE, Weight::Plain, Size::Form, None, BUTTON_MAX);
    FootAction::fixed(
        crate::ui::pressable(
            action::button(p, DONE, Weight::Plain, Size::Form, true)
                .key(key(serial, "done"))
                .tab_index(BODY_TAB),
            crate::dialog::close_pressed,
        ),
        width,
    )
}

// --- What the presses do ----------------------------------------------------------

/// These controls belong to the comparison, not the settings form that
/// may have replaced it in the same preview opening.
fn comparison(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
) -> Option<&mut Opened> {
    dialog_mut(s, window, token, serial).filter(|opened| matches!(opened.view, View::Preview))
}

/// Opens Compare's menu: what preview `serial` may compare.
fn open_compare(s: &mut App, window: WindowId, token: OpeningToken, serial: u64, tx: &mut Tx) {
    let Some(opened) = comparison(s, window, token, serial) else {
        return;
    };
    let Some(setup) = opened.setup.clone().filter(|setup| setup.compares()) else {
        return;
    };
    let keys = opened.keys.clone();
    let current = opened.pair.as_ref().map(|pair| pair.subject().clone());
    let Some(editor) = editor_of(s, window, token) else {
        return;
    };
    let items: Vec<MenuItem> = subjects(own(&editor.options), keys.as_ref(), &setup.sample)
        .into_iter()
        .map(|subject| {
            let checked = current.as_ref() == Some(&subject);
            let words = subject.words();
            let act: Box<dyn Fn(&mut App)> = Box::new(move |s: &mut App| {
                pick_subject(s, window, token, serial, subject.clone())
            });
            (words, checked, act)
        })
        .collect();
    show_menu(s, tx, key(serial, "compare"), COMPARE, items);
}

/// Compares `subject` in preview `serial`, from its first values, and asks
/// again.
fn pick_subject(s: &mut App, window: WindowId, token: OpeningToken, serial: u64, subject: Subject) {
    let Some(editor) = editor_of(s, window, token) else {
        return;
    };
    let Some(pair) = Pair::first(subject, own(&editor.options)) else {
        return;
    };
    let Some(opened) = comparison(s, window, token, serial) else {
        return;
    };
    if !opened.setup.as_ref().is_some_and(|setup| setup.compares())
        || opened.pair.as_ref() == Some(&pair)
    {
        return;
    }
    opened.pair = Some(pair);
    ask(s, window, token, serial);
}

/// Opens `side`'s menu in preview `serial`: the values that side may take.
fn open_side(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    side: Side,
    tx: &mut Tx,
) {
    let Some(pair) = comparison(s, window, token, serial).and_then(|opened| opened.pair.clone())
    else {
        return;
    };
    let Some(editor) = editor_of(s, window, token) else {
        return;
    };
    let held = pair.value(side).map(str::to_owned);
    let items: Vec<MenuItem> = pair
        .choices(side, own(&editor.options))
        .into_iter()
        .map(|choice| {
            let checked = choice.value == held;
            let value = choice.value;
            let act: Box<dyn Fn(&mut App)> = Box::new(move |s: &mut App| {
                pick_side(s, window, token, serial, side, value.clone())
            });
            (choice.words, checked, act)
        })
        .collect();
    let (control, label) = match side {
        Side::Left => ("left", LEFT),
        Side::Right => ("right", RIGHT),
    };
    show_menu(s, tx, key(serial, control), label, items);
}

/// Sets `side` of preview `serial` to `value`, and asks again.
fn pick_side(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    side: Side,
    value: Option<String>,
) {
    let Some(editor) = editor_of(s, window, token) else {
        return;
    };
    let options = own(&editor.options).to_vec();
    let Some(opened) = comparison(s, window, token, serial) else {
        return;
    };
    let Some(pair) = opened.pair.as_mut() else {
        return;
    };
    if pair.pick(side, value, &options) {
        ask(s, window, token, serial);
    }
}

/// Sample setup…: Preview settings, on what preview `serial` renders
/// against now.
fn open_settings(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) {
    if let Some(opened) = comparison(s, window, token, serial)
        && let Some(setup) = &opened.setup
    {
        opened.view = View::Settings(Box::new(setup.clone()));
    }
}

/// Preview again: asks once more for what preview `serial` is set to. A
/// preview only reads, so asking again sends nothing that changes.
fn again(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) {
    if comparison(s, window, token, serial).is_some() {
        ask(s, window, token, serial);
    }
}

// --- Presses as they would arrive from what was drawn, for tests -------------------

#[cfg(test)]
pub(super) fn pick_subject_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    subject: Subject,
) {
    pick_subject(s, window, token, serial, subject);
}

#[cfg(test)]
pub(super) fn pick_side_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    side: Side,
    value: Option<String>,
) {
    pick_side(s, window, token, serial, side, value);
}

#[cfg(test)]
pub(super) fn open_settings_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
) {
    open_settings(s, window, token, serial);
}

#[cfg(test)]
pub(super) fn again_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) {
    again(s, window, token, serial);
}

#[cfg(test)]
pub(super) fn open_compare_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    tx: &mut Tx,
) {
    open_compare(s, window, token, serial, tx);
}
