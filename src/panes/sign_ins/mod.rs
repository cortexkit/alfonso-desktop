//! The local vault's inventory. The window owns focus and disclosure; core
//! owns what the rows offer and whether any change can be made.
//!
//! Rune measures list overscan in viewports, not points. The inventory,
//! provider picker, secrets and grants each keep half a viewport of rows
//! beyond each edge and refill when a quarter remains.

mod actions;
mod add;
pub(crate) mod add_permission;
mod after_save;
mod at_home;
mod away;
mod card_setup;
mod connect;
mod cost;

pub(crate) fn allowance_needs_names(s: &App) -> bool {
    matches!(crate::shown::Shown::peek(&s.panes.sign_ins).cost.balance(),
        alfonso_core::sign_ins::cost::BalanceState::Active { computers_missing, .. }
        if !computers_missing.is_empty())
}
mod create;
mod detail;
mod flow_key;
mod github;
mod key_form;
mod list;
mod losers;
mod mail;
mod more_access;
mod moving;
mod needs_program;
mod other_account;
mod other_computers;
mod outside;
pub(crate) mod personal;
pub(crate) mod recovery;
mod route;
mod row_feedback;
pub(crate) mod scenes;
mod search;
mod secrets;
pub(in crate::panes) mod services;
mod session;
mod sync_setting;
#[cfg(test)]
mod tests;
mod this_computer_only;
pub(crate) mod versions;

use alfonso_core::sign_ins::state::{
    Effect, Grant, GrantOrigin, PanelPhase, State as Vault, WriteId,
};
use alfonso_core::sign_ins::uses::Listing;
use alfonso_core::wire::connectors::GrantSelector;
use rune::{El, IntoPressHandler, TextEdit, Tx, col, row};

use super::Drawn;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S12, S16};

/// How wide the place's column grows on a wide window, so a row's name and
/// the button at its far end stay close enough to read together.
const COLUMN: f32 = 1320.;

pub(crate) use actions::{
    condition_shortcut, key, open_key, open_on, release_key, sign_in_again, sign_in_again_row,
};
pub(crate) use add::{
    Opened as AddOpened, at as add_at, closing as add_closing, draw as add_draw,
    holds_changes as add_holds_changes, key as add_key, left as add_left,
};
pub(crate) use alfonso_core::views::SIGN_INS_PLACE as TITLE;
pub(crate) use at_home::offers_needed;
pub(crate) use card_setup::{
    end as card_setup_end, frame as card_setup_frame, left as card_setup_left,
    shown_in as card_setup_shown,
};
#[cfg(test)]
pub(crate) use connect::describes_for_test as connect_describes_for_test;
#[cfg(test)]
pub(crate) use connect::parts as connect_tests;
#[cfg(test)]
pub(crate) use connect::rescope_keys as connect_rescope_keys;
pub(crate) use connect::samples as connect_samples;
pub(crate) use connect::{
    Look as ConnectLook, after_install as connect_after_install,
    after_install_waits as connect_after_install_waits, connected as connect_connected,
    hint_offered as connect_hint_offered, noted_section as connect_noted_section,
    row_of as connect_row_of, section as connect_section, session_for as connect_session,
    sign_in as connect_sign_in, sign_in_server as connect_sign_in_server,
    window_needs as connect_window_needs,
};
#[cfg(test)]
pub(crate) use connect::{
    elsewhere_section as connect_elsewhere_section, pictured_section as connect_pictured_section,
};
pub(crate) use cost::{dialog as cost_dialog, edit as cost_edit, wants_limits};
pub(crate) use flow_key::{
    Buttons as FlowKeyButtons, escape as flow_key_escape, left_open as flow_key_left_open,
    row as flow_key_row, row_selected as flow_row_selected, scenes as flow_key_scenes,
    tab_key as flow_key_tab,
};
pub(crate) use list::{home_name, key_face};
pub(crate) use losers::{held_rows, needed as removal_needs};
pub(crate) use more_access::{
    answer as more_access_answer, first as more_access_first, first_in as more_access_first_in,
    logo as more_access_logo, number_key as more_access_key, samples as more_access_samples,
};
pub(crate) use moving::{dialog as move_dialog, wants_computers};
pub(crate) use needs_program::due as program_wait_due;
pub(crate) use other_computers::hints;
pub(crate) use outside::limit_answered;
pub(crate) use route::{goes_with, leave, poll, retire_window};
pub(crate) use secrets::SCENES as SECRET_SCENES;
pub(crate) use secrets::{open_named as open_secret_named, wants_home_name};

pub(crate) fn open_removal_credential(s: &mut App, id: Option<&str>, tx: &mut Tx) {
    secrets::select(s, false, tx);
    open_key(s, id, tx);
}

/// A resolved grant must include the selector the vault needs to take it away.
/// An id in the inventory alone is not evidence that the person granted it.
pub(crate) struct HandGiven {
    id: String,
    label: String,
    principal_kind: String,
    principal_id: String,
    selector_kind: String,
    selector: String,
    operation: String,
}

impl HandGiven {
    fn grant(&self) -> Grant<'_> {
        Grant {
            id: &self.id,
            label: &self.label,
            origin: GrantOrigin::HandGiven(GrantSelector {
                principal_kind: &self.principal_kind,
                principal_id: &self.principal_id,
                selector_kind: &self.selector_kind,
                selector: &self.selector,
                operation: &self.operation,
            }),
        }
    }
}

type RunEffect = fn(&mut App, Effect, &mut Tx);

#[derive(Default)]
pub(crate) struct State {
    pub(crate) vault: Vault,
    pub(crate) run_effect: Option<RunEffect>,
    add: Option<add::Picker>,
    /// The key Add just saved, while a dialog may still open for it.
    after_save: Option<after_save::Saved>,
    /// Whether some window showed the place at the last poll, and with it
    /// the lines that ask whether Fonsos may use a key.
    in_sight: bool,
    /// Add's form for a company AI gateway, for a key under a name, or for
    /// a catalog key the vault keeps as several values.
    create: Option<create::Form>,
    /// How many forms for a key of several values Add has opened, so each
    /// opening has a number of its own: a press, a file chooser's answer or
    /// the vault's reply that belongs to one never lands in a later one.
    key_forms: u64,
    /// A sign-in Add finished, while Add waits to know whether the program
    /// it works through is on this computer.
    program: Option<needs_program::Waiting>,
    /// Add's setup for a sign-in made with the person's own OAuth app, in
    /// place of the list while it is open.
    setup: Option<add::setup::Setup>,
    /// The setup step a Catalog review shows in its own place, for a first
    /// sign-in with the person's own app that a plugin under review needs.
    card_setup: Option<card_setup::CardSetup>,
    /// How many setups for a sign-in with the person's own app have been
    /// opened, by any window and any caller, never reset: each opening has
    /// a number of its own ([`State::open_personal_form`]).
    personal_forms: u64,
    /// The masked editor a late edit to a setup that has gone lands in, so
    /// what it carries reaches no form and is erased by the next one.
    personal_spare: TextEdit,
    /// What the person typed into the search field at the top of the list.
    /// Kept while the app runs, never saved.
    search: TextEdit,
    secret: session::SecretEdit,
    route: route::Driver,
    /// The calls to the computers that keep the logins of the copies here.
    homes: at_home::Driver,
    cost: cost::Owner,
    grants: Vec<HandGiven>,
    /// The listing the keyboard is on. A key listed under two sections has
    /// a listing under each, and either may be picked.
    picked: Option<Listing>,
    /// A row the vault doesn't list yet, such as a key just added, whose
    /// first listing takes the keyboard once it is listed.
    picked_row: Option<String>,
    /// Which listing of the vault's open row is open: only that one shows
    /// the row opened, though every listing stands for the same row. When
    /// it names another row, or a section that no longer lists this one,
    /// the open row's first listing is open.
    opened_in: Option<Listing>,
    remove: Option<alfonso_core::sign_ins::state::RowKey>,
    tier: Option<String>,
    hold: Option<actions::Hold>,
    row_feedback: row_feedback::Feedback,
    preview: Option<scenes::Preview>,
    secrets: secrets::Page,
    /// What install cards' Connect rows keep: the vault's describe answer
    /// and the key forms open under rows.
    connect: connect::Cards,
    /// What becomes of the open sign-in once its page or dialog is gone.
    away: away::Away,
    /// How the sign-ins that approval cards' buttons started ended.
    more_access: more_access::Cards,
    mail: mail::Following,
    /// Adding a key an automation waits for, from its details in Flows.
    flow_keys: flow_key::Page,
    /// What Service Connections adds to the place: the bots' rows and the
    /// monthly limit's form.
    outside: outside::Page,
    /// The vault's recovery key, as the strip at the top shows it, and the
    /// calls its dialog makes.
    pub(crate) recovery: recovery::Page,
    /// Whether the vault keeps keys and secrets in step across the person's
    /// computers, which both tabs follow.
    sync: sync_setting::Read,
    /// The open listing whose button for keeping it on this computer alone
    /// a picture puts the keyboard on, ring and all. Pictures alone set it.
    picture_focus: Option<Listing>,
    /// A picture shows what a vault that can move a sign-in to another
    /// computer offers. Pictures alone set it.
    pictures_move: bool,
    /// The connections the log already says are left out of the services
    /// without a sign-in for want of a name, by their ids. Kept while the
    /// app runs, so each is logged once; no draw reads it.
    unnamed_logged: std::collections::BTreeSet<String>,
}

impl State {
    /// Whether a form for a key, a sign-in or a secret is open, under a row, in
    /// place of Add's list or on the Secrets tab.
    pub(crate) fn fills_in(&self) -> bool {
        self.create.is_some()
            || self.setup.is_some()
            || self.card_setup.is_some()
            || self.connect.fills_in()
            || self.flow_keys.fills_in()
            || self.secrets.fills_in()
    }
}

type PanelFocus = Option<(WriteId, PanelPhase, bool)>;

impl State {
    /// A number for a new setup of a sign-in with the person's own app, one
    /// no earlier setup had, wherever it opens. The vault knows what was
    /// reviewed and started in a setup by this number, so nothing done in
    /// one setup can act in another.
    pub(crate) fn open_personal_form(&mut self) -> u64 {
        self.personal_forms += 1;
        self.personal_forms
    }
}

/// The open windows whose page is the Sign-ins place, in the order they
/// were opened. What belongs to the place (its route, its secrets page, a
/// readied removal) lasts while any of them shows it, whichever window's
/// frame runs the poll.
pub(super) fn windows_showing(s: &App) -> Vec<WindowId> {
    s.windows
        .ids()
        .into_iter()
        .filter(|&window| s.view_of(window).template_name() == TITLE)
        .collect()
}

/// Whether one of those forms holds something that would go with it. Add's own
/// forms and those in its place count once something is typed in them.
pub(crate) fn holds_changes(s: &App) -> bool {
    let state = &s.panes.sign_ins;
    add_holds_changes(s)
        || state.card_setup.is_some()
        || state.connect.fills_in()
        || state.flow_keys.fills_in()
        || state.secrets.fills_in()
}

/// Whether a sign-in the person began still waits for them or for the
/// service they sign in to.
pub(crate) fn under_way(s: &App) -> bool {
    use alfonso_core::sign_ins::state::PanelPhase;
    s.panes
        .sign_ins
        .vault
        .panel()
        .is_some_and(|panel| matches!(panel.phase(), PanelPhase::Starting | PanelPhase::Live(_)))
}

fn panel_focus(state: &State) -> PanelFocus {
    state.vault.panel().map(|panel| {
        (
            panel.id(),
            panel.phase().clone(),
            panel.submission().is_some(),
        )
    })
}

fn sync_panel(s: &mut App, before: PanelFocus, tx: &mut Tx) {
    let after = panel_focus(&s.panes.sign_ins);
    if after == before {
        return;
    }
    s.panes.sign_ins.secret.clear();
    if let Some((id, PanelPhase::Live(_), _)) = before
        && !matches!(after, Some((current, PanelPhase::Live(_), _)) if current == id)
    {
        s.panes.sign_ins.route.stop_session();
    }
    // The panel changes on a reply as often as on a press. Either way the
    // keyboard follows it only in the window the person used last, never
    // in whichever window's frame happened to take the reply: that window's
    // own frame moves it ([`show_panel_due`]).
    let window = s.last_used_window();
    if s.windows.id(tx.window_key()) == Some(window) {
        show_panel(s, after, tx);
    } else {
        s.windows.get_mut(window).sign_ins_due = true;
    }
}

/// Moves the keyboard to the sign-ins panel as it stands now, in the window
/// `tx` runs in, when a change to the panel was left for that window.
pub(crate) fn show_panel_due(s: &mut App, tx: &mut Tx) -> bool {
    if !std::mem::take(&mut s.windows.get_mut(tx.window_key()).sign_ins_due) {
        return false;
    }
    let after = panel_focus(&s.panes.sign_ins);
    show_panel(s, after, tx);
    true
}

/// Gives the keyboard to the control the panel's state `after` calls for,
/// and brings the row it opened into sight, in the window `tx` runs in.
fn show_panel(s: &mut App, after: PanelFocus, tx: &mut Tx) {
    // An install card's row asks its question in a dialog, over any page.
    if let Some(id) = other_account::in_dialog(s, s.windows.id_of(tx.window_key())) {
        other_account::take_keyboard(connect::CARD_PANE, id, tx);
        return;
    }
    let pane = s
        .shown_panes(tx.window_key())
        .into_iter()
        .find(|(_, component)| *component == alfonso_core::views::Component::SignIns)
        .map(|(pane, _)| pane);
    let window = s.windows.id_of(tx.window_key());
    // Add's dialog can stand over the start page too, which has no such pane.
    if pane.is_none() && !add::shown_in(s, window) {
        return;
    }
    if s.windows.get(tx.window_key()).dialog.is_none()
        && let Some(pane) = pane
    {
        if after.as_ref().is_some_and(|(id, phase, input)| {
            s.panes
                .sign_ins
                .row_feedback
                .keeps_focus(*id, phase, *input)
        }) {
            return;
        }
        if let Some((id, PanelPhase::AccountChanged, _)) = after {
            other_account::take_keyboard(pane, id, tx);
            return;
        }
        let next = match after.as_ref().map(|(_, phase, _)| phase) {
            Some(PanelPhase::Live(alfonso_core::wire::login::Mode::Key))
            | Some(PanelPhase::Failed {
                key_rejected: true, ..
            }) => session::SECRET.to_owned(),
            _ => crate::holder::pane_key(pane),
        };
        if tx.focused() != Some(next.as_str()) {
            crate::ui::focus(tx, next);
        }
    } else if add::shown_in(s, window)
        && s.panes
            .sign_ins
            .vault
            .panel()
            .is_some_and(|panel| add::is_add(panel) && add::takes_key(panel))
        && tx.focused() != Some(session::SECRET)
    {
        // Add's dialog shows its sign-in: the key field takes the keyboard
        // once the vault asks for a key.
        crate::ui::focus_when_shown(tx, session::SECRET);
    }
    if let Some(pane) = pane
        && let Some(listing) = actions::opened(&s.panes.sign_ins).filter(|_| after.is_none())
    {
        tx.scroll_into_view_in(viewport_key(pane), row_key(pane, &listing));
    }
}

pub(super) fn pane(s: &InWindow, pane: u64) -> Drawn {
    Drawn {
        body: if s.panes.sign_ins.secrets.selected {
            secrets::view(s, pane)
        } else {
            list::draw(s, pane)
        },
        count: None,
        bare: true,
        trailing: None,
        recessed: true,
        column: None,
    }
}

/// Puts `rows` and the vault's recorded `catalog` in the vault's place, for a
/// picture or a test of a page that shows them. Nothing more is read. Returns
/// the watch the vault's notices of a changed list come on.
pub(crate) fn stand_in(
    s: &mut App,
    rows: Vec<serde_json::Value>,
    catalog: serde_json::Value,
    picture: bool,
) -> alfonso_core::sign_ins::state::InventoryWatch {
    let (vault, watch) = scenes::inventory_with_catalog(rows, catalog);
    s.panes.sign_ins.vault = vault;
    s.panes.sign_ins.preview = picture.then_some(scenes::Preview::Rest);
    watch
}

/// What a test of another page has the vault answer, as its calls would
/// bring it.
#[cfg(test)]
pub(crate) enum Told {
    Started(WriteId, serde_json::Value),
    Session(
        alfonso_core::sign_ins::state::SessionWatch,
        serde_json::Value,
    ),
    Changed(
        alfonso_core::sign_ins::state::InventoryWatch,
        serde_json::Value,
    ),
    Read(alfonso_core::sign_ins::state::Read, serde_json::Value),
}

#[cfg(test)]
pub(crate) fn told(s: &mut App, told: Told, tx: &mut Tx) {
    use alfonso_core::sign_ins::state::WriteKind;
    let body = |value: serde_json::Value| Ok(value.to_string().into_bytes());
    let answer = match told {
        Told::Started(id, value) => route::Arrival::Write(id, WriteKind::Start, body(value)),
        Told::Session(watch, value) => route::Arrival::Session(watch, body(value)),
        Told::Changed(watch, value) => {
            route::Arrival::Inventory(watch, value.to_string().into_bytes())
        }
        Told::Read(read, value) => route::Arrival::Read(read, body(value)),
    };
    route::apply(s, answer, tx);
}

/// The column both tabs draw in, with what stands above the list: the
/// place's title, the tab's Add button at the end of the title's line, and
/// the switch between the tabs. Both tabs build it here, so changing tabs
/// changes only what comes below.
fn page(s: &App, pane: u64, secrets: bool, add: Option<El>) -> El {
    col()
        .w_full()
        .min_w(0.)
        .max_w(COLUMN)
        .px(S16)
        .py(S12)
        .gap(S12)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .justify_between()
                .gap(S12)
                .child(
                    super::flows::line(TITLE, 18., crate::ui::SEMIBOLD, s.palette.ink)
                        .key(title_key(pane))
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(add),
        )
        .child(secrets::tabs(s, pane, secrets))
}

fn title_key(pane: u64) -> String {
    format!("sign-ins-{pane}-title")
}

/// A tab's Add button. It is the page's main command, so it takes the form
/// size, not the compact size of the buttons beside the rows.
fn add_button<M>(s: &App, words: &str, enabled: bool, press: impl IntoPressHandler<M>) -> El {
    list::command(s, words, Weight::Primary, Size::Form, enabled, press)
}

fn viewport_key(pane: u64) -> String {
    format!("sign-ins-{pane}")
}

/// The key of the listing `at`, and the start of the keys of everything on
/// it: two listings of one key never share one.
fn row_key(pane: u64, at: &Listing) -> String {
    format!("sign-ins-{pane}-row-{}-{}", at.section.slug(), at.id)
}

fn note(s: &App, words: &str) -> El {
    super::flows::line(words, 12.5, crate::ui::REGULAR, s.palette.ink_3)
        .min_w(0.)
        .wrap_anywhere()
}
