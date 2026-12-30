//! A plugin's connection on the Catalog, as Service Connections last
//! reported it (`alfonso_core::panes::connections`): a line on the plugin's
//! row when it needs the person or is switched off, and the side's
//! Connection section. Its Sign in again starts the sign-in the connection
//! uses as that sign-in's own row in Sign-ins & keys does, through this
//! window's input gate, and then shows that row; for a key, a sign-in
//! the vault doesn't list, or a generic MCP server's sign-in that wasn't
//! made for the very address the connection reaches, it opens Sign-ins &
//! keys instead. A connection that names no sign-in yet but reaches a
//! generic MCP server gets a new sign-in to that exact address, started
//! as an install card's Connect row starts one and followed in the section
//! as that row follows it; Sign-ins & keys can't add one bound to an
//! address. Where the saved sign-in works but lacks permissions the plugin
//! needs, Add permission stands in its place: it signs in again to that very
//! account for exactly those permissions, followed in the section too. A
//! press whose connection, sign-in or address changed since it
//! was drawn does nothing.

use alfonso_core::connect::{self, End, Need};
use alfonso_core::panes::catalog::CONNECTIONS_OFFLINE;
use alfonso_core::panes::catalog::remove::PluginConsequences;
use alfonso_core::panes::catalog::review::rescope;
use alfonso_core::panes::connections::{self as rules, KeyFacts, Matched, Tone};
use alfonso_core::sign_ins::add_permission::{self as parts, Ask, At};
use alfonso_core::sign_ins::state::RowKey;
use alfonso_core::wire::cloud_catalog::browse::{Kind, Package};
use alfonso_core::wire::connectors::{Connector, Kind as KeyKind};
use alfonso_core::wire::login::server::{self, Stored};
use alfonso_core::wire::projects::review::Scope;
use rune::{Color, El, TextStyle, Tx, col, row, text};

use super::super::flows::caption;
use super::super::sign_ins::add_permission;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{self, S4, S6, S8};

mod rules_button;

/// The connection of the plugin `package`, if Service Connections names one
/// in a state a page shows.
fn matched<'a>(s: &'a App, package: &Package) -> Option<Matched<'a>> {
    if package.kind != Kind::Plugin {
        return None;
    }
    rules::plugin(s.data.connections.overview.as_ref()?, &package.name)
}

/// The vault's row of the sign-in or key `credential`, as Sign-ins & keys
/// lists it.
fn vault_row<'a>(s: &'a App, credential: &str) -> Option<&'a Connector> {
    s.panes
        .sign_ins
        .vault
        .rows()?
        .iter()
        .find(|row| row.id == credential)
}

/// The plugin's connection is deleted with the package, but its vault
/// account survives. Neither the package nor its uninstall plan names it.
pub(super) fn removal_facts<'a>(s: &'a App, package: &Package) -> PluginConsequences<'a> {
    use alfonso_core::wire::connectors::State;

    let enabled_here = super::plugin_enabled_for(s, &package.name);
    let Some(overview) = s
        .data
        .connections
        .overview
        .as_ref()
        .filter(|_| !s.data.connections.failed && package.kind == Kind::Plugin)
    else {
        return PluginConsequences {
            enabled_here,
            ..Default::default()
        };
    };
    let connections = || {
        overview
            .connections
            .iter()
            .filter(|row| row.plugin.as_deref() == Some(package.name.as_str()))
    };
    let signed_in = s
        .panes
        .sign_ins
        .vault
        .latest_good_list()
        .and_then(|(_, _, rows)| {
            connections()
                .filter_map(|row| row.credential.as_deref())
                .filter_map(|credential| rows.iter().find(|row| row.id == credential))
                .find(|row| row.kind == KeyKind::Account && row.status.state == State::Ok)
                .map(alfonso_core::sign_ins::row_name)
        });
    PluginConsequences {
        connected: connections().next().is_some(),
        enabled_here,
        signed_in,
    }
}

/// Whether the row's Sign in again opens the browser: an account kept on
/// this computer, not a key or a copy kept on another computer.
fn opens_browser(row: &Connector) -> bool {
    row.kind == KeyKind::Account && row.home_computer.is_none()
}

/// Whether the plugin's Sign in again starts the sign-in of the vault's row
/// `row` here, for the connection reaching the server at `url`: a row that
/// [`opens_browser`], and for a generic MCP server's record, only one that
/// can be used and was made for that very address. Otherwise the press
/// only shows the row in Sign-ins & keys.
fn signs_in_here(row: &Connector, url: Option<&str>) -> bool {
    opens_browser(row)
        && match server::stored(row) {
            Stored::Ordinary => true,
            Stored::Server { resource } => url == Some(resource),
            Stored::Unusable => false,
        }
}

/// The facts a plugin's Sign in again was drawn for: the plugin, the
/// credential its connection uses and that credential's row in the vault,
/// the exact address of the server the connection reaches, and whether the
/// press signs in here. A press starts nothing unless all of them are still
/// the same.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Drawn {
    package: String,
    server: Option<rules::tools::target::Target>,
    credential: Option<String>,
    row: Option<RowKey>,
    url: Option<String>,
    here: bool,
    /// The service whose permissions the sign-in lacks, and which.
    lacks: Option<(At, Vec<Scope>)>,
}

impl Drawn {
    /// The facts as they stand now for the plugin `package`'s connection,
    /// `matched`.
    fn of(s: &App, package: &str, matched: Matched<'_>) -> Self {
        let row = matched.credential.and_then(|id| vault_row(s, id));
        Self {
            package: package.to_owned(),
            server: None,
            credential: matched.credential.map(str::to_owned),
            row: matched
                .credential
                .and_then(|id| s.panes.sign_ins.vault.row_key(id)),
            url: matched.url.map(str::to_owned),
            here: row.is_some_and(|row| signs_in_here(row, matched.url)),
            lacks: match (matched.shown, matched.lacking) {
                (rules::Shown::NeedsPermission(at), Some(connection)) => {
                    Some((at, connection.missing()))
                }
                _ => None,
            },
        }
    }

    /// The sign-in a press starts for a connection that names no sign-in
    /// or key but reaches a generic MCP server: one to that exact address.
    /// None for any other connection, and for an address a sign-in can't
    /// be started for.
    fn server_need(&self) -> Option<Need> {
        if self.credential.is_some() {
            return None;
        }
        connect::server_need(&self.package, self.url.as_deref()?)
    }

    /// What the page asks for where permissions are lacking and the sign-in
    /// can be made again here: exactly those, for the very account the
    /// connection uses.
    fn ask(&self, s: &App) -> Option<Ask> {
        let (at, missing) = self.lacks.as_ref().filter(|_| self.here)?;
        let vault = &s.panes.sign_ins.vault;
        let account = rescope::accounts(vault, at.provider())?
            .into_iter()
            .find(|account| Some(&account.id) == self.credential.as_ref())?;
        Some(Ask {
            need: Need {
                provider: at.provider().into(),
                connect_ref: self.package.clone(),
                resource: None,
            },
            at: *at,
            scopes: missing.clone(),
            accounts: vec![account],
            picks: false,
            missing: true,
        })
    }

    /// [`Drawn::ask`], while the connection still stands as it was drawn.
    fn ask_now(&self, s: &App) -> Option<Ask> {
        (self.now(s).as_ref() == Some(self))
            .then(|| self.ask(s))
            .flatten()
    }

    fn added(s: &App, server: super::Server<'_>, matched: Matched<'_>) -> Self {
        Self {
            server: Some(server.target(|id| key_facts(s, id))),
            ..Self::of(s, server.package, matched)
        }
    }

    /// The facts as they stand now for the same plugin, if its connection is
    /// still in a state a page shows.
    fn now(&self, s: &App) -> Option<Self> {
        if let Some(target) = &self.server {
            let server = super::server(s, &target.connection_id)?;
            return Some(Self::added(s, server, server.connection()?));
        }
        let matched = rules::plugin(s.data.connections.overview.as_ref()?, &self.package)?;
        Some(Self::of(s, &self.package, matched))
    }
}

/// What the Connection section shows of the vault's row of the sign-in or
/// key `credential`. A plugin's tool list is bound to the same, so the tool
/// area never outlives the sign-in the section names.
pub(super) fn key_facts<'a>(s: &'a App, credential: Option<&str>) -> KeyFacts<'a> {
    let key = credential.and_then(|id| vault_row(s, id));
    KeyFacts {
        name: key.map(alfonso_core::sign_ins::row_name),
        account: key
            .filter(|row| row.kind == KeyKind::Account)
            .and_then(|row| row.identity.as_deref()),
        opens_browser: key.is_some_and(opens_browser),
    }
}

/// The words on a plugin's row for its connection, if any.
pub(super) fn row_words(s: &App, package: &Package) -> Option<&'static str> {
    matched(s, package)?.shown.row_words()
}

pub(super) fn working(s: &App, package: &Package) -> bool {
    matched(s, package).is_some_and(|connection| connection.shown.works())
}

/// The line on a plugin's row: amber with a dot when the connection needs
/// the person, muted when it is switched off, none while it works.
pub(super) fn row_line(s: &App, package: &Package) -> Option<El> {
    status_line(&s.palette, matched(s, package)?.shown)
}

pub(super) fn status_line(p: &crate::palette::Palette, shown: rules::Shown) -> Option<El> {
    let words = shown.row_words()?;
    Some(if shown.warns() {
        warning_line(p, words)
    } else {
        styled(words, scale::META, p.ink_3)
            .min_w(0.)
            .shrink()
            .truncate()
    })
}

/// A row's line that asks something of the person: amber, with a dot.
pub(super) fn warning_line(p: &crate::palette::Palette, words: impl Into<String>) -> El {
    row()
        .min_w(0.)
        .gap(S4)
        .center_y()
        .child(super::dot(p.warn))
        .child(
            styled(words.into(), scale::META, p.page_warning)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

fn button_key(pane: u64) -> String {
    format!("catalog-{pane}-sign-in-again")
}

/// The key of Add permission. Its own, so that a press begun on Sign in again
/// never ends on it.
pub(super) fn permission_key(pane: u64) -> String {
    format!("catalog-{pane}-add-permission")
}

/// The side's Connection section for the plugin `package`.
pub(super) fn section(s: &InWindow, pane: u64, package: &Package) -> Option<El> {
    let matched = matched(s, package)?;
    let mut targets = rules_button::Target::for_package(s, package);
    let primary = targets
        .iter()
        .position(|target| target.id() == matched.connection.connection_id)
        .map(|index| targets.remove(index).button(s, pane, package));
    Some(
        connection_heading(s, pane)
            .child(rules_button::line(
                pane,
                connection_detail(
                    s,
                    pane,
                    matched,
                    Drawn::of(s, &package.name, matched),
                    service_name(package),
                ),
                primary,
            ))
            .children(targets.into_iter().map(|target| {
                let account = super::manage::quiet(target.account_line(), &s.palette);
                rules_button::line(pane, account, Some(target.button(s, pane, package)))
            }))
            .children(super::side::ask_for_access::row_for(
                s,
                pane,
                &package.name,
                matched.connection,
            )),
    )
}

/// The name a sign-in the plugin `package`'s section starts goes under,
/// which the vault's lines about it use: the title its page's heading shows
/// (`package_side`'s head), else its short package name.
fn service_name(package: &Package) -> &str {
    package
        .title
        .as_deref()
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| package.short_name())
}

pub(super) fn server_section(s: &InWindow, pane: u64, server: super::Server<'_>) -> Option<El> {
    let matched = server.connection()?;
    Some(connection_heading(s, pane).child(connection_detail(
        s,
        pane,
        matched,
        Drawn::added(s, server, matched),
        server.name,
    )))
}

fn connection_heading(s: &InWindow, pane: u64) -> El {
    connection_lines()
        .key(format!("catalog-{pane}-connection"))
        .child(caption(rules::CONNECTION, &s.palette))
}

fn connection_lines() -> El {
    col().w_full().min_w(0.).gap(S8)
}

/// The state and sign-in controls for `matched`, its Sign in again drawn for
/// `drawn`; a sign-in it starts for a server's address goes under `name`.
fn connection_detail(
    s: &InWindow,
    pane: u64,
    matched: Matched<'_>,
    drawn: Drawn,
    name: &str,
) -> El {
    let p = &s.palette;
    let facts = KeyFacts {
        opens_browser: drawn.here,
        ..key_facts(s, matched.credential)
    };
    let service = matched
        .connection
        .name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(name);
    let section = rules::section(matched.shown, service, facts, matched.problem);
    let (ink, style) = match section.tone {
        Tone::Ok => (p.ok, scale::LABEL),
        Tone::Warn => (p.page_warning, scale::TEXT),
        Tone::Quiet => (p.ink_3, scale::TEXT),
    };
    let lacking = drawn
        .lacks
        .as_ref()
        .and_then(|(_, missing)| parts::lacking(name, missing))
        .map(|(line, words)| not_allowed(&line, &words, p));
    if let Some(ask) = drawn.ask(s) {
        let part = add_permission::part(
            s,
            &ask,
            add_permission::Button {
                key: permission_key(pane),
                weight: Weight::Primary,
                size: Size::Form,
                tab: None,
            },
            move |s: &App, _| drawn.ask_now(s),
        );
        return connection_lines()
            .child(
                styled(section.headline, style, ink)
                    .role("status")
                    .min_w(0.)
                    .wrap(),
            )
            .children(lacking.filter(|_| !part.named))
            .children(part.line.map(|words| super::manage::quiet(words, p)))
            .children(part.button.map(|button| row().child(button)))
            .children(part.step)
            .children(section.after.map(|words| super::manage::quiet(words, p)));
    }
    // A sign-in this section started for a server's address shows here as
    // an install card's row shows it: its line, the step it asks for, and
    // Sign in again only while none is under way.
    let need = drawn.server_need();
    let progress = need
        .as_ref()
        .and_then(|need| connect::progress(need, name, &s.panes.sign_ins.vault));
    let step = need
        .as_ref()
        .and_then(|need| crate::panes::sign_ins::connect_session(s, need));
    let offered = progress.as_ref().is_none_or(|(_, end)| *end == End::SignIn);
    let control = if drawn.lacks.is_some() {
        permission_key(pane)
    } else {
        button_key(pane)
    };
    let words = matched.button();
    let name = name.to_owned();
    // A sign-in to a server's address starts from what Service Connections
    // says of it, so while that can't be read a press would do nothing.
    let away = drawn.server.is_some() && s.data.connections.failed;
    let button = section.button.filter(|_| offered).map(|primary| {
        let control = control.clone();
        let weight = if primary {
            Weight::Primary
        } else {
            Weight::Plain
        };
        // A held pointer must not land on the replacement connection's
        // handler, even when both sign-ins have the same visible label.
        let wrapper = if drawn.server.is_some() {
            row().key(format!(
                "catalog-{pane}-server-sign-in-{}",
                crate::shown::Shown::version(&s.data.connections)
            ))
        } else {
            row()
        };
        wrapper.child(
            super::command(p, words, weight, Size::Form, !away)
                .key(control.clone())
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    sign_in_again(s, &drawn, &name, &control, tx)
                }),
        )
    });
    connection_lines()
        .child(
            styled(section.headline, style, ink)
                .role("status")
                .min_w(0.)
                .wrap(),
        )
        .children(lacking)
        .children(section.before.map(|words| super::manage::quiet(words, p)))
        .children(
            progress
                .and_then(|(line, _)| line)
                .map(|words| super::manage::quiet(words, p)),
        )
        .children((away && button.is_some()).then(|| super::manage::quiet(CONNECTIONS_OFFLINE, p)))
        .children(button)
        .children(step)
        .children(section.after.map(|words| super::manage::quiet(words, p)))
}

/// The permissions a sign-in doesn't allow, `words`, as a short list under
/// `line`.
fn not_allowed(line: &str, words: &[&str], p: &crate::palette::Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(styled(line, scale::TEXT, p.ink_2).min_w(0.).wrap())
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .role("list")
                .children(words.iter().map(|words| {
                    row()
                        .w_full()
                        .min_w(0.)
                        .items_start()
                        .gap(S6)
                        .role("listitem")
                        .label(words.to_string())
                        .child(styled("\u{2022}", scale::TEXT, p.ink_3).a11y_hidden())
                        .child(
                            styled(*words, scale::TEXT, p.ink_2)
                                .min_w(0.)
                                .shrink()
                                .wrap(),
                        )
                })),
        )
}

/// A press on the section's button, keyed `control`, drawn for the facts
/// `drawn`; a sign-in it starts for a server's address goes under `name`. A press
/// whose plugin, credential, vault row or server address changed since it
/// was drawn does nothing at all.
fn sign_in_again(s: &mut App, drawn: &Drawn, name: &str, control: &str, tx: &mut Tx) {
    if let Some(target) = &drawn.server
        && (s.data.connections.failed
            || !matches!(&s.windows.get(tx.window_key()).panes.catalog.pick, Some(super::Pick::Server(id)) if id == &target.connection_id))
    {
        return;
    }
    if drawn.now(s).as_ref() != Some(drawn) {
        return;
    }
    if let Some(need) = drawn.server_need() {
        crate::panes::sign_ins::connect_sign_in_server(s, &need, name, control, tx);
        return;
    }
    match (&drawn.credential, &drawn.row) {
        // Add permission that can't ask for exactly what is lacking here only
        // shows the sign-in.
        (Some(_), Some(row)) if drawn.here && drawn.lacks.is_none() => {
            crate::panes::sign_ins::sign_in_again_row(s, row, control, tx)
        }
        (Some(id), Some(_)) => crate::panes::sign_ins::open_on(s, id, tx),
        _ => s.press_view(crate::panes::sign_ins::TITLE, tx),
    }
}

/// Words in the type style `style`, in `ink`.
fn styled(words: impl Into<String>, style: TextStyle, ink: Color) -> El {
    text(words.into()).font(style).color(ink)
}

/// The facts the plugin `package`'s Sign in again would be drawn for now,
/// which a test keeps to deliver as a press after something changed.
#[cfg(test)]
pub(super) fn drawn_now(s: &App, package: &str) -> Option<Held> {
    let matched = rules::plugin(s.data.connections.overview.as_ref()?, package)?;
    let facts = Drawn::of(s, package, matched);
    Some(Held {
        ask: facts.ask(s),
        facts,
    })
}

/// What a press a test keeps was drawn for.
#[cfg(test)]
#[derive(Clone)]
pub(super) struct Held {
    facts: Drawn,
    ask: Option<Ask>,
}

/// Delivers a press on the side's Sign in again in pane `pane`, drawn for
/// `drawn`, as such a press reaches the app.
#[cfg(test)]
pub(super) fn press_drawn(s: &mut App, drawn: &Held, pane: u64, tx: &mut Tx) {
    if let Some(ask) = &drawn.ask {
        let now = |s: &App, _: crate::state::WindowId| drawn.facts.ask_now(s);
        add_permission::press_drawn(s, ask, &permission_key(pane), now, tx);
        return;
    }
    let name = drawn.facts.package.clone();
    sign_in_again(s, &drawn.facts, &name, &button_key(pane), tx);
}
