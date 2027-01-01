use std::cell::RefCell;

use alfonso_core::panes::ask_dialog::answer::Armed;
use alfonso_core::panes::ask_dialog::approval::{folder_choice as rules, sheet};
use alfonso_core::visible_text::{folder_exact, spoken};
use alfonso_core::wire::consent::{
    Card,
    folder_choice::{Chooser, Piece, SUGGESTED, Words},
};
use rune::{Cursor, El, Spring, Tx, col, el, row, text};

use super::{Opened, SMALL, Target, same_step, sections};
use crate::panes::ask_dialog::{parts, send, sight};
use crate::state::{App, InWindow};
use crate::ui::scale::{ANSWER, CODE_SMALL, RADIUS_CONTROL, S2, S4, S6};

const BUTTON: &str = "folder-choice-answer";
const BAND: &str = "folder-choice-band";

#[derive(Default)]
pub(in crate::panes::ask_dialog) struct State {
    picked: RefCell<Option<rules::Pick>>,
    hovered: Option<(u64, rules::Pick)>,
    drawn: RefCell<Option<Drawn>>,
    pressing: Option<(Hit, Drawn)>,
}

impl State {
    pub(super) fn follow(&self, card: &Card) {
        let keep = self.picked.borrow().as_ref().is_some_and(|pick| {
            card.folder_choices()
                .is_some_and(|(_, chooser)| pick.index(chooser).is_some())
        });
        if !keep {
            self.picked.replace(None);
        }
        self.drawn.replace(None);
    }

    fn selected(&self, chooser: &Chooser, revision: u64) -> usize {
        self.hovered
            .as_ref()
            .filter(|(at, _)| *at == revision)
            .and_then(|(_, pick)| pick.index(chooser))
            .unwrap_or_else(|| self.kept(chooser))
    }

    fn kept(&self, chooser: &Chooser) -> usize {
        rules::selected(chooser, self.picked.borrow().as_ref())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Opening {
    serial: u64,
    revision: u64,
}

impl Opening {
    fn of(opened: &Opened) -> Self {
        Self {
            serial: opened.serial,
            revision: opened.approval_revision.get(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Drawn {
    opening: Opening,
    row: usize,
    choice: rules::Pick,
    enabled: bool,
}

#[derive(Clone, PartialEq, Eq)]
enum Hit {
    Row,
    Button,
    Piece(rules::Pick),
}

pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    row_choice: &sheet::Choice<'_>,
    after: usize,
) -> Option<El> {
    if row_choice.option.id.as_deref() != Some(SUGGESTED) {
        return None;
    }
    let held = opened.approval_card.borrow();
    let card = held.as_ref()?;
    let (operation, chooser) = card.folder_choices()?;
    let opening = Opening::of(opened);
    let at = opened.folders.selected(chooser, opening.revision);
    let chosen = &chooser.choices[at];
    let enabled = matches!(
        row_choice.state,
        sheet::ChoiceState::Ready | sheet::ChoiceState::Readied
    );
    let binding = Drawn {
        opening,
        row: row_choice.index,
        choice: chosen.into(),
        enabled,
    };
    opened.folders.drawn.replace(Some(binding.clone()));
    let p = &s.palette;
    let title = operation.title();
    let describes = card
        .folder_option(&chosen.id)
        .and_then(|option| option.detail.as_deref());
    let has_details = chooser.choices.iter().any(|choice| {
        card.folder_option(&choice.id)
            .is_some_and(|option| option.detail.is_some())
    });
    let needs_check = |words: &Words| {
        card.folder_option(&words.id)
            .is_some_and(|option| card.runs_check(option))
    };
    let has_check = row_choice.check.is_some() || chooser.choices.iter().any(needs_check);
    let badge = needs_check(chosen)
        .then(alfonso_core::panes::computer_check::badge)
        .or_else(|| opened.paired_target.borrow().as_ref().and(row_choice.check));
    let readied = enabled
        && !needs_check(chosen)
        && opened
            .current_arm()
            .is_some_and(|(what, _)| what == Armed::Option(row_choice.index));
    let tag = super::rules::option_tag(row_choice.option, readied);
    let spoken_button = spoken(&chosen.button(operation));
    let mut label = match (badge, describes) {
        (Some(check), detail) => format!(
            "{}, {}{}",
            spoken_button,
            alfonso_core::panes::computer_check::badge_spoken(check),
            detail.map_or_else(String::new, |detail| format!(
                ", {}",
                spoken(&folder_exact(detail))
            ))
        ),
        (None, Some(detail)) => format!("{spoken_button}, {}", spoken(&folder_exact(detail))),
        _ => spoken_button,
    };
    if let Some(tag) = tag {
        label.push_str(", ");
        label.push_str(tag);
    }
    let action = row()
        .key(BUTTON)
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(sections::ANSWER_GAP)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .disabled(!enabled)
        .press_on_return()
        .tab_index(100 + i32::try_from(row_choice.index).unwrap_or(0))
        .cursor(crate::ui::hand_if(enabled))
        .child(
            crate::ui::icon(
                &crate::icons::SHIELD_CHECK,
                sections::ANSWER_SIGN,
                if readied { p.picked_mark } else { p.ink_2 },
            )
            .a11y_hidden(),
        )
        .child(
            text(title)
                .key(format!("ask-option-{}-label", row_choice.index))
                .font(ANSWER)
                .color(p.ink)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap()
                .a11y_hidden(),
        )
        .child(
            super::number(super::rules::option_number(row_choice.index + after), p).a11y_hidden(),
        );
    let action = if row_choice.unread {
        sight::quiet(action, &label)
    } else {
        action
    };
    let action = if enabled {
        control(action, Hit::Button, &binding)
    } else {
        action
    };
    let mark = chooser
        .pieces
        .iter()
        .position(|piece| piece.choice.as_deref() == Some(&chosen.id))?;
    let parts = row()
        .key(BAND)
        .w_full()
        .min_w(0.)
        .shrink()
        .flex_wrap()
        .role("group")
        .label_static("Folder")
        .children(
            band_lines(mark)
                .into_iter()
                .enumerate()
                .map(|(i, [x, y, w, h])| {
                    el().key(format!("folder-band-line-{i}"))
                        .absolute(x, y)
                        .size(w, h)
                        .radius(RADIUS_CONTROL)
                        .fill(p.diff_added.0)
                        .motion(Spring::NONE)
                        .inert()
                        .a11y_hidden()
                }),
        )
        .children(
            chooser
                .pieces
                .iter()
                .enumerate()
                .map(|(i, piece)| draw_piece(s, piece, chooser, &binding, i, mark)),
        );
    let words = col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .pl(sections::ANSWER_SIGN + sections::ANSWER_GAP)
        .child(parts)
        .child(
            text(chosen.covers.clone())
                .font(SMALL)
                .color(p.ink_2)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .children(has_details.then(|| {
            text(describes.map_or_else(|| " ".into(), folder_exact))
                .font(SMALL)
                .color(p.ink_2)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden()
        }))
        .children(has_check.then(|| {
            let check = sections::check_badge(
                badge.unwrap_or_else(alfonso_core::panes::computer_check::badge),
                p,
            );
            if badge.is_some() {
                check
            } else {
                check.opacity(0.)
            }
        }));
    let group = sections::answer_box(
        p,
        if readied {
            p.picked_rule_strong
        } else {
            p.rule
        },
    )
    .key(send::option_key(row_choice.index))
    .role("group")
    .label_static(title)
    .cursor(crate::ui::hand_if(enabled))
    .child(col().w_full().min_w(0.).gap(S6).child(action).child(words))
    .children(readied.then(|| {
        let words = super::rules::readied_tag(row_choice.option);
        parts::readied_edge(row_choice.index, words, false, p)
    }));
    Some(if enabled {
        control(group, Hit::Row, &binding)
    } else {
        group
    })
}

fn piece_key(at: usize) -> String {
    format!("folder-piece-{at}")
}

/// Paint a single rounded rectangle behind the lit pieces on each line. The
/// rectangles do not take space or handle input; the wrapping row and its
/// individual hit areas stay the same as the chosen folder changes.
fn band_lines(mark: usize) -> Vec<[f32; 4]> {
    let Some([left, top, ..]) = rune::memo::layout(BAND) else {
        return Vec::new();
    };
    let mut lines: Vec<[f32; 4]> = Vec::new();
    for at in 0..=mark {
        let Some([x, y, w, h]) = rune::memo::layout(&piece_key(at)) else {
            return Vec::new();
        };
        let (x, y) = (x - left, y - top);
        if let Some(line) = lines.last_mut()
            && (line[1] - y).abs() < 0.5
        {
            line[2] = x + w - line[0];
            line[3] = line[3].max(h);
        } else {
            lines.push([x, y, w, h]);
        }
    }
    lines
}

fn draw_piece(
    s: &InWindow,
    piece: &Piece,
    chooser: &Chooser,
    binding: &Drawn,
    at: usize,
    mark: usize,
) -> El {
    let p = &s.palette;
    let offered = piece
        .choice
        .as_ref()
        .and_then(|id| chooser.choices.iter().find(|choice| choice.id == *id));
    let selected = at == mark;
    let lit = at <= mark && offered.is_some();
    let face = row()
        .key(piece_key(at))
        // A press on a newly drawn choice must never see the old ring fading out.
        .motion(Spring::NONE)
        .min_w(0.)
        .shrink()
        .items_start()
        .px(S4)
        .py(S2)
        .radius(RADIUS_CONTROL)
        .border(
            1.,
            if selected {
                p.ok
            } else {
                rune::Color::TRANSPARENT
            },
        )
        .border_layout()
        .child(
            text(format!("{}{}", piece.separator, piece.name))
                .motion(Spring::NONE)
                .font(CODE_SMALL)
                .color(if lit { p.ok } else { p.ink_3 })
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
                .a11y_hidden(),
        );
    let Some(choice) = offered else {
        // This name locates the path but is not a shortcut for any answer.
        return face.a11y_hidden().on_press(|_: &mut App| {});
    };
    let pick = rules::Pick::from(choice);
    let hover = pick.clone();
    let opening = binding.opening;
    control(
        face.role("radio")
            .label(format!(
                "{}, {}",
                spoken(&folder_exact(&piece.folder)),
                spoken(&choice.covers)
            ))
            .checked(selected)
            .focusable(true)
            .tab_index(110 + i32::try_from(at).unwrap_or(0))
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .on_hover_change(move |s: &mut App, over, tx| point(s, tx, opening, &hover, over)),
        Hit::Piece(pick),
        binding,
    )
}

fn control(face: El, hit: Hit, drawn: &Drawn) -> El {
    let down = hit.clone();
    let seen = drawn.clone();
    let drawn = drawn.clone();
    face.on_pressing_change(move |s: &mut App, pressing, tx| {
        if pressing {
            pointer_down(s, tx, &down, &seen);
        }
    })
    .on_press(move |s: &mut App, tx: &mut Tx| activate(s, tx, &hit, &drawn))
}

fn live<'a>(s: &'a App, tx: &Tx) -> Option<(&'a Opened, &'a Card, &'a Chooser)> {
    let opened = match &*s.windows.get(tx.window_key()).dialog {
        Some(super::Dialog::Ask(opened)) if opened.closed.is_none() => opened,
        _ => return None,
    };
    let card = s.data.approvals.cards.get(&opened.id)?;
    if opened.approval_card.borrow().as_ref() != Some(card) {
        return None;
    }
    Some((opened, card, card.folder_choices()?.1))
}

fn point(s: &mut App, tx: &mut Tx, opening: Opening, pick: &rules::Pick, over: bool) {
    let Some((opened, _, chooser)) = live(s, tx) else {
        tx.live_only();
        return;
    };
    if Opening::of(opened) != opening {
        tx.live_only();
        return;
    }
    let over_piece = (opening.revision, pick.clone());
    let was = opened.folders.selected(chooser, opening.revision);
    let now = if over {
        pick.index(chooser)
    } else {
        Some(opened.folders.kept(chooser))
    };
    if over != (opened.folders.hovered.as_ref() == Some(&over_piece))
        && let Some(opened) = send::waiting(s, tx.window_key())
    {
        opened.folders.hovered = over.then_some(over_piece);
        if Some(was) != now {
            clear_readied(opened);
        }
    } else {
        tx.live_only();
    }
}

fn pointer_down(s: &mut App, tx: &Tx, hit: &Hit, drawn: &Drawn) {
    let held = live(s, tx).and_then(|(opened, _, chooser)| {
        let wanted = match hit {
            Hit::Row | Hit::Button => {
                rules::Pick::from(&chooser.choices[opened.folders.kept(chooser)])
            }
            Hit::Piece(piece) => piece.clone(),
        };
        (drawn.enabled
            && drawn.opening == Opening::of(opened)
            && drawn.choice == wanted
            && opened.folders.drawn.borrow().as_ref() == Some(drawn))
        .then(|| (hit.clone(), drawn.clone()))
    });
    if let Some(opened) = send::waiting(s, tx.window_key()) {
        opened.folders.pressing = held;
    }
}

fn activate(s: &mut App, tx: &mut Tx, hit: &Hit, drawn: &Drawn) {
    if tx.assistive_press() || tx.press_point().is_none() {
        match hit {
            Hit::Row => {}
            Hit::Piece(piece) => choose(s, tx, drawn.opening, piece.clone()),
            Hit::Button => answer(s, tx, drawn, true),
        }
    } else {
        let held =
            send::waiting(s, tx.window_key()).and_then(|opened| opened.folders.pressing.take());
        if let Some((down, pressed)) = held
            && &down == hit
            && &pressed == drawn
        {
            // What the person pressed stays chosen when the pointer leaves it,
            // so that the row's own press then gives this folder.
            if let Hit::Piece(piece) = hit
                && let Some(opened) = send::waiting(s, tx.window_key())
            {
                opened.folders.picked.replace(Some(piece.clone()));
            }
            answer(s, tx, &pressed, false);
        }
    }
}

fn choose(s: &mut App, tx: &Tx, opening: Opening, pick: rules::Pick) {
    let Some(changes_answer) = live(s, tx).and_then(|(opened, _, chooser)| {
        let next = pick.index(chooser)?;
        (opening == Opening::of(opened)
            && (opened.folders.hovered.is_some()
                || opened.folders.picked.borrow().as_ref() != Some(&pick)))
        .then_some(next != opened.folders.selected(chooser, opening.revision))
    }) else {
        return;
    };
    if let Some(opened) = send::waiting(s, tx.window_key()) {
        opened.folders.hovered = None;
        if opened.folders.picked.borrow().as_ref() != Some(&pick) {
            opened.folders.picked.replace(Some(pick));
        }
        if changes_answer {
            clear_readied(opened);
        }
    }
}

fn clear_readied(opened: &mut Opened) {
    let row = opened
        .folders
        .drawn
        .borrow()
        .as_ref()
        .map(|one| Armed::Option(one.row));
    if opened.armed.is_some_and(|(what, _)| Some(what) == row) {
        opened.armed = None;
    }
}

pub(super) fn step(s: &mut App, wider: bool, tx: &Tx) -> bool {
    let Some((opened, _, chooser)) = live(s, tx) else {
        return false;
    };
    let at = opened
        .folders
        .selected(chooser, opened.approval_revision.get());
    let from = rules::Pick::from(&chooser.choices[at]);
    let next = rules::step(chooser, Some(&from), wider);
    let opening = Opening::of(opened);
    choose(s, tx, opening, next);
    true
}

pub(super) fn return_key(s: &mut App, tx: &mut Tx) -> bool {
    key(s, None, tx)
}

pub(super) fn number_key(s: &mut App, index: usize, tx: &mut Tx) -> bool {
    key(s, Some(index), tx)
}

fn key(s: &mut App, index: Option<usize>, tx: &mut Tx) -> bool {
    let Some((opened, _, _)) = live(s, tx) else {
        return false;
    };
    if let Some(index) = index
        && opened
            .taken
            .options
            .get(index)
            .is_none_or(|option| option.id.as_deref() != Some(SUGGESTED))
    {
        return false;
    }
    let drawn = opened.folders.drawn.borrow().clone();
    if let Some(drawn) = drawn {
        answer(s, tx, &drawn, true);
    }
    true
}

fn answer(s: &mut App, tx: &mut Tx, drawn: &Drawn, current_selection: bool) {
    let Some((opened, card, chooser)) = live(s, tx) else {
        return;
    };
    let which = s.windows.id_of(tx.window_key());
    if !drawn.enabled
        || drawn.opening != Opening::of(opened)
        || opened.folders.drawn.borrow().as_ref() != Some(drawn)
        || !same_step(
            opened.paired_target.borrow().as_ref(),
            Target::current(s, which, opened).as_ref(),
        )
        || !super::rows::answerable(s, which, drawn.row)
    {
        return;
    }
    let Some(at) = drawn.choice.index(chooser) else {
        return;
    };
    if current_selection && at != opened.folders.selected(chooser, drawn.opening.revision) {
        return;
    }
    let choice = &chooser.choices[at];
    let Some(option) = card.folder_option(&choice.id) else {
        return;
    };
    let (operation, _) = card.folder_choices().expect("a drawn folder choice");
    let option = alfonso_core::model::AskOption {
        label: choice.button(operation),
        id: Some(option.id.clone()),
        detail: option.detail.clone(),
        grant: true,
        danger: false,
        rec: false,
    };
    let bound = rules::operation(&card.id, &choice.id, &choice.folder, drawn.opening.revision);
    let control = send::option_key(drawn.row);
    let press = send::key_press(s, &control, tx);
    send::give_folder_approval(s, option, &control, press, bound, drawn.row, tx);
}
