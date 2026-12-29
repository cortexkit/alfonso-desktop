//! One opening of Install MCP server… for a server at an address, from the
//! page it is set up on to the end of its add: the pages, the request the person reviews, what one press approves, and
//! what the press came to.
//!
//! Every change the person makes is a new revision of the opening. A press
//! approves the request as it stands at one revision; the key's create
//! hands over to the add only while the opening still stands at that
//! revision, on the same link, with every pick as it was. An opening moved
//! to another window is a new opening: it carries no approval, no saved key
//! to use again and no key.
//!
//! The key itself never lives here. The window's protected key field holds
//! it, and tells the opening only that it changed and whether it may be
//! sent ([`super::import::header_value_ok`]); at the press the window moves
//! it into the create, and empties the field.
//!
//! After the add is refused (declined, an Alfonso not in the fleet, or the
//! computer's check unavailable) a key this press kept may be used again by
//! the same opening, for the same address, header and imported row: the
//! vault's list is read once after each such refusal, and only an answer to
//! that read showing the same id and incarnation lets one more press send
//! the add alone, naming that key. Anything else ends it, and only a new
//! key can go.

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::json;
use subc_client_rs::CallError;
use zeroize::Zeroizing;

use super::identity::Identity;
use super::import::Reviewed;
use super::local::{self as adopt, After, LocalApproval, LocalPlan};
use super::picks::{self, Candidate};
use super::receipt::{Receipt, Stop};
use super::reserve::{AttemptId, Held, Report, What};
use super::{
    Approval, HEADER_RULE, KEY_RULE, NAME_RULE, Plan, URL_RULE, Way, operation, typed_name,
};
use crate::panes::card_picks::ticked_first;
use crate::panes::connections::tools::shared::Stamp;
use crate::wire::connections::add_mcp::{self, Outcome, Refusal};
use crate::wire::connections::{NotAdded, Overview};
use crate::wire::connectors::{self, ReplyError};
use crate::wire::{Op, Request, request};

/// The dialog's pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// The page the server is set up on: the address, the name and how to
    /// connect.
    #[default]
    Form,
    /// The name, the picks, and Add server.
    Review,
    /// Sign in to ‹name›, after a browser add.
    SignIn,
    /// Added with a key or with no sign-in: saved, not connected yet.
    Done,
}

/// How the person chose to connect, on the form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    /// Sign in through the browser, after the add. The first choice.
    #[default]
    Browser,
    /// Use a header key.
    Key,
    /// No sign-in.
    Anonymous,
}

/// A field of the form, in the order they stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Url,
    Name,
    /// The header's name, while the way to connect is a header key.
    Header,
    /// The key, likewise.
    Key,
}

impl Field {
    pub const ALL: [Self; 4] = [Self::Url, Self::Name, Self::Header, Self::Key];
}

/// Where the name field's text came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Naming {
    #[default]
    Empty,
    /// Filled from the typed address's host.
    FromUrl,
    /// Filled from an imported row.
    Imported,
    /// Typed by the person.
    Typed,
}

/// Why Add server is not pressable now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// Not on the review page.
    NotReviewing,
    /// This opening's own press is still out.
    Pending,
    /// The address is held: a press's writes, or the read settling its add,
    /// are out.
    Waiting,
    /// The add at this address may or may not have been made; Check again.
    Unknown,
    /// No link to the daemon.
    NoLink,
    /// The address may not be added.
    Address,
    /// The name breaks the rules; the person must name the server.
    Name,
    /// The header's name isn't an HTTP token.
    Header,
    /// No key, or one that can't be sent.
    Key,
    /// These picks changed or are no longer offered: the person reviews
    /// them first.
    Picks(Vec<String>),
    /// An Alfonso among the last picks wasn't in the fleet: the person
    /// reviews the picks first.
    ReviewPicks,
    /// The saved key is being checked in the vault's list.
    CheckingKey,
    /// The vault's list couldn't be read: Check again reads it once more.
    KeyUnchecked,
    /// The overview no longer lists the local program as not added.
    NotListed,
    /// Service Connections found the local program's settings changed since
    /// they were listed: Add waits until the overview lists them anew.
    Changed,
}

/// What the review page says after this opening's press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The key's create stopped the add, or the opening changed before it:
    /// no add went.
    Stopped(Stop),
    /// Service Connections added nothing. `key_saved` when this press, or
    /// an earlier one whose key it used, kept a key: it stays in the vault.
    Refused { refusal: Refusal, key_saved: bool },
    /// The add never left this computer. `words` say why.
    NotSent { words: String, key_saved: bool },
    /// The add's outcome is unknown; the overview is read to settle it.
    Uncertain,
    /// Settled: a server added at this address is in the list. Nothing
    /// says this press added it, and no sign-in is offered.
    InList,
    /// Settled: no server added at this address is in the list; it may not
    /// have been added.
    MaybeNotAdded,
}

/// How the key an earlier press kept shows on the review page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedKey {
    /// The vault's list is being read.
    Checking,
    /// The read failed; Check again reads once more.
    Unchecked,
    /// The vault lists it as it was kept: Add server uses it.
    Ready,
}

/// A read of the vault's list for a saved key, numbered so only its own
/// answer counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InventoryRead {
    opening: u64,
    /// Which refusal the read follows.
    round: u64,
    serial: u64,
}

impl InventoryRead {
    /// The read's request: `connectors.list`.
    pub fn request(&self) -> Request {
        request(Op::ConnectorsList, &json!({}))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReuseRead {
    Out(u64),
    Failed,
    Confirmed,
    /// A press used the confirmation.
    Spent,
}

/// A key this opening's press kept, which another press may use.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reuse {
    receipt: Receipt,
    round: u64,
    read: ReuseRead,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pressed {
    attempt: AttemptId,
    revision: u64,
    link: u64,
    /// The imported row and the link's changes the press was made at.
    entry: u64,
    links: u64,
    plan: Plan,
}

/// The server this opening added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub plan: Plan,
    attempt: AttemptId,
    /// For a browser add: the server's row, which lets its sign-in start.
    pub identity: Option<Identity>,
}

/// How far an add of a local program whose outcome was unknown is settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Settle {
    /// The overview read that settles it hasn't been sent yet.
    Waiting,
    /// The overview read was sent as this stamp: only an answer to a read
    /// sent then or later settles it.
    Sent(Stamp),
}

/// A program already in this computer's MCP server settings, which this
/// opening adds: the dialog's local mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Local {
    server: String,
    /// The program as the overview last listed it, `command args`.
    program: String,
    /// The digest the overview last listed the program's settings entry
    /// under: the one a press names.
    digest: String,
    /// Whether the last overview still lists the server as not added.
    listed: bool,
    /// The digest Service Connections refused as changed: Add waits until
    /// the overview lists another.
    changed: Option<String>,
    /// The program that runs local servers didn't answer the last press:
    /// Add reads Try again.
    retry: bool,
    settling: Option<Settle>,
    /// This opening's press while it is out: its number and what it asked.
    pressed: Option<(u64, LocalPlan)>,
}

impl Local {
    pub fn server(&self) -> &str {
        &self.server
    }

    pub fn program(&self) -> &str {
        &self.program
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// Whether Add reads Try again.
    pub fn retry(&self) -> bool {
        self.retry
    }

    /// What another opening takes of it: what the overview listed and what
    /// Service Connections said of it, and no press.
    fn moved(&self) -> Self {
        Self {
            pressed: None,
            settling: None,
            ..self.clone()
        }
    }
}

/// The state of the protected key field, as the window reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Key {
    revision: u64,
    ok: bool,
}

/// One opening of the dialog.
#[derive(Debug)]
pub struct Dialog {
    opening: u64,
    revision: u64,
    page: Page,
    url: String,
    method: Method,
    header_name: String,
    key: Key,
    name: String,
    naming: Naming,
    picks: Vec<Candidate>,
    /// Who was picked when the page with the list last opened, which stand
    /// first in it.
    picked_at_opening: Vec<String>,
    review_picks: bool,
    /// Counts the imports that filled the form, so a key kept for one
    /// imported row is never used for another.
    entry: u64,
    /// Counts the daemon link's changes, so a key kept on one link is never
    /// used again on the next.
    links: u64,
    pressed: Option<Pressed>,
    notice: Option<Notice>,
    reuse: Option<Reuse>,
    reads: u64,
    rounds: u64,
    added: Option<Added>,
    /// In local mode, the program this opening adds.
    local: Option<Local>,
}

fn next_opening() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Default for Dialog {
    fn default() -> Self {
        Self {
            opening: next_opening(),
            revision: 0,
            page: Page::default(),
            url: String::new(),
            method: Method::default(),
            header_name: String::new(),
            key: Key::default(),
            name: String::new(),
            naming: Naming::default(),
            picks: Vec::new(),
            picked_at_opening: Vec::new(),
            review_picks: false,
            entry: 0,
            links: 0,
            pressed: None,
            notice: None,
            reuse: None,
            reads: 0,
            rounds: 0,
            added: None,
            local: None,
        }
    }
}

impl Dialog {
    /// The dialog moved to another window, or opened again in place of
    /// this one: a new opening with what the person typed and picked, and
    /// what the overview showed of a server already added. It carries no
    /// approval, no saved key to use again and no key; what this
    /// opening's press comes to is handled as after a close.
    pub fn moved(&self) -> Self {
        Self {
            page: self.page,
            url: self.url.clone(),
            method: self.method,
            header_name: self.header_name.clone(),
            name: self.name.clone(),
            naming: self.naming,
            picks: self.picks.clone(),
            picked_at_opening: self.picked_at_opening.clone(),
            review_picks: self.review_picks,
            added: self.added.clone(),
            local: self.local.as_ref().map(Local::moved),
            ..Self::default()
        }
    }

    /// An opening in local mode, at its review: adding `row`, a program
    /// already in this computer's MCP server settings, under its own slug
    /// as the name until the person changes it. There is no earlier page.
    pub fn local(row: &NotAdded) -> Self {
        Self {
            page: Page::Review,
            name: row.server.clone(),
            naming: Naming::Imported,
            local: Some(Local {
                server: row.server.clone(),
                program: row.program(),
                digest: row.server_digest.clone(),
                listed: true,
                changed: None,
                retry: false,
                settling: None,
                pressed: None,
            }),
            ..Self::default()
        }
    }

    /// In local mode, the program this opening adds.
    pub fn local_mode(&self) -> Option<&Local> {
        self.local.as_ref()
    }

    pub fn opening(&self) -> u64 {
        self.opening
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn method(&self) -> Method {
        self.method
    }

    pub fn header_name(&self) -> &str {
        &self.header_name
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn picks(&self) -> &[Candidate] {
        &self.picks
    }

    /// Whether the Alfonsos picked are others than when the page opened.
    pub fn picks_changed(&self) -> bool {
        picks::ids(&self.picks) != self.picked_at_opening
    }

    /// `candidates`, in the fleet's order, as the page lists them.
    pub fn listed(&self, candidates: Vec<Candidate>) -> Vec<Candidate> {
        ticked_first(candidates, |one| self.picked_at_opening.contains(&one.id))
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    pub fn added(&self) -> Option<&Added> {
        self.added.as_ref()
    }

    /// Whether this opening's press is still out.
    pub fn pending(&self) -> bool {
        self.pressed.is_some()
            || self
                .local
                .as_ref()
                .is_some_and(|local| local.pressed.is_some())
    }

    fn bump(&mut self) {
        self.revision += 1;
    }

    fn go(&mut self, page: Page) -> bool {
        if self.page == page {
            return false;
        }
        self.page = page;
        if page == Page::Review {
            self.picked_at_opening = picks::ids(&self.picks);
        }
        self.bump();
        true
    }

    /// What is wrong with a field of the form.
    pub fn problem(&self, field: Field) -> Option<&'static str> {
        let (ok, words) = match field {
            Field::Url => (add_mcp::address_ok(&self.url), URL_RULE),
            Field::Name => (add_mcp::name_ok(&self.name), NAME_RULE),
            Field::Header => (
                self.method != Method::Key || add_mcp::header_name_ok(&self.header_name),
                HEADER_RULE,
            ),
            Field::Key => (self.method != Method::Key || self.key.ok, KEY_RULE),
        };
        (!ok).then_some(words)
    }

    /// The first field that stops Continue: every one must hold what a
    /// server may be added with, and for a key, a header name and a key that
    /// may be sent.
    pub fn first_problem(&self) -> Option<Field> {
        Field::ALL
            .into_iter()
            .find(|field| self.problem(*field).is_some())
    }

    /// The person left the address's field: the name becomes its host, unless
    /// they typed one or an import named the server. True when the name
    /// changed.
    pub fn name_from_url(&mut self) -> bool {
        if !matches!(self.naming, Naming::Empty | Naming::FromUrl) {
            return false;
        }
        let name = typed_name(&self.url);
        self.naming = if name.is_empty() {
            Naming::Empty
        } else {
            Naming::FromUrl
        };
        let changed = self.name != name;
        if changed {
            self.name = name;
            self.bump();
        }
        changed
    }

    /// Continue on the form: the review page. False while a field stops it.
    /// Nothing is sent.
    pub fn continue_to_review(&mut self) -> bool {
        if self.page != Page::Form {
            return false;
        }
        self.name_from_url();
        self.first_problem().is_none() && self.go(Page::Review)
    }

    /// Back from the review page to the form. A local opening has no
    /// earlier page.
    pub fn back(&mut self) -> bool {
        self.page == Page::Review && self.local.is_none() && self.go(Page::Form)
    }

    /// Ends a saved key's use: the address, the way, the header or the
    /// imported row changed, the link went, or the vault's list said no.
    fn end_reuse(&mut self) {
        self.reuse = None;
    }

    /// The key field must be emptied whenever the address, the way, the
    /// header or the imported row changes: the key was entered for the one
    /// before.
    fn erase_key(&mut self) {
        self.key = Key {
            revision: self.key.revision + 1,
            ok: false,
        };
    }

    /// The address as typed now. True when the window must empty the key
    /// field.
    pub fn edit_url(&mut self, url: &str) -> bool {
        if self.url == url {
            return false;
        }
        self.url = url.to_owned();
        self.changed_request()
    }

    /// The way to connect chosen now. True when the window must empty the
    /// key field.
    pub fn choose_method(&mut self, method: Method) -> bool {
        if self.method == method {
            return false;
        }
        self.method = method;
        self.changed_request()
    }

    /// The header's name as typed now. True when the window must empty the
    /// key field.
    pub fn edit_header(&mut self, header_name: &str) -> bool {
        if self.header_name == header_name {
            return false;
        }
        self.header_name = header_name.to_owned();
        self.changed_request()
    }

    fn changed_request(&mut self) -> bool {
        self.bump();
        self.end_reuse();
        self.erase_key();
        true
    }

    /// The protected key field changed; `ok` says whether its text may be
    /// sent ([`super::import::header_value_ok`]). A new key ends a saved key's use.
    pub fn key_edited(&mut self, ok: bool) {
        self.key = Key {
            revision: self.key.revision + 1,
            ok,
        };
        self.end_reuse();
        self.bump();
    }

    /// The name as typed now.
    pub fn edit_name(&mut self, name: &str) {
        if self.name == name {
            return;
        }
        self.name = name.to_owned();
        self.naming = Naming::Typed;
        self.bump();
    }

    /// Picks or unpicks `id`, kept in the order `candidates` lists them.
    /// Only an Alfonso offered now can be picked.
    pub fn toggle_pick(&mut self, id: &str, candidates: &[Candidate]) -> bool {
        if let Some(at) = self.picks.iter().position(|pick| pick.id == id) {
            self.picks.remove(at);
        } else if let Some(candidate) = candidates.iter().find(|candidate| candidate.id == id) {
            self.picks.push(candidate.clone());
            let place = |pick: &Candidate| {
                candidates
                    .iter()
                    .position(|candidate| candidate.id == pick.id)
                    .unwrap_or(usize::MAX)
            };
            self.picks.sort_by_key(place);
        } else {
            return false;
        }
        self.review_picks = false;
        self.bump();
        true
    }

    /// The person looked at the picks again after an Alfonso among them
    /// wasn't in the fleet.
    pub fn picks_reviewed(&mut self) {
        self.review_picks = false;
    }

    /// Fills the form from an imported server. One with a header chooses Use
    /// a header key with that header's name; its key comes back for the window
    /// to put in the protected key field. Without a header the browser sign-in
    /// is chosen, as the form starts. Nothing is sent.
    pub fn fill(&mut self, server: Reviewed) -> Option<Zeroizing<String>> {
        if self.page != Page::Form {
            return None;
        }
        self.url = server.url;
        // Imported, even when empty: a name the rules turn away is never
        // replaced by the host, so Continue waits for the person to name it.
        // The name a pasted address gave itself still follows the address.
        self.naming = if !server.name.is_empty() && server.name == typed_name(&self.url) {
            Naming::FromUrl
        } else {
            Naming::Imported
        };
        self.name = server.name;
        self.entry += 1;
        self.end_reuse();
        self.erase_key();
        let key = match server.header {
            Some(header) => {
                self.method = Method::Key;
                self.header_name = header.name;
                self.key.ok = true;
                Some(header.value.into_text())
            }
            None => {
                self.method = Method::Browser;
                self.header_name.clear();
                None
            }
        };
        self.bump();
        key
    }

    /// How a key an earlier press kept shows, while one may be used.
    pub fn saved_key(&self) -> Option<SavedKey> {
        let reuse = self.reuse.as_ref()?;
        Some(match reuse.read {
            ReuseRead::Out(_) => SavedKey::Checking,
            ReuseRead::Failed => SavedKey::Unchecked,
            ReuseRead::Confirmed => SavedKey::Ready,
            // The press using it is out.
            ReuseRead::Spent => SavedKey::Checking,
        })
    }

    /// What Add server approves now, or why it can't be pressed. `held` is
    /// how the address's hold shows; `candidates` the Alfonsos offered now;
    /// `link` the daemon link's number, if there is one.
    pub fn approval(
        &self,
        held: Option<Held>,
        candidates: &[Candidate],
        link: Option<u64>,
    ) -> Result<Approval, Blocked> {
        if self.page != Page::Review || self.local.is_some() {
            return Err(Blocked::NotReviewing);
        }
        if self.pressed.is_some() {
            return Err(Blocked::Pending);
        }
        match held {
            Some(Held::Waiting) => return Err(Blocked::Waiting),
            Some(Held::Unknown { .. }) => return Err(Blocked::Unknown),
            None => {}
        }
        if link.is_none() {
            return Err(Blocked::NoLink);
        }
        if !add_mcp::address_ok(&self.url) {
            return Err(Blocked::Address);
        }
        if !add_mcp::name_ok(&self.name) {
            return Err(Blocked::Name);
        }
        let changed = picks::changed(&self.picks, candidates);
        if !changed.is_empty() {
            return Err(Blocked::Picks(
                changed.into_iter().map(str::to_owned).collect(),
            ));
        }
        if self.review_picks {
            return Err(Blocked::ReviewPicks);
        }
        let way = match self.method {
            Method::Browser => Way::Browser,
            Method::Anonymous => Way::Anonymous,
            Method::Key => {
                if !add_mcp::header_name_ok(&self.header_name) {
                    return Err(Blocked::Header);
                }
                match &self.reuse {
                    Some(reuse) => match reuse.read {
                        ReuseRead::Confirmed => Way::SavedKey {
                            header_name: self.header_name.clone(),
                            receipt: reuse.receipt.clone(),
                        },
                        ReuseRead::Failed => return Err(Blocked::KeyUnchecked),
                        ReuseRead::Out(_) | ReuseRead::Spent => {
                            return Err(Blocked::CheckingKey);
                        }
                    },
                    None if self.key.ok => Way::NewKey {
                        header_name: self.header_name.clone(),
                    },
                    None => return Err(Blocked::Key),
                }
            }
        };
        let plan = Plan {
            name: self.name.clone(),
            url: self.url.clone(),
            way,
            picks: picks::ids(&self.picks),
        };
        let operation = operation(&plan, self.key.revision);
        Ok(Approval {
            opening: self.opening,
            plan,
            operation,
        })
    }

    /// The press `approval` went out as `attempt`, on the link `link`. The
    /// window has moved the key out of its field and emptied it; that
    /// emptying is no change of the request. A saved key's confirmation is
    /// used up.
    pub fn pressed(&mut self, approval: &Approval, attempt: AttemptId, link: u64) {
        self.pressed = Some(Pressed {
            attempt,
            revision: self.revision,
            link,
            entry: self.entry,
            links: self.links,
            plan: approval.plan.clone(),
        });
        self.key.ok = false;
        self.notice = None;
        if let Some(reuse) = &mut self.reuse {
            reuse.read = ReuseRead::Spent;
        }
    }

    /// Whether the add of `attempt` may still go: this opening's press is
    /// that attempt, nothing changed since, the review page shows, the link
    /// is the one pressed on, and every pick is offered as it was picked.
    pub fn current_for(
        &self,
        attempt: AttemptId,
        candidates: &[Candidate],
        link: Option<u64>,
    ) -> bool {
        self.pressed.as_ref().is_some_and(|pressed| {
            pressed.attempt == attempt
                && pressed.revision == self.revision
                && Some(pressed.link) == link
        }) && self.page == Page::Review
            && picks::changed(&self.picks, candidates).is_empty()
    }

    /// What this opening's press came to. A read of the vault's list comes
    /// back when a key the press kept may be used again.
    pub fn report(&mut self, report: &Report) -> Option<InventoryRead> {
        if report.opening != self.opening {
            return None;
        }
        let pressed = self
            .pressed
            .take_if(|pressed| pressed.attempt == report.attempt)?;
        let key_saved = matches!(pressed.plan.way, Way::NewKey { .. } | Way::SavedKey { .. });
        match &report.what {
            What::Stopped(stop) => {
                self.end_reuse();
                self.notice = Some(Notice::Stopped(stop.clone()));
                None
            }
            What::Added { connection_id } => {
                self.end_reuse();
                self.notice = None;
                let mut identity = (pressed.plan.way == Way::Browser)
                    .then(|| Identity::new(connection_id.clone(), pressed.plan.url.clone()));
                // The add was answered after the daemon link changed: the
                // server was added, but the overview couldn't be followed
                // through the gap, so no listing can show it is still the
                // same server, as for a link change after the add.
                if pressed.links != self.links
                    && let Some(identity) = &mut identity
                {
                    identity.link_changed();
                }
                self.page = if identity.is_some() {
                    Page::SignIn
                } else {
                    Page::Done
                };
                self.bump();
                self.added = Some(Added {
                    plan: pressed.plan,
                    attempt: report.attempt,
                    identity,
                });
                None
            }
            What::Refused { refusal, receipt } => {
                self.notice = Some(Notice::Refused {
                    refusal: refusal.clone(),
                    key_saved,
                });
                if *refusal == Refusal::UnknownAgent {
                    self.review_picks = true;
                }
                self.refused(&pressed, refusal, receipt.as_ref())
            }
            What::NotSent { words } => {
                self.end_reuse();
                self.notice = Some(Notice::NotSent {
                    words: words.clone(),
                    key_saved,
                });
                None
            }
            What::Uncertain => {
                self.end_reuse();
                self.notice = Some(Notice::Uncertain);
                None
            }
        }
    }

    /// After a refusal: whether the key the press kept, or the saved key it
    /// used, may be used again, and the read of the vault's list that must
    /// confirm it first.
    fn refused(
        &mut self,
        pressed: &Pressed,
        refusal: &Refusal,
        kept: Option<&Receipt>,
    ) -> Option<InventoryRead> {
        let again = matches!(
            refusal,
            Refusal::Declined | Refusal::UnknownAgent | Refusal::ConfirmationUnavailable
        );
        let receipt = match &pressed.plan.way {
            Way::NewKey { .. } => kept.cloned(),
            Way::SavedKey { receipt, .. } => Some(receipt.clone()),
            Way::Browser | Way::Anonymous => None,
        };
        let header_name = match &pressed.plan.way {
            Way::NewKey { header_name } | Way::SavedKey { header_name, .. } => header_name,
            Way::Browser | Way::Anonymous => "",
        };
        // The same address, way, header, imported row and link as the
        // press, still: a key kept for one request is never sent with
        // another.
        let same = self.url == pressed.plan.url
            && self.method == Method::Key
            && self.header_name == header_name
            && self.entry == pressed.entry
            && self.links == pressed.links;
        let (Some(receipt), true, true) = (receipt, again, same) else {
            self.end_reuse();
            return None;
        };
        self.rounds += 1;
        self.reads += 1;
        self.reuse = Some(Reuse {
            receipt,
            round: self.rounds,
            read: ReuseRead::Out(self.reads),
        });
        Some(InventoryRead {
            opening: self.opening,
            round: self.rounds,
            serial: self.reads,
        })
    }

    /// Check again after the vault's list couldn't be read for a saved key:
    /// one more read, while none is out.
    pub fn check_saved_key(&mut self) -> Option<InventoryRead> {
        let reuse = self.reuse.as_mut()?;
        if reuse.read != ReuseRead::Failed {
            return None;
        }
        self.reads += 1;
        reuse.read = ReuseRead::Out(self.reads);
        Some(InventoryRead {
            opening: self.opening,
            round: reuse.round,
            serial: self.reads,
        })
    }

    /// The vault's list read as `read` answered. Only the answer to the
    /// read sent after the latest refusal counts. The saved key may be used
    /// once more when the list shows it as it was kept; a list without it,
    /// or with it changed, ends its use. A failed read lets the person
    /// check again.
    pub fn inventory_answered(&mut self, read: InventoryRead, reply: Result<&[u8], &CallError>) {
        let Some(reuse) = self.reuse.as_mut() else {
            return;
        };
        if read.opening != self.opening
            || read.round != reuse.round
            || reuse.read != ReuseRead::Out(read.serial)
        {
            return;
        }
        let rows = match reply {
            Ok(body) => connectors::decode_list(body),
            Err(_) => {
                reuse.read = ReuseRead::Failed;
                return;
            }
        };
        match rows {
            Ok(rows) if reuse.receipt.listed_in(&rows) => reuse.read = ReuseRead::Confirmed,
            Ok(_) | Err(ReplyError::Unreadable | ReplyError::AllRowsUnreadable) => {
                self.end_reuse();
            }
            Err(ReplyError::Refused { .. }) => reuse.read = ReuseRead::Failed,
        }
    }

    /// The daemon link changed or went. A saved key is no longer used, and
    /// a key a press keeps from now on may be used only on the new link.
    /// A server this opening added can never offer Sign in… again: the
    /// overview couldn't be followed through the gap, so no listing, read
    /// before or after, shows it is still the same server. No read this
    /// opening asked for stays out. A press still out ends when the
    /// runtime hands over its create's or add's completion.
    pub fn link_changed(&mut self) {
        self.links += 1;
        self.end_reuse();
        if let Some(identity) = self.identity_mut() {
            identity.link_changed();
        }
        // A read settling a local add may have gone with the old link.
        self.local_settle_unsent();
    }

    /// The uncertain add at `url` settled. An opening reviewing that
    /// address says whether a server added at it is in the list.
    pub fn settled(&mut self, url: &str, in_list: bool) {
        if self.url == url && matches!(self.page, Page::Review | Page::Form) {
            self.notice = Some(if in_list {
                Notice::InList
            } else {
                Notice::MaybeNotAdded
            });
        }
    }

    /// The overview read sent after `attempt`'s add, as `sent`.
    pub fn overview_sent(&mut self, attempt: AttemptId, sent: Stamp) {
        if let Some(Added {
            attempt: added,
            identity: Some(identity),
            ..
        }) = &mut self.added
            && *added == attempt
        {
            identity.overview_sent(sent);
        }
    }

    /// Check again on the sign-in page after a failed read: true when the
    /// window may read the overview once more and hand its stamp to
    /// [`Dialog::checked_overview_sent`], or say it couldn't go
    /// ([`Dialog::checked_overview_unsent`]).
    pub fn check_overview(&mut self) -> bool {
        self.identity_mut().is_some_and(Identity::check_again)
    }

    /// The overview read Check again asked for was sent, as `sent`.
    pub fn checked_overview_sent(&mut self, sent: Stamp) {
        if let Some(identity) = self.identity_mut() {
            identity.checked_sent(sent);
        }
    }

    /// The overview read Check again asked for couldn't be sent.
    pub fn checked_overview_unsent(&mut self) {
        if let Some(identity) = self.identity_mut() {
            identity.checked_unsent();
        }
    }

    fn identity_mut(&mut self) -> Option<&mut Identity> {
        self.added.as_mut()?.identity.as_mut()
    }

    /// The added server's row as the sign-in page follows it.
    pub fn identity(&self) -> Option<&Identity> {
        self.added.as_ref()?.identity.as_ref()
    }

    /// An overview read stamped `sent` answered, or failed (`None`). True
    /// when the sign-in page, or in local mode what the review shows,
    /// changed.
    pub fn overview_answered(&mut self, sent: Stamp, overview: Option<&Overview>) -> bool {
        let local = overview.is_some_and(|overview| self.follow_listing(sent, overview));
        self.identity_mut()
            .is_some_and(|identity| identity.overview_answered(sent, overview))
            || local
    }

    /// What Add approves now in local mode, or why it can't be pressed.
    /// `held` says whether a press, from any opening, is out for the same
    /// slug; `candidates` the Alfonsos offered now; `link` the daemon
    /// link's number, if there is one.
    pub fn local_approval(
        &self,
        held: bool,
        candidates: &[Candidate],
        link: Option<u64>,
    ) -> Result<LocalApproval, Blocked> {
        let Some(local) = &self.local else {
            return Err(Blocked::NotReviewing);
        };
        if self.page != Page::Review {
            return Err(Blocked::NotReviewing);
        }
        if local.pressed.is_some() {
            return Err(Blocked::Pending);
        }
        if held {
            return Err(Blocked::Waiting);
        }
        if local.settling.is_some() {
            return Err(Blocked::Unknown);
        }
        if !local.listed {
            return Err(Blocked::NotListed);
        }
        if local.changed.is_some() {
            return Err(Blocked::Changed);
        }
        if !add_mcp::slug_ok(&self.name) {
            return Err(Blocked::Name);
        }
        let changed = picks::changed(&self.picks, candidates);
        if !changed.is_empty() {
            return Err(Blocked::Picks(
                changed.into_iter().map(str::to_owned).collect(),
            ));
        }
        if self.review_picks {
            return Err(Blocked::ReviewPicks);
        }
        // Last, so what the review itself holds back shows with no link
        // too.
        if link.is_none() {
            return Err(Blocked::NoLink);
        }
        let plan = LocalPlan {
            name: self.name.clone(),
            server: local.server.clone(),
            server_digest: local.digest.clone(),
            picks: picks::ids(&self.picks),
        };
        Ok(LocalApproval {
            opening: self.opening,
            operation: adopt::operation(&plan),
            plan,
        })
    }

    /// The local press `approval` went out as `attempt`.
    pub fn local_pressed(&mut self, approval: &LocalApproval, attempt: u64) {
        if let Some(local) = &mut self.local {
            local.pressed = Some((attempt, approval.plan.clone()));
            local.retry = false;
            self.notice = None;
        }
    }

    /// What the local press `attempt` came to, and what the window does
    /// next. An answer to another press, or to none, changes nothing.
    pub fn local_report(&mut self, attempt: u64, outcome: &Outcome) -> After {
        let Some(local) = &mut self.local else {
            return After::Nothing;
        };
        let Some((_, plan)) = local.pressed.take_if(|(pressed, _)| *pressed == attempt) else {
            return After::Nothing;
        };
        let after = match outcome {
            Outcome::Added(_) => return After::Close,
            Outcome::Refused(refusal) => {
                self.notice = Some(Notice::Refused {
                    refusal: refusal.clone(),
                    key_saved: false,
                });
                match refusal {
                    // Add waits until the overview lists other settings
                    // than the ones refused.
                    Refusal::ServerChanged => {
                        local.changed = Some(plan.server_digest);
                        After::Nothing
                    }
                    Refusal::AdapterUnavailable => {
                        local.retry = true;
                        After::Nothing
                    }
                    Refusal::AlreadyAdded { .. } => After::ReadOverview,
                    Refusal::UnknownAgent => {
                        self.review_picks = true;
                        After::Nothing
                    }
                    _ => After::Nothing,
                }
            }
            Outcome::NotSent { words } => {
                self.notice = Some(Notice::NotSent {
                    words: words.clone(),
                    key_saved: false,
                });
                After::Nothing
            }
            Outcome::Uncertain => {
                self.notice = Some(Notice::Uncertain);
                local.settling = Some(Settle::Waiting);
                After::Settle
            }
        };
        self.bump();
        after
    }

    /// The overview read that settles a local add whose outcome was
    /// unknown went as `sent`.
    pub fn local_settle_sent(&mut self, sent: Stamp) {
        if let Some(local) = &mut self.local
            && local.settling == Some(Settle::Waiting)
        {
            local.settling = Some(Settle::Sent(sent));
        }
    }

    /// That read couldn't go: nothing will settle it, so the dialog says
    /// the server may not have been added, and Add may be pressed again.
    /// Service Connections refuses an add of a server already added.
    pub fn local_settle_unsent(&mut self) {
        if let Some(local) = &mut self.local
            && local.settling.take().is_some()
        {
            self.notice = Some(Notice::MaybeNotAdded);
            self.bump();
        }
    }

    /// In local mode, follows what `overview`, read as `sent`, lists of the
    /// program: new settings replace the program shown and the digest a
    /// press names, and end the wait after a refusal as changed. An add
    /// whose outcome was unknown is settled by a read sent after it. True
    /// when anything changed.
    fn follow_listing(&mut self, sent: Stamp, overview: &Overview) -> bool {
        let Some(local) = &mut self.local else {
            return false;
        };
        let before = local.clone();
        match adopt::listed(overview, &local.server) {
            Some(row) => {
                local.listed = true;
                if row.server_digest != local.digest {
                    local.digest = row.server_digest.clone();
                    local.program = row.program();
                }
                if local.changed.is_some() && local.changed.as_ref() != Some(&local.digest) {
                    local.changed = None;
                    // The settings refused are no longer the ones listed.
                    if matches!(
                        self.notice,
                        Some(Notice::Refused {
                            refusal: Refusal::ServerChanged,
                            ..
                        })
                    ) {
                        self.notice = None;
                    }
                }
            }
            None => local.listed = false,
        }
        if let Some(Settle::Sent(at)) = local.settling
            && sent >= at
        {
            local.settling = None;
            let plugin = adopt::plugin(&local.server);
            let in_list = overview
                .connections
                .iter()
                .any(|row| row.local() && row.plugin.as_deref() == Some(plugin.as_str()));
            self.notice = Some(if in_list {
                Notice::InList
            } else {
                Notice::MaybeNotAdded
            });
        }
        let changed = self.local.as_ref() != Some(&before);
        if changed {
            self.bump();
        }
        changed
    }
}

#[cfg(test)]
mod tests;
