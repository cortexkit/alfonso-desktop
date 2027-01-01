use std::sync::Arc;
use std::time::Instant;

use alfonso_core::gate::Press;
use alfonso_core::sign_ins::cost::{DispatchTicket, LookupTicket, ReadTicket};
use alfonso_core::sign_ins::names::Sources;
use alfonso_core::sign_ins::state::{
    Close, Effect, Input, InventoryWatch, Read, ReadKind, SessionWatch, WriteBody, WriteId,
    WriteKind,
};
use alfonso_core::wire::{self, Request};
use rune::Tx;
use subc_client_rs::{CallError, CallOptions, SubcConsumer, SubscribeOptions};
use tokio::sync::{mpsc, oneshot};

use super::{State, TITLE, actions, cost, flow_key, panel_focus, sync_panel};
use crate::{
    dialog::{Dialog, one_holder::Held},
    shown::Shown,
    state::{App, WindowId},
};

pub(super) type Body = Result<Vec<u8>, CallError>;
/// A reply as the core state reads it.
pub(super) type Reply<'a> = Result<&'a [u8], &'a CallError>;

pub(super) enum Arrival {
    Read(Read, Body),
    Inventory(InventoryWatch, Vec<u8>),
    /// A watch of the vault's list that took the place of one that ended is
    /// open.
    InventoryOpened(InventoryWatch),
    /// A watch of the vault's list ended, or could not be opened.
    InventoryEnded(InventoryWatch),
    Write(WriteId, WriteKind, Body),
    Session(SessionWatch, Body),
    SessionEnded(SessionWatch),
    /// The vault's answer to an install card's `connect.describe`, by its id.
    Describe(u64, Body),
    CostStatus(u64, Arc<ReadTicket>, Body),
    CostAllowance(u64, Arc<ReadTicket>, Body),
    /// The catalog's answer to a cost dialog's read of the units the key's
    /// provider prices.
    CostUnits(u64, LookupTicket, Body),
    /// The vault's answer to a cost dialog's save.
    CostSaved(u64, Arc<DispatchTicket>, Body),
    /// The vault's answer to `secret.home`, which a window whose flow waits
    /// for a key asked, by the read's number.
    Home(WindowId, u64, Body),
}

/// What tests put in the connection's place: its number, or none while it
/// is down, and what takes the calls that would go out over it.
#[cfg(test)]
#[derive(Clone, Copy)]
pub(super) struct StandIn {
    pub(super) link: Option<u64>,
    pub(super) run: super::RunEffect,
    pub(super) home: fn(WindowId, u64),
}

#[derive(Default)]
pub(super) struct Driver {
    open: bool,
    epoch: Option<u64>,
    /// Browsing the list again requires a read even when another page or
    /// window kept the watch open: that watch doesn't report hidden logins.
    list_windows: Vec<WindowId>,
    inbox: Option<(
        mpsc::UnboundedSender<Arrival>,
        mpsc::UnboundedReceiver<Arrival>,
    )>,
    inventory: Option<oneshot::Sender<()>>,
    session: Option<oneshot::Sender<()>>,
    #[cfg(test)]
    pub(super) test_cost: Option<super::tests::cost_transport::Transport>,
    #[cfg(test)]
    pub(super) stand_in: Option<StandIn>,
}

impl Driver {
    pub(super) fn stop_session(&mut self) {
        self.session = None;
    }

    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    /// The connection the route was opened on, if any: a new one has a
    /// new number.
    pub(super) fn epoch(&self) -> Option<u64> {
        self.epoch
    }

    fn sender(&mut self) -> mpsc::UnboundedSender<Arrival> {
        self.inbox
            .get_or_insert_with(mpsc::unbounded_channel)
            .0
            .clone()
    }
}

pub(super) fn consumer(s: &App) -> Option<(Arc<SubcConsumer>, u64)> {
    let consumer = s.live.as_ref()?.document_consumer()?;
    let epoch = consumer.current_epoch();
    let reported = s.data.sign_ins_transport_epoch;
    (reported.is_none() || reported == Some(epoch)).then_some((consumer, epoch))
}

/// The number of the connection the place's calls go over now; none while
/// there is none.
pub(super) fn link(s: &App) -> Option<u64> {
    #[cfg(test)]
    if let Some(transport) = &Shown::peek(&s.panes.sign_ins).route.test_cost {
        return transport.epoch;
    }
    #[cfg(test)]
    if let Some(stand_in) = &Shown::peek(&s.panes.sign_ins).route.stand_in {
        return stand_in.link;
    }
    consumer(s).map(|(_, epoch)| epoch)
}

fn has_live(s: &App) -> bool {
    #[cfg(test)]
    if let Some(transport) = &Shown::peek(&s.panes.sign_ins).route.test_cost {
        return transport.epoch.is_some();
    }
    s.live.is_some()
}

pub(super) fn cost_run(s: &App) -> crate::instance::Run {
    #[cfg(test)]
    if let Some(transport) = &Shown::peek(&s.panes.sign_ins).route.test_cost {
        return transport.run;
    }
    s.run()
}

/// [`link`], while the route has followed it there: right after a new
/// connection is made, what the vault said still belongs to the last one.
pub(super) fn open_link(s: &App) -> Option<u64> {
    link(s).filter(|link| Shown::peek(&s.panes.sign_ins).route.epoch == Some(*link))
}

/// What runs the vault's effects over a connection just made.
fn runner(state: &super::State) -> super::RunEffect {
    #[cfg(test)]
    if let Some(stand_in) = &state.route.stand_in {
        return stand_in.run;
    }
    #[cfg(not(test))]
    let _ = state;
    dispatch
}

pub(crate) fn leave(s: &mut App, what: Close, tx: &mut Tx) {
    flow_key::leave_page(s, what, tx);
    if s.view_of(tx.window_key()).template_name() != TITLE {
        return;
    }
    if matches!(what, Close::Place | Close::Window) && preserve_listing(s, tx) {
        return;
    }
    let press = if tx.key_repeat() {
        Press::Refused
    } else {
        actions::pressed(s, "sign-ins-leave", tx)
    };
    let gone = s.windows.id_of(tx.window_key());
    let stays = Stays::beside(s, Some(gone));
    shut(s, what, press, Some(gone), stays, tx);
}

/// What windows other than the one that goes still show of the place. Each
/// keeps it as it is, with what the person typed there and the answers it
/// waits for.
#[derive(Clone, Copy, Default)]
struct Stays {
    /// The list, with the forms in its rows.
    list: bool,
    /// The Secrets tab, with a secret's form or question.
    secrets: bool,
    /// Add's dialog.
    add: bool,
    /// A card whose rows sign in, such as a Catalog review's.
    card: bool,
}

impl Stays {
    /// What stands in every window but `gone`; in all of them with none.
    fn beside(s: &App, gone: Option<WindowId>) -> Self {
        let others = || {
            let windows = s.windows.ids().into_iter();
            windows.filter(move |&window| Some(window) != gone)
        };
        let page = others().any(|window| s.view_of(window).template_name() == TITLE);
        let secrets = Shown::peek(&s.panes.sign_ins).secrets.selected;
        Self {
            list: page && !secrets,
            secrets: page && secrets,
            add: others().any(|window| s.window_holds(&Held::AddSignIn, window)),
            card: others().any(|window| !super::connect::needs_over(s, window).is_empty()),
        }
    }

    /// Whether a dialog that stays needs the vault's list and its answers.
    fn needs_vault(self) -> bool {
        self.add || self.card
    }
}

/// Whether the window `window` shows the place, or a dialog that signs in or
/// changes what the vault keeps.
fn shows_place(s: &App, window: WindowId) -> bool {
    let state = s.windows.get(window);
    s.view_of(window).template_name() == TITLE
        || !super::connect::needs_over(s, window).is_empty()
        || state
            .dialog
            .iter()
            .chain(state.covered_dialogs.iter().map(|(under, _)| under))
            .any(sign_ins_dialog)
}

/// Whether what the person does with sign-ins and keys ends when the window
/// `window` closes, since no other window shows any of it.
pub(crate) fn goes_with(s: &App, window: WindowId) -> bool {
    let stays = Stays::beside(s, Some(window));
    shows_place(s, window) && !(stays.list || stays.secrets || stays.add || stays.card)
}

/// Whether the window `gone` closes as the app's last, or with the app.
fn closes_last(s: &App, what: Close, gone: WindowId) -> bool {
    what == Close::Window
        && (rune::quitting() || !s.windows.ids().into_iter().any(|window| window != gone))
}

pub(crate) fn retire_window(s: &mut App, tx: &mut Tx) {
    flow_key::window_closed(s, tx);
    let gone = s.windows.id_of(tx.window_key());
    // A window that shows nothing of the place takes nothing of it along.
    if !closes_last(s, Close::Window, gone) && !shows_place(s, gone) {
        return;
    }
    if !preserve_listing(s, tx) {
        let stays = Stays::beside(s, Some(gone));
        shut(s, Close::Window, Press::Refused, Some(gone), stays, tx);
    }
}

fn preserve_listing(s: &mut App, tx: &Tx) -> bool {
    if rune::quitting() || !listing_is_passive(s) {
        return false;
    }
    // Both close hooks and navigation run while the departing window is
    // still registered and shows its old page.
    let departing = s.windows.id_of(tx.window_key());
    let mut survivors = super::windows_showing(s)
        .into_iter()
        .filter(|&window| window != departing)
        .peekable();
    if survivors.peek().is_none() {
        return false;
    }
    if !survivors.any(|window| !s.windows.get(window).gate.looks_only()) {
        Shown::apply(&mut s.panes.sign_ins, |State { cost, vault, .. }| {
            cost.retire_demand(vault)
        });
    }
    true
}

fn listing_is_passive(s: &App) -> bool {
    let state = Shown::peek(&s.panes.sign_ins);
    state.route.open
        && !state.secrets.selected
        && state.preview.is_none()
        && state.route.session.is_none()
        && state.add.is_none()
        && state.create.is_none()
        && state.secret.empty()
        && state.remove.is_none()
        && state.tier.is_none()
        && state.hold.is_none()
        && state.outside.limit.is_none()
        && state.connect.is_passive()
        && state.secrets.is_passive()
        && state.vault.listing_is_passive()
        && !s.windows.iter().any(|window| {
            window.dialog.as_ref().is_some_and(sign_ins_dialog)
                || window
                    .covered_dialogs
                    .iter()
                    .any(|(dialog, _)| sign_ins_dialog(dialog))
        })
}

fn sign_ins_dialog(dialog: &Dialog) -> bool {
    matches!(
        dialog,
        Dialog::AddSignIn(_)
            | Dialog::ConnectionRules(_)
            | Dialog::Versions(_)
            | Dialog::RecoveryKey(_)
            | Dialog::RecoveryManage(_)
            | Dialog::RecoveryChoice(_)
            | Dialog::RecoveryOneKey(_)
            | Dialog::PasskeyFile(_)
            | Dialog::RecoveryImport(_)
            | Dialog::MoveSignIn(_)
    )
}

/// The list gives way to the Secrets tab, in every window that shows the place.
pub(super) fn leave_unpressed(s: &mut App, tx: &mut Tx) {
    let gone = Some(s.windows.id_of(tx.window_key()));
    let stays = Stays {
        list: false,
        secrets: false,
        ..Stays::beside(s, gone)
    };
    shut(s, Close::Place, Press::Refused, gone, stays, tx);
}

/// Lets go of the place where the window `gone`, or with none every window,
/// showed it. What `stays` in other windows is left as it is.
fn shut(s: &mut App, what: Close, press: Press, gone: Option<WindowId>, stays: Stays, tx: &mut Tx) {
    let last = gone.is_some_and(|gone| closes_last(s, what, gone));
    let stays = if last { Stays::default() } else { stays };
    if !stays.secrets {
        super::secrets::leave(s);
    } else if let Some(window) = gone {
        super::secrets::leave_edit(s, window);
    }
    let before = Shown::peek(&s.panes.sign_ins);
    if !before.route.open
        && before.add.is_none()
        && before.create.is_none()
        && before.setup.is_none()
        && before.card_setup.is_none()
        && before.vault.panel().is_none()
        && before.secret.empty()
    {
        return;
    }
    let now = crate::gate::now(s);
    let leaving = matches!(what, Close::Place | Close::Window);
    // A sign-in goes on without this place, and an approval card's without
    // the card's dialog too: only the page's own forms and rows are let go.
    let for_card = leaving && super::more_access::under_way(before).is_some();
    let goes_on = for_card || (leaving && !last && super::away::goes_on(s, gone));
    let panel = before.vault.panel().filter(|_| goes_on);
    let shown = panel.is_some_and(|panel| super::away::shown(s, panel, gone));
    let adds = panel.is_some_and(super::add::is_add);
    let in_row = panel.is_some_and(|panel| panel.row_id().is_some());
    // The vault stays open for a dialog in another window, unless the page
    // that goes takes a sign-in along: that one ends, and the vault opens
    // again for the dialog.
    let kept_open = gone.is_some() && stays.needs_vault() && before.vault.panel().is_none();
    let state = &mut *s.panes.sign_ins;
    if !stays.add {
        if !adds {
            state.add = None;
        }
        if let Some(form) = state.create.take() {
            state.vault.drop_creation_of(form.owner());
        }
        super::add::setup::drop_setup(state);
    }
    if !shown {
        state.secret.clear();
    }
    state.picked = None;
    state.picked_row = None;
    if !in_row {
        state.opened_in = None;
    }
    state.remove = None;
    state.hold = None;
    state.tier = None;
    if !stays.list {
        state.outside = super::outside::Page::default();
    }
    if goes_on || kept_open {
        state.cost.retire_demand(&state.vault);
        super::card_setup::step_away(state, gone, stays.card);
        if goes_on {
            super::away::left(state, shown);
        } else if stays.list {
            state.vault.drop_confirmations();
        } else {
            state.vault.step_away();
        }
        return;
    }
    state.cost.shut(&state.vault);
    if !stays.card {
        super::card_setup::drop_setup(state);
    }
    state.route.open = false;
    // One sign-in is open at a time. While a form in Flows holds it, the
    // session followed is that form's, which goes on without this place.
    if !state.vault.flow_key_busy() {
        state.route.stop_session();
    }
    state.route.inventory = None;
    let effect = state.vault.close(
        what,
        Input {
            gate: &mut s.windows.get_mut(tx.window_key()).gate,
            press,
            now,
        },
    );
    actions::emit(s, effect, tx);
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let due = super::show_panel_due(s, tx);
    let sync = super::sync_setting::poll(s, tx);
    let outside = super::outside::poll(s, tx);
    super::services::log_unnamed(s);
    let route = poll_route(s, tx);
    let homes = super::at_home::poll(s, tx);
    // After the vault's list above; the overview and the Catalog's list were
    // applied by the app's own poll before this one.
    let names = follow_names(s);
    // After the replies: a step they ended closes Add's dialog, and a
    // Catalog review's sign-in step that no longer stands for its review,
    // or whose sign-in ended, gives the review its place back.
    let program = super::needs_program::update(s, tx);
    let closed = super::add::update(s) || program;
    let card = super::card_setup::update(s);
    // After the forms that ended are gone, so a closed one asks nothing.
    super::create::follow_vendor(s, tx);
    // After Add's dialog closed: what there is to ask about the key it saved.
    let asked = super::after_save::poll(s);
    // The website icons the Secrets page's rows in sight asked for.
    let icons = crate::source::site_icons::poll(s);
    // What the move dialog says of the vault's list and the computers.
    let moving = super::moving::dialog::poll(s);
    route || homes || names || due || sync || outside || closed || card || asked || icons || moving
}

/// Names the vault's rows by what Service Connections and the Catalog last
/// said, in every window at once, whether the place is shown or not: the
/// first draw after it opens finds the names and the order ready.
fn follow_names(s: &mut App) -> bool {
    let sources = Sources {
        overview: Shown::peek(&s.data.connections).overview.as_ref(),
        packages: Shown::peek(&s.data.cloud_catalog).packages.as_deref(),
        stamp: [
            Shown::version(&s.data.connections),
            Shown::version(&s.data.cloud_catalog),
        ],
        showing: !super::windows_showing(s).is_empty(),
    };
    let mut changed = false;
    Shown::apply(&mut s.panes.sign_ins, |state| {
        changed = state.vault.follow_names(sources);
        changed
    });
    changed
}

/// Opens the route for the place for the tests that have no connection.
#[cfg(test)]
pub(super) fn open_for_test(s: &mut App) {
    s.panes.sign_ins.route.open = true;
}

/// Stands in for the call that follows the sign-in open now: what it gives
/// back closes once the route lets go of that sign-in.
#[cfg(test)]
pub(super) fn follow_session_for_test(s: &mut App) -> oneshot::Receiver<()> {
    let (stop, closed) = oneshot::channel();
    Shown::quiet(&mut s.panes.sign_ins).route.session = Some(stop);
    closed
}

/// Whether the route is open, for the tests.
#[cfg(test)]
pub(super) fn is_open(s: &App) -> bool {
    s.panes.sign_ins.route.open
}

/// Says the route was opened on the connection numbered `epoch`, for the
/// tests that have no connection: the next poll finds the connection gone.
#[cfg(test)]
pub(super) fn opened_on_for_test(s: &mut App, epoch: u64) {
    s.panes.sign_ins.route.epoch = Some(epoch);
}

fn poll_route(s: &mut App, tx: &mut Tx) -> bool {
    use crate::source::first_reads::Place::Vault;
    // The place keeps its route, its secrets page and a readied removal
    // while any window shows it, whichever window's frame runs this poll:
    // asking the polling window alone shut the route on every frame of a
    // window that shows something else, and the next frame of the window
    // showing it opened it again.
    let showing_in = super::windows_showing(s);
    let showing_place = !showing_in.is_empty();
    let eligible_window = showing_in
        .iter()
        .any(|&window| !s.windows.get(window).gate.looks_only());
    let mut cost = cost::Poll::begin(s, eligible_window);
    let secret_changed = super::secrets::poll(s, showing_place, tx);
    // An open install card with Connect rows keeps the route open too: its
    // rows read the vault's list and watch, and its sign-in runs here. So
    // does an approval card whose button opens a sign-in again, and its
    // sign-in while it is under way, also with the card's dialog closed. So
    // does a status page in sight whose card for a module needing attention
    // may offer to fix it here: what it offers comes from a fresh read of
    // the vault's list. So does Budgets while it names keys whose cost can
    // be set from there. The start page lists the sign-ins it offers and has.
    // And Add's dialog needs the list whatever its window shows behind it.
    // And so does a sign-in that goes on with none of its places in sight,
    // until the person has seen how it ended.
    super::away::follow(s);
    let needs = super::connect::open_needs(s);
    let view = Shown::peek(&s.panes.sign_ins);
    let wanted = (showing_place && !view.secrets.selected)
        || !needs.is_empty()
        || super::more_access::wants_vault(s)
        || crate::panes::status_page::wants_vault(s)
        || crate::source::connections::wants_vault(s)
        || crate::panes::analytics::budget_uncounted::wants_vault(s)
        || crate::panes::start::in_sight(s)
        || s.windows
            .ids()
            .into_iter()
            .any(|window| s.window_holds(&Held::AddSignIn, window));
    let showing = wanted || super::away::goes_on(s, None);
    if view.preview.is_some() {
        cost.advance_calendar(s);
        let cost_changed = cost.finish(s);
        let dialogs = cost::edit::poll(s, tx);
        return actions::poll(s, tx) || secret_changed || cost_changed || dialogs;
    }
    // The recovery key's strip shows on the list's tab.
    let list_showing = showing_place && !view.secrets.selected;
    let recovery_changed = super::recovery::poll(s, list_showing, tx);
    let lets_go = super::away::to_let_go(s, wanted) || !showing;
    if lets_go && Shown::peek(&s.panes.sign_ins).route.open {
        let stays = Stays::beside(s, None);
        shut(s, Close::Place, Press::Refused, None, stays, tx);
    }
    let epoch = link(s);
    let route = &Shown::peek(&s.panes.sign_ins).route;
    let before = panel_focus(Shown::peek(&s.panes.sign_ins));
    let mut effects = Vec::new();
    let mut settled = None;
    if route.epoch != epoch {
        let state = &mut *s.panes.sign_ins;
        settled = Some(state.cost.change_connection(&state.vault));
        state.route.epoch = epoch;
        state.route.inventory = None;
        state.route.stop_session();
        state.route.inbox = None;
        // A setup for the person's own app was made on the connection that
        // has gone: nothing typed or reviewed in it is used on another.
        super::add::setup::drop_setup(state);
        super::card_setup::drop_setup(state);
        if epoch.is_some() {
            state.run_effect = Some(runner(state));
            effects.extend(state.vault.reconnect());
        } else {
            state.add = None;
            state.vault.route_lost();
            state.run_effect = None;
        }
    }
    if let Some(settled) = settled {
        cost::edit::connection_changed(s, settled);
    }
    let was_open = Shown::peek(&s.panes.sign_ins).route.open;
    if showing
        && !was_open
        && has_live(s)
        && showing_in
            .iter()
            .all(|&window| s.windows.get(window).pending_command.is_none())
    {
        let state = &mut *s.panes.sign_ins;
        state.route.open = true;
        effects.extend(if list_showing {
            state.vault.open_list()
        } else {
            state.vault.open()
        });
    }
    let list_windows: Vec<_> = showing_in
        .iter()
        .copied()
        .filter(|&window| {
            !Shown::peek(&s.panes.sign_ins).secrets.selected
                && !s.windows.get(window).gate.looks_only()
                && s.windows.get(window).pending_command.is_none()
        })
        .collect();
    let opened_list = list_windows.iter().any(|id| {
        !Shown::peek(&s.panes.sign_ins)
            .route
            .list_windows
            .contains(id)
    });
    if list_windows != Shown::peek(&s.panes.sign_ins).route.list_windows {
        Shown::quiet(&mut s.panes.sign_ins).route.list_windows = list_windows;
    }
    if opened_list
        && epoch.is_some()
        && was_open
        && !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Read(read) if read.kind == ReadKind::List))
    {
        effects.push(s.panes.sign_ins.vault.look_on_opening());
    }
    if epoch.is_some() && s.data.first_reads.needs_call(Vault) {
        let vault = &Shown::peek(&s.panes.sign_ins).vault;
        if vault.latest_good_list().is_some() {
            s.data.first_reads.answered(Vault, true);
        } else if !vault.list_under_way() {
            let state = &mut *s.panes.sign_ins;
            if state.route.open {
                effects.push(state.vault.reread_list());
            } else {
                effects.extend(state.vault.read_before_opening());
            }
        }
    }
    sync_panel(s, before, tx);
    let state = Shown::peek(&s.panes.sign_ins);
    let mut changed = false;
    if !state.secret.empty()
        && !state.secret.belongs_to(
            state
                .vault
                .panel()
                .filter(|panel| panel.submission().is_some())
                .map(|panel| panel.id()),
        )
    {
        s.panes.sign_ins.secret.clear();
        changed = true;
    }
    for effect in effects {
        if matches!(&effect, Effect::Read(read) if read.kind == ReadKind::List) {
            s.data.first_reads.asked(Vault);
        }
        actions::emit(s, Some(effect), tx);
    }
    cost.advance_calendar(s);
    cost.reconcile(s);
    while let Some(answer) = Shown::quiet(&mut s.panes.sign_ins)
        .route
        .inbox
        .as_mut()
        .and_then(|(_, inbox)| inbox.try_recv().ok())
    {
        changed |= apply_in_poll(s, answer, tx, Some(&mut cost));
    }
    changed |= cost.finish(s);
    changed |= cost::edit::poll(s, tx);
    changed |= super::connect::poll(s, &needs);
    changed |= super::more_access::poll(s, tx);
    changed |= super::mail::poll(s, tx);
    changed |= flow_key::poll(s, tx);
    changed |= super::away::settle(s, tx);
    changed |= super::row_feedback::poll(s, showing_place, tx);
    actions::poll(s, tx) || changed || secret_changed || recovery_changed
}

#[cfg(test)]
pub(super) fn apply(s: &mut App, answer: Arrival, tx: &mut Tx) -> bool {
    apply_in_poll(s, answer, tx, None)
}

fn apply_in_poll(s: &mut App, answer: Arrival, tx: &mut Tx, cost: Option<&mut cost::Poll>) -> bool {
    match &answer {
        Arrival::CostStatus(epoch, ticket, reply)
        | Arrival::CostAllowance(epoch, ticket, reply) => {
            if let Some(cost) = cost {
                let status = matches!(answer, Arrival::CostStatus(..));
                cost.reply(s, *epoch, ticket, status, reply.as_deref());
            }
            return false;
        }
        Arrival::CostUnits(epoch, ticket, reply) => {
            let mut effects = Vec::new();
            let changed =
                cost::edit::units_answered(s, *epoch, ticket, reply.as_deref(), &mut effects);
            for effect in effects {
                actions::emit(s, Some(effect), tx);
            }
            return changed;
        }
        Arrival::CostSaved(epoch, ticket, reply) => {
            let mut effects = Vec::new();
            if let Some(cost) = cost {
                cost.saved(s, *epoch, ticket, reply.as_deref(), &mut effects);
                cost.reconcile(s);
            }
            for effect in effects {
                actions::emit(s, Some(effect), tx);
            }
            return false;
        }
        _ => {}
    }
    if let Arrival::Describe(id, reply) = &answer {
        let id = *id;
        let reply = reply.as_deref();
        let mut changed = false;
        Shown::apply(&mut s.panes.sign_ins, |state| {
            changed = super::connect::described(&mut state.connect, id, reply);
            changed
        });
        return changed;
    }
    if let Arrival::Home(window, serial, reply) = &answer {
        return flow_key::home_answered(s, *window, *serial, reply.as_deref());
    }
    let state = Shown::peek(&s.panes.sign_ins);
    let before = panel_focus(state);
    let form = flow_key::Face::of(&state.vault, &[]);
    let opened = state.vault.opened_row().map(str::to_owned);
    let saved = match &answer {
        Arrival::Session(_, Ok(event))
            if state
                .vault
                .panel()
                .is_some_and(super::after_save::takes_key) =>
        {
            super::after_save::saved_by(event)
        }
        _ => None,
    };
    let mut effects = Vec::new();
    let mut changed = true;
    let mut list_answer = None;
    let mut mail_answer = None;
    Shown::apply(&mut s.panes.sign_ins, |state| {
        use Arrival::*;

        let vault = &mut state.vault;
        match answer {
            Read(read, reply) => {
                let admitted = !vault.unrecognised();
                let (next, accepted) =
                    vault.read_reply_with_list_acceptance(&read, reply.as_deref());
                if accepted.is_some() {
                    list_answer = Some(vault.latest_good_list().is_some());
                }
                state.cost.vault_read(vault, admitted, accepted);
                effects.extend(next);
            }
            Inventory(watch, bytes) => {
                effects.extend(vault.inventory_notice(watch, &bytes));
                changed = !effects.is_empty();
            }
            InventoryOpened(watch) => {
                effects.extend(vault.inventory_opened(watch));
                changed = !effects.is_empty();
            }
            InventoryEnded(watch) => {
                effects.extend(vault.inventory_ended(watch));
                changed = false;
            }
            Write(id, kind, reply) => match kind {
                WriteKind::Start => effects.extend(vault.start_reply(id, reply.as_deref())),
                WriteKind::Operator | WriteKind::Remove | WriteKind::Mark | WriteKind::Move => {
                    if state
                        .row_feedback
                        .remove
                        .as_ref()
                        .is_some_and(|remove| remove.id == id)
                    {
                        state.row_feedback.remove = None;
                    }
                    effects.extend(vault.operator_reply(id, reply.as_deref()));
                }
                WriteKind::Complete => effects.extend(vault.complete_reply(id, reply.as_deref())),
                WriteKind::Cancel => effects.extend(vault.cancel_reply(id, reply.as_deref())),
                WriteKind::Create => effects.extend(vault.create_reply(id, reply.as_deref())),
                WriteKind::Resolve => effects.extend(vault.resolve_reply(id, reply.as_deref())),
            },
            Session(watch, reply) => {
                if let Ok(bytes) = &reply {
                    mail_answer = vault.mail_sign_in_reply(&watch, bytes);
                }
                effects.extend(vault.session_reply(&watch, reply.as_deref()));
                changed = false;
            }
            SessionEnded(watch) => {
                vault.session_watch_ended(&watch);
                changed = false;
            }
            Describe(..) | Home(..) => unreachable!("applied above"),
            CostStatus(..) | CostAllowance(..) | CostUnits(..) | CostSaved(..) => {
                unreachable!("cost replies are applied above")
            }
        }
        if vault.unrecognised() && state.add.take().is_some() {
            changed = true;
        }
        if vault.unrecognised() && state.create.take().is_some() {
            changed = true;
        }
        if vault.unrecognised() && state.setup.is_some() {
            super::add::setup::drop_setup(state);
            changed = true;
        }
        changed |= panel_focus(state) != before;
        changed |= flow_key::Face::of(&state.vault, &[]) != form;
        changed
    });
    if let Some((start, answer)) = mail_answer {
        super::mail::answered(s, start, answer);
    }
    if let Some(good) = list_answer {
        s.data
            .first_reads
            .answered(crate::source::first_reads::Place::Vault, good);
    }
    super::away::answered(s);
    cost::edit::follow_model_list(s);
    sync_panel(s, before, tx);
    flow_key::settle(s);
    let pane = s
        .shown_panes(tx.window_key())
        .into_iter()
        .find(|(_, component)| *component == alfonso_core::views::Component::SignIns)
        .map(|(pane, _)| pane);
    super::create::turn(s, pane, tx);
    // An answer the vault's state took for its own ended Add's sign-in.
    if let Some((key, account)) = &saved
        && s.panes.sign_ins.vault.panel().is_none()
    {
        super::after_save::saved(s, key, account.as_deref());
    }
    super::add::name_refused(s, tx);
    if let Some(id) = s.panes.sign_ins.vault.opened_row()
        && opened.as_deref() != Some(id)
        && !s.panes.sign_ins.vault.done_notes(id).is_empty()
        && let Some(at) = actions::opened(&s.panes.sign_ins)
        && let Some((pane, _)) = s
            .shown_panes(tx.window_key())
            .into_iter()
            .find(|(_, component)| *component == alfonso_core::views::Component::SignIns)
    {
        tx.scroll_into_view_in(super::viewport_key(pane), super::row_key(pane, &at));
        s.panes.sign_ins.picked = Some(at);
    }
    for effect in effects {
        actions::emit(s, Some(effect), tx);
    }
    if let Some(cost) = cost {
        cost.reconcile(s);
    }
    changed
}

pub(super) fn dispatch(s: &mut App, effect: Effect, _: &mut Tx) {
    let effect = match effect {
        // Another computer's vault is asked over that computer's own link.
        Effect::AtHome { to, call } => return super::at_home::run(s, to, call),
        effect => effect,
    };
    #[cfg(test)]
    {
        let route = &mut Shown::quiet(&mut s.panes.sign_ins).route;
        if route.test_cost.is_some() {
            let send = route.sender();
            route
                .test_cost
                .as_mut()
                .unwrap()
                .record_effect(effect, send);
            return;
        }
    }
    let Some((consumer, epoch)) = consumer(s) else {
        return;
    };
    let held = Shown::quiet(&mut s.panes.sign_ins);
    if Some(epoch) != held.route.epoch {
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let wake = live.poll_waker();
    let send = held
        .route
        .inbox
        .get_or_insert_with(mpsc::unbounded_channel)
        .0
        .clone();
    let report = move |arrival| {
        if send.send(arrival).is_ok() {
            wake();
        }
    };
    match effect {
        Effect::Read(read) => live.launch(async move {
            let reply = request(&consumer, epoch, WriteBody::Plain(read.request())).await;
            report(Arrival::Read(read, reply));
        }),
        Effect::Write { id, kind, body } => live.launch(async move {
            report(Arrival::Write(id, kind, {
                let options = match (&body, kind) {
                    (WriteBody::Plain((_, _, body)), WriteKind::Operator) => {
                        wire::connectors::operator_action_options(body)
                    }
                    _ => write_reply_options(kind),
                };
                request_with_reply_options(&consumer, epoch, body, options).await
            }));
        }),
        Effect::WatchInventory(watch) => {
            let (stop, closed) = oneshot::channel();
            held.route.inventory = Some(stop);
            live.launch(async move {
                let follow = async {
                    if !watch.after().is_zero() {
                        tokio::time::sleep(watch.after()).await;
                    }
                    let opened = || report(Arrival::InventoryOpened(watch));
                    stream(&consumer, epoch, watch.request(), opened, |bytes| {
                        report(Arrival::Inventory(watch, bytes));
                    })
                    .await
                };
                // The vault ends the stream when it starts again, on a
                // connection that stays as it is.
                tokio::select! {
                    _ = closed => {},
                    _ = follow => report(Arrival::InventoryEnded(watch)),
                }
            });
        }
        Effect::WatchSession(watch) => {
            let (stop, closed) = oneshot::channel();
            held.route.session = Some(stop);
            live.launch(async move {
                let request = watch.request();
                let follow = stream(
                    &consumer,
                    epoch,
                    request,
                    || {},
                    |bytes| {
                        report(Arrival::Session(watch.clone(), Ok(bytes)));
                    },
                );
                tokio::select! {
                    _ = closed => {},
                    result = follow => match result {
                        Ok(()) => report(Arrival::SessionEnded(watch)),
                        Err(error) => report(Arrival::Session(watch, Err(error))),
                    },
                }
            });
        }
        Effect::AtHome { .. } => unreachable!("it went over its own link above"),
        Effect::OpenPage(_) | Effect::CopyText(_) => {
            unreachable!("window effects stay in the window")
        }
    }
}

pub(super) fn launch_cost(
    s: &mut App,
    epoch: u64,
    body: Request,
    reply: impl FnOnce(Body) -> Arrival + Send + 'static,
) -> bool {
    #[cfg(test)]
    {
        let route = &mut Shown::quiet(&mut s.panes.sign_ins).route;
        if let Some(transport) = &route.test_cost {
            if transport.epoch != Some(epoch) {
                return false;
            }
            let send = route.sender();
            route
                .test_cost
                .as_mut()
                .unwrap()
                .record_request(body, reply, send);
            return true;
        }
    }
    let Some((consumer, current)) = consumer(s) else {
        return false;
    };
    if epoch != current {
        return false;
    }
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let send = Shown::quiet(&mut s.panes.sign_ins).route.sender();
    let wake = live.poll_waker();
    live.launch(async move {
        let body = request(&consumer, epoch, WriteBody::Plain(body)).await;
        if send.send(reply(body)).is_ok() {
            wake();
        }
    });
    true
}

pub(super) fn arm_cost_wake(s: &mut App, deadline: Instant) -> Option<oneshot::Sender<()>> {
    let (cancel, cancelled) = oneshot::channel();
    #[cfg(test)]
    if let Some(transport) = &mut Shown::quiet(&mut s.panes.sign_ins).route.test_cost {
        transport.record_wake(deadline, cancelled);
        return Some(cancel);
    }
    let live = s.live.as_ref()?;
    let wake = live.poll_waker();
    live.launch(async move {
        tokio::select! {
            biased;
            _ = cancelled => {},
            () = tokio::time::sleep_until(deadline.into()) => { wake(); }
        }
    });
    Some(cancel)
}

/// Whether a cost dialog's save could go now on the connection `epoch`.
pub(super) fn can_send_cost(s: &App, epoch: u64) -> bool {
    #[cfg(test)]
    if let Some(transport) = &Shown::peek(&s.panes.sign_ins).route.test_cost {
        return transport.epoch == Some(epoch);
    }
    s.live.is_some() && consumer(s).is_some_and(|(_, current)| current == epoch)
}

/// Sends the one request a cost dialog's save was admitted for, on the
/// connection `epoch` alone; the answer comes back through the place's
/// inbox. False when that connection is gone, and nothing was sent.
pub(super) fn send_cost_edit(s: &mut App, epoch: u64, ticket: Arc<DispatchTicket>) -> bool {
    #[cfg(test)]
    {
        let route = &mut Shown::quiet(&mut s.panes.sign_ins).route;
        if let Some(transport) = &route.test_cost {
            if transport.epoch != Some(epoch) {
                return false;
            }
            let send = route.sender();
            let request = ticket.request().clone();
            route.test_cost.as_mut().unwrap().record_save(
                request,
                move |body| Arrival::CostSaved(epoch, ticket, body),
                send,
            );
            return true;
        }
    }
    let Some((consumer, current)) = consumer(s) else {
        return false;
    };
    if epoch != current {
        return false;
    }
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let send = Shown::quiet(&mut s.panes.sign_ins).route.sender();
    let wake = live.poll_waker();
    live.launch(async move {
        let body = WriteBody::Plain(ticket.request().clone());
        let reply = request_with_reply_options(&consumer, epoch, body, cost_save_options()).await;
        if send.send(Arrival::CostSaved(epoch, ticket, reply)).is_ok() {
            wake();
        }
    });
    true
}

/// The vault may wait up to 290 seconds for this computer's check before it
/// answers a cost setting's save; waiting less could report a lost answer
/// while the check was still open.
fn cost_save_options() -> CallOptions {
    wire::operation_options(
        wire::Op::VaultOperator,
        CallOptions {
            timeout: std::time::Duration::from_secs(330),
            ..wire::call_options()
        },
        Some(true),
    )
}

#[test]
fn only_a_cost_save_waits_330_seconds_for_its_answer() {
    use std::time::Duration;

    assert_eq!(cost_save_options().timeout, Duration::from_secs(330));
    assert_eq!(wire::call_options().timeout, Duration::from_secs(20));
}

/// Sends an install card's `connect.describe` on the place's route.
pub(super) fn describe(s: &mut App, read: alfonso_core::connect::DescribeRead) {
    let id = read.id;
    ask(s, read.request, move |reply| Arrival::Describe(id, reply));
}

/// Asks this computer's vault who it is (`secret.home`) for `window`, as
/// read number `serial`.
pub(super) fn read_home(s: &mut App, window: WindowId, serial: u64) {
    #[cfg(test)]
    if let Some(stand_in) = &Shown::peek(&s.panes.sign_ins).route.stand_in {
        (stand_in.home)(window, serial);
        return;
    }
    let request = alfonso_core::wire::secrets::home_request();
    ask(s, request, move |reply| {
        Arrival::Home(window, serial, reply)
    });
}

/// Sends one read on the place's route; the answer comes back through the
/// same inbox as the place's own reads.
fn ask(s: &mut App, read: Request, arrival: impl FnOnce(Body) -> Arrival + Send + 'static) {
    let Some((consumer, epoch)) = consumer(s) else {
        return;
    };
    let held = Shown::quiet(&mut s.panes.sign_ins);
    if Some(epoch) != held.route.epoch {
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let wake = live.poll_waker();
    let send = held
        .route
        .inbox
        .get_or_insert_with(mpsc::unbounded_channel)
        .0
        .clone();
    live.launch(async move {
        let reply = request(&consumer, epoch, WriteBody::Plain(read)).await;
        if send.send(arrival(reply)).is_ok() {
            wake();
        }
    });
}

pub(super) async fn request(consumer: &SubcConsumer, epoch: u64, body: WriteBody) -> Body {
    request_with_reply_options(consumer, epoch, body, wire::call_options()).await
}

fn write_reply_options(kind: WriteKind) -> CallOptions {
    // The vault waits while the person confirms these with Touch ID, Windows
    // Hello or their password.
    if matches!(kind, WriteKind::Remove | WriteKind::Mark | WriteKind::Move) {
        wire::operation_options(wire::Op::VaultOperator, wire::call_options(), Some(true))
    } else {
        wire::call_options()
    }
}

#[test]
fn changes_the_vault_asks_about_wait_for_the_person_on_the_sign_ins_route() {
    use std::time::Duration;

    for kind in [WriteKind::Remove, WriteKind::Mark, WriteKind::Move] {
        assert_eq!(write_reply_options(kind).timeout, Duration::from_secs(300));
    }
    for kind in [
        WriteKind::Operator,
        WriteKind::Start,
        WriteKind::Complete,
        WriteKind::Cancel,
        WriteKind::Create,
    ] {
        assert_eq!(write_reply_options(kind).timeout, Duration::from_secs(20));
    }
}

pub(super) async fn request_with_reply_options(
    consumer: &SubcConsumer,
    epoch: u64,
    body: WriteBody,
    options: CallOptions,
) -> Body {
    same_epoch(consumer, epoch)?;
    match body {
        WriteBody::Plain((target, identity, body)) => {
            let route = consumer
                .open_route(target, identity, wire::call_options())
                .await?;
            same_epoch(consumer, epoch)?;
            consumer.request(&route, body, options).await
        }
        WriteBody::Secret((target, identity, body)) => {
            let route = consumer
                .open_route(target, identity, wire::call_options())
                .await?;
            same_epoch(consumer, epoch)?;
            // The one-shot transport takes an owned Vec, not a zeroizing buffer.
            // Its allocation cannot be guaranteed to be erased after sending.
            let send = consumer.request(&route, body.as_ref().to_vec(), options);
            drop(body);
            send.await
        }
        WriteBody::Key((target, identity, body)) => {
            let route = consumer
                .open_route(target, identity, wire::call_options())
                .await?;
            same_epoch(consumer, epoch)?;
            // As for a sign-in's key above: the transport's own copy can't be
            // erased, but this one is, as soon as the request is handed over.
            let send = consumer.request(&route, body.as_ref().to_vec(), options);
            drop(body);
            send.await
        }
    }
}

async fn stream(
    consumer: &SubcConsumer,
    epoch: u64,
    (target, identity, body): Request,
    opened: impl FnOnce(),
    mut arrival: impl FnMut(Vec<u8>),
) -> Result<(), CallError> {
    same_epoch(consumer, epoch)?;
    let route = consumer
        .open_route(target, identity, wire::call_options())
        .await?;
    same_epoch(consumer, epoch)?;
    let mut stream = consumer
        .subscribe_route(&route, body, SubscribeOptions::default())
        .await?;
    opened();
    while let Some(bytes) = stream.events().recv().await {
        arrival(bytes);
    }
    wire::ended(&mut stream).await
}

pub(super) fn same_epoch(consumer: &SubcConsumer, epoch: u64) -> Result<(), CallError> {
    if consumer.current_epoch() == epoch {
        Ok(())
    } else {
        Err(wire::withheld("the vault connection changed"))
    }
}
