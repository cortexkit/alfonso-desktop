//! The Options tab of the persona editor: the heading and Add option…, the
//! options a base gives (read only, under the base's name), then the persona's
//! own options, each with Edit….
//!
//! An option a preview says the instructions don't read is marked, with a
//! button to the Instructions tab, where the author connects a sentence to it.
//! While no preview has said, nothing is marked. A persona with no options says
//! so; options the app doesn't know (a copy's, or an edit's before its read)
//! show a dash.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::Tab;
use alfonso_core::panes::persona_template::options::{
    ADD_OPTION, BaseGroup, EDIT, GO_TO_INSTRUCTIONS, HEADING, NO_OPTIONS, NO_OPTIONS_HELP,
    NOT_USED, NOT_USED_HELP, OptionRow, Use, choices_words, default_words,
};
use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::{add_key, edit_key, instructions_key, key, open};
use crate::dialog::BODY_TAB;
use crate::dialog::persona_editor::{Opened as Editor, pick_tab, tab_key};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::CONTROL_REGULAR;
use crate::ui::{REGULAR, SEMIBOLD};

/// The room above the heading under the tabs, and the heading's own room down
/// to the rule under it, (the same as the Tools, Skills and Flows tabs).
const HEAD_ABOVE: f32 = 26.;
const HEAD_HEIGHT: f32 = 73.;
const HEADING_NUDGE: f32 = 2.;
const HEADING_SIZE: f32 = 15.;
const HEADING_STYLE: TextStyle = TextStyle::new(HEADING_SIZE, SEMIBOLD).lh(20.);
/// An option's title, its choices and its default.
const NAME_SIZE: f32 = 14.;
const LINE_SIZE: f32 = 13.;
const SMALL_SIZE: f32 = 12.5;
const NAME: TextStyle = TextStyle::new(NAME_SIZE, SEMIBOLD).lh(18.);
const CHOICES: TextStyle = TextStyle::new(LINE_SIZE, REGULAR).lh(17.);
const DEFAULT: TextStyle = TextStyle::new(SMALL_SIZE, REGULAR).lh(16.);
/// The room between an option's title and its choices, and between its choices
/// and its default: for one of the persona's own options, and for one a base
/// gives, whose lines stand a little further apart.
const OWN_GAPS: (f32, f32) = (6., 6.5);
const BASE_GAPS: (f32, f32) = (7.5, 5.5);
/// One of the persona's own options: the room above its title and above
/// its Edit… button, and its height from the rule over it to the rule
/// under it.
const OWN_NAME_ABOVE: f32 = 16.;
const OWN_EDIT_ABOVE: f32 = 13.;
const OWN_HEIGHT: f32 = 101.;
/// The room between an option's words and its Edit… button.
const EDIT_GAP: f32 = 12.;
/// The mark under an option the instructions don't read: the room above
/// it, above the sentence under it and above its button.
const MARK: TextStyle = TextStyle::new(LINE_SIZE, SEMIBOLD).lh(17.);
const HELP: TextStyle = TextStyle::new(LINE_SIZE, REGULAR).lh(17.);
const MARK_ABOVE: f32 = 18.;
const HELP_ABOVE: f32 = 6.;
const BUTTON_ABOVE: f32 = 17.;
/// The room under a marked option before the rule over the next one.
const MARKED_BELOW: f32 = 22.;
/// A base's options: the room above its name, above its first option and
/// above the sentence under them.
const CAPTION: TextStyle = TextStyle::new(LINE_SIZE, SEMIBOLD).lh(17.);
const CAPTION_ABOVE: f32 = 16.;
const BASE_NAME_ABOVE: f32 = 18.;
const BASE_NOTE_ABOVE: f32 = 31.5;
/// The room between two of a base's options.
const BASE_GAP: f32 = 18.;
/// What the tab says with no options: the room above it and between its
/// lines.
const EMPTY_ABOVE: f32 = 21.;
const EMPTY_HELP_ABOVE: f32 = 10.;
const EMPTY_HELP_GAP: f32 = 7.;
/// The widest a button here draws.
const BUTTON_MAX: f32 = 240.;

fn words(words: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(words.into()).font(style).color(color)
}

/// A line that wraps when the editor is too narrow for it.
fn line(words_: impl Into<String>, style: TextStyle, color: Color) -> El {
    words(words_, style, color).min_w(0.).shrink().wrap()
}

fn rule(s: &InWindow) -> El {
    el().w_full().h(1.).fill(s.palette.rule)
}

/// The content of the editor's Options tab for opening `opened`, scrolled
/// when it is longer than the editor is tall.
pub(crate) fn tab(s: &InWindow, opened: &Editor) -> El {
    let token = opened.token();
    let options = &opened.options;
    let editable = options.editable();
    let inherited = options.inherited(opened.draft().builds_on());
    let groups: Vec<BaseGroup<'_>> = inherited.map(|held| held.groups()).unwrap_or_default();
    let mut body: Vec<El> = vec![rule(s)];
    match options.rows() {
        None => body.push(unknown(s, opened)),
        Some(rows) if rows.is_empty() && groups.is_empty() => body.push(empty(s)),
        Some(rows) => {
            body.extend(groups.iter().map(|group| base_group(s, group)));
            for (at, entry) in rows.iter().enumerate() {
                // An option under a base's sentence or under a marked
                // option stands under a rule of its own, a little below.
                let after_words = match at.checked_sub(1) {
                    Some(before) => rows[before].used == Use::NotUsed,
                    None => !groups.is_empty(),
                };
                if after_words {
                    body.push(row().w_full().pt(MARKED_BELOW).child(rule(s)));
                }
                body.push(own(s, token, entry, editable));
                body.push(rule(s));
                if entry.used == Use::NotUsed {
                    body.push(not_used(s, token, &entry.id));
                }
            }
        }
    }
    col()
        .key(key(token, "list"))
        .w_full()
        .min_w(0.)
        .grow(1.)
        .scroll(ScrollSpec::default())
        .child(head(s, token, editable))
        .children(body)
}

/// The heading and, when the options may change, Add option….
fn head(s: &InWindow, token: OpeningToken, editable: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let add = editable.then(|| {
        crate::ui::pressable(
            action::button(p, ADD_OPTION, Weight::Plain, Size::Form, true)
                .key(add_key(token))
                .tab_index(BODY_TAB),
            move |s: &mut App, _: &mut Tx| open(s, window, token, None),
        )
    });
    col()
        .w_full()
        .min_w(0.)
        .h(HEAD_HEIGHT)
        .pt(HEAD_ABOVE)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .h(CONTROL_REGULAR)
                .center_y()
                .justify_between()
                .child(
                    row().min_w(0.).shrink().pt(HEADING_NUDGE).child(
                        words(HEADING, HEADING_STYLE, p.ink)
                            .role("heading")
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ),
                )
                .children(add),
        )
}

/// What stands for options the app doesn't know: where their read stands.
fn unknown(s: &InWindow, editor: &Editor) -> El {
    row()
        .w_full()
        .min_w(0.)
        .pt(EMPTY_ABOVE)
        .children(crate::dialog::persona_editor::unread(s, editor))
}

/// What the tab says when the persona has no options.
fn empty(s: &InWindow) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .pt(EMPTY_ABOVE)
        .child(line(NO_OPTIONS, NAME, p.ink))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .pt(EMPTY_HELP_ABOVE)
                .gap(EMPTY_HELP_GAP)
                .children(NO_OPTIONS_HELP.map(|help| line(help, HELP, p.ink_3))),
        )
}

/// An option's title, choices and default, one under another.
fn described(s: &InWindow, title: &str, choices: &str, default: &str, gaps: (f32, f32)) -> El {
    let p = &s.palette;
    col()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .child(words(title, NAME, p.ink).min_w(0.).shrink().truncate())
        .child(
            row()
                .w_full()
                .min_w(0.)
                .pt(gaps.0)
                .child(words(choices, CHOICES, p.ink).min_w(0.).shrink().truncate()),
        )
        .child(
            row().w_full().min_w(0.).pt(gaps.1).child(
                words(default, DEFAULT, p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            ),
        )
}

/// The options one base gives, under its name, with the sentence saying
/// the base defines them. None of them can change here.
fn base_group(s: &InWindow, group: &BaseGroup<'_>) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .pt(CAPTION_ABOVE)
        .child(
            words(group.caption(), CAPTION, p.ink_3)
                .role("heading")
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(
            col()
                .w_full()
                .min_w(0.)
                .pt(BASE_NAME_ABOVE)
                .gap(BASE_GAP)
                .children(group.options.iter().map(|option| {
                    let choices = choices_words(option.choices.iter().map(String::as_str));
                    let default = default_words(&option.default);
                    row().w_full().min_w(0.).child(described(
                        s,
                        &option.title,
                        &choices,
                        &default,
                        BASE_GAPS,
                    ))
                })),
        )
        .child(row().w_full().min_w(0.).pt(BASE_NOTE_ABOVE).child(line(
            group.note(),
            HELP,
            p.ink_3,
        )))
}

/// One of the persona's own options, with Edit… when it may change.
fn own(s: &InWindow, token: OpeningToken, entry: &OptionRow, editable: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let edit = editable.then(|| {
        let id = entry.id.clone();
        crate::ui::pressable(
            action::button(p, EDIT, Weight::Plain, Size::Form, true)
                .key(edit_key(token, &entry.id))
                .label(format!("{EDIT} {}", entry.title))
                .tab_index(BODY_TAB),
            move |s: &mut App, _: &mut Tx| open(s, window, token, Some(&id)),
        )
    });
    row()
        .key(key(token, &format!("option-{}", entry.id)))
        .w_full()
        .min_w(0.)
        .h(OWN_HEIGHT)
        .items_start()
        .gap(EDIT_GAP)
        .child(
            row()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .pt(OWN_NAME_ABOVE)
                .child(described(
                    s,
                    &entry.title,
                    &entry.choices,
                    &entry.default,
                    OWN_GAPS,
                )),
        )
        .children(edit.map(|edit| row().pt(OWN_EDIT_ABOVE).child(edit)))
}

/// The mark under an option the instructions don't read, what to do about
/// it, and the button to the Instructions tab.
fn not_used(s: &InWindow, token: OpeningToken, id: &str) -> El {
    let p = &s.palette;
    let window = s.id();
    let (_, width) = action::draw(
        p,
        GO_TO_INSTRUCTIONS,
        Weight::Plain,
        Size::Form,
        None,
        BUTTON_MAX,
    );
    col()
        .w_full()
        .min_w(0.)
        .pt(MARK_ABOVE)
        // The amber family's ink for small text: readable on the sheet where the
        // brighter warning yellow is not.
        .child(line(NOT_USED, MARK, p.ask_ink))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .pt(HELP_ABOVE)
                .child(line(NOT_USED_HELP, HELP, p.ink_3)),
        )
        .child(
            row().pt(BUTTON_ABOVE).child(crate::ui::pressable(
                action::button(p, GO_TO_INSTRUCTIONS, Weight::Plain, Size::Form, true)
                    .key(instructions_key(token, id))
                    .w(width)
                    .tab_index(BODY_TAB),
                move |s: &mut App, tx: &mut Tx| go_to_instructions(s, window, token, tx),
            )),
        )
}

// --- What the presses do ----------------------------------------------------------

/// Shows the Instructions tab of the editor of opening `token`, and gives
/// it the keyboard, when that editor is still the one open in window
/// `window`.
fn go_to_instructions(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    if super::editor_on_top(s, window, token).is_none() {
        return;
    }
    pick_tab(s, window, token, Tab::Instructions);
    crate::ui::focus(tx, tab_key(token, Tab::Instructions));
}

#[cfg(test)]
pub(super) fn go_to_instructions_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    tx: &mut Tx,
) {
    go_to_instructions(s, window, token, tx);
}
