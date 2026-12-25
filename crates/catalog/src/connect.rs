//! "Connect what it needs": the rows an install card shows for the services
//! its parts need, one per provider and card reference, on the approval
//! card that Basal, the module that runs flows, sends for a new flow, and on
//! the Catalog's own install review. A generic MCP server is the exception:
//! the vault keeps its sign-ins per exact server address, so each address
//! a review names is a row of its own, shown under the service's name.
//!
//! The person can approve at any time, and each service starts working
//! once it is connected. So the rows never hold the
//! card's answer back; they only let the person connect what is missing.
//!
//! What each row says comes from three places. The vault's
//! `connect.describe` names the provider and says whether it is connected
//! (for a generic MCP server, whether each exact address is) and how it
//! connects (a key, or a sign-in). The Sign-ins & keys list
//! (`connectors.list`) gives the account a sign-in is for and a key's label;
//! the describe answer carries neither. And a sign-in or key the row started
//! is the Sign-ins & keys state's own. The app associates each panel with
//! its card. Only new keys send that reference to the vault
//! ([`crate::sign_ins::state::State::start_connect`],
//! [`crate::sign_ins::state::State::create_fields`]). Where the vault asks
//! whether a new key also serves voice and media, the row asks it too, as
//! the Sign-ins & keys list does, and the answer goes with the key's
//! request.

pub mod flow;

use crate::wire::connect::distinct;
pub use crate::wire::connect::{Need, card_needs};
use subc_client_rs::CallError;

use crate::sign_ins::names;
use crate::sign_ins::state::{PanelPhase, State as Vault};
use crate::vault_view::entry_label;
use crate::wire::Request;
use crate::wire::connect::{self, Described, Field, MOST_RESOURCES, Service};
use crate::wire::consent::Card;
use crate::wire::login::server::{self, Stored};
use crate::wire::login::{Mode, Provider, ProviderMode};

pub const CAPTION: &str = "Connect what it needs";
pub const NOTE: &str =
    "You can approve before connecting. Each one starts working once it\u{2019}s connected.";
pub const NEEDS_KEY: &str = "Needs a key";
pub const ADD_KEY: &str = "Add key\u{2026}";
pub const NEEDS_SIGN_IN: &str = "Needs you to sign in";
pub const SIGN_IN: &str = "Sign in\u{2026}";
// The page opens only when the person presses the button for it, so neither
// may say that the browser is open already.
pub const SIGNING: &str = "Open the sign-in page in your browser, and finish there.";
pub const WAITING: &str = "Waiting for your sign-in\u{2026}";
pub const CONNECTED: &str = "Connected";
/// A provider the vault's catalog doesn't know.
pub const CANT_CONNECT: &str = "This app can\u{2019}t connect it.";
/// A sign-in the vault answered in a way this app can't take part in.
pub const CANT_FINISH: &str = "This sign-in can\u{2019}t be finished here.";
/// The vault couldn't be asked what is connected.
pub const UNCHECKED: &str = "Couldn\u{2019}t check what\u{2019}s connected.";
/// The key form's file field, its optional name, and its two buttons.
pub const CHOOSE_FILE: &str = "Choose file\u{2026}";
pub const NAME_PLACEHOLDER: &str = "Name (optional)";
pub const ADD: &str = "Add key";
pub const CANCEL: &str = "Cancel";

/// Whether a card's Connect section ends with [`NOTE`], which says each
/// service starts working once it is connected. An automation install's
/// card leaves it out: whether its version runs also depends on the vault
/// allowing the key uses the card lists.
pub fn card_note(card: &Card) -> bool {
    card.kind != "flow_install"
}

/// Display names for a generic MCP server's rows and sign-in steps. Held
/// apart from [`Need`], which identifies a need and its sign-in: a name
/// here is only for showing, so two rows may share one name and a name
/// arriving later changes no row's identity and opens or closes nothing.
/// Every other provider keeps the vault's name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Titles {
    /// By exact server address (`Need::resource`), each already checked
    /// for showing. The first entry for an address stands, so two packages
    /// sharing one address keep the first package's title. An entry with
    /// `None` records that the first package had no title to show.
    addresses: Vec<(String, Option<String>)>,
    /// The name in the heading of the page or card these rows stand on,
    /// for a server need whose address has no entry above.
    page: Option<String>,
}

impl Titles {
    /// The names a Catalog review's rows take from the plugins that need
    /// each server address. `listed` gives the public listing's title for
    /// an exact package and version when the page knows one.
    pub fn of_review(
        review: &crate::wire::projects::review::Review,
        listed: impl Fn(&str, &str) -> Option<String>,
    ) -> Self {
        let mut addresses: Vec<(String, Option<String>)> = Vec::new();
        for need in &review.needs {
            if need.provider != server::PROVIDER {
                continue;
            }
            let Some(resource) = &need.resource else {
                continue;
            };
            if addresses.iter().any(|(held, _)| held == resource) {
                continue;
            }
            let title = review_package_title(review, &need.package, &need.version, &listed);
            addresses.push((resource.clone(), clean_name(title)));
        }
        Self {
            addresses,
            page: None,
        }
    }

    /// The name a page or card outside a review gives its server rows: the
    /// title its heading shows for that connection.
    pub fn of_page(page: Option<String>) -> Self {
        Self {
            addresses: Vec::new(),
            page: clean_name(page),
        }
    }

    /// Whether a review's names include `address` (an entry with no title
    /// still counts, so a later package's title never replaces its host).
    pub fn names_address(&self, address: &str) -> bool {
        self.addresses.iter().any(|(held, _)| held == address)
    }

    /// The name a generic MCP server's `need` shows in its row, its tile,
    /// its lines and its sign-in panel.
    pub fn name(&self, need: &Need) -> String {
        server_name(self.candidate(need), need.resource.as_deref())
    }

    fn candidate(&self, need: &Need) -> Option<&str> {
        if let Some(resource) = need.resource.as_deref()
            && let Some((_, title)) = self.addresses.iter().find(|(held, _)| held == resource)
        {
            return title.as_deref();
        }
        self.page.as_deref()
    }
}

/// The title the review itself shows for `package` at `version`: the
/// heading's title when it is the reviewed release (its manifest's title,
/// else the listing's for that exact version), else the name on its plugin
/// card, which is the service's name from Service Connections. None when
/// the review shows only the package's name.
fn review_package_title(
    review: &crate::wire::projects::review::Review,
    package: &str,
    version: &str,
    listed: &impl Fn(&str, &str) -> Option<String>,
) -> Option<String> {
    use crate::wire::projects::review::{FactBody, SectionBody};

    let subject = &review.subject;
    let root_title = if subject.name == package && subject.version == version {
        subject
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty() && *title != package)
            .map(str::to_owned)
            .or_else(|| listed(package, version))
    } else {
        None
    };
    root_title.or_else(|| {
        review.sections.iter().find_map(|section| {
            let SectionBody::Facts(facts) = &section.body else {
                return None;
            };
            facts.iter().find_map(|fact| {
                if fact.package != package || fact.version != version {
                    return None;
                }
                let FactBody::Connector(connector) = &fact.body else {
                    return None;
                };
                let name = connector.connector.as_ref()?.name.as_str();
                (!name.trim().is_empty() && name != package).then(|| name.to_owned())
            })
        })
    })
}

fn clean_name(name: Option<String>) -> Option<String> {
    name.and_then(|name| usable_name(&name).map(str::to_owned))
}

/// A name fit to show in place of the vault's "MCP server": non-empty,
/// without control characters, and neither "MCP server" nor "mcp" in any
/// letter case.
fn usable_name(text: &str) -> Option<&str> {
    let text = text.trim();
    if text.is_empty()
        || text.chars().any(char::is_control)
        || text.eq_ignore_ascii_case(names::ANY_SERVER)
        || text.eq_ignore_ascii_case(server::PROVIDER)
    {
        return None;
    }
    Some(text)
}

/// The name a generic MCP server is shown under: `title` when usable, else
/// the host of `address` as written (the same host Sign-ins & keys names an
/// unnamed server by), else `address` itself, else "Server". Never "MCP
/// server" and never "mcp" alone.
pub fn server_name(title: Option<&str>, address: Option<&str>) -> String {
    title
        .and_then(usable_name)
        .or_else(|| address.and_then(names::written_host).and_then(usable_name))
        .or_else(|| {
            address
                .filter(|address| server::displayable(address))
                .and_then(usable_name)
        })
        .unwrap_or("Server")
        .to_owned()
}

/// The needs a Catalog review names. The review lists one entry per
/// provider and consumer; the card shows one row per provider and
/// reference, whichever modules share it, and for a generic MCP server one
/// row per exact address, in the review's order. Only identical needs are
/// merged. Another provider's address is left out: its sign-in is the
/// provider's own.
pub fn review_needs(needs: &[crate::wire::projects::review::Need]) -> Vec<Need> {
    distinct(needs.iter().map(|need| {
        Need {
            provider: need.provider.clone(),
            connect_ref: need.connect_ref.as_str().to_owned(),
            resource: need
                .resource
                .clone()
                .filter(|_| need.provider == server::PROVIDER),
        }
    }))
}

/// The providers the open cards need, as the vault is asked about them:
/// sorted, each once, at most as many as one `connect.describe` names.
fn providers(needs: &[Need]) -> Vec<String> {
    let mut providers: Vec<String> = needs.iter().map(|need| need.provider.clone()).collect();
    providers.sort();
    providers.dedup();
    providers.truncate(connect::MOST_PROVIDERS);
    providers
}

/// What one `connect.describe` covers: its providers, the generic MCP
/// server addresses it names, and the addresses it leaves unasked because
/// one describe names no more than [`MOST_RESOURCES`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Scope {
    providers: Vec<String>,
    resources: Vec<String>,
    over: Vec<String>,
}

impl Scope {
    /// The scope of `needs`: their providers, and each address a sign-in
    /// may be started for once, exactly as written, the first ones in the
    /// needs' order asked and the rest left over, each list then sorted.
    /// An address no sign-in may be started for is never asked about.
    fn of(needs: &[Need]) -> Self {
        let providers = providers(needs);
        let mut resources: Vec<String> = Vec::new();
        for need in needs {
            if need.provider == server::PROVIDER
                && let Some(resource) = &need.resource
                && server::admissible(resource)
                && !resources.contains(resource)
            {
                resources.push(resource.clone());
            }
        }
        let asked = if providers
            .iter()
            .any(|provider| provider == server::PROVIDER)
        {
            resources.len().min(MOST_RESOURCES)
        } else {
            0
        };
        let mut over = resources.split_off(asked);
        resources.sort();
        over.sort();
        Self {
            providers,
            resources,
            over,
        }
    }

    /// Whether an answer for this scope speaks for every provider and every
    /// address of `wanted`, if only to say an address went unasked.
    fn covers(&self, wanted: &Self) -> bool {
        wanted
            .providers
            .iter()
            .all(|provider| self.providers.contains(provider))
            && wanted
                .resources
                .iter()
                .chain(&wanted.over)
                .all(|resource| self.resources.contains(resource) || self.over.contains(resource))
    }
}

/// What the vault last said about the providers and server addresses the
/// open cards need, in every window.
#[derive(Default)]
pub struct Describe {
    asked: Option<Asked>,
    answer: Option<Answer>,
    serial: u64,
}

struct Asked {
    id: u64,
    scope: Scope,
    notices: u64,
}

enum Answer {
    Known {
        scope: Scope,
        answer: connect::Answer,
    },
    Failed {
        scope: Scope,
    },
}

/// One `connect.describe` to send; its reply comes back with its id.
pub struct DescribeRead {
    pub id: u64,
    pub request: Request,
}

impl Describe {
    /// The read to start, if any: when the providers or server addresses
    /// the open cards need differ from the last ask, or the Sign-ins & keys
    /// watch reported a change since (`notices` counts its reports). None
    /// while nothing is needed, or while the vault can't be reached.
    pub fn want(&mut self, needs: &[Need], notices: u64, connected: bool) -> Option<DescribeRead> {
        let scope = Scope::of(needs);
        if scope.providers.is_empty() || !connected {
            return None;
        }
        if self
            .asked
            .as_ref()
            .is_some_and(|asked| asked.scope == scope && asked.notices == notices)
        {
            return None;
        }
        let request = connect::describe_request(
            scope.providers.iter().map(String::as_str),
            scope.resources.iter().map(String::as_str),
        )?;
        self.serial += 1;
        self.asked = Some(Asked {
            id: self.serial,
            scope,
            notices,
        });
        Some(DescribeRead {
            id: self.serial,
            request,
        })
    }

    /// The vault's reply to the read `id`. A reply to a read since replaced
    /// changes nothing. True when what the rows show may have changed.
    pub fn reply(&mut self, id: u64, reply: Result<&[u8], &CallError>) -> bool {
        let Some(asked) = self.asked.as_ref().filter(|asked| asked.id == id) else {
            return false;
        };
        let scope = asked.scope.clone();
        let decoded = reply.map(connect::decode_describe);
        self.answer = Some(match decoded {
            Ok(Ok(answer)) => Answer::Known { scope, answer },
            Ok(Err(error)) => {
                crate::log_line!("connect.describe refused: {error:?}");
                Answer::Failed { scope }
            }
            Err(error) => {
                crate::log_line!(
                    "connect.describe: {}",
                    crate::wire::out_of_reach("The vault", error)
                );
                Answer::Failed { scope }
            }
        });
        true
    }

    /// No card with rows is open, or the connection changed: the next card
    /// asks again.
    pub fn forget(&mut self) {
        self.asked = None;
        self.answer = None;
    }

    /// Whether no read is asked and no answer is held, so forgetting would
    /// change nothing.
    pub fn idle(&self) -> bool {
        self.asked.is_none() && self.answer.is_none()
    }

    /// The page where a person makes `provider`'s key and the service's
    /// name, from the last good `connect.describe` answer still held. None
    /// while that answer is failed or has no safe address for the provider.
    pub fn key_page(&self, provider: &str) -> Option<(&str, &str)> {
        let Answer::Known { answer, .. } = self.answer.as_ref()? else {
            return None;
        };
        match answer.providers.get(provider)? {
            Described::Known(service) => {
                Some((service.key_url.as_deref()?, service.display_name.as_str()))
            }
            Described::PerAddress(_) | Described::Unknown => None,
        }
    }

    /// The vault's answer, keyed by provider, when it speaks for every
    /// provider and server address of `needs`; none while it is unread,
    /// failed, or was asked about other needs. The section's rows are drawn
    /// from the same answer under the same condition.
    pub fn answer(&self, needs: &[Need]) -> Option<&connect::Answer> {
        self.known(&Scope::of(needs)).map(|(_, answer)| answer)
    }

    /// The answer held and the scope it was asked for, when that scope
    /// covers `wanted`.
    fn known(&self, wanted: &Scope) -> Option<(&Scope, &connect::Answer)> {
        match &self.answer {
            Some(Answer::Known { scope, answer }) if scope.covers(wanted) => Some((scope, answer)),
            _ => None,
        }
    }
}

/// What the section shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// One row per need, once the vault answered for every provider and
    /// server address the card names. Empty before that, so the rows come
    /// all at once.
    pub rows: Vec<Row>,
    /// The vault couldn't be asked: the section says so, with no rows.
    pub unchecked: bool,
}

impl Section {
    /// Whether [`NOTE`] belongs under the rows: only while one of them still
    /// waits to be connected, since it says what happens until then.
    pub fn note(&self) -> bool {
        self.rows.iter().any(|row| row.end != End::Connected)
    }
}

/// The packages of a Catalog review whose Catalog picture stands for the
/// service of `need`: the plugins that need it, as the review lists them.
/// A flow or a persona that needs the service has a picture of its own,
/// which says nothing of the service.
pub fn service_plugins<'a>(
    review: &'a crate::wire::projects::review::Review,
    need: &Need,
) -> Vec<&'a str> {
    let mut names: Vec<&str> = Vec::new();
    for listed in &review.needs {
        let plugin = review
            .packages
            .iter()
            .any(|package| package.name == listed.package && package.kind == "plugin");
        if plugin
            && review_needs(std::slice::from_ref(listed)).contains(need)
            && !names.contains(&listed.package.as_str())
        {
            names.push(&listed.package);
        }
    }
    names
}

/// The Catalog's own plugin for the service `provider` signs in to, by the
/// name CortexKit gives such a plugin. A sign-in to a server by its address
/// names no service.
pub fn provider_plugin(provider: &str) -> Option<String> {
    (provider != server::PROVIDER).then(|| format!("@cortexkit/plugin-{provider}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub need: Need,
    /// The letter on the row's tile where the app has no logo of the
    /// service.
    pub initial: String,
    pub name: String,
    /// For a generic MCP server, its whole address, shown under the name as
    /// the review wrote it; None for every other row, and for an address
    /// that can't be shown safely.
    pub address: Option<String>,
    pub line: Option<String>,
    pub end: End,
}

/// What stands at the row's end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Connected,
    /// A sign-in the row started waits on the browser.
    Waiting,
    /// The provider takes a key: with the fields its key form asks for, or
    /// none when the vault's own key step asks for a single key. `media`
    /// says the provider's key row asks whether a new key also serves voice
    /// and media, so the row asks it before the key is sent.
    AddKey {
        fields: Vec<Field>,
        media: bool,
    },
    SignIn,
    /// The row's own step is open under it (a pasted code or a single key),
    /// or the provider can't be connected from here.
    Nothing,
}

/// The section for a card's `needs`, with generic MCP server rows named by
/// their address's host. Call [`section_named`] where the page or review
/// knows a title for them.
pub fn section(needs: &[Need], describe: &Describe, vault: &Vault) -> Section {
    section_named(needs, describe, vault, &Titles::default())
}

/// [`section`], naming each generic MCP server from `titles` (a plugin's
/// title, the page's heading title, or its host, in that order) rather than
/// the vault's one name for every server.
pub fn section_named(
    needs: &[Need],
    describe: &Describe,
    vault: &Vault,
    titles: &Titles,
) -> Section {
    let wanted = Scope::of(needs);
    if let Some((scope, answer)) = describe.known(&wanted) {
        return Section {
            rows: needs
                .iter()
                .map(|need| {
                    if need.provider == server::PROVIDER {
                        server_row(need, scope, answer, vault, titles)
                    } else {
                        row(need, answer.providers.get(&need.provider), vault)
                    }
                })
                .collect(),
            unchecked: false,
        };
    }
    match &describe.answer {
        Some(Answer::Failed { scope }) if scope.covers(&wanted) => Section {
            rows: Vec::new(),
            unchecked: true,
        },
        _ => Section {
            rows: Vec::new(),
            unchecked: false,
        },
    }
}

/// The need a page other than an install card signs in for when the
/// connection it shows names no sign-in or key but reaches the generic MCP
/// server at `url`: a sign-in to that exact address, kept under the page's
/// own reference `connect_ref`, which tells it from a card's need and is
/// never sent to the vault. None for an address a sign-in can't be started
/// for.
pub fn server_need(connect_ref: &str, url: &str) -> Option<Need> {
    server::admissible(url).then(|| Need {
        provider: server::PROVIDER.into(),
        connect_ref: connect_ref.into(),
        resource: Some(url.into()),
    })
}

/// What a page other than an install card shows while the sign-in it
/// started for `need` is open, if one is: the line and the end an install
/// card's row for the same need shows. `name` is the service's. Once the
/// sign-in ends without connecting, the page offers its sign-in again.
pub fn progress(need: &Need, name: &str, vault: &Vault) -> Option<(Option<String>, End)> {
    let shown;
    let name = if need.provider == server::PROVIDER {
        shown = server_name(Some(name), need.resource.as_deref());
        shown.as_str()
    } else {
        name
    };
    started(need, name, vault, || End::SignIn)
}

fn initial(name: &str) -> String {
    name.chars()
        .find(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_uppercase().collect())
        .unwrap_or_default()
}

fn row(need: &Need, described: Option<&Described>, vault: &Vault) -> Row {
    let service = match described {
        Some(Described::Known(service)) if service.mode != ProviderMode::Unknown => service,
        // A provider the vault doesn't know, or one whose way to connect
        // this app can't read.
        other => {
            let name = match other {
                Some(Described::Known(service)) => service.display_name.clone(),
                _ => need.provider.clone(),
            };
            return Row {
                need: need.clone(),
                initial: initial(&name),
                name,
                address: None,
                line: Some(CANT_CONNECT.into()),
                end: End::Nothing,
            };
        }
    };
    let name = service.display_name.clone();
    let (line, end) = state(need, service, vault);
    Row {
        need: need.clone(),
        initial: initial(&name),
        name,
        address: None,
        line,
        end,
    }
}

/// The row of a generic MCP server's address. Only the vault's answer for
/// that very address says whether it is connected; with no such answer
/// (the address went unasked past the limit, or the answer left it out or
/// couldn't be read) the row says it couldn't check, and with no address
/// a sign-in may be started for it says it can't connect. Neither offers a
/// button. A disconnected address offers Sign in… with no line under it.
fn server_row(
    need: &Need,
    scope: &Scope,
    answer: &connect::Answer,
    vault: &Vault,
    titles: &Titles,
) -> Row {
    let metadata = match answer.providers.get(server::PROVIDER) {
        Some(Described::PerAddress(metadata)) => Some(metadata),
        _ => None,
    };
    let name = titles.name(need);
    let shown = |(line, end): (Option<String>, End)| Row {
        need: need.clone(),
        initial: initial(&name),
        name: name.clone(),
        address: need
            .resource
            .clone()
            .filter(|resource| server::displayable(resource)),
        line,
        end,
    };
    let resource = need
        .resource
        .as_deref()
        .filter(|resource| server::admissible(resource));
    let (Some(resource), Some(_)) = (
        resource,
        metadata.filter(|metadata| metadata.mode == ProviderMode::Browser),
    ) else {
        return shown((Some(CANT_CONNECT.into()), End::Nothing));
    };
    let connected = scope
        .resources
        .iter()
        .any(|asked| asked == resource)
        .then(|| answer.resources.get(resource).copied())
        .flatten();
    let again = || {
        if connected.is_some() {
            End::SignIn
        } else {
            End::Nothing
        }
    };
    if let Some(started) = started(need, &name, vault, again) {
        return shown(started);
    }
    shown(match connected {
        Some(true) => (server_identity(resource, vault), End::Connected),
        Some(false) => (None, End::SignIn),
        None => (Some(UNCHECKED.into()), End::Nothing),
    })
}

/// Who a connected server address is signed in as: only when exactly one
/// generic MCP record in the Sign-ins & keys list was made for this very
/// address, that record can be used, and the vault or Service Connections
/// names who it is. Never guessed from an id, a label or a host, and never
/// the vault's code for the address, which stands where it knows no person.
fn server_identity(resource: &str, vault: &Vault) -> Option<String> {
    let rows = vault.rows()?;
    let mut made = rows.iter().filter(|row| {
        row.resource.as_deref() == Some(resource) && server::stored(row) != Stored::Ordinary
    });
    let entry = made.next()?;
    if made.next().is_some() || !matches!(server::stored(entry), Stored::Server { .. }) {
        return None;
    }
    entry
        .identity
        .as_deref()
        .filter(|identity| !identity.trim().is_empty() && !names::is_code(identity))
        .or_else(|| vault.names().account(entry))
        .map(|identity| format!("Signed in as {identity}"))
}

/// The button a row offers while nothing it started is open.
fn offer(need: &Need, service: &Service, vault: &Vault) -> (Option<String>, End) {
    if service.mode == ProviderMode::Key {
        let entry = vault.connect_key_entry(&need.provider);
        // A provider can default to browser sign-in. A key step needs the
        // exact key entry; a multi-field form uses key.create instead.
        if service.fields.is_empty() && entry.is_none_or(|entry| entry.id.is_empty()) {
            let line = if vault.providers_failure().is_some() {
                UNCHECKED
            } else if vault.providers().is_none() {
                NEEDS_KEY
            } else {
                CANT_CONNECT
            };
            return (Some(line.into()), End::Nothing);
        }
        (
            Some(NEEDS_KEY.into()),
            End::AddKey {
                fields: fields(entry, service),
                media: entry.is_some_and(|entry| entry.media_choice),
            },
        )
    } else {
        (Some(NEEDS_SIGN_IN.into()), End::SignIn)
    }
}

/// The fields a provider's key is saved with: the ones its key row in the
/// Sign-ins & keys catalog (`login.providers`) names, which `key.create`
/// takes, or the describe answer's while that list isn't read.
fn fields(entry: Option<&Provider>, service: &Service) -> Vec<Field> {
    entry
        .filter(|entry| !entry.fields.is_empty())
        .map_or_else(|| service.fields.clone(), |entry| entry.fields.clone())
}

/// What a row shows while the sign-in or key it started for this very need
/// is open, if one is: `name` is the service's, and `again` the button the
/// row offers once it ends without connecting.
fn started(
    need: &Need,
    name: &str,
    vault: &Vault,
    again: impl Fn() -> End,
) -> Option<(Option<String>, End)> {
    let panel = vault
        .panel()
        .filter(|panel| panel.connect() == Some(need))?;
    Some(match panel.phase() {
        PanelPhase::Starting | PanelPhase::Live(Mode::Loopback | Mode::Paste) => {
            (Some(SIGNING.into()), End::Waiting)
        }
        PanelPhase::Live(Mode::Device) => {
            // Without a page that carries the code, the person types it,
            // in the Sign-ins & keys place's own words.
            let line = match panel.device_code().filter(|_| !panel.code_in_page()) {
                Some(code) => format!("Type this code on {name}\u{2019}s page: {code}"),
                None => SIGNING.into(),
            };
            (Some(line), End::Waiting)
        }
        // The vault's own step for a single key: its field is open under
        // the row.
        PanelPhase::Live(Mode::Key) => (Some(NEEDS_KEY.into()), End::Nothing),
        // The row shows the saved account as it stands, and the question
        // whether to replace it stands under the row.
        PanelPhase::AccountChanged => return None,
        PanelPhase::Live(Mode::Unknown) | PanelPhase::UnknownMode => {
            (Some(CANT_FINISH.into()), again())
        }
        PanelPhase::Failed { .. } => (
            Some(
                panel
                    .problem()
                    .unwrap_or(crate::sign_ins::words::UNKNOWN_ENDING)
                    .into(),
            ),
            again(),
        ),
    })
}

fn state(need: &Need, service: &Service, vault: &Vault) -> (Option<String>, End) {
    // A connected service's row stays connected when a sign-in it started
    // ends without finishing: that sign-in only added permissions to an
    // account the vault keeps as it was.
    if let Some(started) = started(need, &service.display_name, vault, || {
        if service.connected {
            End::Connected
        } else {
            offer(need, service, vault).1
        }
    }) {
        return started;
    }
    if service.connected {
        return (connected_line(need, service, vault), End::Connected);
    }
    offer(need, service, vault)
}

/// Who or what a connected row is connected with, when the Sign-ins & keys
/// list has exactly one entry for the provider. With several, the row
/// doesn't guess which one the install uses.
fn connected_line(need: &Need, service: &Service, vault: &Vault) -> Option<String> {
    let rows = vault.rows()?;
    let mut entries = rows
        .iter()
        .filter(|row| row.provider.as_deref() == Some(need.provider.as_str()));
    let entry = entries.next()?;
    if entries.next().is_some() {
        return None;
    }
    if service.mode == ProviderMode::Key {
        let label = entry_label(&entry.id).unwrap_or(&service.display_name);
        Some(format!("Key: {label}"))
    } else {
        entry
            .identity
            .as_deref()
            .map(|identity| format!("Signed in as {identity}"))
    }
}

/// The size a file field allows, in the words a person reads.
pub fn size_words(bytes: u64) -> String {
    if bytes >= 1024 * 1024 && bytes.is_multiple_of(1024 * 1024) {
        format!("{} MB", bytes / (1024 * 1024))
    } else if bytes >= 1024 && bytes.is_multiple_of(1024) {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} bytes")
    }
}

/// The sentence under a file field whose chosen file is too large.
pub fn too_large(max_bytes: u64) -> String {
    format!("This file is larger than {}.", size_words(max_bytes))
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_data;
#[cfg(test)]
mod tests;
