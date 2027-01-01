//! Settings' Safety level page: how careful CortexKit is on this computer,
//! the four levels as one choice, what the picked level would change here,
//! and the foot that applies it. Its rules and words are core's
//! (`panes::settings::safety`); its reads and presses go through
//! `source::settings_safety`.

use alfonso_core::model::ago_phrase;
use alfonso_core::panes::settings::safety::{
    self as rules, Read, RefusedPart, ReviewField, Safety,
};
use alfonso_core::wire::settings::safety::{Direction, Entry, Levels, SafetyLevel};
use rune::{Color, El, col, el, row, text};

use super::review::{bar, button, danger, dot};
use super::{Edge, fields, frame, line, note};
use crate::icons;
use crate::palette::Palette;
use crate::source::settings_safety as source;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::choice_card::{Card, Mark, choice_card};
use crate::ui::fold::fold_head;
use crate::ui::scale::{CONTROL_CHIP, RADIUS_CARD, S2, S4, S8, S10, S12, S16, S24, TITLE, pill};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon};

const APPLY: &str = "settings-safety-apply";
const UNDO: &str = "settings-safety-undo";
const FOLD_SAME: &str = "settings-safety-fold-same";
const FOLD_NEVER: &str = "settings-safety-fold-never";

fn level_key(level: SafetyLevel) -> String {
    format!("settings-safety-level-{}", level.id())
}

fn state(s: &App) -> &Safety {
    &s.data.settings_safety.page
}

/// Whether the Catalog is changing the settings of a local MCP server now,
/// saving a new one or changing one's sandbox, which Apply and Undo wait for.
fn program_saving(s: &App) -> bool {
    s.data.settings_safety.program_saving()
}

// Settings rows use the interface line height, not the tighter leading
// of the chat's TEXT and BODY styles.
const CAPTION_SIZE: f32 = 12.;
const SECTION_SIZE: f32 = 11.;
const ROW_SIZE: f32 = 13.;
const STATUS_TITLE_SIZE: f32 = 16.;
const STATUS_PAD: f32 = 14.;
const SAME_PAD: f32 = 9.;
const TAG_SIZE: f32 = 11.;
const TAG_PAD: f32 = 7.;
const FOLD_TOP: f32 = 20.;

pub(super) fn caption(words: &str, p: &Palette) -> El {
    line(words, CAPTION_SIZE, REGULAR, p.ink_3)
        .min_w(0.)
        .wrap_anywhere()
}

pub(super) fn section(words: &str, p: &Palette) -> El {
    line(words, SECTION_SIZE, SEMIBOLD, p.ink_3)
        .role("heading")
        .label(words)
        .pt(S24)
        .pb(S8)
}

/// The page under its title: what the computer is at, the levels, and the
/// picked level's lines and changes.
pub(super) fn page(s: &InWindow, _pane: u64) -> El {
    let p = &s.palette;
    let top = col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(caption(rules::ABOUT, p));
    let page = state(s);
    let levels = match page.read() {
        None => return top.child(col().pt(S24).child(note(rules::READING, p))),
        Some(Read::Old) => return top.child(col().pt(S24).child(note(rules::OLD, p))),
        Some(Read::Failed(why)) => return top.child(col().pt(S24).child(note(why, p))),
        Some(Read::Levels(levels)) => levels,
    };
    let picked = page.picked();
    let mut column = top
        .child(section(rules::THIS_COMPUTER, p))
        .child(status(s, levels))
        .child(section(rules::LEVELS, p))
        .child(level_cards(s, levels, picked));
    let nutshell = page
        .question()
        .and_then(|question| question.texts.get(&picked))
        .map(|text| text.nutshell.clone())
        .unwrap_or_default();
    if !nutshell.is_empty() {
        let n = nutshell.len();
        column = column.child(section(&rules::in_short(picked), p)).child(
            col()
                .w_full()
                .min_w(0.)
                .children(nutshell.iter().enumerate().map(|(i, words)| {
                    frame(
                        listed_line(p, &icons::CHECK, words, p.ink),
                        Edge::at(i, n),
                        p,
                    )
                })),
        );
    }
    if picked == SafetyLevel::Open && levels.matches != Some(SafetyLevel::Open) {
        column = column.child(
            col()
                .w_full()
                .pt(S12)
                .child(notice(p, rules::OPEN_GIVES_UP)),
        );
    }
    if page.draws_legacy() {
        column = legacy_review(s, column, levels, picked);
    } else if let Some(Ok(review)) = page.drawn_review() {
        if !review.changes.is_empty() {
            column = column
                .child(section(
                    &rules::changes_heading(picked, review.changes.len()),
                    p,
                ))
                .child(review_groups(
                    s,
                    levels,
                    &review.changes,
                    |field| match entry_for(levels, field).filter(|entry| {
                        field.old.as_ref() == Some(&entry.current)
                            && field.new.as_ref() == entry.at(picked).map(|value| &value.value)
                    }) {
                        Some(entry) => change_row(p, entry, picked),
                        None => change_line(
                            p,
                            &format!("{}: {}", field.title, field.to),
                            &field.from,
                            field.loosens,
                        ),
                    },
                ));
        }
        if !review.written.is_empty() {
            column = column.child(fold(
                p,
                FOLD_SAME,
                &rules::written_down(review.written.len()),
                page.same_open,
                false,
            ));
            if page.same_open {
                column = column.child(review_groups(s, levels, &review.written, |field| {
                    same_line(p, &field.title)
                }));
            }
        }
        if !review.refused.is_empty() {
            if !review.has_writes() {
                column = column.child(
                    col()
                        .pt(S24)
                        .child(note(&rules::nothing_can_change(picked), p)),
                );
            }
            column = column.child(refused_group(s, &review.refused));
        }
    }
    let never_open = page.never_open;
    column = column.child(fold(p, FOLD_NEVER, rules::NEVER_CHANGES, never_open, true));
    if never_open {
        let lines = rules::never_changes(page.question());
        let n = lines.len();
        column = column.child(
            col()
                .w_full()
                .min_w(0.)
                .children(lines.iter().enumerate().map(|(i, words)| {
                    frame(
                        listed_line(p, &icons::LOCK, words, p.ink_2),
                        Edge::at(i, n),
                        p,
                    )
                })),
        );
    }
    column.child(el().h(S8))
}

fn legacy_review(s: &App, mut column: El, levels: &Levels, picked: SafetyLevel) -> El {
    let p = &s.palette;
    let changes = rules::changes(levels, picked);
    let same = rules::same(levels, picked);
    if changes.is_empty() {
        column = column
            .child(section(&rules::sets_heading(picked), p))
            .child(grouped(s, &same, |entry| same_row(p, entry, picked)));
    } else {
        column = column
            .child(section(&rules::changes_heading(picked, changes.len()), p))
            .child(grouped(s, &changes, |entry| change_row(p, entry, picked)));
        if !same.is_empty() {
            let open = state(s).same_open;
            column = column.child(fold(
                p,
                FOLD_SAME,
                &rules::already(picked, same.len()),
                open,
                false,
            ));
            if open {
                column = column.child(grouped(s, &same, |entry| same_row(p, entry, picked)));
            }
        }
    }
    column
}

/// A line of a list card, after a small mark.
pub(super) fn listed_line(p: &Palette, glyph: &'static rune::Icon, words: &str, ink: Color) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(S16)
        .py(S8)
        .child(icon(glyph, 13., p.ink_3).mt(2.).a11y_hidden())
        .child(
            line(words, ROW_SIZE, REGULAR, ink)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// What the computer is at now, and Undo while the level just applied is
/// still the newest settings change.
fn status(s: &App, levels: &Levels) -> El {
    let p = &s.palette;
    let (title, about) = rules::status(levels);
    let undo = state(s).undo().map(|undo| {
        let ago = undo
            .at
            .map(|at| ago_phrase(s.model.now.max(at), at))
            .unwrap_or_else(|| "just now".to_owned());
        let plain = |id: &str| id.to_owned();
        let words: El = match undo.said {
            Some(said) if said.fault() => danger(&said.words(&plain), p),
            Some(said) => caption(&said.words(&plain), p),
            None if undo.waiting => caption(rules::waiting(), p),
            None if program_saving(s) => caption(rules::PROGRAM_SAVING, p),
            None => caption(&rules::changed_from(undo.from, &ago), p),
        };
        let label = rules::undo_button();
        row()
            .min_w(0.)
            .shrink()
            .gap(S8)
            .center_y()
            .child(words.shrink())
            .child(fields::activate(
                button(
                    UNDO,
                    &label,
                    Weight::Plain,
                    Size::Compact,
                    state(s).busy() || program_saving(s),
                    p,
                ),
                UNDO,
                |s: &mut App, tx| source::press_undo(s, UNDO, tx),
            ))
    });
    let head = row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(S16)
        .py(STATUS_PAD)
        .center_y()
        .child(icon(&icons::SHIELD_CHECK, 22., p.ink_2).a11y_hidden())
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(
                    line(&title, STATUS_TITLE_SIZE, SEMIBOLD, p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .children((!about.is_empty()).then(|| caption(&about, p))),
        )
        .children(undo);
    frame(head, Edge::at(0, 1), p)
}

/// The four levels, loosest first, as one choice: arrows move between
/// them, and Tab stops only on the picked one. Picking shows the level
/// below and changes nothing.
fn level_cards(s: &App, levels: &Levels, picked: SafetyLevel) -> El {
    let question = state(s).question();
    let cards = SafetyLevel::ALL.map(|level| {
        let detail: Vec<String> = question
            .and_then(|question| question.texts.get(&level))
            .map(|text| vec![text.sentence.clone()])
            .unwrap_or_default();
        choice_card(
            s,
            Card {
                key: level_key(level),
                label: level.name(),
                detail: &detail,
                mark: Mark::Radio(level == picked),
                current: level == picked,
                aside: rules::aside(levels, question, level).map(str::to_owned),
                note: rules::card_note(levels, level),
                danger: false,
            },
            move |s, _| source::pick(s, level),
        )
        .focus_selected(level == picked)
        .on_focus_change(move |s: &mut App, focused, _| {
            if focused {
                source::pick(s, level);
            }
        })
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .role("radiogroup")
        .label(rules::LEVELS_SPOKEN)
        .focus_group()
        .children(cards)
}

/// `entries` under their modules' names, one white card a module, each
/// row drawn by `draw`.
fn grouped(s: &App, entries: &[&Entry], draw: impl Fn(&Entry) -> El) -> El {
    let cards = rules::by_module(entries).into_iter().map(|group| {
        let n = group.len();
        let first = group[0];
        let name = rules::module_name(&s.data.settings, &s.data.module_names, first);
        module_card(s, &first.module_id, &name, n, group.into_iter().map(&draw))
    });
    col().w_full().min_w(0.).gap(S12).children(cards)
}

fn entry_for<'a>(levels: &'a Levels, field: &ReviewField) -> Option<&'a Entry> {
    levels
        .entries
        .iter()
        .find(|entry| entry.module_id == field.module_id && entry.path == field.path)
}

fn review_groups(
    s: &App,
    levels: &Levels,
    fields: &[ReviewField],
    draw: impl Fn(&ReviewField) -> El,
) -> El {
    let mut groups: Vec<Vec<&ReviewField>> = Vec::new();
    for field in fields {
        match groups
            .iter_mut()
            .find(|group| group[0].module_id == field.module_id)
        {
            Some(group) => group.push(field),
            None => groups.push(vec![field]),
        }
    }
    let cards = groups.into_iter().map(|group| {
        let n = group.len();
        let first = group[0];
        let name = entry_for(levels, first)
            .map(|entry| rules::module_name(&s.data.settings, &s.data.module_names, entry))
            .unwrap_or_else(|| first.module_name.clone());
        module_card(s, &first.module_id, &name, n, group.into_iter().map(&draw))
    });
    col().w_full().min_w(0.).gap(S12).children(cards)
}

fn refused_group(s: &App, parts: &[RefusedPart]) -> El {
    let p = &s.palette;
    let cards = parts.iter().map(|part| {
        let name = rules::refused_part_name(&s.data.settings, &s.data.module_names, part);
        let sentences = col()
            .w_full()
            .min_w(0.)
            .px(S16)
            .py(S10)
            .gap(S4)
            .children(part.sentences.iter().map(|words| caption(words, p)));
        module_card(s, &part.module_id, &name, 1, std::iter::once(sentences))
    });
    col()
        .w_full()
        .min_w(0.)
        .role("group")
        .label(rules::STAYS_SPOKEN)
        .child(section(rules::STAYS_AS_IT_IS, p))
        .child(col().w_full().min_w(0.).gap(S12).children(cards))
}

fn module_card(s: &App, module: &str, name: &str, n: usize, rows: impl Iterator<Item = El>) -> El {
    let p = &s.palette;
    let glyph = icons::module_icon(s.data.module_names.icon_name(module));
    let head = row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .px(S16)
        .py(S10)
        .center_y()
        .child(icon(glyph, 14., p.ink_2).a11y_hidden())
        .child(
            text(name)
                .font(TITLE)
                .color(p.ink)
                .role("heading")
                .label(name)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    col()
        .w_full()
        .min_w(0.)
        .child(frame(head, Edge::at(0, n + 1), p))
        .children(
            rows.enumerate()
                .map(|(i, el)| frame(el, Edge::at(i + 1, n + 1), p)),
        )
}

/// A setting the picked level would change: the level's sentence, what it
/// is set to now, and a mark where it gets looser.
fn change_row(p: &Palette, entry: &Entry, level: SafetyLevel) -> El {
    let looser = rules::direction(entry, level) == Direction::Loosens;
    let sets = entry.at(level).map_or("", |value| value.line.as_str());
    change_line(p, sets, &rules::now_words(entry), looser)
}

fn change_line(p: &Palette, sets: &str, now: &str, looser: bool) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(S16)
        .py(S10)
        .center_y()
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(
                    line(sets, ROW_SIZE, MEDIUM, p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(caption(&rules::now(now), p)),
        )
        .children(looser.then(|| tag(rules::LOOSER, p)))
}

/// A setting already as the level sets it: the level's sentence.
fn same_row(p: &Palette, entry: &Entry, level: SafetyLevel) -> El {
    let sets = entry.at(level).map_or("", |value| value.line.as_str());
    same_line(p, sets)
}

fn same_line(p: &Palette, sets: &str) -> El {
    row().w_full().min_w(0.).px(S16).py(SAME_PAD).child(
        line(sets, ROW_SIZE, REGULAR, p.ink_2)
            .min_w(0.)
            .wrap_anywhere(),
    )
}

fn tag(words: &str, p: &Palette) -> El {
    row()
        .h(CONTROL_CHIP)
        .px(TAG_PAD)
        .center_y()
        .radius(pill(CONTROL_CHIP))
        .fill(p.ask_wash)
        .border(1., p.ask_rule)
        .border_layout()
        .child(line(words, TAG_SIZE, MEDIUM, p.ask_ink).nowrap())
}

/// A notice the picked level carries, such as what Open gives up.
fn notice(p: &Palette, words: &str) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.ask_wash)
        .border(1., p.ask_rule)
        .border_layout()
        .child(
            icon(&icons::TRIANGLE_ALERT, 14., p.ask_ink)
                .mt(1.)
                .a11y_hidden(),
        )
        .child(
            line(words, CAPTION_SIZE, REGULAR, p.ink)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// A fold's head: its words and a chevron, opened and closed by a press or
/// Return.
fn fold(p: &Palette, key: &'static str, words: &str, open: bool, never: bool) -> El {
    row()
        .w_full()
        .min_w(0.)
        .pt(FOLD_TOP)
        .pb(S8)
        .child(fields::activate(
            fold_head(p, words, open),
            key,
            move |s: &mut App, _| source::fold(s, never),
        ))
}

/// The bar under the page while the picked level would change something:
/// what applying it does and takes, and the button that applies it. After
/// a press it says how the press went.
pub(super) fn foot(s: &App, _pane: u64) -> Option<El> {
    let p = &s.palette;
    let page = state(s);
    let levels = page.levels()?;
    let picked = page.picked();
    let review = page.drawn_review();
    let (n, check, has_writes) = if page.draws_legacy() {
        let n = rules::changes(levels, picked).len();
        (n, rules::check(levels, picked), n > 0)
    } else if let Some(Ok(review)) = review {
        (review.changes.len(), review.check, review.has_writes())
    } else {
        (0, rules::Check::MayAsk, false)
    };
    let said = page.said();
    if !has_writes && said.is_none() && (page.draws_legacy() || matches!(review, Some(Ok(_)))) {
        return None;
    }
    let name = |id: &str| {
        levels
            .entries
            .iter()
            .find(|entry| entry.module_id == id)
            .map(|entry| rules::module_name(&s.data.settings, &s.data.module_names, entry))
            .unwrap_or_else(|| alfonso_core::panes::settings::module_own_name(id))
    };
    let program = program_saving(s);
    let says: El = if page.waiting() {
        line(rules::waiting(), ROW_SIZE, REGULAR, p.ink)
            .min_w(0.)
            .wrap_anywhere()
    } else if program {
        line(rules::PROGRAM_SAVING, ROW_SIZE, REGULAR, p.ink)
            .min_w(0.)
            .wrap_anywhere()
    } else if let Some(said) = said.filter(|_| !page.busy()) {
        let words = said.words(&name);
        if said.fault() {
            line(&words, ROW_SIZE, REGULAR, p.danger)
                .label(&words)
                .min_w(0.)
                .wrap_anywhere()
        } else {
            line(&words, ROW_SIZE, REGULAR, p.ink)
                .min_w(0.)
                .wrap_anywhere()
        }
    } else {
        let words = if let Some(Err(why)) = review {
            why.to_owned()
        } else if !page.draws_legacy() && review.is_none() {
            rules::READING_REVIEW.to_owned()
        } else if n == 0 && has_writes {
            rules::only_written_down(picked)
        } else {
            rules::foot_words(picked, n, check)
        };
        line(words, ROW_SIZE, REGULAR, p.ink)
            .min_w(0.)
            .wrap_anywhere()
    };
    let label = rules::apply_button(picked, check);
    let drawn = (!page.legacy_review()).then(|| page.operation()).flatten();
    Some(
        bar()
            .child(dot(p))
            .child(says.grow(1.).shrink())
            .children(has_writes.then(|| {
                fields::activate(
                    button(
                        APPLY,
                        &label,
                        Weight::Primary,
                        Size::Form,
                        page.operation().is_none() || program,
                        p,
                    ),
                    APPLY,
                    move |s: &mut App, tx| source::press_apply(s, APPLY, drawn.as_ref(), tx),
                )
            })),
    )
}
