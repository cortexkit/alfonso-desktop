//! The Add sheet: a new list item, map entry or table row filled in on a
//! dialog of its own, away from the draft, and staged whole on Add.
//!
//! Each window owns its sheet (`Dialog::SettingsAdd`) and everything typed
//! in it: the text buffers live in the sheet and go with it, so two windows
//! never share a form, and a sheet that closes, however it closes, leaves
//! nothing behind. The sheet is bound to what it was opened over
//! ([`add_form::AddBinding`]); once any of that changes, its Add stages
//! nothing and the sheet says [`latch::CHANGED`].
//!
//! While the person types, the sheet only reads: core's checks of another
//! invalid entry the new one would be written with
//! (`SettingsState::add_blocked`), of the name (`name_refusal`), of the
//! value (`complete_add::ready`) and of the rule a list's items keep beyond
//! their schema (`entry_rules`). Nothing reaches the draft until Add,
//! which stages through [`add_form::commit`].

use alfonso_core::panes::settings::editing::complete_add::{
    self, Add, EntryStart, Opener, Place, Refused, Slot as Fill,
};
use alfonso_core::panes::settings::editing::{self, entry_rules, latch, sheet_view as copy};
use alfonso_core::panes::settings::media_limits::{self, Choices};
use alfonso_core::panes::settings::state::SettingsState;
use alfonso_core::panes::settings::{forms, label_of, rows, words as rules_words};
use alfonso_core::wire::mcp_adapter;
use alfonso_core::wire::settings::{DraftKey, DraftPart, Field, Level, Schema};
use rune::{Align, Cursor, El, TextEdit, TextStyle, Tx, col, row, text, text_input};
use serde_json::Value;

use super::add_form::{self, AddBinding, AddFailure};
use super::{fields, models};
use crate::dialog::add_server;
use crate::dialog::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Weight, foot_action};
use crate::palette::Palette;
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action;
use crate::ui::scale::{
    BODY, CODE, CODE_SMALL, CONTROL_FIELD, LABEL, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12, S16,
    S24, TEXT,
};

mod website;

/// How wide the sheet stands, as the Settings forms are drawn.
const WIDTH: f32 = 515.;
/// The narrowest a number's box gets: digits line up at its right end.
const NUMBER_WIDTH: f32 = 94.;
/// The room at the body's sides. The fields stand further in than the
/// heading above them.
const INSET: f32 = S16 + S4;
/// The room under the body's last line, above the foot.
const BELOW: f32 = S24 + S12 + S2;
/// Between a label and the box under it.
const LABEL_GAP: f32 = S6;
/// Between a number's label and its box, which follows the label.
const NUMBER_GAP: f32 = S12;
/// Between one field and the next, and above a refusal said last.
const ROW_GAP: f32 = S16;
/// Above the words under the fields: close, as they speak of the field.
const HELPER_ABOVE: f32 = S10;
/// Above the sentence saying what the Add will do, which stands apart from
/// the words about the field.
const EFFECT_ABOVE: f32 = S24;
/// The keys of the sheet's two foot buttons. Each stands inside a parent
/// keyed by the opening and the input's revision ([`Opened::press_key`]).
const ADD_KEY: &str = "settings-add-confirm";
const CANCEL_KEY: &str = "settings-add-cancel";
/// The button beside a chosen model that goes back to choose another.
const CHANGE: &str = "Change\u{2026}";
const CHANGE_SPOKEN: &str = "Change the model";

/// What a sheet adds, and where.
#[derive(Clone, Debug, PartialEq)]
enum Shape {
    /// A new item at the end of the list at this pointer.
    List(String),
    /// A new key of the map at this pointer, with one plain value.
    Keyed(String),
    /// A new key of the map at `map` whose value is an object of fields,
    /// starting from `start`, what the schema gives a new entry.
    Entry { map: String, start: Value },
    /// A new row of a table: every column as drawn, and the columns a new
    /// row fills, as the form pinned them when it opened.
    Table {
        columns: Vec<String>,
        taking: Vec<String>,
    },
}

/// One value the sheet asks for.
struct Slot {
    /// Where the value goes: empty for a list's item or a map's value, a
    /// field's pointer inside a new entry, or a table column's pointer.
    at: String,
    label: String,
    field: Field,
    control: forms::Scalar,
    input: Input,
    /// What the input showed when the sheet opened.
    began: Value,
}

enum Input {
    /// Typed words. `touched` once the person has typed, or a default
    /// was put there: an emptied box then gives an empty text, where the
    /// setting takes one.
    Typed { edit: Box<TextEdit>, touched: bool },
    /// A pick from a menu, none until one is picked.
    Picked(Option<Value>),
}

impl Input {
    /// What it shows now, to compare with what it showed before.
    fn shown(&self) -> Value {
        match self {
            Self::Picked(value) => value.clone().unwrap_or(Value::Null),
            Self::Typed { edit, .. } => Value::String(edit.text.clone()),
        }
    }
}

/// What a refused Add left the sheet saying, until the input changes.
#[derive(Clone, Debug, PartialEq)]
enum Said {
    /// Words above the footer.
    Above(String),
    /// Words under the name.
    Name(String),
    /// Words under one value's field.
    Slot(usize, String),
}

/// The words a sheet uses, where a setting's own form may give its own.
#[derive(Clone, Debug, PartialEq)]
struct Words {
    /// The words of the control that opens the sheet.
    open: &'static str,
    heading: String,
    /// The line under the heading: the setting's title on the generic sheet.
    subtitle: Option<String>,
    primary: &'static str,
    /// The label of a new list item's field, where a setting's form names
    /// it; the declaration's title otherwise ([`copy::item_label`]).
    label: Option<&'static str>,
    /// The faint example in an empty text field, where one is given.
    example: Option<&'static str>,
    /// The words under a new list item's field, where a setting's form
    /// gives them; the declaration's description otherwise
    /// ([`copy::helper`]).
    helper: Option<&'static str>,
    /// What applying the new value will do, where a setting's form says.
    effect: Option<&'static str>,
}

/// A sheet form a setting is given of its own, matched by its module and
/// pointer ([`Own::of`]) ahead of the generic one.
enum Own {
    /// The generic sheet.
    Generic,
    /// Automations' list of websites ([`website`]): the generic sheet for a
    /// new list item, said in these words of its own.
    Website(Words),
    /// Voice and Media's request limits ([`media_limits`]): the new key is a
    /// provider picked from those Voice and Media serves, never typed, and
    /// the number starts at [`media_limits::LOWEST`].
    Limits {
        /// The provider id picked, none until one is, and none again once
        /// it stops being offered ([`follow`]).
        picked: Option<String>,
    },
    /// A map keyed by models: the new key is a model chosen in the model
    /// dialog ([`models`]), shown by its name with a way back to that
    /// dialog.
    Model(Box<models::Chosen>),
}

impl Own {
    /// The form for an Add at `place` in `key`'s draft: the one place that
    /// tells a setting with a sheet of its own from the rest.
    fn of(schema: &Schema, key: &DraftKey, place: Place<'_>) -> Self {
        match place {
            Place::Map(map) if media_limits::is_limits(&key.module_id, map) => {
                Self::Limits { picked: None }
            }
            _ => website::words(schema, key, place).map_or(Self::Generic, Self::Website),
        }
    }

    /// The words of the control that opens this form's sheet.
    fn opens(&self) -> &'static str {
        match self {
            Self::Generic => copy::OPEN,
            Self::Website(words) => words.open,
            Self::Limits { .. } => media_limits::words::OPEN,
            Self::Model(_) => rules_words::ADD_A_MODEL,
        }
    }
}

/// An Add sheet open in one window.
pub struct Opened {
    binding: AddBinding,
    /// The key of the control that opened the sheet, which has the keyboard
    /// back when the sheet closes without adding.
    opener: String,
    words: Words,
    helper: Option<String>,
    own: Own,
    shape: Shape,
    /// The new key's name, for a map or a table.
    name: Option<TextEdit>,
    slots: Vec<Slot>,
    /// Moves on every change of the input, so a press made before the
    /// change never acts on what the person sees after it.
    revision: u64,
    said: Option<Said>,
    /// Set once an Add found the setting changed: the sheet adds no more.
    changed: bool,
}

impl Opened {
    fn new(
        s: &App,
        binding: AddBinding,
        control: &str,
        place: Place<'_>,
        opener: String,
        chosen: Option<models::Chosen>,
    ) -> Option<Self> {
        let key = binding.opening().key().clone();
        let schema = s.data.settings.schemas.get(&key.module_id)?.as_ref().ok()?;
        let level = &key.level;
        let setting = editing::allowed_field(schema, level, control)?;
        let own = match chosen {
            Some(chosen) => Own::Model(Box::new(chosen)),
            None => Own::of(schema, &key, place),
        };
        let words = grammar(setting, &own);
        let (shape, slots, helper, named) = match place {
            Place::List(list) => {
                let field = editing::allowed_field(schema, level, list)?;
                let Opener::List(scalar) = complete_add::opener(schema, &key, list) else {
                    return None;
                };
                let item = field.items.as_deref()?;
                let label = words
                    .label
                    .map_or_else(|| copy::item_label(field), str::to_owned);
                let helper = match words.helper {
                    Some(helper) => Some(helper.to_owned()),
                    None => copy::helper(field, Some(item), &label),
                };
                let slot = Slot::new("", label, item, scalar, None);
                (Shape::List(list.into()), vec![slot], helper, false)
            }
            Place::Map(map) => {
                let field = editing::allowed_field(schema, level, map)?;
                let forms::Form::Map(form) = forms::form(field, forms::Position::Row) else {
                    return None;
                };
                let label = copy::value_label(form.value);
                let helper = copy::helper(field, Some(form.value), &label);
                match complete_add::opener(schema, &key, map) {
                    Opener::Keyed(scalar) if matches!(own, Own::Limits { .. }) => {
                        // The schema allows 0, which the sheet doesn't
                        // offer yet: the number's help starts at the lowest
                        // limit the sheet takes. The key is picked, not
                        // typed, so there is no name box, and the note under
                        // the fields stands in for the schema's description.
                        let mut value = form.value.clone();
                        value.minimum = Value::from(media_limits::LOWEST).as_f64();
                        let start = form.value.default.as_ref();
                        let rate = media_limits::words::RATE.to_owned();
                        let slot = Slot::new("", rate, &value, scalar, start);
                        (Shape::Keyed(map.into()), vec![slot], None, false)
                    }
                    Opener::Keyed(scalar) => {
                        let start = form.value.default.as_ref();
                        let slot = Slot::new("", label, form.value, scalar, start);
                        (Shape::Keyed(map.into()), vec![slot], helper, true)
                    }
                    Opener::Entry(EntryStart::Defaults(start) | EntryStart::Members(start)) => {
                        let slots = copy::entry_members(form.value, level)
                            .into_iter()
                            .map(|member| {
                                let given = start.pointer(&member.at);
                                let label = label_of(member.field);
                                Slot::new(&member.at, label, member.field, member.control, given)
                            })
                            .collect();
                        let shape = Shape::Entry {
                            map: map.into(),
                            start,
                        };
                        let named = !matches!(own, Own::Model(_));
                        (shape, slots, helper, named)
                    }
                    _ => return None,
                }
            }
            Place::Table(columns) => {
                let taking: Vec<String> = binding
                    .opening()
                    .settings()
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                let slots = taking
                    .iter()
                    .map(|column| column_slot(schema, &key, column))
                    .collect::<Option<Vec<_>>>()?;
                let shape = Shape::Table {
                    columns: columns.to_vec(),
                    taking,
                };
                (shape, slots, copy::helper(setting, None, ""), true)
            }
        };
        Some(Self {
            binding,
            opener,
            words,
            helper,
            own,
            shape,
            name: named.then(TextEdit::default),
            slots,
            revision: 0,
            said: None,
            changed: false,
        })
    }

    /// The form's opening, which no other sheet shares.
    pub(crate) fn opening(&self) -> latch::SheetId {
        self.binding.opening().id()
    }

    /// The key of the control the keyboard goes back to.
    pub(crate) fn opener(&self) -> &str {
        &self.opener
    }

    /// The window the sheet was opened in.
    pub(crate) fn window(&self) -> WindowId {
        self.binding.window()
    }

    fn key(&self) -> &DraftKey {
        self.binding.opening().key()
    }

    /// The opening as words, for the keys of the sheet's elements.
    fn tag(&self) -> String {
        format!("{:?}", self.opening())
    }

    /// The parent of the foot's buttons, retired on every change of the
    /// input: a pointer that went down on Add before the change comes up
    /// on nothing.
    fn press_key(&self) -> String {
        format!("settings-add-{}-{}", self.tag(), self.revision)
    }

    fn name_key(&self) -> String {
        format!("settings-add-name-{}", self.tag())
    }

    /// The key of a request limit's provider menu, or of the words that
    /// stand in its place.
    fn provider_key(&self) -> String {
        format!("settings-add-provider-{}", self.tag())
    }

    /// The key of the button that goes back to choose another model.
    fn change_key(&self) -> String {
        format!("settings-add-change-model-{}", self.tag())
    }

    fn slot_key(&self, slot: usize) -> String {
        format!("settings-add-value-{}-{slot}", self.tag())
    }

    fn place(&self) -> Place<'_> {
        match &self.shape {
            Shape::List(list) => Place::List(list),
            Shape::Keyed(map) | Shape::Entry { map, .. } => Place::Map(map),
            Shape::Table { columns, .. } => Place::Table(columns),
        }
    }

    /// The new key's name: as typed, or the id of the provider or the model
    /// picked.
    fn name_text(&self) -> &str {
        match &self.own {
            Own::Limits { picked } => picked.as_deref().unwrap_or_default(),
            Own::Model(chosen) => &chosen.key,
            Own::Generic | Own::Website(_) => {
                self.name.as_ref().map_or("", |name| name.text.as_str())
            }
        }
    }

    /// Whether the Add needs a name for its new key, typed or picked.
    fn takes_name(&self) -> bool {
        self.name.is_some() || matches!(self.own, Own::Limits { .. } | Own::Model(_))
    }

    /// Whether the sheet holds something the person gave the new entry.
    pub(crate) fn holds_changes(&self) -> bool {
        let named = (self.name.as_ref()).is_some_and(|name| !name.text.is_empty());
        let picked = matches!(self.own, Own::Limits { picked: Some(_) } | Own::Model(_));
        named || picked || self.slots.iter().any(Slot::changed)
    }

    /// Something typed changed: a press made before it acts on nothing, and
    /// what an earlier Add said goes, unless the setting changed.
    fn edited(&mut self) {
        self.revision += 1;
        self.said = None;
    }

    /// The new entry as the sheet's fields make it, or None while a typed
    /// value doesn't read.
    fn entry(&self, start: &Value) -> Option<Value> {
        let mut entry = start.clone();
        for slot in &self.slots {
            match slot.value().ok()? {
                Some(value) => put(&mut entry, &slot.at, value),
                None => take(&mut entry, &slot.at),
            }
        }
        Some(entry)
    }
}

/// The words a sheet over `setting` uses: those of its own form where it
/// has one ([`Own::of`], by its module and pointer: Automations' websites,
/// Voice and Media's request limits), else the generic heading, the
/// setting's title under it, and Add.
fn grammar(setting: &Field, own: &Own) -> Words {
    match own {
        Own::Website(words) => words.clone(),
        Own::Limits { .. } => Words {
            open: own.opens(),
            heading: media_limits::words::HEADING.into(),
            subtitle: None,
            primary: media_limits::words::ADD,
            label: None,
            example: None,
            helper: None,
            effect: Some(media_limits::words::NOTE),
        },
        Own::Generic | Own::Model(_) => Words {
            open: own.opens(),
            heading: match own {
                Own::Model(_) => alfonso_core::panes::model_dialog::ADD_TITLE.into(),
                _ => copy::HEADING.into(),
            },
            subtitle: Some(label_of(setting)),
            primary: copy::ADD,
            label: None,
            example: None,
            helper: None,
            effect: None,
        },
    }
}

/// The value a new table row gives the column at `column`.
fn column_slot(schema: &Schema, key: &DraftKey, column: &str) -> Option<Slot> {
    let field = editing::allowed_field(schema, &key.level, column)?;
    let forms::Form::Map(form) = forms::form(field, forms::Position::Row) else {
        return None;
    };
    let forms::Form::Scalar(scalar) = form.entry() else {
        return None;
    };
    let start = form.value.default.as_ref();
    Some(Slot::new(
        column,
        label_of(field),
        form.value,
        scalar,
        start,
    ))
}

impl Slot {
    /// A value for `field`, drawn as `control`, starting at `start` where
    /// the schema gives one. A start is shown, and counts as the person's
    /// own once they press Add; a menu or switch with none stays unpicked.
    fn new(
        at: &str,
        label: String,
        field: &Field,
        control: forms::Scalar,
        start: Option<&Value>,
    ) -> Self {
        let input = match control {
            forms::Scalar::Switch => {
                Input::Picked(start.filter(|value| value.is_boolean()).cloned())
            }
            forms::Scalar::Menu => {
                Input::Picked(start.filter(|value| field.choices.contains(value)).cloned())
            }
            _ => {
                let typed = start.map(|value| rows::field_text(field, value));
                let text = typed.as_deref().unwrap_or_default();
                let edit = if control == forms::Scalar::Number {
                    crate::ui::number_edit::from_app(text)
                } else {
                    TextEdit::new(text)
                };
                Input::Typed {
                    edit: Box::new(edit),
                    touched: typed.is_some(),
                }
            }
        };
        Self {
            at: at.to_owned(),
            label,
            field: field.clone(),
            control,
            began: input.shown(),
            input,
        }
    }

    /// Whether it holds anything other than what it opened with.
    fn changed(&self) -> bool {
        self.input.shown() != self.began
    }

    /// The value the slot gives now: None while nothing is picked or typed,
    /// or the words that say why the typed text doesn't read.
    fn value(&self) -> Result<Option<Value>, String> {
        match &self.input {
            Input::Picked(value) => Ok(value.clone()),
            Input::Typed { edit, touched } => {
                let text = edit.text.as_str();
                match self.control {
                    // A text emptied after typing is an empty text; one never
                    // typed in is no value at all.
                    forms::Scalar::Text | forms::Scalar::Schedule => {
                        Ok((*touched || !text.is_empty()).then(|| Value::String(text.into())))
                    }
                    _ if text.is_empty() => Ok(None),
                    _ => complete_add::typed_input(&self.field, text).map(Some),
                }
            }
        }
    }
}

/// Sets the member at `at`, a pointer inside `entry`, making the objects
/// on the way.
fn put(entry: &mut Value, at: &str, value: Value) {
    let mut here = entry;
    let names: Vec<String> = tokens(at);
    for (i, name) in names.iter().enumerate() {
        if !here.is_object() {
            *here = Value::Object(serde_json::Map::new());
        }
        let Some(object) = here.as_object_mut() else {
            return;
        };
        if i + 1 == names.len() {
            object.insert(name.clone(), value);
            return;
        }
        here = object
            .entry(name.clone())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
    }
}

/// Leaves the member at `at`, a pointer inside `entry`, out.
fn take(entry: &mut Value, at: &str) {
    let names = tokens(at);
    let Some((last, path)) = names.split_last() else {
        return;
    };
    let mut here = Some(entry);
    for name in path {
        here = here.and_then(|value| value.get_mut(name.as_str()));
    }
    if let Some(object) = here.and_then(Value::as_object_mut) {
        object.remove(last);
    }
}

/// The names a JSON pointer passes through, unescaped.
fn tokens(at: &str) -> Vec<String> {
    at.split('/')
        .skip(1)
        .map(|token| token.replace("~1", "/").replace("~0", "~"))
        .collect()
}

/// The value an Add stages, owned, so the draft can be changed while it
/// is held.
enum Made {
    Item {
        list: String,
        value: Option<Value>,
    },
    Key {
        map: String,
        name: String,
        value: Option<Value>,
    },
    Row {
        columns: Vec<String>,
        name: String,
        values: std::collections::BTreeMap<String, Option<Value>>,
    },
}

impl Made {
    fn add(&self) -> Add<'_> {
        match self {
            Self::Item { list, value } => Add::Item {
                list,
                value: value.clone(),
            },
            Self::Key { map, name, value } => Add::Key {
                map,
                name,
                value: value.clone(),
            },
            Self::Row {
                columns,
                name,
                values,
            } => Add::Row {
                columns,
                name,
                values: values.clone(),
            },
        }
    }
}

impl Opened {
    /// The Add the sheet's input makes, or None while a typed value
    /// doesn't read as its field's kind.
    fn made(&self) -> Option<Made> {
        let first = || self.slots.first().map(Slot::value)?.ok();
        let name = self.name_text().to_owned();
        Some(match &self.shape {
            Shape::List(list) => Made::Item {
                list: list.clone(),
                value: first()?,
            },
            Shape::Keyed(map) => Made::Key {
                map: map.clone(),
                name,
                value: first()?,
            },
            Shape::Entry { map, start } => Made::Key {
                map: map.clone(),
                name,
                value: Some(self.entry(start)?),
            },
            Shape::Table { columns, taking } => Made::Row {
                columns: columns.clone(),
                name,
                values: taking
                    .iter()
                    .zip(&self.slots)
                    .map(|(column, slot)| Some((column.clone(), slot.value().ok()?)))
                    .collect::<Option<_>>()?,
            },
        })
    }
}

/// What an Add at `place` offers, judged from the schema alone.
enum Offer {
    /// The sheet opens.
    Sheet,
    /// Drawn, but disabled: the new entry needs an editor the sheet
    /// doesn't have ([`complete_add::NEEDS_SEPARATE_EDITOR`]).
    SeparateEditor,
    /// The setting's own chooser adds, or nothing does.
    Elsewhere,
}

fn offer(schema: &Schema, key: &DraftKey, place: Place<'_>) -> Offer {
    let opened = match place {
        Place::List(path) | Place::Map(path) => complete_add::opener(schema, key, path),
        Place::Table(columns) => match complete_add::row_columns(schema, key, columns) {
            Ok(_) => Opener::Table,
            Err(Refused::SeparateEditor) => Opener::SeparateEditor,
            Err(_) => Opener::Unavailable,
        },
    };
    match opened {
        Opener::List(_) | Opener::Keyed(_) | Opener::Entry(_) | Opener::Table => Offer::Sheet,
        Opener::SeparateEditor => Offer::SeparateEditor,
        Opener::Specialist | Opener::Unavailable => Offer::Elsewhere,
    }
}

/// An owned [`Place`], for a press made later.
#[derive(Clone)]
enum Spot {
    List(String),
    Map(String),
    Table(Vec<String>),
}

impl Spot {
    fn of(place: Place<'_>) -> Self {
        match place {
            Place::List(list) => Self::List(list.into()),
            Place::Map(map) => Self::Map(map.into()),
            Place::Table(columns) => Self::Table(columns.to_vec()),
        }
    }

    fn place(&self) -> Place<'_> {
        match self {
            Self::List(list) => Place::List(list),
            Self::Map(map) => Place::Map(map),
            Self::Table(columns) => Place::Table(columns),
        }
    }
}

/// Whether an Add at `place` in `key`'s draft is a new MCP server of this
/// computer's own, which has a page of its own in place of a sheet.
fn adds_server(key: &DraftKey, place: Place<'_>) -> bool {
    key.module_id == mcp_adapter::MODULE_ID
        && key.level == Level::User
        && key.part == DraftPart::Module
        && matches!(place, Place::Map("/servers"))
}

/// The control that opens the sheet for an Add at `place` in `key`'s
/// draft, drawn for the setting at `control`: "Add item…", or the words
/// of a setting given a form of its own ("Add a website…"), or the generic
/// words disabled with the reason beside them where the new entry needs
/// an editor the sheet doesn't have. For a new MCP server it opens the page
/// that installs one instead. None where the setting's own chooser
/// adds (a model, a file or folder), or nothing does.
pub(super) fn opener(
    s: &InWindow,
    pane: u64,
    key: &DraftKey,
    control: &str,
    place: Place<'_>,
) -> Option<El> {
    let p = &s.palette;
    let schema = s.data.settings.schemas.get(&key.module_id)?.as_ref().ok()?;
    if adds_server(key, place) {
        let face = fields::command(
            p,
            add_server::words::ENTRY,
            action::Weight::Plain,
            action::Size::Form,
            true,
        )
        .focusable(true);
        return Some(fields::activate(
            face,
            fields::control_key(pane, control),
            |s: &mut App, tx: &mut Tx| add_server::open(s, tx),
        ));
    }
    let face = fields::add_action(Own::of(schema, key, place).opens(), p);
    match offer(schema, key, place) {
        Offer::Elsewhere => None,
        Offer::SeparateEditor => {
            let why = complete_add::NEEDS_SEPARATE_EDITOR;
            Some(
                row()
                    .min_w(0.)
                    .gap(S10)
                    .center_y()
                    .child(
                        face.key(fields::control_key(pane, control))
                            .disabled(true)
                            .focusable(false)
                            .cursor(Cursor::Default)
                            .description(why),
                    )
                    .child(words(why, TEXT, p.ink_3).min_w(0.).shrink().wrap()),
            )
        }
        Offer::Sheet => {
            let spot = Spot::of(place);
            let control = control.to_owned();
            let opener = fields::control_key(pane, &control);
            // The person's own settings for a project open their sheet
            // under the page's authority the opener was drawn under.
            let press = matches!(key.part, DraftPart::PersonalProject(_))
                .then(|| super::pages::personal::press(s, s.id(), key));
            Some(fields::activate(face, opener.clone(), move |s, tx| {
                let window = s.windows.id_of(tx.window_key());
                if start_with(
                    s,
                    window,
                    &control,
                    spot.place(),
                    opener.clone(),
                    press.clone(),
                ) {
                    tx.instant();
                }
            }))
        }
    }
}

/// Opens the sheet over window `which` for an Add at `place`, from the
/// control drawn for the setting at `control`, keyed `opener`. Opens
/// nothing while another dialog is over the window, or where the window
/// may not change the draft, the control isn't drawn, or the place takes
/// no Add on a sheet now ([`add_form::open`]).
pub(super) fn open(
    s: &mut App,
    which: impl Which,
    control: &str,
    place: Place<'_>,
    opener: String,
    tx: &mut Tx,
) -> bool {
    let opened = start(s, which, control, place, opener);
    if opened {
        tx.instant();
    }
    opened
}

/// Opens the sheet as [`open`] does, for a caller with no frame to draw at
/// once: a scene drawn with no window.
fn start(s: &mut App, which: impl Which, control: &str, place: Place<'_>, opener: String) -> bool {
    start_with(s, which, control, place, opener, None)
}

/// Opens the sheet as [`start`] does. `press` is Some for an opener of the
/// person's own settings for a project: the page's authority it was drawn
/// under, without which (None inside) such a sheet never opens.
fn start_with(
    s: &mut App,
    which: impl Which,
    control: &str,
    place: Place<'_>,
    opener: String,
    press: Option<Option<alfonso_core::panes::settings::review::PagePress>>,
) -> bool {
    if !s.windows.has(which) {
        return false;
    }
    let window = s.windows.id_of(which);
    if s.windows.get(window).dialog.is_some() {
        return false;
    }
    place_with(s, window, control, place, opener, press, None)
}

/// Puts the sheet for a new entry at `place` in the place of window
/// `window`'s model dialog, which was opened from the control of the setting
/// at `control`: with the model `chosen` there as the new key, or with a
/// text field for the person to type it. The control has the keyboard back
/// once the sheet closes. False, with the dialog still there, where the
/// place takes no Add now.
pub(super) fn take_over(
    s: &mut App,
    window: WindowId,
    control: &str,
    place: Place<'_>,
    chosen: Option<models::Chosen>,
) -> bool {
    let Some(pane) = super::settings_pane(s, window) else {
        return false;
    };
    let opener = fields::control_key(pane, control);
    place_with(s, window, control, place, opener, None, chosen)
}

/// Gives the sheet in window `window` another model as its new key, chosen
/// in the dialog that stood over it. The fields keep what was filled in.
pub(super) fn choose(s: &mut App, window: WindowId, chosen: models::Chosen) -> bool {
    let Some(Dialog::SettingsAdd(opened)) = &mut *s.windows.get_mut(window).dialog else {
        return false;
    };
    let Own::Model(held) = &mut opened.own else {
        return false;
    };
    let another = held.key != chosen.key;
    **held = chosen;
    if another {
        opened.edited();
    }
    true
}

/// Turns the sheet in window `window` from its chosen model to a text field
/// for the key, which takes the keyboard. The other fields keep what was
/// filled in.
pub(super) fn type_name(s: &mut App, window: WindowId, tx: &mut Tx) {
    if let Some(Dialog::SettingsAdd(opened)) = &mut *s.windows.get_mut(window).dialog
        && matches!(opened.own, Own::Model(_))
    {
        opened.own = Own::Generic;
        opened.name = Some(TextEdit::default());
        opened.edited();
        crate::ui::focus_when_shown(tx, opened.name_key());
    }
}

/// Opens the sheet in place of what is over window `window` now.
fn place_with(
    s: &mut App,
    window: WindowId,
    control: &str,
    place: Place<'_>,
    opener: String,
    press: Option<Option<alfonso_core::panes::settings::review::PagePress>>,
    chosen: Option<models::Chosen>,
) -> bool {
    let binding = match press {
        Some(Some(press)) => add_form::open_personal(s, window, control, place, press),
        Some(None) => None,
        None => add_form::open(s, window, control, place),
    };
    let Some(binding) = binding else {
        return false;
    };
    let Some(opened) = Opened::new(s, binding.clone(), control, place, opener, chosen) else {
        add_form::close(s, &binding);
        return false;
    };
    s.panes.settings.sheets.push(opened.opening());
    s.open_dialog(window, Dialog::SettingsAdd(Box::new(opened)));
    true
}

/// Forgets what every sheet no window holds any more watched, however it
/// went: closed, replaced by another dialog, or its window closed. A sheet
/// still open, on top or under another dialog, keeps its watch.
pub(crate) fn reconcile(s: &mut App) {
    if s.panes.settings.sheets.is_empty() {
        return;
    }
    let held: Vec<latch::SheetId> = s
        .windows
        .ids()
        .into_iter()
        .flat_map(|window| {
            let state = s.windows.get(window);
            state
                .dialog
                .iter()
                .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
                .filter_map(|dialog| match dialog {
                    Dialog::SettingsAdd(opened) => Some(opened.opening()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let gone: Vec<latch::SheetId> = s
        .panes
        .settings
        .sheets
        .iter()
        .copied()
        .filter(|id| !held.contains(id))
        .collect();
    if gone.is_empty() {
        return;
    }
    s.panes.settings.sheets.retain(|id| held.contains(id));
    let state = crate::shown::Shown::quiet(&mut s.data.settings);
    for id in gone {
        state.add_sheets.close(id);
    }
}

/// Window `tx`'s sheet is closing without adding, by Cancel, Escape, its
/// close button or a press outside it: the page scrolls back to the
/// control that opened it, which has the keyboard back.
pub(crate) fn closing(s: &App, tx: &mut Tx) {
    let Some(Dialog::SettingsAdd(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    tx.scroll_into_view_in(
        super::scroll(opened.binding.pane(), "page"),
        opened.opener.clone(),
    );
}

/// Whether the sheet's window went elsewhere since it opened: another
/// page, level or search, or no Settings pane. The sheet then closes,
/// adding nothing.
pub(crate) fn away(s: &App, which: impl Which, opened: &Opened) -> bool {
    add_form::left(s, which, &opened.binding)
}

/// The sheet `id` in window `window`, while it is the window's dialog.
fn sheet(s: &App, window: WindowId, id: latch::SheetId) -> Option<&Opened> {
    match &*s.windows.find(window)?.dialog {
        Some(Dialog::SettingsAdd(opened)) if opened.opening() == id => Some(&**opened),
        _ => None,
    }
}

fn sheet_mut(s: &mut App, window: WindowId, id: latch::SheetId) -> Option<&mut Opened> {
    match &mut *s.windows.find_mut(window)?.dialog {
        Some(Dialog::SettingsAdd(opened)) if opened.opening() == id => Some(&mut **opened),
        _ => None,
    }
}

/// Which of a sheet's boxes a key or an edit is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Typing {
    Name,
    Slot(usize),
}

pub(super) fn edit_of(
    s: &mut App,
    window: WindowId,
    id: latch::SheetId,
    typing: Typing,
) -> Option<&mut TextEdit> {
    let opened = sheet_mut(s, window, id)?;
    match typing {
        Typing::Name => opened.name.as_mut(),
        Typing::Slot(at) => match &mut opened.slots.get_mut(at)?.input {
            Input::Typed { edit, .. } => Some(&mut **edit),
            Input::Picked(_) => None,
        },
    }
}

/// The person typed in one of the sheet's boxes.
pub(super) fn typed(s: &mut App, window: WindowId, id: latch::SheetId, typing: Typing) {
    let Some(opened) = sheet_mut(s, window, id) else {
        return;
    };
    opened.edited();
    if let Typing::Slot(at) = typing
        && let Some(slot) = opened.slots.get_mut(at)
        && let Input::Typed { edit, touched } = &mut slot.input
    {
        *touched = true;
        if slot.control == forms::Scalar::Number {
            crate::ui::number_edit::group_digits(edit);
        }
    }
}

fn settle_number(s: &mut App, window: WindowId, id: latch::SheetId, typing: Typing) {
    let Typing::Slot(at) = typing else { return };
    let Some(slot) = sheet_mut(s, window, id).and_then(|opened| opened.slots.get_mut(at)) else {
        return;
    };
    if slot.control == forms::Scalar::Number
        && let Ok(Some(value)) = slot.value()
        && editing::validate(&slot.field, &value, &slot.at).is_none()
        && let Input::Typed { edit, .. } = &mut slot.input
    {
        crate::ui::number_edit::settle(edit, &rows::field_text(&slot.field, &value));
    }
}

/// The person picked `value` from one of the sheet's menus.
pub(super) fn pick(s: &mut App, window: WindowId, id: latch::SheetId, at: usize, value: Value) {
    let Some(opened) = sheet_mut(s, window, id) else {
        return;
    };
    if let Some(slot) = opened.slots.get_mut(at) {
        slot.input = Input::Picked(Some(value));
        opened.edited();
    }
}

/// The person picked `provider` for a new request limit.
fn pick_provider(s: &mut App, window: WindowId, id: latch::SheetId, provider: String) {
    let Some(opened) = sheet_mut(s, window, id) else {
        return;
    };
    if let Own::Limits { picked } = &mut opened.own
        && picked.as_deref() != Some(provider.as_str())
    {
        *picked = Some(provider);
        opened.edited();
    }
}

/// Takes back the provider picked on a request limit's sheet. A change of
/// the input, so a press made over the pick acts on nothing.
fn unpick(s: &mut App, window: WindowId, id: latch::SheetId) {
    if let Some(opened) = sheet_mut(s, window, id)
        && let Own::Limits { picked } = &mut opened.own
        && picked.take().is_some()
    {
        opened.edited();
    }
}

/// The providers a new request limit in `key`'s draft can be for now:
/// those Voice and Media serves, without the ones that have a limit saved
/// at the level or added in the draft.
fn provider_choices(s: &App, key: &DraftKey) -> Choices {
    let reads = Driver::level_reads(&s.data);
    let saved = reads
        .shown(&s.data.settings, key)
        .and_then(|shown| key.level.document(shown))
        .and_then(|document| document.pointer(media_limits::MAP));
    let drafted = rows::LevelRows::new(&s.data.settings, reads, key, &[])
        .and_then(|rows| rows.value(media_limits::MAP));
    media_limits::choices(
        s.data.module_names.media_providers(),
        saved,
        drafted.as_ref(),
    )
}

/// Unpicks the provider on window `which`'s request limit sheet once it is
/// no longer offered: the connection dropped, Voice and Media restarted
/// without it, or another window gave it a limit. It stays unpicked if it
/// comes back. Whether it unpicked one.
pub(crate) fn follow(s: &mut App, which: impl Which) -> bool {
    if !s.windows.has(which) {
        return false;
    }
    let window = s.windows.id_of(which);
    let Some(Dialog::SettingsAdd(opened)) = &*s.windows.get(window).dialog else {
        return false;
    };
    let Own::Limits {
        picked: Some(picked),
    } = &opened.own
    else {
        return false;
    };
    if provider_choices(s, opened.key())
        .keep(Some(picked))
        .is_some()
    {
        return false;
    }
    let id = opened.opening();
    unpick(s, window, id);
    true
}

/// Add, pressed on the sheet `id` in window `window`. A press made at the
/// input's `revision` acts only while the input is still the one it was
/// made over; Return in a field (`None`) acts on the input as it is. A
/// press on a sheet that has gone, or whose input changed since, does
/// nothing and says nothing. A press on an Add that can't act does
/// nothing either; on one whose setting changed since the sheet opened,
/// the sheet says so for good.
pub(super) fn press(
    s: &mut App,
    window: WindowId,
    id: latch::SheetId,
    revision: Option<u64>,
    tx: &mut Tx,
) {
    if tx.key_repeat() {
        return;
    }
    let Some(opened) = sheet(s, window, id) else {
        return;
    };
    if revision.is_some_and(|revision| revision != opened.revision) || opened.changed {
        return;
    }
    // The provider picked may have stopped being offered since the sheet
    // was drawn, before the window's next poll unpicked it: the press
    // unpicks it and adds nothing.
    if let Own::Limits {
        picked: Some(picked),
    } = &opened.own
        && provider_choices(s, opened.key()).get(picked).is_none()
    {
        unpick(s, window, id);
        return;
    }
    let state = check(s, opened);
    if state.stale {
        if let Some(opened) = sheet_mut(s, window, id) {
            opened.changed = true;
        }
        return;
    }
    if !state.ready {
        return;
    }
    let Some(made) = opened.made() else {
        return;
    };
    let binding = opened.binding.clone();
    let reveal = Reveal::of(opened);
    match add_form::commit(s, window, &binding, made.add()) {
        Ok(path) => added(s, window, &reveal, &path, tx),
        Err(AddFailure::Stale) => {
            if let Some(opened) = sheet_mut(s, window, id) {
                opened.changed = true;
            }
        }
        Err(AddFailure::Refused(why)) => {
            if let Some(opened) = sheet_mut(s, window, id) {
                opened.said = said(opened, &why);
            }
        }
    }
}

/// Where a sheet's form stood, to show the person what its Add made.
struct Reveal {
    key: DraftKey,
    pane: u64,
    /// The table's own setting, for a new row; the control's otherwise.
    control: String,
    entry: bool,
    name: String,
    table: bool,
}

impl Reveal {
    fn of(opened: &Opened) -> Self {
        Self {
            key: opened.key().clone(),
            pane: opened.binding.pane(),
            control: opened.binding.opening().target().path.clone(),
            entry: matches!(opened.shape, Shape::Entry { .. }),
            name: opened.name_text().to_owned(),
            table: matches!(opened.shape, Shape::Table { .. }),
        }
    }
}

/// The Add staged the new value at `path`: the sheet closes, a new entry
/// opens on the page, and the page shows the new row with the keyboard on
/// it.
fn added(s: &mut App, window: WindowId, reveal: &Reveal, path: &str, tx: &mut Tx) {
    s.close_dialog(window);
    tx.instant();
    let pane = reveal.pane;
    if reveal.entry {
        let own = super::views_mut(s, window);
        own.open_entries
            .insert((reveal.key.clone(), path.to_owned()));
    }
    let row = if reveal.table {
        fields::table_row_key(pane, &reveal.control, &reveal.name)
    } else {
        fields::row_key(pane, path)
    };
    tx.scroll_into_view_in(super::scroll(pane, "page"), row);
    // A new item's or key's own control, an entry's fold, or the row's
    // first cell.
    crate::ui::focus_when_shown(tx, fields::control_key(pane, path));
}

/// What a refused Add leaves the sheet saying, and where.
fn said(opened: &Opened, why: &Refused) -> Option<Said> {
    let name = opened.name_text();
    match why {
        Refused::Name(refusal) => Some(Said::Name(
            refusal
                .reason(name)
                .unwrap_or_else(|| complete_add::NOT_AT_THIS_LEVEL.into()),
        )),
        Refused::Incomplete => None,
        Refused::Invalid(issue) => Some(opened.slot_at(&issue.path).map_or_else(
            || Said::Above(issue.reason.clone()),
            |at| Said::Slot(at, issue.reason.clone()),
        )),
        // Every check of what the sheet was opened over (`add_form::holds`)
        // passed when Add was pressed, so the setting is the one the sheet
        // opened on: its Add can't go in at this level.
        Refused::Unavailable => Some(Said::Above(complete_add::NOT_AT_THIS_LEVEL.into())),
        other => other.reason(name).map(Said::Above),
    }
}

impl Opened {
    /// The slot whose value holds the setting at `path`, where one does.
    fn slot_at(&self, path: &str) -> Option<usize> {
        let base = match &self.shape {
            Shape::List(list) => return path.starts_with(list.as_str()).then_some(0),
            Shape::Keyed(map) | Shape::Entry { map, .. } => editing::join(map, self.name_text()),
            Shape::Table { .. } => String::new(),
        };
        self.slots.iter().position(|slot| {
            let full = match &self.shape {
                Shape::Table { .. } => editing::join(&slot.at, self.name_text()),
                _ => format!("{base}{}", slot.at),
            };
            path == full || path.starts_with(&format!("{full}/"))
        })
    }
}

/// What the sheet's input reads as now, from core's checks that only read.
struct Check {
    /// The setting changed since the sheet opened: Add stages nothing.
    stale: bool,
    /// Why no setting here can be changed for now. Add works again once
    /// that is over.
    locked: Option<&'static str>,
    /// Words above the footer.
    above: Option<String>,
    /// Words under the name.
    name: Option<String>,
    /// Words under each value's field.
    slots: Vec<Option<String>>,
    /// Whether Add acts.
    ready: bool,
}

impl Check {
    /// A refusal from judging a value as the Add will: words under the
    /// value's field or above the footer, or none where the sheet only
    /// waits for more input.
    fn refused(&mut self, opened: &Opened, at: Option<usize>, why: Refused) {
        self.ready = false;
        match why {
            Refused::Incomplete | Refused::Unavailable => {}
            Refused::Invalid(issue) => {
                match opened.slot_at(&issue.path).or(at) {
                    Some(at) => self.slot(at, issue.reason),
                    None => self.above(issue.reason),
                };
            }
            other => {
                if let Some(words) = other.reason(opened.name_text()) {
                    self.above(words);
                }
            }
        }
    }

    fn slot(&mut self, at: usize, words: String) {
        if let Some(slot) = self.slots.get_mut(at)
            && slot.is_none()
        {
            *slot = Some(words);
        }
    }

    fn above(&mut self, words: String) {
        self.above.get_or_insert(words);
    }
}

/// Judges the sheet's input as its Add would, reading the draft and
/// never changing it.
fn check(s: &App, opened: &Opened) -> Check {
    let settings = &s.data.settings;
    let key = opened.key();
    let locked = super::routing_page::says_locked(s, key);
    let stale =
        opened.changed || locked.is_none() && !add_form::holds(s, opened.window(), &opened.binding);
    let mut state = Check {
        stale,
        locked,
        above: None,
        name: None,
        slots: vec![None; opened.slots.len()],
        ready: !stale && locked.is_none(),
    };
    // What an earlier Add said stays until the input changes.
    match &opened.said {
        Some(Said::Above(words)) => state.above(words.clone()),
        Some(Said::Name(words)) => state.name = Some(words.clone()),
        Some(Said::Slot(at, words)) => state.slot(*at, words.clone()),
        None => {}
    }
    state.ready &= opened.said.is_none();
    if let Some(why) = settings.add_blocked(key, opened.place()) {
        state.refused(opened, None, why);
    }
    let name = opened.name_text();
    let named = !opened.takes_name()
        || (!name.trim().is_empty()
            && match settings.name_refusal(key, opened.place(), name) {
                Some(why) => {
                    if state.name.is_none() {
                        state.name = why.reason(name);
                    }
                    false
                }
                None => true,
            });
    state.ready &= named;
    let values: Vec<Option<Option<Value>>> = opened
        .slots
        .iter()
        .enumerate()
        .map(|(at, slot)| match slot.value() {
            Ok(value) => Some(value),
            Err(words) => {
                state.slot(at, words);
                state.ready = false;
                None
            }
        })
        .collect();
    // A request limit starts at the lowest the sheet takes, above the
    // schema's own minimum.
    if matches!(opened.own, Own::Limits { .. })
        && let Some(Some(Some(value))) = values.first()
        && let Some(words) = media_limits::below_lowest(value)
    {
        state.slot(0, words);
        state.ready = false;
    }
    let Some(Ok(schema)) = settings.schemas.get(&key.module_id) else {
        state.ready = false;
        return state;
    };
    let level = &key.level;
    match &opened.shape {
        Shape::List(list) => {
            if let Some(Some(value)) = values.first() {
                let path = editing::join(list, "0");
                match complete_add::ready(schema, level, &path, value.as_ref(), Fill::Item) {
                    Ok(item) => {
                        if let Some(words) = entry_refusal(settings, schema, key, list, &item) {
                            state.ready = false;
                            state.slot(0, words);
                        }
                    }
                    Err(why) => state.refused(opened, Some(0), why),
                }
            }
        }
        Shape::Keyed(map) => {
            if let Some(Some(value)) = values.first() {
                judge(&mut state, opened, schema, map, named, 0, value.as_ref());
            }
        }
        Shape::Entry { map, start } => {
            if let Some(entry) = opened.entry(start) {
                if named {
                    let path = editing::join(map, name);
                    if let Err(why) =
                        complete_add::ready(schema, level, &path, Some(&entry), Fill::Value)
                    {
                        state.refused(opened, None, why);
                    }
                } else if let Some(issue) = entry_field(schema, key, map)
                    .and_then(|field| editing::validate(field, &entry, ""))
                {
                    // Until the entry has a name only what a field breaks
                    // is said, beside that field.
                    if let Some(at) = opened.slots.iter().position(|slot| {
                        issue.path == slot.at || issue.path.starts_with(&format!("{}/", slot.at))
                    }) {
                        state.slot(at, issue.reason);
                    }
                }
            } else {
                state.ready = false;
            }
        }
        Shape::Table { taking, .. } => {
            for (at, column) in taking.iter().enumerate() {
                if let Some(Some(value)) = values.get(at) {
                    judge(
                        &mut state,
                        opened,
                        schema,
                        column,
                        named,
                        at,
                        value.as_ref(),
                    );
                }
            }
        }
    }
    state
}

/// Why `item`, added at the end of the list at `list` in `key`'s draft,
/// would break the rule core keeps for that list's items beyond their
/// schema (`entry_rules`: a website must be a plain host name not already
/// listed). The rule is judged against the list as the page shows it now,
/// the draft's where there is one, else the saved list, as the Add will
/// judge it when it stages. None where no rule applies. Only reads, and
/// never starts a draft.
fn entry_refusal(
    settings: &SettingsState,
    schema: &Schema,
    key: &DraftKey,
    list: &str,
    item: &Value,
) -> Option<String> {
    let rule = entry_rules::rule_at(schema, key, list)?;
    let pair = settings.show_pairs.get(key)?;
    let shown = match settings.drafts.get(key) {
        Some(draft) => draft.preview(schema, pair, list),
        None => pair.shown.value_at(list).cloned(),
    };
    let mut items = match shown {
        Some(Value::Array(items)) => items,
        _ => Vec::new(),
    };
    items.push(item.clone());
    rule.refusal(&items, items.len() - 1)
}

/// Judges the value of a new key of the map at `map`, given at slot `at`:
/// as the Add would once the name reads, else only by the value's own
/// rules, which need no name.
fn judge(
    state: &mut Check,
    opened: &Opened,
    schema: &Schema,
    map: &str,
    named: bool,
    at: usize,
    value: Option<&Value>,
) {
    let key = opened.key();
    if named {
        let path = editing::join(map, opened.name_text());
        if let Err(why) = complete_add::ready(schema, &key.level, &path, value, Fill::Value) {
            state.refused(opened, Some(at), why);
        }
        return;
    }
    if let (Some(value), Some(field)) = (value, entry_field(schema, key, map))
        && let Some(issue) = editing::validate(field, value, "")
    {
        state.slot(at, issue.reason);
    }
}

/// The declaration a new key of the map at `map` takes.
fn entry_field<'a>(schema: &'a Schema, key: &DraftKey, map: &str) -> Option<&'a Field> {
    let field = editing::allowed_field(schema, &key.level, map)?;
    match forms::form(field, forms::Position::Row) {
        forms::Form::Map(form) => Some(form.value),
        _ => None,
    }
}

/// The sheet as window `s` draws it.
pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let state = check(s, opened);
    let mut body = col()
        .key(format!("settings-add-body-{}", opened.tag()))
        .w_full()
        .min_w(0.)
        .pt(S16)
        .px(INSET)
        .pb(BELOW);
    // The first field takes the keyboard as the sheet opens.
    let mut first = true;
    // Each field after the first stands `ROW_GAP` under the one before;
    // `any_above` says whether one stands above already. A request limit's
    // provider row stands above the fields even where it holds no menu
    // to take the keyboard.
    let mut any_above = false;
    let row_above = |any_above: bool| if any_above { ROW_GAP } else { 0. };
    if let Own::Limits { picked } = &opened.own {
        let (provider, menu) = provider_row(s, opened, picked.as_deref(), state.name.as_deref());
        first = !menu;
        any_above = true;
        body = body.child(provider);
    }
    if let Own::Model(chosen) = &opened.own {
        // With no field on the sheet to take the keyboard, this button does.
        let focus = opened.slots.is_empty();
        let model = model_row(s, opened, chosen, focus, !state.stale);
        body = body.child(stacked(p, rules_words::MODEL, model, state.name.as_deref()));
        any_above = true;
    }
    if let Some(name) = &opened.name {
        let field = text_box(
            s,
            opened,
            Typing::Name,
            name,
            Boxed {
                label: copy::NAME,
                hint: "",
                invalid: state.name.is_some(),
                number: false,
                first,
            },
        );
        body = body
            .child(stacked(p, copy::NAME, field, state.name.as_deref()).mt(row_above(any_above)));
        first = false;
        any_above = true;
    }
    for (at, slot) in opened.slots.iter().enumerate() {
        let said = state.slots.get(at).cloned().flatten();
        body = body
            .child(slot_row(s, opened, at, slot, said.as_deref(), first).mt(row_above(any_above)));
        first = false;
        any_above = true;
    }
    if let Some(helper) = &opened.helper {
        body = body.child(crate::ui::refusal_text(helper, false, |plain| {
            words(plain, BODY, p.ink_3)
                .min_w(0.)
                .wrap()
                .mt(HELPER_ABOVE)
        }));
    }
    if let Some(effect) = opened.words.effect {
        body = body.child(
            words(effect, BODY, p.ink_3)
                .min_w(0.)
                .wrap()
                .mt(EFFECT_ABOVE),
        );
    }
    // A change under the sheet, or a refused Add, is said last, just above
    // the footer.
    let above = if state.stale {
        Some(latch::CHANGED.to_owned())
    } else if let Some(locked) = state.locked {
        Some(locked.to_owned())
    } else {
        state.above.clone()
    };
    if let Some(above) = above {
        body = body.child(
            words(&above, TEXT, p.danger)
                .key(format!("settings-add-said-{}", opened.tag()))
                .role("status")
                .label(above.clone())
                .min_w(0.)
                .wrap()
                .mt(ROW_GAP),
        );
    }
    // A light body between a grey head and foot, as the Settings forms fill
    // them: the pane's sheet for the body, and the set-in surface the model
    // dialog gives its search and providers for the head and foot.
    let mut head = Head::new(s, opened.words.heading.clone());
    head.subtitle.clone_from(&opened.words.subtitle);
    head.fill = Some(p.sheet_2);
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.fill = Some(p.sheet_2);
    foot.actions.push(cancel(s, opened));
    foot.actions.push(confirm(s, opened, state.ready));
    let label = match &opened.words.subtitle {
        Some(subtitle) => format!("{}, {subtitle}", opened.words.heading),
        None => opened.words.heading.clone(),
    };
    Frame {
        width: WIDTH,
        label,
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head,
        body,
        foot,
    }
}

fn cancel(s: &App, opened: &Opened) -> FootAction {
    let parent = format!("settings-add-cancel-{}", opened.tag());
    foot_action(s, CANCEL_KEY, copy::CANCEL, Weight::Plain).bind(|button| {
        row().key(parent).child(
            button
                .cursor(Cursor::Pointer)
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(crate::dialog::close_pressed),
        )
    })
}

/// Add, which acts only while the input is complete and valid. Its parent
/// is keyed by the opening and the input's revision, so a pointer held on
/// it while the input changes comes up on nothing.
fn confirm(s: &InWindow, opened: &Opened, ready: bool) -> FootAction {
    let words = opened.words.primary;
    let parent = opened.press_key();
    let (window, id, revision) = (s.id(), opened.opening(), opened.revision);
    let spoken = match &opened.words.subtitle {
        Some(subtitle) => format!("{words}, {subtitle}"),
        None => words.to_owned(),
    };
    if !ready {
        return foot_action(s, ADD_KEY, words, Weight::Preparing).bind(|button| {
            row().key(parent).child(
                button
                    .label(spoken)
                    .disabled(true)
                    .focusable(false)
                    .cursor(Cursor::Default),
            )
        });
    }
    foot_action(s, ADD_KEY, words, Weight::Primary).bind(|button| {
        row().key(parent).child(
            button
                .label(spoken)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(move |s: &mut App, tx: &mut Tx| press(s, window, id, Some(revision), tx)),
        )
    })
}

/// How one of the sheet's text boxes is drawn.
struct Boxed<'a> {
    label: &'a str,
    /// The faint words while the box is empty.
    hint: &'a str,
    invalid: bool,
    /// A number's box: short, its digits at the right end.
    number: bool,
    /// Takes the keyboard as the sheet opens.
    first: bool,
}

fn text_box(s: &InWindow, opened: &Opened, typing: Typing, edit: &TextEdit, how: Boxed<'_>) -> El {
    let p = &s.palette;
    let (window, id) = (s.id(), opened.opening());
    let key = match typing {
        Typing::Name => opened.name_key(),
        Typing::Slot(at) => opened.slot_key(at),
    };
    // A number's faint words read from the start, or they are cut off.
    let end = how.number && !edit.text.is_empty();
    let field = text_input(edit, BODY)
        .key(key)
        .label(how.label)
        .single_line()
        .placeholder(how.hint, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .align(if end { Align::End } else { Align::Start })
        .h(CONTROL_FIELD)
        .align_y(Align::Center)
        .min_w(0.)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., if how.invalid { p.danger } else { p.rule })
        .border_layout()
        .tab_index(BODY_TAB)
        .on_edit(move |s: &mut App| s.editor_or_spare(move |s| edit_of(s, window, id, typing)))
        .on_input_change(move |s: &mut App, _tx: &mut Tx| typed(s, window, id, typing))
        .on_focus_change(move |s: &mut App, focused, _| {
            if how.number && !focused {
                settle_number(s, window, id, typing);
            }
        })
        .on_submit(move |s: &mut App, tx: &mut Tx| {
            if how.number {
                settle_number(s, window, id, typing);
            }
            press(s, window, id, None, tx);
        });
    let field = if how.number {
        let hint = rune::text::measure(copy::ENTER_NUMBER, &[], BODY, None).0;
        field.w(NUMBER_WIDTH.max(hint.ceil() + 2. * S10 + 2.))
    } else {
        field.w_full()
    };
    if how.first { field.autofocus() } else { field }
}

/// One value's field with its label, and what it says under it.
fn slot_row(
    s: &InWindow,
    opened: &Opened,
    at: usize,
    slot: &Slot,
    said: Option<&str>,
    first: bool,
) -> El {
    let p = &s.palette;
    match &slot.input {
        Input::Picked(picked) => {
            let control = menu(s, opened, at, slot, picked.as_ref(), first);
            beside(p, &slot.label, control, said, None, false)
        }
        Input::Typed { edit, .. } => {
            let number = slot.control == forms::Scalar::Number;
            let hint = if number {
                copy::ENTER_NUMBER
            } else {
                opened.words.example.unwrap_or("")
            };
            let field = text_box(
                s,
                opened,
                Typing::Slot(at),
                edit,
                Boxed {
                    label: &slot.label,
                    hint,
                    invalid: said.is_some(),
                    number,
                    first,
                },
            );
            if number {
                // An error that only repeats the bounds is said alone, not
                // under the same words in grey.
                let help = copy::number_help(&slot.field)
                    .filter(|help| !said.is_some_and(|said| help.contains(said.trim())));
                beside(p, &slot.label, field, said, help.as_deref(), true)
            } else {
                stacked(p, &slot.label, field, said)
            }
        }
    }
}

/// A menu of the value's choices, or On and Off for a switch. Unpicked,
/// it says [`copy::CHOOSE`]; picking is the only way to give it a value.
fn menu(
    s: &InWindow,
    opened: &Opened,
    at: usize,
    slot: &Slot,
    picked: Option<&Value>,
    first: bool,
) -> El {
    let p = &s.palette;
    let (window, id) = (s.id(), opened.opening());
    let options: Vec<(String, Value)> = match slot.control {
        forms::Scalar::Switch => vec![
            (rules_words::SWITCH_ON.into(), Value::Bool(true)),
            (rules_words::SWITCH_OFF.into(), Value::Bool(false)),
        ],
        _ => slot
            .field
            .choices
            .iter()
            .map(|value| (rows::choice_label(&slot.field, value), value.clone()))
            .collect(),
    };
    let selection = picked.and_then(|picked| options.iter().position(|(_, value)| value == picked));
    let face_words = selection
        .map_or(copy::CHOOSE, |at| options[at].0.as_str())
        .to_owned();
    let anchor = opened.slot_key(at);
    let face = fields::dropdown(&face_words, p)
        .label(slot.label.clone())
        .tab_index(BODY_TAB);
    let face = if first { face.autofocus() } else { face };
    fields::activate(face, anchor.clone(), move |s, tx| {
        let items = options
            .iter()
            .cloned()
            .map(|(words, value)| {
                crate::menu::Item::action(words, move |s: &mut App, _| {
                    pick(s, window, id, at, value);
                })
            })
            .collect();
        // A screen reader names the menu as the page's menus are named.
        let menu = crate::menu::Opened::new(anchor.clone(), "Choices", items).checked(selection);
        let menu = if selection.is_some() {
            menu.highlight_checked()
        } else {
            menu.highlight_first()
        };
        menu.show(s, tx);
    })
}

/// The model chosen as a new entry's key: its provider's mark, its name and
/// its exact id, with the button that goes back to choose another. A model
/// the catalog doesn't name shows its id alone.
fn model_row(
    s: &InWindow,
    opened: &Opened,
    chosen: &models::Chosen,
    focus: bool,
    enabled: bool,
) -> El {
    let p = &s.palette;
    let (window, id) = (s.id(), opened.opening());
    let (provider, model) = chosen.key.split_once('/').unwrap_or_default();
    let named = chosen.name != model;
    let change = opened.change_key();
    let button = fields::command(
        p,
        CHANGE,
        action::Weight::Plain,
        action::Size::Compact,
        enabled,
    )
    .label(CHANGE_SPOKEN);
    let button = if enabled {
        let button = button.focusable(true).tab_index(BODY_TAB);
        let button = if focus { button.autofocus() } else { button };
        fields::activate(button, change, move |s, tx| {
            change_model(s, window, id, tx);
        })
    } else {
        button
            .key(change)
            .disabled(true)
            .focusable(false)
            .cursor(Cursor::Default)
    };
    let id_style = if named { CODE_SMALL } else { CODE };
    let id_ink = if named { p.ink_3 } else { p.ink };
    row()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(
            row()
                .key(format!("settings-add-model-{}", opened.tag()))
                .label(if named {
                    format!("{}, {}", chosen.name, chosen.key)
                } else {
                    chosen.key.clone()
                })
                .role("group")
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S8)
                .center_y()
                .help(chosen.key.clone())
                .child(crate::dialog::model::mark(provider, p.ink_2).shrink_by(0.))
                .children(named.then(|| {
                    words(&chosen.name, BODY, p.ink)
                        .a11y_hidden()
                        .min_w(0.)
                        .shrink()
                        .truncate()
                }))
                .child(
                    words(&chosen.key, id_style, id_ink)
                        .a11y_hidden()
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
        )
        .child(button.shrink_by(0.))
}

/// Change…, pressed on the sheet `id`: the model dialog comes back over it
/// as it was left.
fn change_model(s: &mut App, window: WindowId, id: latch::SheetId, tx: &mut Tx) {
    let Some(opened) = sheet(s, window, id) else {
        return;
    };
    let (Own::Model(chosen), Shape::Entry { map, .. }) = (&opened.own, &opened.shape) else {
        return;
    };
    let (chosen, map) = (chosen.clone(), map.clone());
    let (key, change) = (opened.key().clone(), opened.change_key());
    models::change_chosen(s, tx, (&key, &map), &chosen, change);
}

/// The provider of a new request limit, with what the sheet says of it: a
/// menu of the providers Voice and Media serves without a limit yet, or,
/// where none can be picked, why, in its place. Whether the menu is drawn.
fn provider_row(
    s: &InWindow,
    opened: &Opened,
    picked: Option<&str>,
    said: Option<&str>,
) -> (El, bool) {
    let p = &s.palette;
    let label = media_limits::words::PROVIDER;
    let providers = match provider_choices(s, opened.key()) {
        Choices::Open(providers) if !providers.is_empty() => providers,
        other => {
            let why = match other {
                Choices::Unknown => media_limits::words::UNKNOWN,
                Choices::NoProviders => media_limits::words::NONE,
                Choices::Open(_) => media_limits::words::ALL_LIMITED,
            };
            let control = words(why, TEXT, p.ink_3)
                .key(opened.provider_key())
                .min_w(0.)
                .shrink()
                .wrap();
            return (beside(p, label, control, said, None, false), false);
        }
    };
    let (window, id) = (s.id(), opened.opening());
    // A pick no longer offered reads as none, until the window's poll
    // takes it back ([`follow`]).
    let selection =
        picked.and_then(|picked| providers.iter().position(|provider| provider.id == picked));
    let face_words = selection
        .map_or(copy::CHOOSE, |at| providers[at].name.as_str())
        .to_owned();
    let anchor = opened.provider_key();
    let face = fields::dropdown(&face_words, p)
        .label(label)
        .tab_index(BODY_TAB)
        .autofocus();
    let options: Vec<(String, String)> = providers
        .into_iter()
        .map(|provider| (provider.name, provider.id))
        .collect();
    let control = fields::activate(face, anchor.clone(), move |s, tx| {
        let items = options
            .iter()
            .cloned()
            .map(|(name, provider)| {
                crate::menu::Item::action(name, move |s: &mut App, _| {
                    pick_provider(s, window, id, provider);
                })
            })
            .collect();
        let menu = crate::menu::Opened::new(anchor.clone(), "Choices", items).checked(selection);
        let menu = if selection.is_some() {
            menu.highlight_checked()
        } else {
            menu.highlight_first()
        };
        menu.show(s, tx);
    });
    // The menu stays at the row's end, as every menu on the sheet does.
    (beside(p, label, control, said, None, false), true)
}

/// A label over its full-width field, with what the sheet says of it.
fn stacked(p: &Palette, label: &str, field: El, said: Option<&str>) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(LABEL_GAP)
        .child(words(label, LABEL, p.ink).min_w(0.).wrap().a11y_hidden())
        .child(field)
        .children(said.map(|said| danger(p, said)))
}

/// A label with its short control beside it, and what the sheet says of
/// it: a menu at the row's end, or a number's box right after its label
/// (`follows`), with its bounds under it.
fn beside(
    p: &Palette,
    label: &str,
    control: El,
    said: Option<&str>,
    help: Option<&str>,
    follows: bool,
) -> El {
    let label = words(label, LABEL, p.ink)
        .min_w(0.)
        .shrink()
        .wrap()
        .a11y_hidden();
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(if follows { NUMBER_GAP } else { S16 })
                .center_y()
                .child(if follows { label } else { label.grow(1.) })
                .child(control),
        )
        .children(help.map(|help| words(help, TEXT, p.ink_3).min_w(0.).wrap()))
        .children(said.map(|said| danger(p, said)))
}

fn danger(p: &Palette, said: &str) -> El {
    words(said, TEXT, p.danger)
        .role("status")
        .label(said.to_owned())
        .min_w(0.)
        .wrap()
}

fn words(value: &str, style: TextStyle, ink: rune::Color) -> El {
    text(value.to_owned()).font(style).color(ink)
}

#[path = "scenes/media_limits.rs"]
pub(crate) mod scenes;

#[cfg(test)]
tests_in! { settings:
    #[path = "sheet_tests.rs"]
    mod tests;
}

#[cfg(test)]
tests_in! { settings:
    #[path = "media_limit_tests.rs"]
    mod media_limit_tests;
}
