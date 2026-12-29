//! The Catalog place's side: the package or directory entry picked in the
//! list, in full, and for a package the one thing done with it from here
//! (`install`): adding it to an Alfonso, or using a memory pack for a
//! project. Connecting a plugin waits for the vault's own flow, so a
//! plugin's side only describes.

use alfonso_core::panes::catalog::add_server::local as adopt;
use alfonso_core::panes::catalog::local_only::{self, Offer};
use alfonso_core::panes::catalog::review::words::THIS_COMPUTER;
use alfonso_core::panes::catalog::{self as rules, Pick, mcp};
use alfonso_core::wire::cloud_catalog::browse::{Kind, Package, Plugin};
use alfonso_core::wire::cloud_catalog::directory::Entry;
use alfonso_core::wire::connections::NotAdded;
use alfonso_core::wire::projects::review::PackageRef;
use chrono::Datelike;
use rune::{El, Tx, col, row, text};

use super::super::flows::{caption, code, line, viewport};
use super::super::{Drawn, GUTTER, note};
use super::{command, entry_icon, mark};
use crate::icons;
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{HEADING, LABEL, S2, S4, S8, S10, TEXT};
use crate::ui::{REGULAR, SEMIBOLD, icon};

pub(super) mod ask_for_access;
pub(crate) mod program;

pub(super) fn scroll_key(pane: u64) -> String {
    format!("catalog-package-{pane}")
}

/// The side's heading in window `s`: "MCP server" while it shows one, else
/// the package side's own.
pub(crate) fn heading(s: &InWindow) -> &'static str {
    match &s.window().panes.catalog.pick {
        Some(Pick::Server(_) | Pick::LocalServer(_) | Pick::NotInstalled(_)) => mcp::SIDE_TITLE,
        _ => rules::SIDE_TITLE,
    }
}

pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let p = &s.palette;
    let held = &s.data.cloud_catalog;
    let body = match &s.window().panes.catalog.pick {
        Some(Pick::Package(name)) => held
            .packages
            .iter()
            .flatten()
            .find(|package| &package.name == name)
            .map(|package| package_side(s, pane, package)),
        Some(Pick::Server(id)) => program::gone(s, pane, id).or_else(|| {
            super::server(s, id).map(|server| {
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(GUTTER)
                    .child(server_head(
                        s,
                        server.name,
                        mcp::AT_ADDRESS,
                        Some(server.address()),
                        &mcp::installed_line(server.enabled_for()),
                    ))
                    .children(super::connection::server_section(s, pane, server))
                    .children(super::tools::server_section(s, pane, server))
                    .child(program::draw_removal(s, pane, server.row()))
            })
        }),
        Some(Pick::Entry(id)) => held
            .directory
            .listed()
            .into_iter()
            .find(|entry| &entry.id == id)
            .map(|entry| entry_side(s, entry)),
        Some(Pick::LocalOnly { name, version }) => s
            .window()
            .panes
            .catalog
            .offers
            .unlisted_row(held.packages.as_deref(), name, version)
            .map(|offer| local_side(s, pane, offer)),
        Some(Pick::NotInstalled(server)) => {
            super::not_installed(s, server).map(|row| not_installed_side(s, pane, row))
        }
        Some(Pick::LocalServer(id)) => {
            // A removed one says so, also while the overview still lists it.
            program::gone(s, pane, id)
                .or_else(|| super::local_server(s, id).map(|server| program::draw(s, pane, server)))
        }
        Some(Pick::Private(slot)) => super::persona_card::private_side(s, pane, slot),
        None => None,
    };
    let body = body.unwrap_or_else(|| col().w_full().child(note(rules::PICK, p).wrap()));
    Some(Drawn {
        body: scroll_body(
            s,
            pane,
            col().w_full().min_w(0.).px(GUTTER).pb(14.).child(body),
        ),
        recessed: false,
        column: None,
        count: None,
        bare: false,
        trailing: None,
    })
}

fn scroll_body(s: &InWindow, pane: u64, body: El) -> El {
    let at = s
        .window()
        .panes
        .catalog
        .scroll
        .borrow_mut()
        .entry(pane)
        .or_insert_with(|| rune::Live::new([0., 0.]))
        .clone();
    crate::ui::sight::scroller(viewport(pane, scroll_key(pane)))
        .on_focus_within_change(|s: &mut App, within, tx| super::side_focus(s, within, tx))
        .on_scroll_offset(move |position| {
            at.set([position.offset[1], position.max[1]]);
        })
        .child(body)
}

/// What a package's page is headed with: its title, or without one its short
/// name. The full name, with its scope, stands under it.
pub(super) fn title_of(package: &Package) -> &str {
    let title = package.title.as_deref();
    title.unwrap_or_else(|| package.short_name())
}

fn head(glyph: El, title: &str, name: &str, summary: &str, p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(
            row()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(glyph)
                .child(line(title, 15., SEMIBOLD, p.ink).min_w(0.).wrap_anywhere()),
        )
        .child(code(name, p).key("catalog-side-name"))
        // The publisher's own words, drawn as plain text.
        .child(
            line(summary, 12.5, REGULAR, p.ink_2)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// The amber box over something CortexKit hasn't reviewed, or a server that
/// didn't start. A name in it may be one long word.
fn warning(words: &str, p: &Palette) -> El {
    row()
        .key("catalog-warning")
        .role("note")
        .label(words)
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .px(S10)
        .py(S8)
        .radius(8.)
        .fill(p.warn.alpha(0.08))
        .child(icon(icons::module_icon(Some("shield-alert")), 14., p.warn).a11y_hidden())
        .child(
            line(words, 12., REGULAR, p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

fn fact(label: &str, value: String, p: &Palette) -> El {
    row()
        .role("label")
        .label(format!("{label}: {value}"))
        .items_baseline()
        .min_w(0.)
        .gap(S10)
        .child(line(label, 11.5, REGULAR, p.ink_3).w(96.))
        .child(
            line(value, 12.5, REGULAR, p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

fn package_side(s: &InWindow, pane: u64, package: &Package) -> El {
    let p = &s.palette;
    let open = super::manage::open_for(s, s.id(), &package.name);
    let year =
        chrono::DateTime::from_timestamp_millis(s.fleet_model().now).map_or(0, |at| at.year());
    let uses = super::uses(s, package);
    let here = rules::here(
        package,
        s.data.cloud_catalog.installed.as_ref(),
        uses.as_ref(),
    )
    .failing(s.data.cloud_catalog.pending_error_here());
    let installed = rules::installed_row(package, s.data.cloud_catalog.installed.as_ref());
    let facts = col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(fact("Kind", rules::kind_word(package.kind).into(), p))
        .child(fact("Publisher", rules::publisher(package), p))
        .child(fact(
            "Version",
            rules::version_line(package, s.data.cloud_catalog.installed.as_ref(), year),
            p,
        ))
        .children(
            rules::serves(package, crate::panes::projects::kinds(s))
                .map(|serves| fact("For", serves, p)),
        )
        .children(
            rules::ability_facts(package)
                .into_iter()
                .flat_map(rules::ability_rows)
                .map(|(label, words)| fact(label, words, p)),
        )
        .children(rules::side_here(package, here).map(|words| fact("Here", words, p)));
    // An approval sent this session whose outcome isn't known yet stands in
    // place of the side's other changes to the package.
    let pending = super::install::pending(s, pane, package);
    let listed = super::tools::section(s, pane, package);
    let tools = package
        .plugin
        .filter(|_| package.kind == Kind::Plugin)
        .filter(|plugin| {
            !matches!(plugin, Plugin::Discovery { .. })
                || (listed.is_none() && !super::connection::working(s, package))
        })
        .map(|plugin| caption(&rules::can_do(plugin), p).wrap());
    // An installed package's own parts: what uses it, its update and its
    // removal; the box that removes it stands in their place while open.
    let installed_parts: Vec<El> = match (open, installed) {
        (Some(super::Open::Remove(_)), _) => vec![super::manage::remove_box(s, pane, package)],
        (_, Some(installed)) => {
            std::iter::once(super::manage::used_by(s, pane, package, installed))
                .chain(
                    super::manage::update_section(s, pane, package, year)
                        .filter(|_| pending.is_none()),
                )
                .chain(
                    rules::removable(installed)
                        .then(|| super::manage::remove_button(s, pane, package)),
                )
                .collect()
        }
        (_, None) => match here {
            rules::Here::Removing(row) => vec![super::manage::used_by(s, pane, package, row)],
            _ => Vec::new(),
        },
    };
    // A persona's card leads with its own head, buttons and facts; the parts
    // below them are the Catalog's.
    let top: Vec<El> = if package.kind == Kind::Persona {
        let warning = rules::not_ours(package).map(|words| warning(&words, p));
        let here = rules::side_here(package, here);
        vec![super::persona_card::package_top(
            s, pane, package, here, warning,
        )]
    } else {
        vec![head(
            mark::draw(s, package.kind, package.icon.as_deref(), mark::Mark::Side),
            title_of(package),
            &package.name,
            &package.summary,
            p,
        )]
        .into_iter()
        .chain(rules::not_ours(package).map(|words| warning(&words, p)))
        .chain([caption(rules::ABOUT, p), facts])
        .collect()
    };
    sections()
        .children(top)
        .children(installed.and_then(|selected| {
            let offers = crate::source::catalog_reads::drawn_updates(s)?;
            rules::update::automatic::installed(offers, selected, s.zone())
                .map(|words| caption(&words, p).wrap())
        }))
        // The approval this computer still needs for the version selected
        // here, directly under the facts and before the package's other
        // actions; it names the selected release, not the catalog's latest.
        .children(
            super::picked_offer(s, s.id())
                .filter(|offer| offer.subject.package == package.name)
                .map(|offer| approval(s, pane, offer)),
        )
        .children(tools)
        .children(super::connection::section(s, pane, package))
        .children(listed)
        .children(match pending {
            Some(pending) => Some(pending),
            None => super::install::draw(s, pane, package),
        })
        // What the last choice saved here is like on each computer, kept
        // on the package's page once its review has closed.
        .children(super::review::results::list(
            s,
            crate::source::catalog_reads::reviews::HERE,
            &package.name,
        ))
        .children(
            rules::ability_facts(package)
                .and_then(rules::elsewhere)
                .map(|words| elsewhere(pane, words, p)),
        )
        .children(installed_parts)
}

/// The line that stands where an Install button would be, for an ability
/// that doesn't run on this computer: it names the systems to install it
/// from instead.
fn elsewhere(pane: u64, words: String, p: &Palette) -> El {
    line(words, 11.5, REGULAR, p.ink_3)
        .key(format!("catalog-{pane}-elsewhere"))
        .role("note")
        .min_w(0.)
        .wrap()
}

/// The side's column of a package's parts, each apart from the next.
fn sections() -> El {
    col().w_full().min_w(0.).gap(14.)
}

/// The side of a program set up in this computer's MCP server settings that
/// CortexKit hasn't installed: its slug, what it is, the program it runs,
/// and Install…, which opens Install MCP server at its review.
fn not_installed_side(s: &InWindow, pane: u64, row_read: &NotAdded) -> El {
    let p = &s.palette;
    let server = row_read.server.clone();
    let button = command(p, adopt::INSTALL, Weight::Primary, Size::Form, true)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            crate::dialog::add_server::open_local(s, &server, tx)
        })
        .press_on_return()
        .key(install_key(pane))
        .min_w(0.)
        .shrink();
    sections()
        .child(server_head(
            s,
            &row_read.server,
            adopt::META,
            None,
            adopt::BODY,
        ))
        .child(fact(adopt::PROGRAM, row_read.program(), p))
        .child(row().w_full().min_w(0.).child(button))
}

/// The head of an MCP server's side: its name whole, wrapped where it must
/// (a cut name could pass for another), what kind of server it is in quiet
/// type, its address in code type when it has one, and `line`.
fn server_head(s: &InWindow, name: &str, kind: &str, address: Option<&str>, line: &str) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .items_start()
                .child(mark::draw(s, Kind::Plugin, None, mark::Mark::Side))
                .child(
                    text(name.to_owned())
                        .font(HEADING)
                        .color(p.ink)
                        .key("catalog-side-name")
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                ),
        )
        .child(
            text(kind.to_owned())
                .font(TEXT)
                .color(p.ink_3)
                .min_w(0.)
                .shrink()
                .wrap(),
        )
        .children(address.map(|address| code(address, p).key("catalog-side-address")))
        .child(
            text(line.to_owned())
                .font(TEXT)
                .color(p.ink_2)
                .min_w(0.)
                .shrink()
                .wrap(),
        )
}

/// The key of Install… on the side of pane `pane`.
pub(crate) fn install_key(pane: u64) -> String {
    format!("catalog-{pane}-install-local")
}

/// The side of a row of its own: what this computer's list of what's
/// installed says of the release, and its one action, approving it here.
/// Nothing a public package would bring (a summary, a publisher, Install,
/// Update, Remove, tools or a project) stands here.
fn local_side(s: &InWindow, pane: u64, offer: &Offer) -> El {
    let p = &s.palette;
    let facts = col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(fact("Kind", rules::kind_word(offer.kind).into(), p))
        .child(fact("Version", offer.subject.version.clone(), p));
    sections()
        .child(
            row()
                .min_w(0.)
                .gap(S8)
                .items_start()
                .child(mark::draw(s, offer.kind, None, mark::Mark::Side))
                .child(
                    text(&offer.subject.package)
                        .font(HEADING)
                        .color(p.ink)
                        .key("catalog-side-name")
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                ),
        )
        .child(caption(rules::ABOUT, p))
        .child(facts)
        .child(approval(s, pane, offer))
}

/// The approval this computer still needs: "Approval needed on Studio",
/// each marked release the review must cover by its exact name and
/// version, and "Review and approve here", which opens that review. The
/// button waits while the read it rests on is being made again, or until
/// the connection, its service and this computer are all known.
fn approval(s: &InWindow, pane: u64, offer: &Offer) -> El {
    let p = &s.palette;
    let computer = super::approval_computer_name(s);
    let warning = local_only::approval_needed(computer.as_deref().unwrap_or(THIS_COMPUTER));
    let enabled = super::approval_enabled(s, s.id());
    let subject = offer.subject.clone();
    let key = super::approve_key(pane, &subject);
    let words = local_only::REVIEW_AND_APPROVE;
    // In a narrow side the button stops at the side's width and its words
    // give way, while its spoken label keeps them whole.
    let mut button = action::button(p, words, Weight::Plain, Size::Compact, enabled)
        .focus_on_press()
        .press_on_return()
        .key(key)
        .min_w(0.)
        .shrink();
    if enabled {
        button =
            button.on_press(move |s: &mut App, tx: &mut Tx| approve_pressed(s, pane, &subject, tx));
    }
    col()
        .key(format!("catalog-{pane}-approval"))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            row()
                .role("note")
                .label(warning.clone())
                .w_full()
                .min_w(0.)
                .items_start()
                .gap(S8)
                .child(icon(&icons::CIRCLE_ALERT, 14., p.page_warning).a11y_hidden())
                .child(
                    text(warning)
                        .font(LABEL)
                        .color(p.page_warning)
                        .grow(1.)
                        .min_w(0.)
                        .wrap(),
                ),
        )
        .children(offer.lines().into_iter().map(|words| {
            text(words)
                .font(TEXT)
                .color(p.ink_2)
                .min_w(0.)
                .wrap_anywhere()
        }))
        .child(row().w_full().min_w(0.).child(button))
}

/// "Review and approve here" for `subject` on the side of pane `pane`:
/// opens that review only while this window's side still offers exactly
/// that release and the offer can be acted on now. A press that began
/// before the release changed, or before its offer retired, opens nothing.
fn approve_pressed(s: &mut App, pane: u64, subject: &PackageRef, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let offered = super::picked_offer(s, window).is_some_and(|offer| offer.subject == *subject);
    if !offered || !super::approval_enabled(s, window) {
        return;
    }
    let control = super::approve_key(pane, subject);
    super::review::open_approval(s, pane, control, subject, None, tx);
}

fn entry_side(s: &InWindow, entry: &Entry) -> El {
    let p = &s.palette;
    let name = entry
        .source
        .as_ref()
        .map_or(entry.id.as_str(), |source| source.reference.as_str());
    let facts = col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(fact("Kind", "Open directory entry".into(), p))
        .children(entry.host().map(|host| fact("Calls go to", host, p)))
        .children(rules::sign_in(entry).map(|words| fact("Sign-in", words, p)));
    col()
        .w_full()
        .min_w(0.)
        .gap(14.)
        .child(head(
            entry_icon(s, entry, 18., p.ink),
            &entry.name,
            name,
            &entry.summary,
            p,
        ))
        .child(warning(rules::DIRECTORY_WARNING, p))
        .child(caption(rules::ABOUT, p))
        .child(facts)
}
