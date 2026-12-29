//! Adding a sign-in or a key, in the standard dialog over Sign-ins & keys:
//! a list of the vault's catalog to search and pick from, the two forms for
//! a key the catalog doesn't sign in for, and the step each continues to,
//! all in the same frame. The flow's state is the place's own (the list's
//! [`Picker`], the open form and the vault's sign-in), shared by every
//! window, and one window at most shows it ([`Held::AddSignIn`]).
//!
//! Nothing is picked until the person picks it: typing picks the first
//! provider the search finds, the arrows and a press pick a row, and the two
//! forms are picked only by the arrows or a press. Continue acts on the row
//! picked, never on whatever a refreshed list puts first.

mod picker;
pub(super) mod setup;
pub(super) mod step;
pub(super) mod warning;

use std::borrow::Cow;

use alfonso_core::sign_ins::state::{Close, Panel, State as Vault};
use alfonso_core::sign_ins::{gateway, key_fields, key_name, words};
use alfonso_core::wire::connect::Client;
use alfonso_core::wire::login::{AccountId, Provider, ProviderMode};
use rune::{Cursor, El, KeyEvent, Mods, TextEdit, Tx, col, row, text};

use super::{State, actions, away, create, note, personal, session};
use crate::dialog::one_holder::Held;
use crate::dialog::{Dialog, Foot, FootAction, Frame, Ground, Head, Weight, foot_action};
use crate::icons::CHEVRON_LEFT;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{BODY, LABEL, S2, S6, S8, S16, TEXT};
use crate::ui::{MEDIUM, icon};

#[cfg(test)]
pub(super) use picker::MEDIA;
#[cfg(test)]
pub(super) use picker::NAME_FIELD;
pub(super) use picker::SEARCH;
pub(super) use step::takes_key;

/// Continue, the list's primary button.
pub(super) const CONTINUE: &str = "sign-ins-start-add";
/// Cancel, which ends the whole flow from any step.
pub(super) const CANCEL: &str = "sign-ins-add-cancel";
/// Back, which leaves a step for the list.
pub(super) const BACK: &str = "sign-ins-add-back";

/// How wide the dialog stands, in points.
pub(super) const WIDTH: f32 = 560.;

/// What the window's dialog keeps of the flow: the page it opened over,
/// which it closes with when the window shows another.
pub struct Opened {
    view: String,
}

/// A row of the list: one of the catalog's entries, or one of the two
/// forms for a key the catalog doesn't sign in for, which stand apart under
/// the entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    Gateway,
    Plain,
    Provider(String),
}

/// The list, as the person left it: what they searched for, the row they
/// picked and the picked entry's options. It stays while a step is shown,
/// so Back finds it again.
#[derive(Default)]
pub(super) struct Picker {
    pub(super) query: TextEdit,
    /// The row picked, by typing, the arrows or a press. None until the
    /// person picks one; a row a later search or read no longer offers is
    /// picked no more.
    pub(super) entry: Option<Pick>,
    pub(super) account: TextEdit,
    /// The name a key entry's key, or a sign-in's second account, is kept
    /// under, beside one the vault already has for the entry. Empty means
    /// the entry's own id.
    pub(super) name: TextEdit,
    /// The name the app put into the Name field, while the person hasn't
    /// changed it: a later read of the vault's list may then put a newer
    /// free name in its place. None once the field is the person's.
    pub(super) suggested: Option<String>,
    /// The vault refused the name the field held when Continue was pressed:
    /// that name, and the line saying why, shown while the field still holds
    /// it. Continue stays off until the name changes, since the same name
    /// would be refused again.
    pub(super) refused: Option<(String, Cow<'static, str>)>,
    pub(super) device: bool,
    /// The voice-and-media switch, for a picked entry the vault asks it
    /// for. Off until the person turns it on, and off again when another
    /// entry is picked.
    pub(super) media: bool,
    /// Why the list opened by itself, as when the vault said it knows the
    /// service a plain key was for.
    pub(super) note: Option<&'static str>,
    /// Whether Continue moved on from the list to a step. A step that ends
    /// with nothing left to show (the key saved, the sign-in done) ends the
    /// flow, and the dialog closes.
    pub(super) continued: bool,
    /// Whether Continue led to the picked entry's warning, which stands in
    /// the list's place until the person answers it.
    pub(super) warned: bool,
}

/// Whether Add holds something the person typed that no key or sign-in was
/// made of. A row picked in its list only leads on, and a sign-in that is in
/// the browser goes on without the dialog.
pub(crate) fn holds_changes(s: &App) -> bool {
    let state = &s.panes.sign_ins;
    let panel = add_panel(&state.vault);
    if panel.is_some_and(Panel::in_browser) {
        return false;
    }
    let typed = |edit: &TextEdit| !edit.text.trim().is_empty();
    let named = |picker: &Picker| {
        typed(&picker.account)
            || typed(&picker.name) && picker.suggested.as_deref() != Some(&*picker.name.text)
    };
    typed(&state.secret.text)
        // A sign-in that has started took the account and the name along.
        || (panel.is_none() && state.add.as_ref().is_some_and(named))
        || create::holds_changes(s)
        || (state.setup.as_ref()).is_some_and(|setup| setup.form.holds_changes())
}

impl Picker {
    /// The list opened on one catalog entry, searched for by `query` so the
    /// entry is in sight, with the reason above it.
    pub(super) fn on_entry(id: Option<String>, query: &str, note: &'static str) -> Self {
        Self {
            query: TextEdit::new(query),
            entry: id.map(Pick::Provider),
            note: Some(note),
            ..Self::default()
        }
    }

    /// The list as a sample scene shows it: a search typed, and a row
    /// picked, with the voice-and-media switch at `media`.
    pub(super) fn scene(query: &str, entry: Option<Pick>, media: bool) -> Self {
        Self {
            query: TextEdit::new(query),
            entry,
            media,
            ..Self::default()
        }
    }

    /// The row picked, while the list `picks` still offers it. Nothing
    /// stands in for a row the list no longer offers.
    fn picked<'a>(&'a self, picks: &[Pick]) -> Option<&'a Pick> {
        self.entry.as_ref().filter(|entry| picks.contains(entry))
    }

    fn is(&self, id: &str) -> bool {
        matches!(&self.entry, Some(Pick::Provider(entry)) if entry == id)
    }

    /// Forgets the picked entry's options, for another entry or a new
    /// search.
    fn reset_options(&mut self) {
        self.device = false;
        self.account = TextEdit::default();
        self.name = TextEdit::default();
        self.suggested = None;
        self.refused = None;
        self.media = false;
    }

    /// The vault's refusal of the name the Name field holds now, if it
    /// refused this very name.
    fn refused_now(&self) -> Option<&str> {
        self.refused
            .as_ref()
            .filter(|(name, _)| name == self.name.text.trim())
            .map(|(_, words)| words.as_ref())
    }
}

/// Whether the list's Name field shows for `entry`: a single key, added by
/// the vault's own key step, or a browser or code sign-in once the vault
/// holds an account for it. A key of several values has its own form with
/// its own name, and a first account needs no name.
fn takes_name(s: &App, entry: &Provider) -> bool {
    // Slack starts in Catalog. Don't ask for a name on a row that
    // only explains where to go.
    (!own_client(entry) || personal::Setup::of(entry) == Some(personal::Setup::Google))
        && s.panes.sign_ins.vault.takes_name(entry)
}

/// Starts the picked entry's Name field with the first free name once the
/// vault holds a key or an account for the entry, while the field holds
/// what the app put there: a name the person typed, or one the vault
/// refused, stays.
pub(super) fn fill_name(s: &mut App) {
    let state = &s.panes.sign_ins;
    let Some(picker) = state.add.as_ref() else {
        return;
    };
    let Some(entry) = selected(s, picker).filter(|entry| takes_name(s, entry)) else {
        return;
    };
    if picker.refused.is_some() || picker.name.text != picker.suggested.as_deref().unwrap_or("") {
        return;
    }
    let free = state.vault.free_name(&entry.id);
    if free == picker.suggested {
        return;
    }
    if let Some(picker) = s.panes.sign_ins.add.as_mut() {
        picker.name = TextEdit::new(free.as_deref().unwrap_or_default());
        picker.suggested = free;
    }
}

/// The vault refused the name the list sent for a key or an account: the
/// list comes back in the sign-in's place, with the line saying why under
/// the Name field and the keyboard in it. Nothing is sent again; a press
/// after the name changed sends the new one.
pub(super) fn name_refused(s: &mut App, tx: &mut Tx) {
    let Some(refused) = s.panes.sign_ins.vault.take_name_refused() else {
        return;
    };
    let Some(picker) = s
        .panes
        .sign_ins
        .add
        .as_mut()
        .filter(|picker| picker.is(&refused.entry))
    else {
        return;
    };
    picker.continued = false;
    picker.suggested = None;
    picker.refused = Some((refused.name.unwrap_or_default(), refused.words));
    crate::ui::focus_when_shown(tx, picker::NAME_FIELD);
}

/// What the list showed when its Continue was drawn: a press on that
/// Continue acts only while the list still shows the same, so a press
/// drawn for an earlier pick or name sends nothing.
#[derive(Clone, PartialEq, Eq)]
struct Drawn {
    entry: Option<Pick>,
    name: String,
    account: String,
    device: bool,
    media: bool,
}

impl Drawn {
    fn of(picker: &Picker) -> Self {
        Self {
            entry: picker.entry.clone(),
            name: picker.name.text.clone(),
            account: picker.account.text.clone(),
            device: picker.device,
            media: picker.media,
        }
    }
}

/// A press on a control, kept to run later.
type Press = Box<dyn Fn(&mut App, &mut Tx)>;

/// Continue's press for the list as `picker` is drawn now.
fn continue_press(picker: &Picker) -> Press {
    let drawn = Drawn::of(picker);
    Box::new(move |s: &mut App, tx: &mut Tx| {
        if s.panes.sign_ins.add.as_ref().map(Drawn::of).as_ref() == Some(&drawn) {
            start(s, tx);
        }
    })
}

/// Continue's press exactly as the list would draw it now, for a test to
/// press later, after the list changed under it.
#[cfg(test)]
pub(super) fn continue_as_drawn(s: &App) -> Option<Press> {
    s.panes.sign_ins.add.as_ref().map(continue_press)
}

/// Whether `panel` is the sign-in this flow started, rather than a row's
/// Sign in again or an install card's.
pub(super) fn is_add(panel: &Panel) -> bool {
    panel.row_id().is_none() && panel.connect().is_none() && !panel.restores_lost_login()
}

/// Only offer a shortcut to Add if its exact entry can take a second name.
pub(super) fn named_account<'a>(
    s: &'a App,
    row: &alfonso_core::wire::connectors::Connector,
) -> Option<&'a Provider> {
    let vault = &s.panes.sign_ins.vault;
    let entry =
        alfonso_core::sign_ins::other_computers::account_entry(&row.id, vault.providers()?)?;
    (row.kind == alfonso_core::wire::connectors::Kind::Account
        && matches!(entry.mode, ProviderMode::Browser | ProviderMode::Device)
        && entry.account_id != AccountId::Unknown
        && takes_name(s, entry)
        && vault.add_entries("").any(|offered| offered.id == entry.id))
    .then_some(entry)
}

fn add_panel(vault: &Vault) -> Option<&Panel> {
    vault.panel().filter(|panel| is_add(panel))
}

/// Whether the flow has anything to show: its list, a form, the setup for
/// the person's own app, or its sign-in.
fn in_flow(state: &State) -> bool {
    state.add.is_some()
        || state.create.is_some()
        || state.setup.is_some()
        || state.program.is_some()
        || add_panel(&state.vault).is_some()
}

/// The two forms are offered only by a vault that gives the gateway form's
/// choices: a vault without them is older than both of the forms'
/// operations.
fn offers_forms(s: &App) -> bool {
    s.panes.sign_ins.vault.gateway_choices().is_some()
}

/// The list's rows for `query`, in their order: the catalog's entries the
/// search finds, then the two forms.
fn picks(s: &App, query: &str) -> Vec<Pick> {
    let mut picks: Vec<Pick> = s
        .panes
        .sign_ins
        .vault
        .add_entries(query)
        .map(|entry| Pick::Provider(entry.id.clone()))
        .collect();
    if offers_forms(s) {
        picks.extend([Pick::Gateway, Pick::Plain]);
    }
    picks
}

fn entry<'a>(s: &'a App, id: &str) -> Option<&'a Provider> {
    s.panes
        .sign_ins
        .vault
        .providers()?
        .iter()
        .find(|entry| entry.id == id)
}

/// The picked catalog entry, while the list offers it.
fn selected<'a>(s: &'a App, picker: &Picker) -> Option<&'a Provider> {
    match picker.picked(&picks(s, &picker.query.text))? {
        Pick::Provider(id) => entry(s, id),
        Pick::Gateway | Pick::Plain => None,
    }
}

/// Whether Continue would act: a form, or an entry whose options are
/// filled in while no sign-in is open. A key the vault keeps as several
/// values opens its form, so it needs only fields this app can fill in. An
/// entry that signs in with the person's own app opens its setup, which
/// Add makes only for Google Workspace.
fn may_continue(s: &App, picker: &Picker) -> bool {
    match picker.picked(&picks(s, &picker.query.text)) {
        Some(Pick::Gateway | Pick::Plain) => create::may_open(s),
        Some(Pick::Provider(_)) if selected(s, picker).is_some_and(own_client) => {
            selected(s, picker).is_some_and(|entry| {
                setup::may_open(&s.panes.sign_ins.vault, entry)
                    && (!takes_name(s, entry) || key_name::name(&picker.name.text).is_ok())
            })
        }
        Some(Pick::Provider(_)) if selected(s, picker).is_some_and(key_fields::several_values) => {
            !s.panes.sign_ins.vault.sign_in_open()
                && selected(s, picker).is_some_and(key_fields::fillable)
        }
        Some(Pick::Provider(_)) => {
            !s.panes.sign_ins.vault.sign_in_open()
                && selected(s, picker).is_some_and(|entry| {
                    let account = match entry.account_id {
                        AccountId::None => true,
                        AccountId::Required => !picker.account.text.trim().is_empty(),
                        AccountId::Unknown => false,
                    };
                    // A name the vault won't keep a key or an account
                    // under, or the very name it just refused, would only
                    // be refused again.
                    let name = !takes_name(s, entry)
                        || (key_name::name(&picker.name.text).is_ok()
                            && picker.refused_now().is_none());
                    account && name
                })
        }
        None => false,
    }
}

/// A press on Add: opens the dialog over the window `tx` runs in, on the
/// flow as it stands, or on a fresh list. When another window shows the
/// dialog, that window is brought forward instead, and nothing opens here.
pub(super) fn open(s: &mut App, tx: &mut Tx) {
    open_with(s, tx, |_| Picker::default());
}

/// A separate way to reach the same dialog, with GitHub in sight and picked.
pub(super) fn open_github(s: &mut App, tx: &mut Tx) {
    use alfonso_core::sign_ins::connect_github::{KEY, NAME};
    open_with(s, tx, |_| Picker {
        query: TextEdit::new(NAME),
        entry: Some(Pick::Provider(KEY.into())),
        ..Picker::default()
    });
}

/// Opens the dialog as Add does, over any page, with the catalog's entry
/// `id` picked and in sight; with none, on the whole list.
///
/// A sign-in that failed gives way to the new one: it is the page's own Add
/// that shows it again.
pub(crate) fn at(s: &mut App, id: Option<&str>, tx: &mut Tx) {
    let open = s.window_holds(&Held::AddSignIn, s.windows.id_of(tx.window_key()))
        || s.holder_of(&Held::AddSignIn, s.windows.id_of(tx.window_key()))
            .is_some();
    if !open
        && !tx.key_repeat()
        && !s.windows.get(tx.window_key()).gate.looks_only()
        && add_panel(&s.panes.sign_ins.vault).is_some_and(Panel::ended)
    {
        s.panes.sign_ins.vault.let_go_of_failure();
        s.panes.sign_ins.add = None;
    }
    open_with(s, tx, |s| {
        id.and_then(|id| entry(s, id))
            .map(|entry| Picker {
                query: TextEdit::new(entry.display_name.as_str()),
                entry: Some(Pick::Provider(entry.id.clone())),
                ..Picker::default()
            })
            .unwrap_or_default()
    });
}

/// [`open`], with `fresh` as the list when no flow stands already.
fn open_with(s: &mut App, tx: &mut Tx, fresh: impl FnOnce(&App) -> Picker) {
    if tx.key_repeat() || s.panes.sign_ins.vault.unrecognised() {
        return;
    }
    if s.forward_to_holder(&Held::AddSignIn, tx) {
        return;
    }
    // A row's or an install card's sign-in holds the vault's one sign-in.
    if add_panel(&s.panes.sign_ins.vault).is_none() && away::lead(s, super::list::ADD_KEY, tx) {
        return;
    }
    if !in_flow(&s.panes.sign_ins) {
        s.panes.sign_ins.add = Some(fresh(s));
    }
    let window = s.windows.id_of(tx.window_key());
    open_on(s, window);
    crate::ui::focus_when_shown(tx, first_focus(s));
    tx.instant();
}

/// Puts the dialog over `window`, on the flow as it stands: for a press, and
/// for a scene that draws it.
pub(super) fn open_on(s: &mut App, which: impl Which) {
    let view = s.view_of(which).id.clone();
    s.open_dialog(which, Dialog::AddSignIn(Box::new(Opened { view })));
}

/// Shows the dialog in a sample scene's window, when the scene set up
/// the flow.
pub(super) fn open_in_scene(s: &mut App) {
    if in_flow(&s.panes.sign_ins) {
        open_on(s, crate::state::SCENE);
    }
}

/// The control that takes the keyboard when the dialog shows the flow as it
/// stands.
fn first_focus(s: &App) -> String {
    let state = &s.panes.sign_ins;
    if let Some(panel) = add_panel(&state.vault) {
        if takes_key(panel) {
            session::SECRET.into()
        } else {
            BACK.into()
        }
    } else if let Some(setup) = &state.setup {
        setup::first_field(setup.form.opening())
    } else if let Some(form) = &state.create {
        create::first_field(form, state.preview)
    } else if warning::shown(s).is_some() {
        BACK.into()
    } else {
        SEARCH.into()
    }
}

/// The dialog: the vault's sign-in when this flow started one, else the
/// open form, else the list. `window` is the room the window leaves it.
pub(crate) fn draw(s: &InWindow, _: &Opened, window: [f32; 2]) -> Frame {
    let state = &s.panes.sign_ins;
    if let Some(waiting) = &state.program {
        return super::needs_program::waiting_frame(s, waiting);
    }
    if let Some(face) = step::face(s) {
        return step::frame(s, face);
    }
    if let Some(setup) = &state.setup {
        return setup::frame(s, setup);
    }
    if let Some(form) = &state.create {
        return form_frame(s, form);
    }
    if let Some(frame) = warning::frame(s) {
        return frame;
    }
    picker::frame(s, state.add.as_ref(), window)
}

/// A step's frame: its title, its body, and Back, `cancel` and its own
/// action, if it has one, in the foot.
fn step_frame(
    s: &App,
    title: String,
    body: El,
    cancel: &str,
    primary: Option<FootAction>,
) -> Frame {
    frame_with(
        s,
        title,
        body,
        back_with(s, BACK, back),
        cancel_button(s, cancel),
        primary,
    )
}

/// A step's frame with the Back and Cancel its caller makes: Add's own
/// steps, or a step another dialog shows as Add shows its steps.
pub(super) fn frame_with(
    s: &App,
    title: String,
    body: El,
    back: FootAction,
    cancel: FootAction,
    primary: Option<FootAction>,
) -> Frame {
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    foot.leading = Some(back);
    foot.actions.push(cancel);
    foot.actions.extend(primary);
    Frame {
        width: WIDTH,
        label: title.clone(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    }
}

/// The frame of a step that is over, with nothing to go back to: its title,
/// its body and its one button.
pub(super) fn ended_frame(s: &App, title: String, body: El, done: FootAction) -> Frame {
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    foot.actions.push(done);
    Frame {
        width: WIDTH,
        label: title.clone(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    }
}

fn form_frame(s: &App, form: &create::Form) -> Frame {
    let title = match form {
        create::Form::Gateway(_) => gateway::TITLE.into(),
        create::Form::Plain(_) => gateway::PLAIN_TITLE.into(),
        create::Form::Fields(form) => words::add_step_title(true, &form.entry.display_name),
    };
    let (label, key, ready) = create::primary(s, form);
    let primary = primary_button(s, key, label, ready, create::press);
    step_frame(
        s,
        title,
        create::draw(s, form),
        words::CANCEL,
        Some(primary),
    )
}

/// The foot's filled button, off while `ready` is false.
pub(super) fn primary_button(
    s: &App,
    key: &'static str,
    label: &str,
    ready: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    let weight = if ready {
        Weight::Primary
    } else {
        Weight::Preparing
    };
    foot_action(s, key, label, weight).bind(move |button| {
        button
            .focusable(ready)
            .disabled(!ready)
            .cursor(crate::ui::hand_if(ready))
            .press_on_return()
            .on_press(press)
    })
}

/// Cancel, or Close after a sign-in failed, on Add's own steps and list:
/// ends the whole flow, its sign-in with it.
fn cancel_button(s: &App, label: &str) -> FootAction {
    cancel_with(s, CANCEL, label, cancel)
}

fn cancel(s: &mut App, tx: &mut Tx) {
    // Asked before the sign-in ends: ending it clears what was typed.
    if !crate::dialog::discard::ask(s, tx) && end_sign_in(s, tx) {
        crate::dialog::close_now(s, tx);
    }
}

/// Cancel, or Close after a sign-in failed, keyed `key`, doing `press`.
pub(super) fn cancel_with(
    s: &App,
    key: &'static str,
    label: &str,
    press: fn(&mut App, &mut Tx),
) -> FootAction {
    foot_action(s, key, label, Weight::Plain)
        .bind(|button| button.focusable(true).press_on_return().on_press(press))
}

/// Back, at the foot's start, keyed `key`, doing `press`. On Add's steps it
/// leaves the step for the list.
pub(super) fn back_with(s: &App, key: &'static str, press: fn(&mut App, &mut Tx)) -> FootAction {
    let p = &s.palette;
    let width = crate::dialog::line_width(words::BACK, LABEL.size, LABEL.line_px(), MEDIUM)
        + BACK_ICON
        + S6
        + 2. * S8;
    let control = row()
        .key(key)
        .role("button")
        .label(words::BACK)
        .focusable(true)
        .h(crate::ui::scale::CONTROL_REGULAR)
        .px(S8)
        .gap(S6)
        .center_y()
        .radius(crate::ui::scale::RADIUS_CONTROL)
        .hover(p.sheet_3)
        .cursor(Cursor::Pointer)
        .child(icon(&CHEVRON_LEFT, BACK_ICON, p.ink_2).a11y_hidden())
        .child(text(words::BACK).font(LABEL).color(p.ink).nowrap());
    FootAction::fixed(crate::ui::pressable(control, press), width)
}

/// How big Back's arrow stands.
const BACK_ICON: f32 = 14.;

/// Back: closes the step through the way it is closed elsewhere, then shows
/// the list as it was left, the picked row's options cleared. A sign-in the
/// window may not cancel now stays, and so does the step.
fn back(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    if add_panel(&s.panes.sign_ins.vault).is_some() {
        let press = actions::pressed(s, BACK, tx);
        actions::with_input(s, press, tx, |state, input| {
            state.secret.clear();
            state.vault.close(Close::Panel, input)
        });
        if add_panel(&s.panes.sign_ins.vault).is_some() {
            return;
        }
    } else if s.panes.sign_ins.setup.is_some() {
        setup::drop_setup(&mut s.panes.sign_ins);
    } else if let Some(form) = s.panes.sign_ins.create.take() {
        s.panes.sign_ins.vault.drop_creation_of(form.owner());
    } else if warning::shown(s).is_none() {
        return;
    }
    let picker = s.panes.sign_ins.add.get_or_insert_with(Picker::default);
    picker.continued = false;
    picker.warned = false;
    picker.reset_options();
    fill_name(s);
    crate::ui::focus_when_shown(tx, SEARCH);
}

/// Continue on the list: shows the picked entry's warning first, if it has
/// one, or goes on with what was picked.
fn start(s: &mut App, tx: &mut Tx) {
    let Some(picker) = s.panes.sign_ins.add.as_ref() else {
        return;
    };
    if may_continue(s, picker) && warning::comes_first(s, picker) {
        warning::open(s, tx);
    } else {
        go_on(s, CONTINUE, tx);
    }
}

/// Opens the form picked, or the picked entry's own form when the vault
/// keeps its key as several values, or starts the picked entry's sign-in
/// through the window's gate, as a press on `control`. It acts on the row
/// picked only, while the list still offers it.
fn go_on(s: &mut App, control: &'static str, tx: &mut Tx) {
    let Some(picker) = s.panes.sign_ins.add.as_ref() else {
        return;
    };
    if !may_continue(s, picker) {
        return;
    }
    let own = selected(s, picker).is_some_and(own_client);
    let several = selected(s, picker).is_some_and(key_fields::several_values);
    let named = selected(s, picker).is_some_and(|entry| takes_name(s, entry));
    let media = picker.media;
    match picker.picked(&picks(s, &picker.query.text)).cloned() {
        Some(Pick::Gateway) => opened_form(s, create::open_gateway, tx),
        Some(Pick::Plain) => opened_form(s, create::open_plain, tx),
        // An entry that signs in with the person's own app is never
        // started as the others are: its setup opens, and nothing is sent
        // until the setup's own Continue.
        Some(Pick::Provider(id)) if own => setup::open(s, &id, tx),
        // A key of several values is never started as a sign-in: its form
        // opens, and nothing is sent until the form's own Add key.
        Some(Pick::Provider(id)) if several => {
            if tx.key_repeat() {
                return;
            }
            create::open_fields(s, &id, media, tx);
            if s.panes.sign_ins.create.is_some()
                && let Some(picker) = s.panes.sign_ins.add.as_mut()
            {
                picker.continued = true;
            }
        }
        Some(Pick::Provider(id)) => actions::control(s, control, tx, |state, input| {
            let picker = state.add.as_ref().filter(|picker| picker.is(&id))?;
            let name = if named { picker.name.text.as_str() } else { "" };
            let effect = state.vault.start_add_named(
                &id,
                picker.device,
                &picker.account.text,
                name,
                picker.media,
                input,
            )?;
            if let Some(picker) = state.add.as_mut() {
                picker.continued = true;
                // A name the vault refuses leads back to the list.
                picker.warned = false;
            }
            Some(effect)
        }),
        None => {}
    }
    if add_panel(&s.panes.sign_ins.vault).is_some() {
        crate::ui::focus_when_shown(tx, BACK);
    }
}

fn opened_form(s: &mut App, open: fn(&mut App, &mut Tx), tx: &mut Tx) {
    open(s, tx);
    if s.panes.sign_ins.create.is_some()
        && let Some(picker) = s.panes.sign_ins.add.as_mut()
    {
        picker.continued = true;
    }
}

/// A key the dialog takes from wherever its keyboard is: the step's own,
/// the open form's, or the list's arrows. Escape, which none of them takes
/// unless a form's list is open, closes the dialog.
pub(crate) fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    let state = &s.panes.sign_ins;
    if add_panel(&state.vault).is_some() {
        return step::key(s, event, tx);
    }
    if state.create.is_some() {
        return create::key(s, event, tx);
    }
    false
}

/// A press that closes the dialog (the close button, Escape, a press outside
/// it). A sign-in in the browser goes on without the dialog; anything else
/// ends here, as Cancel ends it. Returns whether the dialog may close.
pub(crate) fn closing(s: &mut App, tx: &mut Tx) -> bool {
    if !add_panel(&s.panes.sign_ins.vault).is_some_and(Panel::in_browser) && !end_sign_in(s, tx) {
        return false;
    }
    left(s);
    true
}

/// Cancels the flow's sign-in, if it has one, through the window's gate.
/// False, and it stays with any typed key cleared, when the window may not
/// cancel it now.
fn end_sign_in(s: &mut App, tx: &mut Tx) -> bool {
    if add_panel(&s.panes.sign_ins.vault).is_some() {
        let press = if tx.key_repeat() {
            alfonso_core::gate::Press::Refused
        } else {
            actions::pressed(s, CANCEL, tx)
        };
        actions::with_input(s, press, tx, |state, input| {
            state.secret.clear();
            state.vault.close(Close::Panel, input)
        });
        return add_panel(&s.panes.sign_ins.vault).is_none();
    }
    true
}

/// The dialog left its window, closed or replaced: what the person typed
/// goes with it. A sign-in that is still open stays, for Add to show again;
/// only a press may cancel it.
pub(crate) fn left(s: &mut App) {
    let state = &mut *s.panes.sign_ins;
    state.secret.clear();
    state.program = None;
    setup::drop_setup(state);
    // The list stays with a sign-in in the browser, so Add shows its step as
    // it was. Before that a sign-in made with the person's own app belongs to
    // the dialog that set it up: it is let go of without a cancel (the vault's
    // session runs out by itself), so no later dialog shows or acts on it.
    let panel = add_panel(&state.vault);
    if !panel.is_some_and(Panel::in_browser) {
        state.add = None;
        if let Some(opening) = panel.and_then(Panel::opening) {
            state.vault.invalidate_personal_opening(opening);
        }
    }
    if let Some(form) = state.create.take() {
        state.vault.drop_creation_of(form.owner());
    }
}

/// Closes each dialog whose flow has ended (its step done, or the vault
/// gone) or whose window shows another page now. Returns whether one closed.
pub(crate) fn update(s: &mut App) -> bool {
    // A read of the vault's list may have answered since the entry was
    // picked: the Name field then starts with the free name it gives.
    fill_name(s);
    let mut changed = setup::update(s);
    let state = &s.panes.sign_ins;
    let ended = state.add.as_ref().is_some_and(|picker| picker.continued)
        && state.create.is_none()
        && state.setup.is_none()
        && add_panel(&state.vault).is_none();
    if ended {
        s.panes.sign_ins.add = None;
    }
    changed |= ended;
    for window in s.windows.ids() {
        let Some(Dialog::AddSignIn(opened)) = s.windows.get(window).dialog.as_ref() else {
            continue;
        };
        if opened.view != s.view_of(window).id || !in_flow(&s.panes.sign_ins) {
            s.close_dialog(window);
            changed = true;
        }
    }
    changed
}

/// Whether the window `window` shows the dialog.
pub(super) fn shown_in(s: &App, window: WindowId) -> bool {
    matches!(
        s.windows.get(window).dialog.as_ref(),
        Some(Dialog::AddSignIn(_))
    )
}

/// A quiet line of the dialog's body, in the body's own words size.
pub(super) fn body_line(s: &App, words: &str) -> El {
    text(words)
        .font(BODY)
        .color(s.palette.ink_2)
        .w_full()
        .min_w(0.)
        .wrap_anywhere()
}

/// Whether `entry`'s first sign-in is made with the person's own OAuth app.
fn own_client(entry: &Provider) -> bool {
    entry.client == Client::Own
}

/// A line saying what went wrong, read out when it appears.
pub(super) fn problem(s: &App, words: &str) -> El {
    text(words)
        .font(BODY)
        .color(s.palette.danger)
        .w_full()
        .min_w(0.)
        .wrap_anywhere()
        .role("status")
}

/// The dialog's body: its content with the frame's room around it.
pub(super) fn body(children: impl IntoIterator<Item = El>) -> El {
    col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(crate::ui::scale::S12)
        .children(children)
}

/// The note under the voice-and-media switch and the switch's words, as
/// the list shows them for an entry the vault asks it for.
fn media_words(s: &App) -> El {
    col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(S2)
        .child(
            text(words::MEDIA_SWITCH)
                .font(BODY)
                .color(s.palette.ink)
                .min_w(0.)
                .wrap_anywhere()
                .a11y_hidden(),
        )
        .child(
            text(words::MEDIA_NOTE)
                .font(TEXT)
                .color(s.palette.ink_3)
                .min_w(0.)
                .wrap_anywhere(),
        )
}

/// The voice-and-media switch for a new key the vault asks it for, at `on`,
/// with what it means under it; a press runs `toggle`. `key` names the
/// switch, and the row around it is `{key}-choice`; `tab` is the switch's
/// place in a dialog's Tab order, where it stands in one. The switch speaks
/// its own words; the text beside it repeats them for the eye. It is drawn
/// from the palette, as the vault's other switches are, with a control's
/// edge round its track: on a grey form the kit's switch and a plain track
/// are both the form's own colour when off, so only the knob would show.
/// Without `enabled` it shows an answer already given, and takes no press.
pub(super) fn media_switch(
    s: &App,
    key: &str,
    on: bool,
    enabled: bool,
    tab: Option<i32>,
    toggle: impl Fn(&mut App) + 'static,
) -> El {
    let p = &s.palette;
    let track = row()
        .size(34., 20.)
        .radius(10.)
        .fill(if on { p.picked_mark } else { p.rule_2 })
        .border(1., if on { p.picked_mark } else { p.control_rule })
        .border_layout()
        .px(1.)
        .center_y()
        .child(row().size(16., 16.).radius(8.).fill(p.sheet));
    let switch = row()
        .key(key)
        .role("switch")
        .label(words::MEDIA_SWITCH)
        .checked(on)
        .focusable(enabled)
        .disabled(!enabled)
        .cursor(crate::ui::hand_if(enabled))
        .child(if on { track.justify_end() } else { track });
    let switch = if enabled {
        switch.on_press(toggle)
    } else {
        switch.opacity(0.55)
    };
    row()
        .key(format!("{key}-choice"))
        .min_w(0.)
        .gap(9.)
        .center_y()
        .child(match tab {
            Some(tab) => switch.tab_index(tab),
            None => switch,
        })
        .child(
            col()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .gap(S2)
                .child(
                    crate::panes::flows::line(words::MEDIA_SWITCH, 13., crate::ui::REGULAR, p.ink)
                        .min_w(0.)
                        .wrap_anywhere()
                        .a11y_hidden(),
                )
                .child(note(s, words::MEDIA_NOTE)),
        )
}

/// How wide a field's label stands, beside the field.
pub(super) const LABEL_COLUMN: f32 = 84.;
/// How tall a field stands.
pub(super) const FIELD_HEIGHT: f32 = 34.;

/// `control` with its label before it, in the column every field of the
/// dialog lines up on. The control speaks its own label.
pub(super) fn labelled(s: &App, label: &str, control: El) -> El {
    labelled_with(s, label, control, None)
}

/// [`labelled`] with `link` at the row's right end, after `control`, so Tab
/// reaches it straight after `control`. Without `link` it is `labelled`.
pub(super) fn labelled_with(s: &App, label: &str, control: El, link: Option<El>) -> El {
    let row = row()
        .w_full()
        .min_w(0.)
        .gap(crate::ui::scale::S12)
        .center_y()
        .child(
            text(label)
                .font(TEXT)
                .color(s.palette.ink_3)
                .w(LABEL_COLUMN)
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
                .a11y_hidden(),
        )
        .child(control);
    match link {
        Some(link) => row.child(link),
        None => row,
    }
}

/// The frame around a text field; a field the vault's refusal points at is
/// ringed in the danger colour, whether or not it has the keyboard.
pub(super) fn field_frame(s: &App, field: El, marked: bool) -> El {
    let p = &s.palette;
    row()
        .grow(1.)
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .center_y()
        .px(crate::ui::scale::S10)
        .radius(crate::ui::scale::RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., if marked { p.danger } else { p.control_rule })
        .border_layout()
        .focus_within_ring(2., 0., p.control_ring)
        .child(field)
}

/// A text field in its frame, with its label before it.
pub(super) fn field_row(s: &App, label: &str, field: El, marked: bool) -> El {
    labelled(s, label, field_frame(s, field, marked))
}

/// [`field_row`] with `link` at the row's right end.
pub(super) fn field_row_with(
    s: &App,
    label: &str,
    field: El,
    marked: bool,
    link: Option<El>,
) -> El {
    labelled_with(s, label, field_frame(s, field, marked), link)
}

/// What a sign-in mode is called on the list's rows and in its choice.
fn mode_words(mode: ProviderMode) -> &'static str {
    words::add_mode(mode).unwrap_or_default()
}
