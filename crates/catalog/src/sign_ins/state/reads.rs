use std::collections::HashMap;
use std::time::Duration;

use serde_json::json;
use subc_client_rs::CallError;

use super::{Effect, Generation, State, WriteId};
use crate::panes::catalog::review::rescope;
use crate::sign_ins::{plans::PriceRead, words};
use crate::wire::catalog;
use crate::wire::connect;
use crate::wire::connections::sign_in_scopes;
use crate::wire::connectors::{
    self, Connector, HiddenLogin, Inventory, LostLogin, RefusalCode, ReplyError,
};
use crate::wire::login::{self, Provider};
use crate::wire::plans::{self, PriceList};
use crate::wire::{Op, REOPEN_AFTER, RETRY_AFTER, Request, out_of_reach, request};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadKind {
    List,
    Providers,
    Prices(String),
    ProviderName(String),
    /// What the vault says about these providers (`connect.describe`), whose
    /// keys automations wait for.
    FlowServices(Vec<String>),
    /// The ids in the vault's list (`connectors.list`), read once to suggest
    /// a free name in the form that adds an automation's key. The answer is
    /// used for nothing else and never touches the list [`ReadKind::List`]
    /// reads.
    KeyIds,
    /// The permissions the installed plugins of a service need together
    /// (`connections.sign_in_scopes`), for signing in again to it.
    NeededScopes(&'static str),
    /// Whether a company's AI gateway can serve any model of this vendor, by
    /// the vault's id, for the form that adds a gateway's key. Its answer
    /// says nothing about the rest of Model Catalog's list.
    GatewayModels(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub generation: Generation,
    pub kind: ReadKind,
    pub(super) sequence: u64,
}

impl Read {
    pub fn request(&self) -> Request {
        match &self.kind {
            ReadKind::List => request(Op::ConnectorsList, &json!({})),
            ReadKind::Providers => login::providers_request(),
            ReadKind::Prices(id) => plans::prices_request(id),
            ReadKind::ProviderName(id) => catalog::provider_request(id),
            ReadKind::FlowServices(providers) => {
                connect::describe_request(providers.iter().map(String::as_str), [])
                    .expect("a read names one provider to the vault's limit, each once")
            }
            ReadKind::KeyIds => request(Op::ConnectorsList, &json!({})),
            ReadKind::NeededScopes(provider) => sign_in_scopes::request(provider),
            ReadKind::GatewayModels(vendor) => catalog::gateway_request(vendor),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InventoryWatch {
    id: WriteId,
    after: Duration,
}

impl InventoryWatch {
    pub fn generation(self) -> Generation {
        self.id.generation
    }

    /// How long to wait before opening it: nothing for the first one of a
    /// visit. Once one that waited has opened, [`State::inventory_opened`]
    /// is told, which reads what it may have missed.
    pub fn after(self) -> Duration {
        self.after
    }

    pub fn request(self) -> Request {
        request(Op::ConnectorsWatch, &json!({}))
    }
}

#[derive(Default)]
pub(super) struct Reads {
    pub(super) quiet_list: Option<u64>,
    pub(super) opening_list: Option<u64>,
    list: Slot<Inventory>,
    list_good_generation: Option<Generation>,
    providers: Slot<login::Catalog>,
    fusiform: HashMap<String, Fusiform>,
    /// What the installed plugins need of each service whose saved sign-in
    /// can be made again with more permissions.
    needed_scopes: HashMap<&'static str, Slot<Vec<String>>>,
    gateway: GatewayModels,
    /// Whether Model Catalog has withdrawn its list of models and prices: it
    /// refused a read because it no longer trusts the list, and it has
    /// answered no read asked since.
    withdrawn: bool,
    /// The list the last price reply came from, by the id the catalog gives
    /// it.
    trust_id: Option<String>,
    catalog_name_revision: u64,
    pub(super) watch: Option<InventoryWatch>,
    /// The watch held took the place of one that ended, and hasn't opened yet.
    reopening: bool,
    /// How many watches in a row were opened again without one of them
    /// reporting a change, which sets how long the next one waits.
    watches_reopened: u32,
    /// How many changes the inventory watch has reported, so an install
    /// card asks the vault again what its needs' providers are once one does.
    notices: u64,
    visit: u64,
    unrecognised: bool,
    hide_rows: bool,
}

#[derive(Default)]
struct Fusiform {
    prices: Slot<PriceList>,
    name: Slot<Option<String>>,
    /// The list whose arrival last made these prices be read again. Once for
    /// each list, so two providers whose replies keep naming different lists
    /// can't go on asking for each other.
    repeated_for: Option<String>,
}

impl Fusiform {
    /// Whether the prices held come from another list than `latest`, the one
    /// the last price reply came from. A Model Catalog too old to name its
    /// lists gives prices that are never outdated.
    fn outdated(&self, latest: Option<&str>) -> bool {
        self.prices
            .value
            .as_ref()
            .and_then(|list| list.trust_id.as_deref())
            .zip(latest)
            .is_some_and(|(held, latest)| held != latest)
    }
}

/// What Model Catalog says about the vendor chosen in the open form for a
/// gateway's key.
#[derive(Default)]
struct GatewayModels {
    vendor: Option<String>,
    /// Whether no model of the vendor can be used through a gateway.
    none: Slot<bool>,
}

struct Slot<T> {
    value: Option<T>,
    /// The connection `value` was read on.
    read_on: Option<Generation>,
    failure: Option<String>,
    attempted: Option<Generation>,
    visit: u64,
    issued: u64,
    applied: u64,
    outcome: Outcome,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Outcome {
    #[default]
    Pending,
    Good,
    Failed,
    Unrecognised,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            value: None,
            read_on: None,
            failure: None,
            attempted: None,
            visit: 0,
            issued: 0,
            applied: 0,
            outcome: Outcome::Pending,
        }
    }
}

impl<T> Slot<T> {
    fn begin(&mut self, generation: Generation, visit: u64, kind: ReadKind) -> Effect {
        self.issued += 1;
        self.attempted = Some(generation);
        self.visit = visit;
        self.failure = None;
        Effect::Read(Read {
            generation,
            sequence: self.issued,
            kind,
        })
    }

    fn should_read(&self, generation: Generation, visit: u64) -> bool {
        self.attempted != Some(generation)
            || (self.visit != visit
                && self.applied == self.issued
                && self.outcome == Outcome::Failed)
    }

    fn accepts(&self, read: &Read) -> bool {
        read.sequence > self.applied && read.sequence <= self.issued
    }

    fn under_way(&self) -> bool {
        self.applied < self.issued
    }

    /// Takes back what was asked: a reply still on its way is not accepted,
    /// and the next chance to read asks again.
    fn retire(&mut self) {
        self.applied = self.issued;
        self.attempted = None;
        self.failure = None;
        self.outcome = Outcome::Pending;
    }

    fn apply(&mut self, read: &Read, result: Result<T, ReadFailure>) {
        self.applied = read.sequence;
        self.failure = None;
        self.outcome = match result {
            Ok(value) => {
                self.value = Some(value);
                self.read_on = Some(read.generation);
                Outcome::Good
            }
            Err(ReadFailure::Unrecognised) => Outcome::Unrecognised,
            Err(ReadFailure::Sentence(text)) => {
                self.failure = Some(text);
                Outcome::Failed
            }
        };
    }

    fn current_good(&self, generation: Generation) -> bool {
        self.attempted == Some(generation)
            && self.applied == self.issued
            && self.outcome == Outcome::Good
    }

    /// The last good answer of this connection, also while a newer read is
    /// on its way or has failed.
    fn last_good(&self, generation: Generation) -> Option<&T> {
        self.value
            .as_ref()
            .filter(|_| self.read_on == Some(generation))
    }
}

enum ReadFailure {
    Unrecognised,
    Sentence(String),
}

fn vault_failure(error: ReplyError) -> ReadFailure {
    match error {
        ReplyError::Refused {
            code: RefusalCode::NotFound,
            has_message: false,
        } => ReadFailure::Unrecognised,
        ReplyError::AllRowsUnreadable => ReadFailure::Sentence(words::UNREADABLE_LIST.into()),
        _ => malformed("The vault"),
    }
}

fn malformed(who: &str) -> ReadFailure {
    let who = crate::module_names::label(who);
    ReadFailure::Sentence(format!("{who} can’t be reached right now."))
}

fn decode<T>(
    body: Result<&[u8], &CallError>,
    who: &str,
    decoder: impl FnOnce(&[u8]) -> Result<T, ReadFailure>,
) -> Result<T, ReadFailure> {
    match body {
        Ok(body) => decoder(body),
        Err(error) => Err(ReadFailure::Sentence(out_of_reach(who, error))),
    }
}

/// A Model Catalog read about one provider. The catalog's `no_coverage`
/// refusal says it holds nothing under that provider, which answers the read
/// with `uncovered` (no name, no prices). Only a call that failed, or any
/// other refusal, gives the out-of-reach line.
fn decode_catalog<T>(
    body: Result<&[u8], &CallError>,
    uncovered: T,
    decoder: impl FnOnce(&[u8]) -> serde_json::Result<T>,
) -> Result<T, ReadFailure> {
    match body {
        Err(error) if catalog::no_coverage(error) => Ok(uncovered),
        body => decode(body, "fusiform", |bytes| {
            decoder(bytes).map_err(|_| malformed("fusiform"))
        }),
    }
}

/// The provider Model Catalog knows each listed row by.
fn listed_providers(list: &Slot<Inventory>) -> impl Iterator<Item = &String> {
    list.value
        .iter()
        .flat_map(|inventory| &inventory.rows)
        .filter_map(|row| row.fusiform_provider_id.as_ref())
}

/// The service of a saved sign-in that can be made again with more
/// permissions. Where the vault leaves the row's provider out, its id says
/// it: the service's own, alone or with a label after a colon.
fn service(row: &Connector) -> Option<&'static str> {
    rescope::PROVIDERS
        .into_iter()
        .find(|service| match row.provider.as_deref() {
            Some(provider) => provider == *service,
            None => row
                .id
                .strip_prefix("oauth:")
                .and_then(|id| id.strip_prefix(service))
                .is_some_and(|label| label.is_empty() || label.starts_with(':')),
        })
}

impl Reads {
    /// The number of the list read whose rows are shown, or zero before the
    /// first. Each answered read has a higher one.
    pub(super) fn list_number(&self) -> u64 {
        self.list.applied
    }

    /// The number of the last list read asked for, answered or not.
    pub(super) fn list_issued(&self) -> u64 {
        self.list.issued
    }
}

impl State {
    pub fn rows(&self) -> Option<&[Connector]> {
        Some(&self.inventory()?.rows)
    }

    pub fn lost_logins(&self) -> &[LostLogin] {
        self.inventory().map_or(&[], |list| &list.lost_logins)
    }

    pub(super) fn current_lost_login(&self, drawn: &LostLogin) -> bool {
        self.one_row_writable()
            && !drawn.id.trim().is_empty()
            && self.lost_logins().contains(drawn)
            && self.row(&drawn.id).is_none()
    }

    pub(super) fn forget_lost_login(&mut self, lost: &LostLogin) -> Option<Effect> {
        let list = &mut self.reads.list;
        if let Some(inventory) = &mut list.value {
            inventory.lost_logins.retain(|row| {
                row.id != lost.id
                    || row.home_computer != lost.home_computer
                    || row.lost_at_ms != lost.lost_at_ms
            });
        }
        // A read already in flight could put the dismissed row back.
        if list.under_way() {
            list.retire();
            Some(self.reread_list())
        } else {
            None
        }
    }

    pub fn hidden_logins(&self) -> &[HiddenLogin] {
        self.inventory().map_or(&[], |list| &list.hidden_logins)
    }

    fn inventory(&self) -> Option<&Inventory> {
        if self.reads.hide_rows {
            return None;
        }
        self.reads.list.value.as_ref()
    }

    /// The highest list sequence issued by this vault, or zero before the first read.
    pub fn highest_list_sequence(&self) -> u64 {
        self.reads.list.issued
    }

    /// The accepted good read's own sequence, generation and rows. They remain
    /// available while a newer list is pending, but not after a list failure or
    /// connection loss.
    pub fn latest_good_list(&self) -> Option<(u64, Generation, &[Connector])> {
        let list = &self.reads.list;
        let generation = self.reads.list_good_generation?;
        if !self.connected || generation != self.generation || list.outcome != Outcome::Good {
            return None;
        }
        Some((list.applied, generation, &list.value.as_ref()?.rows))
    }

    pub fn providers(&self) -> Option<&[Provider]> {
        self.reads
            .providers
            .value
            .as_ref()
            .map(|catalog| catalog.providers.as_slice())
    }

    /// The catalog's entries only while this link's read of it has answered
    /// and no newer read is pending or has failed. [`State::providers`]
    /// keeps the last catalog read in any case, which is not enough for a
    /// new sign-in's entry.
    pub(super) fn current_providers(&self) -> Option<&[Provider]> {
        self.reads
            .providers
            .current_good(self.generation)
            .then_some(())?;
        self.providers()
    }

    /// The entries of the last catalog read that answered on this
    /// connection. Unlike [`State::current_providers`], a newer read that is
    /// pending or failed leaves them standing.
    pub(super) fn link_providers(&self) -> Option<&[Provider]> {
        self.reads
            .providers
            .last_good(self.generation)
            .map(|catalog| catalog.providers.as_slice())
    }

    /// The catalog read a missing key in Flows needs, if any: the first on
    /// this connection, or, when `again`, a fresh one. While another place
    /// keeps the route open it reads the catalog itself, so only its failed
    /// read is repeated here.
    pub(super) fn flow_catalog_read(&mut self, again: bool) -> Option<Effect> {
        let slot = &self.reads.providers;
        let due = slot.attempted != Some(self.generation)
            || (again && (!self.open || slot.outcome == Outcome::Failed));
        due.then(|| {
            self.reads
                .providers
                .begin(self.generation, self.reads.visit, ReadKind::Providers)
        })
    }

    /// The gateway form's choices, once the vault's list has given them.
    /// Without a vendor to pick, a gateway can't be added.
    pub fn gateway_choices(&self) -> Option<&login::GatewayChoices> {
        self.reads
            .providers
            .value
            .as_ref()?
            .gateway
            .as_ref()
            .filter(|choices| !choices.vendors.is_empty())
    }

    pub fn unrecognised(&self) -> bool {
        self.reads.unrecognised
    }

    pub fn list_failure(&self) -> Option<&str> {
        self.reads.list.failure.as_deref()
    }

    pub fn providers_failure(&self) -> Option<&str> {
        self.reads.providers.failure.as_deref()
    }

    pub fn price_read(&self, provider: &str) -> PriceRead<'_> {
        if self.reads.withdrawn {
            return PriceRead {
                withdrawn: true,
                ..PriceRead::default()
            };
        }
        self.reads
            .fusiform
            .get(provider)
            .map_or_else(PriceRead::default, |entry| PriceRead {
                last_good: entry.prices.value.as_ref().map(|list| &list.plans[..]),
                failure: entry.prices.failure.as_deref(),
                confirmed: entry.prices.outcome == Outcome::Good
                    && !entry.outdated(self.reads.trust_id.as_deref()),
                withdrawn: false,
            })
    }

    /// Whether Model Catalog has withdrawn its list of models and prices.
    /// Nothing from it may be shown or used until it answers a read again.
    pub fn model_list_withdrawn(&self) -> bool {
        self.reads.withdrawn
    }

    pub fn catalog_name(&self, provider: &str) -> Option<&str> {
        self.reads
            .fusiform
            .get(provider)?
            .name
            .value
            .as_ref()?
            .as_deref()
    }

    /// Changes only when an accepted provider-name read changes a catalog name.
    pub fn catalog_name_revision(&self) -> u64 {
        self.reads.catalog_name_revision
    }

    pub fn catalog_failure(&self, provider: &str) -> Option<&str> {
        self.reads.fusiform.get(provider)?.name.failure.as_deref()
    }

    /// A notice or refusal invalidates dispatch until its list read succeeds.
    pub fn rows_writable(&self) -> bool {
        self.current(self.generation)
            && !self.unrecognised()
            && self.reads.list.current_good(self.generation)
    }

    /// An opening look can keep exact-row actions available. An operation
    /// over more than that row still needs a fully current list.
    pub(super) fn one_row_writable(&self) -> bool {
        self.rows_writable()
            || (self.current(self.generation)
                && !self.unrecognised()
                && self.reads.quiet_list == Some(self.reads.list.issued)
                && self.latest_good_list().is_some())
    }

    pub(super) fn open_reads(&mut self, quiet: bool) -> Vec<Effect> {
        if !self.current(self.generation) {
            return Vec::new();
        }
        self.reads.visit += 1;
        for entry in self.reads.fusiform.values_mut() {
            // An in-flight lookup had not failed when the Sign-ins & keys page opened.
            // Do not turn its later failure into a retry on an unrelated notice.
            if entry.prices.applied < entry.prices.issued {
                entry.prices.visit = self.reads.visit;
            }
            if entry.name.applied < entry.name.issued {
                entry.name.visit = self.reads.visit;
            }
        }
        let watch = InventoryWatch {
            id: self.next_id(),
            after: Duration::ZERO,
        };
        self.reads.watch = Some(watch);
        self.reads.reopening = false;
        self.reads.watches_reopened = 0;
        let mut effects = vec![Effect::WatchInventory(watch)];
        if self.reads.opening_list.is_none() {
            effects.push(if quiet {
                self.look_on_opening()
            } else {
                self.reread_list()
            });
        }
        effects.push(self.reads.providers.begin(
            self.generation,
            self.reads.visit,
            ReadKind::Providers,
        ));
        effects
    }

    pub fn inventory_notice(&mut self, watch: InventoryWatch, body: &[u8]) -> Option<Effect> {
        let fresh = self.current(watch.generation())
            && self.reads.watch == Some(watch)
            && connectors::decode_change(body).is_ok();
        fresh.then(|| {
            self.reads.notices += 1;
            self.reads.watches_reopened = 0;
            self.reread_list()
        })
    }

    /// The stream of `watch` ended, or could not be opened: the vault may be
    /// starting again, and the connection to it stays the same then. The
    /// watch is opened again, for as long as the page shows.
    pub fn inventory_ended(&mut self, watch: InventoryWatch) -> Option<Effect> {
        (self.reads.watch == Some(watch))
            .then(|| self.rewatch())
            .flatten()
    }

    /// Opens a new inventory watch in the place of the one held, after a
    /// second at first and after longer each time, up to the wait of a read
    /// that failed once.
    fn rewatch(&mut self) -> Option<Effect> {
        if !self.current(self.generation) {
            return None;
        }
        let after = (REOPEN_AFTER * (1 << self.reads.watches_reopened.min(5))).min(RETRY_AFTER);
        self.reads.watches_reopened += 1;
        let watch = InventoryWatch {
            id: self.next_id(),
            after,
        };
        self.reads.watch = Some(watch);
        self.reads.reopening = true;
        Some(Effect::WatchInventory(watch))
    }

    /// The watch that took the place of one that ended is open. What changed
    /// in between was reported to nobody, so the list is read again, and so
    /// are the services to sign in to where their last read failed.
    pub fn inventory_opened(&mut self, watch: InventoryWatch) -> Vec<Effect> {
        if !self.current(watch.generation())
            || self.reads.watch != Some(watch)
            || !std::mem::take(&mut self.reads.reopening)
        {
            return Vec::new();
        }
        self.reads.notices += 1;
        let mut effects = vec![self.reread_list()];
        if self.reads.providers.outcome == Outcome::Failed && !self.reads.providers.under_way() {
            effects.push(self.reads.providers.begin(
                self.generation,
                self.reads.visit,
                ReadKind::Providers,
            ));
        }
        effects
    }

    /// How many changes the inventory watch has reported since the app
    /// started.
    pub fn inventory_notices(&self) -> u64 {
        self.reads.notices
    }

    /// Reads the vault's list again, as an inventory notice does. A saved
    /// cost setting calls for one, since only the list says what the vault
    /// kept.
    pub fn reread_list(&mut self) -> Effect {
        self.reads.quiet_list = None;
        self.reads
            .list
            .begin(self.generation, self.reads.visit, ReadKind::List)
    }

    pub fn look_on_opening(&mut self) -> Effect {
        let quiet = self.one_row_writable();
        let read = self.reread_list();
        if quiet {
            self.reads.quiet_list = Some(self.reads.list.issued);
        }
        read
    }

    /// The closed list may be read, but this doesn't open the inventory
    /// watch or bring any of the route's open forms to life.
    pub fn read_before_opening(&mut self) -> Option<Effect> {
        if !self.connected || self.reads.opening_list.is_some() || self.open {
            return None;
        }
        let read = self.reread_list();
        self.reads.opening_list = Some(self.reads.list.issued);
        Some(read)
    }

    pub fn list_under_way(&self) -> bool {
        (self.open || self.reads.opening_list.is_some())
            && self.reads.list.attempted == Some(self.generation)
            && self.reads.list.under_way()
    }

    pub fn read_reply(&mut self, read: &Read, body: Result<&[u8], &CallError>) -> Vec<Effect> {
        self.read_reply_with_list_acceptance(read, body).0
    }

    /// Applies a reply and returns its effects and, for an accepted list only,
    /// that read's own sequence (even on failure). An ignored reply is never decoded.
    pub fn read_reply_with_list_acceptance(
        &mut self,
        read: &Read,
        body: Result<&[u8], &CallError>,
    ) -> (Vec<Effect>, Option<u64>) {
        if read.generation != self.generation || !self.connected {
            return (Vec::new(), None);
        }
        let effects = match &read.kind {
            ReadKind::List
                if (self.open || self.reads.opening_list == Some(read.sequence))
                    && self.reads.list.accepts(read) =>
            {
                let result = decode(body, "The vault", |bytes| {
                    connectors::decode_inventory(bytes).map_err(vault_failure)
                });
                let reads = &mut self.reads;
                if reads.opening_list == Some(read.sequence) {
                    reads.opening_list = None;
                }
                if reads.quiet_list == Some(read.sequence) {
                    reads.quiet_list = None;
                }
                reads.list.apply(read, result);
                let outcome = reads.list.outcome;
                if reads.list.issued == read.sequence {
                    self.check_local_creation(outcome == Outcome::Good);
                }
                let effects = match outcome {
                    Outcome::Unrecognised => {
                        self.reads.hide_rows = true;
                        self.enter_unrecognised();
                        Vec::new()
                    }
                    Outcome::Good => {
                        self.reads.list_good_generation = Some(read.generation);
                        self.reads.hide_rows = false;
                        self.recover_admission();
                        self.follow_copies();
                        self.recheck_confirmations();
                        self.recheck_account_question();
                        self.recheck_versions();
                        self.settle_moves(read.sequence);
                        if self.open {
                            self.provider_reads()
                        } else {
                            Vec::new()
                        }
                    }
                    // The next watch to open reads the list again.
                    Outcome::Failed if self.open && !self.reads.reopening => {
                        self.rewatch().into_iter().collect()
                    }
                    Outcome::Failed | Outcome::Pending => Vec::new(),
                };
                return (effects, Some(read.sequence));
            }
            ReadKind::Providers
                if (self.open || self.flows.wanted()) && self.reads.providers.accepts(read) =>
            {
                let result = decode(body, "The vault", |bytes| {
                    login::decode_catalog(bytes).map_err(vault_failure)
                });
                if let Ok(catalog) = &result {
                    for entry in &catalog.providers {
                        if entry.mode == login::ProviderMode::Unknown {
                            crate::log_line!("vault add entry mode: unknown");
                        }
                    }
                }
                self.reads.providers.apply(read, result);
                if self.reads.providers.outcome == Outcome::Unrecognised {
                    self.enter_unrecognised();
                } else {
                    self.recover_admission();
                }
                self.recheck_flow_key();
                Vec::new()
            }
            ReadKind::Prices(id) => self.prices_reply(read, id, body),
            ReadKind::ProviderName(id) => self.name_reply(read, id, body),
            ReadKind::FlowServices(_) | ReadKind::KeyIds => {
                self.flow_read_reply(read, body);
                Vec::new()
            }
            ReadKind::NeededScopes(provider) => {
                self.needed_scopes_reply(read, provider, body);
                Vec::new()
            }
            ReadKind::GatewayModels(vendor) => {
                self.gateway_models_reply(read, vendor, body);
                Vec::new()
            }
            _ => Vec::new(),
        };
        (effects, None)
    }

    fn prices_reply(
        &mut self,
        read: &Read,
        provider: &str,
        body: Result<&[u8], &CallError>,
    ) -> Vec<Effect> {
        let Some(entry) = self.reads.fusiform.get_mut(provider) else {
            return Vec::new();
        };
        if !entry.prices.accepts(read) {
            return Vec::new();
        }
        if body.is_err_and(plans::withdrawn) {
            entry.prices.retire();
            self.withdraw_model_list();
            return Vec::new();
        }
        let result = decode_catalog(body, PriceList::default(), plans::decode_list);
        let latest = result.as_ref().ok().map(|list| list.trust_id.clone());
        entry.prices.apply(read, result);
        self.recheck_confirmations();
        let Some(latest) = latest else {
            return Vec::new();
        };
        if latest.is_some() {
            self.reads.trust_id = latest;
        }
        self.model_list_answered()
    }

    fn name_reply(
        &mut self,
        read: &Read,
        provider: &str,
        body: Result<&[u8], &CallError>,
    ) -> Vec<Effect> {
        let Some(entry) = self.reads.fusiform.get_mut(provider) else {
            return Vec::new();
        };
        if !entry.name.accepts(read) {
            return Vec::new();
        }
        if body.is_err_and(plans::withdrawn) {
            entry.name.retire();
            self.withdraw_model_list();
            return Vec::new();
        }
        let result = decode_catalog(body, None, catalog::decode_provider_name);
        if let Ok(name) = &result
            && entry.name.value.as_ref().and_then(Option::as_ref) != name.as_ref()
        {
            self.reads.catalog_name_revision += 1;
        }
        let answered = result.is_ok();
        entry.name.apply(read, result);
        if answered {
            self.model_list_answered()
        } else {
            Vec::new()
        }
    }

    /// Lets go of every provider's prices, and of the plan being chosen from
    /// them. Reads still on their way were asked of the list just withdrawn,
    /// so no reply to one brings its prices back or says it is trusted again.
    ///
    /// The window calls this when Model Catalog refuses a read the window
    /// sent itself, such as the key cost dialog's. A refusal of a read this
    /// state asked for comes here through [`State::read_reply`].
    pub fn withdraw_model_list(&mut self) {
        if std::mem::replace(&mut self.reads.withdrawn, true) {
            return;
        }
        self.reads.trust_id = None;
        for entry in self.reads.fusiform.values_mut() {
            entry.prices.retire();
            entry.prices.value = None;
            if entry.name.under_way() {
                entry.name.retire();
            }
        }
        self.close_plan_picker();
    }

    /// Model Catalog answered a read, so it trusts its list. The first answer
    /// after a withdrawal reads what the withdrawal let go of; a price reply
    /// from a new list reads again the prices held from another.
    ///
    /// Public for the same reason as [`State::withdraw_model_list`].
    pub fn model_list_answered(&mut self) -> Vec<Effect> {
        let recovered = std::mem::take(&mut self.reads.withdrawn);
        if !self.current(self.generation) {
            // The page's next opening reads both.
            return Vec::new();
        }
        if recovered {
            return self.provider_reads();
        }
        let reads = &mut self.reads;
        let mut effects = Vec::new();
        for id in listed_providers(&reads.list) {
            let Some(entry) = reads.fusiform.get_mut(id) else {
                continue;
            };
            if entry.outdated(reads.trust_id.as_deref())
                && !entry.prices.under_way()
                && entry.repeated_for != reads.trust_id
            {
                entry.repeated_for = reads.trust_id.clone();
                effects.push(entry.prices.begin(
                    self.generation,
                    reads.visit,
                    ReadKind::Prices(id.clone()),
                ));
            }
        }
        effects
    }

    fn enter_unrecognised(&mut self) {
        self.reads.unrecognised = true;
        self.retire_session();
        self.recheck_flow_key();
        self.drop_confirmations();
    }

    /// A vault that answered as if it didn't know a read is taken to know
    /// them again once both reads are good. While only Flows needs the vault
    /// the list isn't read at all, so there a good catalog is enough.
    pub(super) fn recover_admission(&mut self) {
        if (!self.open || self.reads.list.current_good(self.generation))
            && self.reads.providers.current_good(self.generation)
        {
            self.reads.unrecognised = false;
        }
    }

    fn provider_reads(&mut self) -> Vec<Effect> {
        let reads = &mut self.reads;
        let mut effects = Vec::new();
        for id in listed_providers(&reads.list) {
            let entry = reads.fusiform.entry(id.clone()).or_default();
            let generation = self.generation;
            let visit = reads.visit;
            // A list that is withdrawn, or older than another provider's, is
            // asked for at every chance, not only once for each connection.
            let look_again = !entry.prices.under_way()
                && (reads.withdrawn || entry.outdated(reads.trust_id.as_deref()));
            if look_again || entry.prices.should_read(generation, visit) {
                effects.push(
                    entry
                        .prices
                        .begin(generation, visit, ReadKind::Prices(id.clone())),
                );
            }
            if entry.name.should_read(generation, visit) {
                effects.push(entry.name.begin(
                    generation,
                    visit,
                    ReadKind::ProviderName(id.clone()),
                ));
            }
        }
        effects.extend(self.needed_scopes_reads());
        effects
    }

    /// The reads of what the installed plugins need, one for each service
    /// with a listed sign-in that can ask for more. Asked with every list: a
    /// plugin may have been installed since the last one.
    fn needed_scopes_reads(&mut self) -> Vec<Effect> {
        let listed: Vec<&'static str> = rescope::PROVIDERS
            .into_iter()
            .filter(|provider| {
                self.reads
                    .list
                    .value
                    .iter()
                    .flat_map(|inventory| &inventory.rows)
                    .any(|row| service(row) == Some(*provider))
            })
            .collect();
        let (generation, visit) = (self.generation, self.reads.visit);
        listed
            .into_iter()
            .map(|provider| {
                self.reads.needed_scopes.entry(provider).or_default().begin(
                    generation,
                    visit,
                    ReadKind::NeededScopes(provider),
                )
            })
            .collect()
    }

    fn needed_scopes_reply(
        &mut self,
        read: &Read,
        provider: &'static str,
        body: Result<&[u8], &CallError>,
    ) {
        let Some(slot) = self
            .reads
            .needed_scopes
            .get_mut(provider)
            .filter(|slot| slot.accepts(read))
        else {
            return;
        };
        let result = decode(body, "plexus", |bytes| {
            sign_in_scopes::decode(provider, bytes).ok_or_else(|| malformed("plexus"))
        });
        if let Err(ReadFailure::Sentence(why)) = &result {
            crate::log_line!("sign-ins: what the plugins need of {provider}: {why}");
        }
        slot.apply(read, result);
    }

    /// Follows the vendor chosen in the open form for a gateway's key, by the
    /// vault's id, or None while no such form is open, and returns the read
    /// that is due. Each vendor chosen is asked about once, also when it was
    /// chosen before, and its answer stands until another one is chosen or the
    /// form closes. What a lost connection left without an answer is asked
    /// again on the next one.
    pub fn follow_gateway_vendor(&mut self, vendor: Option<&str>) -> Option<Effect> {
        let connected = self.current(self.generation);
        let gateway = &mut self.reads.gateway;
        if gateway.vendor.as_deref() != vendor {
            gateway.vendor = vendor.map(str::to_owned);
            // A reply still on its way is about the vendor chosen before.
            gateway.none.retire();
            gateway.none.value = None;
        }
        let due = connected
            && gateway.none.value.is_none()
            && gateway.none.attempted != Some(self.generation);
        let kind = ReadKind::GatewayModels(vendor.filter(|_| due)?.to_owned());
        Some(gateway.none.begin(self.generation, self.reads.visit, kind))
    }

    fn gateway_models_reply(&mut self, read: &Read, vendor: &str, body: Result<&[u8], &CallError>) {
        let slot = &mut self.reads.gateway.none;
        if !slot.accepts(read) {
            return;
        }
        let result = decode_catalog(body, true, |_| Ok(false));
        if let Err(ReadFailure::Sentence(why)) = &result {
            crate::log_line!("sign-ins: whether a gateway can serve {vendor}: {why}");
        }
        slot.apply(read, result);
    }

    /// Whether Model Catalog said that no model of `vendor` can be used
    /// through a gateway. False as well before it answered, when it couldn't
    /// say, and for any vendor but the one the open form has chosen.
    pub fn no_gateway_models(&self, vendor: &str) -> bool {
        let gateway = &self.reads.gateway;
        gateway.vendor.as_deref() == Some(vendor) && gateway.none.value == Some(true)
    }

    /// What signing in again to `row` asks for besides what it has: all that
    /// the installed plugins of its service need, with that service. The
    /// vault asks for them together with those the account already has, so
    /// naming one it has does no harm. None where nothing more is needed or
    /// the answer hasn't come; the sign-in then asks for what it had.
    pub(super) fn needed_scopes(&self, row: &Connector) -> Option<(&'static str, &[String])> {
        let provider = service(row)?;
        let scopes = self
            .reads
            .needed_scopes
            .get(provider)?
            .last_good(self.generation)?;
        (!scopes.is_empty()).then_some((provider, scopes.as_slice()))
    }
}

#[cfg(test)]
mod list_seam_tests {
    use super::*;

    fn read(effects: Vec<Effect>, kind: ReadKind) -> Read {
        effects
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Read(read) if read.kind == kind => Some(read),
                _ => None,
            })
            .expect("expected a read effect")
    }

    fn issue_list(vault: &mut State) -> Read {
        read(vec![vault.reread_list()], ReadKind::List)
    }

    fn list(incarnation: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({"result":{"rows":[{
            "id":"a", "incarnation":incarnation, "kind":"account", "name":"a",
            "status":{"state":"ok"}, "setup":[], "permissions":[],
            "fusiform_provider_id":"example"
        }]}}))
        .unwrap()
    }

    fn assert_good(vault: &State, sequence: u64, incarnation: &str) {
        let (applied, generation, rows) = vault.latest_good_list().expect("accepted good list");
        assert_eq!(applied, sequence);
        assert_eq!(generation, vault.generation());
        assert_eq!(rows[0].incarnation, incarnation);
        assert!(std::ptr::eq(rows, vault.rows().unwrap()));
    }

    #[test]
    fn list_acceptance_tracks_applied_sequence_not_latest_issued() {
        let mut vault = State::default();
        assert_eq!(vault.highest_list_sequence(), 0);
        assert!(vault.latest_good_list().is_none());
        vault.open();
        let first = read(vault.reconnect(), ReadKind::List);
        assert_eq!(vault.highest_list_sequence(), 1);
        assert!(vault.latest_good_list().is_none());
        assert_eq!(
            vault
                .read_reply_with_list_acceptance(&first, Ok(&list("a")))
                .1,
            Some(1)
        );

        let changed = issue_list(&mut vault);
        let restored = issue_list(&mut vault);
        assert_eq!(vault.highest_list_sequence(), 3);
        assert_good(&vault, 1, "a");
        assert_eq!(
            vault
                .read_reply_with_list_acceptance(&changed, Ok(&list("b")))
                .1,
            Some(2)
        );
        assert_good(&vault, 2, "b");
        assert_eq!(
            vault
                .read_reply_with_list_acceptance(&restored, Ok(&list("a")))
                .1,
            Some(3)
        );
        assert_good(&vault, 3, "a");

        let delayed = issue_list(&mut vault);
        let newest = issue_list(&mut vault);
        assert_eq!(
            vault
                .read_reply_with_list_acceptance(&newest, Ok(&list("c")))
                .1,
            Some(5)
        );
        assert_eq!(
            vault
                .read_reply_with_list_acceptance(&delayed, Ok(&list("b")))
                .1,
            None
        );
        assert_eq!(
            vault.read_reply_with_list_acceptance(&newest, Ok(b"bad")).1,
            None
        );
        assert_good(&vault, 5, "c");
    }

    #[test]
    fn accepted_failed_or_unrecognised_list_is_not_current_good_inventory() {
        let mut vault = State::default();
        vault.open();
        let refusal = br#"{"result":{"error":{"code":"not_found","class":"permanent"}}}"#;
        let unreadable = br#"{"result":{"rows":[false]}}"#;
        let lost = CallError::OutcomeUnknown("lost list reply".into());
        let mut good = read(vault.reconnect(), ReadKind::List);

        for (sequence, body) in [
            (2, Err(&lost)),
            (4, Ok(&unreadable[..])),
            (6, Ok(&refusal[..])),
        ] {
            assert_eq!(
                vault
                    .read_reply_with_list_acceptance(&good, Ok(&list("a")))
                    .1,
                Some(sequence - 1)
            );
            assert_good(&vault, sequence - 1, "a");
            let failure = issue_list(&mut vault);
            good = issue_list(&mut vault);
            assert_eq!(vault.highest_list_sequence(), sequence + 1);
            assert_eq!(
                vault.read_reply_with_list_acceptance(&failure, body).1,
                Some(sequence)
            );
            assert!(vault.latest_good_list().is_none());
            assert_eq!(vault.unrecognised(), sequence == 6);
            assert_eq!(vault.rows().is_none(), sequence == 6);
        }
    }

    #[test]
    fn catalog_revision_changes_only_when_an_accepted_name_changes() {
        let mut vault = State::default();
        vault.open();
        assert_eq!(vault.catalog_name_revision(), 0);
        let first = br#"{"result":{"models":{"one":{"provider.name":"Zinnia"}}}}"#;
        let changed = br#"{"result":{"models":{"one":{"provider.name":"Borage"}}}}"#;
        let absent = br#"{"result":{"models":{}}}"#;
        let mut previous = None;

        for (body, name, revision) in [
            (&absent[..], None, 0),
            (&first[..], Some("Zinnia"), 1),
            (&first[..], Some("Zinnia"), 1),
            (&changed[..], Some("Borage"), 2),
            (&b"invalid"[..], Some("Borage"), 2),
            (&absent[..], None, 3),
        ] {
            let before = vault.catalog_name_revision();
            let list_read = read(vault.reconnect(), ReadKind::List);
            let effects = vault.read_reply(&list_read, Ok(&list("a")));
            let name_read = read(effects, ReadKind::ProviderName("example".into()));
            if let Some(previous) = &previous {
                vault.read_reply(previous, Ok(changed));
            }
            assert_eq!(vault.catalog_name_revision(), before);
            assert_eq!(
                vault
                    .read_reply_with_list_acceptance(&name_read, Ok(body))
                    .1,
                None
            );
            assert_eq!(vault.catalog_name("example"), name);
            assert_eq!(vault.catalog_name_revision(), revision);
            previous = Some(name_read);
        }
    }
}
