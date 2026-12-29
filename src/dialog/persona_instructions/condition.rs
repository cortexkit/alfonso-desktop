//! The Insert condition dialog: the selected text included only when one
//! of the author's options has one choice. The person picks the option and
//! the choice by their titles; the dialog quotes the selected text and
//! says which choices will skip it. Insert wraps the selection in ordinary
//! template text in the instructions (core's
//! `persona_template::condition`) and closes; Cancel changes nothing.
//!
//! Insert acts only on the dialog it was drawn for, and only while the
//! instructions are as they were when the dialog took its selection.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::Tab;
use alfonso_core::panes::persona_template::condition::{
    ADD_CONDITION, CANCEL, CHOICE, CONDITION_TITLE, Condition, INCLUDE_WHEN, INSERT, IS, OPTION,
};
use rune::{Color, El, Key, Mods, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::syntax::Syntax;

use super::{condition_key, editor, editor_on_top};
use crate::dialog::persona_editor::{Opened as Editor, Step, held_mut, pick_tab, tab_key};
use crate::dialog::{
    BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Hint, persona_insert, persona_options,
};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{RADIUS_CONTROL, S10};
use crate::ui::{REGULAR, SEMIBOLD, icon};

/// The dialog's width: 494 points, and the 24 points a dialog standing over
/// another gives up on each side (`dialog::stack`).
const WIDTH: f32 = 542.;
/// The body's height and insets. The room above sets how far down the first
/// line's words start.
const BODY_HEIGHT: f32 = 252.;
const INSET: f32 = 22.;
const BODY_ABOVE: f32 = 20.5;
/// The dialog's words, and the quoted selection a size up.
const WORDS_SIZE: f32 = 13.;
const QUOTE_SIZE: f32 = 14.;
const LABEL: TextStyle = TextStyle::new(WORDS_SIZE, SEMIBOLD).lh(17.);
/// The pickers' row: the room above it, the pickers' height, the option
/// picker's width, and the room the word between them takes.
const PICKERS_ABOVE: f32 = 10.5;
const FIELD_HEIGHT: f32 = 31.;
const OPTION_WIDTH: f32 = 194.;
const IS_ROOM: f32 = 48.;
const IS_INSET: f32 = 17.;
const CHEVRON: f32 = 13.;
const BODY: TextStyle = TextStyle::new(WORDS_SIZE, REGULAR).lh(17.);
/// The quoted selection: the room above it, its least height, the bar
/// beside it and the room between them.
const QUOTE_ABOVE: f32 = 25.;
const QUOTE_HEIGHT: f32 = 44.;
const BAR: f32 = 3.;
const QUOTE_INSET: f32 = 12.;
const QUOTE: TextStyle = TextStyle::new(QUOTE_SIZE, REGULAR).lh(18.);
/// The sentence under the quote and the button under it.
const NOTE_ABOVE: f32 = 19.5;
const ADD_ABOVE: f32 = 20.5;
/// The widest a foot button may draw.
const BUTTON_MAX: f32 = 240.;

/// The dialog as it is open: for which opening of the editor, and its
/// form.
pub(in crate::dialog) struct Opened {
    token: OpeningToken,
    form: Condition,
    /// The condition as the dialog opened.
    began: Condition,
}

impl Opened {
    fn new(token: OpeningToken, form: Condition) -> Self {
        Self {
            token,
            began: form.clone(),
            form,
        }
    }

    pub(in crate::dialog) fn holds_changes(&self) -> bool {
        self.form != self.began
    }
}

/// The key of control `control` of opening `token`'s dialog.
fn key(token: OpeningToken, control: &str) -> String {
    format!("persona-condition-{}-{control}", token.0)
}

fn words(words: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(words.into()).font(style).color(color)
}

/// The dialog of opening `token`, when it is the dialog open on top of
/// window `window`.
fn dialog_mut(s: &mut App, window: WindowId, token: OpeningToken) -> Option<&mut Opened> {
    match s.windows.get_mut(window).dialog.as_mut() {
        Some(Dialog::PersonaInsert(opened)) => {
            opened.condition.as_mut().filter(|form| form.token == token)
        }
        _ => None,
    }
}

/// The editor of opening `token`, under the dialog in window `s`.
fn editor_under<'a>(s: &'a InWindow, token: OpeningToken) -> Option<&'a Editor> {
    s.window()
        .covered_dialogs
        .iter()
        .rev()
        .find_map(|(dialog, _)| match dialog {
            Dialog::PersonaEditor(opened) if opened.token() == token => Some(&**opened),
            _ => None,
        })
}

/// Opens Insert condition over the editor of opening `token` in window
/// `window`, on the text selected in its instructions, when that editor is on
/// top and its instructions may change. Closing the dialog gives the keyboard
/// back to Insert condition….
///
/// While the persona has an option of its own to test, the condition on options
/// opens first. Both forms ask for the current model and tool inputs. Only
/// a scene with no service and no recorded inputs falls back to Options.
pub(super) fn open(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    if open_over(s, window, token)
        || persona_insert::condition::open(s, window, token, condition_key(token))
    {
        return;
    }
    let Some(editor) = editor_on_top(s, window, token) else {
        return;
    };
    if !editor.instructions.rules.editable() {
        return;
    }
    let add = editor.options.editable();
    pick_tab(s, window, token, Tab::Advanced);
    if let Some(editor) = crate::dialog::persona_editor::held_mut(s, window, token) {
        editor.open_options();
    }
    crate::ui::focus(
        tx,
        if add {
            persona_options::add_key(token)
        } else {
            tab_key(token, Tab::Advanced)
        },
    );
}

/// The opening Insert condition… does when the persona has an option to
/// test, also used by scenes. Returns whether the dialog opened.
pub(super) fn open_over(s: &mut App, window: WindowId, token: OpeningToken) -> bool {
    let Some(editor) = editor_on_top(s, window, token) else {
        return false;
    };
    let instructions = &editor.instructions;
    let Some(form) = Condition::new(
        &instructions.rules,
        &editor.options,
        instructions.selection(),
    ) else {
        return false;
    };
    let opened = persona_insert::Opened::condition(
        Step::new(CONDITION_TITLE, WIDTH),
        Opened::new(token, form),
    );
    persona_insert::cover(s, window, token, opened, condition_key(token));
    true
}

/// Turns the condition on served inputs open over the editor of opening
/// `token` into this one, on the author's option `id`: a pick of an
/// option in that dialog's first picker.
pub(in crate::dialog) fn switch_to(s: &mut App, window: WindowId, token: OpeningToken, id: &str) {
    let Some(editor) = editor_of(s, window, token) else {
        return;
    };
    let instructions = &editor.instructions;
    let Some(mut form) = Condition::new(
        &instructions.rules,
        &editor.options,
        instructions.selection(),
    ) else {
        return;
    };
    form.pick_option(&editor.options, id);
    if let Some(Dialog::PersonaInsert(opened)) = s.windows.get_mut(window).dialog.as_mut() {
        **opened = persona_insert::Opened::condition(
            Step::new(CONDITION_TITLE, WIDTH),
            Opened::new(token, form),
        );
    }
}

/// The editor of opening `token` in window `window`, under a dialog.
fn editor_of(s: &App, window: WindowId, token: OpeningToken) -> Option<&Editor> {
    s.windows
        .get(window)
        .covered_dialogs
        .iter()
        .rev()
        .find_map(|(dialog, _)| match dialog {
            Dialog::PersonaEditor(opened) if opened.token() == token => Some(&**opened),
            _ => None,
        })
}

impl Opened {
    /// The opening of the editor the dialog was opened over.
    pub(in crate::dialog) fn token(&self) -> OpeningToken {
        self.token
    }
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let token = opened.token;
    let form = &opened.form;
    let options = editor_under(s, token).map(|editor| &editor.options);
    let titles = options.and_then(|options| form.titles(options));
    let (option_title, choice_title) = titles.unwrap_or_default();
    let pickers = row()
        .w_full()
        .min_w(0.)
        .pt(PICKERS_ABOVE)
        .center_y()
        .child(picker(s, token, "option", OPTION, option_title, open_options).w(OPTION_WIDTH))
        .child(
            row()
                .w(IS_ROOM)
                .pl(IS_INSET)
                .child(words(IS, BODY, p.ink).a11y_hidden()),
        )
        .child(
            picker(s, token, "choice", CHOICE, choice_title, open_choices)
                .grow(1.)
                .min_w(0.)
                .shrink(),
        );
    let selected = form.selected().trim_end_matches('\n');
    let quote = (!selected.trim().is_empty()).then(|| {
        row().w_full().min_w(0.).pt(QUOTE_ABOVE).child(
            row()
                .w_full()
                .min_w(0.)
                .min_h(QUOTE_HEIGHT)
                .items_stretch()
                .child(
                    el().w(BAR)
                        .radius(1.)
                        .fill(crate::palette::syntax_theme(&s.kit).color(Syntax::Keyword)),
                )
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .justify_center()
                        .pl(QUOTE_INSET)
                        .child(
                            words(selected, QUOTE, p.ink)
                                .key(key(token, "selected"))
                                .min_w(0.)
                                .shrink()
                                .wrap(),
                        ),
                ),
        )
    });
    let skipped = options.and_then(|options| form.skipped(options));
    let note = skipped.map(|sentence| {
        row()
            .w_full()
            .min_w(0.)
            .pt(NOTE_ABOVE)
            .child(words(sentence, BODY, p.ink_3).min_w(0.).shrink().wrap())
    });
    // Combining several conditions is not offered: the button says it is
    // unavailable.
    let add = row().w_full().min_w(0.).pt(ADD_ABOVE).child(
        action::button(p, ADD_CONDITION, Weight::Plain, Size::Form, false)
            .key(key(token, "add"))
            .tab_index(BODY_TAB),
    );
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions.push(cancel_button(s, token));
    foot.actions.push(insert_button(s, token, titles.is_some()));
    Frame {
        width: WIDTH,
        label: CONDITION_TITLE.into(),
        ground: Ground::Flat(p.sheet),
        // The dialog itself takes the keyboard as it opens, with no picker ringed; Tab
        // goes on to the option picker.
        focus_surface: true,
        scroll: false,
        head: Head::new(s, CONDITION_TITLE),
        body: col()
            .key(key(token, "form"))
            .w_full()
            .min_w(0.)
            .h(BODY_HEIGHT)
            .scroll(ScrollSpec::default())
            .px(INSET)
            .pt(BODY_ABOVE)
            .child(words(INCLUDE_WHEN, LABEL, p.ink).min_w(0.).shrink().wrap())
            .child(pickers)
            .children(quote)
            .children(note)
            .child(add),
        foot,
    }
}

/// A picker: what is picked and a chevron. A press, or Return or Space
/// while it holds the keyboard, opens its menu with `opens`.
fn picker(
    s: &InWindow,
    token: OpeningToken,
    control: &str,
    label: &str,
    shown: &str,
    opens: fn(&mut App, OpeningToken, &mut Tx),
) -> El {
    let p = &s.palette;
    let anchor = key(token, control);
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&anchor));
    crate::menu::trigger(
        row()
            .h(FIELD_HEIGHT)
            .center_y()
            .px(S10)
            .radius(RADIUS_CONTROL)
            .fill(p.raised)
            .border(1., p.control_rule)
            .border_layout()
            .key(anchor)
            .role("button")
            .label(format!("{label}, {shown}"))
            .focusable(true)
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .focus_visible_within_ring(2., 0., p.control_ring)
            .justify_between()
            .child(
                words(shown, BODY, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .a11y_hidden(),
            )
            .child(icon(&icons::CHEVRON_DOWN, CHEVRON, p.ink_3).a11y_hidden())
            .on_press(move |s: &mut App, tx: &mut Tx| opens(s, token, tx))
            .on_key(move |s: &mut App, ev, tx| {
                let opening = matches!(&ev.key, Key::Enter)
                    || matches!(&ev.key, Key::Text(typed) if typed == " ");
                if !opening || ev.mods != Mods::default() {
                    return false;
                }
                if !tx.key_repeat() {
                    opens(s, token, tx);
                }
                true
            }),
        menu_open,
    )
}

/// Cancel: closes the dialog, changing nothing.
fn cancel_button(s: &InWindow, token: OpeningToken) -> FootAction {
    let p = &s.palette;
    let (_, width) = action::draw(p, CANCEL, Weight::Plain, Size::Form, None, BUTTON_MAX);
    FootAction::fixed(
        crate::ui::pressable(
            action::button(p, CANCEL, Weight::Plain, Size::Form, true)
                .key(key(token, "cancel"))
                .tab_index(BODY_TAB),
            crate::dialog::close_pressed,
        ),
        width,
    )
}

/// Insert: waits while the picked option or choice isn't defined.
fn insert_button(s: &InWindow, token: OpeningToken, enabled: bool) -> FootAction {
    let p = &s.palette;
    let window = s.id();
    let (_, width) = action::draw(p, INSERT, Weight::Primary, Size::Form, None, BUTTON_MAX);
    let button = action::button(p, INSERT, Weight::Primary, Size::Form, enabled)
        .key(key(token, "insert"))
        .tab_index(BODY_TAB);
    let button = if enabled {
        crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
            insert(s, window, token, tx)
        })
    } else {
        button
    };
    FootAction::fixed(button, width)
}

// --- What the presses do ----------------------------------------------------------

/// The editor's options and the dialog's form, for a menu of the dialog of
/// opening `token` in window `window`.
fn menu_inputs(s: &App, window: WindowId, token: OpeningToken) -> Option<(&Editor, &Condition)> {
    let held = s.windows.get(window);
    let form = match held.dialog.as_ref() {
        Some(Dialog::PersonaInsert(opened)) => opened
            .condition
            .as_ref()
            .filter(|form| form.token == token)
            .map(|form| &form.form)?,
        _ => return None,
    };
    let editor = held
        .covered_dialogs
        .iter()
        .rev()
        .find_map(|(dialog, _)| match dialog {
            Dialog::PersonaEditor(opened) if opened.token() == token => Some(&**opened),
            _ => None,
        })?;
    Some((editor, form))
}

/// Opens the option menu of the dialog of opening `token`: the author's
/// options, by title, then what the last preview served that a condition
/// may test (the model, a tool), whose pick moves to the condition on
/// served inputs.
fn open_options(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((editor, form)) = menu_inputs(s, window, token) else {
        return;
    };
    let offered = form.options(&editor.options);
    let checked = offered.iter().position(|option| option.id == form.option());
    let mut items = offered
        .iter()
        .map(|option| {
            let id = option.id.clone();
            crate::menu::Item::action(option.title.clone(), move |s: &mut App, _: &mut Tx| {
                pick_option(s, window, token, &id)
            })
        })
        .collect::<Vec<_>>();
    for (words, pick) in persona_insert::condition::inputs(editor) {
        if let persona_insert::condition::Pick::Input(input) = pick {
            items.push(crate::menu::Item::action(
                words,
                move |s: &mut App, _: &mut Tx| {
                    persona_insert::condition::switch_to(s, window, token, input.clone())
                },
            ));
        }
    }
    if items.is_empty() {
        return;
    }
    crate::menu::Opened::new(key(token, "option"), OPTION, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// Opens the choice menu of the dialog of opening `token`: the picked
/// option's choices, by title.
fn open_choices(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((editor, form)) = menu_inputs(s, window, token) else {
        return;
    };
    let offered = form.choices(&editor.options);
    let checked = offered.iter().position(|choice| choice.id == form.choice());
    let items = offered
        .iter()
        .map(|choice| {
            let id = choice.id.clone();
            crate::menu::Item::action(choice.title.clone(), move |s: &mut App, _: &mut Tx| {
                pick_choice(s, window, token, &id)
            })
        })
        .collect::<Vec<_>>();
    if items.is_empty() {
        return;
    }
    crate::menu::Opened::new(key(token, "choice"), CHOICE, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// The editor of opening `token`'s options, cloned for a pick: a pick
/// reads them while it changes the dialog over them.
fn options_of(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
) -> Option<alfonso_core::panes::persona_template::options::Options> {
    held_mut(s, window, token).map(|editor| editor.options.clone())
}

/// Picks option `id` in the dialog of opening `token`. A pick from the
/// menu of a dialog opened again since changes nothing.
fn pick_option(s: &mut App, window: WindowId, token: OpeningToken, id: &str) {
    let Some(options) = options_of(s, window, token) else {
        return;
    };
    if let Some(opened) = dialog_mut(s, window, token) {
        opened.form.pick_option(&options, id);
    }
}

/// Picks choice `id` in the dialog of opening `token`. A pick from the
/// menu of a dialog opened again since changes nothing.
fn pick_choice(s: &mut App, window: WindowId, token: OpeningToken, id: &str) {
    let Some(options) = options_of(s, window, token) else {
        return;
    };
    if let Some(opened) = dialog_mut(s, window, token) {
        opened.form.pick_choice(&options, id);
    }
}

/// Wraps the selection in the instructions of the editor of opening
/// `token` in the picked condition, and closes the dialog. Nothing changes
/// when the dialog or the editor was opened again since, or when the
/// instructions changed since the dialog took its selection.
fn insert(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    if insert_into(s, window, token) {
        crate::dialog::close_now(s, tx);
    }
}

/// The wrapping Insert does, without closing the dialog. Returns whether
/// the instructions changed.
fn insert_into(s: &mut App, window: WindowId, token: OpeningToken) -> bool {
    let Some(form) = dialog_mut(s, window, token).map(|opened| opened.form.clone()) else {
        return false;
    };
    let Some(held) = held_mut(s, window, token) else {
        return false;
    };
    let Ok(inserted) = form.insert(&mut held.instructions.rules, &held.options) else {
        return false;
    };
    let caret = if inserted.body.is_empty() {
        inserted.body.start
    } else {
        inserted.whole.end
    };
    editor::caret_to(s, window, token, caret);
    true
}

// --- For scenes ---------------------------------------------------------------------

/// Presses Insert in the dialog of opening `token` and closes it, for a
/// scene.
pub(super) fn insert_for_scene(s: &mut App, window: WindowId, token: OpeningToken) {
    if insert_into(s, window, token) {
        s.close_dialog(window);
    }
}

// --- Presses as they would arrive from what was drawn, for tests -------------------

#[cfg(test)]
pub(in crate::dialog) fn open_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    tx: &mut Tx,
) {
    open(s, window, token, tx);
}

#[cfg(test)]
pub(super) fn open_options_as_drawn(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    open_options(s, token, tx);
}

#[cfg(test)]
pub(super) fn open_choices_as_drawn(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    open_choices(s, token, tx);
}

#[cfg(test)]
pub(super) fn pick_option_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, id: &str) {
    pick_option(s, window, token, id);
}

#[cfg(test)]
pub(super) fn pick_choice_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, id: &str) {
    pick_choice(s, window, token, id);
}

#[cfg(test)]
pub(super) fn insert_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    insert(s, window, token, tx);
}

#[cfg(test)]
impl Opened {
    pub(super) fn form(&self) -> &Condition {
        &self.form
    }
}
