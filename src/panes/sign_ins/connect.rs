//! The "Connect what it needs" rows of an install card: Basal's approval
//! card for a flow, in the approval dialog, and the Catalog's own install
//! review. Core decides what each row says (`alfonso_core::connect`); a row's
//! sign-in and key are the Sign-ins & keys state's own, started under the
//! card's reference, so their steps, words and writes are that place's.
//!
//! While a window shows a card with rows, the Sign-ins & keys route stays
//! open as if the place were showing: it holds the vault's `connectors.watch`
//! and its list, which give a connected row its account or key label, and it
//! carries the row's sign-in. Each time the watch reports a change, the vault
//! is asked again (`connect.describe`) what the card's providers are and
//! whether each is connected.
//!
//! The person can approve at any time; the rows never hold the answer back.

mod after_install;
mod draw;
pub(super) mod rescope;
pub(crate) mod samples;
#[cfg(all(test, tests_in = "sign_ins"))]
mod server_tests;
#[cfg(all(test, tests_in = "sign_ins"))]
mod tests;

#[cfg(test)]
use alfonso_core::connect::DescribeRead;
use alfonso_core::connect::{self, Describe, End, Need, Titles};
use alfonso_core::panes::catalog::review::after_install::needs as permissions_after;
use alfonso_core::sign_ins::state::{ConnectMethod, Owner, Panel, PanelPhase};
use alfonso_core::wire::connect::Field;
use alfonso_core::wire::login::server;
use rune::Tx;

use super::{actions, away, route};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::state::{App, WindowId};

pub(crate) use after_install::{section as after_install, waits as after_install_waits};
pub(crate) use draw::{Look, connected, hint_offered, noted_section, section, session_for};
/// The key form and the voice-and-media step, which the form that adds a
/// key an automation waits for draws too.
pub(super) use draw::{Of, another_open, asks_about_account, key_form, media_step};
#[cfg(test)]
pub(crate) use draw::{elsewhere_section, pictured_section};

/// The note's key and the test ids of a row's tile, for the tests of a page
/// that shows the rows.
#[cfg(test)]
pub(crate) mod parts {
    pub(crate) use super::draw::{LETTER_TEST, LOGO_TEST, NOTE};
}

/// The keys of an account's radio and of Continue under a connected row
/// that offers its saved accounts, for tests that press them.
#[cfg(test)]
pub(crate) mod rescope_keys {
    pub(crate) use super::button_key;
    pub(crate) use super::rescope::{account_key, continue_key};
}

/// The pane number the Sign-ins & keys step drawn under a card's row is
/// keyed by. It names no pane: the step's Esc and Cancel give the keyboard
/// back to the dialog, not to a pane.
pub(super) const CARD_PANE: u64 = u64::MAX;

/// What the cards' rows keep between frames, whichever window shows them.
#[derive(Default)]
pub(crate) struct Cards {
    /// What the vault last said about the open cards' providers.
    describe: Describe,
    /// The key forms open under rows, by the need each is for.
    forms: Vec<(Need, KeyForm)>,
    /// The steps open under rows whose single key the vault's own step
    /// takes and whose key row asks whether a new key also serves voice and
    /// media, by the need each is for, with the switch's position. The vault
    /// takes the answer when the sign-in starts, so the question comes
    /// first, as the Sign-ins & keys list asks it before Continue.
    steps: Vec<(Need, bool)>,
    /// The saved account picked under a connected row whose plugin update
    /// asks for new permissions, by the row's need, as the Sign-ins & keys
    /// list showed it when picked.
    picks: Vec<(Need, alfonso_core::panes::catalog::review::rescope::Account)>,
    /// Tests stand in for the connection: each describe the poll would send
    /// comes here instead.
    #[cfg(test)]
    pub(super) sent: Option<Vec<DescribeRead>>,
}

impl Cards {
    pub(super) fn fills_in(&self) -> bool {
        !self.forms.is_empty()
    }

    pub(super) fn is_passive(&self) -> bool {
        self.forms.is_empty() && self.steps.is_empty()
    }
}

/// The key forms under rows keep their values as the Add dialog's form
/// does ([`KeyForm`]).
pub(super) use super::key_form::{KeyForm, Value};

impl Cards {
    /// The vault's description of `needs`' providers, keyed by provider, when
    /// the rows for them are drawn from it.
    pub(super) fn answer(&self, needs: &[Need]) -> Option<&alfonso_core::wire::connect::Answer> {
        self.describe.answer(needs)
    }

    /// The page where a person makes `provider`'s key and the service's
    /// name, from `connect.describe`'s answer held for open cards.
    pub(super) fn key_page(&self, provider: &str) -> Option<(&str, &str)> {
        self.describe.key_page(provider)
    }
}

/// The display names of generic MCP server rows in `window`'s dialog: a
/// review's plugin titles, or the heading's title on another dialog.
fn titles_in(s: &App, window: WindowId) -> Titles {
    match &*s.windows.get(window).dialog {
        Some(Dialog::CatalogReview(opened)) => opened
            .dialog
            .reviewed()
            .map(|shown| {
                Titles::of_review(shown.review(), |package, version| {
                    listed_title(s, package, version)
                })
            })
            .unwrap_or_default(),
        Some(Dialog::Ask(opened)) => Titles::of_page(
            crate::panes::ask_dialog::approval_view::heading_prompt(s, opened),
        ),
        Some(Dialog::AddServer(opened)) => {
            Titles::of_page(opened.sign_in_name().map(str::to_owned))
        }
        _ => Titles::default(),
    }
}

/// The title the public listing gives exactly this package and version,
/// when it gives one apart from the package's own name.
fn listed_title(s: &App, package: &str, version: &str) -> Option<String> {
    s.data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .find(|listed| listed.name == package && listed.version == version)
        .and_then(|listed| listed.title.as_deref())
        .filter(|title| !title.trim().is_empty() && *title != package)
        .map(str::to_owned)
}

/// Puts the service's current name on an open generic MCP server sign-in
/// panel when a title for its server became known since the sign-in
/// started. Only the panel's words change: its need, session and phase
/// stay. True when a shown word changed.
fn follow_panel_name(s: &mut App) -> bool {
    let need = Shown::peek(&s.panes.sign_ins)
        .vault
        .panel()
        .and_then(|panel| panel.connect())
        .filter(|need| need.provider == server::PROVIDER)
        .cloned();
    let Some(need) = need else {
        return false;
    };
    let name = panel_server_name(s, &need);
    let Some(name) = name else {
        return false;
    };
    let mut changed = false;
    Shown::apply(&mut s.panes.sign_ins, |state| {
        changed = state.vault.reword_connect_server(&need, &name);
        changed
    });
    changed
}

/// The name the page a server sign-in started from shows for its server
/// now: its card's or review's title, else a plugin page's heading title,
/// else its address's host. None when no open page speaks for the need any
/// more, so a closed page never strips a panel's name back to a host.
fn panel_server_name(s: &App, need: &Need) -> Option<String> {
    let windows = s.windows.ids();
    for window in &windows {
        if window_needs(s, *window).contains(need) {
            return Some(titles_in(s, *window).name(need));
        }
    }
    for window in &windows {
        match &*s.windows.get(*window).dialog {
            Some(Dialog::CatalogReview(_)) => {
                let titles = titles_in(s, *window);
                if need
                    .resource
                    .as_deref()
                    .is_some_and(|resource| titles.names_address(resource))
                {
                    return Some(titles.name(need));
                }
            }
            Some(Dialog::AddServer(opened)) => {
                if let Some(dialog_need) = opened.sign_in_need()
                    && dialog_need == *need
                {
                    return Some(titles_in(s, *window).name(need));
                }
            }
            _ => {}
        }
    }
    for window in &windows {
        if let Some(alfonso_core::panes::catalog::Pick::Package(name)) =
            &s.windows.get(*window).panes.catalog.pick
            && need.connect_ref == name.as_str()
            && let Some(package) = s
                .data
                .cloud_catalog
                .packages
                .iter()
                .flatten()
                .find(|package| &package.name == name)
        {
            let heading = package
                .title
                .as_deref()
                .filter(|title| !title.trim().is_empty())
                .unwrap_or_else(|| package.short_name());
            return Some(connect::server_name(
                Some(heading),
                need.resource.as_deref(),
            ));
        }
    }
    None
}

/// The needs of the card a window's dialog shows, in the card's order.
pub(crate) fn window_needs(s: &App, window: WindowId) -> Vec<Need> {
    match &*s.windows.get(window).dialog {
        // Only an opening of this computer's own card connects what it
        // needs. A paired computer's card needs its keys on that computer,
        // so this computer's vault is never asked about them, even once a
        // card under the same id is listed here.
        Some(Dialog::Ask(opened)) if opened.connects_here(s) => s
            .data
            .approvals
            .cards
            .get(&opened.id)
            .map(connect::card_needs)
            .unwrap_or_default(),
        Some(Dialog::Ask(_)) => Vec::new(),
        // The sign-ins of the review the dialog shows now; after an
        // installation, the ones that may still lack the plugin's
        // permissions. None while it checks or stands in place of a review.
        Some(Dialog::CatalogReview(opened)) => opened
            .dialog
            .reviewed()
            .map(|shown| connect::review_needs(&shown.assessment().connections))
            .unwrap_or_else(|| permissions_after(&opened.dialog)),
        // An added server's sign-in, while Sign in to ‹name› shows it.
        Some(Dialog::AddServer(opened)) => opened.sign_in_need().into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The needs of the card `window`'s dialog shows, and of an installation's
/// result under another dialog, which keeps what its rows stand for, so it
/// says the same once that dialog closes.
pub(super) fn needs_over(s: &App, window: WindowId) -> Vec<Need> {
    let covered = s.windows.get(window).covered_dialogs.iter();
    let covered = covered.flat_map(|(under, _)| match under {
        Dialog::CatalogReview(opened) => permissions_after(&opened.dialog),
        _ => Vec::new(),
    });
    window_needs(s, window).into_iter().chain(covered).collect()
}

/// Every need any open window's card shows, each once.
pub(super) fn open_needs(s: &App) -> Vec<Need> {
    let mut needs: Vec<Need> = Vec::new();
    for window in s.windows.ids() {
        for need in needs_over(s, window) {
            if !needs.contains(&need) {
                needs.push(need);
            }
        }
    }
    needs
}

/// Asks the vault about the open cards' providers when they or the vault's
/// list changed, and lets go of what no open card shows. Returns whether
/// anything the rows draw changed.
pub(super) fn poll(s: &mut App, needs: &[Need]) -> bool {
    let mut changed = follow_panel_name(s);
    let state = Shown::peek(&s.panes.sign_ins);
    // A form whose key the vault kept closes; the row turns to Connected
    // once the vault's list says so. A form no card shows any more goes.
    let closing: Vec<Need> = state
        .connect
        .forms
        .iter()
        .map(|(need, _)| need)
        .filter(|need| {
            !needs.contains(need) || state.vault.key_kept(&need.provider, &need.connect_ref)
        })
        .cloned()
        .collect();
    if !closing.is_empty() {
        Shown::apply(&mut s.panes.sign_ins, |state| {
            for need in &closing {
                state.connect.forms.retain(|(open, _)| open != need);
                state
                    .vault
                    .forget_kept_key(&need.provider, &need.connect_ref);
            }
            true
        });
        changed = true;
    }
    // A step no card shows any more goes too.
    if Shown::peek(&s.panes.sign_ins)
        .connect
        .steps
        .iter()
        .any(|(need, _)| !needs.contains(need))
    {
        Shown::apply(&mut s.panes.sign_ins, |state| {
            state.connect.steps.retain(|(need, _)| needs.contains(need));
            true
        });
        changed = true;
    }
    // A pick no card shows any more, or whose account the list no longer
    // shows as it was picked, goes.
    changed |= rescope::forget_stale(s, needs);
    if needs.is_empty() {
        if !Shown::peek(&s.panes.sign_ins).connect.describe.idle() {
            Shown::apply(&mut s.panes.sign_ins, |state| {
                state.connect.describe.forget();
                true
            });
            changed = true;
        }
        return changed;
    }
    #[cfg(test)]
    let testing = Shown::peek(&s.panes.sign_ins).connect.sent.is_some();
    #[cfg(not(test))]
    let testing = false;
    let connected =
        testing || (route::consumer(s).is_some() && Shown::peek(&s.panes.sign_ins).route_open());
    let notices = Shown::peek(&s.panes.sign_ins).vault.inventory_notices();
    let read = Shown::quiet(&mut s.panes.sign_ins)
        .connect
        .describe
        .want(needs, notices, connected);
    if let Some(read) = read {
        #[cfg(test)]
        if let Some(sent) = &mut Shown::quiet(&mut s.panes.sign_ins).connect.sent {
            sent.push(read);
            return changed;
        }
        route::describe(s, read);
    }
    changed
}

/// The vault's answer to describe `id` arrived.
pub(super) fn described(cards: &mut Cards, id: u64, reply: route::Reply<'_>) -> bool {
    cards.describe.reply(id, reply)
}

/// The rows of `needs` for the card in `window`, as core words them now.
fn rows(s: &App, window: WindowId, needs: &[Need]) -> connect::Section {
    let state = &s.panes.sign_ins;
    connect::section_named(
        needs,
        &state.connect.describe,
        &state.vault,
        &titles_in(s, window),
    )
}

/// The row core draws for `need` in the window `window`'s dialog, once the
/// vault answered for it; none while the dialog doesn't show the need.
pub(crate) fn row_of(s: &App, window: WindowId, need: &Need) -> Option<connect::Row> {
    let needs = window_needs(s, window);
    if !needs.contains(need) {
        return None;
    }
    rows(s, window, &needs)
        .rows
        .into_iter()
        .find(|row| row.need == *need)
}

/// Sign in… on an added server's sign-in page: starts the browser sign-in
/// for `need` as a card's row would, after the same checks, through the
/// press `tx` handles on `control`.
pub(crate) fn sign_in(s: &mut App, need: &Need, control: &str, tx: &mut Tx) {
    start(s, need, ConnectMethod::SignIn, control, tx);
}

/// Sign in again on the Catalog's Connection section, for a plugin's
/// connection that names no sign-in but reaches a generic MCP server:
/// starts the browser sign-in for `need`, that server's exact address,
/// under the service name `name`, as a card's row starts it, through the
/// press `tx` handles on `control`. No card shows the need, so the Catalog
/// checks before calling that the connection is still the one it drew. While
/// another sign-in is open, the press shows that one instead.
pub(crate) fn sign_in_server(s: &mut App, need: &Need, name: &str, control: &str, tx: &mut Tx) {
    // The second click of a double click finds this very sign-in begun.
    let own = |panel: &Panel| panel.connect() == Some(need);
    if s.panes
        .sign_ins
        .vault
        .panel()
        .is_none_or(|panel| !own(panel))
        && away::lead(s, control, tx)
    {
        return;
    }
    let need = need.clone();
    let name = connect::server_name(Some(name), need.resource.as_deref());
    actions::control(s, control, tx, move |state, input| {
        state
            .vault
            .start_connect(&need, &name, ConnectMethod::SignIn, input)
    });
}

/// Has every describe the rows' poll would send kept here instead, for a
/// test to count; and the ones kept since the last call.
#[cfg(test)]
pub(crate) fn describes_for_test(s: &mut App) -> Vec<DescribeRead> {
    let sent = &mut Shown::quiet(&mut s.panes.sign_ins).connect.sent;
    std::mem::take(sent.get_or_insert_with(Vec::new))
}

/// The part of a row's control keys that names its need: the provider and
/// the card's reference, and for a generic MCP server its whole address, so
/// two addresses on one server never share a control.
pub(super) fn need_key(need: &Need) -> String {
    match &need.resource {
        None => format!("{}-{}", need.provider, need.connect_ref),
        Some(resource) => format!("{}-{}-{resource}", need.provider, need.connect_ref),
    }
}

/// The key of a row's button, which its press is recorded under.
pub(crate) fn button_key(need: &Need) -> String {
    format!("connect-{}-button", need_key(need))
}

/// Check the card and rebuild its row at press time. A refresh may have
/// changed the button, the required fields or the voice and media choice,
/// and the card the window shows now may no longer have this need (its
/// provider, reference and any server address alike) among the rows it
/// shows.
fn start(s: &mut App, need: &Need, method: ConnectMethod, control: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let needs = window_needs(s, window);
    if !needs.contains(need) {
        return;
    }
    let Some(row) = rows(s, window, &needs)
        .rows
        .into_iter()
        .find(|row| row.need == *need)
    else {
        return;
    };
    match (method, &row.end) {
        (ConnectMethod::SignIn, End::SignIn) => {}
        (
            ConnectMethod::AddKey { media },
            End::AddKey {
                fields,
                media: asks,
            },
        ) if fields.is_empty() && media.is_some() == *asks => {}
        _ => return,
    }
    // A first sign-in with the person's own app, which a plugin under
    // review in Catalog needs, opens its setup step and sends nothing.
    if matches!(method, ConnectMethod::SignIn)
        && super::card_setup::own_app(s, s.windows.id_of(tx.window_key()), need)
    {
        super::card_setup::open(s, need, tx);
        return;
    }
    let name = row.name;
    let need = need.clone();
    actions::control(s, control, tx, move |state, input| {
        state.vault.start_connect(&need, &name, method, input)
    });
}

/// A press on Add key… for a provider whose single key the vault's own
/// step takes, where its key row asks whether a new key also serves voice
/// and media: the step that asks it opens under the row, its switch
/// holding the keyboard.
fn open_step(s: &mut App, need: &Need, tx: &mut Tx) {
    if Shown::peek(&s.panes.sign_ins)
        .connect
        .steps
        .iter()
        .any(|(open, _)| open == need)
    {
        return;
    }
    let need = need.clone();
    let switch = draw::media_key(&need);
    Shown::apply(&mut s.panes.sign_ins, |state| {
        state.connect.steps.push((need, false));
        true
    });
    crate::ui::focus(tx, switch);
    tx.instant();
}

/// The step's switch was pressed.
fn toggle_step(s: &mut App, need: &Need) {
    let need = need.clone();
    Shown::apply(&mut s.panes.sign_ins, |state| {
        let Some((_, on)) = state
            .connect
            .steps
            .iter_mut()
            .find(|(open, _)| *open == need)
        else {
            return false;
        };
        *on = !*on;
        true
    });
}

/// The key form's switch was pressed.
fn toggle_form(s: &mut App, need: &Need) {
    let need = need.clone();
    Shown::apply(&mut s.panes.sign_ins, |state| {
        let Some((_, form)) = state
            .connect
            .forms
            .iter_mut()
            .find(|(open, _)| *open == need)
        else {
            return false;
        };
        form.media = !form.media;
        true
    });
}

/// Cancel or Esc on the step: it closes, nothing sent, and the row's button
/// has the keyboard again.
fn close_step(s: &mut App, need: &Need, tx: &mut Tx) {
    let need = need.clone();
    let key = button_key(&need);
    Shown::apply(&mut s.panes.sign_ins, |state| {
        state.connect.steps.retain(|(open, _)| *open != need);
        true
    });
    crate::ui::focus(tx, key);
    tx.instant();
}

/// Continue (or Return) on the step: the sign-in starts with the switch's
/// answer, through the gate. Once it has started, the vault's own key step
/// takes the step's place under the row; a press the gate refused leaves
/// the step as it was.
fn continue_step(s: &mut App, need: &Need, tx: &mut Tx) {
    let Some(on) = Shown::peek(&s.panes.sign_ins)
        .connect
        .steps
        .iter()
        .find(|(open, _)| open == need)
        .map(|(_, on)| *on)
    else {
        return;
    };
    start(
        s,
        need,
        ConnectMethod::AddKey { media: Some(on) },
        &draw::continue_key(need),
        tx,
    );
    let started = Shown::peek(&s.panes.sign_ins)
        .vault
        .panel()
        .is_some_and(|panel| {
            panel.connect() == Some(need) && *panel.phase() == PanelPhase::Starting
        });
    if started {
        let need = need.clone();
        Shown::apply(&mut s.panes.sign_ins, |state| {
            state.connect.steps.retain(|(open, _)| *open != need);
            true
        });
    }
}

/// A press on Add key… for a provider whose key is several values: opens
/// the key form under the row, its first field holding the keyboard.
fn open_form(s: &mut App, need: &Need, fields: &[Field], tx: &mut Tx) {
    if Shown::peek(&s.panes.sign_ins)
        .connect
        .forms
        .iter()
        .any(|(open, _)| open == need)
    {
        return;
    }
    let need = need.clone();
    let form = KeyForm::new(fields);
    let first = draw::field_key(&need, 0);
    Shown::apply(&mut s.panes.sign_ins, |state| {
        state.connect.forms.push((need, form));
        true
    });
    crate::ui::focus(tx, first);
    tx.instant();
}

/// Cancel on a key form: it closes, nothing sent, and the row's button has
/// the keyboard again. The vault lets go of this form's own write, and of
/// no other form's.
fn close_form(s: &mut App, need: &Need, tx: &mut Tx) {
    let need = need.clone();
    let key = button_key(&need);
    Shown::apply(&mut s.panes.sign_ins, |state| {
        state.connect.forms.retain(|(open, _)| *open != need);
        state.vault.drop_creation_of(owner(&need));
        true
    });
    crate::ui::focus(tx, key);
    tx.instant();
}

/// The key form under `need`'s row, as the vault knows the writes it makes.
fn owner(need: &Need) -> Owner<'_> {
    Owner::Card {
        provider: &need.provider,
        connect_ref: &need.connect_ref,
    }
}

/// Add key on a key form: the gate decides, and only then do the values
/// leave the form, into the vault's `key.create` under the card's reference.
/// It acts only while this window's card still shows `need`.
fn add_key(s: &mut App, need: &Need, tx: &mut Tx) {
    let shown = window_needs(s, s.windows.id_of(tx.window_key())).contains(need);
    let ready = Shown::peek(&s.panes.sign_ins)
        .connect
        .forms
        .iter()
        .find(|(open, _)| open == need)
        .is_some_and(|(_, form)| form.complete());
    if !shown || !ready {
        return;
    }
    let need = need.clone();
    let control = draw::add_key(&need);
    actions::control(s, &control, tx, move |state, input| {
        let at = state
            .connect
            .forms
            .iter()
            .position(|(open, _)| *open == need)?;
        let form = &mut state.connect.forms[at].1;
        let labels = form.labels();
        let label = form.label.text.trim().to_owned();
        let media = form.media;
        state.vault.create_fields(
            &need.provider,
            &need.connect_ref,
            &label,
            labels,
            media,
            || form.take(),
            input,
        )
    });
}

/// Try again on a key form whose answer was lost: the kept request, sent
/// unchanged. It acts only while this window's card still shows the form
/// under `need`'s row, and only on the write that form made: a press drawn
/// for one row never tries another form's write again.
pub(super) fn retry_key(s: &mut App, need: &Need, tx: &mut Tx) {
    let shown = window_needs(s, s.windows.id_of(tx.window_key())).contains(need)
        && Shown::peek(&s.panes.sign_ins)
            .connect
            .forms
            .iter()
            .any(|(open, _)| open == need);
    if !shown {
        return;
    }
    let need = need.clone();
    let control = draw::add_key(&need);
    actions::control(s, &control, tx, move |state, input| {
        state.vault.retry_create(owner(&need), input)
    });
}

/// Choose file… on a key form's file field: the computer's file picker,
/// whose answer is read at once and kept only when it fits.
fn choose_file(s: &mut App, need: &Need, at: usize, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).gate.looks_only() {
        return;
    }
    set_file_problem(s, need, at, None);
    let need = need.clone();
    crate::chat::files::pick_files(s, tx, "Choose file", move |s, answer, tx| {
        if let Err(error) = &answer {
            use alfonso_core::panes::picker::{Kind, unavailable};
            if s.windows.has(window) && window_needs(s, window).contains(&need) {
                set_file_problem(s, &need, at, Some(unavailable(Kind::File, error)));
            }
            return;
        }
        let Ok(Some(paths)) = answer else {
            return;
        };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        chosen(s, &need, at, &path);
        tx.instant();
    });
}

fn set_file_problem(s: &mut App, need: &Need, at: usize, words: Option<&'static str>) {
    Shown::apply(&mut s.panes.sign_ins, |state| {
        state
            .connect
            .forms
            .iter_mut()
            .find(|(open, _)| open == need)
            .is_some_and(|(_, form)| form.set_file_problem(at, words))
    });
}

/// The file at `path` was chosen for field `at` of `need`'s form. It is
/// read here, no further than the field allows, as the Add dialog's form
/// reads one ([`super::key_form::read_file`]); its bytes are never logged.
pub(super) fn chosen(s: &mut App, need: &Need, at: usize, path: &std::path::Path) {
    let Some((name, chosen)) = Shown::peek(&s.panes.sign_ins)
        .connect
        .forms
        .iter()
        .find(|(open, _)| open == need)
        .and_then(|(_, form)| super::key_form::read_file(form, at, path))
    else {
        return;
    };
    let need = need.clone();
    Shown::apply(&mut s.panes.sign_ins, |state| {
        let Some((_, form)) = state
            .connect
            .forms
            .iter_mut()
            .find(|(open, _)| *open == need)
        else {
            return false;
        };
        form.choose(at, name, chosen);
        true
    });
}

/// What a row's button does, while the window's card still shows `need`
/// with the same button: a press drawn before the card, its route or the
/// vault's answer changed opens and sends nothing.
fn pressed(s: &mut App, need: &Need, end: &End, tx: &mut Tx) {
    if row_of(s, s.windows.id_of(tx.window_key()), need).is_none_or(|row| row.end != *end) {
        return;
    }
    match end {
        End::SignIn => start(s, need, ConnectMethod::SignIn, &button_key(need), tx),
        End::AddKey {
            fields,
            media: true,
        } if fields.is_empty() => open_step(s, need, tx),
        End::AddKey { fields, .. } if fields.is_empty() => start(
            s,
            need,
            ConnectMethod::AddKey { media: None },
            &button_key(need),
            tx,
        ),
        End::AddKey { fields, .. } => open_form(s, need, fields, tx),
        End::Connected | End::Waiting | End::Nothing => {}
    }
}

impl super::State {
    fn route_open(&self) -> bool {
        self.route.is_open()
    }
}
