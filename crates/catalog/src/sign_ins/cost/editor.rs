mod choice;
pub mod face;

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use subc_protocol::RouteTarget;

use super::identity::{Identity, base_key};
use super::{ConnectionGeneration, Coordinator, DispatchTicket, InventorySequence, Snapshot};
use crate::gate::Operation;
use crate::wire::catalog::charge_units::{Lookup, provider_request};
use crate::wire::connectors::Connector;
use crate::wire::connectors::cost::{InvalidEdit, Setting, Unit, edit_request};
use crate::wire::{Op, Request};
pub use choice::{AllowanceInput, Choice, Proposal, ProposalRefusal};

/// A caller-assigned window id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner(pub u64);

#[derive(Clone, Debug)]
pub struct OpeningToken {
    issuer: Arc<()>,
    serial: u64,
}

impl PartialEq for OpeningToken {
    fn eq(&self, other: &Self) -> bool {
        self.serial == other.serial && Arc::ptr_eq(&self.issuer, &other.issuer)
    }
}

impl Eq for OpeningToken {}

#[derive(Debug)]
#[must_use]
pub struct OpeningCreated {
    pub token: OpeningToken,
    pub lookup: Option<LookupTicket>,
}

pub struct LookupTicket {
    opening: OpeningToken,
    serial: u64,
    provider_id: String,
    request: Request,
}

impl fmt::Debug for LookupTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LookupTicket").finish_non_exhaustive()
    }
}

impl LookupTicket {
    pub fn provider_id(&self) -> &str {
        &self.provider_id
    }

    pub fn request(&self) -> &Request {
        &self.request
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReviewToken {
    opening: OpeningToken,
    serial: u64,
    edit_revision: u64,
}

/// An unsent edit. Preparing does not give the caller permission to send it.
#[must_use]
pub struct Prepared {
    review: ReviewToken,
    setting: Setting,
    request: Request,
}

impl fmt::Debug for Prepared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Prepared").finish_non_exhaustive()
    }
}

/// The kind of the operation a press on the cost dialog's Save authorises.
pub const SAVE_COST: &str = "admin.set_charge_basis";

impl Prepared {
    /// What the press that saves this edit authorises at the input gate:
    /// exactly this request, named by a digest of its body. The body holds
    /// the key's id, its saving and the allowance; naming it by digest keeps
    /// all three out of the gate and out of anything that logs what the gate
    /// was asked to authorise.
    pub fn operation(&self) -> Operation {
        use sha2::Digest as _;

        Operation {
            kind: SAVE_COST,
            target: hex::encode(sha2::Sha256::digest(&self.request.2)),
            choice: String::new(),
        }
    }
}

#[derive(Debug)]
pub struct EditorView<'a> {
    pub seed_sequence: InventorySequence,
    pub choice: &'a Choice,
    pub offered_units: &'a [Unit],
    pub proposal: Proposal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditRefusal {
    StaleSnapshot,
    IneligibleSubject,
    EndedOpening,
    WrongOwner,
    ExpiredReview,
    AlreadyPrepared,
    FlightInProgress,
    FreshInventoryRequired,
    Proposal(ProposalRefusal),
    Wire(InvalidEdit),
}

#[derive(Default)]
pub(super) struct Editor {
    openings: BTreeMap<u64, Opening>,
    issuer: Arc<()>,
    last_serial: u64,
    /// Whether Model Catalog has withdrawn its list of models and prices.
    withdrawn: bool,
    /// The last serial given out before `withdrawn` last changed. A lookup
    /// with a later one was asked of the list as it is now.
    turned_at: u64,
}

struct Opening {
    owner: Owner,
    generation: ConnectionGeneration,
    seed_sequence: InventorySequence,
    shown: Connector,
    identity: Identity,
    seed: Choice,
    choice: Choice,
    units: Vec<Unit>,
    latest_lookup: Option<u64>,
    edit_revision: u64,
    review: Option<Review>,
}

struct Review {
    serial: u64,
    prepared: bool,
}

impl Editor {
    pub(super) fn accept_inventory(&mut self, rows: &[Connector]) {
        self.openings.retain(|_, opening| opening.matches(rows));
    }

    pub(super) fn retire(&mut self) {
        self.openings.clear();
    }

    pub(super) fn end_openings(&mut self, key: &str) -> Vec<OpeningToken> {
        let mut ended = Vec::new();
        self.openings.retain(|&serial, opening| {
            if opening.shown.id != key {
                return true;
            }
            ended.push(OpeningToken {
                issuer: self.issuer.clone(),
                serial,
            });
            false
        });
        ended
    }

    fn retire_reviews(&mut self, key: &str) {
        for opening in self.openings.values_mut().filter(|o| o.shown.id == key) {
            opening.review = None;
        }
    }

    fn serial(&mut self) -> u64 {
        self.last_serial = self
            .last_serial
            .checked_add(1)
            .expect("editor serials exhausted");
        self.last_serial
    }

    fn opening(&self, owner: Owner, token: &OpeningToken) -> Result<&Opening, EditRefusal> {
        let opening = self
            .openings
            .get(&token.serial)
            .filter(|_| Arc::ptr_eq(&token.issuer, &self.issuer))
            .ok_or(EditRefusal::EndedOpening)?;
        if opening.owner != owner {
            return Err(EditRefusal::WrongOwner);
        }
        Ok(opening)
    }

    fn issue_lookup(&mut self, token: &OpeningToken) -> Option<LookupTicket> {
        let shown = &self.openings.get(&token.serial)?.shown;
        let request = provider_request(shown)?;
        let provider_id = shown.fusiform_provider_id.clone()?;
        let serial = self.serial();
        self.openings.get_mut(&token.serial)?.latest_lookup = Some(serial);
        Some(LookupTicket {
            opening: token.clone(),
            serial,
            provider_id,
            request,
        })
    }
}

fn edit_seed<'a>(rows: &'a [Connector], key: &str) -> Option<(&'a Connector, Choice)> {
    let row = base_key(rows, key)?;
    if row.sync.is_some() {
        return None;
    }
    Some((row, Choice::seed(&row.cost)?))
}

impl Opening {
    /// Lets go of the units the catalog's rates gave. US dollars need no
    /// rate. While the list is withdrawn a saved allowance also keeps its own
    /// unit, so that its amount can still be changed.
    fn forget_units(&mut self, withdrawn: bool) {
        self.units = vec![Unit::Usd];
        if withdrawn {
            let saved = self.seed.unit().filter(|unit| *unit != Unit::Usd);
            self.units.extend(saved);
        }
    }

    fn matches(&self, rows: &[Connector]) -> bool {
        // Matching every fact keeps the same saved version of the key and the
        // same cost settings the opening used for its initial choice.
        base_key(rows, &self.shown.id)
            .is_some_and(|row| row.sync.is_none() && Identity::of(row) == self.identity)
    }

    fn setting(&self) -> Result<Setting, ProposalRefusal> {
        self.choice.evaluate(&self.seed, &self.units)
    }

    fn reviewed(&self, token: &ReviewToken) -> Result<(&Review, Setting), EditRefusal> {
        let review = self
            .review
            .as_ref()
            .filter(|review| {
                review.serial == token.serial && self.edit_revision == token.edit_revision
            })
            .ok_or(EditRefusal::ExpiredReview)?;
        Ok((review, self.setting().map_err(EditRefusal::Proposal)?))
    }
}

impl Coordinator {
    /// The checks [`Coordinator::open`] makes before it opens anything: the
    /// snapshot is the accepted inventory, no barrier waits on the key, and
    /// the key is one local, unsynced API key the wire builder accepts.
    fn editable<'a>(
        &self,
        snapshot: Snapshot<'a>,
        key: &str,
    ) -> Result<(&'a Connector, Choice), EditRefusal> {
        self.require_snapshot(snapshot)?;
        self.dispatches.require_unbarred(key)?;
        let (row, seed) = edit_seed(snapshot.rows, key).ok_or(EditRefusal::IneligibleSubject)?;
        // Check the saved key's version fingerprint with the wire builder, not
        // a second validator. The checks above already used the full inventory.
        edit_request(row, std::slice::from_ref(row), None, None).map_err(EditRefusal::Wire)?;
        Ok((row, seed))
    }

    /// Whether [`Coordinator::open`] would open an editor for `key` now. It
    /// changes nothing and issues nothing, so a draw may ask it.
    pub fn can_open(&self, snapshot: Snapshot<'_>, key: &str) -> bool {
        self.editable(snapshot, key).is_ok()
    }

    pub fn open(
        &mut self,
        owner: Owner,
        snapshot: Snapshot<'_>,
        key: &str,
    ) -> Result<OpeningCreated, EditRefusal> {
        let (row, seed) = self.editable(snapshot, key)?;
        let token = OpeningToken {
            issuer: self.editor.issuer.clone(),
            serial: self.editor.serial(),
        };
        let mut opening = Opening {
            owner,
            generation: snapshot.generation,
            seed_sequence: snapshot.sequence,
            shown: row.clone(),
            identity: Identity::of(row),
            choice: seed.clone(),
            seed,
            units: Vec::new(),
            latest_lookup: None,
            edit_revision: 0,
            review: None,
        };
        opening.forget_units(self.editor.withdrawn);
        self.editor.openings.insert(token.serial, opening);
        let lookup = self.editor.issue_lookup(&token);
        Ok(OpeningCreated { token, lookup })
    }

    pub fn close(&mut self, owner: Owner, token: &OpeningToken) -> Result<(), EditRefusal> {
        self.editor.opening(owner, token)?;
        self.editor.openings.remove(&token.serial);
        Ok(())
    }

    pub fn editor(
        &self,
        owner: Owner,
        token: &OpeningToken,
    ) -> Result<EditorView<'_>, EditRefusal> {
        let opening = self.editor.opening(owner, token)?;
        Ok(EditorView {
            seed_sequence: opening.seed_sequence,
            choice: &opening.choice,
            offered_units: &opening.units,
            proposal: match opening.setting() {
                Ok(setting) => Proposal::Changed {
                    removes_previous_allowance: opening.seed.has_allowance()
                        && setting.allowance.is_none(),
                },
                Err(reason) => Proposal::Blocked(reason),
            },
        })
    }

    pub fn set_choice(
        &mut self,
        owner: Owner,
        token: &OpeningToken,
        choice: Choice,
    ) -> Result<(), EditRefusal> {
        if self.editor.opening(owner, token)?.choice != choice {
            let opening = self
                .editor
                .openings
                .get_mut(&token.serial)
                .expect("live opening");
            opening.edit_revision = opening
                .edit_revision
                .checked_add(1)
                .expect("edit revisions exhausted");
            opening.choice = choice;
        }
        Ok(())
    }

    pub fn refresh_units(
        &mut self,
        owner: Owner,
        opening: &OpeningToken,
        snapshot: Snapshot<'_>,
    ) -> Result<Option<LookupTicket>, EditRefusal> {
        self.require_snapshot(snapshot)?;
        self.opening_at_snapshot(owner, opening, snapshot)?;
        Ok(self.editor.issue_lookup(opening))
    }

    /// Accept only the latest ticket for a live opening. The caller must decode
    /// the reply using the provider id on that ticket.
    pub fn complete_units(&mut self, ticket: &LookupTicket, lookup: Lookup) -> bool {
        if !Arc::ptr_eq(&ticket.opening.issuer, &self.editor.issuer) {
            return false;
        }
        let Some(opening) = self.editor.openings.get_mut(&ticket.opening.serial) else {
            return false;
        };
        if opening.latest_lookup != Some(ticket.serial) {
            return false;
        }
        opening.latest_lookup = None;
        opening.forget_units(self.editor.withdrawn);
        if let Lookup::Rates(units) = lookup {
            opening
                .units
                .extend(units.into_iter().filter(|unit| *unit != Unit::Usd));
        }
        true
    }

    /// Takes in whether Model Catalog has withdrawn its list of models and
    /// prices, and says whether that changed. A withdrawal lets go of every
    /// unit the list gave and of every lookup still asking it for more. The
    /// caller asks again ([`Coordinator::refresh_units`]) once it is over.
    pub fn set_model_list_withdrawn(&mut self, withdrawn: bool) -> bool {
        let editor = &mut self.editor;
        if editor.withdrawn == withdrawn {
            return false;
        }
        editor.withdrawn = withdrawn;
        editor.turned_at = editor.last_serial;
        if withdrawn {
            for opening in editor.openings.values_mut() {
                opening.latest_lookup = None;
                opening.forget_units(true);
            }
        }
        true
    }

    /// Whether the lookup was asked after the model list was last withdrawn
    /// or trusted again, so that its reply says how the list stands now, even
    /// when the dialog that asked has closed.
    pub fn asks_the_current_list(&self, ticket: &LookupTicket) -> bool {
        Arc::ptr_eq(&ticket.opening.issuer, &self.editor.issuer)
            && ticket.serial > self.editor.turned_at
    }

    /// The unit an unsaved allowance in `unit` is counted in now. While the
    /// model list is withdrawn a unit picked from it goes back to the saved
    /// allowance's, or to US dollars. The amount typed for the other unit
    /// means nothing in this one, so the caller empties it.
    pub fn kept_unit(&self, owner: Owner, token: &OpeningToken, unit: Unit) -> Unit {
        match self.editor.opening(owner, token) {
            Ok(opening) if self.editor.withdrawn && !opening.units.contains(&unit) => {
                opening.seed.unit().unwrap_or(Unit::Usd)
            }
            _ => unit,
        }
    }

    pub fn review(
        &mut self,
        owner: Owner,
        opening: &OpeningToken,
    ) -> Result<ReviewToken, EditRefusal> {
        self.editor
            .opening(owner, opening)?
            .setting()
            .map_err(EditRefusal::Proposal)?;
        let serial = self.editor.serial();
        let state = self
            .editor
            .openings
            .get_mut(&opening.serial)
            .expect("live opening");
        state.review = Some(Review {
            serial,
            prepared: false,
        });
        Ok(ReviewToken {
            opening: opening.clone(),
            serial,
            edit_revision: state.edit_revision,
        })
    }

    pub fn prepare(
        &mut self,
        owner: Owner,
        token: &ReviewToken,
        snapshot: Snapshot<'_>,
    ) -> Result<Prepared, EditRefusal> {
        self.require_snapshot(snapshot)?;
        let opening = self.opening_at_snapshot(owner, &token.opening, snapshot)?;
        self.dispatches.require_unbarred(&opening.shown.id)?;
        let (review, setting) = opening.reviewed(token)?;
        if review.prepared {
            return Err(EditRefusal::AlreadyPrepared);
        }
        let request = edit_request(
            &opening.shown,
            snapshot.rows,
            setting.basis,
            setting.allowance.as_ref(),
        )
        .map_err(EditRefusal::Wire)?;
        self.editor
            .openings
            .get_mut(&token.opening.serial)
            .and_then(|opening| opening.review.as_mut())
            .expect("live review")
            .prepared = true;
        Ok(Prepared {
            review: ReviewToken {
                opening: token.opening.clone(),
                ..*token
            },
            setting,
            request,
        })
    }

    /// Check that the prepared edit still matches the live review and unit
    /// offers, without consuming it or authorizing a send.
    pub fn prepared_is_current(&self, owner: Owner, prepared: &Prepared) -> bool {
        self.current_prepared_opening(owner, prepared).is_ok()
    }

    /// Present only after the input gate authorizes the window's press for
    /// this exact edit. A refusal consumes the prepared edit just as a
    /// successful admission does.
    pub fn admit(
        &mut self,
        owner: Owner,
        prepared: Prepared,
    ) -> Result<DispatchTicket, EditRefusal> {
        let key = self
            .current_prepared_opening(owner, &prepared)?
            .shown
            .id
            .clone();
        let ticket = self
            .dispatches
            .begin(key, prepared.setting, prepared.request)?;
        self.editor.retire_reviews(ticket.credential_key());
        Ok(ticket)
    }

    fn current_prepared_opening(
        &self,
        owner: Owner,
        prepared: &Prepared,
    ) -> Result<&Opening, EditRefusal> {
        let opening = self.editor.opening(owner, &prepared.review.opening)?;
        let (review, setting) = opening.reviewed(&prepared.review)?;
        if !review.prepared
            || setting != prepared.setting
            || !matches!(
                &prepared.request.0,
                RouteTarget::ManagementSurface { module_id }
                    if module_id == Op::VaultOperator.module()
            )
        {
            return Err(EditRefusal::ExpiredReview);
        }
        Ok(opening)
    }

    fn require_snapshot(&self, snapshot: Snapshot<'_>) -> Result<(), EditRefusal> {
        if !self.snapshot_is_current(snapshot) {
            return Err(EditRefusal::StaleSnapshot);
        }
        Ok(())
    }

    fn opening_at_snapshot(
        &self,
        owner: Owner,
        token: &OpeningToken,
        snapshot: Snapshot<'_>,
    ) -> Result<&Opening, EditRefusal> {
        let opening = self.editor.opening(owner, token)?;
        if opening.generation != snapshot.generation || !opening.matches(snapshot.rows) {
            return Err(EditRefusal::IneligibleSubject);
        }
        Ok(opening)
    }
}

#[cfg(test)]
mod tests;
