//! The field under an ability that takes one typed text instead of picks
//! from a list, such as the email address whose mail it reads. The text
//! itself is one of the draft's picks (`Abilities::enter` in core), so Save
//! counts, sends and undoes it as a pick. Here is only the editor the field
//! types into, with its caret and its undo steps.

use std::borrow::Cow;
use std::collections::BTreeMap;

use alfonso_core::panes::persona_config::Tab;
use alfonso_core::panes::persona_config::abilities::{
    ChoicesRead, Entry, Field, Fonsos, PLACEHOLDER, PickList,
};
use rune::{El, TextEdit, Tx, col, row, text_input};

use super::ability_draw::{ROW_LINE, ROW_SIZE, list_head};
use super::draw::words;
use super::{
    AccessAt, Opened, ability_key_at, ability_list, ability_list_at, opened, opened_mut, showing,
};
use crate::dialog::BODY_TAB;
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::REGULAR;
use crate::ui::scale::{BODY, RADIUS_CONTROL, S2, S4, S10};

/// A field's box, as tall as the other dialogs' form fields.
const FIELD_HEIGHT: f32 = 31.;

/// The editors of one page, by the ability and the key of its section.
pub(super) type Editors = BTreeMap<(String, String), Editor>;

pub(super) struct Editor {
    edit: TextEdit,
    /// The draft's text when the editor last agreed with it. Once the draft
    /// holds another, as after the ability was unticked, the editor is
    /// started again from the draft.
    draft: String,
}

impl Editor {
    fn new(text: &str) -> Self {
        Self {
            edit: TextEdit::new(text),
            draft: text.to_owned(),
        }
    }
}

/// The part of an ability's row that holds the first field of `ability`,
/// known before its choices say what the section is called.
pub(super) fn first_field_key(at: &AccessAt, ability: &str) -> String {
    ability_key_at(at, ability, "typed")
}

/// The key of the field itself for the section `key`.
pub(crate) fn field_key(at: &AccessAt, ability: &str, key: &str) -> String {
    ability_key_at(at, ability, &format!("typed-{key}"))
}

/// The section `list`, which is typed as `entry` says: its label, and under
/// it the service's line, the field, why the text was refused, and why
/// nothing arrives for a saved one. A screen reader hears the service's line
/// and the refusal with the field.
pub(super) fn section(
    s: &InWindow,
    opened: &Opened,
    ability: &str,
    (list, entry): (&PickList, &Entry),
    at: &AccessAt,
) -> El {
    let p = &s.palette;
    let block = col()
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(list_head(s, &list.label, None));
    let quiet = |line: &str| words(line, ROW_SIZE, ROW_LINE, REGULAR, p.ink_3).wrap_anywhere();
    let field = match entry {
        Entry::Unknown(line) => return block.child(quiet(line)),
        Entry::Field(field) => field,
    };
    let refused = field.refused.as_ref().map(|why| {
        words(why.clone(), ROW_SIZE, ROW_LINE, REGULAR, p.danger)
            .key(ability_key_at(
                at,
                ability,
                &format!("refused-{}", list.key),
            ))
            .role("alert")
            .wrap_anywhere()
            .pt(S2)
    });
    block
        .children(field.hint.as_deref().map(quiet))
        .child(row().w_full().min_w(0.).pt(S4).child(field_box(
            s,
            opened,
            ability,
            (list, field),
            at,
        )))
        .children(refused)
        .children(field.source.clone().map(|line| {
            words(line, ROW_SIZE, ROW_LINE, REGULAR, p.page_warning)
                .wrap_anywhere()
                .pt(S2)
        }))
}

fn field_box(
    s: &InWindow,
    opened: &Opened,
    ability: &str,
    (list, field): (&PickList, &Field),
    at: &AccessAt,
) -> El {
    let p = &s.palette;
    let window = s.id();
    let named = (ability.to_owned(), list.key.clone());
    let edit = opened
        .typed
        .get(&named)
        .filter(|held| held.draft == field.text)
        .map_or_else(
            || Cow::Owned(TextEdit::new(field.text.as_str())),
            |held| Cow::Borrowed(&held.edit),
        );
    let described: Vec<&str> = field
        .hint
        .as_deref()
        .into_iter()
        .chain(field.refused.as_deref())
        .collect();
    let (typed, changed) = ((named.clone(), at.clone()), (named, at.clone()));
    let mut input = text_input(&edit, BODY)
        .key(field_key(at, ability, &list.key))
        .label(list.label.clone())
        .single_line()
        .placeholder(PLACEHOLDER, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring()
        .read_only(!field.editable)
        .tab_index(BODY_TAB)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| editor_mut(s, window, &typed.0, &typed.1))
        })
        .on_input_change(move |s: &mut App, tx: &mut Tx| entered(s, &changed.0, &changed.1, tx));
    // Rune counts characters, never more than bytes: this stops typing at
    // the limit where the text is plain ASCII, as an address is, and the
    // draft cuts anything else that is still too long.
    if let Some(max) = field.max_bytes {
        input = input.max_len(max);
    }
    if !described.is_empty() {
        input = input.description(described.join(" "));
    }
    if field.refused.is_some() {
        input = input.invalid(true);
    }
    row()
        .w_full()
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .center_y()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(input)
}

/// What the draft holds for the field `named`, drawn from the list read at
/// `drawn`, while it takes typing.
fn in_draft(
    s: &App,
    window: WindowId,
    named: &(String, String),
    drawn: &AccessAt,
) -> Option<String> {
    let page = opened(s, window)?;
    let (at, list) = ability_list(s, page).filter(|(at, _)| at == drawn)?;
    let held = s.data.configurations.of(page.agent.as_deref()?)?;
    let Some(ChoicesRead::Read(choices)) = held.choices.get(&named.0) else {
        return None;
    };
    page.abilities_over(Some(&at))
        .typed(list, &named.0, choices, &named.1)
        .map(Cow::into_owned)
}

/// The page's editors, reached without counting as a change of the page:
/// their own cell tells the field to draw again. A press on Save acts only
/// on the page its button was drawn for, and Rune asks for the editor
/// whenever the keyboard enters or leaves the field, so a change counted
/// here would leave every such press doing nothing.
fn editors_mut(s: &mut App, window: WindowId) -> Option<&mut Editors> {
    let dialog = Shown::quiet(&mut s.windows.get_mut(window).dialog);
    Some(&mut *super::page_in_mut(dialog.as_mut()?)?.typed)
}

/// The editor behind the field `named` on the page in `window`, started from
/// what the draft holds when it has none or the draft has moved on without
/// it.
fn editor_mut<'a>(
    s: &'a mut App,
    window: WindowId,
    named: &(String, String),
    drawn: &AccessAt,
) -> Option<&'a mut TextEdit> {
    let draft = in_draft(s, window, named, drawn);
    let editors = editors_mut(s, window)?;
    if let Some(draft) = draft
        && editors.get(named).is_none_or(|held| held.draft != draft)
    {
        editors.insert(named.clone(), Editor::new(&draft));
    }
    editors.get_mut(named).map(|held| &mut held.edit)
}

/// Gives a picture's field the keyboard with its caret at the end, as after
/// a tick or typing, which a picture drawn from the state alone can't do.
pub(super) fn focus_for_picture(
    s: &mut App,
    window: WindowId,
    (ability, key): (&str, &str),
    at: &AccessAt,
) {
    let named = (ability.to_owned(), key.to_owned());
    if let Some(edit) = editor_mut(s, window, &named, at) {
        edit.focused = true;
        edit.anchor = edit.text.len();
        edit.focus = edit.text.len();
    }
}

/// The person typed in the field `named`: the draft takes the text, and the
/// words of an earlier refusal go.
fn entered(s: &mut App, named: &(String, String), drawn: &AccessAt, tx: &mut Tx) {
    if !showing(s, Tab::Abilities, tx) {
        return;
    }
    let Some((agent, list)) = ability_list_at(s, drawn, tx) else {
        return;
    };
    let choices = match s.data.configurations.of(&agent) {
        Some(held) => match held.choices.get(&named.0) {
            Some(ChoicesRead::Read(choices)) => choices.clone(),
            _ => return,
        },
        None => return,
    };
    let window = s.windows.id_of(tx.window_key());
    let Some(page) = opened_mut(s, window) else {
        return;
    };
    let Some(typed) = page.typed.get(named).map(|held| held.edit.text.clone()) else {
        return;
    };
    if page
        .abilities
        .enter(&list, &named.0, &choices, &named.1, &typed)
    {
        page.changed_since = true;
        page.grant.take_if(|grant| grant.over());
        tx.instant();
    }
    let Some(now) = in_draft(s, window, named, drawn) else {
        return;
    };
    if let Some(held) = editors_mut(s, window).and_then(|editors| editors.get_mut(named)) {
        // The draft takes no more than the section's limit.
        if held.edit.text != now {
            held.edit.replace_text(now.as_str());
        }
        held.draft = now;
    }
}

impl Fonsos for App {
    fn name_of(&self, agent: &str) -> Option<&str> {
        self.agent(agent)
            .map(|agent| agent.name.as_str())
            .filter(|name| !name.trim().is_empty())
    }
}
