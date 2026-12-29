//! The parts a Getting started page is made of, each drawn as the app
//! already draws its kind: setup's captions, notes, notices and progress
//! bar, the choice cards of setup's questions, the hire form's labelled
//! fields and Settings' dropdown, and Backup & Restore's list rows with an
//! icon. Nothing here acts on a press: the pages are pictures.

use alfonso_core::phrases::Sentences as _;
use rune::{El, TextEdit, TextStyle, Tx, col, el, row, text, text_input};

use super::pages::{End, Field, Glyph, Opt, Part, Row};
use crate::dialog::frame_text;
use crate::dialog::setup::draw as sheet;
use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::state::App;
use crate::ui::action::{self, Size, Weight};
use crate::ui::choice_card::{Card, Mark, choice_card};
use crate::ui::kit::{Tone, tag};
use crate::ui::scale::{
    CONTROL_FIELD, RADIUS_CARD, RADIUS_CONTROL, RADIUS_PANEL, S6, S8, S10, S16,
};
use crate::ui::{REGULAR, SEMIBOLD, avatar, icon};

/// The column for a field's label, as the hire form keeps one: wide
/// enough that the pages' labels stand on one line, but for the longest.
const LABEL_WIDTH: f32 = 160.;
/// Backup & Restore's card inset, above and below its rows.
const CARD_Y: f32 = 14.;
/// A creature tile: the creature picker's 40-point tile and its inset.
const TILE: f32 = 52.;
/// The size Backup & Restore draws a row's icon at.
const ROW_ICON: f32 = 16.;

/// Text at one of Backup & Restore's sizes: `size` on a `height`-high line.
fn line(value: &str, size: f32, height: f32, weight: f32, ink: rune::Color) -> El {
    text(value.to_owned())
        .font(TextStyle::new(size, weight).lh(height))
        .color(ink)
}

/// A press on a page's control does nothing.
fn nothing(_: &mut App, _: &mut Tx) {}

/// Setup's caption over a group, as it heads its parts list and its NEXT.
pub(super) fn caption(s: &App, words: &str) -> El {
    frame_text(words.to_uppercase(), 11., 14., SEMIBOLD, s.palette.ink_3)
        .role("heading")
        .label(words.to_owned())
        .pt(S6)
}

/// The page's parts, top to bottom. Rows that follow one another share one
/// card, and choices that follow one another stand closer together, as
/// setup's questions list them.
pub(super) fn parts(s: &App, parts: &[Part]) -> Vec<El> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < parts.len() {
        match parts[at] {
            Part::Row(_) => {
                let rows: Vec<&Row> = parts[at..]
                    .iter()
                    .map_while(|part| match part {
                        Part::Row(row) => Some(row),
                        _ => None,
                    })
                    .collect();
                at += rows.len();
                out.push(card(s, &rows));
            }
            Part::Opt(_) => {
                let first = at;
                let opts: Vec<&Opt> = parts[at..]
                    .iter()
                    .map_while(|part| match part {
                        Part::Opt(opt) => Some(opt),
                        _ => None,
                    })
                    .collect();
                at += opts.len();
                out.push(
                    col().w_full().min_w(0.).gap(S8).children(
                        opts.into_iter()
                            .enumerate()
                            .map(|(n, opt)| choice(s, first + n, opt)),
                    ),
                );
            }
            ref part => {
                out.push(one(s, at, part));
                at += 1;
            }
        }
    }
    out
}

fn one(s: &App, at: usize, part: &Part) -> El {
    let p = &s.palette;
    match part {
        Part::Cap(words) => caption(s, words),
        Part::Note(words) => sheet::words(words, 13., REGULAR, p.ink_3),
        Part::Tip(words) => sheet::notice(p, words, p.ink_3, &icons::INFO),
        Part::Warning(words) => sheet::notice(p, words, p.warn, &icons::TRIANGLE_ALERT),
        Part::Field(field) => self::field(s, field),
        Part::Pair(pair) => {
            row()
                .w_full()
                .min_w(0.)
                .gap(S16)
                .children(pair.iter().enumerate().map(|(n, part)| {
                    col()
                        .w(0.)
                        .grow(1.)
                        .min_w(0.)
                        .child(one(s, at * 2 + n, part))
                }))
        }
        Part::Opt(opt) => choice(s, at, opt),
        Part::Row(one) => card(s, &[one]),
        Part::Pick(ids) => pick(s, ids),
        Part::Track(done) => sheet::bar(p, *done, 6.),
        Part::Space => el().h(S8),
    }
}

/// A choice, as setup's questions offer theirs.
fn choice(s: &App, at: usize, opt: &Opt) -> El {
    let detail = if opt.body.is_empty() {
        Vec::new()
    } else {
        vec![opt.body.to_owned()]
    };
    choice_card(
        s,
        Card {
            key: format!("getting-started-choice-{at}"),
            label: opt.name,
            detail: &detail,
            mark: if opt.check {
                Mark::Tick(opt.on)
            } else {
                Mark::Radio(opt.on)
            },
            current: opt.on,
            aside: None,
            note: None,
            danger: false,
        },
        nothing,
    )
}

/// A field with its label beside it, as the hire form lays its rows out:
/// a text field, or Settings' dropdown when its value is picked from a list.
fn field(s: &App, field: &Field) -> El {
    let p = &s.palette;
    let control = if field.select {
        crate::panes::settings::dropdown(field.value, p)
            .label(format!("{}, {}", field.label, field.value))
            .w_full()
            .min_h(CONTROL_FIELD)
            .justify_between()
    } else {
        let edit = TextEdit::new(if field.empty { "" } else { field.value });
        let input = text_input(&edit, TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
            .label(field.label)
            .color(p.ink)
            .caret(p.ink, p.text_selection)
            .w_full()
            .min_w(0.)
            .px(S10)
            .py(S6)
            .radius(RADIUS_CONTROL)
            .border(1., p.control_rule)
            .border_layout();
        if field.empty {
            input.placeholder(field.value, p.ink_3)
        } else {
            input
        }
    };
    row()
        .w_full()
        .min_w(0.)
        .gap(S16)
        .child(
            sheet::words(field.label, 13., REGULAR, p.ink_3)
                .w(LABEL_WIDTH)
                .min_w(LABEL_WIDTH)
                .pt(S6)
                .a11y_hidden(),
        )
        .child(col().grow(1.).min_w(0.).shrink().child(control))
}

/// Rows in one card, as Backup & Restore lists its computers.
fn card(s: &App, rows: &[&Row]) -> El {
    let p = &s.palette;
    col()
        .role("list")
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(CARD_Y)
        .gap(S10)
        .radius(RADIUS_PANEL)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .children(rows.iter().map(|one| list_row(s, one)))
}

fn list_row(s: &App, one: &Row) -> El {
    let p = &s.palette;
    let glyph = match one.glyph {
        Glyph::Icon(name) => icon(icons::module_icon(Some(name)), ROW_ICON, p.ink_3),
        Glyph::Provider(id) => crate::dialog::model::mark(id, p.ink),
    };
    let end = match one.end {
        End::Nothing => None,
        End::Button(words) => Some(
            action::button(p, words, Weight::Plain, Size::Compact, true).label(
                alfonso_core::spoken::about(words, one.name, sentences::Language::English),
            ),
        ),
        End::Done(words) => Some(tag(
            s,
            words,
            Tone::State {
                ink: p.ok,
                dot: None,
            },
            Some(&icons::CHECK),
        )),
    };
    let spoken = [one.name, one.body]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .sentences();
    row()
        .role("listitem")
        .label(spoken)
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        // Icons and provider marks differ in size; a box of one width keeps
        // the rows' words in line.
        .child(
            row()
                .w(ROW_ICON)
                .min_w(ROW_ICON)
                .center()
                .child(glyph)
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .a11y_hidden()
                .child(
                    line(one.name, 13., 18., REGULAR, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children((!one.body.is_empty()).then(|| {
                    line(one.body, 12., 16., REGULAR, p.ink_3)
                        .w_full()
                        .min_w(0.)
                        .wrap()
                })),
        )
        .children(end)
}

/// Creatures to choose from, the first one chosen, then one more to draw
/// another, each in a tile marked as a chosen choice card is.
fn pick(s: &App, ids: &[&str]) -> El {
    let p = &s.palette;
    let tile = |on: bool| {
        row()
            .size(TILE, TILE)
            .center()
            .radius(RADIUS_CARD)
            .fill(if on { p.sheet_3 } else { p.sheet })
            .border(1., if on { p.picked_rule } else { p.rule })
            .border_layout()
    };
    let creatures = ids.iter().enumerate().filter_map(|(at, id)| {
        let agent = s.model.agents.iter().find(|agent| agent.id == *id)?;
        Some(
            tile(at == 0)
                .role("radio")
                .label(agent.name.clone())
                .checked(at == 0)
                .child(avatar(s, agent, 40.)),
        )
    });
    row()
        .role("radiogroup")
        .gap(S8)
        .center_y()
        .children(creatures)
        .child(
            tile(false)
                .role("button")
                .label(alfonso_core::panes::import049::ANOTHER_AVATAR)
                .child(icon(icons::module_icon(Some("shuffle")), 18., p.ink_2).a11y_hidden()),
        )
}
