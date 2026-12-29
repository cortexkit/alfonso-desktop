//! The forms that add a key from the Add dialog without a sign-in: a
//! company AI gateway or the person's own endpoint, a key for another
//! service kept under a name, and a catalog key the vault keeps as several
//! values, such as App Store Connect's. Core checks the values and builds
//! the request (`alfonso_core::sign_ins::gateway`,
//! `alfonso_core::sign_ins::key_fields`); the window keeps what is typed,
//! and the key and the fixed headers leave their fields only once the gate
//! has allowed the press that sends them.

mod draw;
mod fields;

use alfonso_core::sign_ins::gateway::{self, GatewayDraft, KEY_WAYS, PlainDraft};
use alfonso_core::sign_ins::key_fields::{self, KeyName};
use alfonso_core::sign_ins::state::{AddKey, Creation, Generation, Owner, State as Vault, Turn};
use alfonso_core::sign_ins::words::TRY_AGAIN;
use alfonso_core::wire::login::create::KeyText;
use alfonso_core::wire::login::{GatewayChoices, Provider};
use rune::{Key, KeyEvent, Mods, TextEdit, Tx};

use super::key_form::KeyForm;
use super::{actions, add};
use crate::holder::pane_key;
use crate::shown::Shown;
use crate::state::App;

pub(super) use draw::draw;
#[cfg(test)]
pub(super) use draw::{NO_MODELS, frame_key};
#[cfg(test)]
pub(super) use fields::{NAME_FIELD, chosen as chosen_file, field_key as value_key};

pub(super) const KIND: &str = "sign-ins-gateway-kind";
pub(super) const KEY_HEADER: &str = "sign-ins-gateway-key-header";
pub(super) const KEY_SENT: &str = "sign-ins-gateway-key-sent";
pub(super) const ADDRESS: &str = "sign-ins-gateway-address";
pub(super) const MODELS: &str = "sign-ins-gateway-models";
pub(super) const NAME: &str = "sign-ins-gateway-name";
pub(super) const KEY: &str = "sign-ins-new-key";
pub(super) const ADD_HEADER: &str = "sign-ins-gateway-add-header";
pub(super) const SERVICE: &str = "sign-ins-plain-service";
pub(super) const LABEL: &str = "sign-ins-plain-label";
pub(super) const ADD: &str = "sign-ins-create";
pub(super) const LOCAL_KEY: &str = "sign-ins-create-local";
pub(super) const ADD_SHARED: &str = "sign-ins-create-shared";
pub(super) const RETRY: &str = "sign-ins-create-retry";

pub(super) fn header_key(at: usize) -> String {
    format!("sign-ins-gateway-header-{at}")
}

/// The icon of a gateway's row.
pub(super) fn gateway_icon() -> &'static rune::Icon {
    crate::icons::module_icon(Some("network"))
}

/// Which of the gateway form's three choices has its list open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Menu {
    Kind,
    KeySent,
    Models,
}

pub(super) enum Form {
    Gateway(Box<GatewayForm>),
    Plain(Box<PlainForm>),
    /// A catalog key the vault keeps as several values.
    Fields(Box<FieldsForm>),
}

/// The form for a catalog key the vault keeps as several values, such as
/// App Store Connect's: the entry as Continue found it in the vault's
/// catalog, the number this form was opened under (each opening has its
/// own), the vault's connection then, and the values, kept as an install
/// card's key form keeps them. The values' name is the form's Name field.
pub(super) struct FieldsForm {
    pub(super) entry: Provider,
    pub(super) number: u64,
    pub(super) generation: Generation,
    pub(super) this_computer_only: bool,
    pub(super) values: KeyForm,
}

impl FieldsForm {
    /// Distinct controls keep a held press from crossing a change of destination.
    fn add_control(&self) -> &'static str {
        if !self.this_computer_only && key_fields::offers_local(&self.entry) {
            ADD_SHARED
        } else {
            ADD
        }
    }

    /// Whether the Name field is empty or holds a name the vault keeps a
    /// key under.
    pub(super) fn name_allowed(&self) -> bool {
        key_fields::name(&self.values.label.text) != KeyName::NotAllowed
    }

    /// Whether every value is there and fits, and the name is allowed.
    fn filled(&self) -> bool {
        self.values.complete() && self.values.fits() && self.name_allowed()
    }

    /// What the form was opened on, with the Name field as typed in `name`.
    fn opened<'a>(&'a self, name: &'a str) -> AddKey<'a> {
        AddKey {
            entry: &self.entry,
            form: self.number,
            generation: self.generation,
            name,
            this_computer_only: self.this_computer_only,
        }
    }

    /// Whether the vault's catalog and connection are still as they were
    /// when the form opened, so its press may send.
    pub(super) fn current(&self, vault: &Vault) -> bool {
        vault
            .added_key_entry(&self.opened(&self.values.label.text))
            .is_some()
    }
}

/// The vault's write sent from the fields form opened under `number`.
pub(super) fn fields_creation(vault: &Vault, number: u64) -> Option<&Creation> {
    vault.creation_of(Owner::Added(number))
}

impl Form {
    /// The form as the vault knows the writes it makes: a write another
    /// form made is never shown, tried again or let go from this one.
    pub(super) fn owner(&self) -> Owner<'static> {
        match self {
            Form::Gateway(_) => Owner::Gateway,
            Form::Plain(_) => Owner::Plain,
            Form::Fields(form) => Owner::Added(form.number),
        }
    }
}

/// The open form's own write, while the vault holds it.
fn own_creation(s: &App) -> Option<&Creation> {
    let state = &s.panes.sign_ins;
    state.vault.creation_of(state.create.as_ref()?.owner())
}

/// Whether the open form holds something typed or chosen for a key that isn't
/// saved, and no save of it is on its way.
pub(super) fn holds_changes(s: &App) -> bool {
    let Some(form) = &s.panes.sign_ins.create else {
        return false;
    };
    if own_creation(s).is_some_and(|write| write.sending() || write.checking()) {
        return false;
    }
    let typed = |edit: &TextEdit| !edit.text.trim().is_empty();
    match form {
        Form::Gateway(form) => [&form.key_header, &form.address, &form.name, &form.key]
            .into_iter()
            .chain(&form.headers)
            .any(typed),
        Form::Plain(form) => [&form.service, &form.label, &form.key]
            .into_iter()
            .any(typed),
        Form::Fields(form) => {
            typed(&form.values.label)
                || form.values.values.iter().any(|value| match value {
                    super::key_form::Value::Text(edit) => typed(edit),
                    super::key_form::Value::File { name, .. } => name.is_some(),
                })
        }
    }
}

/// Clears a field's text where it lies, so the text is erased, not left
/// behind in memory the field gave up.
fn erase(edit: &mut TextEdit, secure: bool) {
    drop(KeyText::new(std::mem::take(&mut edit.text)));
    *edit = if secure {
        TextEdit::default().secure()
    } else {
        TextEdit::default()
    };
}

pub(super) struct GatewayForm {
    /// The Gateway choice: one of the vault's named gateways, or Other after them.
    pub(super) kind: usize,
    pub(super) key_header: TextEdit,
    /// Other's way of sending the key, in [`KEY_WAYS`].
    pub(super) key_sent: usize,
    pub(super) address: TextEdit,
    /// The Models choice, in the vault's vendors.
    pub(super) vendor: usize,
    pub(super) name: TextEdit,
    pub(super) key: TextEdit,
    pub(super) headers: Vec<TextEdit>,
    pub(super) menu: Option<Menu>,
}

impl Default for GatewayForm {
    fn default() -> Self {
        Self::filled("", "")
    }
}

impl GatewayForm {
    /// A form with its address and name already typed.
    pub(super) fn filled(address: &str, name: &str) -> Self {
        Self {
            kind: 0,
            key_header: TextEdit::default(),
            key_sent: 0,
            address: TextEdit::new(address),
            vendor: 0,
            name: TextEdit::new(name),
            key: TextEdit::default().secure(),
            headers: Vec::new(),
            menu: None,
        }
    }

    pub(super) fn draft<'a>(&'a self, choices: &'a GatewayChoices) -> GatewayDraft<'a> {
        GatewayDraft {
            kind: gateway::kind_at(choices, self.kind),
            key_header: &self.key_header.text,
            key_sent: KEY_WAYS[self.key_sent.min(KEY_WAYS.len() - 1)].0,
            address: &self.address.text,
            vendor: choices
                .vendors
                .get(self.vendor)
                .map(|vendor| vendor.id.as_str()),
            name: &self.name.text,
            has_key: !self.key.text.trim().is_empty(),
            headers: self.headers.iter().map(|row| row.text.as_str()).collect(),
        }
    }

    /// Moves the fixed headers and the key out of their fields, which are
    /// left empty.
    fn take_secrets(&mut self) -> (Vec<KeyText>, KeyText) {
        let headers = self
            .headers
            .iter_mut()
            .map(|row| {
                let text = KeyText::new(std::mem::take(&mut row.text));
                erase(row, false);
                text
            })
            .collect();
        let key = KeyText::new(std::mem::take(&mut self.key.text));
        erase(&mut self.key, true);
        (headers, key)
    }
}

impl Drop for GatewayForm {
    fn drop(&mut self) {
        drop(self.take_secrets());
    }
}

pub(super) struct PlainForm {
    pub(super) service: TextEdit,
    pub(super) label: TextEdit,
    pub(super) key: TextEdit,
}

impl Default for PlainForm {
    fn default() -> Self {
        Self::filled("")
    }
}

impl PlainForm {
    /// A form with its service already typed.
    pub(super) fn filled(service: &str) -> Self {
        Self {
            service: TextEdit::new(service),
            label: TextEdit::default(),
            key: TextEdit::default().secure(),
        }
    }

    pub(super) fn draft(&self) -> PlainDraft<'_> {
        PlainDraft {
            service: &self.service.text,
            label: &self.label.text,
            has_key: !self.key.text.trim().is_empty(),
        }
    }

    fn take_key(&mut self) -> KeyText {
        let key = KeyText::new(std::mem::take(&mut self.key.text));
        erase(&mut self.key, true);
        key
    }
}

impl Drop for PlainForm {
    fn drop(&mut self) {
        drop(self.take_key());
    }
}

/// Whether a form may open: the vault offers both forms' choices, and no
/// sign-in holds it.
pub(super) fn may_open(s: &App) -> bool {
    let vault = &s.panes.sign_ins.vault;
    !vault.unrecognised() && !vault.sign_in_open() && vault.gateway_choices().is_some()
}

/// The field that takes the keyboard when the form is shown: its first,
/// or in a sample scene the one its picture has the caret in.
pub(super) fn first_field(form: &Form, scene: Option<super::scenes::Preview>) -> String {
    match (form, scene) {
        (Form::Fields(_), _) => fields::field_key(0),
        (Form::Gateway(_), Some(super::scenes::Preview::GatewayRefused)) => ADDRESS.into(),
        (_, Some(_)) => KEY.into(),
        (Form::Gateway(_), None) => KIND.into(),
        (Form::Plain(_), None) => SERVICE.into(),
    }
}

/// Opens the gateway's form in the dialog, in place of the list, which
/// stays for Back.
pub(super) fn open_gateway(s: &mut App, tx: &mut Tx) {
    if may_open(s) {
        let state = &mut *s.panes.sign_ins;
        state.vault.drop_creation_of(Owner::Gateway);
        state.create = Some(Form::Gateway(Box::default()));
        crate::ui::focus_when_shown(tx, KIND);
    }
}

/// Opens the form for a key under a name, as [`open_gateway`] does the
/// gateway's.
pub(super) fn open_plain(s: &mut App, tx: &mut Tx) {
    if may_open(s) {
        let state = &mut *s.panes.sign_ins;
        state.vault.drop_creation_of(Owner::Plain);
        state.create = Some(Form::Plain(Box::default()));
        crate::ui::focus_when_shown(tx, SERVICE);
    }
}

/// Opens the form for the catalog entry `id`, a key the vault keeps as
/// several values, in the dialog in place of the list, as an install
/// card's Add key… opens its form under the row. Nothing is sent: only
/// the form's own Add key sends. `media` is the list's voice-and-media
/// switch, for an entry that asks it. An entry whose fields this app can't
/// fill in opens nothing.
pub(super) fn open_fields(s: &mut App, id: &str, media: bool, tx: &mut Tx) {
    let vault = &s.panes.sign_ins.vault;
    if vault.unrecognised() || vault.sign_in_open() {
        return;
    }
    let Some(entry) = vault
        .add_entries("")
        .find(|entry| entry.id == id && key_fields::fillable(entry))
        .cloned()
    else {
        return;
    };
    let state = &mut *s.panes.sign_ins;
    state.key_forms += 1;
    let mut values = KeyForm::new(&entry.fields);
    values.media = media && entry.media_choice;
    state.create = Some(Form::Fields(Box::new(FieldsForm {
        this_computer_only: key_fields::offers_local(&entry),
        entry,
        number: state.key_forms,
        generation: state.vault.generation(),
        values,
    })));
    crate::ui::focus_when_shown(tx, fields::field_key(0));
}

/// Follows the vendor chosen in the open gateway form, for the hint that no
/// model of it can be used through a gateway. Run by the app's poll, so it
/// covers every way the choice changes and a vault that comes back, and asks
/// Model Catalog only when a read is due. While the list of vendors is open
/// the choice still moves through it with the arrows, so the vendor it stops
/// on is asked about, not each one it passes. A window that shows one of the
/// sample scenes asks nothing: its scene brings the answer.
pub(super) fn follow_vendor(s: &mut App, tx: &mut Tx) {
    let state = Shown::quiet(&mut s.panes.sign_ins);
    if state.preview.is_some() {
        return;
    }
    let chosen = match &state.create {
        Some(Form::Gateway(form)) if form.menu == Some(Menu::Models) => return,
        Some(Form::Gateway(form)) => state
            .vault
            .gateway_choices()
            .and_then(|choices| choices.vendors.get(form.vendor))
            .map(|vendor| vendor.id.clone()),
        _ => None,
    };
    let effect = state.vault.follow_gateway_vendor(chosen.as_deref());
    actions::emit(s, effect, tx);
}

pub(super) fn gateway_mut(s: &mut App) -> &mut GatewayForm {
    match s.panes.sign_ins.create.as_mut() {
        Some(Form::Gateway(form)) => form,
        _ => panic!("a gateway field belongs to an open gateway form"),
    }
}

/// The gateway form, while one is open: a field's edit handler may be
/// asked for its editor after the form has closed.
pub(super) fn gateway_form(s: &mut App) -> Option<&mut GatewayForm> {
    match s.panes.sign_ins.create.as_mut() {
        Some(Form::Gateway(form)) => Some(form),
        _ => None,
    }
}

/// The key form, while one is open, as [`gateway_form`] finds a gateway's.
pub(super) fn plain_form(s: &mut App) -> Option<&mut PlainForm> {
    match s.panes.sign_ins.create.as_mut() {
        Some(Form::Plain(form)) => Some(form),
        _ => None,
    }
}

/// Whether the open form's fields take typing: not while its own write is
/// on its way, nor while its lost answer waits for Try again, which sends
/// the values as they were.
pub(super) fn editable(s: &App) -> bool {
    own_creation(s).is_none_or(Creation::editable)
}

/// A lost reply still belongs to the local request. Never reinterpret it
/// as a normal save when a different vault answers after reconnecting.
fn supported(s: &App) -> bool {
    !matches!(&s.panes.sign_ins.create, Some(Form::Fields(form)) if form.this_computer_only)
        || s.data.module_names.local_token_keys()
}

/// Whether a press on the form's primary button would send: every field it
/// needs holds something, or its own lost answer waits for Try again.
pub(super) fn complete(s: &App) -> bool {
    if !supported(s) {
        return false;
    }
    if own_creation(s).is_some_and(|creation| creation.lost()) {
        return true;
    }
    let vault = &s.panes.sign_ins.vault;
    vault.may_create()
        && match &s.panes.sign_ins.create {
            Some(Form::Gateway(form)) => vault
                .gateway_choices()
                .is_some_and(|choices| form.draft(choices).check(choices).is_ok()),
            Some(Form::Plain(form)) => form.draft().check().is_ok(),
            Some(Form::Fields(form)) => form.filled() && form.current(vault),
            None => false,
        }
}

/// The form's primary button: its words, its key, and whether it may be
/// pressed. Add the gateway, Add the key or Add key; Adding… while its
/// write is on its way; Try again after its answer was lost.
pub(super) fn primary(s: &App, form: &Form) -> (&'static str, &'static str, bool) {
    let ours = s.panes.sign_ins.vault.creation_of(form.owner());
    let add_words = match form {
        Form::Gateway(_) => gateway::ADD_GATEWAY,
        Form::Plain(_) => gateway::ADD_KEY,
        Form::Fields(_) => alfonso_core::connect::ADD,
    };
    if ours.is_some_and(|creation| creation.lost()) {
        (TRY_AGAIN, RETRY, supported(s))
    } else if ours.is_some_and(Creation::checking) {
        ("Checking…", ADD, false)
    } else if ours.is_some_and(|creation| creation.sending()) {
        (gateway::SENDING, ADD, false)
    } else {
        // A sample scene's key field shows a sample key as dots, which
        // stands for a typed key here too; its window only looks, so the
        // button can't send.
        let scene = s
            .panes
            .sign_ins
            .preview
            .is_some_and(|scene| scene.types_key());
        let key = match form {
            Form::Fields(form) => form.add_control(),
            _ => ADD,
        };
        (add_words, key, complete(s) || scene)
    }
}

/// The form's primary button: Add the gateway, Add the key or Add key, or
/// Try again after the form's own answer was lost. Which form is open, and
/// so which write is its own, is read again when the press acts: a press
/// that arrives once another form has taken its place tries nothing again
/// for it.
pub(super) fn press(s: &mut App, tx: &mut Tx) {
    if !supported(s) {
        return;
    }
    if own_creation(s).is_some_and(|creation| creation.lost()) {
        actions::control(s, RETRY, tx, |state, input| {
            let owner = state.create.as_ref()?.owner();
            state.vault.retry_create(owner, input)
        });
        return;
    }
    if let Some(Form::Fields(form)) = &s.panes.sign_ins.create {
        press_fields(s, form.number, form.add_control(), tx);
        return;
    }
    actions::control(s, ADD, tx, |state, input| {
        let super::State { vault, create, .. } = state;
        match create.as_mut()? {
            Form::Gateway(form) => {
                let choices = vault.gateway_choices()?;
                let checked = form.draft(choices).check(choices).ok()?;
                vault.create_gateway(&checked, || form.take_secrets(), input)
            }
            Form::Plain(form) => {
                let name = form.draft().check().ok()?;
                let label = form.label.text.clone();
                vault.create_plain(&name, &label, || form.take_key(), input)
            }
            Form::Fields(_) => None,
        }
    });
}

/// Add key on the fields form opened under `number`. The values leave the
/// form only once the gate allows the press.
fn press_fields(s: &mut App, number: u64, key: &'static str, tx: &mut Tx) {
    actions::control(s, key, tx, |state, input| {
        let super::State { vault, create, .. } = state;
        let Some(Form::Fields(form)) = create.as_mut() else {
            return None;
        };
        if form.number != number || !form.filled() {
            return None;
        }
        let FieldsForm {
            entry,
            number,
            generation,
            this_computer_only,
            values,
        } = &mut **form;
        let name = values.label.text.clone();
        let opened = AddKey {
            entry,
            form: *number,
            generation: *generation,
            name: &name,
            this_computer_only: *this_computer_only,
        };
        let media = values.media;
        vault.create_key(&opened, media, || values.take(), input)
    });
}

/// What the vault's answer to a form's write asks of the window, once.
pub(super) fn turn(s: &mut App, pane: Option<u64>, tx: &mut Tx) {
    let Some(turn) = s.panes.sign_ins.vault.take_turn() else {
        return;
    };
    let state = &mut *s.panes.sign_ins;
    match turn {
        Turn::Added(id) => {
            state.create = None;
            // The vault lists the new key once it reads its list again.
            state.picked = None;
            state.picked_row = Some(id.clone());
            if let Some(pane) = pane {
                crate::ui::focus(tx, pane_key(pane));
            }
            super::after_save::saved(s, &id, None);
        }
        Turn::ToGateway => {
            // What was typed stays: the service's name becomes the gateway's
            // name, and its vendor the Models choice when the vault lists it.
            let Some(Form::Plain(plain)) = &state.create else {
                return;
            };
            let service = plain.service.text.clone();
            let mut form = GatewayForm::filled("", service.trim());
            if let Some(choices) = state.vault.gateway_choices() {
                let (vendor, name) = gateway::gateway_from_service(&service, choices);
                form.name = TextEdit::new(name);
                if let Some(at) = vendor
                    .and_then(|vendor| choices.vendors.iter().position(|known| known.id == vendor))
                {
                    form.vendor = at;
                }
            }
            state.create = Some(Form::Gateway(Box::new(form)));
            crate::ui::focus_when_shown(tx, ADDRESS);
        }
        Turn::ToSignIn(login_id) => {
            // The list is searched for the entry's own name, so the entry
            // stands in sight among the catalog's many; without one, for
            // what was typed.
            let service = login_id
                .as_deref()
                .and_then(|id| state.vault.providers()?.iter().find(|entry| entry.id == id))
                .map(|entry| entry.display_name.clone())
                .or_else(|| match &state.create {
                    Some(Form::Plain(plain)) => Some(plain.service.text.trim().to_owned()),
                    _ => None,
                })
                .unwrap_or_default();
            state.create = None;
            state.vault.drop_creation_of(Owner::Plain);
            state.add = Some(add::Picker::on_entry(
                login_id,
                &service,
                gateway::CATALOG_NOTE,
            ));
            crate::ui::focus_when_shown(tx, add::SEARCH);
        }
    }
}

/// Keys the open form takes outside its text fields: Escape closes an open
/// list, and Up and Down move through it. Escape with no list open is the
/// dialog's, which closes.
pub(super) fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    let menu = match &s.panes.sign_ins.create {
        Some(Form::Gateway(form)) => form.menu,
        _ => None,
    };
    let Some(menu) = menu else {
        return false;
    };
    match event.key {
        Key::Escape => {
            if !tx.key_repeat() {
                gateway_mut(s).menu = None;
                crate::ui::focus(tx, draw::menu_key(menu));
            }
            true
        }
        Key::Up | Key::Down => {
            draw::step(s, menu, event.key == Key::Down);
            crate::ui::focus(tx, draw::option_key(menu, draw::chosen(s, menu)));
            true
        }
        _ => false,
    }
}

/// Keys a text field of the form takes: Return presses the primary button
/// when the form is complete.
pub(super) fn field_key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() || event.key != Key::Enter {
        return false;
    }
    if !tx.key_repeat() && complete(s) {
        press(s, tx);
    }
    true
}
