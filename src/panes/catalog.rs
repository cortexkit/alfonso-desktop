//! The Catalog place's list: the search, the kind chips, the catalog's
//! packages, and under the MCP servers the switch to the open MCP directory and
//! its entries. What each row says comes from core's rules
//! (`alfonso_core::panes::catalog`); what the list read comes from
//! `source::catalog_reads`, shared by every window. Each window keeps its
//! own search, chip, pick, switch and scroll.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use alfonso_core::panes::catalog::add_server::local as adopt;
use alfonso_core::panes::catalog::local_only::{self, Offer, Offers};
use alfonso_core::panes::catalog::{self as rules, Chip, Here, Pick, approval, in_use, mcp};
use alfonso_core::panes::connections::added::{self, Server};
use alfonso_core::panes::empty::Empty;
use alfonso_core::wire::cloud_catalog::browse::{Kind, Package, Plugin};
use alfonso_core::wire::cloud_catalog::directory::Entry;
use alfonso_core::wire::connections::NotAdded;
use alfonso_core::wire::projects::kinds::{Local, Readiness};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, el, row,
    text, text_input,
};

use super::flows::{caption, code, line, viewport};
use super::{Drawn, GUTTER, LINE_HEIGHT, note};
use crate::icons;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::catalog_reads::{Icon, Reading, Wanted};
use crate::state::{App, InWindow, Which};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    CATALOG_ORIGIN, CATALOG_ROW_GAP, RADIUS_CONTROL, S4, S6, S8, S10, S12, TITLE, TOOL_DESCRIPTION,
};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon, typed};
use crate::views::Component;

#[cfg(all(test, tests_in = "catalog"))]
mod command_tests;
mod connection;
pub(crate) mod connection_scenes;
#[cfg(all(test, tests_in = "catalog"))]
mod connection_tests;
pub(crate) mod install;
#[cfg(all(test, tests_in = "catalog"))]
mod install_tests;
pub(crate) mod lifecycle_scenes;
pub(crate) mod manage;
#[cfg(all(test, tests_in = "catalog"))]
mod manage_tests;
pub(crate) mod mark;
mod persona_card;
pub(crate) mod persona_scenes;
pub(crate) mod personas;
#[cfg(all(test, tests_in = "catalog"))]
mod personas_tests;
pub(crate) mod renewal_scenes;
#[cfg(all(test, tests_in = "catalog"))]
mod renewal_tests;
pub(crate) mod review;
pub(crate) mod review_scenes;
#[cfg(all(test, tests_in = "catalog"))]
mod review_tests;
pub(crate) mod sample_logos;
pub(crate) mod scenes;
pub(crate) mod side;
#[cfg(test)]
mod tests;
pub(crate) mod tools;
#[cfg(test)]
pub(crate) mod tools_reach_tests;
pub(crate) mod tools_scenes;

const ROW_ESTIMATE: f32 = 82.;

/// What one window keeps of the place: what was typed, the chip, the row
/// picked, the open directory's switch, the side's scroll, the icons its
/// rows in sight asked for, which the poll reads, and the side's tool area.
#[derive(Default)]
pub(crate) struct State {
    pub query: TextEdit,
    pub chip: Chip,
    pub pick: Option<Pick>,
    pub more: bool,
    /// A scene shows the search field focused.
    pub search_scene: bool,
    /// The update or the removal the side shows in place of the package,
    /// for as long as that package stays picked.
    pub open: Option<Open>,
    /// The target whose tools the side shows, and what this window alone
    /// keeps of them.
    pub(crate) tools: tools::Area,
    /// The releases this computer must still approve here, as the last
    /// complete read of what's installed established them. Every window
    /// holds the same ones; the poll keeps them.
    pub(crate) offers: Offers,
    /// What the last Tab asked for on the side, until the keyboard has moved.
    tabbing: Option<Tabbing>,
    icons: Rc<RefCell<BTreeSet<String>>>,
    scroll: RefCell<HashMap<u64, rune::Live<[f32; 2]>>>,
}

/// A Tab on its way to or through the side's controls. Only Rune knows which
/// controls the side draws, so the app learns afterwards whether there was
/// another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tabbing {
    /// To the side's first control. A side without any leaves the keyboard
    /// where it was, and it goes to the pane `otherwise`. Rune moves the
    /// keyboard only as it draws, after the first poll that follows the key,
    /// so that one, while `drawn` is still false, only asks for another.
    In { otherwise: u64, drawn: bool },
    /// On from one of them. One that leaves the side goes to the pane `past`.
    Through { past: u64 },
}

/// What the side shows in place of a package's own view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Open {
    /// The box that removes the package.
    Remove(String),
}

fn own(s: &App, which: impl Which) -> &State {
    &s.windows.get(which).panes.catalog
}

fn list_key(pane: u64) -> String {
    format!("catalog-{pane}")
}

fn search_key(pane: u64) -> String {
    format!("catalog-{pane}-search")
}

fn row_key(pane: u64, pick: &Pick) -> String {
    match pick {
        Pick::Package(name) => format!("catalog-{pane}-package-{name}"),
        Pick::Server(id) => format!("catalog-{pane}-server-{id}"),
        Pick::Entry(id) => format!("catalog-{pane}-entry-{id}"),
        Pick::LocalOnly { name, version } => format!("catalog-{pane}-local-{name} {version}"),
        Pick::NotInstalled(server) => format!("catalog-{pane}-not-installed-{server}"),
        Pick::LocalServer(id) => format!("catalog-{pane}-local-server-{id}"),
        Pick::Private(slot) => format!("catalog-{pane}-private-{slot}"),
    }
}

fn slot_key(pane: u64, item: &Item) -> String {
    match item {
        Item::Status(line) => format!("catalog-slot-{pane}-status-{:x}", status_id(&line.key)),
        Item::Row(pick) => format!("catalog-slot-{pane}-{}", row_key(pane, pick)),
        Item::Note(_) | Item::Empty(_) => format!("catalog-slot-{pane}-note"),
        Item::Offline => format!("catalog-slot-{pane}-offline"),
        Item::PersonasUnread => format!("catalog-slot-{pane}-personas-unread"),
        Item::Switch => format!("catalog-slot-{pane}-switch"),
        Item::Caption => format!("catalog-slot-{pane}-caption"),
        Item::DirectoryNote(_) => format!("catalog-slot-{pane}-directory-note"),
        Item::DirectoryOffline => format!("catalog-slot-{pane}-directory-offline"),
    }
}

/// Whether the person's level shows the open directory's switch.
pub(crate) fn directory_offered(s: &App) -> bool {
    rules::directory_offered(s.data.profile.savviness())
}

/// Closes every dialog open in the window `tx` runs in and shows the Catalog
/// place there, as a link to the Catalog from a dialog does.
pub(crate) fn open_place(s: &mut App, tx: &mut Tx) {
    while s.windows.get(tx.window_key()).dialog.is_some() {
        s.close_dialog(tx.window_key());
    }
    s.open_view_keyed(rules::TITLE, tx);
}

/// Shows the Catalog place with `package` picked under the kind chip `chip`,
/// with the window's dialogs closed first. Writes the chip and the pick only
/// when they differ from what the window already holds.
pub(crate) fn open_package(s: &mut App, chip: Chip, package: &str, tx: &mut Tx) {
    open_place(s, tx);
    let own = &mut s.windows.get_mut(tx.window_key()).panes.catalog;
    if own.chip != chip {
        own.chip = chip;
    }
    let pick = Pick::Package(package.to_owned());
    if own.pick.as_ref() != Some(&pick) {
        own.pick = Some(pick);
    }
}

/// How the projects use `package`, a memory pack for projects, once every
/// project's read has answered this visit; none before, and for any other
/// package.
pub(crate) fn uses(s: &App, package: &Package) -> Option<in_use::Uses> {
    let reads = s.data.cloud_catalog.contexts.all()?;
    in_use::uses(package, reads, crate::panes::projects::kinds(s))
}

/// The packages the list shows in window `which`.
pub(crate) fn shown_packages(s: &App, which: impl Which) -> Vec<&Package> {
    let own = own(s, which);
    s.data
        .cloud_catalog
        .packages
        .as_deref()
        .map_or_else(Vec::new, |packages| {
            rules::shown(packages, own.chip, &own.query.text)
        })
}

fn shown_servers(s: &App, which: impl Which) -> Vec<Server<'_>> {
    let own = own(s, which);
    if !mcp::shows_servers(own.chip) {
        return Vec::new();
    }
    let held = &s.data.connections;
    held.overview.as_ref().map_or_else(Vec::new, |overview| {
        added::matching(overview, &held.targets, &own.query.text)
    })
}

/// The local programs CortexKit installed, which the list shows in window
/// `which` after the servers installed by address.
fn shown_local_servers(s: &App, which: impl Which) -> Vec<mcp::LocalServer<'_>> {
    let own = own(s, which);
    if !mcp::shows_servers(own.chip) {
        return Vec::new();
    }
    let held = &s.data.connections;
    held.overview.as_ref().map_or_else(Vec::new, |overview| {
        mcp::local_servers(overview, &held.targets, &own.query.text)
    })
}

pub(crate) fn local_server<'a>(s: &'a App, id: &str) -> Option<mcp::LocalServer<'a>> {
    let held = &s.data.connections;
    mcp::find_local(held.overview.as_ref()?, &held.targets, id)
}

/// How many Fonsos can use the plugin `package`, as its connection's row
/// in Service Connections' overview says; none while that isn't known.
pub(crate) fn plugin_enabled_for(s: &App, package: &str) -> Option<u64> {
    let held = &s.data.connections;
    mcp::plugin_enabled_for(held.overview.as_ref()?, &held.targets, package)
}

/// What the plugin `package`'s row says of its tools that wait for the
/// person's approval; none when no tool waits or that isn't known.
fn plugin_held_line(s: &App, package: &str) -> Option<String> {
    let held = &s.data.connections;
    mcp::plugin_held_line(held.overview.as_ref()?, &held.targets, package)
}

fn server<'a>(s: &'a App, id: &str) -> Option<Server<'a>> {
    let held = &s.data.connections;
    added::find(held.overview.as_ref()?, &held.targets, id)
}

/// The programs in this computer's MCP server settings that CortexKit
/// hasn't installed, which the list shows after the packages in window
/// `which`.
pub(crate) fn shown_not_installed(s: &App, which: impl Which) -> Vec<&NotAdded> {
    let own = own(s, which);
    if !mcp::shows_servers(own.chip) {
        return Vec::new();
    }
    s.data
        .connections
        .overview
        .as_ref()
        .map_or_else(Vec::new, |overview| {
            adopt::matching(overview, &own.query.text)
        })
}

/// The program not installed that the overview lists as `server`.
pub(crate) fn not_installed<'a>(s: &'a App, server: &str) -> Option<&'a NotAdded> {
    adopt::listed(s.data.connections.overview.as_ref()?, server)
}

/// The releases this computer must approve that the public list doesn't
/// show, as rows of their own in window `which`: the public list hides its
/// own first, then the chip and the words typed narrow what is left.
pub(crate) fn shown_local(s: &App, which: impl Which) -> Vec<&Offer> {
    let own = own(s, which);
    let packages = s.data.cloud_catalog.packages.as_deref();
    local_only::shown(own.offers.unlisted(packages), own.chip, &own.query.text)
}

/// The offer the side of window `which` shows for its pick: the selected
/// release of a public package picked, or a row of its own while it
/// stands. None for a directory entry, or nothing to approve.
pub(crate) fn picked_offer(s: &App, which: impl Which) -> Option<&Offer> {
    let own = own(s, which);
    let packages = s.data.cloud_catalog.packages.as_deref();
    match own.pick.as_ref()? {
        Pick::Package(name) => packages?
            .iter()
            .any(|package| &package.name == name)
            .then(|| own.offers.of(name))
            .flatten(),
        Pick::LocalOnly { name, version } => own.offers.unlisted_row(packages, name, version),
        Pick::Entry(_)
        | Pick::Server(_)
        | Pick::NotInstalled(_)
        | Pick::LocalServer(_)
        | Pick::Private(_) => None,
    }
}

/// A local review needs a current offer in this window. The connection
/// must identify the running instance of Fonsos and Projects, the stream
/// of changes to installed packages must still be live, and the directory
/// must identify this computer.
pub(crate) fn approval_enabled(s: &App, which: impl Which) -> bool {
    let held = &s.data.cloud_catalog;
    own(s, which).offers.current()
        && matches!(
            held.approval_pin(),
            crate::source::catalog_reads::ApprovalPinState::Ready(_)
        )
        && held.approval_read_stamp().is_some()
        && s.data.project_computers.current_directory().is_some()
        && crate::source::project_computers::approval_origin(&s.data)
            .is_some_and(|origin| origin.service.is_some() && origin.computer.is_some())
}

/// What the computer that the local connection is proven to be on is called,
/// or by the one name the current directory has for it; none while neither is
/// known. A display name only, never an id.
pub(crate) fn approval_computer_name(s: &App) -> Option<String> {
    let machine = crate::source::project_computers::approval_origin(&s.data)?.computer?;
    let directory = s.data.project_computers.current_directory()?;
    let mut names = directory
        .projects
        .values()
        .flatten()
        .map(|project| &project.computer)
        .chain(directory.workspaces.values().flatten())
        .filter(|computer| computer.machine == machine)
        .filter_map(|computer| computer.name.as_deref().map(str::trim))
        .filter(|name| !name.is_empty());
    let first = names.next();
    let sent = first.filter(|name| names.all(|other| other == *name));
    s.data.machines().label(&machine, sent)
}

/// The key of the button that opens the review of approving `subject`
/// here, on the side of pane `pane`. It names the release, so a press held
/// while another release takes its place lands on no button.
pub(crate) fn approve_key(
    pane: u64,
    subject: &alfonso_core::wire::projects::review::PackageRef,
) -> String {
    format!(
        "catalog-{pane}-approve-here-{} {}",
        subject.package, subject.version
    )
}

/// Whether window `which` shows the open directory under its MCP servers.
fn shows_directory(s: &App, which: impl Which) -> bool {
    let own = own(s, which);
    own.chip == Chip::McpServers && own.more && directory_offered(s)
}

/// The directory's entries the list shows in window `which`.
pub(crate) fn shown_entries(s: &App, which: impl Which) -> Vec<&Entry> {
    if !shows_directory(s, which) {
        return Vec::new();
    }
    let held = &s.data.cloud_catalog;
    let packages = held.packages.as_deref().unwrap_or_default();
    rules::directory_shown(held.directory.listed(), packages)
}

/// What a line of the list is.
#[derive(Clone, PartialEq, Eq)]
enum Item {
    /// An approval here whose outcome isn't known yet, by the key it went
    /// out under, which is never shown or spoken. Not a package: never
    /// counted, picked or stepped onto with the arrows.
    Status(approval::StatusLine),
    Row(Pick),
    /// A sentence in place of rows: reading, or nothing matches.
    Note(String),
    /// The whole catalog holds nothing.
    Empty(Empty),
    /// The catalog can't be reached, with Try again.
    Offline,
    /// The person's own personas couldn't be read, with Try again.
    PersonasUnread,
    Switch,
    Caption,
    DirectoryNote(&'static str),
    DirectoryOffline,
}

fn items(s: &App, which: impl Which) -> Vec<Item> {
    let held = &s.data.cloud_catalog;
    let own = own(s, which);
    // Above everything else, whatever the chip, the words typed or what
    // the lists read: each approval here this session sent whose outcome
    // isn't known yet, the latest first.
    let mut items: Vec<Item> = approval::status_lines(&held.reviews.attempts)
        .into_iter()
        .map(Item::Status)
        .collect();
    if held.list == Reading::Failed && own.chip != Chip::McpServers {
        items.push(Item::Offline);
    }
    if matches!(own.chip, Chip::All | Chip::Personas) && s.data.persona_list.unread() {
        items.push(Item::PersonasUnread);
    }
    let private = personas::shown_private(s, which);
    let servers = shown_servers(s, which);
    let local_servers = shown_local_servers(s, which);
    let packages = shown_packages(s, which);
    let local = shown_local(s, which);
    let not_installed = shown_not_installed(s, which);
    // The MCP servers tab lists what Service Connections' overview says,
    // never the catalog's packages: it waits for that read alone.
    let servers_only = own.chip == Chip::McpServers;
    let read = if servers_only {
        s.data.connections.overview.is_some()
    } else {
        held.packages.is_some()
    };
    if servers_only && !read && s.data.connections.failed {
        items.push(Item::Note(rules::CONNECTIONS_OFFLINE.into()));
    } else if !read && (servers_only || held.list != Reading::Failed) {
        items.push(Item::Note(rules::READING.into()));
    }
    items.extend(
        rules::rows(
            &private,
            &servers,
            &local_servers,
            &packages,
            &local,
            &not_installed,
            &[],
        )
        .into_iter()
        .map(Item::Row),
    );
    if read
        && private.is_empty()
        && servers.is_empty()
        && local_servers.is_empty()
        && packages.is_empty()
        && local.is_empty()
        && not_installed.is_empty()
    {
        items.push(match rules::empty(own.chip, &own.query.text) {
            Some(empty) => Item::Empty(empty),
            None => Item::Note(rules::nothing(own.chip, &own.query.text)),
        });
    }
    if own.chip == Chip::McpServers && held.packages.is_some() && directory_offered(s) {
        items.push(Item::Switch);
        if own.more {
            items.push(Item::Caption);
            let entries = shown_entries(s, which);
            if held.directory_state == Reading::Failed {
                items.push(Item::DirectoryOffline);
            } else if !held.directory_read {
                items.push(Item::DirectoryNote(rules::READING));
            }
            items.extend(
                entries
                    .iter()
                    .map(|entry| Item::Row(Pick::Entry(entry.id.clone()))),
            );
        }
    }
    items
}

/// Count the rows shown above the optional public directory, excluding
/// status lines and notices even when the network is unavailable.
fn count(items: &[Item]) -> Option<String> {
    let listed = items
        .iter()
        .filter(|item| {
            matches!(
                item,
                Item::Row(
                    Pick::Package(_)
                        | Pick::Server(_)
                        | Pick::LocalServer(_)
                        | Pick::LocalOnly { .. }
                        | Pick::NotInstalled(_)
                        | Pick::Private(_)
                )
            )
        })
        .count();
    (listed > 0).then(|| listed.to_string())
}

pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let items = Rc::new(items(s, s.id()));
    let keys = items.clone();
    let window = s.id();
    // An empty catalog's look fills the scrolling viewport inside the list's
    // gutters, its padding at the end and the space under its own row, less
    // a package's height for anything listed with it, such as the line
    // that the catalog can't be reached.
    let others = items.len().saturating_sub(1) as f32;
    let room = super::empty_room(
        pane,
        &list_key(pane),
        [2. * GUTTER, 12. + 8. + others * ROW_ESTIMATE],
    );
    let count = count(&items);
    let body = viewport(pane, list_key(pane)).child(
        col()
            .w_full()
            .px(GUTTER)
            .pb(S12)
            .growth(GrowthSpec::default())
            .virtual_rows(
                items.len(),
                ROW_ESTIMATE,
                move |_: &App, i| slot_key(pane, &keys[i]).into(),
                move |s: &App, i| {
                    // Rune builds the rows in sight later, handing each the app.
                    let s = &InWindow::new(s, window);
                    col().w_full().pb(S8).child(item(s, pane, &items[i], room))
                },
            )
            .virtual_rows_version((
                Shown::version(&s.data.cloud_catalog),
                Shown::version(&s.data.persona_list),
                Shown::version(&s.data.profile),
                Shown::version(&s.window().panes.catalog),
                // A plugin's row says how its connection is.
                Shown::version(&s.data.connections),
                Shown::version(&s.data.connection_tools),
            )),
    );
    Some(Drawn {
        body: col()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .child(controls(s, pane))
            .children(
                personas::new_persona(s, pane)
                    .or_else(|| installs_servers(s, window).then(|| add_server(s, pane))),
            )
            .child(body),
        recessed: true,
        column: None,
        count,
        bare: false,
        trailing: None,
    })
}

/// Line `item` of the list in pane `pane`. `room` is the width and height
/// an empty catalog's look may fill.
fn item(s: &InWindow, pane: u64, item: &Item, room: Option<[f32; 2]>) -> El {
    let p = &s.palette;
    match item {
        Item::Status(line) => status_row(s, pane, line),
        Item::Row(Pick::Package(name)) => {
            let held = &s.data.cloud_catalog;
            let Some(package) = held
                .packages
                .iter()
                .flatten()
                .find(|package| &package.name == name)
            else {
                return el();
            };
            package_row(s, pane, package)
        }
        Item::Row(Pick::Server(id)) => {
            server(s, id).map_or_else(el, |server| server_row(s, pane, server))
        }
        Item::Row(Pick::Entry(id)) => {
            let held = &s.data.cloud_catalog;
            let Some(entry) = held
                .directory
                .listed()
                .into_iter()
                .find(|entry| &entry.id == id)
            else {
                return el();
            };
            entry_row(s, pane, entry)
        }
        Item::Row(Pick::LocalOnly { name, version }) => {
            let packages = s.data.cloud_catalog.packages.as_deref();
            let Some(offer) = s
                .window()
                .panes
                .catalog
                .offers
                .unlisted_row(packages, name, version)
            else {
                return el();
            };
            local_row(s, pane, offer)
        }
        Item::Row(Pick::NotInstalled(server)) => {
            not_installed(s, server).map_or_else(el, |row| not_installed_row(s, pane, row))
        }
        Item::Row(Pick::LocalServer(id)) => {
            local_server(s, id).map_or_else(el, |server| local_server_row(s, pane, server))
        }
        Item::Row(Pick::Private(slot)) => personas::private_row(s, s.id(), slot)
            .map_or_else(el, |row| personas::private_list_row(s, pane, row)),
        Item::Note(words) => note(words, p).wrap(),
        Item::Empty(empty) => {
            let glyph = icons::module_icon(Some("package"));
            super::empty(p, glyph, empty, room, |short| note(short, p).wrap())
        }
        Item::Offline => offline(s, rules::OFFLINE, "catalog-try-again", try_again),
        Item::PersonasUnread => offline(
            s,
            rules::PERSONAS_UNREAD,
            "catalog-try-personas-again",
            crate::source::persona_list::try_again,
        ),
        Item::Switch => switch(s, pane),
        Item::Caption => caption(rules::DIRECTORY, p).pt(S4),
        Item::DirectoryNote(words) => note(words, p).wrap(),
        Item::DirectoryOffline => {
            offline(s, rules::DIRECTORY_OFFLINE, "catalog-try-again", try_again)
        }
    }
}

/// A name for the approval sent under `key` that its line's controls are
/// keyed by, so the key itself is never part of what the window holds up.
fn status_id(key: &str) -> u64 {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// The line for an approval sent here while its outcome isn't
/// known: its exact release and the computer it went to, wrapped whole,
/// and View status, which shows it. Gone once that outcome is known.
fn status_row(s: &InWindow, pane: u64, line: &approval::StatusLine) -> El {
    let p = &s.palette;
    let id = status_id(&line.key);
    let control = format!("catalog-{pane}-view-status-{id:x}");
    let (owned, focus) = (line.key.clone(), control.clone());
    let button = crate::ui::action::button(
        p,
        approval::VIEW_STATUS,
        crate::ui::action::Weight::Plain,
        crate::ui::action::Size::Compact,
        true,
    )
    .focus_on_press()
    .press_on_return()
    .key(control)
    .on_press(move |s: &mut App, tx: &mut Tx| {
        review::view_status(s, pane, focus.clone(), &owned, tx)
    });
    row()
        .key(format!("catalog-{pane}-status-{id:x}"))
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .child(
            row()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .items_start()
                .gap(S8)
                .role("status")
                .label(line.words.clone())
                .child(icon(&icons::CIRCLE_ALERT, 14., p.page_warning).a11y_hidden())
                .child(
                    text(line.words.clone())
                        .font(crate::ui::scale::LABEL)
                        .color(p.page_warning)
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                ),
        )
        .child(button)
}

/// A sentence that the catalog, the directory or the person's own personas
/// can't be read, and the button, keyed `key`, that reads them again.
fn offline(s: &InWindow, words: &str, key: &'static str, again: fn(&mut App)) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .child(line(words, 12.5, REGULAR, p.ink_3).min_w(0.).wrap())
        .child(
            row().child(
                command(p, rules::TRY_AGAIN, Weight::Plain, Size::Form, true)
                    .on_press(move |s: &mut App, _: &mut Tx| again(s))
                    .key(key),
            ),
        )
}

/// A Catalog command in the Ask dialog's button style: `size` tall, with
/// the emphasis `weight`, its words giving way at the widest a command
/// grows while its spoken label keeps them whole. A click still moves the
/// keyboard onto it, as the Catalog's buttons always have, where the shared
/// button takes the keyboard only from Tab; the focus ring still shows only
/// for the keyboard. The caller adds the press.
pub(super) fn command(p: &Palette, words: &str, weight: Weight, size: Size, enabled: bool) -> El {
    action::button(p, words, weight, size, enabled).focus_on_press()
}

/// Reads the catalog again at once, at the person's press.
pub(crate) fn try_again(s: &mut App) {
    Shown::quiet(&mut s.data.cloud_catalog).again = true;
    s.wake_for_poll();
}

/// The mark after a package's name: CortexKit's, or the publisher's own
/// name in amber.
pub(crate) fn publisher_mark(first_party: bool, words: String, p: &Palette) -> El {
    let (glyph, ink, fill) = if first_party {
        ("badge-check", p.ink_2, p.neutral_wash)
    } else {
        ("shield-alert", p.page_warning, p.warn.alpha(0.10))
    };
    badge(Some(icons::module_icon(Some(glyph))), words, ink, fill)
}

/// A short mark beside a row's title, in the box the publisher's mark
/// stands in, after `glyph` when it has one.
fn badge(glyph: Option<&'static rune::Icon>, words: String, ink: Color, fill: Color) -> El {
    row()
        .min_w(0.)
        .shrink()
        .gap(3.)
        .center_y()
        .px(5.)
        .radius(7.)
        .fill(fill)
        .children(glyph.map(|glyph| icon(glyph, 10., ink).a11y_hidden()))
        .child(line(words, 11., REGULAR, ink).min_w(0.).shrink().truncate())
}

/// The glyph for a package's kind.
pub(crate) fn kind_icon(kind: Kind) -> &'static rune::Icon {
    icons::module_icon(Some(match kind {
        Kind::Plugin => "plug",
        Kind::Skill => "book-open",
        Kind::Flow => "workflow",
        Kind::Persona => "user-round",
        Kind::MemoryProfile => "brain",
        Kind::Ability => "mouse-pointer-click",
        Kind::Other => "package",
    }))
}

fn surface(picked: bool, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .px(S10)
        .py(9.)
        .radius(8.)
        .fill(p.sheet)
        .border(1., if picked { p.control_ring } else { p.rule })
        .border_layout()
        .cursor(Cursor::Pointer)
}

fn dot(colour: Color) -> El {
    el().size(5., 5.).radius(2.5).fill(colour)
}

fn pick_row(s: &mut App, pane: u64, pick: Pick, tx: &mut Tx) {
    // A row of its own may have been retired, or replaced by another
    // version, since the press began: a stale press picks nothing.
    if matches!(pick, Pick::LocalOnly { .. })
        && !shown_local(s, tx.window_key())
            .iter()
            .any(|offer| Pick::local(offer) == pick)
    {
        return;
    }
    // So may a program added, or taken out of the settings, since.
    if let Pick::NotInstalled(server) = &pick
        && !shown_not_installed(s, tx.window_key())
            .iter()
            .any(|row| &row.server == server)
    {
        return;
    }
    let own = &mut s.windows.get_mut(tx.window_key()).panes.catalog;
    if own.pick.as_ref() != Some(&pick) {
        own.pick = Some(pick);
    }
    crate::ui::focus(tx, crate::holder::pane_key(pane));
}

fn server_row(s: &InWindow, pane: u64, server: Server<'_>) -> El {
    let p = &s.palette;
    let pick = Pick::Server(server.id().to_owned());
    let picked = s.window().panes.catalog.pick.as_ref() == Some(&pick);
    let status = server
        .connection()
        .and_then(|matched| matched.shown.row_words());
    let installed = mcp::installed_line(server.enabled_for());
    let held = server.held_line();
    let label = [server.name, server.address(), installed.as_str()]
        .into_iter()
        .chain(status)
        .chain(held.as_deref())
        .collect::<Vec<_>>()
        .join(". ");
    surface(picked, p)
        .key(row_key(pane, &pick))
        .role("button")
        .label(label)
        .focusable(true)
        .focus_selected(picked)
        .child(mark::draw(s, Kind::Plugin, None, mark::Mark::Row))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(CATALOG_ROW_GAP)
                .child(
                    text(server.name.to_owned())
                        .font(TITLE)
                        .color(p.ink)
                        .min_w(0.)
                        .truncate(),
                )
                .child(
                    text(server.address().to_owned())
                        .font(TOOL_DESCRIPTION)
                        .color(p.ink_2)
                        .min_w(0.)
                        .truncate_middle(),
                )
                .child(
                    text(installed)
                        .font(CATALOG_ORIGIN)
                        .color(p.ink_3)
                        .min_w(0.)
                        .wrap(),
                )
                .children(
                    server
                        .connection()
                        .and_then(|matched| connection::status_line(p, matched.shown)),
                )
                .children(held.map(|words| connection::warning_line(p, words))),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| pick_row(s, pane, pick.clone(), tx))
}

/// The row of a local program CortexKit installed, drawn as a server's
/// row: the name it was installed under, its program, and that it is
/// installed, with how many Fonsos can use it when that is known.
fn local_server_row(s: &InWindow, pane: u64, server: mcp::LocalServer<'_>) -> El {
    let p = &s.palette;
    let pick = Pick::LocalServer(server.id().to_owned());
    let picked = s.window().panes.catalog.pick.as_ref() == Some(&pick);
    let program = server.program();
    let installed = mcp::installed_line(server.enabled_for());
    let held = server.held_line();
    let label = std::iter::once(server.name)
        .chain(program.as_deref())
        .chain([installed.as_str()])
        .chain(held.as_deref())
        .collect::<Vec<_>>()
        .join(". ");
    surface(picked, p)
        .key(row_key(pane, &pick))
        .role("button")
        .label(label)
        .focusable(true)
        .focus_selected(picked)
        .child(mark::draw(s, Kind::Plugin, None, mark::Mark::Row))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(CATALOG_ROW_GAP)
                .child(
                    text(server.name.to_owned())
                        .font(TITLE)
                        .color(p.ink)
                        .min_w(0.)
                        .truncate(),
                )
                .children(program.map(|program| code(program, p).truncate()))
                .child(
                    text(installed)
                        .font(CATALOG_ORIGIN)
                        .color(p.ink_3)
                        .min_w(0.)
                        .wrap(),
                )
                .children(held.map(|words| connection::warning_line(p, words))),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| pick_row(s, pane, pick.clone(), tx))
}

/// The plugins whose connection works on this computer now, by package.
pub(crate) fn connected_plugins(s: &App) -> Vec<&str> {
    s.data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .filter(|package| package.kind == Kind::Plugin && connection::working(s, package))
        .map(|package| package.name.as_str())
        .collect()
}

fn package_row(s: &InWindow, pane: u64, package: &Package) -> El {
    let p = &s.palette;
    let pick = Pick::Package(package.name.clone());
    let picked = s.window().panes.catalog.pick.as_ref() == Some(&pick);
    let uses = uses(s, package);
    let here = rules::here(
        package,
        s.data.cloud_catalog.installed.as_ref(),
        uses.as_ref(),
    )
    .failing(s.data.cloud_catalog.pending_error_here());
    let status = match package.plugin {
        Some(Plugin::Discovery { .. }) if connection::working(s, package) => {
            tools::connected_line(s, package)
        }
        Some(plugin) if package.kind == Kind::Plugin => rules::plugin_line(plugin),
        // An ability's row says what it can do and where it runs.
        _ => rules::ability_facts(package)
            .map_or_else(|| rules::row_line(package, here), rules::ability_line),
    };
    // A plugin's row says first whether it is installed here, and how many
    // Fonsos can use it.
    let status = if package.kind == Kind::Plugin {
        mcp::plugin_line(here, plugin_enabled_for(s, &package.name), &status)
    } else {
        status
    };
    let marker = match here {
        // A release that still needs approval here is not ready, whatever
        // this computer has running: its dot matches "Needs approval".
        Here::Installed(row)
            if matches!(row.local, Local::Selected(_)) && row.selection.approval_here.is_some() =>
        {
            Some(p.warn)
        }
        Here::Installed(row) => Some(match row.local {
            Local::Selected(Readiness::Active) | Local::Recorded => p.ok,
            Local::Selected(Readiness::Waiting) => p.warn,
            _ => p.ink_4,
        }),
        Here::InUse(_) => Some(p.ok),
        Here::Failing(..) => Some(p.warn),
        Here::Removing(_) => Some(p.warn),
        Here::Unclear => Some(p.ink_4),
        Here::NotInstalled => Some(p.ink_4),
        Here::Unknown | Here::NotYet => None,
    }
    .filter(|_| package.kind != Kind::Plugin);
    let publisher = rules::publisher(package);
    let display = package.title.as_deref().unwrap_or(&package.name);
    let held = (package.kind == Kind::Plugin)
        .then(|| plugin_held_line(s, &package.name))
        .flatten();
    let label = [
        display,
        publisher.as_str(),
        package.summary.as_str(),
        status.as_str(),
    ]
    .into_iter()
    .chain(connection::row_words(s, package))
    .chain(held.as_deref())
    .collect::<Vec<_>>()
    .join(". ");
    surface(picked, p)
        .key(row_key(pane, &pick))
        .role("button")
        .label(label)
        .focusable(true)
        .focus_selected(picked)
        .child(mark::draw(
            s,
            package.kind,
            package.icon.as_deref(),
            mark::Mark::Row,
        ))
        .child(
            row_text()
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S6)
                        .center_y()
                        .flex_wrap()
                        .child(
                            line(display, 13., SEMIBOLD, p.ink)
                                .min_w(0.)
                                .shrink()
                                .truncate(),
                        )
                        .child(publisher_mark(package.first_party, publisher.clone(), p)),
                )
                // The publisher's own words, drawn as plain text.
                .child(
                    line(&package.summary, 12., REGULAR, p.ink_2)
                        .min_w(0.)
                        .wrap_anywhere()
                        .max_lines(3),
                )
                .child(status_line(marker, status, p))
                .children(connection::row_line(s, package))
                .children(held.map(|words| connection::warning_line(p, words))),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| pick_row(s, pane, pick.clone(), tx))
}

/// The column of a package's row beside its glyph.
fn row_text() -> El {
    col().w_full().grow(1.).min_w(0.).shrink().gap(3.)
}

/// The last line of a package's row, after its dot when it has one.
fn status_line(marker: Option<Color>, status: String, p: &Palette) -> El {
    row()
        .min_w(0.)
        .items_start()
        .gap(5.)
        .children(marker.map(|colour| row().pt(5.).child(dot(colour))))
        .child(
            line(status, 11., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// A row of its own for a release this computer must approve that the
/// public list doesn't show. It shows only what this computer's list of
/// what's installed gives: the kind's glyph, the exact full name, the kind,
/// the version and that it needs approval. No public summary, publisher or
/// certification stands in for what that list doesn't say.
fn local_row(s: &InWindow, pane: u64, offer: &Offer) -> El {
    let p = &s.palette;
    let pick = Pick::local(offer);
    let picked = s.window().panes.catalog.pick.as_ref() == Some(&pick);
    let name = offer.subject.package.as_str();
    let status = offer.row_line();
    let label = [name, status.as_str()].join(". ");
    surface(picked, p)
        .key(row_key(pane, &pick))
        .role("button")
        .label(label)
        .focusable(true)
        .focus_selected(picked)
        .child(mark::draw(s, offer.kind, None, mark::Mark::Row))
        .child(
            row_text()
                // The whole name, wrapped where it must: a cut name could
                // pass for another release.
                .child(
                    text(name)
                        .font(TITLE)
                        .color(p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(status_line(Some(p.warn), status, p)),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| pick_row(s, pane, pick.clone(), tx))
}

/// The row of a program set up in this computer's MCP server settings that
/// no connection uses yet, drawn as a plugin's row: its slug with the mark
/// that it isn't added, the program it runs, and where it is set up.
fn not_installed_row(s: &InWindow, pane: u64, row_read: &NotAdded) -> El {
    let p = &s.palette;
    let pick = Pick::NotInstalled(row_read.server.clone());
    let picked = s.window().panes.catalog.pick.as_ref() == Some(&pick);
    let program = row_read.program();
    let label = [
        row_read.server.as_str(),
        mcp::NOT_INSTALLED,
        program.as_str(),
        adopt::ROW_ORIGIN,
    ]
    .join(". ");
    surface(picked, p)
        .key(row_key(pane, &pick))
        .role("button")
        .label(label)
        .focusable(true)
        .focus_selected(picked)
        .child(mark::draw(s, Kind::Plugin, None, mark::Mark::Row))
        .child(
            row_text()
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S6)
                        .center_y()
                        .flex_wrap()
                        .child(
                            text(row_read.server.clone())
                                .font(TITLE)
                                .color(p.ink)
                                .min_w(0.)
                                .shrink()
                                .truncate(),
                        )
                        .child(badge(
                            None,
                            mcp::NOT_INSTALLED.into(),
                            p.ink_2,
                            p.neutral_wash,
                        )),
                )
                .child(code(program, p).truncate())
                .child(
                    text(adopt::ROW_ORIGIN)
                        .font(CATALOG_ORIGIN)
                        .color(p.ink_3)
                        .min_w(0.)
                        .wrap(),
                ),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| pick_row(s, pane, pick.clone(), tx))
}

/// An entry's icon from the catalog's host, once its bytes matched its
/// name; a plain glyph until then, or when they didn't.
pub(crate) fn entry_icon(s: &App, entry: &Entry, size: f32, ink: Color) -> El {
    let ready =
        entry
            .icon
            .as_ref()
            .and_then(|icon| match s.data.cloud_catalog.icons.get(&icon.sha256) {
                Some(Icon::Ready(image)) => Some(image.clone()),
                _ => None,
            });
    match ready {
        Some(image) => el()
            .size(size, size)
            .radius(3.)
            .pixels(image.pixels())
            .a11y_hidden(),
        None => icon(icons::module_icon(Some("globe")), size, ink).a11y_hidden(),
    }
}

fn entry_row(s: &InWindow, pane: u64, entry: &Entry) -> El {
    let p = &s.palette;
    let pick = Pick::Entry(entry.id.clone());
    let picked = s.window().panes.catalog.pick.as_ref() == Some(&pick);
    if let Some(icon) = &entry.icon {
        mark::request(s, &icon.sha256);
    }
    let label = [entry.name.as_str(), &entry.summary, rules::NOT_REVIEWED].join(". ");
    surface(picked, p)
        .key(row_key(pane, &pick))
        .role("button")
        .label(label)
        .focusable(true)
        .focus_selected(picked)
        .child(entry_icon(s, entry, mark::ROW_SIZE, p.ink_3).shrink_by(0.))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(3.)
                .child(line(&entry.name, 13., SEMIBOLD, p.ink).min_w(0.).truncate())
                .child(
                    line(&entry.summary, 12., REGULAR, p.ink_2)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(
                    line(rules::NOT_REVIEWED, 11., REGULAR, p.page_warning)
                        .min_w(0.)
                        .wrap(),
                ),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| pick_row(s, pane, pick.clone(), tx))
}

/// Turns the open directory on or off in the window `tx` is for.
fn toggle_more(s: &mut App, tx: &mut Tx) {
    let own = &mut s.windows.get_mut(tx.window_key()).panes.catalog;
    own.more = !own.more;
    if !own.more && matches!(own.pick, Some(Pick::Entry(_))) {
        own.pick = None;
    }
    s.wake_for_poll();
}

fn switch(s: &InWindow, _pane: u64) -> El {
    let p = &s.palette;
    let on = s.window().panes.catalog.more;
    let track = el()
        .w(28.)
        .h(16.)
        .radius(8.)
        .fill(if on { p.ink } else { p.ink_4.alpha(0.5) })
        .child(
            el().size(12., 12.)
                .radius(6.)
                .fill(p.sheet)
                .mt(2.)
                .ml(if on { 14. } else { 2. }),
        );
    row()
        .key("catalog-more")
        .role("switch")
        .label(rules::MORE)
        .focusable(true)
        .focus_selected(on)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .pt(S4)
        .child(track)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .child(line(rules::MORE, 12., MEDIUM, p.ink).min_w(0.).wrap())
                .child(
                    line(rules::MORE_NOTE, 11., REGULAR, p.ink_3)
                        .min_w(0.)
                        .wrap(),
                ),
        )
        .on_press(|s: &mut App, tx: &mut Tx| toggle_more(s, tx))
}

fn pick_chip(s: &mut App, pane: u64, chip: Chip, tx: &mut Tx) {
    let own = &mut s.windows.get_mut(tx.window_key()).panes.catalog;
    if own.chip != chip {
        own.chip = chip;
        tx.scroll_to_y(list_key(pane), 0.);
        s.wake_for_poll();
    }
}

fn controls(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let chip = s.window().panes.catalog.chip;
    let chips = crate::ui::wrapping_switch(p).children(Chip::ALL.map(|one| {
        segment(
            format!("catalog-{pane}-chip-{}", one.label()),
            one.label(),
            chip == one,
            p,
        )
        .on_press(move |s: &mut App, tx: &mut Tx| pick_chip(s, pane, one, tx))
    }));
    col()
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .pb(S8)
        .gap(S6)
        .child(search(s, pane))
        .child(row().w_full().min_w(0.).child(chips))
}

/// Whether Install MCP server… stands over the list in `window`: it belongs
/// with the MCP servers, and All keeps it too.
fn installs_servers(s: &App, window: impl Which) -> bool {
    matches!(own(s, window).chip, Chip::All | Chip::McpServers)
}

/// Install MCP server…, beneath the chips: installs a server by its address.
fn add_server(s: &InWindow, pane: u64) -> El {
    let words = crate::dialog::add_server::words::ENTRY;
    row().w_full().min_w(0.).px(GUTTER).pb(S12).child(
        command(&s.palette, words, Weight::Plain, Size::Form, true)
            .on_press(|s: &mut App, tx: &mut Tx| crate::dialog::add_server::open(s, tx))
            .press_on_return()
            .key(format!("catalog-{pane}-add-server")),
    )
}

fn segment(key: String, label: &'static str, picked: bool, p: &Palette) -> El {
    crate::ui::switch_segment(
        row()
            .key(key)
            .role("radio")
            .label(label)
            .focusable(true)
            .focus_selected(picked)
            .cursor(Cursor::Pointer)
            .child(line(
                label,
                12.,
                MEDIUM,
                if picked { p.ink } else { p.ink_2 },
            )),
        picked,
        p,
    )
}

fn clear(s: &mut App, pane: u64, tx: &mut Tx) {
    s.windows.get_mut(tx.window_key()).panes.catalog.query = TextEdit::new("");
    crate::ui::focus(tx, search_key(pane));
    tx.scroll_to_y(list_key(pane), 0.);
}

fn search(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let window = s.id();
    let state = &s.window().panes.catalog;
    let field = text_input(
        &state.query,
        TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT),
    )
    .key(search_key(pane))
    .label(rules::SEARCH)
    .single_line()
    .placeholder(rules::SEARCH, p.ink_3)
    .color(p.ink)
    .caret(p.ink, p.text_selection)
    .min_w(0.)
    .grow(1.)
    .no_focus_ring()
    .on_edit(move |s: &mut App| &mut s.windows.get_mut(window).panes.catalog.query)
    .on_input_key(move |s: &mut App, ev, tx| {
        if ev.key == Key::Escape && ev.mods == Mods::default() {
            if own(s, tx.window_key()).query.text.is_empty() {
                crate::ui::focus(tx, crate::holder::pane_key(pane));
            } else {
                clear(s, pane, tx);
            }
            true
        } else {
            false
        }
    });
    let field = if state.search_scene {
        field.autofocus()
    } else {
        field
    };
    row()
        .w_full()
        .min_w(0.)
        .h(30.)
        .center_y()
        .gap(S6)
        .px(S8)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(
            1.,
            if state.search_scene {
                p.control_ring
            } else {
                p.control_rule
            },
        )
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(icon(&icons::SEARCH, 13., p.ink_4).a11y_hidden())
        .child(field)
        .children((!state.query.text.is_empty()).then(|| {
            row()
                .key(format!("catalog-{pane}-clear-search"))
                .role("button")
                .label("Clear search")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .child(icon(&icons::X, 13., p.ink_3).a11y_hidden())
                .on_press(move |s: &mut App, tx: &mut Tx| clear(s, pane, tx))
        }))
}

/// The keys the status bar names for the list: the switch's only where it
/// shows.
pub(crate) fn hints(s: &InWindow) -> alfonso_core::pane_keys::Hints {
    if own(s, s.id()).chip == Chip::McpServers && directory_offered(s) {
        alfonso_core::pane_keys::CATALOG_MORE
    } else if installs_servers(s, s.id()) {
        alfonso_core::pane_keys::CATALOG_SERVERS
    } else if personas::offers_new(s, s.id()) {
        alfonso_core::pane_keys::CATALOG_PERSONAS
    } else {
        alfonso_core::pane_keys::CATALOG
    }
}

/// The keys the status bar names for the side: Tab goes through its controls,
/// which only a side with nothing picked, or an entry of the open directory,
/// never has.
pub(crate) fn side_hints(s: &InWindow) -> alfonso_core::pane_keys::Hints {
    match own(s, s.id()).pick {
        None | Some(Pick::Entry(_)) => alfonso_core::pane_keys::PACKAGE,
        Some(_) => alfonso_core::pane_keys::PACKAGE_CONTROLS,
    }
}

pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if typed::sign(ev) == Some("/") {
        crate::ui::focus(tx, search_key(pane));
        return true;
    }
    if ev.mods != Mods::default() {
        return false;
    }
    let window = tx.window_key();
    match &ev.key {
        Key::Text(key)
            if key == "m" && own(s, window).chip == Chip::McpServers && directory_offered(s) =>
        {
            toggle_more(s, tx);
        }
        // The button over the list, which Tab doesn't stop at: it goes on to
        // the package beside the list.
        Key::Text(key) if key == "n" => {
            if personas::offers_new(s, window) {
                personas::press_new(s, pane, tx);
            } else if installs_servers(s, window) {
                crate::dialog::add_server::open(s, tx);
            } else {
                return false;
            }
        }
        Key::Left | Key::Right => {
            let by = if ev.key == Key::Left { -1 } else { 1 };
            let chip = own(s, window).chip.step(by);
            pick_chip(s, pane, chip, tx);
        }
        Key::Up | Key::Down | Key::Home | Key::End => {
            let by = match ev.key {
                Key::Up => -1,
                Key::Down => 1,
                Key::Home => isize::MIN,
                _ => isize::MAX,
            };
            let rows = rules::rows(
                &personas::shown_private(s, window),
                &shown_servers(s, window),
                &shown_local_servers(s, window),
                &shown_packages(s, window),
                &shown_local(s, window),
                &shown_not_installed(s, window),
                &shown_entries(s, window),
            );
            let at = own(s, window)
                .pick
                .as_ref()
                .and_then(|pick| rows.iter().position(|row| row == pick));
            let Some(last) = rows.len().checked_sub(1) else {
                return true;
            };
            let next = match (at, by) {
                (_, isize::MIN) => 0,
                (_, isize::MAX) | (None, -1) => last,
                (None, _) => 0,
                (Some(at), by) => at.saturating_add_signed(by).min(last),
            };
            let pick = rows[next].clone();
            let slot = slot_key(pane, &Item::Row(pick.clone()));
            s.windows.get_mut(window).panes.catalog.pick = Some(pick);
            tx.scroll_into_view_in(list_key(pane), slot);
        }
        _ => return false,
    }
    true
}

/// Whether the keyboard is in the review or label editor open on a tool in
/// the window `tx` handles. Tab there steps through the draft's own
/// controls first (`side_key`).
fn tool_draft_focused(s: &App, tx: &Tx) -> bool {
    tools::draft_focused(s, tx)
}

/// Whether the keyboard is on a control of the side in the window `tx`
/// handles, where the window's single keys work as they do on the pane: not
/// in a field, and not in a tool's open review or label editor, which have
/// the letters and arrows for themselves.
pub(crate) fn on_side_control(s: &App, tx: &Tx) -> bool {
    !tx.text_focused()
        && !tool_draft_focused(s, tx)
        && s.shown_panes(tx.window_key())
            .iter()
            .any(|(pane, component)| {
                *component == Component::Package && tx.focus_within(&side::scroll_key(*pane))
            })
}

/// Tab, or Shift+Tab when `back`, while the keyboard is in the Catalog's list
/// or on its side. From the list Tab goes to the side's first control, and on
/// the side from control to control. Past the last one it goes to the next
/// pane, and Shift+Tab before the first one to the list. A side without a
/// control takes the keyboard as a whole, as any other pane does.
///
/// None where the window's own step from pane to pane applies; otherwise
/// whether the key was taken. One that wasn't goes on to a tool's open review
/// or label editor when the keyboard is in it (`side_key`), and else to Rune,
/// which moves the keyboard to the next control.
pub(crate) fn tab(s: &mut App, back: bool, tx: &mut Tx) -> Option<bool> {
    let window = tx.window_key();
    let panes = s.shown_panes(window);
    let at = |wanted| panes.iter().position(|(_, shown)| *shown == wanted);
    let side = at(Component::Package)?;
    let list = at(Component::Catalog);
    let current = s
        .windows
        .get(window)
        .focused_pane
        .and_then(|pane| panes.iter().position(|(id, _)| *id == pane))?;
    let next = |by| alfonso_core::window_keys::step(panes.len(), Some(current), by);
    let tabbing = if current == side && tx.focus_within(&side::scroll_key(panes[side].0)) {
        let past = if back { list.or(next(-1)) } else { next(1) }?;
        Tabbing::Through {
            past: panes[past].0,
        }
    } else if !back && (current == side || (Some(current) == list && next(1) == Some(side))) {
        let otherwise = if current == side { next(1)? } else { side };
        Tabbing::In {
            otherwise: panes[otherwise].0,
            drawn: false,
        }
    } else {
        return None;
    };
    Shown::quiet(&mut s.windows.get_mut(window).panes.catalog).tabbing = Some(tabbing);
    let first = matches!(tabbing, Tabbing::In { .. });
    if first {
        crate::ui::focus(tx, side::scroll_key(panes[side].0));
    }
    Some(first)
}

/// The keyboard came into the side drawn in the window `tx` handles (`within`),
/// or left it. Where a Tab took it past the side's controls, it goes on to the
/// pane that comes next.
fn side_focus(s: &mut App, within: bool, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    let own = Shown::quiet(&mut s.windows.get_mut(window).panes.catalog);
    if let Some(Tabbing::Through { past }) = own.tabbing.take()
        && !within
    {
        crate::ui::focus(tx, crate::holder::pane_key(past));
    }
}

/// Finishes a Tab at the window's polls after it: one that found no control on
/// the side takes the pane instead.
fn finish_tab(s: &mut App, tx: &mut Tx) {
    let window = tx.window_key();
    let tabbing = Shown::peek(&s.windows.get(window).panes.catalog).tabbing;
    let Some(tabbing) = tabbing else {
        return;
    };
    let own = Shown::quiet(&mut s.windows.get_mut(window).panes.catalog);
    own.tabbing = None;
    match tabbing {
        Tabbing::In {
            otherwise,
            drawn: false,
        } => {
            own.tabbing = Some(Tabbing::In {
                otherwise,
                drawn: true,
            });
            s.wake_for_poll();
        }
        Tabbing::In { otherwise, .. } => {
            crate::ui::focus(tx, crate::holder::pane_key(otherwise));
        }
        // It stayed on the side.
        Tabbing::Through { .. } => {}
    }
}

/// The Package pane's keys: the arrows scroll it, and Escape closes the
/// review or label editor open on a tool, or else an update or a removal
/// it shows. Inside that review or editor Tab moves through its controls,
/// and inside the editor's choices, or an open tool's description, the
/// arrows move the choice or the description instead.
pub fn side_key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if tool_draft_focused(s, tx) && tools::tab(s, pane, ev, tx) {
        return true;
    }
    if ev.mods != Mods::default() || tools::keeps_key(pane, ev, tx) {
        return false;
    }
    if ev.key == Key::Escape {
        return tools::escape(s, pane, tx) || manage::close(s, pane, tx);
    }
    let Some(by) = super::flows::step_key(&ev.key) else {
        return false;
    };
    let own = &s.windows.get(tx.window_key()).panes.catalog;
    if let Some(at) = own.scroll.borrow().get(&pane) {
        let [offset, max] = at.get();
        tx.scroll_to_y(
            side::scroll_key(pane),
            alfonso_core::panes::flows::scroll_details(by, offset, max),
        );
    }
    true
}

/// What every window wants read: the place, a pack picker, an Alfonso's
/// configuration page (whose plugins take their words from the list) or
/// Sign-ins & keys in sight, and the open directory where a window shows
/// it.
fn wanted(s: &App) -> Wanted {
    let mut wanted = Wanted::default();
    for window in s.windows.ids() {
        let shows = s
            .shown_panes(window)
            .iter()
            .any(|(_, component)| matches!(component, Component::Catalog | Component::Package));
        // A persona editor opened outside the Catalog finds here what the
        // persona it copies is made of.
        let edits = crate::dialog::persona_editor::wants_catalog(s, window);
        // A review opened from Settings needs the installed list and its
        // watch, not a read of the public directory or the project list.
        wanted.catalog |= shows
            || edits
            || review::opened(s, window).is_some()
            || review::update_all::opened(s, window).is_some();
        wanted.visible |= shows
            || edits
            || super::projects::pack_picker_open(s, window)
            || crate::dialog::persona_config::wants_catalog(s, window);
        // Sign-ins & keys names its rows by the plugins' titles, and a card
        // about a package and the history of answers show its logo.
        wanted.names |= s
            .shown_panes(window)
            .iter()
            .any(|(_, component)| matches!(component, Component::SignIns))
            || super::permissions::history::shown_in(s, window)
            || super::ask_dialog::names_a_package(s, window);
        wanted.directory |= shows && shows_directory(s, window);
        wanted.results |= shows_results(s, window);
    }
    wanted
}

/// Whether the window `window` shows what a saved choice is like on each
/// computer: in its review dialog, or on the side of the package it was
/// saved for.
fn shows_results(s: &App, window: crate::state::WindowId) -> bool {
    let attempts = &s.data.cloud_catalog.reviews.attempts;
    // A review opened from a computer's row covers the result it returns
    // to; a review on a paired computer rests on that computer's list.
    let state = s.windows.get(window);
    let dialog = state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .any(|dialog| {
            let crate::dialog::Dialog::CatalogReview(opened) = dialog else {
                return false;
            };
            review::remote::fingerprint(&opened.dialog).is_some()
                || opened
                    .dialog
                    .attempt_key()
                    .and_then(|key| attempts.get(key))
                    .is_some_and(|attempt| attempt.tuple.operation.is_fleet() && attempt.is_saved())
        });
    let side = s
        .shown_panes(window)
        .iter()
        .any(|(_, component)| matches!(component, Component::Package))
        && matches!(&own(s, window).pick, Some(Pick::Package(name))
            if attempts.saved_fleet(crate::source::catalog_reads::reviews::HERE, name).is_some());
    dialog || side
}

/// Only a selected release whose review can use a local approval needs
/// this computer's name: one a window's Package pane shows, whether it is
/// marked itself or requires a marked release, and whether the public list
/// shows it or it has a row of its own. A newer public version is not the
/// selected one.
pub(crate) fn approval_selection_visible(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| {
        s.shown_panes(window)
            .iter()
            .any(|(_, component)| matches!(component, Component::Package))
            && picked_offer(s, window).is_some()
    })
}

/// Follows what this computer has installed into every window's offers,
/// and retires a row of its own, and its pick, once it no longer stands:
/// its mark cleared, its version replaced or removed, the read it came
/// from no longer current on the same connection and service, or a public
/// package shown in its place. Nothing takes over a retired pick. True
/// when a window's offers or pick changed.
fn follow_offers(s: &mut App) -> bool {
    use crate::source::catalog_reads::CheckState;

    let held = &s.data.cloud_catalog;
    let (_, current, revision) = crate::source::catalog_reads::review_facts(held);
    let origin = held.approval_origin();
    let facts = local_only::Facts {
        inventory: rules::review::Inventory {
            answer: held.installed.as_ref(),
            current,
            revision,
        },
        origin: origin.as_ref(),
        rereading: matches!(
            held.installed_check.state,
            CheckState::Reading | CheckState::Unread
        ),
    };
    let changed = sync_offers(&mut s.windows, held.packages.as_deref(), &facts);
    if changed {
        // Whether the Projects poll reads this computer's directory, for its
        // name and id, follows the offers a window shows: poll again.
        s.wake_for_poll();
    }
    changed
}

/// [`follow_offers`] over `facts`, with `packages` the public list.
///
/// While nothing changed this reads no row: the facts are compared with
/// the newest snapshot's revision and link, each window's snapshot is
/// compared by identity, and only a picked row of its own is looked up, by
/// name. Every window shares one snapshot; the newest any window holds
/// carries a reread through even when a window opened since holds none.
fn sync_offers(
    windows: &mut crate::state::window::Windows,
    packages: Option<&[Package]>,
    facts: &local_only::Facts<'_>,
) -> bool {
    let ids = windows.ids();
    let offers_in =
        |window: crate::state::WindowId| &Shown::peek(&windows.get(window).panes.catalog).offers;
    let Some(newest) = ids
        .iter()
        .map(|window| offers_in(*window))
        .reduce(|newest, offers| {
            if offers.newer_than(newest) {
                offers
            } else {
                newest
            }
        })
    else {
        return false;
    };
    // A window opened since, or one that missed a change, takes the newest
    // snapshot as it stands; otherwise nothing is copied.
    let next = newest.follow(facts).or_else(|| {
        ids.iter()
            .any(|window| !offers_in(*window).same(newest))
            .then(|| newest.clone())
    });
    let mut changed = false;
    for window in ids {
        let held = Shown::peek(&windows.get(window).panes.catalog);
        let assign = next.as_ref().is_some_and(|next| !held.offers.same(next));
        let snapshot = next.as_ref().unwrap_or(&held.offers);
        let retired = match &held.pick {
            Some(Pick::LocalOnly { name, version }) => {
                snapshot.unlisted_row(packages, name, version).is_none()
            }
            _ => false,
        };
        if let (true, Some(next)) = (assign, &next) {
            windows.get_mut(window).panes.catalog.offers = next.clone();
            changed = true;
        }
        if retired {
            windows.get_mut(window).panes.catalog.pick = None;
            changed = true;
        }
    }
    changed
}

/// The packages picked in the windows that show the Package pane, whose
/// uses the side draws.
fn picked(s: &App) -> Vec<String> {
    let mut picked = Vec::new();
    for window in s.windows.ids() {
        let shows = s
            .shown_panes(window)
            .iter()
            .any(|(_, component)| matches!(component, Component::Package));
        if let (true, Some(Pick::Package(name))) = (shows, &own(s, window).pick)
            && !picked.contains(name)
        {
            picked.push(name.clone());
        }
    }
    picked
}

/// Starts the reads every window's view of the place wants, applies what
/// arrived, and opens or closes the review of an install in this window.
pub(crate) fn poll(s: &mut App, tx: &mut rune::Tx) -> bool {
    finish_tab(s, tx);
    let wanted = wanted(s);
    let mut icons = Vec::new();
    for window in s.windows.ids() {
        let asked = std::mem::take(&mut *own(s, window).icons.borrow_mut());
        icons.extend(asked);
    }
    let picked = picked(s);
    let changed = crate::source::catalog_reads::poll(s, wanted, icons, &picked);
    // After the Catalog's own reads: a persona they found at another version
    // has the private ones read again in the same step.
    let private = crate::source::persona_list::poll(s, wanted.catalog);
    let preview = crate::dialog::persona_preview::follow(s, s.windows.id_of(tx.window_key()));
    let offers = follow_offers(s);
    let closed = manage::retire_closed(s, tx);
    let together = review::update_all::poll(s, tx);
    review::poll(s, tx) || together || changed || offers || closed || private || preview
}

#[cfg(tests_in = "catalog")]
#[cfg(test)]
mod approval_tests {
    //! Approving a release on this computer from Catalog, in a window: what the
    //! review dialog says, what one press sends, what happens when Fonsos and
    //! Projects pauses or restarts, the Catalog's line for an approval whose
    //! outcome isn't known, and the review an approval still pending holds.
    //! Every request reaches a stand-in for this computer's Fonsos and Projects
    //! that answers as recorded, and is counted.

    use std::sync::Arc;

    use alfonso_core::panes::catalog::review::Act;
    use alfonso_core::wire::Op;
    use rune::Runtime;
    use serde_json::Value;
    use subc_client_rs::CallError;

    use super::tests::{
        FLOW, Here, Host, PERSONA, SECOND, STUDIO, approval_window, approve_button, approve_record,
        installed_list, installed_row, list_pane, local_key, pane_count, press, public, reviewing,
        side_names, transition, until, until_enabled,
    };
    use super::*;
    use crate::screen_tests::{rect_of, settle, top_of, window_of};
    use crate::source::catalog_reads::{
        publish_approval_pin_for_test, suspend_approval_pin_for_test,
    };

    /// How the stand-in answers an approval and a status read.
    type Answer = fn() -> Result<Vec<u8>, CallError>;

    fn recorded(case: &str) -> Vec<u8> {
        approve_record(case)["reply_bytes"]
            .as_str()
            .unwrap()
            .as_bytes()
            .to_vec()
    }

    /// The approval was saved, as recorded.
    fn approved() -> Result<Vec<u8>, CallError> {
        Ok(recorded("apply-dependency-only"))
    }

    /// The request went out and its answer was lost.
    fn lost() -> Result<Vec<u8>, CallError> {
        Err(CallError::OutcomeUnknown(
            std::io::Error::other("reply lost").into(),
        ))
    }

    /// The status read says the approval was saved.
    fn status_applied() -> Result<Vec<u8>, CallError> {
        Ok(br#"{"result":{"state":"applied","generation":9}}"#.to_vec())
    }

    /// Makes `here` answer in the window: its installed list, the recorded
    /// review of the flow (or of the persona that requires it), and `apply`
    /// and `status` for the approval and its status read.
    fn answering(rt: &mut Runtime<App>, here: &Here, apply: Answer, status: Answer) {
        let (sent, installed) = (here.sent.clone(), here.installed.clone());
        rt.update(move |s, _| {
            Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
                sent.lock()
                    .unwrap()
                    .push((request.op(), request.params().clone()));
                match request.op() {
                    Op::CatalogInstalled => {
                        Ok(serde_json::to_vec(&*installed.lock().unwrap()).unwrap())
                    }
                    Op::CatalogReviewPrepare
                        if request.params()["change"]["approve_here"]["name"] == PERSONA =>
                    {
                        Ok(recorded("phone-prepare"))
                    }
                    Op::CatalogReviewPrepare => Ok(recorded("prepare-dependency-only")),
                    Op::CatalogReviewApply => apply(),
                    Op::CatalogReviewStatus => status(),
                    Op::CatalogUsedBy => Ok(serde_json::to_vec(&serde_json::json!({
                        "result": {"package": request.params()["package"], "users": []}
                    }))
                    .unwrap()),
                    _ => Err(CallError::Module(
                        serde_json::from_value(
                            serde_json::json!({"code": "unknown_method", "message": "not here"}),
                        )
                        .unwrap(),
                    )),
                }
            }));
        });
    }

    /// Catalog with everything an approval here needs, this computer named
    /// Studio, the flow marked on its own row, and its review open over the
    /// window with Approve ready to press.
    fn flow_review(here: &Here, apply: Answer, status: Answer) -> Runtime<App> {
        let host = Host::default();
        let mut rt = approval_window(&host, here, true);
        answering(&mut rt, here, apply, status);
        open_flow_review(&mut rt);
        rt
    }

    /// Picks the flow's own row and opens its review from the side, then
    /// waits until Approve can be pressed. The row may stand out of sight
    /// below the public packages, so it is picked as the arrows would.
    fn open_flow_review(rt: &mut Runtime<App>) {
        until(rt, |rt| {
            shown_local(&rt.state, crate::state::FIRST)
                .iter()
                .any(|offer| offer.subject.package == FLOW)
        });
        rt.update(|s, _| {
            s.windows.first_mut().panes.catalog.pick = Some(Pick::LocalOnly {
                name: FLOW.into(),
                version: "1.0.0".into(),
            })
        });
        until(rt, |rt| side_names(rt, FLOW));
        until_enabled(rt, FLOW);
        let (button, _) = approve_button(rt, FLOW).unwrap();
        rt.frame(1.);
        press(rt, &button);
        until(rt, |rt| approve(rt) == Some(true));
    }

    /// Approve, and whether it can be pressed, while it is drawn.
    fn approve(rt: &Runtime<App>) -> Option<bool> {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(review::INSTALL))
            .map(|e| !e.disabled)
    }

    fn shows(rt: &Runtime<App>, words: &str) -> bool {
        top_of(rt, words).is_some()
    }

    fn spoken(rt: &Runtime<App>, label: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.label.as_deref() == Some(label))
    }

    fn count(here: &Here, op: Op) -> usize {
        here.sent(op).len()
    }

    /// The review over the window, if one is.
    fn opened_here(rt: &Runtime<App>) -> Option<&review::Opened> {
        review::opened(&rt.state, rt.state.windows.id_of(crate::state::FIRST))
    }

    /// The review over the window: its opening, and what its last frame drew.
    fn drawn(rt: &Runtime<App>) -> (u64, alfonso_core::panes::catalog::review::Drawn) {
        let opened = opened_here(rt).expect("a review is open");
        (
            opened.opening_id(),
            opened.drawn.clone().expect("a frame was drawn"),
        )
    }

    /// Return on the dialog itself, which approves what the frame drew when
    /// Approve can be pressed.
    fn return_on_dialog(rt: &mut Runtime<App>) {
        rt.update(|_, tx| crate::ui::focus(tx, crate::dialog::SURFACE));
        rt.frame(0.);
        super::tests::key(rt, Key::Enter);
    }

    /// Every way to approve the frame drawn before: the press it carried,
    /// a click on the button and Return.
    fn press_every_way(
        rt: &mut Runtime<App>,
        before: &(u64, alfonso_core::panes::catalog::review::Drawn),
    ) {
        let (id, old) = before.clone();
        rt.update(move |s, tx| review::install_pressed(s, id, &old, tx));
        if let Some(at) = rect_of(rt, review::INSTALL) {
            crate::screen_tests::click(rt, at);
        }
        return_on_dialog(rt);
        settle(rt, 5);
    }

    fn attempt_key(rt: &Runtime<App>) -> Option<String> {
        opened_here(rt).and_then(|opened| opened.dialog.attempt_key().map(str::to_owned))
    }

    /// The dialog says whose approval it reviews, what it covers and on which
    /// computer. One press sends one apply of exactly that review, without
    /// selections, under one key, and nothing presses it again; the receipt
    /// names what was approved.
    #[test]
    fn approve_on_studio_sends_one_apply_of_the_review_drawn() {
        let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
        let mut rt = flow_review(&here, approved, status_applied);
        assert!(shows(&rt, "Review for Studio"));
        assert!(shows(&rt, approval::ALREADY_SELECTED));
        assert!(spoken(&rt, "Needs approval on Studio"));
        assert!(!spoken(&rt, "No approval needed on Studio"));
        assert!(shows(&rt, "@example/flow-board-tidy \u{b7} Version 1.0.0"));
        assert!(shows(
            &rt,
            "Only version 1.0.0 of this flow will be approved for Studio."
        ));
        assert!(shows(&rt, "Details") && shows(&rt, "Source code"));
        assert!(spoken(&rt, "Approve for Studio"));
        assert!(shows(&rt, "Cancel"));
        assert_eq!(count(&here, Op::CatalogReviewPrepare), 1);
        assert_eq!(count(&here, Op::CatalogReviewApply), 0);

        rt.frame(1.);
        press(&mut rt, review::INSTALL);
        until(&mut rt, |_| count(&here, Op::CatalogReviewApply) == 1);
        until(&mut rt, |rt| {
            shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
        });
        assert!(shows(&rt, "Approval for Studio"));
        let applied = here.sent(Op::CatalogReviewApply);
        let recorded: Value = serde_json::from_str(
            approve_record("apply-dependency-only")["request_bytes"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        let params = &applied[0];
        assert_eq!(params["review_id"], recorded["params"]["review_id"]);
        assert_eq!(params["review_digest"], recorded["params"]["review_digest"]);
        assert!(params.get("selections").is_none());
        let key = attempt_key(&rt).expect("the dialog shows the approval it sent");
        assert_eq!(params["request_key"], key.as_str());

        // Nothing presses it again: a held key, the button and Return.
        return_on_dialog(&mut rt);
        if let Some(at) = rect_of(&rt, review::INSTALL) {
            crate::screen_tests::click(&mut rt, at);
        }
        settle(&mut rt, 10);
        assert_eq!(count(&here, Op::CatalogReviewApply), 1);
        assert_eq!(count(&here, Op::CatalogReviewStatus), 0);
    }

    /// Only the inventory read after approval reports the flow as ready.
    #[test]
    fn a_saved_local_receipt_reads_its_computer_after_approval() {
        let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
        let mut rt = flow_review(&here, approved, status_applied);
        let before = count(&here, Op::CatalogInstalled);
        let mut active = installed_row(FLOW, "flow", false, None);
        active["here"] = serde_json::json!("active");
        *here.installed.lock().unwrap() = installed_list(vec![active]);
        rt.frame(1.);
        press(&mut rt, review::INSTALL);
        until(&mut rt, |rt| {
            shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
                && count(&here, Op::CatalogInstalled) > before
                && crate::source::catalog_reads::review_facts(&rt.state.data.cloud_catalog).1
        });
        settle(&mut rt, 3);
        assert_eq!(count(&here, Op::CatalogReviewApply), 1);
        assert_eq!(count(&here, Op::CatalogInstalled), before + 1);
        let row = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("catalog-review-computer-0"))
            .unwrap();
        assert_eq!(
            row.label.as_deref(),
            Some("Studio · This computer: Ready to use")
        );
        assert!(shows(&rt, "This version is ready."));
        assert!(rect_of(&rt, "catalog-review-computers").is_none());
        assert!(rect_of(&rt, "catalog-review-computer-1").is_none());
    }

    /// Keep the review but disable Approve while the connection cannot verify
    /// which instance of Fonsos and Projects is running. If the same instance
    /// returns, only a new press may approve.
    #[test]
    fn a_paused_pin_holds_approve_until_the_same_pin_returns() {
        let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
        let mut rt = flow_review(&here, approved, status_applied);
        rt.frame(1.);
        let before = drawn(&rt);
        assert!(before.1.tuple().is_some());
        rt.update(|s, _| suspend_approval_pin_for_test(s));
        until(&mut rt, |rt| approve(rt) == Some(false));
        // The checked review stays in sight.
        assert!(shows(&rt, "@example/flow-board-tidy \u{b7} Version 1.0.0"));
        press_every_way(&mut rt, &before);
        assert_eq!(count(&here, Op::CatalogReviewApply), 0);
        assert!(attempt_key(&rt).is_none());

        rt.update(|s, _| publish_approval_pin_for_test(s, 7));
        until(&mut rt, |rt| approve(rt) == Some(true));
        let (id, old) = before.clone();
        rt.update(move |s, tx| review::install_pressed(s, id, &old, tx));
        settle(&mut rt, 5);
        assert_eq!(count(&here, Op::CatalogReviewApply), 0);
        rt.frame(1.);
        press(&mut rt, review::INSTALL);
        until(&mut rt, |_| count(&here, Op::CatalogReviewApply) == 1);
        settle(&mut rt, 10);
        assert_eq!(count(&here, Op::CatalogReviewApply), 1);
    }

    /// A replacement instance of Fonsos and Projects invalidates the review.
    /// Only Close remains, and no press sends an approval.
    #[test]
    fn a_replaced_pin_ends_the_review_unsent() {
        let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
        let mut rt = flow_review(&here, approved, status_applied);
        rt.frame(1.);
        let before = drawn(&rt);
        rt.update(|s, _| publish_approval_pin_for_test(s, 8));
        until(&mut rt, |rt| shows(rt, "This review is out of date."));
        assert!(shows(&rt, "Review for Studio"));
        assert!(approve(&rt).is_none());
        assert!(shows(&rt, "Close"));
        press_every_way(&mut rt, &before);
        assert_eq!(count(&here, Op::CatalogReviewApply), 0);
        assert_eq!(count(&here, Op::CatalogReviewPrepare), 1);
    }

    /// Opens the flow's review and approves it with its answer lost.
    fn lost_approval(here: &Here) -> Runtime<App> {
        let mut rt = flow_review(here, lost, status_applied);
        rt.frame(1.);
        press(&mut rt, review::INSTALL);
        until(&mut rt, |rt| {
            shows(rt, "Studio hasn\u{2019}t confirmed the result.")
        });
        assert_eq!(count(here, Op::CatalogReviewApply), 1);
        rt
    }

    fn check_status_shown(rt: &Runtime<App>) -> bool {
        rect_of(rt, review::ACT).is_some()
    }

    /// After a lost reply, hide Check status until this connection can
    /// verify the service again. A new press then reads the result once
    /// by the original approval key.
    #[test]
    fn check_status_waits_for_the_same_pin_and_reads_once_by_the_original_key() {
        let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
        let mut rt = lost_approval(&here);
        let key = attempt_key(&rt).unwrap();
        assert!(check_status_shown(&rt));
        rt.update(|s, _| suspend_approval_pin_for_test(s));
        until(&mut rt, |rt| !check_status_shown(rt));
        let id = drawn(&rt).0;
        rt.update(move |s, tx| review::act_pressed(s, id, Act::CheckStatus, tx));
        settle(&mut rt, 5);
        assert_eq!(count(&here, Op::CatalogReviewStatus), 0);

        rt.update(|s, _| publish_approval_pin_for_test(s, 7));
        until(&mut rt, check_status_shown);
        rt.frame(1.);
        press(&mut rt, review::ACT);
        until(&mut rt, |rt| {
            shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
        });
        let status = here.sent(Op::CatalogReviewStatus);
        assert_eq!(status.len(), 1);
        assert_eq!(status[0]["request_key"], key.as_str());
        assert_eq!(count(&here, Op::CatalogReviewApply), 1);
        assert_eq!(count(&here, Op::CatalogReviewPrepare), 1);
    }

    /// After Fonsos and Projects is replaced, the directory still proves this
    /// is the computer the approval went to, so Check status reads it once by
    /// its original key through the new service. No repeat approval.
    #[test]
    fn check_status_after_a_replaced_pin_reads_the_proven_computer_once() {
        let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
        let mut rt = lost_approval(&here);
        let key = attempt_key(&rt).unwrap();
        rt.update(|s, _| publish_approval_pin_for_test(s, 8));
        settle(&mut rt, 5);
        until(&mut rt, check_status_shown);
        rt.frame(1.);
        press(&mut rt, review::ACT);
        until(&mut rt, |_| count(&here, Op::CatalogReviewStatus) == 1);
        settle(&mut rt, 10);
        let status = here.sent(Op::CatalogReviewStatus);
        assert_eq!(status.len(), 1);
        assert_eq!(status[0]["request_key"], key.as_str());
        assert_eq!(count(&here, Op::CatalogReviewApply), 1);
    }

    /// The line's key, as the list's slot names it.
    fn status_slot(rt: &Runtime<App>, key: &str) -> String {
        let pane = list_pane(rt);
        format!("catalog-slot-{pane}-status-{:x}", status_id(key))
    }

    /// An approval whose outcome isn't known has a line above the list's
    /// rows, whatever the chip and the words typed, never counted as a
    /// package and never naming its key. View status shows it again with
    /// nothing asked or sent; once its outcome is known the line goes.
    #[test]
    fn an_unknown_outcome_keeps_a_line_above_the_list_until_it_is_known() {
        let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
        let mut rt = lost_approval(&here);
        let key = attempt_key(&rt).unwrap();
        let words = "@example/flow-board-tidy 1.0.0 \u{b7} Approval on Studio";
        press(&mut rt, review::CANCEL);
        until(&mut rt, |rt| !reviewing(rt));
        until(&mut rt, |rt| shows(rt, words));
        let pane = list_pane(&rt);
        let flow = local_key(&rt, FLOW);
        let slot = status_slot(&rt, &key);
        let [_, line_y, ..] = rect_of(&rt, &slot).expect("the line is drawn");
        let first = shown_packages(&rt.state, crate::state::FIRST)[0]
            .name
            .clone();
        let first = rect_of(&rt, &row_key(pane, &Pick::Package(first)))
            .expect("the first package is drawn");
        assert!(line_y < first[1]);
        if let Some(row) = rect_of(&rt, &flow) {
            assert!(line_y < row[1]);
        }
        assert!(spoken(&rt, words));
        assert!(spoken(&rt, approval::VIEW_STATUS));
        // Never a package: not counted, not stepped onto.
        let counted = pane_count(&rt);
        assert_eq!(
            counted,
            Some(
                (shown_packages(&rt.state, crate::state::FIRST).len()
                    + shown_local(&rt.state, crate::state::FIRST).len())
                .to_string()
            )
        );
        // The key is never shown or spoken.
        assert!(rt.elements().iter().all(|e| {
            !e.text.as_deref().is_some_and(|text| text.contains(&key))
                && !e.label.as_deref().is_some_and(|label| label.contains(&key))
                && !e.key.as_deref().is_some_and(|name| name.contains(&key))
        }));
        // Through a chip and words that match nothing.
        press(&mut rt, &format!("catalog-{pane}-chip-Plugins"));
        rt.update(|s, _| {
            s.windows.first_mut().panes.catalog.query = TextEdit::new("nothing-at-all")
        });
        settle(&mut rt, 3);
        until(&mut rt, |rt| {
            shows(rt, words) && rect_of(rt, &flow).is_none()
        });

        let (prepares, reads, applies) = (
            count(&here, Op::CatalogReviewPrepare),
            count(&here, Op::CatalogReviewStatus),
            count(&here, Op::CatalogReviewApply),
        );
        let button = format!("catalog-{pane}-view-status-{:x}", status_id(&key));
        rt.frame(1.);
        press(&mut rt, &button);
        until(&mut rt, |rt| {
            attempt_key(rt).as_deref() == Some(key.as_str())
        });
        assert!(shows(&rt, "Approval for Studio"));
        assert!(check_status_shown(&rt));
        settle(&mut rt, 10);
        assert_eq!(
            (
                count(&here, Op::CatalogReviewPrepare),
                count(&here, Op::CatalogReviewStatus),
                count(&here, Op::CatalogReviewApply),
            ),
            (prepares, reads, applies)
        );

        rt.frame(1.);
        press(&mut rt, review::ACT);
        until(&mut rt, |rt| {
            shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
        });
        // The dialog still shows the result; the line is gone.
        until(&mut rt, |rt| rect_of(rt, &slot).is_none());
        assert!(!shows(&rt, words));
    }

    /// With the flow's approval still pending, the review of a persona that
    /// requires it says so with View status and Close, offers no Approve,
    /// and Return sends nothing. View status shows the flow's approval in
    /// its place with nothing asked or sent.
    #[test]
    fn a_pending_approval_holds_an_overlapping_review_with_view_status() {
        let host = Host::default();
        host.extra.lock().unwrap().extend([
            public(PERSONA, "persona", "1.0.0"),
            public(SECOND, "persona", "1.0.0"),
        ]);
        let here = Here::new(installed_list(vec![
            installed_row(PERSONA, "persona", false, None),
            installed_row(SECOND, "persona", false, None),
            installed_row(FLOW, "flow", true, Some(&[PERSONA, SECOND])),
        ]));
        let mut rt = approval_window(&host, &here, true);
        answering(&mut rt, &here, lost, status_applied);
        let flow = local_key(&rt, FLOW);
        // The extra personas push this row below the visible list on some
        // systems. A virtual row can have bounds before it can take a click.
        until(&mut rt, |rt| rect_of(rt, &flow).is_some());
        let list = super::list_key(list_pane(&rt));
        rt.update(|_, tx| tx.scroll_into_view_in(list.clone(), flow.clone()));
        until(&mut rt, |rt| {
            let Some([_, top, _, height]) = rect_of(rt, &list) else {
                return false;
            };
            rect_of(rt, &flow).is_some_and(|[_, y, _, h]| y >= top && y + h <= top + height)
        });
        press(&mut rt, &flow);
        until(&mut rt, |rt| side_names(rt, FLOW));
        until_enabled(&mut rt, FLOW);
        let (button, _) = approve_button(&rt, FLOW).unwrap();
        rt.frame(1.);
        press(&mut rt, &button);
        until(&mut rt, |rt| approve(rt) == Some(true));
        rt.frame(1.);
        press(&mut rt, review::INSTALL);
        until(&mut rt, |_| count(&here, Op::CatalogReviewApply) == 1);
        until(&mut rt, check_status_shown);
        let key = attempt_key(&rt).unwrap();
        press(&mut rt, review::CANCEL);
        until(&mut rt, |rt| !reviewing(rt));

        // The persona's row may be out of sight below the list's others.
        rt.update(|s, _| {
            s.windows.first_mut().panes.catalog.pick = Some(Pick::Package(PERSONA.into()))
        });
        until(&mut rt, |rt| side_names(rt, PERSONA));
        until_enabled(&mut rt, PERSONA);
        let (button, _) = approve_button(&rt, PERSONA).unwrap();
        rt.frame(1.);
        press(&mut rt, &button);
        let pending =
            "An earlier approval for @example/flow-board-tidy 1.0.0 is still pending on Studio.";
        until(&mut rt, |rt| shows(rt, pending));
        assert_eq!(count(&here, Op::CatalogReviewPrepare), 2);
        assert!(spoken(&rt, "No approval needed on Studio"));
        assert!(approve(&rt).is_none());
        assert!(shows(&rt, "Close"));
        assert!(rect_of(&rt, review::VIEW_STATUS).is_some());
        return_on_dialog(&mut rt);
        settle(&mut rt, 5);
        assert_eq!(count(&here, Op::CatalogReviewApply), 1);

        rt.frame(1.);
        press(&mut rt, review::VIEW_STATUS);
        until(&mut rt, |rt| {
            attempt_key(rt).as_deref() == Some(key.as_str())
        });
        settle(&mut rt, 10);
        assert_eq!(count(&here, Op::CatalogReviewPrepare), 2);
        assert_eq!(count(&here, Op::CatalogReviewApply), 1);
        assert_eq!(count(&here, Op::CatalogReviewStatus), 0);
    }

    /// How tall the drawn text `words` stands, if it is drawn.
    fn height_of(rt: &Runtime<App>, words: &str) -> Option<f32> {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words))
            .map(|e| e.rect[3])
    }

    /// A computer name too long for one line takes two lines in the heading
    /// and wraps in the captions and the note, never cut; Approve keeps the
    /// whole name in what it speaks.
    #[test]
    fn a_long_computer_name_wraps_rather_than_being_cut() {
        const LONG: &str = "Studio workstation in the north-east corner of the second floor \
            office at the far end of the long corridor";
        let host = Host::default();
        let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
        let mut rt = window_of((1280., 800.));
        let (installing, serving) = (host.clone(), here.clone());
        rt.update(move |s, _| {
            *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
            installing.install(s);
            serving.install(s);
            s.data.sign_ins_transport_epoch = Some(1);
            *s.live = Some(crate::source::Live::for_avatar_benchmark(Arc::new(|| {})));
            // The directory names this computer by the long name.
            Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(|_| {
                Ok(serde_json::to_vec(&serde_json::json!({"result": {
                    "generation": 1, "thisComputer": STUDIO, "projects": [],
                    "workspaces": [{"workspaceId": "ws-studio",
                        "computers": [{"machine": STUDIO, "name": LONG}]}]
                }}))
                .unwrap())
            }));
            s.show_view_keyed(rules::TITLE);
        });
        settle(&mut rt, 2);
        rt.update(|s, _| crate::source::catalog_reads::approval_ready_for_test(s));
        answering(&mut rt, &here, approved, status_applied);
        open_flow_review(&mut rt);
        let heading = format!("Review for {LONG}");
        let one_line = 18.;
        assert!(height_of(&rt, &heading).is_some_and(|tall| tall > 1.5 * one_line));
        let caption = format!("Needs approval on {LONG}").to_uppercase();
        assert!(height_of(&rt, &caption).is_some_and(|tall| tall > 1.5 * 14.));
        let note = format!("Only version 1.0.0 of this flow will be approved for {LONG}.");
        assert!(height_of(&rt, &note).is_some_and(|tall| tall > 1.5 * one_line));
        assert!(spoken(&rt, &format!("Approve for {LONG}")));
    }
}
