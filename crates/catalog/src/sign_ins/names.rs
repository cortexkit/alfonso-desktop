//! What Sign-ins & keys calls each row of the vault, which picture its tile
//! shows, whose account it names, and in which order a section lists them.
//!
//! The vault calls every sign-in to an MCP server "MCP server", and a key it
//! has no provider for by the key's own id. Service Connections knows which
//! service uses such a sign-in, and the Catalog knows that service's title
//! and picture, so the page puts the three together here. A fact that isn't
//! there yet is replaced by the next best one, never by a guess.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::plans::plan_label;
use super::uses::{Section, sections};
use super::{Tile, row_tile, rows};
use crate::clock::Zone;
use crate::connect::provider_plugin;
use crate::panes::connection_rules::connections_for;
use crate::panes::settings::routing_page::paid_choice::account_of;
use crate::site_icons::host::website;
use crate::wire::cloud_catalog::browse::Package;
use crate::wire::connections::{Connection, Overview};
use crate::wire::connectors::{Connector, Kind};
use crate::wire::login::server::{self, ID_PREFIX, Stored};

/// The vault's name for any server's sign-in, which names no service.
pub(crate) const ANY_SERVER: &str = "MCP server";
/// The start of the id of a key kept for a server the person added by its
/// address; the host and the vault's code for the address follow it.
const SERVER_KEY: &str = "apikey:mcp-remote:";
/// The kinds an id starts with where the vault shows the id as a name.
const KINDS: [&str; 3] = ["apikey", "cookie", "oauth"];

/// Which kind of row stands for a server rather than for a provider.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Server {
    /// A sign-in to a generic MCP server.
    SignIn,
    /// A key for a server the person added by its address.
    Key,
}

fn server(row: &Connector) -> Option<Server> {
    if server::stored(row) != Stored::Ordinary {
        Some(Server::SignIn)
    } else if row.kind == Kind::ApiKey && row.id.starts_with(SERVER_KEY) {
        Some(Server::Key)
    } else {
        None
    }
}

/// The host in `text` when it is the vault's code for a server's address: a
/// host, `-` and eight hex digits.
fn coded_host(text: &str) -> Option<&str> {
    without_digits(text.trim()).filter(|host| {
        (host.contains('.') || *host == "localhost")
            && host
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    })
}

/// `text` without a `-` and eight hex digits at its end, when it has them.
fn without_digits(text: &str) -> Option<&str> {
    let (start, digits) = text.rsplit_once('-')?;
    let coded = digits.len() == 8 && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    (coded && !start.is_empty()).then_some(start)
}

/// Whether `text` is the vault's code for a server's address rather than
/// words for a person.
pub fn is_code(text: &str) -> bool {
    coded_host(text).is_some()
}

/// Whether `text` is the code of the very address `row` is for, which also
/// tells a code whose host has no dot.
fn is_code_of(row: &Connector, text: &str) -> bool {
    is_code(text)
        || row
            .resource
            .as_deref()
            .and_then(server::address_label)
            .is_some_and(|code| code == text.trim())
}

/// The host of `address` as written, without a user, a port or a path.
pub(crate) fn written_host(address: &str) -> Option<&str> {
    let (_, rest) = address.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let place = authority.rsplit_once('@').map_or(authority, |(_, at)| at);
    let host = if place.starts_with('[') {
        &place[..=place.find(']')?]
    } else {
        place.split(':').next()?
    };
    (!host.is_empty()).then_some(host)
}

/// The part of the row's id that follows its kind of server row.
fn id_tail(row: &Connector) -> Option<&str> {
    [ID_PREFIX, SERVER_KEY]
        .into_iter()
        .find_map(|prefix| row.id.strip_prefix(prefix))
        .filter(|tail| !tail.trim().is_empty())
}

/// The id without the kind it starts with, where that is one the person
/// would otherwise read in a name.
fn without_kind(id: &str) -> Option<&str> {
    let (kind, rest) = id.split_once(':')?;
    (KINDS.contains(&kind) && !rest.is_empty()).then_some(rest)
}

/// The id of the service `row` is a sign-in to or a key for. The vault gives it
/// beside a model provider's row; for any other service, such as GitHub or
/// Slack, only the row's own id says it: `apikey:github:work`.
pub fn service(row: &Connector) -> Option<&str> {
    row.fusiform_provider_id
        .as_deref()
        .or(row.provider.as_deref())
        .or_else(|| service_of_id(&row.id))
}

pub(super) fn service_of_id(id: &str) -> Option<&str> {
    without_kind(id)?.split(':').next()
}

/// The host of the server the row signs in to, where the vault says it.
pub fn host(row: &Connector) -> Option<&str> {
    row.resource.as_deref().and_then(written_host).or_else(|| {
        server(row)?;
        coded_host(id_tail(row)?)
    })
}

/// What to call the vault's row `id` while its list isn't here: the words the
/// id makes, "Anthropic (ada-home)" for `oauth:anthropic:ada-home`, or the
/// host of a server. None for a text that is no row's id.
pub fn of_id(id: &str) -> Option<String> {
    let server = [ID_PREFIX, SERVER_KEY]
        .into_iter()
        .find_map(|prefix| id.strip_prefix(prefix))
        .filter(|tail| !tail.is_empty());
    if let Some(tail) = server {
        return Some(without_digits(tail).unwrap_or(tail).to_owned());
    }
    let rest = without_kind(id)?;
    let (provider, label) = match rest.split_once(':') {
        Some((provider, label)) => (provider, Some(label).filter(|label| !label.is_empty())),
        None => (rest, None),
    };
    let provider = crate::analytics::provider_name(provider);
    Some(match label {
        Some(label) => format!("{provider} ({label})"),
        None => provider,
    })
}

/// The row's name from the vault's row alone: the host of a server, an id
/// without its kind and label, or the name the vault gives. Never the
/// vault's one name for every server.
pub fn vault_name(row: &Connector) -> &str {
    if server(row).is_some() {
        return host(row)
            .or_else(|| id_tail(row).map(|tail| without_digits(tail).unwrap_or(tail)))
            .or_else(|| without_kind(&row.id))
            .unwrap_or(&row.id);
    }
    let Some(rest) = without_kind(&row.id).filter(|_| row.name == row.id) else {
        return &row.name;
    };
    // The label stands on the row's second line, so the name leaves it out.
    match (rest.rsplit_once(':'), rows::label(row)) {
        (Some((name, last)), Some(label)) if last == label && !name.is_empty() => name,
        _ => rest,
    }
}

/// The row's name without what Service Connections and the Catalog know: a
/// company gateway's own name, otherwise [`vault_name`].
pub fn plain_name(row: &Connector) -> &str {
    row.gateway
        .as_ref()
        .map_or_else(|| vault_name(row), |gateway| gateway.name.as_str())
}

/// A picture for a row's tile that has to be fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture<'a> {
    /// The Catalog's picture of the plugin, by the digest that names it.
    Catalog(&'a str),
    /// The icon of this website.
    Website(&'a str),
}

/// What is known of one row that stands for a server.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Known {
    name: String,
    /// The name is the plugin's title in the Catalog's list.
    titled: bool,
    icon: Option<String>,
    website: Option<String>,
    account: Option<String>,
}

/// What the names come from, as last read.
#[derive(Clone, Copy, Default)]
pub struct Sources<'a> {
    pub overview: Option<&'a Overview>,
    /// The Catalog's list; `None` until it was read.
    pub packages: Option<&'a [Package]>,
    /// Changes whenever the window's copy of the overview or the list does.
    pub stamp: [u64; 2],
    /// A window shows the page, so its rows keep their places.
    pub showing: bool,
}

/// The names, pictures and places of the vault's rows.
#[derive(Default)]
pub struct Names {
    /// Only the rows that stand for a server: every other row is named by
    /// the vault's row alone.
    servers: BTreeMap<String, Known>,
    /// The Catalog's pictures of the plugins behind the other rows, where the
    /// app carries no logo of the service itself.
    icons: BTreeMap<String, String>,
    /// Each listed row's place in the order of the names.
    places: HashMap<String, usize>,
    /// What the rest was made from, so a poll with nothing new does nothing.
    made_from: Option<([u64; 2], u64, Option<String>)>,
    showing: bool,
}

impl Names {
    /// Takes `rows`, the vault's list read as number `list`, and what the
    /// other modules said since. True when a row's name, picture or place
    /// changed.
    ///
    /// While the page is shown its rows keep their places, even when one
    /// gets another name: they are put in order when the page opens and when
    /// a row comes or goes.
    pub(super) fn follow(&mut self, rows: &[Connector], list: u64, sources: Sources<'_>) -> bool {
        let made_from = Some((
            sources.stamp,
            list,
            sources.overview.map(|overview| overview.digest.clone()),
        ));
        let turned = self.showing != sources.showing;
        self.showing = sources.showing;
        if self.made_from == made_from && !turned {
            return false;
        }
        self.made_from = made_from;
        let servers = rows
            .iter()
            .filter_map(|row| Some((row.id.clone(), known(row, server(row)?, sources))))
            .collect();
        let mut changed = self.servers != servers;
        self.servers = servers;
        let icons = rows
            .iter()
            .filter(|row| server(row).is_none())
            .filter_map(|row| Some((row.id.clone(), plugin_icon(row, sources.packages?)?)))
            .collect();
        changed |= self.icons != icons;
        self.icons = icons;
        let same_rows = rows.len() == self.places.len()
            && rows.iter().all(|row| self.places.contains_key(&row.id));
        if turned || !sources.showing || !same_rows {
            let places = self.in_order(rows);
            changed |= self.places != places;
            self.places = places;
        }
        changed
    }

    fn in_order(&self, rows: &[Connector]) -> HashMap<String, usize> {
        let mut order: Vec<_> = rows
            .iter()
            .map(|row| {
                let words = |text: Option<&str>| text.unwrap_or_default().to_lowercase();
                (
                    words(Some(self.name(row))),
                    words(self.label(row)),
                    words(self.who(row)),
                    row.id.as_str(),
                )
            })
            .collect();
        order.sort();
        order
            .into_iter()
            .enumerate()
            .map(|(place, (.., id))| (id.to_owned(), place))
            .collect()
    }

    /// Where the row stands among the others of its section. Rows not placed
    /// yet follow the placed ones, in the vault's order.
    pub(super) fn place(&self, row: &Connector) -> usize {
        self.places.get(&row.id).copied().unwrap_or(usize::MAX)
    }

    /// The name the row shows.
    pub fn name<'a>(&'a self, row: &'a Connector) -> &'a str {
        self.servers
            .get(&row.id)
            .map_or_else(|| plain_name(row), |known| known.name.as_str())
    }

    /// The row's name when it is a plugin's title from the Catalog's list.
    pub fn title(&self, row: &Connector) -> Option<&str> {
        self.servers
            .get(&row.id)
            .filter(|known| known.titled)
            .map(|known| known.name.as_str())
    }

    /// The name of the provider behind the row, for sentences about it:
    /// `catalog_name`, Model Catalog's name for it, when there is one.
    pub fn provider<'a>(&'a self, row: &'a Connector, catalog_name: Option<&'a str>) -> &'a str {
        match (&row.fusiform_provider_id, catalog_name) {
            (Some(_), Some(name)) if !name.is_empty() => name,
            _ if self.servers.contains_key(&row.id) => self.name(row),
            _ => vault_name(row),
        }
    }

    /// The account a sign-in is for. Never the vault's code for a server:
    /// the account Service Connections names takes its place.
    pub fn account<'a>(&'a self, row: &'a Connector) -> Option<&'a str> {
        if row.kind != Kind::Account {
            return None;
        }
        if server(row).is_some() {
            return self.servers.get(&row.id)?.account.as_deref();
        }
        row.identity
            .as_deref()
            .filter(|identity| !is_code_of(row, identity))
    }

    /// What the row says under its name about whose it is: the account, or
    /// what kind of key it is.
    pub fn who<'a>(&'a self, row: &'a Connector) -> Option<&'a str> {
        if row.kind == Kind::Account && rows::caption(row) == rows::identity(row) {
            self.account(row)
        } else {
            rows::caption(row)
        }
    }

    /// The label the person gave the row, unless it is the vault's code for
    /// a server or repeats what the row already says.
    pub fn label<'a>(&self, row: &'a Connector) -> Option<&'a str> {
        rows::label(row)
            .filter(|label| !is_code_of(row, label))
            .filter(|label| {
                server(row).is_none()
                    || (*label != self.name(row) && self.account(row) != Some(label))
            })
    }

    /// The picture to fetch for the row's tile. None where the app has the
    /// provider's own mark, so no website is asked for one.
    pub fn picture(&self, row: &Connector) -> Option<Picture<'_>> {
        let Some(known) = self.servers.get(&row.id) else {
            return self.icons.get(&row.id).map(|icon| Picture::Catalog(icon));
        };
        if let Some(icon) = &known.icon {
            return Some(Picture::Catalog(icon));
        }
        if matches!(row_tile(row, &known.name), Tile::Logo(_)) {
            return None;
        }
        known.website.as_deref().map(Picture::Website)
    }

    /// The listings that another of their section can't be told from by
    /// `line`, everything a row says, and whose server's host tells more.
    /// Each shows its [`host`] on its second line too.
    pub fn alike(
        &self,
        rows: &[Connector],
        line: impl Fn(&Connector) -> String,
    ) -> BTreeSet<(Section, String)> {
        let mut named: HashMap<(Section, &str), Vec<&Connector>> = HashMap::new();
        for row in rows {
            for section in sections(row) {
                named
                    .entry((section, self.name(row)))
                    .or_default()
                    .push(row);
            }
        }
        let mut alike = BTreeSet::new();
        for ((section, _), rows) in named {
            if rows.len() < 2 || rows.iter().all(|row| host(row).is_none()) {
                continue;
            }
            let lines: Vec<_> = rows.iter().map(|row| line(row)).collect();
            for (at, row) in rows.iter().enumerate() {
                let same = lines.iter().filter(|other| **other == lines[at]).count() > 1;
                if same && host(row).is_some_and(|host| !lines[at].contains(host)) {
                    alike.insert((section, row.id.clone()));
                }
            }
        }
        alike
    }
}

/// What `of` gives for the connections of `used`, without what names
/// nothing to a person.
fn told<'a>(
    used: &[&'a Connection],
    of: impl Fn(&'a Connection) -> Option<&'a str>,
) -> impl Iterator<Item = &'a str> {
    used.iter()
        .filter_map(move |connection| of(connection))
        .filter(|value| !value.trim().is_empty() && *value != ANY_SERVER && !is_code(value))
}

/// The one value they all give. None when two differ: neither stands for
/// the row then.
fn agreed<'a>(mut values: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

fn known(row: &Connector, kind: Server, sources: Sources<'_>) -> Known {
    let used = sources
        .overview
        .map_or_else(Vec::new, |overview| connections_for(overview, &row.id));
    let plugin = used
        .first()
        .and_then(|connection| connection.plugin.as_deref())
        .filter(|plugin| {
            kind == Server::SignIn
                && used.iter().all(|connection| {
                    !connection.added() && connection.plugin.as_deref() == Some(*plugin)
                })
        });
    let package = plugin.and_then(|plugin| {
        sources
            .packages?
            .iter()
            .find(|package| package.name == plugin)
    });
    let title = package
        .and_then(|package| package.title.as_deref())
        .filter(|title| !title.trim().is_empty());
    let mut names = told(&used, |connection| connection.name.as_deref());
    let own = if plugin.is_some() {
        names.next()
    } else {
        agreed(names)
    };
    // A key of this kind is only ever kept for an added server. A sign-in
    // counts as one once Service Connections says so of all that use it.
    let added = kind == Server::Key
        || (!used.is_empty() && used.iter().all(|connection| connection.added()));
    let name = title.or(own).unwrap_or_else(|| vault_name(row)).to_owned();
    Known {
        titled: title.is_some(),
        icon: package.and_then(|package| package.icon.clone()),
        website: added
            .then(|| {
                used.iter()
                    .find_map(|connection| written_host(connection.url.as_deref()?))
                    .or_else(|| host(row))
            })
            .flatten()
            .and_then(site_of),
        account: (kind == Server::SignIn)
            .then(|| agreed(told(&used, |connection| connection.account.as_deref())))
            .flatten()
            .filter(|account| *account != name)
            .map(str::to_owned),
        name,
    }
}

/// The Catalog's picture of its own plugin for the service `row` is a sign-in
/// to or a key for, where the app carries no logo of that service: "Slack" and
/// its key then look as the plugin does in the Catalog.
fn plugin_icon(row: &Connector, packages: &[Package]) -> Option<String> {
    if !matches!(row_tile(row, plain_name(row)), Tile::Initial(_)) {
        return None;
    }
    let plugin = provider_plugin(service(row)?)?;
    let package = packages.iter().find(|package| package.name == plugin)?;
    package.icon.clone()
}

/// The website whose icon stands for the server at `host`: the host without
/// a leading `mcp.` or `api.`, which name the server and not the site. None
/// for a host no icon may be asked of.
fn site_of(host: &str) -> Option<String> {
    let host = host.to_ascii_lowercase();
    ["mcp.", "api."]
        .into_iter()
        .find_map(|start| host.strip_prefix(start))
        // `mcp.example` is a site of its own: nothing is left without its start.
        .and_then(website)
        .or_else(|| website(&host))
}

/// The kind words on a key's second line that name its kind rather than
/// anything that tells one key from another.
const KEY_KIND: &str = "API key";

/// The names Sign-ins & keys gives the vault rows behind routing's account
/// ids, by routing's `account_id`. `accounts` pairs each `account_id` with
/// the plan routing lists it under.
///
/// A row is the one whose `account_id` equals routing's, or whose own `id`
/// does (routing names an entry without an `account_id` by its `id`, and
/// [`account_of`] says how the two stand together). A found row is called by
/// its label if it has one, else by its name with what tells it apart from
/// another key of the same service on Sign-ins & keys' second line. Where
/// two accounts of one plan would still read the same, each gets what tells
/// them apart on the row. Ids with no matching row are left out, so the
/// caller keeps showing the id. A label routing gives of its own is the
/// caller's to put ahead of these.
pub fn account_names(
    accounts: &[(&str, &str)],
    rows: &[Connector],
    names: &Names,
    now_ms: i64,
    zone: Zone,
) -> HashMap<String, String> {
    struct Found<'a> {
        account: String,
        plan: String,
        row: &'a Connector,
        base: String,
        /// Every row fact that could tell two alike rows apart.
        more: Vec<String>,
        first: String,
    }

    let line = |row: &Connector| {
        let added = row.added_at_ms.and_then(|ms| rows::added(ms, now_ms, zone));
        [
            Some(names.name(row)),
            row.this_computer_only
                .then_some(super::this_computer_only::MARK),
            names.who(row),
            names.label(row),
            added.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
    };
    // As on Sign-ins & keys, a row shows its server's host on its second line
    // when rows of one name in a section cannot be told apart without it.
    let alike = names.alike(rows, line);

    let mut seen = HashSet::new();
    let found: Vec<Found<'_>> = accounts
        .iter()
        .filter(|(id, _)| seen.insert(*id))
        .filter_map(|&(id, plan)| {
            let row = rows
                .iter()
                .find(|row| account_of(row.account_id.as_deref(), &row.id) == id || row.id == id)?;
            Some((id, plan, row))
        })
        .map(|(account, plan, row)| {
            let label = names.label(row);
            let title = names.name(row);
            let base = label.unwrap_or(title);
            let who = names.who(row).filter(|who| {
                !who.trim().is_empty() && *who != KEY_KIND && *who != base && *who != title
            });
            let added = row.added_at_ms.and_then(|ms| rows::added(ms, now_ms, zone));
            let host_shown = sections(row)
                .into_iter()
                .any(|section| alike.iter().any(|(s, id)| *s == section && id == &row.id));
            let row_host = host(row);
            let line_host = host_shown.then_some(row_host).flatten();

            let mut detail: Vec<String> = Vec::new();
            for part in [who.map(str::to_owned), added, line_host.map(str::to_owned)]
                .into_iter()
                .flatten()
            {
                if part != base && !detail.contains(&part) {
                    detail.push(part);
                }
            }
            let mut more = detail.clone();
            for part in [
                row_host.map(str::to_owned),
                plan_label(row).map(str::to_owned),
                row.this_computer_only
                    .then(|| super::this_computer_only::MARK.to_owned()),
            ]
            .into_iter()
            .flatten()
            {
                if part != base && !more.contains(&part) {
                    more.push(part);
                }
            }
            let first = if label.is_none() && !detail.is_empty() {
                let peer = rows
                    .iter()
                    .any(|other| other.id != row.id && names.name(other) == title);
                if peer {
                    format!("{base} · {}", detail.join(" · "))
                } else {
                    base.to_owned()
                }
            } else {
                base.to_owned()
            };
            Found {
                account: account.to_owned(),
                plan: plan.to_owned(),
                row,
                base: base.to_owned(),
                more,
                first,
            }
        })
        .collect();

    let mut values: Vec<String> = found.iter().map(|entry| entry.first.clone()).collect();
    let collides = |values: &[String], group: &[usize], at: usize| {
        group
            .iter()
            .filter(|&&other| values[other] == values[at])
            .count()
            > 1
    };
    let plans: BTreeSet<&str> = found.iter().map(|entry| entry.plan.as_str()).collect();
    for plan in plans {
        let group: Vec<usize> = found
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.plan == plan)
            .map(|(at, _)| at)
            .collect();
        let still: Vec<usize> = group
            .iter()
            .copied()
            .filter(|&at| collides(&values, &group, at))
            .collect();
        for &at in &still {
            let entry = &found[at];
            values[at] = if entry.more.is_empty() {
                entry.base.clone()
            } else {
                format!("{} · {}", entry.base, entry.more.join(" · "))
            };
        }
        let again: Vec<usize> = group
            .iter()
            .copied()
            .filter(|&at| collides(&values, &group, at))
            .collect();
        for at in again {
            values[at] = format!("{} ({})", values[at], found[at].row.id);
        }
        // Two routing ids can only still read the same here if they matched
        // one and the same row; then routing's own id separates them.
        let last: Vec<usize> = group
            .iter()
            .copied()
            .filter(|&at| collides(&values, &group, at))
            .collect();
        for at in last {
            values[at] = format!("{} ({})", values[at], found[at].account);
        }
    }

    found
        .iter()
        .map(|entry| entry.account.as_str())
        .zip(values)
        .map(|(account, value)| (account.to_owned(), value))
        .collect()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod account_tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::wire::connectors::decode_list;

    const NOW: i64 = 1_798_200_000_000;
    const DAY: i64 = 86_400_000;

    fn key(id: &str, name: &str, label: Option<&str>) -> Value {
        json!({
            "id": id, "incarnation": "1", "kind": "api_key", "name": name,
            "label": label, "category": "ai_models", "status": {"state": "ok"},
            "setup": [], "permissions": [],
        })
    }

    fn rows_of(values: Vec<Value>) -> Vec<Connector> {
        decode_list(&serde_json::to_vec(&json!({"result": {"rows": values}})).unwrap()).unwrap()
    }

    fn vault_names(rows: &[Connector]) -> Names {
        let mut names = Names::default();
        names.follow(
            rows,
            1,
            Sources {
                overview: None,
                packages: None,
                stamp: [0; 2],
                showing: true,
            },
        );
        names
    }

    fn named(accounts: &[(&str, &str)], rows: &[Connector]) -> HashMap<String, String> {
        account_names(accounts, rows, &vault_names(rows), NOW, Zone::Utc)
    }

    #[test]
    fn a_row_is_found_by_its_account_id_or_its_own_id() {
        let mut provider_id = key("apikey:xai:aaa", "xAI", None);
        provider_id["account_id"] = json!("acct-xai-a");
        let by_id_only = key("apikey:openai:bbb", "OpenAI", Some("Studio"));
        let mut both = key("apikey:openai:ccc", "OpenAI", Some("Personal"));
        both["account_id"] = json!("acct-openai-c");
        let rows = rows_of(vec![provider_id, by_id_only, both]);

        let got = named(
            &[
                ("acct-xai-a", "xai"),
                ("apikey:openai:bbb", "openai"),
                // Matched by its row id although the row also has an account_id.
                ("apikey:openai:ccc", "openai"),
                ("apikey:xai:not-in-the-vault", "xai"),
            ],
            &rows,
        );
        assert_eq!(got.get("acct-xai-a").map(String::as_str), Some("xAI"));
        assert_eq!(
            got.get("apikey:openai:bbb").map(String::as_str),
            Some("Studio")
        );
        assert_eq!(
            got.get("apikey:openai:ccc").map(String::as_str),
            Some("Personal")
        );
        assert!(!got.contains_key("apikey:xai:not-in-the-vault"));
    }

    #[test]
    fn the_label_stands_first_then_the_name_with_what_tells_keys_apart() {
        let mut one = key("apikey:xai:one", "xAI", Some("Studio"));
        one["added_at_ms"] = json!(NOW - 10 * DAY);
        let mut two = key("apikey:xai:two", "xAI", None);
        two["added_at_ms"] = json!(NOW - 2 * DAY);
        // A third key without an account label on another service has no peer
        // of that service name, so its name alone stands.
        let mut alone = key("apikey:openai:only", "OpenAI", None);
        alone["added_at_ms"] = json!(NOW - 5 * DAY);
        // Two sign-ins to one service with no label show whose they are.
        let sign_in = |id: &str, who: &str| {
            json!({
                "id": id, "incarnation": "1", "kind": "account", "name": "Claude",
                "identity": who, "category": "ai_models", "status": {"state": "ok"},
                "setup": [], "permissions": [],
            })
        };
        let rows = rows_of(vec![
            one,
            two,
            alone,
            sign_in("oauth:anthropic:1", "person@example.com"),
            sign_in("oauth:anthropic:2", "work@example.com"),
        ]);

        let got = named(
            &[
                ("apikey:xai:one", "xai"),
                ("apikey:xai:two", "xai"),
                ("apikey:openai:only", "openai"),
                ("oauth:anthropic:1", "anthropic"),
                ("oauth:anthropic:2", "anthropic"),
            ],
            &rows,
        );
        assert_eq!(
            got.get("apikey:xai:one").map(String::as_str),
            Some("Studio")
        );
        let expected_two = format!(
            "xAI · {}",
            rows::added(NOW - 2 * DAY, NOW, Zone::Utc).unwrap()
        );
        assert_eq!(
            got.get("apikey:xai:two").map(String::as_str),
            Some(expected_two.as_str())
        );
        assert_eq!(
            got.get("apikey:openai:only").map(String::as_str),
            Some("OpenAI")
        );
        let first = got.get("oauth:anthropic:1").unwrap();
        let second = got.get("oauth:anthropic:2").unwrap();
        assert!(
            first.contains("person@example.com") && first.starts_with("Claude"),
            "{first}"
        );
        assert!(
            second.contains("work@example.com") && second.starts_with("Claude"),
            "{second}"
        );
        assert_ne!(first, second);
    }

    #[test]
    fn two_alike_in_one_plan_get_what_tells_them_apart_there() {
        // No label, no date added, same name and category: the second line
        // has nothing that separates them either.
        let rows = rows_of(vec![
            key("apikey:xai:1111", "xAI", None),
            key("apikey:xai:2222", "xAI", None),
        ]);
        let got = named(
            &[("apikey:xai:1111", "xai"), ("apikey:xai:2222", "xai")],
            &rows,
        );
        assert_ne!(got["apikey:xai:1111"], got["apikey:xai:2222"]);
        assert!(
            got["apikey:xai:1111"].contains("apikey:xai:1111"),
            "{}",
            got["apikey:xai:1111"]
        );
        assert!(
            got["apikey:xai:2222"].contains("apikey:xai:2222"),
            "{}",
            got["apikey:xai:2222"]
        );

        // In two different plans they don't share a card, so the plain name
        // still stands for both.
        let separate = named(
            &[("apikey:xai:1111", "one"), ("apikey:xai:2222", "two")],
            &rows,
        );
        assert_eq!(separate["apikey:xai:1111"], "xAI");
        assert_eq!(separate["apikey:xai:2222"], "xAI");
    }

    #[test]
    fn two_keys_with_one_label_in_one_plan_are_told_apart() {
        let rows = rows_of(vec![
            key("apikey:xai:aa", "xAI", Some("work")),
            key("apikey:xai:bb", "xAI", Some("work")),
        ]);
        let got = named(&[("apikey:xai:aa", "xai"), ("apikey:xai:bb", "xai")], &rows);
        assert_ne!(got["apikey:xai:aa"], got["apikey:xai:bb"]);
        assert!(
            got["apikey:xai:aa"].starts_with("work"),
            "{}",
            got["apikey:xai:aa"]
        );
        assert!(
            got["apikey:xai:bb"].starts_with("work"),
            "{}",
            got["apikey:xai:bb"]
        );
    }
}
