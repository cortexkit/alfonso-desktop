//! The services Service Connections reaches: under an opened sign-in or key,
//! the ones that use it; and in a group below everything saved, the ones
//! that need no sign-in. Each line opens the rules for its own connection,
//! never another's that shares its key or its name.

use alfonso_core::panes::connection_rules::{self as rules, RULES_AND_HISTORY, connections_for};
use alfonso_core::panes::connections::Shown as Health;
use alfonso_core::sign_ins::uses::Listing;
use alfonso_core::sign_ins::{names, purposes};
use alfonso_core::wire::connections::{Connection, Overview};
use alfonso_core::wire::connectors::Connector;
use rune::{El, Tx, col, el, row};

use super::list::{ROW, command};
use super::outside::Below;
use super::row_key;
use crate::holder::pane_key;
use crate::panes::flows::line;
use crate::shown::Shown;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S4, S8, S12};
use crate::ui::{REGULAR, SEMIBOLD};

/// The heading over the services under an opened sign-in or key.
pub(super) const SERVICES: &str = "Services";
/// The sizes of the small heading and of the words of the list an opened
/// row already draws of the access it gave (`detail.rs`), which the
/// services match. `ui::scale` has no name for either size.
const HEADING_SIZE: f32 = 12.;
const WORDS_SIZE: f32 = 13.;
/// How round the first and last cards of a group of the list are, as the
/// list's own cards (`list.rs`).
const CARD_CORNER: f32 = 10.;

#[derive(Clone, PartialEq, Eq)]
pub(in crate::panes) struct Service {
    /// Tells the service's line apart from the others' in the window's keys.
    pub(in crate::panes) id: String,
    /// The service's name, drawn exactly as given.
    pub(in crate::panes) name: String,
    /// The account label, if supplied and more than the vault's code for a
    /// server.
    pub(super) account: Option<String>,
    /// What tells it from the others of its name, which it shares one row
    /// with. None for a service with a row of its own.
    pub(super) purpose: Option<String>,
    /// How it stands, said beside its purpose or its own service line.
    health: Option<Health>,
}

impl Service {
    /// Whether `other` is the same line. How a service stands may change
    /// under a press without making it another.
    pub(in crate::panes) fn same_line(&self, other: &Self) -> bool {
        (&self.id, &self.name, &self.account, &self.purpose)
            == (&other.id, &other.name, &other.account, &other.purpose)
    }
}

/// The connection's own name, unless it gave none.
fn own_name(connection: &Connection) -> Option<&str> {
    connection
        .name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
}

/// The services that use the sign-in or key. Several that share one row are
/// next to each other, each with its purpose.
pub(super) fn for_row(s: &App, connector: &Connector) -> Vec<Service> {
    let Some(overview) = s.data.connections.overview.as_ref() else {
        return Vec::new();
    };
    let named = s.panes.sign_ins.vault.names();
    let services = connections_for(overview, &connector.id)
        .into_iter()
        .map(|connection| {
            // Search connections can carry an internal adapter name. Prefer
            // the search key’s public label for the matching provider.
            let search = overview.search.iter().any(|search| {
                search.credential.as_ref() == Some(&connector.id)
                    && search.connection_id.as_ref() == Some(&connection.connection_id)
            });
            // A server's sign-in is called by its plugin's title, and so is
            // the one service under it.
            let name = named
                .title(connector)
                .or_else(|| own_name(connection).filter(|_| !search))
                .unwrap_or_else(|| named.name(connector));
            (name, connection)
        });
    let mut listed = Vec::new();
    for row in purposes::rows(services) {
        let shared = row.shared();
        listed.extend(row.connections.iter().map(|connection| {
            Service {
                purpose: connection.purpose.clone().filter(|_| shared),
                health: Health::of(connection.state)
                    .filter(|health| shared || *health == Health::NotWorking),
                ..service(connection, row.name)
            }
        }));
    }
    listed
}

fn service(connection: &Connection, name: &str) -> Service {
    Service {
        id: connection.connection_id.clone(),
        name: name.to_owned(),
        account: connection
            .account
            .clone()
            .filter(|account| !names::is_code(account)),
        purpose: None,
        health: None,
    }
}

/// What the page calls a connection that needs no sign-in: its own name, or
/// the title of its plugin where the app has already read the Catalog's
/// list. None when it has neither. A search provider's connection carries
/// an internal adapter name, which the page never shows, so its own name
/// counts as none.
fn free_name<'a>(s: &'a App, overview: &Overview, connection: &'a Connection) -> Option<&'a str> {
    let search = overview
        .search
        .iter()
        .any(|search| search.connection_id.as_ref() == Some(&connection.connection_id));
    own_name(connection).filter(|_| !search).or_else(|| {
        let plugin = connection.plugin.as_deref()?;
        s.data
            .cloud_catalog
            .packages
            .iter()
            .flatten()
            .find(|package| package.name == plugin)?
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty())
    })
}

/// The services that need no sign-in, in the overview's order, whatever is
/// searched for. One with no name to show is left out, and
/// [`log_unnamed`] says so.
pub(super) fn without_sign_in(s: &App) -> Vec<Service> {
    let Some(overview) = s.data.connections.overview.as_ref() else {
        return Vec::new();
    };
    rules::without_sign_in(overview)
        .into_iter()
        .filter_map(|connection| Some(service(connection, free_name(s, overview, connection)?)))
        .collect()
}

/// A connection the Catalog can open just as Sign-ins & keys does: under a
/// saved credential (whether its row is open or not), or in the list of
/// services that need no sign-in.
pub(in crate::panes) fn for_connection<'a>(
    s: &'a App,
    connection: &Connection,
) -> Option<(Service, Option<&'a Connector>)> {
    let id = &connection.connection_id;
    let credential = connection.credential.as_deref().or_else(|| {
        s.data
            .connections
            .overview
            .as_ref()?
            .search
            .iter()
            .find_map(|row| {
                (row.connection_id.as_ref() == Some(id))
                    .then_some(row.credential.as_deref())
                    .flatten()
            })
    });
    if let Some(credential) = credential {
        let row = s
            .panes
            .sign_ins
            .vault
            .rows()?
            .iter()
            .find(|row| row.id == credential)?;
        let service = for_row(s, row)
            .into_iter()
            .find(|service| &service.id == id)?;
        Some((service, Some(row)))
    } else {
        without_sign_in(s)
            .into_iter()
            .find(|service| &service.id == id)
            .map(|service| (service, None))
    }
}

/// Says once in the log, for each service the page leaves out for want of a
/// name, that it does, while a window shows the page.
pub(super) fn log_unnamed(s: &mut App) {
    if super::windows_showing(s).is_empty() {
        return;
    }
    let Some(overview) = Shown::peek(&s.data.connections).overview.as_ref() else {
        return;
    };
    let logged = &Shown::peek(&s.panes.sign_ins).unnamed_logged;
    let new: Vec<String> = rules::without_sign_in(overview)
        .into_iter()
        .filter(|connection| !logged.contains(&connection.connection_id))
        .filter(|connection| free_name(s, overview, connection).is_none())
        .map(|connection| connection.connection_id.clone())
        .collect();
    for id in new {
        alfonso_core::log_line!(
            "sign-ins page: a service that needs no sign-in has no name and is not listed"
        );
        Shown::quiet(&mut s.panes.sign_ins)
            .unnamed_logged
            .insert(id);
    }
}

/// The service lines under an open sign-in or key, and whether they already
/// say a connection isn't working, so the sign-in's row needn't repeat it.
pub(super) fn linked(
    s: &App,
    pane: u64,
    at: &Listing,
    connector: &Connector,
    narrow: bool,
) -> Option<(El, bool)> {
    let services = for_row(s, connector);
    if services.is_empty() {
        return None;
    }
    let shown = shown_accounts(s, connector);
    let key = services_key(pane, at);
    let not_working = services
        .iter()
        .any(|service| service.health == Some(Health::NotWorking));
    Some((
        col()
            .key(key.clone())
            .min_w(0.)
            .pt(S8)
            .child(line(SERVICES, HEADING_SIZE, SEMIBOLD, s.palette.ink_2).role("heading"))
            .children(
                services
                    .chunk_by(|one, next| one.purpose.is_some() && one.name == next.name)
                    .enumerate()
                    .map(|(index, row)| {
                        let line = |service: &Service| {
                            service_line(
                                s,
                                format!("{key}-{}", service.id),
                                service,
                                &shown,
                                narrow,
                                false,
                                Some(&connector.id),
                            )
                        };
                        let drawn = match row {
                            [one] if one.purpose.is_none() => line(one),
                            _ => shared_row(s, &key, row, line),
                        };
                        drawn
                            .py(S8)
                            .border_sides(
                                [if index > 0 { 1. } else { 0. }, 0., 0., 0.],
                                s.palette.rule,
                            )
                            .border_layout()
                    }),
            ),
        not_working,
    ))
}

/// The one row of the connections `services`, which share a name: the name,
/// the state of the one that needs the person most (unless the purpose
/// already says what isn't working), and under it each connection's own `line`.
fn shared_row(s: &App, key: &str, services: &[Service], line: impl Fn(&Service) -> El) -> El {
    let p = &s.palette;
    let name = &services[0].name;
    let health = services
        .iter()
        .filter_map(|service| service.health)
        .filter(|health| health.warns())
        .max()
        .filter(|health| *health != Health::NotWorking);
    let key = format!("{key}-shared-{}", services[0].id);
    col()
        .key(key.clone())
        .role("group")
        .label(name.clone())
        .min_w(0.)
        .gap(S4)
        .child(
            row()
                .min_w(0.)
                .center_y()
                .flex_wrap()
                .gaps(S4, S8)
                .child(words(name, p.ink, SEMIBOLD).key(format!("{key}-name")))
                .children(
                    health.and_then(|health| {
                        Some(state_words(s, health)?.key(format!("{key}-state")))
                    }),
                ),
        )
        .children(services.iter().map(|service| line(service).pl(S12)))
}

/// How a connection stands, in the ink a list row says it in. Nothing for a
/// working one.
fn state_words(s: &App, health: Health) -> Option<El> {
    let p = &s.palette;
    let ink = if health.warns() {
        p.page_warning
    } else {
        p.ink_3
    };
    Some(words(health.row_words()?, ink, REGULAR))
}

fn words(text: &str, ink: rune::Color, weight: f32) -> El {
    line(text, WORDS_SIZE, weight, ink)
        .min_w(0.)
        .shrink()
        .wrap_anywhere()
}

/// The key of the services under the open listing `at`.
pub(super) fn services_key(pane: u64, at: &Listing) -> String {
    format!("{}-services", row_key(pane, at))
}

/// The key of the service `id` in the list's group of services that need
/// no sign-in.
pub(super) fn free_key(pane: u64, id: &str) -> String {
    format!("sign-ins-{pane}-free-{id}")
}

/// The key of that service's line on its card, which its button's starts
/// with. The card itself takes the list's key for the row.
fn free_line_key(pane: u64, id: &str) -> String {
    format!("{}-line", free_key(pane, id))
}

/// The card of a service that needs no sign-in: its line alone, on a card
/// as the list's own are drawn, with nothing that acts on a key. `narrow`
/// is the list's narrow layout, and `picked` that the arrow keys are on it.
pub(super) fn free_card(
    s: &InWindow,
    pane: u64,
    service: &Service,
    first: bool,
    last: bool,
    narrow: bool,
    picked: bool,
) -> El {
    let p = &s.palette;
    let corner = |rounded: bool| if rounded { CARD_CORNER } else { 0. };
    col()
        .role("listitem")
        .label(service_words(service))
        .min_w(0.)
        .w_full()
        .corners([corner(first), corner(first), corner(last), corner(last)])
        .fill(if picked && crate::panes::shows_ring(s, pane) {
            p.sheet_2
        } else {
            p.sheet
        })
        .children((!first).then(|| el().h(1.).w_full().fill(p.rule).a11y_hidden()))
        .child(
            service_line(
                s,
                free_line_key(pane, &service.id),
                service,
                &[],
                narrow,
                picked,
                None,
            )
            .min_h(ROW - 1.)
            .px(S12)
            .py(S12),
        )
}

/// Return on the picked service that needs no sign-in: its button's press.
/// The keyboard goes back to the list, where it was, once the dialog closes.
pub(super) fn open_picked(s: &mut App, pane: u64, id: &str, tx: &mut Tx) {
    if let Some(service) = without_sign_in(s)
        .into_iter()
        .find(|service| service.id == id)
    {
        open_rules(s, &service, pane_key(pane), tx);
    }
}

/// Opens the rules and history of `service`'s own connection. `from` takes
/// the keyboard back once the dialog closes.
pub(in crate::panes) fn open_rules(s: &mut App, service: &Service, from: String, tx: &mut Tx) {
    let title = [
        Some(service.name.as_str()),
        service.purpose.as_deref(),
        account(service),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    crate::dialog::connection_rules::open(s, &service.id, title, from, tx);
}

/// Whether the page still lists `service` exactly as its line was drawn:
/// under the sign-in or key `credential` while that is open, or, with none,
/// among the services that need no sign-in.
fn still_listed(s: &App, credential: Option<&str>, service: &Service) -> bool {
    let Some(id) = credential else {
        return without_sign_in(s).contains(service);
    };
    let vault = &s.panes.sign_ins.vault;
    vault.opened_row() == Some(id)
        && vault
            .rows()
            .and_then(|rows| rows.iter().find(|row| row.id == id))
            .is_some_and(|connector| {
                for_row(s, connector)
                    .iter()
                    .any(|listed| listed.same_line(service))
            })
}

/// The accounts an opened row already shows: a sign-in's account, and the
/// label that tells it from others of its name.
fn shown_accounts<'a>(s: &'a App, connector: &'a Connector) -> Vec<&'a str> {
    let names = s.panes.sign_ins.vault.names();
    [names.account(connector), names.label(connector)]
        .into_iter()
        .flatten()
        .collect()
}

/// The account `service` gives, unless it is empty or only repeats the
/// service's own name.
pub(in crate::panes) fn account(service: &Service) -> Option<&str> {
    service
        .account
        .as_deref()
        .filter(|account| !account.trim().is_empty() && *account != service.name)
}

/// One service's line: its name, or in a shared row its purpose and how it
/// stands, its account where the line would not
/// only repeat one the row above already shows (`shown`), and its Rules
/// and history… at the end. The button's spoken label names the service
/// and its account even where the line leaves the account out, so lines
/// of one name under two accounts are told apart.
///
/// The account moves under the name when the two would not fit on one
/// line beside the button. In a narrow pane (`narrow`) the button moves
/// under the words when they would not fit on one line beside it, and stays
/// at the end of the line when they would.
///
/// `credential` is the sign-in or key the service uses, if it needs one, and
/// `picked` says the arrow keys are on the line.
/// A service as its row and its button name it: what it is, what it's for and
/// whose account it has.
fn service_words(service: &Service) -> String {
    words_with_account(service, None)
}

fn words_with_account(service: &Service, fallback: Option<&str>) -> String {
    [
        Some(service.name.as_str()),
        service.purpose.as_deref(),
        account(service).or(fallback),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

/// The button's spoken label includes an account even where its line omits it.
pub(in crate::panes) fn rules_label(service: &Service, fallback: Option<&str>) -> String {
    format!(
        "Rules and history for {}",
        words_with_account(service, fallback)
    )
}

fn service_line(
    s: &App,
    key: String,
    service: &Service,
    shown: &[&str],
    narrow: bool,
    picked: bool,
    credential: Option<&String>,
) -> El {
    let p = &s.palette;
    let given = account(service);
    let drawn = given.filter(|account| !shown.contains(account));
    let spoken = rules_label(service, None);
    // In a shared row the name stands above, once.
    let (name, weight) = match &service.purpose {
        Some(purpose) => (purpose, REGULAR),
        None => (&service.name, SEMIBOLD),
    };
    let line = row()
        .key(key.clone())
        .min_w(0.)
        .center_y()
        .justify_between();
    let line = if narrow {
        line.flex_wrap().gaps(S8, S12)
    } else {
        line.gap(S8)
    };
    let credential = credential.cloned();
    let target = service.clone();
    let from = format!("{key}-rules");
    let held = format!("{key}-of-{}-{}", service.name, given.unwrap_or_default());
    line.child(
        row()
            .min_w(0.)
            .shrink()
            .center_y()
            .flex_wrap()
            .gaps(S4, S8)
            .child(words(name, p.ink, weight).key(format!("{key}-name")))
            .children(
                drawn.map(|account| words(account, p.ink_3, REGULAR).key(format!("{key}-account"))),
            )
            .children(
                service
                    .health
                    .and_then(|health| Some(state_words(s, health)?.key(format!("{key}-state")))),
            ),
    )
    // A press belongs to the account it went down on: another account gives
    // the button another place, so a pointer still held opens nothing.
    .child(
        row().key(held).child(
            command(
                s,
                RULES_AND_HISTORY,
                Weight::Plain,
                Size::Compact,
                true,
                move |s: &mut App, tx: &mut Tx| {
                    if !still_listed(s, credential.as_deref(), &target) {
                        return;
                    }
                    if credential.is_none() {
                        super::outside::pick(s, Below::Service(target.id.clone()));
                    }
                    open_rules(s, &target, from.clone(), tx);
                },
            )
            .key(format!("{key}-rules"))
            .focus_selected(picked)
            .label(spoken),
        ),
    )
}
