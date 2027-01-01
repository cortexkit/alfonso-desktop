use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use alfonso_core::panes::connection_rules::WITHOUT_SIGN_IN;
use alfonso_core::panes::connections::Shown as Health;
use alfonso_core::sign_ins::connect_github as github_rules;
use alfonso_core::sign_ins::names::{self, Picture};
use alfonso_core::sign_ins::uses::{self, Listing};
use alfonso_core::sign_ins::{
    self, Tile, gateway, plans, rows, search as search_rules, this_computer_only, words,
};
use alfonso_core::vault_view::Names;
use alfonso_core::wire::connectors::{Connector, LostLogin, State as Status};
use rune::{Color, Cursor, El, GrowthSpec, IntoPressHandler, Key, Mods, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::outside::Below;
use super::services::{self, Service};
use super::{TITLE, actions, add, detail, github, note, row_key, session, viewport_key};
use crate::holder::pane_key;
use crate::icons::{CHEVRON_DOWN, CHEVRON_RIGHT};
use crate::panes::flows::{line, viewport};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    CONTROL_CHIP, GROUP_ABOVE, GROUP_BELOW, S2, S4, S6, S8, S10, S12, SIGN_IN_ROW_FACTS,
    SIGN_IN_ROW_TITLE,
};
use crate::ui::{REGULAR, SEMIBOLD, icon};

pub(super) const ADD: &str = "Add a sign-in or a key…";
/// The Add button at the end of the place's title.
pub(super) const ADD_KEY: &str = "sign-ins-add";
pub(super) const ROW: f32 = 48.;
pub(super) const DISCLOSURE_SIZE: f32 = 13.;
/// A row's tile, half the side of a website's saved icon
/// ([`alfonso_core::site_icons::PIXELS`]), so the icon is drawn at twice the
/// screen's density.
const TILE: f32 = 27.;
const TILE_CORNER: f32 = 6.;
/// The row title and its opened details start after the chevron and tile.
pub(super) const TITLE_INSET: f32 = S12 + DISCLOSURE_SIZE + S8 + TILE + S8;
/// The room between a row's title and the facts beside it.
pub(super) const FACTS_GAP: f32 = 9.;

enum Entry {
    Group(&'static str),
    Github {
        last: bool,
    },
    /// One listing of a vault row, by the row's place in the vault's list.
    Row {
        index: usize,
        listing: Listing,
        first: bool,
        last: bool,
        /// It shows its search provider's searches this month while closed.
        summary: bool,
        /// Another row of the section says the same, so it names its
        /// server's host too.
        host: bool,
    },
    /// A GitHub bot, by its place in the overview's list and its Alfonso.
    Bot {
        index: usize,
        agent: String,
        first: bool,
        last: bool,
    },
    /// A service that needs no sign-in.
    Service {
        service: Service,
        first: bool,
        last: bool,
    },
    Lost {
        login: LostLogin,
        first: bool,
        last: bool,
    },
}

pub(super) fn draw(s: &InWindow, pane: u64) -> El {
    let view = &s.panes.sign_ins;
    let vault = &view.vault;
    let github = github::shown(s, pane).is_some();
    let storyboard_narrow = view.preview == Some(super::scenes::Preview::Narrow);
    let narrow = storyboard_narrow || super::super::room(pane).is_some_and(|[w, _]| w < 620.);
    let add = (!vault.unrecognised()).then(|| {
        // A row's or an install card's sign-in holds the vault's one
        // sign-in until it ends. Add's own flow does not: a press brings
        // its dialog back, here or in the window that shows it.
        let held = vault.sign_in_open() && !vault.panel().is_some_and(add::is_add);
        super::add_button(s, ADD, !held, add::open)
            .key(ADD_KEY)
            .on_key(|s: &mut App, event, tx| {
                if event.mods != Mods::default() || event.key != Key::Enter {
                    return false;
                }
                add::open(s, tx);
                true
            })
    });
    let mut root = super::page(s, pane, false, add);
    if storyboard_narrow {
        root = root.max_w(560.);
    }
    let damage = s.data.connections.damage.as_ref();
    let root = root
        .children(damage.map(|damage| {
            super::super::damaged_notice(
                s,
                pane,
                super::TITLE,
                damage,
                vault.rows().is_some() || s.data.connections.overview.is_some(),
            )
        }))
        .children(crate::panes::computers::removal::keys_lines(s))
        .children(vault.unrecognised().then(|| unavailable(s)))
        .children(vault.list_failure().map(|message| note(s, message)))
        .children(vault.list_notice().map(|message| note(s, message)))
        .children(
            (!vault.unrecognised())
                .then(|| super::recovery::strip(s))
                .flatten(),
        )
        .children(
            (!vault.unrecognised())
                .then(|| super::recovery::passkey_strip(s))
                .flatten(),
        )
        .children(
            (!vault.unrecognised())
                .then(|| super::recovery::password_strip(s))
                .flatten(),
        )
        // An install card's sign-in shows here too, under its own words, and
        // so does Add's while its dialog is closed; a row's shows in its row.
        .children(super::away::boxed(s).map(|panel| {
            session::draw(
                s,
                pane,
                session::Face {
                    key_note: vault.panel_key_note(panel),
                    ..session::Face::from(panel)
                },
            )
        }))
        .children(super::search::offered(s).then(|| super::search::field(s, pane)))
        .children(match vault.rows() {
            Some([])
                if !github
                    && vault.lost_logins().is_empty()
                    && super::outside::bots(s).is_empty()
                    && services::without_sign_in(s).is_empty() =>
            {
                Some(note(s, words::EMPTY_LIST))
            }
            Some(rows) => Some(inventory(s, pane, rows, narrow)),
            None if !vault.unrecognised() && vault.list_failure().is_none() => {
                Some(note(s, "Reading the vault’s list…"))
            }
            None => None,
        })
        .children((github && vault.rows().is_none()).then(|| inventory(s, pane, &[], narrow)))
        .children(
            super::outside::unread(s)
                .filter(|_| damage.is_none())
                .map(|words| note(s, words)),
        );
    crate::ui::sight::scroller(viewport(pane, viewport_key(pane)))
        .items_center()
        .child(root)
        .on_mount(move |s: &mut App, tx| {
            // A dialog open over the page keeps the keyboard.
            if s.windows.get(tx.window_key()).dialog.is_some() {
                return;
            }
            let view = &s.panes.sign_ins;
            // A picture of a control with the keyboard on it shows its ring,
            // as a key that moved focus there would.
            if let Some(listing) = &view.picture_focus {
                tx.focus_when_shown(super::detail::keep_key(pane, listing), true);
                return;
            }
            let key = if view.preview.is_some_and(|scene| scene.focuses_key()) {
                session::SECRET.into()
            } else if view
                .vault
                .panel()
                .is_some_and(|panel| panel.account_question().is_some())
            {
                super::other_account::KEEP.into()
            } else {
                pane_key(pane)
            };
            crate::ui::focus(tx, key);
        })
}

fn unavailable(s: &App) -> El {
    let p = &s.palette;
    col()
        .gap(5.)
        .px(S12)
        .py(S10)
        .radius(8.)
        .fill(p.info_wash)
        .border(1., p.info_rule)
        .border_layout()
        .child(line(words::UNRECOGNISED_TITLE, 13., SEMIBOLD, p.ink).wrap_anywhere())
        .child(note(s, words::UNRECOGNISED_TEXT))
        .child(line(words::UNRECOGNISED_COMMAND, 12.5, SEMIBOLD, p.ink))
}

fn inventory(s: &InWindow, pane: u64, rows: &[Connector], narrow: bool) -> El {
    let window = s.id();
    let index: HashMap<_, _> = rows.iter().enumerate().map(|(i, r)| (&r.id, i)).collect();
    let groups = super::search::groups(&s.panes.sign_ins);
    // Of keys sharing one search provider's count, only the first listing in
    // sight under Search shows it.
    let summary = super::outside::summary_rows(
        s,
        groups
            .iter()
            .filter(|group| uses::shows_searches(group.section))
            .flat_map(|group| group.rows.iter().map(|row| row.id.as_str())),
    );
    // Told over all of the vault's rows, so that a search changes no words.
    let alike: BTreeSet<_> = s
        .panes
        .sign_ins
        .vault
        .names()
        .alike(rows, |connector| Words::of(s, connector).line());
    let mut entries = Vec::new();
    let mut github = github::shown(s, pane).is_some();
    for group in &groups {
        entries.push(Entry::Group(group.heading));
        let with_github = github
            && group
                .rows
                .iter()
                .any(|row| github_rules::is_github_key(row));
        if with_github {
            entries.push(Entry::Github { last: false });
            github = false;
        }
        let count = group.rows.len();
        for (i, connector) in group.rows.iter().enumerate() {
            entries.push(Entry::Row {
                index: index[&connector.id],
                listing: Listing::new(group.section, connector.id.as_str()),
                first: i == 0 && !with_github,
                last: i + 1 == count,
                summary: uses::shows_searches(group.section)
                    && summary.contains(&connector.id.as_str()),
                host: alike.contains(&(group.section, connector.id.clone())),
            });
        }
    }
    if github {
        entries.push(Entry::Group(github_rules::NAME));
        entries.push(Entry::Github { last: true });
    }
    let bots = super::search::bots(s);
    if !bots.is_empty() {
        entries.push(Entry::Group(alfonso_core::panes::connections::BOTS));
        for (i, (index, bot)) in bots.iter().enumerate() {
            entries.push(Entry::Bot {
                index: *index,
                agent: bot.agent_id.clone(),
                first: i == 0,
                last: i + 1 == bots.len(),
            });
        }
    }
    let free = super::search::services(s);
    // A bot, service or lost login picked before the search hid it no longer
    // holds the keyboard, so the vault's picked row shows that it does.
    let below = super::outside::picked_below(s);
    if !free.is_empty() {
        entries.push(Entry::Group(WITHOUT_SIGN_IN));
        let count = free.len();
        for (i, service) in free.into_iter().enumerate() {
            entries.push(Entry::Service {
                service,
                first: i == 0,
                last: i + 1 == count,
            });
        }
    }
    let lost = super::other_computers::matching_lost(s);
    if !lost.is_empty() {
        entries.push(Entry::Group(alfonso_core::sign_ins::other_computers::LOST));
        let count = lost.len();
        for (i, login) in lost.into_iter().enumerate() {
            entries.push(Entry::Lost {
                login: login.clone(),
                first: i == 0,
                last: i + 1 == count,
            });
        }
        let _ = (s.fleet_model().now, s.zone());
    }
    if entries.is_empty()
        && let Some(typed) = super::search::typed(s)
    {
        return note(s, &search_rules::nothing_matches(typed)).role("status");
    }
    // Builders run during layout. Register what they draw before Rune keeps
    // the pane, including the names an already paired computer can supply.
    let _ = (&*s.data.computers, crate::panes::shows_ring(s, pane));
    // The rows' pictures, which come later than the rows.
    let _ = (&*s.data.cloud_catalog, &*s.data.site_icons);
    super::outside::register(s);
    super::moving::register(s);
    let _ = crate::source::routing_page::paid::question(s);
    let opened = s.panes.sign_ins.vault.opened_row();
    if rows.iter().any(|row| {
        row.added_at_ms.is_some() || (opened == Some(row.id.as_str()) && row.condition.is_some())
    }) {
        let _ = (s.fleet_model().now, s.zone());
    }
    let picked = actions::picked(&s.panes.sign_ins);
    let entries = Rc::new(entries);
    let keys = entries.clone();
    col()
        .key(inventory_key(pane))
        .role("list")
        .label(TITLE)
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            entries.len(),
            ROW,
            move |_: &App, i| match &keys[i] {
                Entry::Group(heading) => format!("sign-ins-{pane}-group-{heading}").into(),
                Entry::Github { .. } => format!("sign-ins-{pane}-github").into(),
                Entry::Row { listing, .. } => row_key(pane, listing).into(),
                Entry::Bot { agent, .. } => super::outside::bot_key(pane, agent).into(),
                Entry::Service { service, .. } => services::free_key(pane, &service.id).into(),
                Entry::Lost { login, .. } => super::other_computers::lost_key(pane, login).into(),
            },
            move |s: &App, i| {
                // Rune builds the rows in sight later, handing each the app.
                let s = &InWindow::new(s, window);
                match &entries[i] {
                    Entry::Group(heading) => {
                        line(heading.to_uppercase(), 11., SEMIBOLD, s.palette.ink_3)
                            .role("heading")
                            .label(*heading)
                            // Clear of the cards above and of the first card
                            // under it, whose edge and fill would otherwise
                            // sit against its words.
                            .pt(if i == 0 { 0. } else { GROUP_ABOVE })
                            .pb(GROUP_BELOW)
                    }
                    Entry::Github { last } => github::draw(s, pane, *last, narrow),
                    Entry::Row {
                        index,
                        listing,
                        first,
                        last,
                        summary,
                        host,
                    } => s
                        .panes
                        .sign_ins
                        .vault
                        .rows()
                        .and_then(|rows| rows.get(*index))
                        .filter(|connector| {
                            connector.id == listing.id
                                && uses::sections(connector).contains(&listing.section)
                        })
                        .map_or_else(el, |connector| {
                            card(
                                s,
                                pane,
                                connector,
                                listing,
                                CardFace {
                                    first: *first,
                                    last: *last,
                                    narrow,
                                    picked: below.is_none() && picked.as_ref() == Some(listing),
                                    summary: *summary,
                                    host: *host,
                                },
                            )
                        }),
                    Entry::Bot {
                        index,
                        agent,
                        first,
                        last,
                    } => super::outside::bots(s)
                        .get(*index)
                        .filter(|bot| bot.agent_id == *agent)
                        .map_or_else(el, |bot| {
                            super::outside::bot_card(s, pane, bot, *first, *last)
                        }),
                    Entry::Service {
                        service,
                        first,
                        last,
                    } => services::free_card(
                        s,
                        pane,
                        service,
                        *first,
                        *last,
                        narrow,
                        matches!(&below, Some(Below::Service(id)) if *id == service.id),
                    ),
                    Entry::Lost { login, first, last } => super::other_computers::lost_row(
                        s,
                        pane,
                        login,
                        *first,
                        *last,
                        narrow,
                        below.as_ref() == Some(&Below::lost(login)),
                    ),
                }
            },
        )
        .virtual_overscan(0.5, 0.25)
}

struct CardFace {
    first: bool,
    last: bool,
    narrow: bool,
    picked: bool,
    /// It shows its search provider's searches this month while closed.
    summary: bool,
    /// Its second line ends with its server's host.
    host: bool,
}

/// What a row says beside its name, whichever section lists it.
struct Words<'a> {
    name: &'a str,
    copy: Option<rows::CopyFacts>,
    gateway: Option<String>,
    who: Option<&'a str>,
    label: Option<&'a str>,
    added: Option<String>,
    this_computer_only: bool,
}

impl<'a> Words<'a> {
    fn of(s: &'a App, connector: &'a Connector) -> Self {
        let vault = &s.panes.sign_ins.vault;
        let names = vault.names();
        let mut copy = connector
            .home_computer
            .as_ref()
            .and_then(|_| rows::copy_facts(connector, &ComputerNames(s)));
        let gateway = gateway::row_line(connector, vault.gateway_choices());
        if let (Some(copy), Some(models)) = (&mut copy, &gateway) {
            copy.line = format!("{} · {models}", copy.line).into();
        }
        Self {
            name: names.name(connector),
            copy,
            gateway,
            who: names.who(connector),
            label: names.label(connector),
            added: connector
                .added_at_ms
                .and_then(|ms| rows::added(ms, s.fleet_model().now, s.zone())),
            this_computer_only: connector.this_computer_only,
        }
    }

    /// Whose it is, or what kind of row it is.
    fn who(&self) -> Option<&str> {
        self.copy
            .as_ref()
            .map(|facts| facts.line.as_ref())
            .or(self.gateway.as_deref())
            .or(self.who)
    }

    /// Everything the row says, to tell it from another by.
    fn line(&self) -> String {
        [
            Some(self.name),
            self.this_computer_only.then_some(this_computer_only::MARK),
            self.who(),
            self.label,
            self.added.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
    }
}

/// The listing `at` of the vault row `connector`, as its buttons name it to a
/// screen reader: what tells the row from the others, without how it stands.
pub(super) fn called(s: &App, connector: &Connector, at: &Listing) -> String {
    let mut called = Words::of(s, connector).line();
    // Two accounts of one server read alike but for where the server is.
    let host = names::host(connector).filter(|host| !called.contains(host));
    let under = under(connector, at);
    for part in [host, under.as_deref()].into_iter().flatten() {
        called.push_str(", ");
        called.push_str(part);
    }
    called
}

/// Two listings of one key read alike but for the section each is under, which
/// their spoken names say.
fn under(connector: &Connector, at: &Listing) -> Option<String> {
    (uses::sections(connector).len() > 1).then(|| format!("under {}", at.section.heading()))
}

/// The listing `at` of the vault row `connector`.
fn card(
    s: &InWindow,
    pane: u64,
    connector: &Connector,
    at: &Listing,
    CardFace {
        first,
        last,
        narrow,
        picked,
        summary,
        host,
    }: CardFace,
) -> El {
    let p = &s.palette;
    let view = &s.panes.sign_ins;
    let vault = &view.vault;
    // A copy whose login's own computer said more than this one knows yet.
    let held = vault.shown(connector);
    let connector = held.as_ref();
    let id = connector.id.as_str();
    // Only this listing opens, though the row is open under every section.
    let opened = match view.row_feedback.start.as_ref() {
        Some(start) if matches!(start.from, super::row_feedback::From::Row(_)) => {
            start.prior_opening.as_ref() == Some(at)
        }
        _ => actions::opened(view).as_ref() == Some(at),
    };
    let provider = connector.fusiform_provider_id.as_deref();
    let name = provider.and_then(|id| vault.catalog_name(id));
    let plan = plans::plan_label(connector).filter(|_| uses::shows_plan(connector, at.section));
    let mut status = rows::row_status(connector, name);
    if session::row_face(s, id).is_some_and(|face| {
        matches!(
            face.phase,
            alfonso_core::sign_ins::state::PanelPhase::Live(
                alfonso_core::wire::login::Mode::Loopback
                    | alfonso_core::wire::login::Mode::Paste
                    | alfonso_core::wire::login::Mode::Device
            ) | alfonso_core::sign_ins::state::PanelPhase::Starting
        )
    }) {
        status.line = Some(words::SIGNING_IN.into());
    }
    let words = Words::of(s, connector);
    let copy = words.copy.as_ref();
    let who = words.who();
    let (label, added, shown_name) = (words.label, words.added.as_deref(), words.name);
    let host = names::host(connector).filter(|_| host);
    let key = vault
        .row_key(id)
        .expect("the card comes from the current inventory");
    let disclosure_key = format!("{}-disclose", row_key(pane, at));
    // Service Connections' word on the connections that use this key, where
    // the vault's own status says nothing, and a search key's searches this
    // month, at the end of its closed listing under Search.
    let on_its_way = super::moving::line(s, connector).filter(|_| status.line.is_none());
    let health = (status.line.is_none() && on_its_way.is_none())
        .then(|| super::outside::health(s, connector))
        .flatten();
    let searches = (summary && !opened && status.line.is_none() && plan.is_none())
        .then(|| super::outside::row_searches(s, connector))
        .flatten();
    let summary_plan = plan.filter(|_| status.line.is_none() && (!opened || copy.is_none()));
    let details = opened.then(|| {
        detail::draw(
            s,
            pane,
            detail::Detail {
                connector,
                listing: at,
                plan,
                provider_name: name,
                status: &status,
                copy: words.copy.clone(),
                narrow,
            },
        )
    });
    let outside = health
        .filter(|health| {
            !(*health == Health::NotWorking && details.as_ref().is_some_and(|(_, said)| *said))
        })
        .and_then(|health| health.row_words().map(|words| (words, health.warns())));
    let under = under(connector, at);
    let marked = connector.this_computer_only;
    let hidden = super::other_computers::hidden_words(vault, connector);
    let spoken = [
        Some(shown_name),
        connector.gateway.as_ref().map(|_| gateway::ROW_CHIP),
        marked.then_some(this_computer_only::MARK),
        who,
        label,
        added,
        host,
        status.line.as_deref(),
        on_its_way.as_ref().map(|line| line.spoken.as_str()),
        outside.map(|(words, _)| words),
        summary_plan,
        searches.as_deref(),
        under.as_deref(),
        hidden.as_ref().map(|words| words.shown(opened)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let mark = if health.is_some_and(Health::warns) {
        p.warn
    } else {
        mark(connector, status.line.is_some(), p)
    };
    // The row's muted words. Each use says how they give way in a narrow row.
    let muted_words = |words: &str| {
        line(words, SIGN_IN_ROW_FACTS, REGULAR, p.ink_3)
            .min_w(0.)
            .shrink()
    };
    let secondary = |words: &str| muted_words(words).truncate();
    let who = who.filter(|&caption| {
        !(opened
            && copy.is_none()
            && connector.kind == alfonso_core::wire::connectors::Kind::Account
            && vault.names().account(connector) == Some(caption)
            && !services::for_row(s, connector).is_empty())
    });
    let facts = (label.is_some() || added.is_some() || host.is_some()).then(|| {
        [who, label, added, host]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    });
    let conflict = connector
        .sync_conflict
        .as_ref()
        .filter(|_| !vault.unrecognised());
    let muted = if let Some(facts) = &facts {
        // The label distinguishes keys with the same name, even in a narrow pane.
        Some(
            muted_words(facts)
                .key(format!("{}-muted", row_key(pane, at)))
                .wrap_anywhere(),
        )
    } else if opened && copy.is_some() {
        // Keep the full name of the computer these buttons act on.
        who.map(|name| muted_words(name).wrap_anywhere())
    } else {
        who.map(secondary)
    };
    // A key kept on this computer alone says so first, before its other facts.
    let muted = if marked {
        Some(
            row()
                .min_w(0.)
                .shrink()
                .center_y()
                .gap(S6)
                .child(super::this_computer_only::mark(s))
                .children(muted.map(|muted| {
                    row()
                        .min_w(0.)
                        .shrink()
                        .center_y()
                        .gap(S6)
                        .child(muted_words("·").a11y_hidden())
                        .child(muted)
                })),
        )
    } else {
        muted
    };
    // Google's suspension takes a sentence: it goes on its own line under
    // the name and identity and wraps there, leaving the name whole and room
    // for the row's controls at its end.
    let suspension = rows::shows_suspension(connector);
    let title = line(shown_name, SIGN_IN_ROW_TITLE, SEMIBOLD, p.ink)
        .key(format!("{}-name", row_key(pane, at)))
        .min_w(0.)
        .shrink()
        .truncate();
    let gateway_chip = connector
        .gateway
        .as_ref()
        .map(|_| chip(s, gateway::ROW_CHIP));
    let dim = view
        .row_feedback
        .start
        .as_ref()
        .is_some_and(|start| start.at == *at);
    let removing = view
        .row_feedback
        .remove
        .as_ref()
        .filter(|remove| remove.at.id == id);
    let status_line = status
        .line
        .as_deref()
        .map(|message| {
            // A condition shown in place of the state keeps the warning's
            // ink, even on a signed-out row.
            let ink = if matches!(connector.status.state, Status::SignedOut | Status::Unknown)
                && rows::shown_condition(connector).is_none()
            {
                p.ink_3
            } else {
                p.in_words(mark)
            };
            (message, ink)
        })
        .or(on_its_way
            .as_ref()
            .map(|line| (line.shown.as_str(), p.ink_3)))
        // Service Connections' word, only where the vault's own says nothing.
        .or(outside.map(|(words, warns)| (words, if warns { p.page_warning } else { p.ink_3 })))
        .map(|(message, ink)| {
            let line = line(message, 12.5, REGULAR, ink)
                .key(format!("{}-status", row_key(pane, at)))
                .opacity(if dim { 0.55 } else { 1. })
                .min_w(0.)
                .shrink();
            if suspension {
                line.wrap()
            } else {
                line.truncate()
            }
        });
    // The words stack in a narrow row and sit side by side otherwise, except
    // a suspension's, which goes on its own line under the others.
    let stacked = || col().gap(1.);
    let side_by_side = || {
        row()
            .center_y()
            .gap(if conflict.is_some() { S6 } else { FACTS_GAP })
    };
    let title_and_facts = if narrow {
        stacked()
            .child(title)
            .children(gateway_chip)
            .children(muted)
            .children(status_line)
    } else if suspension {
        stacked()
            .child(
                side_by_side()
                    .min_w(0.)
                    .shrink()
                    .child(title)
                    .children(gateway_chip)
                    .children(muted),
            )
            .children(status_line)
    } else {
        side_by_side()
            .child(title)
            .children(gateway_chip)
            .children(muted)
            .children(status_line)
    };
    // The open row says in full, in the same place, what the closed row says
    // in one line. The full words may wrap: they start at the top of the row
    // and grow downwards, and what stands beside them keeps to the height of
    // a closed row, so opening the row moves none of it.
    let grows_down = hidden.is_some();
    let title_and_facts = if let Some(hidden) = &hidden {
        stacked()
            .pt(S2)
            .child(title_and_facts.min_w(0.).shrink())
            .child(if opened {
                muted_words(hidden.shown(true)).wrap_anywhere()
            } else {
                secondary(hidden.shown(false))
            })
    } else {
        title_and_facts
    };
    let beside = |part: El| {
        if grows_down {
            row().h(ROW - 1.).center_y().child(part)
        } else {
            part
        }
    };
    let level = |parts: El| {
        if grows_down {
            parts.items_start()
        } else {
            parts.center_y()
        }
    };
    let disclose = level(row())
        .key(disclosure_key)
        .role("button")
        .label(spoken.clone())
        .expanded(opened)
        .focusable(false)
        .focus_selected(picked)
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S8)
        .child(beside(
            icon(
                if opened {
                    &CHEVRON_DOWN
                } else {
                    &CHEVRON_RIGHT
                },
                DISCLOSURE_SIZE,
                p.ink_3,
            )
            .a11y_hidden(),
        ))
        .child(beside(row_tile(s, connector, mark)))
        .child(title_and_facts.min_w(0.).shrink())
        .on_press({
            let at = at.clone();
            move |s: &mut App, tx: &mut rune::Tx| {
                actions::disclose(s, pane, &at, &key, tx);
                crate::ui::focus(tx, pane_key(pane));
            }
        });
    let rest = if opened || vault.unrecognised() {
        Vec::new()
    } else {
        uses::buttons(connector, at.section, false, name)
    };
    let controls = row().min_w(0.).gap(S6).center_y().justify_end().children(
        rest.into_iter()
            .map(|button| detail::row_button(s, pane, at, button, false)),
    );
    // A name whose computers saved different values says how many, with
    // the button that opens the choice, before the row's other words.
    let versions = conflict.map(|conflict| {
        let key = versions_key(pane, at);
        let id = connector.id.clone();
        super::versions::row_controls(
            s,
            conflict.candidates.len(),
            &called(s, connector, at),
            key.clone(),
            move |s: &mut App, tx: &mut rune::Tx| {
                let id = id.clone();
                super::versions::open(s, super::versions::Book::Keys, key.clone(), tx, move |s| {
                    s.panes.sign_ins.vault.open_versions(&id)
                });
            },
        )
    });
    let usage = |words: &str, kind: &str| {
        // Leave room for the row's disclosure arrow and sign-in name.
        beside(
            secondary(words)
                .max_w(if narrow { 104. } else { 216. })
                .key(format!("{}-{kind}", row_key(pane, at))),
        )
        .min_w(0.)
        .shrink()
    };
    let head = if narrow && !opened && status.line.is_some() && versions.is_none() {
        col().gap(S4).child(disclose).child(controls)
    } else {
        // Choose version replaces the other actions. Don't reserve a gap
        // for an empty group of buttons beside the usage count.
        let actions = versions.is_none().then(|| beside(controls));
        level(row())
            .gap(if versions.is_some() { S6 } else { S10 })
            .child(disclose)
            .children(versions.map(beside))
            .children(summary_plan.map(|plan| usage(plan, "plan-summary")))
            .children(searches.as_deref().map(|words| usage(words, "searches")))
            .children(actions)
    };
    col()
        .role("listitem")
        .label(spoken)
        .min_w(0.)
        .w_full()
        .corners([
            if first { 10. } else { 0. },
            if first { 10. } else { 0. },
            if last { 10. } else { 0. },
            if last { 10. } else { 0. },
        ])
        .fill(if picked && crate::panes::shows_ring(s, pane) {
            p.sheet_2
        } else {
            p.sheet
        })
        .children((!first).then(|| el().h(1.).w_full().fill(p.rule).a11y_hidden()))
        .child(
            head.min_h(ROW - 1.)
                .px(S12)
                .py(if narrow { S6 } else { 0. }),
        )
        .children(
            (opened && grows_down)
                .then(|| super::other_computers::under_words(s, pane, at, connector, narrow)),
        )
        .children(
            provider
                .and_then(|id| vault.catalog_failure(id))
                .map(|message| note(s, message).px(S12)),
        )
        .children(
            removing
                .map_or_else(
                    || vault.row_notice(id),
                    |remove| remove.previous_note.as_deref(),
                )
                .map(str::to_owned)
                .or_else(|| {
                    // An open copy says it under its buttons.
                    connector.home_computer.as_ref().filter(|_| !opened)?;
                    vault.home_notice(id, true, home_name(s, connector).as_deref())
                })
                .map(|message| {
                    note(s, &message)
                        .px(S12)
                        .pb(S6)
                        .opacity(if removing.is_some() { 0.55 } else { 1. })
                }),
        )
        .children(
            super::moving::notice(s, connector)
                .map(|message| note(s, &message).px(S12).pb(S6).role("status")),
        )
        .children(super::needs_program::under_row(s, pane, connector, at))
        // Under the one listing that shows how the key is paid.
        .children(
            uses::shows_plan(connector, at.section)
                .then(|| super::after_save::undecided(s, pane, at, connector))
                .flatten(),
        )
        .children(details.map(|(drawn, _)| drawn))
}

/// The list of rows in pane `pane`, whose width a row with several values
/// is laid out for.
fn inventory_key(pane: u64) -> String {
    format!("sign-ins-{pane}-inventory")
}

/// The button that opens the choice of a row's values, on the listing `at`.
pub(super) fn versions_key(pane: u64, at: &Listing) -> String {
    format!("{}-versions", row_key(pane, at))
}

/// A labelled command, drawn as the Ask dialog draws its commands. A pointer
/// press also gives it the keyboard, so Space, Return and Tab go on from the
/// command just pressed, as they do from the page's other buttons. A disabled
/// command takes no press.
pub(super) fn command<M>(
    s: &App,
    words: &str,
    weight: Weight,
    size: Size,
    enabled: bool,
    press: impl IntoPressHandler<M>,
) -> El {
    let command = action::button(&s.palette, words, weight, size, enabled)
        .focus_on_press()
        .press_on_return();
    if enabled {
        command.on_press(press)
    } else {
        command
    }
}

pub(super) fn waiting_command<M>(
    s: &App,
    words: (&str, &str),
    style: (Weight, Size),
    enabled: bool,
    wait: action::Waiting,
    press: impl IntoPressHandler<M>,
) -> El {
    let (rest, pending) = words;
    let (weight, size) = style;
    let reserve = action::longer_label(rest, pending, weight, size);
    let words = wait.words(rest, pending);
    let control = if wait.busy() {
        action::waiting_face(&s.palette, reserve, words, weight, size, 480.).0
    } else {
        action::reserved_face(&s.palette, words, reserve, weight, size, 480., enabled)
            .0
            .focusable(enabled)
            .disabled(!enabled)
            .keyboard_focus_only()
    };
    let control = control.focus_on_press().press_on_return();
    if enabled && !wait.busy() {
        control.on_press(press)
    } else {
        control
    }
}

/// The kit's small button, kept for the choices of a picker, which are not
/// commands.
pub(super) fn button(words: impl Into<String>, primary: bool) -> Button {
    Button::new(words)
        .variant(if primary {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Neutral
        })
        .control_size(ControlSize::Small)
}

fn mark(connector: &Connector, has_status: bool, p: &crate::palette::Palette) -> Color {
    if rows::shown_condition(connector).is_some() {
        return p.warn;
    }
    match connector.status.state {
        Status::Ok if has_status => p.warn,
        Status::Ok => p.ok,
        Status::NeedsSignIn => p.warn,
        Status::KeyRefused | Status::Damaged => p.danger,
        Status::SignedOut | Status::Unknown => p.ink_4,
    }
}

/// The picture of the service behind a vault row in a box of `side`, once it
/// is here.
pub(super) fn picture(s: &InWindow, connector: &Connector, side: f32) -> Option<El> {
    let corner = TILE_CORNER * side / TILE;
    match s.panes.sign_ins.vault.names().picture(connector)? {
        Picture::Catalog(digest) => super::super::catalog::mark::picture(s, digest)
            .map(|image| super::super::catalog::mark::logo(&s.palette, image, side, corner)),
        Picture::Website(site) => crate::source::site_icons::picture(s, site)
            .map(|image| el().size(side, side).radius(corner).pixels(image.pixels())),
    }
}

/// The tile of a vault row in sight: the picture of the service behind it,
/// once it is here, in the place of its mark or letter.
fn row_tile(s: &InWindow, connector: &Connector, mark: Color) -> El {
    let names = s.panes.sign_ins.vault.names();
    match picture(s, connector, TILE) {
        Some(picture) => {
            let key = format!("sign-ins-picture-{}", connector.id);
            tile_of(s, Some(picture.key(key)), Some(mark))
        }
        None => tile(
            s,
            sign_ins::row_tile(connector, names.name(connector)),
            Some(mark),
        ),
    }
}

/// The picture and the name of the vault row `id`, for another page that
/// names it. A row the vault doesn't list has the logo of the model provider
/// `provider`, or else the first letter of `name`.
pub(crate) fn key_face(s: &InWindow, id: &str, provider: Option<&str>, name: &str) -> (El, String) {
    let vault = &s.panes.sign_ins.vault;
    let row = vault
        .rows()
        .and_then(|rows| rows.iter().find(|r| r.id == id));
    match row {
        Some(row) => (
            row_tile(s, row, mark(row, false, &s.palette)),
            vault.names().name(row).to_owned(),
        ),
        None => (
            tile(s, sign_ins::provider_tile(provider, name), None),
            name.to_owned(),
        ),
    }
}

pub(super) fn tile(s: &App, tile: Tile, mark: Option<Color>) -> El {
    let p = &s.palette;
    let face = match tile {
        // The logos are drawn in the one ink of the page, as in a chat.
        Tile::Logo(id) => crate::service_marks::mark(id)
            .map(|glyph| icon(glyph, 18., p.ink).key(format!("sign-ins-logo-{id}"))),
        Tile::Initial(initial) => initial.map(|letter| {
            line(
                letter.to_uppercase().collect::<String>(),
                12.,
                SEMIBOLD,
                p.ink_2,
            )
        }),
        Tile::Gateway => Some(icon(super::create::gateway_icon(), 15., p.ink_2)),
    };
    tile_of(s, face, mark)
}

/// A row's tile around `face`, with the dot of its state at its corner.
pub(super) fn tile_of(s: &App, face: Option<El>, mark: Option<Color>) -> El {
    let p = &s.palette;
    el().size(TILE, TILE)
        .radius(TILE_CORNER)
        .fill(p.sheet_3)
        .center()
        .a11y_hidden()
        .children(face)
        .children(mark.map(|mark| {
            el().absolute(19., 19.)
                .size(10., 10.)
                .radius(5.)
                .fill(mark)
                .border(1., p.sheet)
                .border_layout()
        }))
}

/// A short word naming what kind of row this is, such as Gateway, in a
/// quiet pill beside the row's name. The row's spoken label already says it.
fn chip(s: &App, words: &str) -> El {
    let p = &s.palette;
    row()
        .h(CONTROL_CHIP)
        .px(S8)
        .radius(6.)
        .center_y()
        .fill(p.sheet_3)
        .a11y_hidden()
        .child(line(words, 12., REGULAR, p.ink_2).nowrap())
}

/// The name of the computer that keeps `connector`, for a copy kept on
/// another computer; none while no name is known.
pub(crate) fn home_name(s: &App, connector: &Connector) -> Option<String> {
    let home = connector.home_computer.as_deref()?;
    ComputerNames(s)
        .computer(home)
        .filter(|name| !name.trim().is_empty())
}

struct ComputerNames<'a>(&'a App);

impl Names for ComputerNames<'_> {
    fn agent(&self, _: &str) -> Option<String> {
        None
    }

    fn computer(&self, member_id: &str) -> Option<String> {
        super::secrets::fleet::computer_name(self.0, member_id).map(str::to_owned)
    }

    fn this_computer(&self) -> Option<String> {
        None
    }
}
