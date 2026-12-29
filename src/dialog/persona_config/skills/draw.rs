//! The Skills tab: the line saying what the three choices do, why any skills
//! are missing, then one card of rows, or one line in its place. A row has the
//! skill's title over its source and what else is to be said of it, and at its
//! right end the reset arrow, the three choices and the arrow that shows the
//! skill's full reference. The room before the choices is kept on every row,
//! with the reset arrow, a lock or nothing in it, so the choices of all rows
//! stand in one column. In narrow space the right end goes under the words,
//! which are never cut.
//!
//! Each row paints its own slice of the card, so Rune can build just the rows
//! near sight.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::rc::Rc;

use alfonso_core::panes::persona_config::Item;
use alfonso_core::panes::persona_config::skills::{
    SKILL_MODES, SharedProvenance, SkillAction, SkillRow,
};
use rune::{Cursor, El, GrowthSpec, KeyEvent, TextStyle, Tx, col, el, row};
use rune_kit::SegmentedControl;

use super::{
    NONE, NOT_AVAILABLE, ROWS, about, action_label, action_words, changeable, confirm,
    details_label, explained, mode_word, named, notices, pick, reset, reset_label, reset_words,
    resets, row_label, skill_key, walk,
};
use crate::dialog::details::window::cards::{TITLE_LINE, marked};
use crate::dialog::persona_config::ability_draw::quiet;
use crate::dialog::persona_config::draw::{about_line, card, card_slice, held, words};
use crate::dialog::persona_config::flows::Place;
use crate::dialog::persona_config::{Opened, toggle_open};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight, button};
use crate::ui::icon;
use crate::ui::scale::{
    FLOW_SECONDARY, FLOW_TITLE, RADIUS_CARD, RADIUS_CHIP, RADIUS_CONTROL, S2, S4, S6, S8, S12, S16,
};

/// About the height of a row with one line under its source: too low a
/// guess makes Rune build rows far out of sight.
const ESTIMATE: f32 = 70.;
/// How far beyond the panel Rune keeps rows built, in heights of the panel,
/// and how near the end of those the panel may come before more are built.
/// Tab goes only to rows that are built, and a skill whose name and reason
/// run on may be several hundred points tall with its controls at its top:
/// with less room, Tab could go from it past the rest of the list to the
/// foot.
const OVERSCAN: f32 = 1.;
const EDGE: f32 = 0.75;
/// The least room a row's words take beside its choices. With less, the
/// choices go under them.
const WORDS_LEAST: f32 = 240.;
/// The reset arrow's square, as Settings draws its own, and the lock's room
/// in the same place.
const RESET: f32 = 26.;
const RESET_GLYPH: f32 = 14.;
/// The square of the arrow that opens a row, as on the Tools tab.
const OPENER: f32 = 20.;
const OPENER_GLYPH: f32 = 14.;
const LOCK: f32 = 12.;
const NOTICE_GLYPH: f32 = 12.;

/// The tab's content for the Alfonso named `name`.
pub(in crate::dialog::persona_config) fn section(
    s: &InWindow,
    opened: &Opened,
    name: &str,
) -> Vec<El> {
    let Some(draft) = &opened.draft else {
        return Vec::new();
    };
    let line = |line: &str| card(s, [quiet(s, "persona-config-nothing", line)]);
    let Some(inventory) = draft.read().skill_inventory.as_deref() else {
        return vec![line(NOT_AVAILABLE)];
    };
    if inventory.is_empty() {
        return vec![line(NONE)];
    }
    let p = &s.palette;
    let missing = notices(inventory);
    let listed = !inventory.items.is_empty();
    let shared = SharedProvenance::from_items(&inventory.items, opened.persona.as_deref());
    let about = listed.then(|| {
        let mut about = about(name);
        if let Some(provenance) =
            combined(shared.source.as_deref(), shared.recommendation.as_deref())
        {
            about.words.push_str(" · ");
            about.words.push_str(&provenance);
        }
        about_line(s, &about.words, &about.strong)
    });
    let notes = col()
        .w_full()
        .min_w(0.)
        .px(S4)
        .gap(S8)
        .children(about)
        .children(missing.into_iter().enumerate().map(|(at, notice)| {
            row()
                .key(format!("persona-config-skills-missing-{at}"))
                .w_full()
                .min_w(0.)
                .gap(S4)
                .items_start()
                .child(
                    el().pt(S2)
                        .child(icon(&icons::CIRCLE_ALERT, NOTICE_GLYPH, p.warn).a11y_hidden()),
                )
                .child(
                    said(notice, FLOW_SECONDARY, p.page_warning)
                        .wrap_anywhere()
                        .grow(1.)
                        .shrink(),
                )
        }));
    vec![
        col()
            .key("persona-config-skills")
            .w_full()
            .min_w(0.)
            .gap(S12)
            .child(notes)
            .children(listed.then(|| rows(s, opened, shared))),
    ]
}

/// The rows, built from the draft as it stands at this draw: Rune builds
/// those in sight later, and a row must never show one read under another's
/// key.
fn rows(s: &InWindow, opened: &Opened, shared: SharedProvenance) -> El {
    let draft = Rc::new(opened.draft.clone().expect("rows are drawn over a draft"));
    let ids: Rc<[String]> = draft.skill_rows().map(|row| row.skill.id.clone()).collect();
    let drawn = Drawn {
        inside: opened.inside(),
        changeable: changeable(s, opened),
        persona: opened.persona.clone(),
        open: opened.opened.clone(),
        shared,
    };
    let window = s.id();
    let count = ids.len();
    let (keys, walked) = (ids.clone(), ids);
    col()
        .key(ROWS)
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .on_key_preview(move |_: &mut App, ev: &KeyEvent, tx: &mut Tx| walk(&walked, ev, tx))
        .virtual_rows(
            count,
            ESTIMATE,
            move |_: &App, at| Cow::Owned(skill_key(&keys[at], "row")),
            move |s: &App, at| {
                let inventory = draft.read().skill_inventory.as_deref();
                let skill = &inventory.expect("the rows' own inventory").items[at];
                let place = Place {
                    first: at == 0,
                    last: at + 1 == count,
                    end: false,
                    rule: at > 0,
                };
                let shown = draft.skill_row(skill);
                skill_row(&InWindow::new(s, window), &shown, &drawn, place)
            },
        )
        .virtual_overscan(OVERSCAN, EDGE)
}

/// What every row is drawn with besides the skill.
struct Drawn {
    /// The list stands on a page of the details' window.
    inside: bool,
    /// Whether a skill may be changed now.
    changeable: bool,
    /// The persona's title.
    persona: Option<String>,
    /// The items the person opened, the skills among them.
    open: BTreeSet<Item>,
    shared: SharedProvenance,
}

/// Words that wrap to as many lines as they take.
fn said(value: impl Into<String>, style: TextStyle, ink: rune::Color) -> El {
    words(value, style.size, style.line_px(), style.weight, ink)
}

fn combined(source: Option<&str>, note: Option<&str>) -> Option<String> {
    match (source, note) {
        (Some(source), Some(note)) => Some(format!("{source} · {note}")),
        (Some(words), None) | (None, Some(words)) => Some(words.to_owned()),
        (None, None) => None,
    }
}

fn skill_row(s: &InWindow, shown: &SkillRow<'_>, drawn: &Drawn, place: Place) -> El {
    let p = &s.palette;
    let skill = shown.skill;
    let reference = skill.source.reference.as_deref();
    let open = drawn.open.contains(&Item::skill(&skill.id));
    let source = drawn
        .shared
        .source
        .is_none()
        .then_some(skill.source.label.as_str());
    let note = drawn
        .shared
        .recommendation
        .is_none()
        .then(|| shown.persona_note(drawn.persona.as_deref()))
        .flatten();
    let more = [
        source.is_some() || note.is_some(),
        explained(shown).is_some() || shown.action.is_some(),
        resets(shown).is_some(),
        shown.prompt_status().is_some(),
    ]
    .into_iter()
    .filter(|shown| *shown)
    .count();
    let ends = row()
        .gap(S6)
        .center_y()
        .child(before_choices(s, shown, drawn))
        .child(held(choices(s, shown), !drawn.changeable && !shown.locked))
        .child(match reference {
            Some(_) => opener(s, shown, open),
            None => el().w(OPENER).a11y_hidden(),
        });
    let face = row().w_full().min_w(0.).flex_wrap().gap(S8).justify_end();
    // Keep the controls at the top when several lines sit below the title.
    let face = if more <= 2 {
        face.center_y()
    } else {
        face.items_start()
    };
    let inner = col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .px(S16)
        .py(S12)
        .child(
            face.child(row_words(s, shown, drawn, source, note.as_deref()))
                .child(ends),
        )
        .children(
            reference
                .filter(|_| open)
                .map(|reference| reference_box(s, &skill.id, reference)),
        );
    let inner = if drawn.inside && shown.pending.is_some() {
        marked(s, inner, TITLE_LINE)
    } else {
        inner
    };
    card_slice(
        s,
        place,
        S16,
        shown.pending.is_some().then_some(p.picked_wash),
        inner,
    )
}

/// The skill's title, its source and what else is to be said of it. The
/// keyboard comes here with Up and Down, and passes it with Tab; a screen
/// reader hears the row as one there, so the lines in it are not heard
/// again one by one.
fn row_words(
    s: &App,
    shown: &SkillRow<'_>,
    drawn: &Drawn,
    source: Option<&str>,
    note: Option<&str>,
) -> El {
    let p = &s.palette;
    let skill = shown.skill;
    let line = |words: String| {
        said(words, FLOW_SECONDARY, p.ink_3)
            .wrap_anywhere()
            .a11y_hidden()
    };
    // Why the row stands as it does is worth reading before the rest, and
    // the control that settles it stands beside it.
    let explained = explained(shown).map(|words| {
        said(words, FLOW_SECONDARY, p.ink_2)
            .key(skill_key(&skill.id, "why"))
            .wrap_anywhere()
            .shrink()
            .a11y_hidden()
    });
    let action = shown
        .action
        .map(|action| action_button(s, shown, action, drawn));
    let settled = (explained.is_some() || action.is_some()).then(|| {
        row()
            .min_w(0.)
            .flex_wrap()
            .gap(S8)
            .center_y()
            .children(explained)
            .children(action)
    });
    col()
        .key(skill_key(&skill.id, "words"))
        .role("group")
        .label(row_label(shown, source, note))
        .focusable(true)
        .tab_index(-1)
        .keyboard_focus_only()
        .radius(RADIUS_CHIP)
        .grow(1.)
        .min_w(WORDS_LEAST)
        .gap(S2)
        .child(
            said(skill.title.clone(), FLOW_TITLE, p.ink)
                .key(skill_key(&skill.id, "title"))
                .wrap_anywhere()
                .a11y_hidden(),
        )
        .children(combined(source, note).map(line))
        .children(settled)
        .children(resets(shown).map(line))
        .children(shown.prompt_status().map(|status| line(status.to_owned())))
}

/// What stands before a row's choices: the reset arrow of a skill with a
/// saved choice over its default, a lock on one the person can't change,
/// or the same room left empty.
fn before_choices(s: &App, shown: &SkillRow<'_>, drawn: &Drawn) -> El {
    let p = &s.palette;
    let room = row().size(RESET, RESET).center();
    if shown.locked {
        return room
            .key(skill_key(&shown.skill.id, "lock"))
            .a11y_hidden()
            .child(icon(&icons::LOCK, LOCK, p.ink_3));
    }
    let Some(default) = shown.reset_to else {
        return room.a11y_hidden();
    };
    let id = shown.skill.id.clone();
    let arrow = crate::ui::pressable(
        room.key(skill_key(&id, "reset"))
            .role("button")
            .label(reset_label(shown.skill, default))
            .help(reset_words(default))
            .radius(RADIUS_CONTROL)
            .focusable(true)
            .keyboard_focus_only()
            .hover(p.sheet_3)
            .cursor(Cursor::Pointer)
            .child(
                icon(icons::module_icon(Some("rotate-ccw")), RESET_GLYPH, p.ink_3).a11y_hidden(),
            ),
        move |s, tx| reset(s, &id, tx),
    );
    held(arrow, !drawn.changeable)
}

/// Off, Search and Pinned; those the skill doesn't offer can't be picked,
/// and none is selected where nothing tells which one it stands at.
fn choices(s: &App, shown: &SkillRow<'_>) -> El {
    let picked = shown
        .selected
        .and_then(|picked| SKILL_MODES.iter().position(|mode| *mode == picked));
    let mut control = SegmentedControl::new(&SKILL_MODES.map(mode_word), picked)
        .label(named(shown.skill))
        .hug();
    for (at, offered) in shown.enabled.iter().enumerate() {
        if !offered {
            control = control.segment_state(at, rune_kit::State::Disabled);
        }
    }
    let id = shown.skill.id.clone();
    control
        .on_pick(move |s: &mut App, at, tx| pick(s, &id, at, tx))
        .build(&s.kit)
        .key(skill_key(&shown.skill.id, "choices"))
}

/// The control that saves the choice already in effect. The choice itself
/// shows as picked, and a press on one that is picked may never arrive.
fn action_button(s: &App, shown: &SkillRow<'_>, does: SkillAction, drawn: &Drawn) -> El {
    let id = shown.skill.id.clone();
    let control = button(
        &s.palette,
        &action_words(does),
        Weight::Plain,
        Size::Compact,
        true,
    )
    .key(skill_key(&id, "action"))
    .label(action_label(shown.skill, does));
    let control = crate::ui::pressable(control, move |s, tx| confirm(s, &id, does, tx));
    held(control, !drawn.changeable)
}

/// The arrow that shows the skill's reference. It changes nothing, so it
/// takes a press whatever the read.
fn opener(s: &App, shown: &SkillRow<'_>, open: bool) -> El {
    let p = &s.palette;
    let item = Item::skill(&shown.skill.id);
    crate::ui::pressable(
        row()
            .key(skill_key(&shown.skill.id, "open"))
            .size(OPENER, OPENER)
            .center()
            .radius(RADIUS_CHIP)
            .role("button")
            .label(details_label(shown.skill))
            .expanded(open)
            .focusable(true)
            .keyboard_focus_only()
            .hover(p.sheet_3)
            .cursor(Cursor::Pointer)
            .child(
                icon(
                    if open {
                        &icons::CHEVRON_DOWN
                    } else {
                        &icons::CHEVRON_RIGHT
                    },
                    OPENER_GLYPH,
                    p.ink_4,
                )
                .a11y_hidden(),
            ),
        move |s, tx| toggle_open(s, &item, tx),
    )
}

/// The skill's reference, just as Agent Coordination gives it.
fn reference_box(s: &App, id: &str, reference: &str) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S8)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .child(
            said(reference, FLOW_SECONDARY, p.ink_2)
                .key(skill_key(id, "reference"))
                .wrap_anywhere()
                .selectable(true),
        )
}
