//! A model choice edits the draft, never the active model. It is a dialog
//! over the window whose control opened it: the two columns of providers
//! and models the Fonso's model dialog shows, and under them a row for
//! each value a model added to a map goes in with. It offers the models
//! this computer's AI Model Routing lists for its runners, read afresh
//! each time the dialog opens and at each Try again; the model catalog
//! never adds a model or stands in for one, and nothing typed is taken as
//! a model. A setting can take fewer than those: only the models its own
//! schema lists, or only one provider's, whose id is then stored alone
//! ([`Kind`]). Where a map holds an object under each model, the model
//! chosen goes to the sheet for the new entry ([`super::sheet`]), and
//! nothing changes before that sheet's own Add. Each window has its own dialog, bound to the setting, the page
//! and the connection it was opened on: once any of them changes, the
//! dialog closes and nothing it showed can change the draft.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::editing::complete_add::Place;
use alfonso_core::panes::settings::editing::model_keys::{ModelTarget, Restriction, ValueTarget};
use alfonso_core::panes::settings::editing::{self, DraftForms};
use alfonso_core::panes::settings::models::Offer;
use alfonso_core::panes::settings::models::kinds::{self, Kind};
use alfonso_core::panes::settings::{review, words};
use alfonso_core::wire::model_names::Names;
use alfonso_core::wire::settings::DraftKey;
use rune::{El, KeyEvent, TextEdit, Tx};
use serde_json::Value;

use super::{act, fields, key_for, settings_pane, sheet, views, views_mut};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::source::settings_reads::{Connection, Driver, ModelAnswer, ModelList, ModelSource};
use crate::state::window::WindowState;
use crate::state::{App, WindowId};

mod choice;
mod dialog;
pub(super) mod page;
mod values;

use choice::Choice;
pub(crate) use dialog::draw;
use values::Column;

/// What a model the setting's own rules refuse says beside it.
const ALREADY_SET: &str = "Already set";
const NOT_ALLOWED: &str = "Not allowed here";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Keys,
    /// A key of a map whose values are objects.
    Entry,
    Field,
    Item(usize),
    Append,
}

impl Target {
    /// Whether the model chosen is added, rather than put in place of a
    /// value: the dialog's title and its button say which.
    fn adds(self) -> bool {
        matches!(self, Self::Keys | Self::Entry | Self::Append)
    }
}

/// The control a choice opens from, as it was drawn.
#[derive(Clone)]
struct Opener {
    key: DraftKey,
    /// The control's setting, which the choice's words are keyed by.
    anchor: String,
    /// The map, setting or list the model goes into.
    path: String,
    target: Target,
    /// What the control acted on as it was drawn: a choice made once its
    /// row, its draft or its schema has been replaced does nothing.
    drawn: editing::Target,
}

impl Opener {
    fn new(
        s: &App,
        key: &DraftKey,
        (anchor, path): (&str, &str),
        target: Target,
        item: Option<Option<Value>>,
    ) -> Self {
        let drawn = fields::target(s, key, anchor);
        Self {
            key: key.clone(),
            anchor: anchor.into(),
            path: path.into(),
            target,
            drawn: match item {
                Some(value) => drawn.item(value),
                None => drawn,
            },
        }
    }

    /// Which models the control's setting takes. None once the schema no
    /// longer has it as a setting for a model.
    fn kind(&self, s: &App) -> Option<Kind> {
        let schema = s.data.settings.schemas.get(&self.key.module_id)?;
        let schema = schema.as_ref().ok()?;
        match self.target {
            Target::Keys | Target::Entry => Some(Kind::Any),
            Target::Field | Target::Item(_) => Kind::at(schema, &self.anchor),
            Target::Append => Kind::of_items(schema, &self.path),
        }
    }

    /// Whether the setting also takes one thinking level of a model.
    fn takes_level(&self, s: &App) -> bool {
        let Some(Ok(schema)) = s.data.settings.schemas.get(&self.key.module_id) else {
            return false;
        };
        let at = |path: &str| editing::known_field(schema, path);
        let field = match self.target {
            // No text field takes a key of a map of single values.
            Target::Keys => None,
            Target::Entry => at(&self.path),
            Target::Field | Target::Item(_) => at(&self.anchor),
            Target::Append => at(&self.path).and_then(|list| list.items.as_deref()),
        };
        field.is_some_and(kinds::takes_level)
    }

    fn model_target(&self) -> ModelTarget<'_> {
        match self.target {
            Target::Keys => ModelTarget::Keys(&self.path),
            Target::Entry => ModelTarget::Entry(&self.path),
            Target::Field => ModelTarget::Value(ValueTarget::Field(&self.path)),
            Target::Item(at) => ModelTarget::Value(ValueTarget::Item(&self.path, at)),
            Target::Append => ModelTarget::Value(ValueTarget::Append(&self.path)),
        }
    }
}

/// What the choice acts on as the level being edited holds it now, its
/// draft included: each of a map's columns with whether the level may set
/// it and the entries the level holds, a setting's own value, a list's
/// item, or the list an item is added to. Another window's edit elsewhere
/// leaves it as it was; once it changes, the choice closes.
type Held = Option<Vec<(String, bool, Option<Value>)>>;

fn held(forms: &DraftForms<'_>, opener: &Opener) -> Held {
    match opener.target {
        Target::Keys => forms.model_columns(&opener.path).map(|columns| {
            columns
                .iter()
                .map(|column| {
                    let held = forms.level_value(&column.path);
                    (column.path.clone(), column.available, held)
                })
                .collect()
        }),
        Target::Entry | Target::Field => Some(vec![(
            opener.path.clone(),
            true,
            forms.level_value(&opener.path),
        )]),
        Target::Item(_) => Some(vec![(
            opener.anchor.clone(),
            true,
            forms.preview(&opener.anchor),
        )]),
        Target::Append => Some(vec![(
            opener.path.clone(),
            true,
            forms.preview(&opener.path),
        )]),
    }
}

/// The versions of what a choice's rules and labels are worked out from:
/// the settings and drafts, the reviews, and the names of models.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Seen {
    settings: u64,
    reads: u64,
    names: u64,
}

impl Seen {
    fn of(s: &App) -> Self {
        Self {
            settings: Shown::version(&s.data.settings),
            reads: Driver::reads_version(&s.data),
            names: Shown::version(&s.data.model_names),
        }
    }
}

/// One window's model choice: the dialog's own state.
pub struct Opened {
    /// The Settings pane the choice opened from.
    pane: u64,
    opener: Opener,
    page: Page,
    connection: Connection,
    choice: Choice,
    /// The page's title, which the dialog's subtitle names.
    page_title: String,
    /// The values a model added to a map goes in with, one per column in
    /// the order the page declares them. Empty for a setting or a list.
    columns: Vec<Column>,
    held: Held,
    seen: Seen,
    /// Whether the model picked can go in now, with every value valid.
    ready: bool,
    /// What the search field holds.
    edit: TextEdit,
    /// Whether the arrow keys last moved the pick, so the picked row shows
    /// its exact provider and model as the pointer resting on it would.
    keyed: bool,
    /// Whether the choice stands over the sheet for a new entry, to change
    /// the model the sheet has: what is chosen goes back to that sheet.
    over_sheet: bool,
    /// Whether the setting also takes one thinking level of a model, which
    /// is typed.
    levels: bool,
    /// The model picked as the dialog opened, which a sheet had chosen.
    began: Option<String>,
    /// The values of a setting's own list that this computer can't use for
    /// want of something, each with what it needs.
    unmet: Vec<(String, String)>,
    /// Read once for this opening. A new module catalog invalidates the
    /// old reasons, even if the setting still offers the same model ids.
    speech: Option<alfonso_core::wire::voice::engines::Engines>,
    catalog: u64,
}

impl Opened {
    /// Whether a model was picked, or a value given to go in with it.
    pub(crate) fn holds_changes(&self) -> bool {
        let given = |column: &Column| column.given != values::Given::Start;
        self.choice.picked_value() != self.began || self.columns.iter().any(given)
    }
}

/// What a choice listed, found and picked, kept by the sheet for a new
/// entry while the sheet has the model chosen. Going back to the choice
/// finds all of it again, without asking Routing twice.
#[derive(Clone)]
struct Kept {
    choice: Choice,
    connection: Connection,
}

/// A model chosen for a new entry of a map, on its way to the entry's sheet
/// and back.
#[derive(Clone)]
pub(super) struct Chosen {
    /// The map's new key, byte for byte.
    pub(super) key: String,
    /// The model as a person reads it.
    pub(super) name: String,
    kept: Kept,
}

impl Opened {
    /// The control the dialog opened from, which takes the keyboard back
    /// when the dialog closes without adding anything.
    pub(crate) fn opener_key(&self) -> String {
        fields::control_key(self.pane, &self.opener.anchor)
    }
}

fn is_choice(dialog: &Dialog) -> bool {
    matches!(dialog, Dialog::SettingsModel(_))
}

/// The window's own choice, read without marking anything that draws it.
/// Another dialog can stand over it: what it asked for still lands in it.
fn own(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.get(window).peek_dialog(is_choice)? {
        Dialog::SettingsModel(opened) => Some(opened),
        _ => None,
    }
}

/// Changes window `window`'s choice through `change`, which says whether
/// anything a draw shows changed.
fn change(s: &mut App, window: WindowId, change: impl FnOnce(&mut Opened) -> bool) -> bool {
    change_in(s.windows.get_mut(window), change)
}

/// [`change`], for a caller that reads the rest of the app meanwhile.
fn change_in(held: &mut WindowState, change: impl FnOnce(&mut Opened) -> bool) -> bool {
    held.change_dialog(is_choice, |dialog| match dialog {
        Dialog::SettingsModel(opened) => change(opened),
        _ => false,
    })
}

/// Window `window`'s choice, to change something any draw of it shows.
/// A window holding no choice is looked at without marking it changed.
fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    match s.dialog_in_mut(window, is_choice)? {
        Dialog::SettingsModel(opened) => Some(opened),
        _ => None,
    }
}

/// Whether the window still shows what its choice was opened on: the
/// same Settings pane, page and draft, drawn over the same schema and
/// draft round, over the same connection.
fn bound(s: &App, window: WindowId, opened: &Opened) -> bool {
    let key = &opened.opener.key;
    settings_pane(s, window) == Some(opened.pane)
        && Shown::peek(&s.windows.get(window).panes.settings).page == opened.page
        && key_for(s, window).as_ref() == Some(key)
        && opened
            .opener
            .drawn
            .holds(&s.data.settings, Driver::level_review(&s.data).round(key))
        && Driver::connection(&s.data) == opened.connection
}

/// The draft's rules as `key`'s level applies them, read without changing
/// the draft or marking anything that draws it.
fn with_forms<R>(
    s: &mut App,
    key: &DraftKey,
    read: impl FnOnce(&DraftForms<'_>) -> R,
) -> Option<R> {
    let settings = Shown::quiet(&mut s.data.settings);
    let fresh = !settings.drafts.contains_key(key);
    let result = settings.draft_forms(key).map(|forms| read(&forms));
    // Reading the rules begins an empty draft where there was none.
    if fresh {
        settings.drafts.remove(key);
    }
    result
}

/// The values the person gave the map's columns, by column pointer, or
/// None while a value typed isn't one its column takes. Every other column
/// takes its declared start.
fn chosen(columns: &[Column]) -> Option<Vec<(String, Value)>> {
    let mut chosen = Vec::new();
    for column in columns.iter().filter(|column| column.available) {
        match &column.given {
            values::Given::Start => {}
            values::Given::Value(value) => chosen.push((column.path.clone(), value.clone())),
            values::Given::Invalid => return None,
        }
    }
    Some(chosen)
}

/// Whether the model `value` can go in now, with the values `chosen`:
/// None while a value typed isn't one its column takes.
fn allows(
    forms: &DraftForms<'_>,
    opener: &Opener,
    value: &str,
    chosen: Option<&[(String, Value)]>,
) -> bool {
    if forms
        .model_restriction(opener.model_target(), value)
        .is_some()
    {
        return false;
    }
    if opener.target != Target::Keys {
        return true;
    }
    chosen.is_some_and(|chosen| forms.model_add_writes(&opener.path, value, chosen).is_ok())
}

/// For scenes: opens a choice on the map at `path` in the first window,
/// with `query` typed in its search.
pub(super) fn scene_picker(s: &mut App, key: DraftKey, path: &str, query: &str) {
    scene_open(s, &key, path, Target::Keys, query);
}

/// For scenes: opens a choice for `target` at `path` in the first window,
/// with `query` typed in its search.
pub(super) fn scene_open(s: &mut App, key: &DraftKey, path: &str, target: Target, query: &str) {
    let window = s.windows.first_id();
    let Some(pane) = settings_pane(s, window) else {
        return;
    };
    let opener = Opener::new(s, key, (path, path), target, None);
    if start(s, window, pane, opener) {
        if let Some(opened) = opened_mut(s, window) {
            opened.edit = TextEdit::new(query);
        }
        find(s, window, query);
    }
}

/// For a sample scene, which reads nothing: gives the first window's
/// choice Routing's answers for both runners, in the order the runners
/// are asked, then picks `pick` when the list offers it.
pub(super) fn scene_answers(
    s: &mut App,
    answers: [alfonso_core::panes::settings::models::Settled; 2],
    pick: Option<(&str, &str)>,
) {
    let window = s.windows.first_id();
    let Some(attempt) = own(s, window).map(|opened| opened.choice.attempt()) else {
        return;
    };
    let runners = alfonso_core::panes::settings::models::RUNNERS;
    for (runner, settled) in runners.into_iter().zip(answers) {
        change(s, window, |opened| {
            opened.choice.take(attempt, runner, settled)
        });
    }
    derive(s, window);
    if let Some((provider, model)) = pick {
        update(s, window, |choice, _| choice.pick(provider, model));
    }
}

pub(super) fn scene_task(
    s: &mut App,
    list: alfonso_core::wire::ladder_choices::Choices,
    pick: (&str, &str),
) {
    let window = s.windows.first_id();
    change(s, window, |opened| {
        opened.choice.take_task(opened.choice.attempt(), Some(list))
    });
    derive(s, window);
    update(s, window, |choice, _| choice.pick(pick.0, pick.1));
}

/// For a sample scene, which presses nothing: turns the first window's
/// pay-per-token switch to `paid` and shows only `provider`'s models, or
/// every provider's, then picks `pick` when the list in sight offers it,
/// as the person's presses would.
pub(super) fn scene_filters(
    s: &mut App,
    paid: bool,
    provider: Option<&str>,
    pick: Option<(&str, &str)>,
) {
    let window = s.windows.first_id();
    update(s, window, |choice, _| {
        let turned = choice.show_paid(paid);
        let shown = choice.show_provider(provider);
        turned || shown
    });
    if let Some((provider, model)) = pick {
        update(s, window, |choice, _| choice.pick(provider, model));
    }
}

/// For a sample scene: puts the model picked on the sheet for its new
/// entry, as Continue does.
pub(super) fn scene_continue(s: &mut App) {
    let window = s.windows.first_id();
    if let Some((opener, chosen)) = chosen_entry(s, window) {
        to_sheet(s, window, &opener, chosen);
    }
}

/// For a sample scene: gives the column at `column` of the first window's
/// choice the value `value`, as its control would, a number field showing
/// it as typed.
pub(super) fn scene_value(s: &mut App, column: &str, value: Value) {
    let window = s.windows.first_id();
    values::scene_give(s, window, column, value);
}

fn open(s: &mut App, tx: &mut Tx, pane: u64, opener: Opener) {
    let window = s.windows.id_of(tx.window_key());
    let round = Driver::level_review(&s.data).round(&opener.key);
    if !opener.drawn.holds(&s.data.settings, round) {
        return;
    }
    if start(s, window, pane, opener) {
        crate::ui::focus_when_shown(tx, crate::dialog::model::SEARCH);
        tx.instant();
    }
}

/// Opens a choice over `window`, in place of any dialog it had: a new
/// attempt at listing the models, nothing typed and nothing picked, and
/// each of a map's columns at its declared start. Says whether it opened;
/// a map whose values this choice can't edit opens none.
fn start(s: &mut App, window: WindowId, pane: u64, opener: Opener) -> bool {
    let Some(opened) = prepare(s, window, pane, opener) else {
        return false;
    };
    s.open_dialog(window, Dialog::SettingsModel(Box::new(opened)));
    at_first(s, window);
    true
}

/// What a choice just opened needs before it is first drawn: one whose
/// models are known already lists them at once.
fn at_first(s: &mut App, window: WindowId) {
    if own(s, window).is_some_and(|opened| opened.choice.settled()) {
        derive(s, window);
    }
    s.wake_for_poll();
}

fn prepare(s: &mut App, window: WindowId, pane: u64, opener: Opener) -> Option<Opened> {
    let kind = opener.kind(s)?;
    let page_title = page_title(s, window, &opener);
    let table = values::is_table(s, &opener.key.module_id, &opener.path);
    let read = with_forms(s, &opener.key, |forms| {
        let columns = match opener.target {
            Target::Keys => values::columns(forms, &opener.path, table, &page_title)?,
            Target::Entry | Target::Field | Target::Item(_) | Target::Append => Vec::new(),
        };
        Some((held(forms, &opener), columns))
    });
    let (held, columns) = read.flatten()?;
    let levels = opener.takes_level(s);
    let task = levels
        .then(|| kinds::task(&opener.key.module_id, &opener.path))
        .flatten();
    Some(Opened {
        pane,
        page: views(s, window).page.clone(),
        connection: Driver::connection(&s.data),
        choice: task.map_or_else(|| Choice::new(kind), Choice::for_task),
        page_title,
        columns,
        held,
        seen: Seen::default(),
        ready: false,
        edit: TextEdit::new(""),
        keyed: false,
        over_sheet: false,
        levels,
        began: None,
        unmet: Vec::new(),
        speech: None,
        catalog: Shown::version(&s.data.module_names),
        opener,
    })
}

/// Opens the choice again over the sheet that has `chosen`, for another
/// model: as it was left, with its search and its pick, while the
/// connection it listed the models over still stands, else a new one with
/// the same search. `change` is the key of the sheet's control, which has
/// the keyboard back.
pub(super) fn change_chosen(
    s: &mut App,
    tx: &mut Tx,
    (key, map): (&DraftKey, &str),
    chosen: &Chosen,
    change: String,
) {
    let window = s.windows.id_of(tx.window_key());
    let Some(pane) = settings_pane(s, window) else {
        return;
    };
    let opener = Opener::new(s, key, (map, map), Target::Entry, None);
    let Some(mut opened) = prepare(s, window, pane, opener) else {
        return;
    };
    let query = chosen.kept.choice.query();
    opened.edit = TextEdit::new(query);
    if chosen.kept.connection == opened.connection {
        opened.choice = chosen.kept.choice.clone();
    } else {
        opened.choice.find(query);
    }
    opened.over_sheet = true;
    opened.began = opened.choice.picked_value();
    s.cover_with_reader(
        window,
        Dialog::SettingsModel(Box::new(opened)),
        Some(change),
    );
    at_first(s, window);
    crate::ui::focus_when_shown(tx, crate::dialog::model::SEARCH);
    tx.instant();
}

/// The title of the page the choice opens from, as the page's heading
/// gives it: a setting's own page by the setting's title, a module's page
/// by the module's.
fn page_title(s: &App, window: WindowId, opener: &Opener) -> String {
    let module = &opener.key.module_id;
    if let Page::Values(_, page) = &views(s, window).page
        && let Some(Ok(schema)) = s.data.settings.schemas.get(module)
        && let Some(field) = editing::known_field(schema, page)
    {
        return super::routing::page_title(s, module, page, field);
    }
    let state = &s.data.settings;
    alfonso_core::panes::settings::module_row(state, module).map_or_else(
        || s.data.module_names.name(module).to_owned(),
        |row| alfonso_core::panes::settings::module_title(row, &s.data.module_names),
    )
}

/// Closes window `window`'s choice, if it has one, without changing the
/// draft.
pub(super) fn close(s: &mut App, window: WindowId) {
    if own(s, window).is_some() {
        s.close_dialog_that(window, is_choice);
        s.wake_for_poll();
    }
}

/// Keeps every window's choice in step, from the poll: each takes
/// Routing's answers for its own attempt and drops any other; one whose
/// window no longer shows what it was opened on closes; the setting's
/// rules are applied to the models again whenever the settings, the drafts
/// or the reviews changed, and a change to what the choice acts on closes
/// it.
pub(super) fn settle(s: &mut App) {
    let answers = Driver::take_model_answers(&mut s.data);
    for window in s.windows.ids() {
        settle_window(s, window, &answers);
    }
}

fn settle_window(s: &mut App, window: WindowId, answers: &[ModelAnswer]) {
    let Some(opened) = own(s, window) else {
        return;
    };
    if !bound(s, window, opened) {
        close(s, window);
        return;
    }
    let attempt = opened.choice.attempt();
    let arrived: Vec<&ModelAnswer> = answers
        .iter()
        .filter(|answer| answer.attempt == attempt)
        .collect();
    if !arrived.is_empty() {
        let names = Shown::peek(&s.data.model_names);
        change_in(s.windows.get_mut(window), |opened| {
            let mut taken = false;
            for answer in arrived {
                taken |= match &answer.list {
                    ModelList::Runner(runner, list) => {
                        opened.choice.take(answer.attempt, runner, list.clone())
                    }
                    ModelList::Task(list) => opened.choice.take_task(answer.attempt, list.clone()),
                    ModelList::Speech(list) => {
                        opened.speech.clone_from(list);
                        true
                    }
                };
            }
            if taken {
                opened.choice.refilter(names);
            }
            taken
        });
    }
    let Some(opened) = own(s, window) else {
        return;
    };
    let seen = Seen::of(s);
    if seen.settings != opened.seen.settings
        || seen.reads != opened.seen.reads
        || opened.choice.needs_rules()
    {
        derive(s, window);
    } else if seen.names != opened.seen.names {
        let names = Shown::peek(&s.data.model_names);
        change_in(s.windows.get_mut(window), |opened| {
            opened.seen = seen;
            opened.choice.refilter(names)
        });
    }
}

/// Applies the setting's rules to every model offered, as the level holds
/// the setting now, and works out again whether the pick can go in. Closes
/// the choice when what it acts on changed.
fn derive(s: &mut App, window: WindowId) {
    let Some(opened) = own(s, window) else {
        return;
    };
    let opener = opened.opener.clone();
    let offered = opened.choice.values();
    let unmet = match opened.choice.kind() {
        Kind::Closed(_) => fields::unmet_values(s, &opener.key, &opener.anchor),
        Kind::Any | Kind::Of(_) | Kind::Id => Vec::new(),
    };
    let was = opened.held.clone();
    let seen = Seen::of(s);
    let derived = with_forms(s, &opener.key, |forms| {
        let target = opener.model_target();
        let rules: Vec<Option<Restriction>> = offered
            .iter()
            .map(|value| {
                let lacks = unmet.iter().any(|(at, _)| at == value);
                forms
                    .model_restriction(target, value)
                    .or(lacks.then_some(Restriction::Unmet))
            })
            .collect();
        (held(forms, &opener), rules)
    });
    let Some((_, rules)) = derived.filter(|(held, _)| *held == was) else {
        close(s, window);
        return;
    };
    let names = Shown::peek(&s.data.model_names);
    change_in(s.windows.get_mut(window), |opened| {
        opened.seen = seen;
        let mut changed = opened.unmet != unmet;
        opened.unmet = unmet;
        changed |= opened.choice.apply_rules(rules);
        changed |= opened.choice.refilter(names);
        changed
    });
    refresh_ready(s, window);
}

/// Works out again whether the pick can go in, after it, the values or
/// the rules changed.
fn refresh_ready(s: &mut App, window: WindowId) {
    let Some(opened) = own(s, window) else {
        return;
    };
    let opener = opened.opener.clone();
    let chosen = chosen(&opened.columns);
    let ready = match opened.choice.picked_value() {
        Some(value) => with_forms(s, &opener.key, |forms| {
            allows(forms, &opener, &value, chosen.as_deref())
        })
        .unwrap_or(false),
        None => false,
    };
    change(s, window, |opened| {
        let changed = opened.ready != ready;
        opened.ready = ready;
        changed
    });
}

/// Changes window `window`'s choice through `change`, which says whether
/// anything changed, then works out again whether the pick can go in.
fn update(s: &mut App, window: WindowId, change: impl FnOnce(&mut Choice, &Names) -> bool) -> bool {
    let names = Shown::peek(&s.data.model_names);
    let changed = change_in(s.windows.get_mut(window), |opened| {
        let changed = change(&mut opened.choice, names);
        if changed {
            opened.keyed = false;
        }
        changed
    });
    if changed {
        refresh_ready(s, window);
    }
    changed
}

fn find(s: &mut App, window: WindowId, query: &str) -> bool {
    update(s, window, |choice, _| choice.find(query))
}

/// Starts listing the models again, once the attempt shown has settled:
/// what it listed and the pick go.
fn try_again(s: &mut App, tx: &mut Tx, window: WindowId) {
    if s.windows.id_of(tx.window_key()) != window
        || !own(s, window).is_some_and(|opened| !opened.choice.waiting())
    {
        return;
    }
    update(s, window, |choice, _| {
        choice.try_again();
        true
    });
    s.wake_for_poll();
}

/// Puts the model picked in the draft: a press of the button, with the
/// count of the choice it showed, or Return in the search, which acts on
/// the choice as it stands. Only a model the current attempt offers, in
/// sight, that the setting takes with every value valid, goes in, checked
/// again as it goes in; then the choice closes and the keyboard goes to the
/// new row or back to the control.
fn confirm(s: &mut App, tx: &mut Tx, window: WindowId, shown: Option<u64>) {
    if s.windows.id_of(tx.window_key()) != window {
        return;
    }
    let Some(opened) = own(s, window) else {
        return;
    };
    if !bound(s, window, opened)
        || shown.is_some_and(|generation| generation != opened.choice.generation())
        || !opened.ready
    {
        return;
    }
    if opened.opener.target == Target::Entry {
        if let Some((opener, chosen)) = chosen_entry(s, window)
            && to_sheet(s, window, &opener, chosen)
        {
            tx.instant();
        }
        return;
    }
    let Some(value) = opened.choice.picked_value() else {
        return;
    };
    let Some(chosen) = chosen(&opened.columns) else {
        return;
    };
    let (pane, opener) = (opened.pane, opened.opener.clone());
    let pick = |forms: &mut DraftForms<'_>, target| forms.pick_value(target, &value) == Ok(true);
    let landed = act(s, window, &opener.drawn, |forms| match opener.target {
        Target::Keys => forms
            .add_model_key(&opener.path, &value, &chosen)
            .ok()
            .and_then(|written| written.into_iter().next()),
        // Its sheet's own Add writes it.
        Target::Entry => None,
        Target::Field => {
            pick(forms, ValueTarget::Field(&opener.path)).then(|| opener.anchor.clone())
        }
        Target::Item(at) => {
            pick(forms, ValueTarget::Item(&opener.path, at)).then(|| opener.anchor.clone())
        }
        Target::Append => {
            pick(forms, ValueTarget::Append(&opener.path)).then(|| opener.anchor.clone())
        }
    })
    .flatten();
    if let Some(reveal) = landed {
        s.close_dialog(window);
        s.wake_for_poll();
        // The new row of a map is brought into view in the page's list
        // and takes the keyboard; a setting or a list's control takes it
        // back.
        if opener.target == Target::Keys {
            tx.scroll_into_view_in(super::scroll(pane, "page"), fields::row_key(pane, &reveal));
        }
        crate::ui::focus_when_shown(tx, fields::control_key(pane, &reveal));
        tx.instant();
    }
}

/// The model picked in window `window`'s choice for a new entry of a map,
/// with what the entry's sheet needs to go back to the choice.
fn chosen_entry(s: &App, window: WindowId) -> Option<(Opener, Chosen)> {
    let opened = own(s, window)?;
    let at = opened.choice.picked_at()?;
    let (_, name) = opened.choice.label(at)?;
    let chosen = Chosen {
        key: opened.choice.picked_value()?,
        name: name.to_owned(),
        kept: Kept {
            choice: opened.choice.clone(),
            connection: opened.connection,
        },
    };
    Some((opened.opener.clone(), chosen))
}

/// Continue: the model chosen becomes the key on the sheet for a new entry,
/// which opens in the choice's place, or is the one the choice stands over.
/// Nothing is written. Says whether the sheet took it.
fn to_sheet(s: &mut App, window: WindowId, opener: &Opener, chosen: Chosen) -> bool {
    if own(s, window).is_some_and(|opened| opened.over_sheet) {
        s.close_dialog(window);
        return sheet::choose(s, window, chosen);
    }
    sheet::take_over(
        s,
        window,
        &opener.path,
        Place::Map(&opener.path),
        Some(chosen),
    )
}

/// The dialog's way out to typing: a map's key or a list's new id on the
/// sheet with a text field, any other setting in its own text box on the
/// page. The choice goes, and nothing is written.
fn type_instead(s: &mut App, tx: &mut Tx, window: WindowId) {
    if s.windows.id_of(tx.window_key()) != window {
        return;
    }
    let Some(opened) = own(s, window).filter(|opened| bound(s, window, opened)) else {
        return;
    };
    let (pane, opener, over_sheet) = (opened.pane, opened.opener.clone(), opened.over_sheet);
    let place = match opener.target {
        Target::Keys | Target::Entry => Place::Map(&opener.path),
        Target::Append => Place::List(&opener.path),
        Target::Field | Target::Item(_) => {
            s.close_dialog(window);
            let typed = (opener.key.clone(), opener.anchor.clone());
            views_mut(s, window).typed_model = Some(typed);
            crate::ui::focus_when_shown(tx, fields::control_key(pane, &opener.anchor));
            tx.instant();
            return;
        }
    };
    if over_sheet {
        s.close_dialog(window);
        sheet::type_name(s, window, tx);
    } else {
        sheet::take_over(s, window, &opener.path, place, None);
    }
    s.wake_for_poll();
    tx.instant();
}

/// The button on a map's page that opens the choice to add a model.
pub(super) fn add(s: &App, key: &DraftKey, pane: u64, anchor: &str, target: Target) -> El {
    button(
        s,
        pane,
        Opener::new(s, key, (anchor, anchor), target, None),
        words::ADD_A_MODEL,
        |_, _, _| false,
    )
}

/// The control of a setting that holds a model, which says `label` and
/// opens the choice.
pub(super) fn control(
    s: &App,
    key: &DraftKey,
    pane: u64,
    path: &str,
    (value, label): (Option<&Value>, &str),
    list: Option<(&str, usize, usize, bool)>,
    other: impl Fn(&mut App, &KeyEvent, &mut Tx) -> bool + 'static,
) -> El {
    let (parent, target) = list.map_or((path, Target::Field), |(path, index, _, _)| {
        (path, Target::Item(index))
    });
    let item = list.map(|_| value.cloned());
    button(
        s,
        pane,
        Opener::new(s, key, (path, parent), target, item),
        label,
        other,
    )
}

fn button(
    s: &App,
    pane: u64,
    opener: Opener,
    label: &str,
    other: impl Fn(&mut App, &KeyEvent, &mut Tx) -> bool + 'static,
) -> El {
    // The button that adds a model leads with a plus, as every Add does.
    let face = if label == words::ADD_A_MODEL {
        fields::add_action(label, &s.palette)
    } else {
        fields::action(label, &s.palette)
    };
    fields::activate_with(
        face,
        fields::control_key(pane, &opener.anchor),
        move |s, tx| open(s, tx, pane, opener.clone()),
        other,
    )
}

/// The attempt belongs to one opening, so a late reply cannot supply the
/// next opening's status or authorize a different action.
pub(super) fn waiting(s: &App, window: WindowId) -> Option<(u64, ModelSource)> {
    let opened = own(s, window)?;
    if !bound(s, window, opened) {
        return None;
    }
    let source = if opened.choice.waiting() {
        opened
            .choice
            .consumer()
            .map_or(ModelSource::Runners, |task| {
                ModelSource::Task(task.to_owned())
            })
    } else if (
        opened.opener.key.module_id.as_str(),
        opened.opener.path.as_str(),
    ) == kinds::SPEECH_MODEL
        && opened.speech.is_none()
        && opened.catalog == Shown::version(&s.data.module_names)
        && s.data.module_names.reads_engines()
    {
        ModelSource::Speech
    } else {
        return None;
    };
    Some((opened.choice.attempt(), source))
}

/// The catalog ids of the models window `window`'s choice offers, whose
/// names it shows and searches, while the window shows what the choice was
/// opened on, then those of the models a map keyed by models holds on the
/// page the window shows, whose names its rows show, and those its open
/// review names. A choice that closed or started again asks for none.
pub(super) fn named_ids(s: &App, window: WindowId) -> Vec<String> {
    let mut ids = own(s, window)
        .filter(|opened| bound(s, window, opened))
        .map_or_else(Vec::new, |opened| {
            opened
                .choice
                .offers()
                .iter()
                .filter(|offer| offer.title.is_none())
                .map(Offer::name_id)
                .collect()
        });
    ids.extend(page::named_ids(s, window));
    if let Some(key) = key_for(s, window)
        && crate::dialog::settings_review::held(s, window, &key)
    {
        ids.extend(review::models::draft_name_ids(&s.data.settings, &key));
    }
    ids
}

#[cfg(test)]
pub(super) use dialog::{CANCEL, PARTIAL, RETRY, SUBMIT, TYPE};
#[cfg(test)]
pub(super) use probes::{
    choose_value, confirm_as_drawn, generation, names_shown, offered, open_in, picked,
};
#[cfg(test)]
pub(super) use values::{ROW, control_key as value_key};

#[cfg(test)]
mod probes {
    use super::*;

    /// Opens a choice on the map, setting or list at `anchor` in the window
    /// of `tx`, as a press of its control there does.
    pub(in crate::panes::settings) fn open_in(
        s: &mut App,
        tx: &mut Tx,
        key: &DraftKey,
        anchor: &str,
        target: Target,
    ) {
        let window = s.windows.id_of(tx.window_key());
        let pane = settings_pane(s, window).expect("the window shows Settings");
        let opener = Opener::new(s, key, (anchor, anchor), target, None);
        open(s, tx, pane, opener);
    }

    /// The exact ids of the models window `window`'s choice offers now.
    pub(in crate::panes::settings) fn offered(s: &App, window: WindowId) -> Option<Vec<String>> {
        own(s, window).map(|opened| opened.choice.values())
    }

    /// How window `window`'s choice names each model it offers, in order.
    pub(in crate::panes::settings) fn names_shown(s: &App, window: WindowId) -> Vec<String> {
        own(s, window).map_or_else(Vec::new, |opened| {
            (0..opened.choice.offers().len())
                .filter_map(|at| opened.choice.label(at).map(|(_, model)| model.to_owned()))
                .collect()
        })
    }

    /// The exact id of the model window `window`'s choice has picked.
    pub(in crate::panes::settings) fn picked(s: &App, window: WindowId) -> Option<String> {
        own(s, window).and_then(|opened| opened.choice.picked_value())
    }

    /// The count of window `window`'s choice, which a press of its
    /// confirming button carries from the draw it was made on.
    pub(in crate::panes::settings) fn generation(s: &App, window: WindowId) -> Option<u64> {
        own(s, window).map(|opened| opened.choice.generation())
    }

    /// A press of the confirming button in the window of `tx`, made on a
    /// draw of the choice whose count was `shown`.
    pub(in crate::panes::settings) fn confirm_as_drawn(s: &mut App, tx: &mut Tx, shown: u64) {
        let window = s.windows.id_of(tx.window_key());
        confirm(s, tx, window, Some(shown));
    }

    /// Gives the map's column at `column` the value `value` in window
    /// `window`'s choice, as a value control does.
    pub(in crate::panes::settings) fn choose_value(
        s: &mut App,
        window: WindowId,
        column: &str,
        value: Value,
    ) {
        values::give(s, window, column, values::Given::Value(value));
    }
}
