//! The tools a picked plugin's or added server's server lists, on the
//! Catalog's side under its Connection section, or under the sandbox of a
//! program this computer runs: a search over their titles
//! and names, filters by state and by label, and a compact row for each
//! tool shown, with the server's own title drawn as written and this app's
//! words for its label beside a switch, Review… or its state
//! (`alfonso_core::panes::connections::tools`). A row opens to show the
//! server's name, tags and whole description and who gave the label
//! (`rows`); the controls each row offers, the inline review and the label
//! editor are `actions`, and the search, filter menu and empty state are
//! `search`.
//!
//! When several of the tools wait for the person's approval, a line over the
//! search says how many, with Review all…, which opens the dialog that
//! approves them together (`dialog::approve_tools`). Under the heading a quiet
//! line says when the server itself last changed its list, and by how much.
//!
//! Which target each window's side shows the tools of is decided at the
//! poll, never while drawing, and only for the plain view of a package: the
//! update and the removal hide the area. The lists themselves are shared by
//! every window (`source::connection_tools`); the search, filters, open
//! rows and the review or label editor open are this window's own. Before
//! the first list answers the area draws nothing, unless that read failed.
//!
//! Each row's keys name its tool, never its place in the list, so a
//! pointer held on a control while the search, the filters or the list
//! change lets go on nothing.

use std::collections::BTreeSet;

use alfonso_core::panes::catalog::{Pick, mcp};
use alfonso_core::panes::connections::tools::approve_all::{self, TOGETHER};
use alfonso_core::panes::connections::tools::find::{self, Filters, Query};
use alfonso_core::panes::connections::tools::shared::{
    CHECKING_TOOLS as CHECKING, DraftKind, Local, Shared, TRY_AGAIN, View,
};
use alfonso_core::panes::connections::tools::target::{self, Target};
use alfonso_core::panes::connections::tools::{face, list_changed};
use alfonso_core::wire::cloud_catalog::browse::Package;
use alfonso_core::wire::connections::Health;
use alfonso_core::wire::connections::tools::{List, Listing, Tool};
use rune::{Color, El, Key, KeyEvent, TextEdit, Tx, col, row, text};

use super::manage::quiet;
use crate::icons;
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{self, HEADING, RADIUS_CARD, S4, S8, S10, S12, TEXT, TOOL_MARK};
use crate::views::Component;

mod actions;
mod rows;
mod search;

// The area's own words, beside the rows' words from core.

/// The area's heading.
const TITLE: &str = "Tools on this computer";
/// Said once over the rows: a change to a tool applies to the connection.
const EXPLANATION: &str =
    "Changes apply to every Fonso that uses this connection on this computer.";
/// An older service cannot distinguish a first check from an empty result.
const NO_TOOLS: &str = "No tools listed yet.";
const LISTED_NONE: &str = "The server lists no tools.";
/// A list that left out rows it couldn't read.
const SOME_SKIPPED: &str = "Some tools couldn\u{2019}t be shown.";
/// Closes the review or the label editor, changing nothing.
const CANCEL: &str = "Cancel";
/// Saves the label chosen in the label editor.
const SAVE: &str = "Save";
/// The label editor's question, over its choices.
const LABEL_QUESTION: &str = "How should this tool be treated?";
/// Under the label editor's choices. Read only is the label that always needs
/// a confirmation. Write can need one too, for a tool that counts as
/// destructive, from the version after Service Connections' 0.1.0 on.
const LABEL_HELP: &str = "Choose Read only if the tool cannot change data. This computer asks you to verify it\u{2019}s you for that choice.";

/// The review's question over its sentence, naming the tool by the title
/// its server gives it.
fn review_question(title: &str) -> String {
    format!("Approve this version of {title}?")
}

/// One window's tool area: the target its side shows the tools of, and what
/// this window alone keeps of them.
#[derive(Default)]
pub(crate) struct Area {
    target: Option<Target>,
    local: Local,
    /// Whose tools the search, the filters and the open rows below were
    /// set on.
    owner: Owner,
    /// What the person typed in the tool search.
    query: TextEdit,
    filters: Filters,
    /// The tools whose rows are open, by name.
    open: BTreeSet<String>,
}

/// Whose tool list a window's search, filters and open rows belong to: the
/// plugin or server picked, and the connection its tools came through.
/// Picking another, or the same plugin's tools coming through another
/// connection, starts them afresh; a list read again, or the area hidden a
/// while for the same pick, keeps them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Owner {
    pick: Option<Pick>,
    connection: Option<String>,
}

impl Area {
    /// Whether the field for a tool's label is open.
    pub(crate) fn edits_a_label(&self) -> bool {
        self.local.draft().is_some()
    }

    /// A scene has no input event. Open the draft through the same checks
    /// as a real press, without giving the scene a way to send a change.
    pub(super) fn open_for_scene(&mut self, shared: &Shared, tool: &Tool, kind: DraftKind) -> bool {
        let Some(target) = self.target.as_ref() else {
            return false;
        };
        match kind {
            DraftKind::Review => self.local.review(shared, target, tool),
            DraftKind::Label(choice) => {
                if !self.local.edit_label(shared, target, tool) {
                    return false;
                }
                if let Some(choice) = choice {
                    self.local.choose(choice);
                }
                true
            }
        }
    }

    /// A scene's search and filters, as if the person had typed and chosen
    /// them.
    pub(super) fn find_for_scene(&mut self, typed: &str, filters: Filters) {
        self.query = TextEdit::new(typed);
        self.filters = filters;
    }

    /// Opens the row of the tool named `tool` in a scene, as a press on it
    /// would.
    pub(super) fn open_row_for_scene(&mut self, tool: &str) {
        self.open.insert(tool.to_owned());
    }
}

fn area_key(pane: u64) -> String {
    format!("catalog-{pane}-tools")
}

fn try_again_key(pane: u64) -> String {
    format!("catalog-{pane}-tools-try-again")
}

/// Review all…, on the line that says several tools wait for approval.
pub(crate) fn review_all_key(pane: u64) -> String {
    format!("catalog-{pane}-tools-review-all")
}

/// The number beside the heading.
fn count_key(pane: u64) -> String {
    format!("catalog-{pane}-tools-count")
}

/// The part of a row's keys that names its tool: the tool's connection and
/// name, hashed so no server text goes in a key, with FNV-1a, a hash that
/// gives the same digits for the same name in every run. Names are unique
/// within a list except where the server repeats one; such rows offer
/// nothing (`Tool::view_only`), and each repeat after the first is told
/// apart by `copy`, how many rows of that name come before it.
pub(super) fn tool_id(target: &Target, name: &str, copy: usize) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in target.connection_id.bytes().chain([0]).chain(name.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    if copy == 0 {
        format!("{hash:016x}")
    } else {
        format!("{hash:016x}-copy-{copy}")
    }
}

/// The place the list builds the row of the tool `id` in.
fn slot_key(pane: u64, id: &str) -> String {
    format!("catalog-{pane}-tool-slot-{id}")
}

/// The row of the tool `id`, as one group for assistive technology.
fn row_key(pane: u64, id: &str) -> String {
    format!("catalog-{pane}-tool-{id}")
}

/// Only the selected server or installed plugin can request a tool list.
/// A server added by address has no published release to look up.
pub(crate) fn target(s: &App, window: WindowId) -> Option<Target> {
    let shows = s
        .shown_panes(window)
        .iter()
        .any(|(_, component)| *component == Component::Package);
    let own = Shown::peek(&s.windows.get(window).panes.catalog);
    if !shows {
        return None;
    }
    if let Some(Pick::Server(id)) = &own.pick {
        let held = Shown::peek(&s.data.connections);
        let server = alfonso_core::panes::connections::added::find(
            held.overview.as_ref()?,
            &held.targets,
            id,
        )?;
        return Some(server.target(|credential| super::connection::key_facts(s, credential)));
    }
    if let Some(Pick::LocalServer(id)) = &own.pick {
        let held = Shown::peek(&s.data.connections);
        let server = mcp::find_local(held.overview.as_ref()?, &held.targets, id)?;
        return Some(local_target(s, server));
    }
    let Some(Pick::Package(name)) = &own.pick else {
        return None;
    };
    if super::manage::open_for(s, window, name).is_some() {
        return None;
    }
    let catalog = Shown::peek(&s.data.cloud_catalog);
    // The side draws the first entry of the name.
    let mut named = catalog
        .packages
        .iter()
        .flatten()
        .filter(|package| &package.name == name);
    let package = named.next()?;
    if named.any(|other| other.version == package.version) {
        return None;
    }
    let installed = catalog.installed.as_ref()?.read()?;
    let held = Shown::peek(&s.data.connections);
    target::select(
        package,
        installed,
        held.overview.as_ref()?,
        &held.targets,
        |credential| super::connection::key_facts(s, credential),
    )
}

/// Whether the window `window` would show the tools of `target` now. The
/// poll notes what a window shows; this also counts a change no poll has
/// noted yet.
pub(crate) fn shows(s: &App, window: WindowId, target: &Target) -> bool {
    self::target(s, window).as_ref() == Some(target)
}

/// Notes that window `window`'s side shows the tools of `target` now; a
/// target other than before closes the window's draft, and another plugin
/// or server picked, or another connection for it, clears the window's
/// search, filters and open rows. True when it changed.
pub(crate) fn show(s: &mut App, window: WindowId, target: Option<Target>) -> bool {
    let own = Shown::peek(&s.windows.get(window).panes.catalog);
    let pick = own.pick.clone();
    let connection = match &target {
        Some(target) => Some(target.connection_id.clone()),
        // The area hidden for a while, as the removal hides it, belongs to
        // the same owner still.
        None if own.tools.owner.pick == pick => own.tools.owner.connection.clone(),
        None => None,
    };
    let owner = Owner { pick, connection };
    let moved = own.tools.owner != owner;
    if own.tools.target == target && !moved {
        return false;
    }
    Shown::apply(&mut s.windows.get_mut(window).panes.catalog, |own| {
        let area = &mut own.tools;
        if area.target != target {
            area.local.show(target.as_ref());
            area.target = target;
        }
        if moved {
            area.owner = owner;
            area.query = TextEdit::default();
            area.filters = Filters::default();
            area.open.clear();
        }
        true
    });
    true
}

/// Closes, in every window, the review or label editor that no longer
/// stands: its tool changed, its list or the overview failed, or a change
/// to its tool went out. True when one closed.
pub(crate) fn keep(s: &mut App) -> bool {
    let mut closed = false;
    for window in s.windows.ids() {
        let shared = &Shown::peek(&s.data.connection_tools).shared;
        let catalog = &mut s.windows.get_mut(window).panes.catalog;
        if Shown::peek(catalog).tools.local.draft().is_none() {
            continue;
        }
        Shown::apply(catalog, |own| {
            let gone = own.tools.local.keep(shared);
            closed |= gone;
            gone
        });
    }
    closed
}

/// Escape in the Package pane `pane`: closes the review or label editor
/// open in the window, and gives the keyboard back to the control that
/// opened it. False when none is open.
pub(super) fn escape(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    actions::close(s, pane, tx)
}

/// Whether `ev` belongs to what holds the keyboard inside the tool area of
/// pane `pane`, not to the side's own scrolling: an arrow inside the label
/// editor, where it moves the choice, or a key that scrolls an open row's
/// description while that box holds the keyboard.
pub(super) fn keeps_key(pane: u64, ev: &KeyEvent, tx: &Tx) -> bool {
    let arrow = matches!(ev.key, Key::Up | Key::Down | Key::Left | Key::Right);
    let scrolls = matches!(
        ev.key,
        Key::Up | Key::Down | Key::Home | Key::End | Key::PageUp | Key::PageDown
    );
    (arrow && tx.focus_within(&actions::draft_key(pane, "labels")))
        || (scrolls
            && tx.focused().is_some_and(|focused| {
                focused.starts_with(&format!("catalog-{pane}-tool-"))
                    && focused.ends_with("-description")
            }))
}

/// Tab or Shift+Tab inside the review or label editor open in pane `pane`
/// ([`draft_focused`]), which moves through its controls.
pub(super) fn tab(s: &App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    actions::tab(s, pane, ev, tx)
}

/// Whether the keyboard is inside the review or label editor the window
/// `tx` handles has open, as drawn in its Package pane.
pub(super) fn draft_focused(s: &App, tx: &Tx) -> bool {
    let window = tx.window_key();
    s.windows.has(window)
        && s.windows
            .get(window)
            .panes
            .catalog
            .tools
            .local
            .draft()
            .is_some()
        && s.shown_panes(window).iter().any(|(pane, component)| {
            *component == Component::Package && tx.focus_within(&actions::whole_key(*pane))
        })
}

/// The row and the package side refer to the same installed version.
fn selected<'a>(s: &'a InWindow, package: &Package) -> Option<&'a Target> {
    s.window()
        .panes
        .catalog
        .tools
        .target
        .as_ref()
        .filter(|target| target.package == package.name && matches!(&target.source, target::Source::Catalog(version) if version == &package.version))
}

/// A tool count comes only from the selected package's existing read.
/// Scrolling past another plugin never asks its server for a list.
pub(super) fn connected_line(s: &InWindow, package: &Package) -> String {
    let count = selected(s, package)
        .and_then(|target| s.data.connection_tools.shared.view(target))
        .and_then(|view| view.count());
    match count {
        Some(1) => "Connected · 1 tool on this computer".into(),
        Some(n) => format!("Connected · {n} tools on this computer"),
        None => "Connected".into(),
    }
}

/// The tool area of the side of pane `pane`, drawing `package`.
pub(super) fn section(s: &InWindow, pane: u64, package: &Package) -> Option<El> {
    let owner = package
        .title
        .as_deref()
        .unwrap_or_else(|| package.short_name());
    tool_section(s, pane, selected(s, package)?, owner)
}

pub(super) fn server_section(s: &InWindow, pane: u64, server: super::Server<'_>) -> Option<El> {
    let current = server.target(|credential| super::connection::key_facts(s, credential));
    section_of(s, pane, &current, server.name)
}

/// The target of a program on this computer that CortexKit installed.
pub(super) fn local_target(s: &App, server: mcp::LocalServer<'_>) -> Target {
    server.target(|credential| super::connection::key_facts(s, credential))
}

/// The tool area of such a program's side.
pub(super) fn local_section(s: &InWindow, pane: u64, server: mcp::LocalServer<'_>) -> Option<El> {
    section_of(s, pane, &local_target(s, server), server.name)
}

/// The area for `current`, once the poll noted it as what this window shows.
fn section_of(s: &InWindow, pane: u64, current: &Target, owner: &str) -> Option<El> {
    let target = s
        .window()
        .panes
        .catalog
        .tools
        .target
        .as_ref()
        .filter(|target| *target == current)?;
    tool_section(s, pane, target, owner)
}

/// Review tools…, pressed on `opener` in pane `pane`: leads to the review of
/// `target`'s tools that wait for the person's approval. Several open the
/// dialog Review all… opens; one opens its own review in its row, with the
/// search and the filters cleared so that the row shows. Where none can be
/// approved the keyboard goes to the tools. Nothing is approved on the way.
pub(super) fn review_held(
    s: &mut App,
    pane: u64,
    target: &Target,
    owner: &str,
    opener: String,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || !shows(s, window, target) {
        return;
    }
    let Some(view) = Shown::peek(&s.data.connection_tools).shared.view(target) else {
        return;
    };
    let held: Vec<Tool> = view.approvable().take(TOGETHER).cloned().collect();
    match held.as_slice() {
        [] => crate::ui::focus_when_shown(tx, search::field_key(pane)),
        [tool] => {
            Shown::apply(&mut s.windows.get_mut(window).panes.catalog, |own| {
                let cleared = !own.tools.query.text.is_empty() || own.tools.filters.on();
                if cleared {
                    own.tools.query = TextEdit::default();
                    own.tools.filters = Filters::default();
                }
                cleared
            });
            actions::open(s, pane, target, tool, DraftKind::Review, tx);
        }
        _ => crate::dialog::approve_tools::open(s, target, owner, opener, pane, tx),
    }
}

/// That the server of `target`, called `owner`, changed its list of tools, as
/// the overview says it. Tools the person allowed for good can ask again after
/// that, and a Fonso's guide can name tools that are gone.
fn changed_line(s: &InWindow, target: &Target, owner: &str) -> Option<String> {
    let overview = s.data.connections.overview.as_ref()?;
    let change = overview
        .connections
        .iter()
        .find(|row| row.connection_id == target.connection_id)?
        .tools?
        .last_change?;
    list_changed(owner, &change, s.fleet_model().now, s.zone())
}

fn needs_sign_in(s: &InWindow, target: &Target) -> bool {
    s.data
        .connections
        .overview
        .as_ref()
        .is_some_and(|overview| {
            overview.connections.iter().any(|row| {
                row.connection_id == target.connection_id && row.state == Health::AuthRequired
            })
        })
}

/// The area for `target`, whose descriptions are said to come from
/// `owner`: the plugin's title or the added server's name.
fn tool_section(s: &InWindow, pane: u64, target: &Target, owner: &str) -> Option<El> {
    let view = s.data.connection_tools.shared.view(target)?;
    let list = view.list();
    let problem = view.problem();
    // The connection row already names the reason for a failed discovery. A
    // local server may still have the tools known from before.
    let nothing = |list: &List| list.listing == Listing::Failed && list.tools.is_empty();
    if problem.is_none() && list.is_none_or(nothing) {
        return None;
    }
    // Service Connections reads the tools only after a sign-in, so until then
    // none are on their way. The connection row asks for the sign-in already.
    let unasked = |list: &List| list.listing == Listing::Pending && list.tools.is_empty();
    if problem.is_none() && list.is_some_and(unasked) && needs_sign_in(s, target) {
        return None;
    }
    let p = &s.palette;
    let area = &s.window().panes.catalog.tools;
    let tools = list.map_or(&[][..], |list| list.tools.as_slice());
    let query = Query::new(&area.query.text);
    let searching = !query.is_blank();
    let filtering = area.filters.on();
    let shown = find::find(tools, &query, area.filters);
    let count = find::count_words(shown.len(), view.count(), searching || filtering)
        .filter(|_| !tools.is_empty());
    let head = col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(
            row()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(
                    words(TITLE, HEADING, p.ink)
                        .role("heading")
                        .label(TITLE)
                        .min_w(0.)
                        .wrap(),
                )
                .children(count.map(|count| {
                    // A screen reader hears the number change as the search
                    // and filters narrow the rows.
                    words(count.clone(), TEXT, p.ink_3)
                        .key(count_key(pane))
                        .role("status")
                        .label(count)
                })),
        )
        .children(
            (!tools.is_empty())
                .then(|| words(EXPLANATION, TEXT, p.ink_2).w_full().min_w(0.).wrap()),
        )
        .children(changed_line(s, target, owner).map(|changed| {
            words(changed, TEXT, p.ink_3)
                .key(format!("{}-changed", area_key(pane)))
                .w_full()
                .min_w(0.)
                .wrap_anywhere()
        }));
    let last = list.and_then(|list| {
        if list.skipped > 0 {
            Some(SOME_SKIPPED)
        } else if !list.tools.is_empty() || problem.is_some() {
            None
        } else {
            match list.listing {
                Listing::Pending => Some(CHECKING),
                Listing::Listed => Some(LISTED_NONE),
                Listing::Unreported => Some(NO_TOOLS),
                Listing::Failed => None,
            }
        }
    });
    let body = (!tools.is_empty()).then(|| {
        if shown.is_empty() {
            search::nothing_found(s, pane, searching, filtering)
        } else {
            rows::list(s, pane, target, owner, tools, &query, shown)
                .key(format!("{}-rows", area_key(pane)))
        }
    });
    // Each part that comes and goes carries a key, so a part appearing
    // never hands another part's place to it.
    let part = |name: &str| format!("{}-{name}", area_key(pane));
    Some(
        col()
            .key(area_key(pane))
            .w_full()
            .min_w(0.)
            .child(head)
            .children(problem.map(|problem| {
                problem_line(s, pane, problem, target)
                    .key(part("problem"))
                    .pt(S10)
            }))
            .children(held_line(s, pane, &view, target, owner).map(|held| {
                // The line keeps its own fill inside the room above it.
                col()
                    .key(part("held"))
                    .w_full()
                    .min_w(0.)
                    .pt(S10)
                    .child(held)
            }))
            .children((!tools.is_empty()).then(|| {
                // A narrow side keeps the rows closer under the search.
                let below = if rows::narrow(pane) { S8 } else { S12 };
                search::bar(s, pane, area)
                    .key(part("bar"))
                    .pt(S10)
                    .pb(below)
            }))
            .children(body)
            .children(last.map(|last| quiet(last, p).key(part("last")).pt(S10))),
    )
}

/// Over the search, when several of the connection's tools wait for the
/// person's approval: how many, and Review all…. One tool has its own
/// Review…. The button waits, as each row's does, while the list isn't known
/// to be current or one of the tools is being changed.
fn held_line(s: &InWindow, pane: u64, view: &View, target: &Target, owner: &str) -> Option<El> {
    let held = view.approvable().count();
    if held < TOGETHER {
        return None;
    }
    let p = &s.palette;
    let enabled = view.all_live();
    let button = super::command(
        p,
        approve_all::REVIEW_ALL,
        Weight::Primary,
        Size::Compact,
        enabled,
    )
    .key(review_all_key(pane))
    .shrink_by(0.);
    let button = if enabled {
        let (target, owner) = (target.clone(), owner.to_owned());
        button
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                let window = s.windows.id_of(tx.window_key());
                if shows(s, window, &target) {
                    let opener = review_all_key(pane);
                    crate::dialog::approve_tools::open(s, &target, &owner, opener, pane, tx);
                }
            })
    } else {
        button
    };
    let said = approve_all::notice(held);
    Some(
        row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S8)
            .px(S10)
            .py(S8)
            .radius(RADIUS_CARD)
            .fill(p.warn.alpha(0.08))
            .child(icon(&icons::SHIELD_ALERT, TOOL_MARK, p.warn).a11y_hidden())
            .child(
                words(said.clone(), TEXT, p.ink)
                    .key(format!("{}-held-words", area_key(pane)))
                    .role("status")
                    .label(said)
                    .grow(1.)
                    .min_w(0.)
                    .wrap(),
            )
            .child(button),
    )
}

/// Why the list can't be trusted, with Try again.
fn problem_line(s: &InWindow, pane: u64, problem: &'static str, target: &Target) -> El {
    let p = &s.palette;
    let target = target.clone();
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            words(problem, scale::TEXT, p.ink_2)
                .role("status")
                .min_w(0.)
                .wrap(),
        )
        .child(
            row().child(
                super::command(p, TRY_AGAIN, Weight::Plain, Size::Form, true)
                    .on_press(move |s: &mut App, _: &mut Tx| {
                        crate::source::connection_tools::retry(s, &target);
                    })
                    .key(try_again_key(pane)),
            ),
        )
}

/// Opens or closes the row of the tool named `tool` in the window `tx`
/// handles. Only what this window shows changes.
fn toggle(s: &mut App, tool: &str, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    Shown::apply(&mut s.windows.get_mut(window).panes.catalog, |own| {
        let open = &mut own.tools.open;
        if !open.remove(tool) {
            open.insert(tool.to_owned());
        }
        true
    });
}

/// After the search or the filters of the window `window` changed: closes
/// the review or label editor open on a row they no longer show, so a row
/// out of sight can be neither approved nor relabelled.
fn narrowed(s: &mut App, window: WindowId) {
    let own = &Shown::peek(&s.windows.get(window).panes.catalog).tools;
    let Some(draft) = own.local.draft() else {
        return;
    };
    let query = Query::new(&own.query.text);
    let shows = s
        .data
        .connection_tools
        .shared
        .view(&draft.target)
        .and_then(|view| view.list())
        .and_then(|list| list.tools.iter().find(|tool| tool.name == draft.tool))
        .is_some_and(|tool| query.finds(tool) && own.filters.keeps(tool, &face(tool)));
    if !shows {
        Shown::apply(&mut s.windows.get_mut(window).panes.catalog, |own| {
            own.tools.local.cancel()
        });
    }
}

/// `said` in the type style `style`, in `ink`.
fn words(said: impl Into<String>, style: rune::TextStyle, ink: Color) -> El {
    text(said.into()).font(style).color(ink)
}

#[cfg(test)]
tests_in! { catalog: mod tests; }
