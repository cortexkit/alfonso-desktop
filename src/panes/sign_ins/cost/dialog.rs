//! "Cost of …": the dialog that changes how a saved API key's usage is
//! charged, drawn from the coordinator's words for its opening
//! ([`alfonso_core::sign_ins::cost::face`]). The three ways a key can be
//! charged are radio rows; Pay per use, once picked, opens its monthly free
//! allowance under it. A draw only reads: every press goes to `edit`.

use alfonso_core::sign_ins::cost::Choice;
use alfonso_core::sign_ins::cost::face::{self, AmountNote, Face};
use alfonso_core::wire::connectors::cost::Unit;
use rune::{Cursor, El, Key, KeyEvent, Mods, Tx, col, el, row, text, text_input};

use super::edit::{self, Opened, Phase, Pick, SAVE, SaveButton};
use crate::dialog::{BODY_TAB, Foot, FootAction, Frame, Ground, Head, foot_action};
use crate::icons;
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Painted, Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, CONTROL_REGULAR, RADIUS_CARD, RADIUS_CHIP, RADIUS_CONTROL, S6, S12, S16, TEXT, TITLE,
    TOOL_CHOICE,
};

/// The dialog's width.
const WIDTH: f32 = 506.;
/// A row's room above and below its words, and between its mark and them.
const ROW_Y: f32 = 9.;
const ROW_GAP: f32 = 9.;
/// The round mark beside each choice, the ring a chosen one keeps, and how
/// far it stands below the row's top to sit on the title's first line.
const MARK: f32 = 15.;
const MARK_RING: f32 = 4.5;
const MARK_TOP: f32 = 2.;
const MARK_RADIUS: f32 = MARK / 2.;
/// The light centre a chosen mark's ring leaves.
const DOT: f32 = MARK - 2. * MARK_RING;
const DOT_RADIUS: f32 = MARK_RADIUS - MARK_RING;
/// A title's and a description's line heights.
const TITLE_LINE: f32 = 18.;
const NOTE_LINE: f32 = 17.;
/// The allowance under Pay per use: its room at the left, where the
/// choice's words start, and below it.
const EXTRA_LEFT: f32 = 36.;
const EXTRA_BOTTOM: f32 = 11.;
/// The tick box and the room between it and its words.
const CHECK: f32 = 14.;
const CHECK_GLYPH: f32 = 12.;
const CHECK_GAP: f32 = 7.;
/// The amount and unit under the tick box: their room above and below,
/// how far in they stand, where the tick box's words start, and their
/// widths.
const AMOUNT_TOP: f32 = 9.;
const AMOUNT_BOTTOM: f32 = 5.;
const INDENT: f32 = 21.;
const FIELD_WIDTH: f32 = 106.;
const UNIT_WIDTH: f32 = 125.;
const FIELD_X: f32 = 9.;
const CHEVRON: f32 = 13.;
/// The list of choices' corners.
const LIST_RADIUS: f32 = RADIUS_CARD + 1.;
/// The notice's room round its words, and its corners.
const NOTICE_PAD: f32 = 9.;
const NOTICE_RADIUS: f32 = 7.;
/// The room above the sentence saying where the setting applies.
const APPLIES_TOP: f32 = 5.;

pub(crate) const NOTICE: &str = "key-cost-notice";
pub(crate) const CHOICES: &str = "key-cost-choices";
pub(crate) const ALLOWANCE: &str = "key-cost-allowance";
pub(crate) const AMOUNT: &str = "key-cost-amount";
pub(crate) const UNIT: &str = "key-cost-unit";
pub(crate) const AMOUNT_NOTE: &str = "key-cost-amount-note";
pub(crate) const AFTER: &str = "key-cost-after";
pub(crate) const APPLIES: &str = "key-cost-applies";
pub(crate) const CANCEL: &str = "key-cost-cancel";

const PICKS: [Pick; 3] = [Pick::Default, Pick::PayPerUse, Pick::Covered];

/// The radio row for `pick`.
pub(crate) fn choice_key(pick: Pick) -> &'static str {
    match pick {
        Pick::Default => "key-cost-choice-default",
        Pick::PayPerUse => "key-cost-choice-pay",
        Pick::Covered => "key-cost-choice-covered",
    }
}

/// The choices a dialog offers. The question about a key that was just saved
/// has no default to go back to.
fn picks(opened: &Opened) -> &'static [Pick] {
    if opened.asks() { &PICKS[1..] } else { &PICKS }
}

fn words(pick: Pick, opened: &Opened) -> (&'static str, &'static str) {
    let face = &opened.drawn;
    match pick {
        Pick::PayPerUse if opened.asks() => (face::PAY_PER_USE, face::ASKED_PAY_PER_USE),
        Pick::Covered if opened.asks() => (face::COVERED, face::ASKED_COVERED),
        Pick::Default => (face::DEFAULT, face.default_words()),
        Pick::PayPerUse => (face::PAY_PER_USE, face::PAY_PER_USE_WORDS),
        Pick::Covered => (face::COVERED, face::COVERED_WORDS),
    }
}

fn opened<'a>(s: &'a App, tx: &Tx) -> Option<&'a Opened> {
    match s.windows.get(tx.window_key()).dialog.as_ref()? {
        crate::dialog::Dialog::KeyCost(opened) => Some(opened),
        _ => None,
    }
}

/// Up and Down move between the choices, and Space on one picks it, as
/// Return and a press do. Escape is left to the modal, which closes the
/// dialog and sends nothing.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(opened) = opened(s, tx).filter(|opened| opened.phase == Phase::Editing) else {
        return false;
    };
    let picks = picks(opened);
    let focused = tx.focused().map(str::to_owned);
    let Some(at) = picks
        .iter()
        .position(|pick| focused.as_deref() == Some(choice_key(*pick)))
    else {
        return false;
    };
    match &ev.key {
        Key::Text(space) if space == " " => {
            edit::pick(s, picks[at], tx);
            true
        }
        Key::Down if at + 1 < picks.len() => {
            crate::ui::focus(tx, choice_key(picks[at + 1]));
            true
        }
        Key::Up if at > 0 => {
            crate::ui::focus(tx, choice_key(picks[at - 1]));
            true
        }
        _ => false,
    }
}

/// Draws the dialog: the title with Close; a notice once the vault answered
/// or the key changed, or else while the model list is withdrawn; the three
/// choices with the allowance under Pay per use; what saving drops or how an
/// allowance is counted; where the setting applies; and Cancel and Save.
pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let face = &opened.drawn;
    let editing = opened.phase == Phase::Editing;
    let asks = opened.asks();
    let title = if asks {
        face::ASKED_TITLE.to_owned()
    } else {
        face.title.clone()
    };
    let withdrawn = face.withdrawn.filter(|_| !asks);
    let notice = opened.notice.or(withdrawn).map(|words| {
        row()
            .key(NOTICE)
            .role("status")
            .label(words)
            .w_full()
            .min_w(0.)
            .padding(NOTICE_PAD)
            .mb(S12)
            .radius(NOTICE_RADIUS)
            .fill(p.ask_wash)
            .child(
                text(words)
                    .font(BODY)
                    .color(p.page_warning)
                    .min_w(0.)
                    .shrink()
                    .wrap()
                    .a11y_hidden(),
            )
    });
    let after = face
        .removal
        .clone()
        .map(|words| (words, p.page_warning))
        .or_else(|| {
            face.counts_only
                .then(|| (face::COUNTS_ONLY.to_owned(), p.page_note))
        })
        .filter(|_| !asks)
        .map(|(words, ink)| note(words, ink).key(AFTER));
    let intro = opened.company.as_deref().map(|company| {
        text(face::asked(company))
            .font(BODY)
            .color(p.ink_2)
            .w_full()
            .min_w(0.)
            .mb(S12)
            .wrap()
    });
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .children(notice)
        .children(intro)
        // A press drawn for an earlier revision lands on no handler: Rune
        // sends pointer-up to the path pressed, and this parent's name
        // changes with each revision while each control keeps its own.
        .child(
            col()
                .key(format!("key-cost-{}", opened.revision))
                .w_full()
                .min_w(0.)
                .child(choices(s, opened, editing)),
        )
        .children(after)
        .children((!asks).then(|| {
            note(face.applies.clone(), p.page_note)
                .key(APPLIES)
                .mt(APPLIES_TOP)
        }));
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.hide_escape_hint();
    let leave = match (editing, asks) {
        (true, true) => face::NOT_NOW,
        (true, false) => face::CANCEL,
        (false, _) => face::CLOSE,
    };
    foot.actions
        .push(foot_action(s, CANCEL, leave, Weight::Plain).bind(|button| {
            button
                .cursor(Cursor::Pointer)
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(|s: &mut App, tx: &mut Tx| crate::dialog::close(s, tx))
        }));
    if !matches!(opened.phase, Phase::Ended | Phase::Closing) {
        foot.actions.push(save_button(s, opened));
    }
    Frame {
        width: WIDTH,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        // The keyboard starts on the dialog itself, never on Save, so a
        // Return meant for something else saves nothing.
        focus_surface: true,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    }
}

/// Save, dimmed and taking no press until the choice can be saved, and
/// "Saving…" while the vault answers. Its press acts in the revision it
/// was drawn for alone.
fn save_button(s: &InWindow, opened: &Opened) -> FootAction {
    let ready = opened.phase == Phase::Editing && opened.ready;
    let label = if opened.phase == Phase::Saving {
        face::SAVING
    } else {
        face::SAVE
    };
    let mut button = opened.save.borrow_mut();
    let SaveButton { last, revision } = &mut *button;
    let drawn = ready.then(|| Painted::bind(last, revision, opened.revision, SAVE));
    if !ready {
        *last = std::rc::Weak::new();
    }
    let (control, width) = action::draw(&s.palette, label, Weight::Primary, Size::Form, None, 280.);
    let control = control.key(SAVE);
    let control = match drawn {
        Some(drawn) => control
            .drawn_rect_into(&drawn.rect)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .tab_index(BODY_TAB)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| edit::save(s, tx, &drawn)),
        None => control
            .disabled(true)
            .focusable(false)
            .cursor(Cursor::Default)
            .opacity(0.42),
    };
    let opening = Shown::version(&s.window().dialog);
    FootAction::fixed(control, width).for_review(opening, *revision, opened.epoch(), None, ready)
}

/// Words that wrap, set as the dialog's notes are.
fn note(words: impl Into<String>, ink: rune::Color) -> El {
    text(words.into())
        .font(TEXT.lh(NOTE_LINE))
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}

/// The three choices, each a radio row, with the allowance under Pay per
/// use while it is picked.
fn choices(s: &InWindow, opened: &Opened, editing: bool) -> El {
    let p = &s.palette;
    let face = &opened.drawn;
    let chosen = edit::picked(&face.choice);
    let mut list = col()
        .key(CHOICES)
        .role("radiogroup")
        .label(if opened.asks() {
            face::ASKED_TITLE.to_owned()
        } else {
            face.title.clone()
        })
        .w_full()
        .min_w(0.)
        .mb(S12)
        .radius(LIST_RADIUS)
        .clip_rounded(LIST_RADIUS)
        .fill(p.raised)
        .border(1., p.rule_2)
        .border_layout();
    // A rule parts two rows; the allowance belongs to the row above it, so
    // none parts it from the row after.
    let mut after_row = false;
    for &pick in picks(opened) {
        let picked = pick == chosen;
        let words = words(pick, opened);
        list = list.child(choice_row(s, pick, words, picked, after_row, editing));
        after_row = true;
        if picked && pick == Pick::PayPerUse && !opened.asks() {
            list = list.child(allowance(s, opened, editing));
            after_row = false;
        }
    }
    list
}

fn choice_row(
    s: &InWindow,
    pick: Pick,
    (title, words): (&'static str, &'static str),
    picked: bool,
    ruled: bool,
    editing: bool,
) -> El {
    let p = &s.palette;
    let row = row()
        .key(choice_key(pick))
        .role("radio")
        .label(format!("{title}, {words}"))
        .checked(picked)
        .focusable(editing)
        .tab_index(BODY_TAB)
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(ROW_GAP)
        .px(S12)
        .py(ROW_Y)
        .fill(if picked { p.sheet_2 } else { p.raised })
        .border_sides([if ruled { 1. } else { 0. }, 0., 0., 0.], p.rule)
        .border_layout()
        .child(el().pt(MARK_TOP).child(mark(s, picked)).a11y_hidden())
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .a11y_hidden()
                .child(
                    text(title)
                        .font(TITLE.lh(TITLE_LINE))
                        .color(p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(
                    text(words)
                        .font(TEXT.lh(NOTE_LINE))
                        .color(p.page_note)
                        .min_w(0.)
                        .wrap_anywhere(),
                ),
        );
    if editing {
        row.cursor(Cursor::Pointer)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| edit::pick(s, pick, tx))
    } else {
        row
    }
}

/// A choice's round mark: a thick dark ring while it is chosen, an outline
/// otherwise.
fn mark(s: &App, chosen: bool) -> El {
    let p = &s.palette;
    let mark = el().size(MARK, MARK).radius(MARK_RADIUS).center();
    if chosen {
        mark.fill(p.ink)
            .child(el().size(DOT, DOT).radius(DOT_RADIUS).fill(p.raised))
    } else {
        mark.fill(p.raised)
            .border(1., p.control_rule)
            .border_layout()
    }
}

/// The monthly free allowance under Pay per use: its tick box, and while it
/// is ticked the amount, the unit and the line under them.
fn allowance(s: &InWindow, opened: &Opened, editing: bool) -> El {
    let p = &s.palette;
    let face = &opened.drawn;
    let ticked = matches!(face.choice, Choice::PayPerUse(Some(_)));
    let tick = if ticked {
        row()
            .size(CHECK, CHECK)
            .radius(RADIUS_CHIP)
            .fill(p.ink)
            .center()
            .child(icon(&icons::CHECK, CHECK_GLYPH, p.sheet))
    } else {
        row()
            .size(CHECK, CHECK)
            .radius(RADIUS_CHIP)
            .fill(p.raised)
            .border(1., p.control_rule)
            .border_layout()
    };
    let check = row()
        .key(ALLOWANCE)
        .role("checkbox")
        .label(face::ALLOWANCE)
        .checked(ticked)
        .focusable(editing)
        .tab_index(BODY_TAB)
        .center_y()
        .gap(CHECK_GAP)
        .child(tick.a11y_hidden())
        .child(
            text(face::ALLOWANCE)
                .font(TOOL_CHOICE.lh(TITLE_LINE))
                .color(p.ink)
                .a11y_hidden(),
        );
    let check = if editing {
        crate::ui::pressable(check.cursor(Cursor::Pointer), edit::toggle_allowance)
    } else {
        check
    };
    let mut extra = col()
        .w_full()
        .min_w(0.)
        .pl(EXTRA_LEFT)
        .pr(S12)
        .pb(EXTRA_BOTTOM)
        .items_start()
        .fill(p.sheet_2)
        .child(check);
    if ticked {
        let invalid = matches!(face.amount_note, Some(AmountNote::Invalid(_)));
        extra = extra
            .child(
                row()
                    .pl(INDENT)
                    .pt(AMOUNT_TOP)
                    .pb(AMOUNT_BOTTOM)
                    .gap(S6)
                    .center_y()
                    .child(amount_field(s, opened, editing, invalid))
                    .child(if face.withdrawn.is_some() {
                        unit_box(s, face).role("label")
                    } else {
                        unit_menu(s, face, editing)
                    }),
            )
            .children(face.amount_note.map(|line| {
                let (words, ink) = match line {
                    AmountNote::Quiet(words) => (words, p.page_note),
                    AmountNote::Invalid(words) => (words, p.page_error),
                };
                col()
                    .w_full()
                    .min_w(0.)
                    .pl(INDENT)
                    .child(note(words, ink).key(AMOUNT_NOTE))
            }));
    }
    extra
}

/// The allowance's amount, typed as a decimal and kept as typed.
fn amount_field(s: &InWindow, opened: &Opened, editing: bool, invalid: bool) -> El {
    let p = &s.palette;
    let window: WindowId = s.id();
    let ink = if invalid { p.danger } else { p.ink };
    let content = if editing {
        text_input(&opened.amount, BODY)
            .key(AMOUNT)
            .label(face::AMOUNT)
            .single_line()
            .color(ink)
            .caret(p.ink, p.text_selection)
            .min_w(0.)
            .grow(1.)
            .no_focus_ring()
            .tab_index(BODY_TAB)
            .on_edit(move |s: &mut App| s.editor_or_spare(|s| edit::amount_editor(s, window)))
            .on_input_change(move |s: &mut App, _| edit::typed(s, window))
    } else {
        text(opened.amount.text.clone())
            .key(AMOUNT)
            .font(BODY)
            .color(ink)
            .min_w(0.)
            .shrink()
            .truncate()
    };
    row()
        .w(FIELD_WIDTH)
        .h(CONTROL_REGULAR)
        .px(FIELD_X)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., if invalid { p.danger } else { p.control_rule })
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(content)
}

/// The unit chosen, in its box. While the model list is withdrawn it stands
/// alone: no other unit can be offered.
fn unit_box(s: &InWindow, face: &Face) -> El {
    let p = &s.palette;
    let name = face.unit_name.unwrap_or_default();
    row()
        .key(UNIT)
        .label(format!("{}: {name}", face::UNIT))
        .w(UNIT_WIDTH)
        .h(CONTROL_REGULAR)
        .px(FIELD_X)
        .gap(S6)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .child(
            text(name)
                .font(BODY)
                .color(p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
}

/// The unit menu's button: the unit chosen, and a chevron.
fn unit_menu(s: &InWindow, face: &Face, editing: bool) -> El {
    let open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(UNIT));
    let button = unit_box(s, face)
        .role("button")
        .focusable(editing)
        .tab_index(BODY_TAB)
        .child(icon(&icons::CHEVRON_DOWN, CHEVRON, s.palette.ink_3).a11y_hidden());
    let button = if editing {
        button
            .cursor(Cursor::Pointer)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| open_units(s, tx))
    } else {
        button
    };
    crate::menu::trigger(button, open)
}

/// Opens the unit menu: US dollars and each unit the catalog authorised,
/// the chosen one ticked.
fn open_units(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, tx).filter(|opened| opened.phase == Phase::Editing) else {
        return;
    };
    let chosen = edit::unit(opened);
    let units: Vec<Unit> = opened.drawn.units.iter().map(|unit| unit.unit).collect();
    let checked = units.iter().position(|unit| *unit == chosen);
    let items = opened
        .drawn
        .units
        .iter()
        .map(|choice| {
            let unit = choice.unit;
            crate::menu::Item::action(choice.name, move |s: &mut App, tx: &mut Tx| {
                edit::pick_unit(s, window, unit);
                tx.instant();
            })
        })
        .collect();
    crate::menu::Opened::new(UNIT.into(), face::UNIT, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}
