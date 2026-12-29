//! The chooser of a sign-in's or key's value, when the person's computers
//! saved different values under its name (see [`crate::sign_ins::versions`]).

use std::borrow::Cow;

use super::{Effect, Input, Reply, State, WriteBody, WriteId, WriteKind};
use crate::clock::Zone;
use crate::sign_ins::names::Names;
use crate::sign_ins::uses;
use crate::sign_ins::versions::{Answer, Chooser, Face, Noun, Refresh, Subject};
use crate::wire::connectors::{Connector, Kind};
use crate::wire::out_of_reach;
use crate::wire::sync::{self, Candidate, Item};

#[derive(Default)]
pub(super) struct Versions {
    /// The row the chooser is for, by its vault id, with the chooser.
    open: Option<(String, Chooser)>,
    /// The `sync.resolve` on its way, if one is, with the number of the
    /// opening that sent it. It outlives the chooser: closing the dialog
    /// and opening it again can't send another before this one is
    /// answered, and its answer goes to that opening alone.
    sending: Option<(WriteId, u64)>,
}

impl Versions {
    pub(super) fn is_passive(&self) -> bool {
        self.open.is_none() && self.sending.is_none()
    }
}

/// What the chooser of `row` is for: its name as the row shows it, with
/// its label, what it is, and the sections the list shows it under.
pub fn subject(row: &Connector, names: &Names) -> Subject {
    let shown = names.name(row);
    let name = match names.label(row) {
        Some(label) => format!("{shown} \u{b7} {label}"),
        None => shown.to_owned(),
    };
    Subject {
        id: sync::credential_id(&row.id),
        name,
        noun: match row.kind {
            Kind::Account => Noun::SignIn,
            Kind::ApiKey | Kind::Unknown => Noun::Key,
        },
        uses: uses::sections(row)
            .into_iter()
            .map(uses::Section::heading)
            .collect(),
    }
}

fn candidates(row: Option<&Connector>) -> Option<&[Candidate]> {
    row?.sync_conflict
        .as_ref()
        .map(|conflict| conflict.candidates.as_slice())
}

impl State {
    /// Opens the chooser for the row `id`, with nothing chosen. Opening
    /// sends nothing and asks nothing of the input gate. False when the
    /// row has no conflict or a chooser is already open. While an earlier
    /// opening's Keep waits for its answer, the new one can't choose or
    /// keep.
    pub fn open_versions(&mut self, id: &str) -> bool {
        if self.versions.open.is_some() {
            return false;
        }
        let Some(row) = self.row(id) else {
            return false;
        };
        let Some(mut chooser) = candidates(Some(row))
            .and_then(|candidates| Chooser::open(subject(row, &self.names), candidates))
        else {
            return false;
        };
        if self.versions.sending.is_some() {
            chooser.sent();
        }
        self.drop_confirmations();
        self.versions.open = Some((id.to_owned(), chooser));
        true
    }

    pub fn versions(&self) -> Option<&Chooser> {
        self.versions.open.as_ref().map(|(_, chooser)| chooser)
    }

    /// The vault id of the row whose chooser is open.
    pub fn versions_row(&self) -> Option<&str> {
        self.versions.open.as_ref().map(|(id, _)| id.as_str())
    }

    /// Closes the chooser. A Keep on its way stays on its way: its answer
    /// reads the list again and reaches no other chooser.
    pub fn close_versions(&mut self) -> bool {
        self.versions.open.take().is_some()
    }

    pub fn pick_version(
        &mut self,
        item: &Item,
        names: &dyn Fn(&str) -> Option<String>,
        zone: Zone,
    ) -> bool {
        self.versions
            .open
            .as_mut()
            .is_some_and(|(_, chooser)| chooser.pick(item, names, zone))
    }

    /// Keep's press, made on the chooser as `drawn` showed it: the one
    /// `sync.resolve` keeping the chosen value, sent only while the vault's
    /// list can be written to and still names the set the person chose
    /// among, while the chooser shows what was drawn, while no other Keep
    /// waits for its answer, and only once the gate allows it.
    pub fn keep_version(
        &mut self,
        names: &dyn Fn(&str) -> Option<String>,
        zone: Zone,
        drawn: &Face,
        input: Input<'_>,
    ) -> Option<Effect> {
        if !self.one_row_writable() || self.versions.sending.is_some() {
            return None;
        }
        let (id, _) = self.versions.open.as_ref()?;
        let now = candidates(self.row(id)).map(<[Candidate]>::to_vec);
        let (_, chooser) = self.versions.open.as_mut()?;
        let request = chooser.keep(now.as_deref(), names, zone, drawn, input)?;
        let serial = chooser.serial();
        let id = self.next_id();
        self.versions.sending = Some((id, serial));
        Some(Effect::Write {
            id,
            kind: WriteKind::Resolve,
            body: WriteBody::Plain(request),
        })
    }

    /// The vault's answer to Keep. The list is read again after every
    /// answer, and after none (a reply lost on the way): nothing is ever
    /// sent again on its own. The answer goes to the opening that sent it
    /// alone. Kept closes it; a refusal for a changed set resets its
    /// choice. Another opening, made while the answer was awaited, may
    /// choose and keep again, its choice untouched.
    pub fn resolve_reply(&mut self, id: WriteId, body: Reply<'_>) -> Option<Effect> {
        if !self.current(id.generation) || self.versions.sending.map(|(sent, _)| sent) != Some(id) {
            return None;
        }
        let (_, serial) = self.versions.sending.take()?;
        if let Some((_, chooser)) = self.versions.open.as_mut() {
            if chooser.serial() == serial {
                let answer = chooser
                    .reply(body.map_err(|error| Cow::Owned(out_of_reach("The vault", error))));
                if answer == Answer::Kept {
                    self.versions.open = None;
                }
            } else {
                chooser.release();
            }
        }
        Some(self.reread_list())
    }

    /// A new listing: the chooser follows the row's candidates, resetting
    /// the choice when their set changed and closing once there is nothing
    /// left to choose.
    pub(super) fn recheck_versions(&mut self) {
        let Some((id, _)) = &self.versions.open else {
            return;
        };
        let now = candidates(self.row(id)).map(<[Candidate]>::to_vec);
        if let Some((_, chooser)) = self.versions.open.as_mut()
            && chooser.refresh(now.as_deref()) == Refresh::Gone
        {
            self.versions.open = None;
        }
    }

    /// The route is gone: what was on its way can't be answered. The lists
    /// are read again once a route returns.
    pub(super) fn lose_versions(&mut self) {
        self.versions = Versions::default();
    }
}
