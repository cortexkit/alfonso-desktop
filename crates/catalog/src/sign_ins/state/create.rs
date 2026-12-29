//! Adding a company AI gateway's key, or a plain key under a name, from the
//! two forms. A press sends one request, authorised by the gate for exactly
//! the settings shown. If the answer is lost, the same request is kept, so
//! the person's Try again sends it unchanged; nothing is sent again without
//! a press. The key leaves the form only after the gate allows the press.

use std::borrow::Cow;

use subc_client_rs::CallError;

use super::{Effect, Generation, Input, Reply, State, WriteBody, WriteId, WriteKind};
use crate::gate::Operation;
use crate::sign_ins::gateway::{
    self, Checked, Field, KeyForm, Kind, ROUTE_REFUSED, plain_operation, refusal_words,
    refused_field,
};
use crate::sign_ins::key_fields::{self, KeyName};
use crate::wire::login::Provider;
use crate::wire::login::create::{self, Failure, KeyRequest, KeyText, Refusal};
use crate::wire::out_of_reach;

/// What the Add dialog's form for a key of several values was opened on:
/// the catalog entry as it was then, the form's own number, the vault's
/// connection then, and the Name field as typed now.
pub struct AddKey<'a> {
    pub entry: &'a Provider,
    pub form: u64,
    pub generation: Generation,
    pub name: &'a str,
    pub this_computer_only: bool,
}

/// The answer to one of the forms' writes, for the window to act on once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn {
    /// The vault kept the key under this id; the list is being read again.
    Added(String),
    /// A plain key's name was a gateway's: the gateway form takes over.
    ToGateway,
    /// The vault's catalog knows the service: its own sign-in, by this id
    /// when the vault named one, adds the key.
    ToSignIn(Option<String>),
}

enum Phase {
    Sending(WriteId),
    /// The receipt names the new key but does not confirm its sync policy.
    Checking(create::Created),
    Unconfirmed,
    /// The answer never came. The request is kept for Try again.
    Lost(Cow<'static, str>),
    Refused {
        field: Option<Field>,
        words: Cow<'static, str>,
    },
}

/// The one write either form has made, from the press until the person
/// closes the form or the vault keeps the key.
pub struct Creation {
    form: KeyForm,
    kind: Kind,
    label: String,
    operation: Operation,
    kept: Option<KeyRequest>,
    phase: Phase,
    /// For an install card's key: the provider and the card's reference.
    connect: Option<(String, String)>,
    /// For an install card's key: each field's name and the vault's label
    /// for it, so a refusal names the value as the form does.
    labels: Vec<(String, String)>,
    /// The field name the vault's last refusal pointed at.
    refused_name: Option<String>,
    /// For a key of several values added from the Add dialog: the number
    /// its form was opened under, so only that form shows the answer.
    added_from: Option<u64>,
    /// Expected id of a standalone key whose first save must be local.
    local_id: Option<String>,
    /// For a gateway's key: the vendor whose models it is for, by the vault's
    /// id.
    vendor: Option<String>,
}

impl Creation {
    pub fn form(&self) -> KeyForm {
        self.form
    }

    pub fn sending(&self) -> bool {
        matches!(self.phase, Phase::Sending(_))
    }

    pub fn checking(&self) -> bool {
        matches!(self.phase, Phase::Checking(_))
    }

    pub fn editable(&self) -> bool {
        matches!(self.phase, Phase::Refused { .. })
    }

    /// The answer was lost; Try again sends the kept request.
    pub fn lost(&self) -> bool {
        matches!(self.phase, Phase::Lost(_)) && self.kept.is_some()
    }

    /// The sentence under the form.
    pub fn problem(&self) -> Option<&str> {
        match &self.phase {
            Phase::Sending(_) => None,
            Phase::Checking(_) => None,
            Phase::Unconfirmed => Some(
                "The vault reported a save, but Alfonso couldn’t confirm that the key stayed on this computer only.",
            ),
            Phase::Lost(words) | Phase::Refused { words, .. } => Some(words),
        }
    }

    /// The field the vault's refusal points at.
    pub fn field(&self) -> Option<Field> {
        match self.phase {
            Phase::Refused { field, .. } => field,
            _ => None,
        }
    }

    /// The provider and card reference of an install card's key.
    pub fn connect(&self) -> Option<(&str, &str)> {
        self.connect
            .as_ref()
            .map(|(provider, connect_ref)| (provider.as_str(), connect_ref.as_str()))
    }

    /// The number of the Add dialog's form that sent this key of several
    /// values; None for any other form's key and for an install card's.
    pub fn added_from(&self) -> Option<u64> {
        self.added_from
    }

    /// The field, by the vault's name for it, that the last refusal of a
    /// key of several values pointed at.
    pub fn refused_name(&self) -> Option<&str> {
        match self.phase {
            Phase::Refused { .. } => self.refused_name.as_deref(),
            _ => None,
        }
    }
}

/// The form a key's write belongs to. The vault holds one write at a
/// time, whichever form made it, so every form names itself when it asks
/// for that write, tries it again or lets it go: no form ever tries again,
/// or drops, a write another form made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner<'a> {
    /// The Add dialog's form for a company AI gateway.
    Gateway,
    /// The Add dialog's form for a key kept under a name.
    Plain,
    /// An install card's key form for `provider` under the card's
    /// reference `connect_ref`.
    Card {
        provider: &'a str,
        connect_ref: &'a str,
    },
    /// The Add dialog's form for a key of several values, by the number
    /// its opening was given.
    Added(u64),
}

impl Creation {
    /// Whether `owner` made this write.
    pub fn owned_by(&self, owner: Owner<'_>) -> bool {
        let dialog = self.connect.is_none() && self.added_from.is_none();
        match owner {
            Owner::Gateway => dialog && self.form == KeyForm::Gateway,
            Owner::Plain => dialog && self.form == KeyForm::Plain,
            Owner::Card {
                provider,
                connect_ref,
            } => self.connect() == Some((provider, connect_ref)),
            Owner::Added(form) => self.added_from == Some(form),
        }
    }
}

impl State {
    pub fn creation(&self) -> Option<&Creation> {
        self.create.as_ref()
    }

    /// The write `owner` made, while the vault holds it.
    pub fn creation_of(&self, owner: Owner<'_>) -> Option<&Creation> {
        self.create
            .as_ref()
            .filter(|creation| creation.owned_by(owner))
    }

    /// What the last answer asks the window to do, once.
    pub fn take_turn(&mut self) -> Option<Turn> {
        self.turn.take()
    }

    /// A form can send while the vault's lists are current, no sign-in is
    /// open, and its last write was answered with a refusal, or there was
    /// none. A lost answer offers only Try again.
    pub fn may_create(&self) -> bool {
        self.current(self.generation)
            && !self.unrecognised()
            && !self.sign_in_open()
            && !self.flow_key_busy()
            && self
                .create
                .as_ref()
                .is_none_or(|creation| matches!(creation.phase, Phase::Refused { .. }))
    }

    /// A press on Add the gateway. `values` hands over the fixed header rows
    /// and the key, and is called only once the gate allows the press.
    pub fn create_gateway(
        &mut self,
        checked: &Checked,
        values: impl FnOnce() -> (Vec<KeyText>, KeyText),
        input: Input<'_>,
    ) -> Option<Effect> {
        if !self.may_create() {
            return None;
        }
        let operation = checked.operation();
        input.gate.press(&operation, input.press, input.now).ok()?;
        let (headers, key) = values();
        let request = create::gateway_request(checked.params(), &headers, key);
        drop(headers);
        let effect = self.send_create(
            KeyForm::Gateway,
            checked.kind,
            String::new(),
            operation,
            request,
        );
        if let Some(creation) = &mut self.create {
            creation.vendor = Some(checked.vendor.clone());
        }
        Some(effect)
    }

    /// A press on Add the key, for the key under `name`; `label` is the
    /// label as typed, so a refused name can point at it.
    pub fn create_plain(
        &mut self,
        name: &str,
        label: &str,
        key: impl FnOnce() -> KeyText,
        input: Input<'_>,
    ) -> Option<Effect> {
        if !self.may_create() {
            return None;
        }
        let operation = plain_operation(name);
        input.gate.press(&operation, input.press, input.now).ok()?;
        // This form names a service the catalog doesn't list, so there is
        // no catalog row to say whether the vault asks about voice and
        // media: nothing is sent for it.
        let request = create::apikey_request(name, key(), None);
        Some(self.send_create(
            KeyForm::Plain,
            Kind::Other,
            label.into(),
            operation,
            request,
        ))
    }

    /// A press on an install card's Add key, for a provider whose key is
    /// several values: `values` hands over each value under its field name,
    /// and is called only once the gate allows the press. `labels` are the
    /// vault's labels for the field names. `media` is the form's
    /// voice-and-media switch; it is sent only while the provider's key row
    /// asks it, as the Sign-ins & keys list sends it.
    #[allow(clippy::too_many_arguments)]
    pub fn create_fields(
        &mut self,
        provider: &str,
        connect_ref: &str,
        label: &str,
        labels: Vec<(String, String)>,
        media: bool,
        values: impl FnOnce() -> Vec<(String, KeyText)>,
        input: Input<'_>,
    ) -> Option<Effect> {
        if !self.may_create() {
            return None;
        }
        let operation = gateway::fields_operation(provider, connect_ref);
        input.gate.press(&operation, input.press, input.now).ok()?;
        let media = self
            .connect_key_entry(provider)
            .is_some_and(|entry| entry.media_choice)
            .then_some(media);
        let values = values();
        let request = create::fields_request(
            provider,
            Some(label),
            &values,
            create::Destination::Install(connect_ref),
            media,
        );
        drop(values);
        let effect = self.send_create(
            KeyForm::Fields,
            Kind::Other,
            label.into(),
            operation,
            request,
        );
        if let Some(creation) = &mut self.create {
            creation.connect = Some((provider.into(), connect_ref.into()));
            creation.labels = labels;
        }
        Some(effect)
    }

    /// The catalog entry the Add dialog's form for a key of several values
    /// was opened on, while the vault's connection is the one it opened
    /// under and the catalog still offers exactly that entry: every member
    /// of the row the same, its voice-and-media question included. None once
    /// anything of it changed, so the form's press sends nothing.
    pub fn added_key_entry(&self, opened: &AddKey<'_>) -> Option<&Provider> {
        if opened.generation != self.generation {
            return None;
        }
        self.add_entries("")
            .find(|entry| *entry == opened.entry && key_fields::fillable(entry))
    }

    /// A press on the Add dialog's Add key, for a key of several values that
    /// no install card asked for. It sends `key.create` with the provider,
    /// the name when one was given and the values, which `values` hands
    /// over only once the gate allows the press; no card reference, and
    /// never a request to replace a key the vault has. `media` is the
    /// voice-and-media switch's position, sent only where the entry asks it.
    pub fn create_key(
        &mut self,
        opened: &AddKey<'_>,
        media: bool,
        values: impl FnOnce() -> Vec<(String, KeyText)>,
        input: Input<'_>,
    ) -> Option<Effect> {
        if !self.may_create() {
            return None;
        }
        let entry = self.added_key_entry(opened)?;
        if opened.this_computer_only && !key_fields::offers_local(entry) {
            return None;
        }
        let name = match key_fields::name(opened.name) {
            KeyName::NotAllowed => return None,
            name => name.sent(),
        };
        let provider = entry.provider.clone();
        let media = entry.media_choice.then_some(media);
        let labels = entry
            .fields
            .iter()
            .map(|field| (field.name.clone(), field.label.clone()))
            .collect();
        let local_id = opened.this_computer_only.then(|| match name {
            Some(label) => format!("{}:{label}", entry.id),
            None => entry.id.clone(),
        });
        let operation =
            key_fields::add_operation(&provider, opened.form, name, opened.this_computer_only);
        input.gate.press(&operation, input.press, input.now).ok()?;
        let values = values();
        let destination = if opened.this_computer_only {
            create::Destination::ThisComputer
        } else {
            create::Destination::Standalone
        };
        let request = create::fields_request(&provider, name, &values, destination, media);
        drop(values);
        let effect = self.send_create(
            KeyForm::Fields,
            Kind::Other,
            name.unwrap_or_default().into(),
            operation,
            request,
        );
        if let Some(creation) = &mut self.create {
            creation.labels = labels;
            creation.added_from = Some(opened.form);
            creation.local_id = local_id;
        }
        Some(effect)
    }

    /// A press on `owner`'s Try again after a lost answer: the kept request,
    /// sent again unchanged, authorised as the first press was. Only the
    /// form that made the write can try it again; any other form's press
    /// sends nothing.
    pub fn retry_create(&mut self, owner: Owner<'_>, input: Input<'_>) -> Option<Effect> {
        if !self.current(self.generation)
            || self.unrecognised()
            || self.sign_in_open()
            || self.flow_key_busy()
        {
            return None;
        }
        let creation = self.creation_of(owner).filter(|creation| creation.lost())?;
        input
            .gate
            .press(&creation.operation, input.press, input.now)
            .ok()?;
        let (target, identity, body) = creation.kept.as_ref()?;
        let request = (target.clone(), identity.clone(), body.clone());
        let id = self.next_id();
        self.let_go_of_failure();
        self.create.as_mut()?.phase = Phase::Sending(id);
        Some(Effect::Write {
            id,
            kind: WriteKind::Create,
            body: WriteBody::Key(request),
        })
    }

    fn send_create(
        &mut self,
        form: KeyForm,
        kind: Kind,
        label: String,
        operation: Operation,
        request: KeyRequest,
    ) -> Effect {
        let id = self.next_id();
        let (target, identity, body) = &request;
        let kept = (target.clone(), identity.clone(), body.clone());
        self.let_go_of_failure();
        self.list_notice = None;
        self.turn = None;
        self.create = Some(Creation {
            form,
            kind,
            label,
            operation,
            kept: Some(kept),
            phase: Phase::Sending(id),
            connect: None,
            labels: Vec::new(),
            refused_name: None,
            added_from: None,
            local_id: None,
            vendor: None,
        });
        Effect::Write {
            id,
            kind: WriteKind::Create,
            body: WriteBody::Key(request),
        }
    }

    pub fn create_reply(&mut self, id: WriteId, reply: Reply<'_>) -> Option<Effect> {
        if self.flows.creates(id) {
            return self.flow_create_reply(reply);
        }
        if !self.current(id.generation) {
            return None;
        }
        let creation = self
            .create
            .as_mut()
            .filter(|creation| matches!(creation.phase, Phase::Sending(sent) if sent == id))?;
        let refusal = match reply {
            // The route refused the write before the vault read it, as for an
            // app the daemon doesn't trust: sending it again can't help.
            Err(CallError::Module(_)) => {
                crate::log_line!("vault key creation refused on the route");
                creation.kept = None;
                creation.phase = Phase::Refused {
                    field: None,
                    words: ROUTE_REFUSED.into(),
                };
                return None;
            }
            Err(error) => {
                creation.phase = Phase::Lost(out_of_reach("The vault", error).into());
                return None;
            }
            Ok(body) => match create::decode_created(body) {
                Ok(created) => {
                    if let Some(expected) = &creation.local_id {
                        creation.kept = None;
                        creation.phase =
                            if created.id == *expected && !created.incarnation.is_empty() {
                                Phase::Checking(created)
                            } else {
                                Phase::Unconfirmed
                            };
                        return Some(self.reread_list());
                    }
                    let creation = self.create.take();
                    if created.no_gateway_model
                        && let Some(vendor) = creation.as_ref().and_then(|c| c.vendor.as_deref())
                    {
                        let name = gateway::vendor_name(self.gateway_choices(), vendor);
                        let note = gateway::saved_without_models(name);
                        self.show_saved(created.id.clone(), vec![note.into()]);
                    }
                    // An install card's key closes its form on the card;
                    // the Sign-ins & keys list doesn't open it.
                    match creation.and_then(|creation| creation.connect) {
                        Some(need) => self.kept_keys.push(need),
                        None => self.turn = Some(Turn::Added(created.id)),
                    }
                    return Some(self.reread_list());
                }
                // An answer that can't be read leaves it unknown whether the
                // vault kept the key, as a lost one does.
                Err(Failure::Unreadable) => {
                    crate::log_line!("vault key creation: unreadable answer");
                    creation.phase = Phase::Lost(LOST.into());
                    return None;
                }
                Err(Failure::Refused(refusal)) => refusal,
            },
        };
        crate::log_line!("vault key creation refused: {refusal:?}");
        creation.kept = None;
        match (creation.form, refusal) {
            (KeyForm::Plain, Refusal::GatewayName) => {
                creation.form = KeyForm::Gateway;
                creation.phase = Phase::Refused {
                    field: None,
                    words: gateway::GATEWAY_NAME_NOTE.into(),
                };
                self.turn = Some(Turn::ToGateway);
            }
            (KeyForm::Plain, Refusal::CatalogProvider { login_id }) => {
                self.create = None;
                self.turn = Some(Turn::ToSignIn(login_id));
            }
            (KeyForm::Fields, refusal) => {
                let labels = &creation.labels;
                let words = gateway::fields_refusal_words(&refusal, |name| {
                    labels
                        .iter()
                        .find(|(field, _)| field == name)
                        .map(|(_, label)| label.clone())
                });
                creation.refused_name = match &refusal {
                    Refusal::InvalidField(name) => Some(name.clone()),
                    _ => None,
                };
                creation.phase = Phase::Refused { field: None, words };
            }
            (form, refusal) => {
                creation.phase = Phase::Refused {
                    field: refused_field(&refusal, form, creation.kind, &creation.label),
                    words: refusal_words(&refusal, form),
                };
            }
        }
        None
    }

    /// The list has to come from after the save. A name can be reused, so
    /// even a local key under the right name needs the receipt's version.
    pub(super) fn check_local_creation(&mut self, fresh: bool) {
        let Some(Phase::Checking(created)) = self.creation().map(|c| &c.phase) else {
            return;
        };
        let mut rows = self
            .rows()
            .unwrap_or_default()
            .iter()
            .filter(|row| row.id == created.id);
        let verified = fresh
            && rows.next().is_some_and(|row| {
                row.incarnation == created.incarnation
                    && row.this_computer_only
                    && row.sync.is_none()
                    && row.sync_conflict.is_none()
            })
            && rows.next().is_none();
        if verified {
            self.turn = Some(Turn::Added(created.id.clone()));
            self.create = None;
        } else if let Some(creation) = self.create.as_mut() {
            creation.phase = Phase::Unconfirmed;
        }
    }

    /// Whether the vault kept the key an install card's form sent for
    /// `provider` under `connect_ref`, so the card closes the form.
    pub fn key_kept(&self, provider: &str, connect_ref: &str) -> bool {
        self.kept_keys
            .iter()
            .any(|(kept, reference)| kept == provider && reference == connect_ref)
    }

    /// The card closed its form once it saw the key kept.
    pub fn forget_kept_key(&mut self, provider: &str, connect_ref: &str) {
        self.kept_keys
            .retain(|(kept, reference)| !(kept == provider && reference == connect_ref));
    }

    /// `owner` closed its form. A write on its way is not cancelled; its
    /// answer, if it comes, is no longer shown, and the list shows the key
    /// if the vault kept it. A write another form made stays as it is.
    pub fn drop_creation_of(&mut self, owner: Owner<'_>) {
        if self.creation_of(owner).is_some() {
            self.drop_creation();
        }
    }

    fn drop_creation(&mut self) {
        self.create = None;
        self.turn = None;
    }

    /// The route went away with a write on its way: its answer can't come.
    pub(super) fn lose_create(&mut self) {
        self.check_local_creation(false);
        if let Some(creation) = &mut self.create
            && creation.sending()
        {
            creation.phase = Phase::Lost(LOST.into());
        }
    }

    pub(super) fn forget_create(&mut self) {
        self.drop_creation();
    }
}

pub(super) const LOST: &str =
    "The vault didn’t answer, so it may not have saved the key. Try again sends the same request.";
/// [`LOST`] where nothing can be tried again.
pub(super) const UNSURE: &str = "The vault didn’t answer, so it may not have saved the key.";

#[cfg(test)]
mod add_key_tests;
#[cfg(test)]
mod tests;
