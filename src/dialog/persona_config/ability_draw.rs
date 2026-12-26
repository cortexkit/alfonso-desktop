//! What an ability's row holds once it is open, in the one list of the
//! Abilities page (`super::one_list`): its publisher, version and whether it can
//! make changes; the tick that lets the Alfonso make changes, with where and how
//! it may under it; and its lists, each with its label, how many may be picked,
//! and a check (a radio for a list that takes exactly one) for each option, with
//! the option's detail on a quiet line under its label when the source gives
//! one. A list long enough to search shows how many are picked in place of how
//! many may be, the options that must stand alone ("All chats"), a search field,
//! and the rest in a box that scrolls and builds only the rows near sight. A
//! section that is typed has a field instead ([`super::typed`]). A line in the
//! warning colour says when nothing arrives now, as when Mail is closed on its
//! computer. Where the last call or the choices were refused, it says why; for
//! one that can't run on its computer, why, and on this computer what the person
//! can do; and for one that is off but not confirmed yet, a quiet line that says
//! so, with Check again beside it.

use std::rc::Rc;

use alfonso_core::panes::persona_config::Check;
use alfonso_core::panes::persona_config::abilities::{
    self as rules, AbilityRow, ChangesTick, Entry, PickList, PickOption, Unusable, search,
};
use rune::{
    Cursor, El, GrowthSpec, LiveRegion, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row,
    text_input,
};
use rune_kit::ScrollBar as _;

use super::draw::{check_glyph, words};
use super::grant_batch::CHECK_AGAIN;
use super::{
    AccessAt, Opened, ability_key_at, ability_search, ability_search_mut, check_ability_again,
    clear_ability_search, pick_ability, toggle_changes, typed,
};
use crate::dialog::{BODY_TAB, frame_text};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::scale::{
    CONTROL_REGULAR, PACKAGE_PICK_SEARCH, RADIUS_CHIP, RADIUS_CONTROL, S2, S4, S8, S10, S12, S16,
    S24,
};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon};

/// The lines under a row's name, which the scale has no style for.
pub(super) const ROW_SIZE: f32 = 12.;
pub(super) const ROW_LINE: f32 = 17.;
/// A list's label, its options' labels and the line in place of the rows.
const LIST_SIZE: f32 = 12.5;
/// The room above and below the line in place of the rows.
const QUIET_PAD: f32 = 14.;
/// One option's row of a list.
const OPTION_HEIGHT: f32 = 30.;
/// A check's square and a radio's circle, and the radio's dot.
const MARK: f32 = 16.;
const MARK_ROUND: f32 = MARK / 2.;
const DOT: f32 = 6.;
const DOT_ROUND: f32 = DOT / 2.;
/// The alert sign before a refusal, and the check in a picked mark.
const SIGN: f32 = 12.;
/// An option's row with its detail under its label: one line taller.
const OPTION_DETAILED: f32 = OPTION_HEIGHT + ROW_LINE;
/// The room over the label in an option's row with a detail, which puts
/// the label where a row without one centres it.
const LABEL_ROOM: f32 = (OPTION_HEIGHT - ROW_LINE) / 2.;
/// The room over the check beside a label and its detail, which centres
/// the check on the label's line.
const MARK_ROOM: f32 = (ROW_LINE - MARK) / 2.;
/// The search over a long list, as tall as the Catalog review's search
/// over the Fonsos a plugin may serve, and its magnifier.
const SEARCH_HEIGHT: f32 = PACKAGE_PICK_SEARCH;
const SEARCH_GLYPH: f32 = S16;
/// The most room the rows of a long list take before they scroll: five
/// rows with a detail.
const LONG_LIST_ROOM: f32 = 5. * OPTION_DETAILED;
/// How far a search's box scrolls back as what is typed changes: well
/// past its top, so it always lands on the first row found.
const TO_TOP: i32 = -1_000;

/// A line in place of the rows: not read yet, why the read failed, or none
/// installed. The Flows and Skills tabs say they have none with it too.
pub(super) fn quiet(s: &App, key: &str, line: &str) -> El {
    col()
        .key(key)
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(QUIET_PAD)
        .child(words(line, LIST_SIZE, ROW_LINE, REGULAR, s.palette.ink_3))
}

/// How the lists of an ability stand under it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Plain,
    /// Faint and out of reach: the ability is switched off.
    Quiet,
}

/// How strongly lists that are out of reach show.
const QUIET: f32 = 0.5;

/// Everything a row says and offers under its ability's title.
pub(super) fn details(
    s: &InWindow,
    opened: &Opened,
    shown: &AbilityRow,
    at: &AccessAt,
    look: Look,
) -> Vec<El> {
    let p = &s.palette;
    let reach = |part: El| match look {
        Look::Quiet => part.inert().opacity(QUIET),
        Look::Plain => part,
    };
    let key = |part: &str| ability_key_at(at, &shown.ability, part);
    // A publisher's or a list's one long word breaks anywhere rather than run
    // past the card.
    [words(shown.line.clone(), ROW_SIZE, ROW_LINE, REGULAR, p.ink_3).wrap_anywhere()]
        .into_iter()
        .chain(
            shown
                .unusable
                .as_ref()
                .map(|unusable| unusable_lines(s, &key("unavailable"), unusable)),
        )
        .chain(
            shown.source.clone().map(|line| {
                words(line, ROW_SIZE, ROW_LINE, REGULAR, p.page_warning).wrap_anywhere()
            }),
        )
        .chain(
            shown
                .changes
                .as_ref()
                .map(|tick| reach(changes_row(s, &shown.ability, tick, at))),
        )
        .chain(
            shown
                .lists
                .clone()
                .map(|lists| reach(lists_block(s, opened, &shown.ability, lists, at))),
        )
        .chain(
            shown
                .note
                .clone()
                .map(|note| words(note, ROW_SIZE, ROW_LINE, REGULAR, p.ink_2)),
        )
        .chain(
            shown
                .unconfirmed
                .clone()
                .map(|line| unconfirmed(s, &shown.ability, line, at)),
        )
        .chain(
            shown
                .refused
                .as_deref()
                .map(|why| refusal(s, key("refused"), why)),
        )
        .collect()
}

/// Why a row's last call was refused, in full, with the sign of an alert.
pub(super) fn refusal(s: &App, key: String, why: &str) -> El {
    let p = &s.palette;
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .gap(S4)
        .pt(S2)
        .items_start()
        .child(
            el().pt(S2)
                .child(icon(&icons::CIRCLE_ALERT, SIGN, p.danger).a11y_hidden()),
        )
        .child(
            words(why, ROW_SIZE, ROW_LINE, REGULAR, p.danger)
                .wrap_anywhere()
                .grow(1.)
                .shrink(),
        )
}

/// Why an ability can't run on its computer, and what the person can do,
/// as quiet lines that wrap under its row's line, under the key `key`.
fn unusable_lines(s: &App, key: &str, unusable: &Unusable) -> El {
    let p = &s.palette;
    col()
        .key(key)
        .w_full()
        .min_w(0.)
        .child(words(
            unusable.why.clone(),
            ROW_SIZE,
            ROW_LINE,
            REGULAR,
            p.ink_2,
        ))
        .children(
            unusable
                .remedy
                .map(|remedy| words(remedy, ROW_SIZE, ROW_LINE, REGULAR, p.ink_2)),
        )
}

/// The line of an ability that is off but not confirmed yet, in the colour
/// a row's other notes take, with the press that reads the list again. A
/// screen reader says the line when it appears: the page stays open after
/// Save only to show it.
fn unconfirmed(s: &App, ability: &str, line: String, at: &AccessAt) -> El {
    let p = &s.palette;
    let drawn = at.clone();
    let again = crate::ui::pressable(
        row()
            .key(ability_key_at(at, ability, "check-again"))
            .h(CONTROL_REGULAR)
            .px(S12)
            .center_y()
            .radius(RADIUS_CONTROL)
            .role("button")
            .label(CHECK_AGAIN)
            .focusable(true)
            .tab_index(BODY_TAB)
            .keyboard_focus_only()
            .press_on_return()
            .fill(p.sheet)
            .border(1., p.control_rule)
            .border_layout()
            .hover(p.sheet_3)
            .cursor(Cursor::Pointer)
            .child(frame_text(CHECK_AGAIN, ROW_SIZE, S16, MEDIUM, p.ink)),
        move |s, tx| check_ability_again(s, &drawn, tx),
    );
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(
            words(line.clone(), ROW_SIZE, ROW_LINE, REGULAR, p.ink_2)
                .key(ability_key_at(at, ability, "unconfirmed"))
                .role("status")
                .live_region(LiveRegion::Polite)
                .label(line)
                .wrap_anywhere()
                .grow(1.)
                .shrink(),
        )
        .child(again)
}

/// The tick that lets the Alfonso make changes, over the ability's lists: its
/// words, and under them where it may and that it asks first. The whole row is
/// pressed, as an option of a list is, but its check is drawn as the ability's
/// own: it stands on the row's fill, where an option's fainter edge is lost.
fn changes_row(s: &App, ability: &str, tick: &ChangesTick, at: &AccessAt) -> El {
    let p = &s.palette;
    let face = row()
        .key(ability_key_at(at, ability, "changes"))
        .w_full()
        .min_w(0.)
        .mt(S8)
        .gap(S10)
        .items_start()
        .role("checkbox")
        .label(tick.label.clone())
        .description(tick.detail.clone())
        .checked(tick.on)
        .focusable(tick.checkable)
        .disabled(!tick.checkable)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .child(check_glyph(s, if tick.on { Check::On } else { Check::Off }))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .child(words(rules::CHANGES, LIST_SIZE, ROW_LINE, REGULAR, p.ink))
                .child(
                    words(tick.detail.clone(), ROW_SIZE, ROW_LINE, REGULAR, p.ink_3)
                        .wrap_anywhere(),
                ),
        );
    if !tick.checkable {
        return face.cursor(Cursor::Default);
    }
    let (ability, at) = (ability.to_owned(), at.clone());
    crate::ui::pressable(face.cursor(Cursor::Pointer), move |s, tx| {
        toggle_changes(s, &ability, &at, tx);
    })
}

/// An ability's lists, on a row of the list read at `at`.
fn lists_block(
    s: &InWindow,
    opened: &Opened,
    ability: &str,
    lists: Vec<PickList>,
    at: &AccessAt,
) -> El {
    let p = &s.palette;
    let mut first_field = Some(typed::first_field_key(at, ability));
    let block = col()
        .key(ability_key_at(at, ability, "lists"))
        .w_full()
        .min_w(0.)
        .mt(S8)
        .gap(S8);
    block.children(lists.into_iter().map(move |list| {
        if let Some(entry) = &list.entry {
            let section = typed::section(s, opened, ability, (&list, entry), at);
            return match first_field.take_if(|_| matches!(entry, Entry::Field(_))) {
                Some(key) => section.key(key),
                None => section,
            };
        }
        if list.search.is_some() {
            return searched_list(s, opened, ability, list, at);
        }
        let hint = frame_text(list.hint.clone(), ROW_SIZE, ROW_LINE, REGULAR, p.ink_3);
        col()
            .w_full()
            .min_w(0.)
            .child(list_head(s, &list.label, Some(hint)))
            .children(
                list.options
                    .iter()
                    .map(|option| pick(s, ability, &list, option, at)),
            )
    }))
}

/// A list's label, with `end` at the row's end: how many may be picked, or
/// how many are.
pub(super) fn list_head(s: &App, label: &str, end: Option<El>) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            // A label of one long word breaks anywhere rather than push the
            // words at the end out of sight.
            words(label, LIST_SIZE, ROW_LINE, SEMIBOLD, s.palette.ink)
                .wrap_anywhere()
                .grow(1.)
                .shrink(),
        )
        .children(end)
}

/// A list long enough to search: its label, with how many are picked; the
/// options that must stand alone, which stay in sight whatever is typed;
/// then the search field over a box of the rest, narrowed to what is
/// typed. A list that offers nothing besides the options that stand alone
/// says so in its own words in place of the search and the box.
fn searched_list(
    s: &InWindow,
    opened: &Opened,
    ability: &str,
    list: PickList,
    at: &AccessAt,
) -> El {
    let p = &s.palette;
    let edit = ability_search(opened, ability, &list.key);
    let found = search::found(&list, edit.map_or("", |edit| edit.text.as_str()));
    let count = found.count.clone().map(|count| {
        frame_text(count.clone(), ROW_SIZE, ROW_LINE, REGULAR, p.ink_3)
            .key(ability_key_at(at, ability, &format!("count-{}", list.key)))
            .role("status")
            .label(count)
    });
    let drawn = col()
        .w_full()
        .min_w(0.)
        .child(list_head(s, &list.label, count))
        .children(
            found
                .alone
                .iter()
                .map(|&i| pick(s, ability, &list, &list.options[i], at)),
        );
    let none_key = ability_key_at(at, ability, &format!("none-{}", list.key));
    let none = |line: String| none_line(s, none_key, line);
    if !found.searches {
        return drawn.children(found.none.clone().map(none));
    }
    let box_key = ability_key_at(at, ability, &format!("found-{}", list.key));
    let whole: f32 = list
        .options
        .iter()
        .filter(|option| !option.alone)
        .map(option_height)
        .sum();
    let field = search_field(s, edit, (ability, &list.key), at, &box_key);
    let group = col()
        .key(box_key.clone())
        .role("group")
        .label(list.label.clone());
    let rows = found_rows(ability, list, found.shown, at, &box_key);
    drawn
        .child(row().w_full().min_w(0.).pt(S4).pb(S8).child(field))
        .child(
            // As tall as the whole list allows, whatever is typed, so the
            // search and the foot stand still as each key narrows it.
            group
                .w_full()
                .min_w(0.)
                .h(whole.min(LONG_LIST_ROOM))
                .scroll(ScrollSpec::default())
                .child(rows.unwrap_or_else(|| none(found.none.clone().unwrap_or_default())))
                .scroll_bar(&s.kit),
        )
}

/// The search over the list `list` of `ability`, showing `edit`'s words.
/// Typing scrolls the box `found` back to its first row.
fn search_field(
    s: &InWindow,
    edit: Option<&TextEdit>,
    (ability, list): (&str, &str),
    at: &AccessAt,
    found: &str,
) -> El {
    let window = s.id();
    let spare = TextEdit::default();
    let named = (ability.to_owned(), list.to_owned());
    let cleared = named.clone();
    let key = |part: &str| ability_key_at(at, ability, &format!("{part}-{list}"));
    search_box(
        s,
        (edit.unwrap_or(&spare), search::SEARCH),
        [key("search"), key("search-clear")],
        found.to_owned(),
        move |s| ability_search_mut(s, window, (&named.0, &named.1)),
        move |s, tx| clear_ability_search(s, (&cleared.0, &cleared.1), tx),
    )
}

/// A search field with what is typed in `edit`, or `words` before anything is,
/// and a press that empties it: `keys` names both. Typing scrolls what `list` names back
/// to its first row.
pub(super) fn search_box(
    s: &InWindow,
    (edit, words): (&TextEdit, &'static str),
    keys: [String; 2],
    list: String,
    editor: impl Fn(&mut App) -> Option<&mut TextEdit> + 'static,
    clear: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let [key, clear_key] = keys;
    let typed = !edit.text.is_empty();
    row()
        .w_full()
        .min_w(0.)
        .h(SEARCH_HEIGHT)
        .center_y()
        .gap(S8)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet_2)
        .child(icon(&icons::SEARCH, SEARCH_GLYPH, p.ink_3).a11y_hidden())
        .child(
            text_input(edit, TextStyle::new(LIST_SIZE, REGULAR).lh(ROW_LINE))
                .key(key)
                .label(words)
                .single_line()
                .placeholder(words, p.ink_3)
                .color(p.ink)
                .caret(p.ink, p.text_selection)
                .min_w(0.)
                .grow(1.)
                .tab_index(BODY_TAB)
                .on_input_change(move |_: &mut App, tx: &mut Tx| {
                    tx.scroll_page(list.clone(), TO_TOP);
                })
                .on_edit(move |s: &mut App| s.editor_or_spare(&editor)),
        )
        .children(typed.then(|| {
            crate::ui::pressable(
                row()
                    .key(clear_key)
                    .role("button")
                    .label(search::CLEAR)
                    .focusable(true)
                    .tab_index(BODY_TAB)
                    .cursor(Cursor::Pointer)
                    .size(S24, S24)
                    .center()
                    .child(icon(&icons::CIRCLE_X, SEARCH_GLYPH, p.ink_2).a11y_hidden()),
                clear,
            )
        }))
}

/// The options a search found, each row built only as it nears sight, in
/// the box `key`; none when it found nothing.
fn found_rows(
    ability: &str,
    list: PickList,
    shown: Vec<usize>,
    at: &AccessAt,
    key: &str,
) -> Option<El> {
    if shown.is_empty() {
        return None;
    }
    // The row, key and height callbacks must all refer to the same snapshot
    // even if the person edits the search while a frame is being drawn.
    struct Rows {
        list: PickList,
        shown: Vec<usize>,
        ability: String,
        at: AccessAt,
    }
    impl Rows {
        fn option(&self, i: usize) -> &PickOption {
            &self.list.options[self.shown[i]]
        }
    }
    let rows = Rc::new(Rows {
        list,
        shown,
        ability: ability.to_owned(),
        at: at.clone(),
    });
    let keys = rows.clone();
    let heights = rows.clone();
    Some(
        col()
            .key(format!("{key}-rows"))
            .w_full()
            .min_w(0.)
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows.shown.len(),
                OPTION_DETAILED,
                move |_: &App, i| {
                    pick_key(&keys.at, &keys.ability, &keys.list.key, &keys.option(i).id).into()
                },
                move |s: &App, i| pick(s, &rows.ability, &rows.list, rows.option(i), &rows.at),
            )
            .virtual_row_heights(move |_: &App, i| option_height(heights.option(i))),
    )
}

/// The line in place of a long list's rows: its own words when it offers
/// nothing to search, or "No matches".
fn none_line(s: &App, key: String, line: String) -> El {
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .h(OPTION_HEIGHT)
        .center_y()
        .child(words(line, LIST_SIZE, ROW_LINE, REGULAR, s.palette.ink_3))
}

/// How tall an option's row stands: one line taller with a detail.
fn option_height(option: &PickOption) -> f32 {
    if option.detail.is_some() {
        OPTION_DETAILED
    } else {
        OPTION_HEIGHT
    }
}

/// The key of one option's row of the list `list` of `ability`.
fn pick_key(at: &AccessAt, ability: &str, list: &str, id: &str) -> String {
    ability_key_at(at, ability, &format!("pick-{list}-{id}"))
}

/// One option of a list: a check, or a radio in a list that takes exactly
/// one, and its label. An option with a detail has it on a quiet line
/// under the label, cut short rather than wrapped, with the check beside
/// the label.
fn pick(s: &App, ability: &str, list: &PickList, option: &PickOption, at: &AccessAt) -> El {
    let p = &s.palette;
    let (ability, key, id) = (ability.to_owned(), list.key.clone(), option.id.clone());
    let drawn = at.clone();
    let label = frame_text(option.label.clone(), LIST_SIZE, ROW_LINE, REGULAR, p.ink)
        .min_w(0.)
        .shrink()
        .truncate();
    let face = row()
        .key(pick_key(at, &ability, &list.key, &option.id))
        .w_full()
        .min_w(0.)
        .gap(S10)
        .role(if list.one { "radio" } else { "checkbox" })
        .checked(option.picked)
        .focusable(true)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer);
    let face = match &option.detail {
        None => face
            .h(OPTION_HEIGHT)
            .center_y()
            .label(option.label.clone())
            .child(mark(s, option.picked, list.one))
            .child(label),
        Some(detail) => face
            .h(OPTION_DETAILED)
            .items_start()
            .pt(LABEL_ROOM)
            .label(format!("{}, {detail}", option.label))
            .child(el().pt(MARK_ROOM).child(mark(s, option.picked, list.one)))
            .child(
                col().grow(1.).min_w(0.).shrink().child(label).child(
                    frame_text(detail.clone(), ROW_SIZE, ROW_LINE, REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
            ),
    };
    crate::ui::pressable(face, move |s, tx| {
        pick_ability(s, &ability, (&key, &id), &drawn, tx);
    })
}

/// The square of a check, or the circle of a radio, filled when picked.
fn mark(s: &App, on: bool, one: bool) -> El {
    let p = &s.palette;
    let shape = row()
        .size(MARK, MARK)
        .radius(if one { MARK_ROUND } else { RADIUS_CHIP })
        .center()
        .border(1.5, if on { p.picked_mark } else { p.rule_2 })
        .border_layout()
        .fill(if on { p.picked_mark } else { p.sheet })
        .a11y_hidden();
    match (on, one) {
        (false, _) => shape,
        (true, true) => shape.child(row().size(DOT, DOT).radius(DOT_ROUND).fill(p.sheet)),
        (true, false) => shape.child(icon(&icons::CHECK, SIGN, p.sheet)),
    }
}
