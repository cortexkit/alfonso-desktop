//! Presentation and write eligibility for the local vault's agent secrets.

mod deposit;
pub mod edit;
pub mod fleet;
mod key_place;
pub mod there;
mod words;

use std::collections::HashMap;

use crate::gate::Operation;
use crate::wire::secrets::{
    self, Entry, Failure, Fleet, Grant, Listing, Put, PutRequest, PutValues, There,
};
use crate::wire::{Op, Request, vault_approval::Authority, vault_cards::home::Home};

use super::search::Query;
use super::state::Input;
use super::versions::{Answer, Chooser, Face, Noun, Refresh, Subject};

pub use deposit::{site_login, sudo_password};
pub use key_place::{KeyPlace, key_path, key_place};
pub use secrets::Kind;
pub use words::*;

#[derive(Default)]
pub struct State {
    pub home: HomeState,
    pub rows: Option<Vec<Entry>>,
    /// Whether the last list says that the vault would take a key for a port
    /// or an IP address.
    rule_ports: bool,
    /// The sudo passwords of the person's other computers.
    there: Vec<There>,
    /// What the last list said in fleet mode; none in forwarded mode.
    fleet: Option<Fleet>,
    /// The revokes of copies on other computers that this app sent and the
    /// vault took, by computer and grant id, until that computer reports the
    /// grant gone. A revoke started on another device is marked by the vault
    /// on the grant itself instead (`FleetGrant::removing`). A newer vault
    /// marks this app's own as well; the value says whether it did, because a
    /// mark that goes while the grant stays means that the removal failed.
    removing: HashMap<(String, String), bool>,
    pub list_error: Option<Failure>,
    /// The chooser of a secret's value, when the person's computers saved
    /// different values under its name.
    versions: Option<Chooser>,
    /// The opening whose Keep waits for the vault's answer, if one does.
    /// It outlives the chooser, so closing the dialog and opening it again
    /// can't send another before the answer.
    resolving: Option<u64>,
}

/// The module whose settings hold `SYNC_SETTING`: the Credential Vault.
pub const VAULT_MODULE: &str = "claustrum";
/// Where the vault's settings say whether secrets are copied to every
/// paired computer, as a JSON pointer into the settings in effect.
pub const SYNC_SETTING: &str = "/secrets_sync";

/// The `secrets_sync` value in the vault's settings in effect, given as a
/// JSON document. The vault's default is on, so a document without the
/// value means on. None when the document isn't a readable object, or the
/// value is not true or false.
pub fn sync_setting(effective: &[u8]) -> Option<bool> {
    let effective = serde_json::from_slice::<serde_json::Value>(effective).ok()?;
    if !effective.is_object() {
        return None;
    }
    match effective.pointer(SYNC_SETTING) {
        None => Some(true),
        Some(value) => value.as_bool(),
    }
}

#[derive(Default)]
pub enum HomeState {
    #[default]
    Looking,
    Local(Home),
    Elsewhere(Option<String>),
    Failed(Failure),
}

impl State {
    /// The page that shows this goes, or its connection: an open chooser of
    /// values goes, and no answer to a Keep comes any more. The list stays.
    pub fn leave(&mut self) {
        self.versions = None;
        self.resolving = None;
    }

    pub fn set_home(&mut self, home: Result<Home, Failure>) {
        self.home = match home {
            Ok(home) if home.proves(None) => HomeState::Local(home),
            Ok(home) => HomeState::Elsewhere(home.member().map(str::to_owned)),
            Err(error) => HomeState::Failed(error),
        };
        if !matches!(self.home, HomeState::Local(_)) {
            self.rows = None;
            self.there.clear();
            self.fleet = None;
            self.versions = None;
        }
        self.list_error = None;
    }

    pub fn set_list(&mut self, list: Result<Listing, Failure>) {
        if !matches!(self.home, HomeState::Local(_)) {
            return;
        }
        match list {
            Ok(list) => {
                self.rows = Some(list.secrets);
                self.rule_ports = list.rule_ports;
                self.there = list.there;
                self.fleet = list.fleet;
                self.forget_removed();
                self.list_error = None;
                self.recheck_versions();
            }
            Err(error) if self.change_home(&error) => {}
            Err(error) => self.list_error = Some(error),
        }
    }

    /// Whether a background read agrees with the saved-key listing already shown.
    pub fn shows_list(&self, list: &Listing) -> bool {
        self.list_error.is_none()
            && self.rows.as_ref() == Some(&list.secrets)
            && self.rule_ports == list.rule_ports
            && self.there == list.there
            && self.fleet == list.fleet
    }

    pub fn change_home(&mut self, failure: &Failure) -> bool {
        if let Failure::Refused {
            code,
            remedy_member,
            ..
        } = failure
            && code == "secret_home_elsewhere"
        {
            self.home = HomeState::Elsewhere(remedy_member.clone());
            self.rows = None;
            self.there.clear();
            self.fleet = None;
            self.list_error = None;
            self.versions = None;
            return true;
        }
        false
    }

    pub fn local(&self) -> Option<&Home> {
        match &self.home {
            HomeState::Local(home) => Some(home),
            _ => None,
        }
    }

    pub fn writable(&self) -> bool {
        self.local().is_some() && self.rows.is_some() && self.list_error.is_none()
    }

    /// Whether a key for a port or an IP address may be sent to the vault, by
    /// what its last list says.
    pub fn takes_ports(&self) -> bool {
        self.writable() && self.rule_ports
    }

    /// Whether a secret can be deleted here: the vault takes a delete only
    /// once the person has confirmed it on this computer.
    pub fn may_delete(&self) -> bool {
        self.writable() && self.local().is_some_and(|home| home.authority().confirms())
    }

    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.rows.as_ref()?.iter().find(|row| row.name == name)
    }

    fn same_entry(&self, entry: &Entry) -> bool {
        // A synced secret's values are part of what the person reviewed: a
        // value added or edited since makes it another secret to act on.
        self.entry(&entry.name).is_some_and(|current| {
            current.incarnation == entry.incarnation
                && current.kind == entry.kind
                && current.sync == entry.sync
                && current.sync_conflict == entry.sync_conflict
        })
    }

    pub fn put(
        &self,
        spec: &Put,
        values: impl FnOnce() -> PutValues,
        input: Input<'_>,
    ) -> Option<PutRequest> {
        (self.writable()
            && self.entry(&spec.name).is_none()
            && authorize(input, "admin.secret_put", &spec.name, &spec.choice()))
        .then(|| spec.request(values()))
    }

    pub fn revoke(
        &self,
        entry: &Entry,
        grant: &Grant,
        now_ms: i64,
        input: Input<'_>,
    ) -> Option<Request> {
        (self.writable()
            && self.same_entry(entry)
            && self.entry(&entry.name)?.grants.contains(grant)
            && grant_live(grant, now_ms)
            && authorize(
                input,
                "admin.secret_revoke_grant",
                &grant.grant_id,
                &entry.name,
            ))
        .then(|| secrets::revoke_request(&grant.grant_id))
    }

    /// The press that keeps the secret `entry` on this computer alone
    /// (`keep`), or lets it sync again, made on the secret as the page
    /// showed it: on a synced secret, the question's Keep only here;
    /// otherwise its own button. The one request to send, carrying a synced
    /// secret's listed values, while keys and secrets sync (`sync_on`), while
    /// the list can be written to and still shows the secret as it was,
    /// while its computers agree on its value, and once the gate allows it.
    pub fn set_this_computer_only(
        &self,
        entry: &Entry,
        keep: bool,
        sync_on: bool,
        input: Input<'_>,
    ) -> Option<Request> {
        use crate::sign_ins::this_computer_only::{self as mark, Change};
        let current = self.entry(&entry.name)?;
        let change = if keep { Change::Keep } else { Change::Share };
        (sync_on
            && may_share(entry)
            && self.writable()
            && self.same_entry(entry)
            && current.this_computer_only == entry.this_computer_only
            && entry.this_computer_only != keep
            && entry.kind != Kind::Unknown
            && entry.sync_conflict.is_none()
            && authorize(
                input,
                mark::SECRET_OP,
                &entry.name,
                mark::pressed_words(change, entry.sync.is_some()),
            ))
        .then(|| {
            mark::secret_request(
                &entry.name,
                keep,
                entry
                    .sync
                    .as_ref()
                    .and_then(crate::wire::sync::Synced::set)
                    .as_deref(),
            )
        })
    }

    pub fn delete_preview(&self, entry: &Entry, input: Input<'_>) -> Option<Request> {
        (self.may_delete()
            && entry.kind != Kind::Unknown
            // A secret whose computers disagree is deleted only once the
            // person has kept one of its values.
            && entry.sync_conflict.is_none()
            && self.same_entry(entry)
            && authorize(input, Op::VaultSecretDelete.name(), &entry.name, "prepare"))
        .then(|| secrets::delete_preview(&entry.name))
    }

    pub fn delete_commit(
        &self,
        entry: &Entry,
        statement: &secrets::DeleteStatement,
        now_ms: i64,
        input: Input<'_>,
    ) -> Result<Option<crate::wire::vault_cards::ApprovalRequest>, Failure> {
        if !self.may_delete() || !self.same_entry(entry) {
            return Ok(None);
        }
        let authority = self.local().map_or(&Authority::Unknown, Home::authority);
        let request = statement.commit(now_ms, authority)?;
        Ok(authorize(
            input,
            Op::VaultSecretDelete.name(),
            &entry.name,
            &entry.incarnation,
        )
        .then_some(request))
    }
}

/// What a secret's chooser is for.
pub fn versions_subject(entry: &Entry) -> Subject {
    Subject {
        id: crate::wire::sync::secret_id(&entry.name),
        name: entry.name.clone(),
        noun: Noun::Secret,
        uses: Vec::new(),
    }
}

fn candidates(entry: Option<&Entry>) -> Option<&[crate::wire::sync::Candidate]> {
    entry?
        .sync_conflict
        .as_ref()
        .map(|conflict| conflict.candidates.as_slice())
}

impl State {
    /// Opens the chooser for the secret `name`, with nothing chosen. It
    /// sends nothing and asks nothing of the input gate. While an earlier
    /// opening's Keep waits for its answer, the new one can't choose or
    /// keep.
    pub fn open_versions(&mut self, name: &str) -> bool {
        if self.versions.is_some() {
            return false;
        }
        let Some(entry) = self.entry(name) else {
            return false;
        };
        self.versions = candidates(Some(entry))
            .and_then(|candidates| Chooser::open(versions_subject(entry), candidates));
        if let Some(chooser) = self.versions.as_mut()
            && self.resolving.is_some()
        {
            chooser.sent();
        }
        self.versions.is_some()
    }

    pub fn versions(&self) -> Option<&Chooser> {
        self.versions.as_ref()
    }

    /// Closes the chooser. A Keep on its way stays on its way: its answer
    /// reads the list again and reaches no other chooser.
    pub fn close_versions(&mut self) -> bool {
        self.versions.take().is_some()
    }

    pub fn pick_version(
        &mut self,
        item: &crate::wire::sync::Item,
        names: &dyn Fn(&str) -> Option<String>,
        zone: crate::clock::Zone,
    ) -> bool {
        self.versions
            .as_mut()
            .is_some_and(|chooser| chooser.pick(item, names, zone))
    }

    /// Keep's press, made on the chooser as `drawn` showed it: the one
    /// `sync.resolve` to send, while the list can be written to and still
    /// names the set the person chose among, while the chooser shows what
    /// was drawn, while no other Keep waits for its answer, and once the
    /// gate allows it.
    pub fn keep_version(
        &mut self,
        names: &dyn Fn(&str) -> Option<String>,
        zone: crate::clock::Zone,
        drawn: &Face,
        input: Input<'_>,
    ) -> Option<Request> {
        if !self.writable() || self.resolving.is_some() {
            return None;
        }
        let name = &self.versions.as_ref()?.subject().name;
        let now = candidates(self.entry(name)).map(<[_]>::to_vec);
        let chooser = self.versions.as_mut()?;
        let request = chooser.keep(now.as_deref(), names, zone, drawn, input)?;
        self.resolving = Some(chooser.serial());
        Some(request)
    }

    /// The vault's answer to Keep, or none (a reply lost on the way). It
    /// goes to the opening that sent it alone: Kept closes it, and a
    /// refusal for a changed set resets its choice. Another opening, made
    /// while the answer was awaited, may choose and keep again, its choice
    /// untouched. True when the list is to be read again, which is after
    /// every answer to a Keep sent: nothing is ever sent again on its own.
    pub fn resolve_reply(&mut self, body: Result<&[u8], &Failure>) -> bool {
        let Some(serial) = self.resolving.take() else {
            return false;
        };
        if let Some(chooser) = self.versions.as_mut() {
            if chooser.serial() == serial {
                let answer = chooser.reply(body.map_err(|error| words::refusal(error).into()));
                if answer == Answer::Kept {
                    self.versions = None;
                }
            } else {
                chooser.release();
            }
        }
        true
    }

    fn recheck_versions(&mut self) {
        let Some(chooser) = &self.versions else {
            return;
        };
        let now = candidates(self.entry(&chooser.subject().name)).map(<[_]>::to_vec);
        if self
            .versions
            .as_mut()
            .is_some_and(|chooser| chooser.refresh(now.as_deref()) == Refresh::Gone)
        {
            self.versions = None;
        }
    }
}

fn authorize(input: Input<'_>, kind: &'static str, target: &str, choice: &str) -> bool {
    input
        .gate
        .press(
            &Operation {
                kind,
                target: target.into(),
                choice: choice.into(),
            },
            input.press,
            input.now,
        )
        .is_ok()
}

pub fn groups<'a>(rows: &'a [Entry], query: &str) -> Vec<(Kind, Vec<&'a Entry>)> {
    let query = Query::new(query);
    let mut groups = Vec::new();
    for kind in [
        Kind::AgentApiKey,
        Kind::SiteLogin,
        Kind::LocalProgram,
        Kind::Unknown,
    ] {
        let mut group = rows
            .iter()
            .filter(|row| row.kind == kind && matches(row, &query))
            .collect::<Vec<_>>();
        group.sort_by_cached_key(|row| {
            (
                row.state == secrets::SecretState::Corrupt,
                row.name.to_lowercase(),
            )
        });
        if !group.is_empty() {
            groups.push((kind, group));
        }
    }
    groups
}

fn finds_target(targets: &[secrets::UserTarget], query: &Query) -> bool {
    targets
        .iter()
        .any(|target| query.finds(&words::sudo_as_one(target)))
}

fn matches(row: &Entry, query: &Query) -> bool {
    let contains = |text: &str| query.finds(text);
    contains(&row.name)
        || row.origin.as_deref().is_some_and(contains)
        || row.key_rules().iter().any(|rule| contains(&rule.text()))
        || row.origins.iter().any(|origin| contains(origin))
        || row
            .flow_grants
            .iter()
            .any(|grant| contains(&grant.flow.flow_id))
        || (row.kind == Kind::LocalProgram && finds_target(&row.targets, query))
}

/// Whether the person can choose which of their computers keep `entry`. A
/// password that only another computer can use stays as it is.
pub fn may_share(entry: &Entry) -> bool {
    entry.unusable_reason != Some(secrets::Unusable::OtherComputer)
}

pub fn grant_live(grant: &Grant, now_ms: i64) -> bool {
    grant.expires_at_ms.is_none_or(|expires| expires > now_ms)
}

#[cfg(test)]
mod tests;
