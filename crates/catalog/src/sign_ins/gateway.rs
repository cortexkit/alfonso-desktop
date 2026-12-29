//! The rules of the two forms that add a key the vault's catalog doesn't
//! sign in for: a company AI gateway or the person's own endpoint, and a key
//! for another service kept under a name. What a form needs before it can
//! send, the request a press authorises, which field a refusal points at,
//! and the words around them. The window draws the fields; nothing here
//! holds a key.

use std::borrow::Cow;

use serde::Serialize;

use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::connectors::{Connector, Scheme};
use crate::wire::login::GatewayChoices;
use crate::wire::login::create::{GatewayParams, Refusal, Rule, header};

pub const CHOICE: &str = "Your own gateway or endpoint";
pub const CHOICE_MODE: &str = "Address and key";
pub const PLAIN_CHOICE: &str = "A key for another service";
pub const PLAIN_CHOICE_MODE: &str = "Name and key";

pub const TITLE: &str = CHOICE;
pub const GATEWAY: &str = "Gateway";
pub const OTHER: &str = "Other";
pub const KEY_HEADER: &str = "Key header";
pub const KEY_SENT_AS: &str = "Key sent as";
pub const AS_IT_IS: &str = "As it is";
pub const AFTER_BEARER: &str = "After Bearer";
pub const ADDRESS: &str = "Address";
pub const MODELS: &str = "Models";
pub const NAME: &str = "Name";
pub const API_KEY: &str = "API key";
pub const HEADER: &str = "Header";
pub const HEADER_PLACEHOLDER: &str = "Name: value";
pub const ADD_HEADER: &str = "Add a header";
pub const ADDRESS_RULE: &str =
    "Use the API’s root address. It must use HTTPS, or HTTP on this computer.";
pub const ADD_GATEWAY: &str = "Add the gateway";

pub const PLAIN_TITLE: &str = PLAIN_CHOICE;
/// The line under the plain key's fields.
pub const PLAIN_NOTE: &str = "The vault keeps this key under the name you give it. Only a module given this key by name can read it.";
pub const SERVICE: &str = "Service";
pub const LABEL: &str = "Label";
pub const LABEL_PLACEHOLDER: &str = "Optional, such as work";
pub const ADD_KEY: &str = "Add the key";

pub const SENDING: &str = "Adding…";
pub const ROW_CHIP: &str = "Gateway";
/// The most fixed headers a gateway can have.
pub const MAX_HEADERS: usize = 8;

/// A field of either form, so a missing value or a refusal can point at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Gateway,
    KeyHeader,
    KeySent,
    Address,
    Models,
    Name,
    ApiKey,
    /// One fixed header row, by its place in the form.
    Header(usize),
    /// The fixed headers as a whole: the vault doesn't say which one.
    Headers,
    Service,
    Label,
}

/// Which of the forms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyForm {
    Gateway,
    Plain,
    /// An install card's key form, for a provider whose key is several
    /// values (`key.create`).
    Fields,
}

/// The form's Gateway choice: one of the gateways the vault names, which
/// says how the key is sent, or Other, where the person says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Named(usize),
    Other,
}

/// The names the Gateway picker shows, in the vault's order, with Other last.
pub fn kind_names(choices: &GatewayChoices) -> Vec<&str> {
    choices
        .kinds
        .iter()
        .map(|kind| kind.name.as_str())
        .chain([OTHER])
        .collect()
}

pub fn kind_at(choices: &GatewayChoices, at: usize) -> Kind {
    if at < choices.kinds.len() {
        Kind::Named(at)
    } else {
        Kind::Other
    }
}

/// The two ways Other can send the key, as the picker lists them.
pub const KEY_WAYS: [(Scheme, &str); 2] = [(Scheme::Raw, AS_IT_IS), (Scheme::Bearer, AFTER_BEARER)];

/// A vendor's display name from the vault's list, or its id when the list
/// doesn't name it.
pub fn vendor_name<'a>(choices: Option<&'a GatewayChoices>, id: &'a str) -> &'a str {
    choices
        .and_then(|choices| choices.vendors.iter().find(|vendor| vendor.id == id))
        .map_or(id, |vendor| vendor.name.as_str())
}

/// The gateway form's values that aren't secret, as typed or picked, and
/// whether the key and each fixed header row hold anything. Header rows are
/// read where they are typed, never copied.
pub struct GatewayDraft<'a> {
    pub kind: Kind,
    pub key_header: &'a str,
    pub key_sent: Scheme,
    pub address: &'a str,
    pub vendor: Option<&'a str>,
    pub name: &'a str,
    pub has_key: bool,
    pub headers: Vec<&'a str>,
}

/// A complete gateway form's settings, without the key or the fixed
/// headers' values: what a press on Add the gateway authorises.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub kind: Kind,
    pub vendor: String,
    pub name: String,
    pub base_url: String,
    pub auth_header: String,
    pub scheme: Scheme,
    pub header_names: Vec<String>,
}

impl GatewayDraft<'_> {
    /// The first field, top to bottom, that the form still needs, or the
    /// settings it would send. A blank header row stands for no header. The
    /// vault checks the rest, such as the address's form, and its refusal
    /// points at the field ([`refused_field`]).
    pub fn check(&self, choices: &GatewayChoices) -> Result<Checked, Field> {
        let (auth_header, scheme) = match self.kind {
            Kind::Named(at) => {
                let kind = choices.kinds.get(at).ok_or(Field::Gateway)?;
                (kind.auth_header.as_str(), kind.auth_scheme)
            }
            Kind::Other => {
                if self.key_header.trim().is_empty() {
                    return Err(Field::KeyHeader);
                }
                if self.key_sent.wire_name().is_none() {
                    return Err(Field::KeySent);
                }
                (self.key_header.trim(), self.key_sent)
            }
        };
        if self.address.trim().is_empty() {
            return Err(Field::Address);
        }
        let vendor = self
            .vendor
            .filter(|id| choices.vendors.iter().any(|vendor| vendor.id == *id))
            .ok_or(Field::Models)?;
        if self.name.trim().is_empty() {
            return Err(Field::Name);
        }
        if !self.has_key {
            return Err(Field::ApiKey);
        }
        let mut header_names: Vec<String> = Vec::new();
        for (at, row) in self.headers.iter().enumerate() {
            if row.trim().is_empty() {
                continue;
            }
            let (name, _) = header(row).ok_or(Field::Header(at))?;
            let name = name.to_ascii_lowercase();
            // Two rows for one header can't both be sent: the request holds
            // one value per name.
            if header_names.contains(&name) {
                return Err(Field::Header(at));
            }
            header_names.push(name);
        }
        if header_names.len() > MAX_HEADERS {
            return Err(Field::Headers);
        }
        header_names.sort();
        Ok(Checked {
            kind: self.kind,
            vendor: vendor.into(),
            name: self.name.trim().into(),
            base_url: self.address.trim().into(),
            auth_header: auth_header.to_ascii_lowercase(),
            scheme,
            header_names,
        })
    }
}

impl Checked {
    pub fn params(&self) -> GatewayParams<'_> {
        GatewayParams {
            vendor: &self.vendor,
            name: &self.name,
            base_url: &self.base_url,
            auth_header: &self.auth_header,
            scheme: self.scheme,
        }
    }

    /// The id the vault keeps the key under.
    pub fn credential_id(&self) -> String {
        format!("apikey:{}-gw-{}", self.vendor, self.name)
    }

    /// The write a press on Add the gateway authorises: these settings, for
    /// this id. The key and the headers' values are not part of it, so the
    /// authorisation never holds them.
    pub fn operation(&self) -> Operation {
        #[derive(Serialize)]
        struct Settings<'a> {
            base_url: &'a str,
            auth: Auth<'a>,
            header_names: &'a [String],
        }

        #[derive(Serialize)]
        struct Auth<'a> {
            header: &'a str,
            scheme: Option<&'static str>,
        }

        Operation {
            kind: Op::VaultGatewayCreate.name(),
            target: self.credential_id(),
            choice: serde_json::to_string(&Settings {
                base_url: &self.base_url,
                auth: Auth {
                    header: &self.auth_header,
                    scheme: self.scheme.wire_name(),
                },
                header_names: &self.header_names,
            })
            .expect("the settings encode"),
        }
    }
}

/// The plain key form's values that aren't secret.
pub struct PlainDraft<'a> {
    pub service: &'a str,
    pub label: &'a str,
    pub has_key: bool,
}

impl PlainDraft<'_> {
    /// The name the vault keeps the key under, `service` or `service:label`,
    /// or the first field still empty. The vault checks the name's form.
    pub fn check(&self) -> Result<String, Field> {
        let service = self.service.trim();
        if service.is_empty() {
            return Err(Field::Service);
        }
        if !self.has_key {
            return Err(Field::ApiKey);
        }
        let label = self.label.trim();
        Ok(if label.is_empty() {
            service.into()
        } else {
            format!("{service}:{label}")
        })
    }
}

/// The write a press on Add the key authorises: a key under this name.
pub fn plain_operation(name: &str) -> Operation {
    Operation {
        kind: Op::VaultApiKeyCreate.name(),
        target: format!("apikey:{name}"),
        choice: ADD_KEY.into(),
    }
}

/// The field a refusal points at, if any. `kind` is the Gateway choice the
/// refused gateway was sent with; a plain key's `label` is what was typed.
pub fn refused_field(refusal: &Refusal, form: KeyForm, kind: Kind, label: &str) -> Option<Field> {
    match (form, refusal) {
        (_, Refusal::EmptyKey) => Some(Field::ApiKey),
        (KeyForm::Gateway, Refusal::Setting(rule)) => match rule {
            // A named gateway's header and way are the vault's own, so only
            // Other's can be wrong; a named one points at the choice.
            Rule::Auth if kind == Kind::Other => Some(Field::KeyHeader),
            Rule::Auth => Some(Field::Gateway),
            Rule::BaseUrl | Rule::BaseUrlLength | Rule::BaseUrlPath => Some(Field::Address),
            Rule::CredentialId | Rule::ProviderId => Some(Field::Name),
            Rule::HeaderCount | Rule::HeaderName | Rule::HeaderValue => Some(Field::Headers),
            Rule::Unknown => None,
        },
        (KeyForm::Gateway, Refusal::Exists) => Some(Field::Name),
        (KeyForm::Plain, Refusal::Exists) => Some(if label.trim().is_empty() {
            Field::Service
        } else {
            Field::Label
        }),
        // The service and its label are one name to the vault. A label with a
        // space or a colon in it is the label's fault; anything else the
        // service's.
        (KeyForm::Plain, Refusal::InvalidName) => Some(
            if label
                .trim()
                .chars()
                .any(|ch| ch == ':' || ch.is_whitespace() || ch.is_control())
            {
                Field::Label
            } else {
                Field::Service
            },
        ),
        _ => None,
    }
}

/// The sentence under the form for a refusal. The vault's own message is
/// not shown: the app words each refusal so it says what to change.
pub fn refusal_words(refusal: &Refusal, form: KeyForm) -> Cow<'static, str> {
    match (form, refusal) {
        (_, Refusal::EmptyKey) => "Enter the API key.",
        (KeyForm::Gateway, Refusal::Setting(rule)) => match rule {
            Rule::Auth => {
                "The vault didn’t accept how the key is sent. A key header is a header name, such as x-api-key."
            }
            Rule::BaseUrl => {
                "The vault didn’t accept this address. It must use https, or http on this computer, with no user name, query or #."
            }
            Rule::BaseUrlLength => "The address is too long. It can be at most 512 characters.",
            Rule::BaseUrlPath => {
                "The address must be the API’s root, such as https://llm.acme.example/v1, not a path that ends in /messages."
            }
            Rule::CredentialId | Rule::ProviderId => {
                "The vault didn’t accept this name. Use lowercase letters, digits and hyphens, such as acme."
            }
            Rule::HeaderCount => "A gateway can have at most 8 fixed headers.",
            Rule::HeaderName => {
                "The vault didn’t accept a header’s name. It can’t be one the request already sends, such as authorization or cookie, or the key header."
            }
            Rule::HeaderValue => {
                "The vault didn’t accept a header’s value. Write it after the colon as plain text, at most 1,024 characters."
            }
            Rule::Unknown => "The vault didn’t accept these settings.",
        },
        (KeyForm::Gateway, Refusal::Exists) => {
            "The vault already has a gateway with this name for these models. Choose another name."
        }
        (KeyForm::Plain, Refusal::Exists) => {
            "The vault already has a key under this name. Add a label to tell them apart, such as acme-search:work."
        }
        (KeyForm::Plain, Refusal::InvalidName) => {
            "Write the service’s name without spaces, and the label without spaces or colons."
        }
        (_, Refusal::InvalidParams) => "The vault didn’t accept this request.",
        _ => "The vault refused this.",
    }
    .into()
}

/// Shown on the gateway form when a plain key's name turned out to be a
/// gateway's.
pub const GATEWAY_NAME_NOTE: &str =
    "This name belongs to a gateway, which needs an address. Fill in the rest here.";
/// Shown on the list of choices when the vault knows the service the plain
/// key was for.
pub const CATALOG_NOTE: &str = "The vault knows this service. Continue adds its key with the service’s own form, which checks it.";
/// Shown when the route refused the write before the vault read it.
pub const ROUTE_REFUSED: &str = "This computer didn’t let the app add a key.";

/// The write a press on an install card's Add key authorises: a key for
/// `provider`, connected under the card's reference.
pub fn fields_operation(provider: &str, connect_ref: &str) -> Operation {
    Operation {
        kind: Op::VaultKeyCreate.name(),
        target: format!("{provider}:{connect_ref}"),
        choice: "Add key".into(),
    }
}

/// The sentence under an install card's key form for a refusal of
/// `key.create`. `label_of` gives the vault's label for one of the
/// provider's field names, so a refused value is named as the form names it.
pub fn fields_refusal_words(
    refusal: &Refusal,
    label_of: impl Fn(&str) -> Option<String>,
) -> Cow<'static, str> {
    match refusal {
        Refusal::InvalidField(name) => match label_of(name) {
            Some(label) => format!("The vault didn’t accept the {label}. Check it and try again.")
                .into(),
            None => "The vault didn’t accept one of the values. Check them and try again.".into(),
        },
        Refusal::InvalidFields => {
            "The vault didn’t accept these fields. This version of Alfonso may not match the vault’s."
                .into()
        }
        Refusal::Exists => "The vault already has a key with this name. Type a different name.".into(),
        Refusal::WrongProviderMode => "The vault adds this service another way.".into(),
        Refusal::UnknownProvider => "The vault doesn’t know this service.".into(),
        Refusal::NotFound => "The vault can’t add this key from the app yet.".into(),
        Refusal::InvalidParams => "The vault didn’t accept this request.".into(),
        _ => "The vault refused this.".into(),
    }
}

/// The hint under the Models choice when no model of `vendor`, as the vault
/// names it, can be used through a gateway yet. The key can still be saved: it
/// starts to work once the model list has such models.
pub fn no_models_hint(vendor: &str) -> String {
    format!(
        "No model uses a gateway for {vendor} yet. You can save the key, but it has no effect until the model list supports it."
    )
}

/// The hint with the longest of the vendors' names. The form keeps that much
/// room for it whether or not it shows, so that the fields below stay where
/// they are when the answer comes and when another vendor is picked.
pub fn no_models_room(choices: &GatewayChoices) -> String {
    let longest = choices
        .vendors
        .iter()
        .map(|vendor| vendor.name.as_str())
        .max_by_key(|name| name.chars().count());
    no_models_hint(longest.unwrap_or_default())
}

/// The note on a gateway's row right after its key was saved, when the vault
/// says that no model of `vendor` can use it yet.
pub fn saved_without_models(vendor: &str) -> String {
    format!(
        "Saved. No model uses a gateway for {vendor} yet, so it has no effect until the model list supports it."
    )
}

/// The line under the Address rule, saying the gateway's models are picked
/// by hand.
pub fn models_note(name: &str, vendor: &str) -> String {
    let name = name.trim();
    let whose = if name.is_empty() {
        "the gateway’s".to_owned()
    } else {
        format!("{name}’s")
    };
    format!(
        "You can pick {whose} {vendor} models by hand. Routing won’t pick them automatically unless you allow it in Settings."
    )
}

/// A plain key's name that the vault said is a gateway's, as the gateway
/// form's Models and Name: `<vendor>-gw-<name>` with a vendor the vault
/// lists. Otherwise the whole service is the name.
pub fn gateway_from_service<'a>(
    service: &'a str,
    choices: &'a GatewayChoices,
) -> (Option<&'a str>, &'a str) {
    let service = service.trim();
    if let Some((vendor, name)) = service.split_once("-gw-")
        && let Some(vendor) = choices.vendors.iter().find(|known| known.id == vendor)
    {
        return (Some(vendor.id.as_str()), name);
    }
    (None, service)
}

/// What the row of a gateway says after its name: whose models it serves.
pub fn row_line(row: &Connector, choices: Option<&GatewayChoices>) -> Option<String> {
    let gateway = row.gateway.as_ref()?;
    Some(format!("{} models", vendor_name(choices, &gateway.vendor)))
}

/// A gateway's settings read back, as its opened row lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub address: String,
    pub key_sent: String,
    pub headers: String,
    pub models: String,
}

pub const ADDRESS_FACT: &str = "Address";
pub const KEY_SENT_FACT: &str = "Key sent";
pub const HEADERS_FACT: &str = "Fixed headers";
pub const MODELS_FACT: &str = "Models";

pub fn facts(row: &Connector, choices: Option<&GatewayChoices>) -> Option<Facts> {
    let gateway = row.gateway.as_ref()?;
    let header = &gateway.auth.header;
    Some(Facts {
        address: gateway.base_url.clone(),
        key_sent: match gateway.auth.scheme {
            Scheme::Bearer => format!("In {header}, after Bearer"),
            Scheme::Raw => format!("In {header}, as it is"),
            Scheme::Unknown => format!("In {header}"),
        },
        headers: if gateway.header_names.is_empty() {
            "None".into()
        } else {
            gateway.header_names.join(", ")
        },
        models: format!(
            "{}’s, picked by hand",
            vendor_name(choices, &gateway.vendor)
        ),
    })
}

#[cfg(test)]
mod tests;
