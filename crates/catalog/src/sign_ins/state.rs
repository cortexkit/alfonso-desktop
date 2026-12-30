//! State and effects for the vault's sign-ins and keys. The window owns the
//! route and runs each returned effect once, on the generation that issued it.

mod actions;
mod at_home;
mod create;
mod flow_key;
mod moving;
mod reads;
mod sessions;
mod versions;

use std::borrow::Cow;
use std::collections::HashMap;
use std::time::Instant;

use crate::gate::{Gate, Press};
use crate::wire::Request;
use crate::wire::connectors::Connector;
use crate::wire::login::create::KeyRequest;
use crate::wire::sealed::LoginCompleteRequest;

use super::PageLink;
use super::names::{Names, Sources};
pub use actions::{Grant, GrantOrigin, RowKey, RowWrite};
pub use at_home::{Changes, CopyFace, HomeCall, HomeLink, Reach, buttons as home_buttons};
pub use create::{AddKey, Creation, Owner, Turn};
pub use flow_key::{FlowEnding, FlowKey, FlowKeyPress, FlowStep, NameSuggestion};
pub use moving::{Said as MoveSaid, Step as MoveStep};
pub use reads::{InventoryWatch, Read, ReadKind};
pub use sessions::{
    Close, ConnectMethod, ConnectTarget, Ending as CardEnding, Finished, MailAnswer, NameRefused,
    Panel, PanelPhase, PersonalConnect, PersonalFacts, PersonalOrigin, PersonalReview, Reply,
    ReviewRefusal, SessionWatch,
};
pub use versions::subject as versions_subject;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Generation(u64);

/// A separate token for each write, even where acknowledgments share a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WriteId {
    pub generation: Generation,
    serial: u64,
}

pub enum WriteBody {
    Plain(Request),
    Secret(LoginCompleteRequest),
    /// A request holding a secret: a new key, with a gateway's settings or
    /// under a name, or a passkey's answer that seals a passkey file.
    Key(KeyRequest),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteKind {
    Operator,
    Remove,
    /// Keeping a key on this computer alone, or letting it sync again.
    Mark,
    /// Letting another computer keep a sign-in.
    Move,
    Start,
    Complete,
    Cancel,
    Create,
    /// Keeping one value of a synced name whose computers disagree.
    Resolve,
}

pub enum Effect {
    Read(Read),
    WatchInventory(InventoryWatch),
    WatchSession(SessionWatch),
    Write {
        id: WriteId,
        kind: WriteKind,
        body: WriteBody,
    },
    /// A call to the vault of another computer, which keeps a login that is
    /// only a copy here.
    AtHome {
        to: HomeLink,
        call: HomeCall,
    },
    OpenPage(PageLink),
    CopyText(String),
}

/// A press classified by the window, using the same gate as its other writes.
pub struct Input<'a> {
    pub gate: &'a mut Gate,
    pub press: Press,
    pub now: Instant,
}

#[derive(Default)]
pub struct State {
    generation: Generation,
    serial: u64,
    connected: bool,
    open: bool,
    reads: reads::Reads,
    actions: actions::Actions,
    homes: at_home::Homes,
    moves: moving::Moves,
    sessions: sessions::Sessions,
    versions: versions::Versions,
    create: Option<create::Creation>,
    flows: flow_key::Flows,
    /// Install cards' keys the vault kept, by provider and card reference,
    /// until the card closes its form.
    kept_keys: Vec<(String, String)>,
    turn: Option<Turn>,
    opened_row: Option<String>,
    done: HashMap<String, Vec<Cow<'static, str>>>,
    row_notice: HashMap<String, Cow<'static, str>>,
    list_notice: Option<Cow<'static, str>>,
    names: Names,
}

impl State {
    pub fn generation(&self) -> Generation {
        self.generation
    }

    /// Whether another window can keep the vault's listing without taking
    /// over any form, confirmation or pending action.
    pub fn listing_is_passive(&self) -> bool {
        self.actions.is_passive()
            && self.moves.is_passive()
            && self.sessions.is_passive()
            && self.versions.is_passive()
            && self.create.is_none()
            && self.turn.is_none()
            && self.kept_keys.is_empty()
    }

    pub fn open(&mut self) -> Vec<Effect> {
        self.open_place(false)
    }

    /// Browsing the list again can look quietly at rows already read here.
    pub fn open_list(&mut self) -> Vec<Effect> {
        self.open_place(true)
    }

    fn open_place(&mut self, quiet: bool) -> Vec<Effect> {
        if self.open {
            return Vec::new();
        }
        self.open = true;
        self.open_reads(quiet)
    }

    /// Also used when the first route becomes available.
    pub fn reconnect(&mut self) -> Vec<Effect> {
        self.route_lost();
        self.generation.0 += 1;
        self.connected = true;
        self.open_reads(false)
    }

    pub fn route_lost(&mut self) {
        self.connected = false;
        self.retire_session();
        self.lose_create();
        self.lose_flow_key();
        self.drop_confirmations();
        self.lose_moves();
        self.actions.clear_pending();
        self.lose_versions();
        self.reads.watch = None;
        self.reads.quiet_list = None;
        self.reads.opening_list = None;
    }

    pub fn opened_row(&self) -> Option<&str> {
        self.opened_row
            .as_deref()
            .filter(|id| self.row(id).is_some())
    }

    /// The stored expanded id, without walking inventory. Use it only to
    /// invalidate a cached lookup; eligibility still uses the validated listing.
    pub fn raw_opened_row(&self) -> Option<&str> {
        self.opened_row.as_deref()
    }

    pub fn open_row(&mut self, id: &str) -> bool {
        if self.row(id).is_none()
            || self
                .panel()
                .and_then(Panel::row_id)
                .is_some_and(|active| active != id)
        {
            return false;
        }
        if self.opened_row() != Some(id) {
            self.drop_confirmations();
            if let Some(closed) = self.opened_row.replace(id.into()) {
                self.moves.row_closed(&closed);
            }
        }
        true
    }

    /// Moves the open row `id` to another of its listings in the list (the
    /// window keeps which). What was readied on it under the listing left
    /// (a press waiting for its second, a hold, the plan picker) is let go,
    /// as opening another row lets it go. False, and nothing changes, while
    /// a sign-in or a new key is under way for the row: that stays where
    /// it started.
    pub fn reopen_row(&mut self, id: &str) -> bool {
        if self.opened_row() != Some(id) || self.panel().and_then(Panel::row_id) == Some(id) {
            return false;
        }
        self.drop_confirmations();
        true
    }

    pub fn done_notes(&self, id: &str) -> &[Cow<'static, str>] {
        self.done.get(id).map_or(&[], Vec::as_slice)
    }

    /// The line under the row `id`: why its last change wasn't made, or that
    /// the vault waits for the person while its change is on its way.
    pub fn row_notice(&self, id: &str) -> Option<&str> {
        if self.actions.waits_for_person(id) {
            return Some(crate::panes::computer_check::WAITING);
        }
        self.row_notice.get(id).map(|s| s.as_ref())
    }

    pub fn list_notice(&self) -> Option<&str> {
        self.list_notice.as_deref()
    }

    /// The names, pictures and places of the rows.
    pub fn names(&self) -> &Names {
        &self.names
    }

    /// Names the listed rows by what the other modules last said. True when
    /// a row's name, picture or place changed. Before the list is read, and
    /// while it can't be shown, what was known stays.
    pub fn follow_names(&mut self, sources: Sources<'_>) -> bool {
        let list = self.reads.list_number();
        let mut names = std::mem::take(&mut self.names);
        let changed = self
            .rows()
            .is_some_and(|rows| names.follow(rows, list, sources));
        self.names = names;
        changed
    }

    /// The provider behind `row`, for a sentence about it.
    fn provider_of<'a>(&'a self, row: &'a Connector) -> &'a str {
        let catalog_name = row
            .fusiform_provider_id
            .as_deref()
            .and_then(|id| self.catalog_name(id));
        self.names.provider(row, catalog_name)
    }

    fn row(&self, id: &str) -> Option<&Connector> {
        self.rows()?.iter().find(|row| row.id == id)
    }

    fn next_id(&mut self) -> WriteId {
        self.serial += 1;
        WriteId {
            generation: self.generation,
            serial: self.serial,
        }
    }

    fn current(&self, generation: Generation) -> bool {
        self.open && self.connected && self.generation == generation
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod opened_row_tests {
    use super::State;

    #[test]
    fn raw_opened_row_keeps_the_stored_id_when_the_listing_is_absent() {
        assert_eq!(State::default().raw_opened_row(), None);
        let state = State {
            opened_row: Some("previously-open".to_owned()),
            ..State::default()
        };
        assert_eq!(state.raw_opened_row(), Some("previously-open"));
        assert_eq!(state.opened_row(), None);
    }
}
