//! The computers a Projects page names beside its folders and heads: which
//! paired computers the pages in sight need read, the one label each
//! computer goes by, the folder rows each computer gets on a project's and
//! a workspace's page, and how many computers hold a project's folders.
//!
//! The records stay this computer's: a paired computer's listing only adds
//! its folders to a project or workspace this computer lists, matched by
//! id. Nothing here starts a read from a draw; the poll works out what the
//! pages in sight need and leaves the reads to the source.

use alfonso_core::computer_labels::Called;
use std::collections::{BTreeMap, BTreeSet};

use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::panes::projects::cards as card_rules;
use alfonso_core::panes::projects::placement::{Candidate, Computers, Labels};
use alfonso_core::wire::bindings::LinkAnswer;
use alfonso_core::wire::projects::{ApprovalState, Listing};
use rune::{El, col, row, text};

use super::{Pick, Selection, found, rules, selection, visible};
use crate::icons;
use crate::shown::Shown;
use crate::source::catalog_reads::reviews;
use crate::source::project_computers::{self as source, Folders, Held};
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;
use crate::ui::scale::{FOLDER_COMPUTER, LABEL, META, S4, S6, S12, TEXT};

/// The side of a folder row's mark.
const MARK: f32 = 16.;
/// The side of the tick beside an approved folder.
const TICK: f32 = 14.;
/// The width of the labels down the left of a page's facts.
const LABEL_COLUMN: f32 = 96.;
/// What a paired computer's row on a workspace's page says when that
/// computer's own current listing gives the workspace no folder.
const NO_WORKSPACE_FOLDER: &str = "No workspace folder on this computer";

/// What a paired computer's row on a workspace's page says of it in the
/// column of labels: the app's words, as tall as this computer's own row
/// above sets them, so each computer's row stands as tall as this one's.
const ROW_WORDS: rune::TextStyle = TEXT.lh(LABEL.line_height);

/// Follows the directory for pages and local approval, applies what the
/// reads brought, and keeps the listings and offers the Projects pages need.
/// True when what a page draws changed.
pub(super) fn poll(s: &mut App) -> bool {
    // An open form follows the directory too, shown or covered, even by its
    // own folder browser: its Computer choice names computers from it.
    let sight = s
        .windows
        .ids()
        .into_iter()
        .any(|window| visible(s, window).is_some())
        || s.panes.projects.form.is_some()
        || crate::panes::commands::new_alfonso::wants_project_computers(s)
        || crate::panes::sign_ins::allowance_needs_names(s)
        || crate::panes::catalog::approval_selection_visible(s)
        || reviews::approval_directory_wanted(s)
        // The Sessions list and persona choices name this computer by the
        // id the directory gives it.
        || crate::source::quick_sessions::wants_directory(s)
        || crate::dialog::call::wants_file_computer(s)
        || s.data.mail.wants_directory()
        // A mail permission names its sending computer by machine id.
        || crate::source::permission_reads::wants_computer_names(s);
    let before = Shown::version(&s.data.project_computers);
    source::sync(s, sight);
    let mut changed = source::arrivals(s);
    if let Some(origin) = source::approval_origin(&s.data)
        && origin.computer.is_some()
    {
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            let learned = held.reviews.attempts.observe_origin(&origin);
            changed |= learned;
            learned
        });
    }
    let (listings, offers) = wanted(s);
    if source::want(s, listings, offers) {
        changed |= crate::dialog::details::remote::observe_offers(s);
    }
    // When a paired computer stops sharing folders, the old listing can
    // expire before its next catalog arrives. Removing paths needs a draw.
    changed || Shown::version(&s.data.project_computers) != before
}

/// The paired computers the pages in sight need, by machine id with the
/// fingerprint of their pairing, and the fingerprints whose offers they
/// need. A page needs each computer the directory says holds a record it
/// shows (on its cards and in its open detail, wherever it is scrolled to),
/// and a workspace's page every paired computer, for its folders.
fn wanted(s: &App) -> (BTreeMap<String, String>, BTreeSet<String>) {
    let held = Shown::peek(&s.data.project_computers);
    let computers = Computers::new(held.this_computer(), s.data.links.paired_entries());
    // Only a paired computer with a link can be read or have its offers
    // observed. With none, the pages' records aren't worked out at all:
    // that walks every project, on every frame.
    let links = Shown::peek(&s.data.computer_bindings);
    if !computers
        .candidates()
        .iter()
        .any(|candidate| links.get(candidate.fingerprint).is_some())
    {
        return Default::default();
    }
    let mut machines: BTreeSet<&str> = BTreeSet::new();
    let mut every = false;
    for window in s.windows.ids() {
        let Some(pane) = visible(s, window) else {
            continue;
        };
        let (picks, all) = shown(s, window, pane);
        every |= all;
        let Some(directory) = held.directory() else {
            continue;
        };
        for pick in picks {
            match pick {
                Pick::Project(id) => machines.extend(
                    directory
                        .projects
                        .get(&id)
                        .into_iter()
                        .flatten()
                        .map(|row| row.computer.machine.as_str()),
                ),
                Pick::Workspace(id) => machines.extend(
                    directory
                        .workspaces
                        .get(&id)
                        .into_iter()
                        .flatten()
                        .map(|row| row.machine.as_str()),
                ),
                Pick::WorkspaceWithoutId(_) | Pick::ProjectWithoutId(_) | Pick::Unplaced => {}
            }
        }
    }
    let wanted: Vec<Candidate<'_>> = computers
        .candidates()
        .iter()
        .filter(|candidate| {
            every || machines.contains(candidate.machine) || picked(s, candidate.machine)
        })
        .copied()
        .collect();
    // Offers are observed for every computer the open form's Computer
    // choice lists, and wherever a paired change or folder browser is
    // under way; observing reads no list.
    let mut offers: BTreeSet<String> = wanted
        .iter()
        .map(|candidate| candidate.fingerprint.to_owned())
        .collect();
    if s.panes.projects.form.is_some()
        || crate::panes::commands::new_alfonso::wants_project_computers(s)
    {
        offers.extend(
            computers
                .candidates()
                .iter()
                .map(|candidate| candidate.fingerprint.to_owned()),
        );
    }
    if let Some(out) = s.panes.projects.paired_out.as_ref() {
        offers.insert(out.fingerprint.clone());
    }
    offers.extend(super::browse::fingerprints(s));
    (
        wanted
            .iter()
            .map(|candidate| {
                (
                    candidate.machine.to_owned(),
                    candidate.fingerprint.to_owned(),
                )
            })
            .collect(),
        offers,
    )
}

/// Whether the open form, shown or covered, has the paired computer
/// `machine` picked: its list of projects is read for the form.
fn picked(s: &App, machine: &str) -> bool {
    s.panes
        .projects
        .form
        .as_ref()
        .and_then(|form| form.picked())
        .is_some_and(|picked| picked.machine == machine)
}

/// The records pane `pane` of window `window` shows: the cards it lists,
/// left out of a folded workspace, and its open detail; and whether that
/// detail is a workspace's page, which names every paired computer.
fn shown(s: &App, window: WindowId, pane: u64) -> (Vec<Pick>, bool) {
    let mut picks = Vec::new();
    let Some(list) = s.data.projects.registry.as_ref() else {
        return (picks, false);
    };
    let form = s.panes.projects.form_in(window, pane).is_some();
    let range = selection(s, window);
    let own = &s.windows.get(window).panes.projects;
    // Use this window's layout, not the one running the poll. Until the
    // first measurement, don't assume other cards fit beside a detail.
    let narrow = own.narrow_drawn.get().unwrap_or(true);
    let open = form || (own.opened && range.is_some());
    if !narrow || !open {
        let query = &s.panes.projects.query.text;
        let groups = found(s, list, query);
        let columns = own.columns_drawn.get().max(1);
        for line in card_rules::lines(&groups, &own.closed, !query.is_empty(), columns) {
            picks.extend(card_rules::picks(&groups, line));
        }
    }
    let mut every = false;
    if (!narrow || open) && !form {
        match range {
            Some(Selection::Workspace(group)) => {
                every = true;
                picks.push(group.group.key());
                picks.extend(group.projects.iter().map(|row| row.key()));
            }
            Some(Selection::Unplaced(group)) => {
                picks.extend(group.projects.iter().map(|row| row.key()));
            }
            Some(Selection::Project { row, .. }) => picks.push(row.key()),
            None => {}
        }
    }
    (picks, every)
}

/// The computers the place can name now, with the label each goes by, as
/// every window and every part of a page uses them.
pub(super) struct Known<'a> {
    held: &'a Held,
    computers: Computers<'a>,
    labels: Labels,
    /// This computer's label where a narrow column has room for little.
    here_short: String,
}

/// What a paired computer's row says of it.
pub(super) enum Row<'a> {
    /// Its link isn't ready yet.
    Away,
    /// It doesn't share its list of projects.
    NotShared,
    /// Not read yet, being read, or not read since a read failed: nothing
    /// is said of its folders.
    Unknown,
    /// A project's folders there, as its listing gives them: out of date
    /// when `stale`, from before a read that failed.
    Folders {
        folders: Vec<rules::Folder<'a>>,
        stale: bool,
    },
    /// A workspace's folder there: `Some(None)` where its current listing
    /// says it has none, `None` where the listing doesn't say.
    Workspace {
        root: Option<Option<&'a str>>,
        approval: Option<ApprovalState>,
        stale: bool,
    },
}

/// One paired computer's row on a page.
pub(super) struct Peer<'a> {
    pub(super) machine: &'a str,
    pub(super) label: String,
    pub(super) row: Row<'a>,
}

/// The page's labels, for a mail permission that names a computer by the
/// same machine id.
pub(crate) fn computer_labels(s: &App) -> Labels {
    Known::new(s).labels
}

impl<'a> Known<'a> {
    pub(super) fn new(s: &'a App) -> Self {
        let held: &'a Held = &s.data.project_computers;
        let computers = Computers::new(held.this_computer(), s.data.links.paired_entries());
        let name = s.data.computer_names().here().map(Called::label);
        let labels = Labels::new(&computers, s.data.computer_names(), held.directory());
        let here_short = match name {
            Some(name) => format!("{name} · Here"),
            None => "Here".into(),
        };
        Self {
            held,
            computers,
            labels,
            here_short,
        }
    }

    /// This computer's label.
    pub(super) fn here(&self) -> &str {
        self.labels.here()
    }

    /// The paired computer the place can tell apart by machine id `machine`.
    pub(super) fn candidate(&self, machine: &str) -> Option<Candidate<'a>> {
        self.computers.candidate(machine)
    }

    /// Every paired computer the place can tell apart, in the inventory's
    /// order.
    pub(super) fn candidates(&self) -> &[Candidate<'a>] {
        self.computers.candidates()
    }

    /// The label of the paired computer with machine id `machine`.
    pub(super) fn peer(&self, machine: &str) -> Option<&str> {
        self.labels.peer(machine)
    }

    /// Whether a directory read on this connection named this computer:
    /// without that no paired computer can be named or added to.
    pub(super) fn identified(&self) -> bool {
        self.computers.this_computer().is_some()
    }

    /// This computer's label in a narrow column.
    pub(super) fn here_short(&self) -> &str {
        &self.here_short
    }

    /// The label of the computer that holds Alfonso `agent`, by its place
    /// alone; none where the place names no computer the place can name.
    pub(super) fn head(&self, s: &App, agent: &str) -> Option<&str> {
        self.labels.head(s.data.places.by_agent.get(agent))
    }

    /// How many computers hold a folder of `project`, when every source
    /// says; none otherwise. Nothing is read for it.
    pub(super) fn count(&self, s: &App, project: &str) -> Option<usize> {
        let here = self.computers.this_computer()?;
        let local = s.data.projects.registry.as_ref();
        self.computers
            .folder_count(project, self.held.current_directory(), |machine| {
                if machine == here {
                    local
                } else {
                    self.held.current(machine)
                }
            })
    }

    /// What the paired computer `candidate` says now, as its row shows
    /// it; none for one with no link, which gets no row.
    fn reach(&self, s: &App, candidate: Candidate<'_>) -> Option<Reached<'a>> {
        Some(match s.data.links.link_for(candidate.fingerprint) {
            LinkAnswer::NoLink => return None,
            LinkAnswer::NotYet => Reached::Away,
            LinkAnswer::Ready(_) => match source::listing_offer(&s.data, candidate.fingerprint) {
                Offer::Absent => Reached::NotShared,
                // Not said yet, or reconnecting: what it last listed, if
                // anything, shows only as out of date.
                Offer::Unknown => Reached::Listed(match self.held.folders(candidate.machine) {
                    Folders::Current(listing) | Folders::Stale(listing) => Folders::Stale(listing),
                    Folders::Unknown => Folders::Unknown,
                }),
                Offer::Shared => Reached::Listed(self.held.folders(candidate.machine)),
            },
        })
    }

    fn label(&self, candidate: Candidate<'_>) -> String {
        self.labels
            .peer(candidate.machine)
            .unwrap_or_default()
            .to_owned()
    }

    /// The paired computers with a row on project `project`'s page, in the
    /// inventory's order: each the directory lists for it, and each whose
    /// listing holds it with a folder. A computer whose current listing
    /// shows no folder of it gets none: its own listing wins.
    pub(super) fn project_rows(&self, s: &App, project: &str) -> Vec<Peer<'a>> {
        let listed = |machine: &str| {
            self.held
                .directory()
                .and_then(|directory| directory.projects.get(project))
                .is_some_and(|rows| rows.iter().any(|row| row.computer.machine == machine))
        };
        let mut peers = Vec::new();
        for &candidate in self.computers.candidates() {
            let Some(reached) = self.reach(s, candidate) else {
                continue;
            };
            let row = match reached {
                Reached::Away => listed(candidate.machine).then_some(Row::Away),
                Reached::NotShared => listed(candidate.machine).then_some(Row::NotShared),
                Reached::Listed(Folders::Unknown) => {
                    listed(candidate.machine).then_some(Row::Unknown)
                }
                Reached::Listed(Folders::Current(listing)) => listing
                    .project(project)
                    .map(rules::folders)
                    .filter(|folders| !folders.is_empty())
                    .map(|folders| Row::Folders {
                        folders,
                        stale: false,
                    }),
                Reached::Listed(Folders::Stale(listing)) => {
                    let held = listing.project(project);
                    (held.is_some() || listed(candidate.machine)).then(|| Row::Folders {
                        folders: held.map(rules::folders).unwrap_or_default(),
                        stale: true,
                    })
                }
            };
            if let Some(row) = row {
                peers.push(Peer {
                    machine: candidate.machine,
                    label: self.label(candidate),
                    row,
                });
            }
        }
        peers
    }

    /// The paired computers with a row on workspace `workspace`'s page:
    /// each the directory lists for it, and each whose listing holds it. A
    /// computer whose current listing doesn't hold it gets none.
    pub(super) fn workspace_rows(&self, s: &App, workspace: &str) -> Vec<Peer<'a>> {
        let listed = |machine: &str| {
            self.held
                .directory()
                .and_then(|directory| directory.workspaces.get(workspace))
                .is_some_and(|rows| rows.iter().any(|row| row.machine == machine))
        };
        let held_in = |listing: &'a Listing| {
            listing
                .workspaces
                .iter()
                .flatten()
                .find(|row| row.workspace_id.as_deref() == Some(workspace))
        };
        let mut peers = Vec::new();
        for &candidate in self.computers.candidates() {
            let Some(reached) = self.reach(s, candidate) else {
                continue;
            };
            let row = match reached {
                Reached::Away => listed(candidate.machine).then_some(Row::Away),
                Reached::NotShared => listed(candidate.machine).then_some(Row::NotShared),
                Reached::Listed(Folders::Unknown) => {
                    listed(candidate.machine).then_some(Row::Unknown)
                }
                Reached::Listed(Folders::Current(listing)) => {
                    held_in(listing).map(|there| Row::Workspace {
                        root: there.root.as_ref().map(Option::as_deref),
                        approval: there.approval.as_ref().map(|approval| approval.state),
                        stale: false,
                    })
                }
                Reached::Listed(Folders::Stale(listing)) => {
                    let there = held_in(listing);
                    (there.is_some() || listed(candidate.machine)).then(|| Row::Workspace {
                        // An out-of-date listing never says there is no folder.
                        root: there
                            .and_then(|there| there.root.as_ref()?.as_deref())
                            .map(Some),
                        approval: there.and_then(|there| Some(there.approval.as_ref()?.state)),
                        stale: true,
                    })
                }
            };
            if let Some(row) = row {
                peers.push(Peer {
                    machine: candidate.machine,
                    label: self.label(candidate),
                    row,
                });
            }
        }
        peers
    }
}

enum Reached<'a> {
    Away,
    NotShared,
    Listed(Folders<'a>),
}

/// The line that names a paired computer above what its row shows: its
/// label, and why nothing more is shown when that is known.
pub(super) fn peer_words(peer: &Peer<'_>) -> String {
    let label = &peer.label;
    match &peer.row {
        Row::Away => format!("{label} (away)"),
        Row::NotShared => format!("{label} · Folders not shared"),
        Row::Folders { stale: true, .. } | Row::Workspace { stale: true, .. } => {
            format!("{label} · Out of date")
        }
        Row::Unknown | Row::Folders { .. } | Row::Workspace { .. } => label.clone(),
    }
}

/// The words for a folder's approval, as this computer's own folders say it.
fn approval_words(state: Option<ApprovalState>) -> Option<&'static str> {
    match state? {
        ApprovalState::Approved => Some("Approved"),
        ApprovalState::Unapproved => Some("Not approved"),
        ApprovalState::Unknown => None,
    }
}

pub(super) fn words(said: impl Into<String>, style: rune::TextStyle, ink: rune::Color) -> El {
    text(said.into()).font(style).color(ink)
}

/// The line naming the computer a folder is on, above its path.
pub(super) fn computer_line(s: &App, label: &str) -> El {
    crate::ui::computer_name(s, label, |part| {
        words(part, FOLDER_COMPUTER, s.palette.ink_2)
    })
}

/// The computer an Alfonso's row names at its end: it gives way before the
/// Alfonso's name does.
pub(super) fn badge(s: &App, label: &str) -> El {
    let p = &s.palette;
    row()
        .min_w(0.)
        .shrink()
        .gap(S4)
        .center_y()
        .child(icon(&icons::MONITOR, TICK, p.ink_3).a11y_hidden())
        .child(crate::ui::computer_name(s, label, |part| {
            words(part, META, p.ink_3)
        }))
}

/// A paired computer's rows on a project's page: its name, then each of
/// its folders with the approval state that computer reported.
pub(super) fn project_peer(s: &InWindow, pane: u64, project: Option<&str>, peer: &Peer<'_>) -> El {
    let p = &s.palette;
    let mark = |ink| icon(&icons::FOLDER, MARK, ink).a11y_hidden();
    let folders = match &peer.row {
        Row::Folders { folders, .. } => folders.as_slice(),
        _ => &[],
    };
    let named = matches!(peer.row, Row::Folders { .. });
    if folders.is_empty() {
        return row()
            .key(format!("projects-folders-on:{}", peer.machine))
            .w_full()
            .min_w(0.)
            .gap(S12)
            .py(S6)
            .center_y()
            .child(mark(p.ink_4))
            .child(
                // Set as the computer's line above a folder is, so the row
                // stands as tall as a row with folders.
                words(peer_words(peer), LABEL, if named { p.ink } else { p.ink_3 })
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            );
    }
    col()
        .key(format!("projects-folders-on:{}", peer.machine))
        .w_full()
        .min_w(0.)
        .children(folders.iter().enumerate().map(|(index, folder)| {
            if folder.missing()
                && let Some(id) = project
                && let Some(entry) = super::locate::entry(s, id, folder.path, Some(peer.machine))
            {
                return super::draw::location::missing(s, pane, entry, &peer_words(peer));
            }
            let remote = folder
                .record
                .and_then(|record| record.remotes.as_ref())
                .and_then(|remotes| remotes.iter().find_map(|remote| remote.url()));
            let identity_notice = folder.identity_notice();
            let approval = approval_words(folder.state())
                .filter(|_| identity_notice.is_none())
                .map(|said| {
                    if folder.can_approve()
                        && let Some(id) = project
                        && let Some(action) =
                            super::paired_approval::draw_project(s, peer.machine, id, folder.path)
                    {
                        return super::paired_approval::button(s, pane, action);
                    }
                    let approved = folder.state() == Some(ApprovalState::Approved);
                    row()
                        .gap(S4)
                        .center_y()
                        .children(approved.then(|| icon(&icons::CHECK, TICK, p.ok).a11y_hidden()))
                        .child(words(said, TEXT, p.ink_3))
                });
            let missing = folder.missing();
            row()
                .key(format!("projects-folder-on:{}:{index}", peer.machine))
                .w_full()
                .min_w(0.)
                .gap(S12)
                .py(S6)
                .center_y()
                .child(if missing {
                    icon(&icons::CIRCLE_ALERT, 16., p.page_warning).a11y_hidden()
                } else {
                    mark(p.ink_3)
                })
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .child(computer_line(s, &peer_words(peer)))
                        // The same line as this computer's own folders.
                        .child(super::draw::path_line(s, folder.path))
                        .children(remote.map(|remote| {
                            words(remote, META, p.ink_3).min_w(0.).shrink().truncate()
                        }))
                        .children(
                            identity_notice.map(|notice| {
                                words(notice, META, p.ink_3).min_w(0.).wrap_anywhere()
                            }),
                        )
                        .children(missing.then(|| {
                            let said = folder
                                .record
                                .and_then(|record| record.reason())
                                .unwrap_or(super::rules::FOLDER_MISSING);
                            words(said, META, p.page_warning).min_w(0.).wrap_anywhere()
                        })),
                )
                .children(approval.filter(|_| !missing))
        }))
}

/// What a paired computer's row on a workspace's page says of the
/// workspace's folder there, beside the computer's name.
fn workspace_peer_value(s: &InWindow, peer: &Peer<'_>) -> Option<El> {
    let p = &s.palette;
    let Row::Workspace { root, approval, .. } = &peer.row else {
        return None;
    };
    let path = match root {
        // The same line as this computer's own workspace folder.
        Some(Some(path)) => super::draw::path_line(s, path),
        Some(None) => words(NO_WORKSPACE_FOLDER, TEXT, p.ink_3)
            .min_w(0.)
            .wrap_anywhere(),
        None => return None,
    };
    Some(
        col().min_w(0.).child(path).children(
            approval_words(*approval)
                .filter(|_| matches!(root, Some(Some(_))))
                .map(|said| words(said, META, p.ink_3)),
        ),
    )
}

/// A paired computer's row in a workspace's folders: its name in the
/// column of labels with the folder there beside it, or, when its name says
/// more than the column holds room for, the whole line above the folder;
/// and at its end `action`, the row's Change… where it has one.
pub(super) fn workspace_peer(s: &InWindow, peer: &Peer<'_>, action: Option<El>) -> El {
    let p = &s.palette;
    let key = format!("projects-fact:folder-on:{}", peer.machine);
    let said = peer_words(peer);
    let value = workspace_peer_value(s, peer);
    let plain = said == peer.label;
    match value {
        Some(value) if plain => row()
            .key(key)
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S12)
            .py(S6)
            .child(
                row()
                    .w(LABEL_COLUMN)
                    .min_w(LABEL_COLUMN)
                    .child(crate::ui::computer_name(s, &said, |part| {
                        words(part, ROW_WORDS, p.ink_3)
                    }))
                    .help(crate::ui::computer_spoken(s, &said)),
            )
            .child(col().grow(1.).min_w(0.).shrink().child(value))
            .children(action),
        value => {
            let name = crate::ui::computer_name(s, &said, |part| words(part, ROW_WORDS, p.ink_3));
            let head = match action {
                Some(action) => row()
                    .w_full()
                    .min_w(0.)
                    .center_y()
                    .gap(S12)
                    .child(name.grow(1.))
                    .child(action),
                None => name,
            };
            col()
                .key(key)
                .w_full()
                .min_w(0.)
                .py(S6)
                .child(head)
                .children(value.map(|value| {
                    row()
                        .w_full()
                        .min_w(0.)
                        .pl(LABEL_COLUMN + S12)
                        .child(col().grow(1.).min_w(0.).shrink().child(value))
                }))
        }
    }
}
