//! The computer list, account area, and paired phones and apps.

use std::collections::{HashMap, HashSet};

use alfonso_core::computer_labels::Called;
use alfonso_core::panes::computers::{
    self as rules, Control, Detail, DeviceRow, Disclosure, Navigation, View,
    add_phone::{self as phone, Availability},
    desktop::{Gain, GainAction, Joining},
};
use alfonso_core::panes::computers::{actions as access, remote::Adding};
use alfonso_core::spoken;
use alfonso_core::wire::{
    computers::Candidate, phone_code::Purpose, remote_pairing::RemotePairing,
};
use rune::{Color, El, Icon, Key, KeyEvent, Mods, Tx, col, row};

use super::{
    Drawn, GUTTER,
    flows::{caption, line, viewport},
    notice,
    room_list::END,
};
use crate::state::{InWindow, Which, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{CONTROL_SMALL, QUESTION, RADIUS_PANEL, S2, S4, S6, S8, S10, S12};
use crate::{
    holder::pane_key,
    palette::Palette,
    state::App,
    ui::{REGULAR, SEMIBOLD, key_cap},
    views::Component,
};

/// Where a notice under a device's name begins: under the name itself.
const NOTICE_INSET: f32 = 42.;

mod actions;
mod approvals;
mod approvers;
#[cfg(test)]
pub(crate) use approvals::review_key;
pub(crate) mod approvals_scenes;
pub(crate) use approvals_scenes::SCENES as APPROVAL_SCENES;
pub(crate) use approvers::scenes::SCENES as APPROVER_LIST_SCENES;
pub(crate) mod desktop;
mod device_access;
mod hub;
pub(crate) mod hub_move;
pub(crate) mod identity;
mod introductions;
mod list;
mod local_card;
pub(crate) mod local_network;
pub(crate) mod main_computer;
mod missing;
pub(crate) mod one_step;
mod onward;
mod paired_controls;
mod pairing;
mod programs;
mod remote;
pub(crate) mod removal;
mod rename;
mod scenes;
pub(crate) mod shared_permissions;
mod sight;
pub(crate) mod start_anew;
mod unpair;
pub(crate) use account_only::scenes::SCENES as ACCOUNT_ONLY_SCENES;
pub(crate) use actions::{Access, poll};
pub(crate) use approvals::take_unshown;
pub(crate) use desktop::add_here_scenes::SCENES as ADD_HERE_SCENES;
pub(crate) use desktop::deletion_scenes::SCENES as DELETION_SCENES;
pub(crate) use device_access::scenes::SCENES as DEVICE_ACCESS_SCENES;
pub(crate) use hub::scenes::SCENES as HUB_SCENES;
pub(crate) use introductions::scenes::SCENES as INTRODUCTION_SCENES;
pub(crate) use local_network::scenes::SCENES as LOCAL_NETWORK_SCENES;
pub(crate) use onward::scenes::SCENES as ONWARD_SCENES;
pub(crate) use pairing::scenes::SCENES as PAIRING_SCENES;
pub(crate) use removal::scenes::SCENES as REMOVAL_SCENES;
pub(crate) use rename::scenes::SCENES as RENAME_SCENES;
pub(crate) use scenes::{Preview, Storyboard, preview, storyboard, unpaired_scene};
pub(crate) use unpair::scenes::SCENES as UNPAIR_SCENES;

#[cfg(test)]
tests_in! { computers: mod tests; }

pub(crate) mod account_only;
pub(crate) mod added;

/// What the Computers panes share in every window: an Add under way, its
/// match code's second press, and what the poll follows. Each pane's own
/// cursor, disclosure and removed-computer filter are each window's
/// ([`Views`]).
#[derive(Default)]
pub struct State {
    /// The Add under way, with the window and the pane it was started in:
    /// only that pane of that window shows it and takes its presses, so a
    /// match code shown in one window is never answered from another.
    adding: Option<(WindowId, u64, Adding)>,
    candidates_due: bool,
    match_armed: Option<f64>,
    last_share: Option<(String, String, String)>,
    last_permission: Option<(String, String)>,
    preview_hold: Option<(String, f32)>,
    linked: HashSet<String>,
    storyboard: Option<Storyboard>,
    access_visible: device_access::Visibility,
    approver_visits: approvers::Visits,
    access_story: Option<device_access::scenes::Story>,
    /// What each pane last drew of computers that introduce each other.
    introductions: introductions::Drawings,
    /// The one-step pairing card: where it is offered, and which one-step
    /// pairing (one request that pairs a device with several computers at
    /// once) the app is following.
    pub(crate) one_step: one_step::State,
    /// The computers paired from this app whose rows go on to what follows.
    pub(crate) onward: rules::onward::Ways,
    pub(crate) resume_sight: rules::main_computer::ResumeSight,
    resume_pairing_seen: u64,
    /// A pairing with another computer that takes this app along.
    pub(crate) together: crate::source::computer_pairing::together::Held,
    /// The field that renames this computer, and where it is open.
    rename: rename::Field,
    desktop: desktop::State,
    pub(crate) account: crate::source::desktop_account::Driver,
    /// Putting this computer into the account the app is in.
    pub(crate) add_here: crate::source::account_login::Driver,
    pub(crate) account_computers: crate::source::account_login::devices::Driver,
}

#[derive(Default)]
struct Pick {
    id: Option<String>,
    open: Option<String>,
    pair_again: Option<String>,
    approval_buttons: std::cell::RefCell<approvals::Buttons>,
    show_removed: bool,
    armed: Option<(String, f64)>,
    permission_ready: Option<String>,
    /// The question about unpairing a computer that added phones or apps
    /// here, while it is open.
    unpair: Option<unpair::Asking>,
    access: alfonso_core::panes::computers::device_access::Tree,
    /// Since when the open row's strip has offered what it does.
    offered: std::cell::RefCell<onward::Offered>,
    /// The command whose Copy reads "Copied": which showing of it, and until
    /// when, or until that strip changes.
    copied: Option<(String, Option<f64>)>,
    /// What the cards about a main computer stood for when they were last
    /// drawn, by the fingerprint each is about.
    main: std::cell::RefCell<std::collections::BTreeMap<String, main_computer::Offered>>,
    /// The person asked for all that a newly paired computer may do here.
    shows_all: bool,
    sight: sight::Sight,
    /// Show was pressed, so more than three lines about pairs stand in full.
    pairs_shown: bool,
}

/// Each Computers pane's cursor, disclosure, removed-computer filter and
/// readied Unpair in one window, kept in the window's `PaneViews`, so a
/// computer opened in one window stays closed in another.
#[derive(Default)]
pub struct Views {
    panes: HashMap<u64, Pick>,
}

impl Views {
    fn pick(&mut self, pane: u64, id: String) {
        let pick = self.panes.entry(pane).or_default();
        pick.id = Some(id);
        pick.armed = None;
    }

    fn open(&self, pane: u64) -> Option<&str> {
        self.panes.get(&pane)?.open.as_deref()
    }

    fn toggle_removed(&mut self, pane: u64) {
        let pick = self.panes.entry(pane).or_default();
        pick.show_removed = !pick.show_removed;
    }
}

impl State {
    fn adding_on(&self, window: WindowId, pane: u64) -> Option<&Adding> {
        self.adding
            .as_ref()
            .filter(|(at, owner, _)| *at == window && *owner == pane)
            .map(|(_, _, adding)| adding)
    }

    fn adding_open(&self, state: &RemotePairing) -> bool {
        self.adding
            .as_ref()
            .is_some_and(|(_, _, adding)| adding.open(state))
    }
}

/// The Add under way in pane `pane`, while the window `which` shows its
/// computer open there.
fn adding_visible(s: &App, which: impl Which, pane: u64) -> Option<&Adding> {
    let state = &s.panes.computers;
    state
        .adding_on(s.windows.id_of(which), pane)
        .filter(|adding| {
            if state
                .account
                .pairing
                .as_ref()
                .is_some_and(|pair| pair.here && pair.target == adding.target)
            {
                return false;
            }
            s.windows.get(which).panes.computers.open(pane) == Some(adding.target.as_str())
        })
}

fn local_name(s: &App) -> &str {
    let here = s.data.computers.names().here();
    here.map_or("this computer", Called::label)
}

/// What the page calls the computer with this pairing id.
fn called<'a>(s: &'a App, id: &str) -> &'a str {
    rules::called(&s.data.computers, id)
}

fn narrow(s: &App, pane: u64) -> bool {
    super::room(pane).is_some_and(|[w, _]| w <= 560.)
        || s.panes.computers.storyboard == Some(Storyboard::Narrow)
}

fn cursor(s: &App, which: impl Which, pane: u64) -> Option<&str> {
    let pick = s.windows.get(which).panes.computers.panes.get(&pane);
    rules::cursor(
        &s.data.computers,
        pick.and_then(|pick| pick.id.as_deref()),
        pick.is_some_and(|pick| pick.show_removed),
    )
}

fn cursor_computer(s: &App, which: impl Which, pane: u64) -> Option<&Candidate> {
    let id = cursor(s, which, pane)?;
    let held = s.windows.get(which).panes.computers.panes.get(&pane);
    let list = s.data.computers.read.as_ref()?.as_ref().ok()?;
    list.devices.iter().find(|c| {
        c.fingerprint == id && (c.state != "unavailable" || held.is_some_and(|p| p.show_removed))
    })
}

pub(crate) fn visible_open(s: &App, which: impl Which, pane: u64) -> Option<&str> {
    let pick = s.windows.get(which).panes.computers.panes.get(&pane)?;
    let id = pick.open.as_deref()?;
    (rules::shows_computer(&s.data.computers, pick.show_removed, id)
        || rules::picked_device(&s.data.computers, Some(id)).is_some())
    .then_some(id)
}

/// The bare pairing id of the row open in `pane` in the window `which`,
/// when that row offers Copy pairing id: this computer's or another computer's. A
/// phone's or an app's row has none.
fn open_pairing_id(s: &App, which: impl Which, pane: u64) -> Option<String> {
    let pick = s.windows.get(which).panes.computers.panes.get(&pane)?;
    let id = pick.open.as_deref()?;
    if removal::on_way(s, id) || !rules::shows_computer(&s.data.computers, pick.show_removed, id) {
        return None;
    }
    if id == rules::LOCAL_ROW {
        s.data.computers.inventory.as_ref()?.fingerprint.clone()
    } else {
        if let Some(computer) = pairing::computer(s, id)
            && rules::pairing::shows_offline_note(computer, &s.data.computer_pairing)
        {
            return None;
        }
        Some(id.to_owned())
    }
}

/// The keys the status bar names for `pane`: the copy key joins them while
/// the open row offers it, and renaming's keys while this
/// computer's row can be renamed or its field is open.
pub(crate) fn hints(s: &InWindow, pane: u64) -> alfonso_core::pane_keys::Hints {
    if let Some(hints) = rename::hints(s, pane) {
        hints
    } else if pairing::open_command(s, s.id(), pane).is_some() {
        rules::pairing::HINTS_WITH_COMMAND
    } else if open_pairing_id(s, s.id(), pane).is_some() {
        alfonso_core::pane_keys::COMPUTERS_WITH_ID
    } else {
        alfonso_core::pane_keys::COMPUTERS
    }
}

pub(crate) fn add_save_hint(
    s: &InWindow,
    pane: u64,
    keys: &mut Vec<alfonso_core::pane_keys::Hint>,
) {
    if device_access::offers_save(s, pane)
        && let Some(switch) = keys.iter().position(|(key, _)| *key == "Space")
    {
        keys.insert(switch + 1, alfonso_core::pane_keys::COMPUTERS_SAVE);
    }
}

/// Navigate to this computer's own row, where its approvals are set up.
pub(crate) fn open_here(s: &mut App, tx: &mut Tx) {
    open_on(s, rules::LOCAL_ROW, tx);
}

/// Navigate to the paired computer, not to the Set up action itself. The
/// person reviews its current status and presses that button separately.
pub(crate) fn open_on(s: &mut App, id: &str, tx: &mut Tx) {
    s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx);
    let which = s.windows.id_of(tx.window_key());
    let Some((pane, _)) = s
        .shown_panes(which)
        .into_iter()
        .find(|(_, kind)| *kind == Component::Computers)
    else {
        return;
    };
    open_row(s, which, pane, id);
    crate::ui::focus_when_shown(tx, pane_key(pane));
    tx.scroll_into_view_in(format!("computers-{pane}"), list::row_key(pane, id));
}

/// Computers paired with this computer whose rows can offer to pair the
/// app. A list that hasn't arrived or a link that merely went down can't
/// establish that the app is unpaired.
pub(crate) fn unpaired_with_app(s: &App) -> impl Iterator<Item = &str> {
    use alfonso_core::panes::computers::onward::App as Stands;
    s.data
        .computers
        .read
        .as_ref()
        .and_then(|list| list.as_ref().ok())
        .filter(|list| list.registry == "synced")
        .into_iter()
        .flat_map(|list| &list.devices)
        .filter(|row| row.state == "paired" && matches!(onward::stands(s, row), Stands::Ready))
        .map(|row| row.fingerprint.as_str())
}

/// Open the existing pairing controls without pressing any of them.
pub(crate) fn open_pair_again(s: &mut App, id: &str, tx: &mut Tx) {
    if !s.panes.computers.account.pairings_ended.contains(id) {
        return;
    }
    open_on(s, id, tx);
    let which = s.windows.id_of(tx.window_key());
    if let Some((pane, _)) = s
        .shown_panes(which)
        .into_iter()
        .find(|(_, kind)| *kind == Component::Computers)
    {
        s.windows
            .get_mut(which)
            .panes
            .computers
            .panes
            .entry(pane)
            .or_default()
            .pair_again = Some(id.to_owned());
    }
}

/// The place's pane, after a press on another page went to the place.
fn go_to_place(s: &mut App, tx: &mut Tx) -> Option<u64> {
    s.press_view(crate::views::COMPUTERS_PLACE, tx);
    s.shown_panes(tx.window_key())
        .into_iter()
        .find_map(|(pane, kind)| (kind == Component::Computers).then_some(pane))
}

/// Shows the place with the keyboard on its list.
pub(crate) fn open_list(s: &mut App, tx: &mut Tx) {
    if let Some(pane) = go_to_place(s, tx) {
        crate::ui::focus_when_shown(tx, pane_key(pane));
    }
}

/// Shows the place with the ways to sign in, for a press on "Sign in…"
/// elsewhere. That press only shows them; the person picks one here. Where an
/// earlier sign-in is under way or has failed, its own words and buttons stay,
/// with the keyboard on the one that goes on.
pub(crate) fn open_account(s: &mut App, tx: &mut Tx) {
    let Some(pane) = go_to_place(s, tx) else {
        return;
    };
    let (shown, focus) = if desktop::start_choosing(s, tx.window_key()) {
        (desktop::steps_key(pane), pane_key(pane))
    } else {
        let join = format!("computers-{pane}-desktop-join");
        (join.clone(), join)
    };
    tx.scroll_into_view_in(format!("computers-{pane}"), shown);
    crate::ui::focus_when_shown(tx, focus);
}

fn open_row(s: &mut App, which: impl Which, pane: u64, id: &str) {
    let which = s.windows.id_of(which);
    let own = &mut s.windows.get_mut(which).panes.computers;
    own.pick(pane, id.to_owned());
    disclose(s, which, pane, id, Disclosure::Open);
}

fn disclose(s: &mut App, which: impl Which, pane: u64, id: &str, action: Disclosure) {
    let was = visible_open(s, which, pane);
    let already = was == Some(id);
    let next = if action.opens(already) {
        Some(id)
    } else if already {
        None
    } else {
        was
    };
    if next != was {
        let next = next.map(str::to_owned);
        let pair_again = next
            .clone()
            .filter(|id| s.panes.computers.account.pairings_ended.contains(id));
        let window = s.windows.id_of(which);
        put_away(s, which, pane, next);
        if let Some(id) = pair_again
            && let Some(pick) = s
                .windows
                .get_mut(window)
                .panes
                .computers
                .panes
                .get_mut(&pane)
        {
            pick.pair_again = Some(id);
        }
    }
}

fn put_away(s: &mut App, which: impl Which, pane: u64, next: Option<String>) {
    let window = s.windows.id_of(which);
    crate::source::harness_programs::paired::close(s, window, pane);
    let paired = next
        .as_deref()
        .filter(|id| {
            !s.panes.computers.account.pairings_ended.contains(*id)
                && pairing::computer(s, id).is_some_and(|computer| computer.state == "paired")
        })
        .map(str::to_owned);
    let own = &s.windows.get(which).panes.computers;
    if let Some(was) = own.open(pane).map(str::to_owned) {
        if was == rules::LOCAL_ROW && next.as_deref() != Some(rules::LOCAL_ROW) {
            let window = s.windows.id_of(which);
            rename::put_away(s, window, pane);
        }
        crate::source::device_access::edit(&mut s.data, &was, |editor| {
            editor.disarm();
        });
        let here = s.windows.id_of(which);
        s.panes
            .computers
            .access_visible
            .borrow_mut()
            .retain(|(window, owner, id, _)| (*window, *owner) != (here, pane) || *id != was);
        // Closing the row of a pairing that has ended without pairing puts
        // its end away: the person has seen it, and the row then reads as
        // before. One that ended paired goes on when the row is opened again.
        if !rules::onward::ended_paired(&s.data.computer_pairing, &was)
            && s.data
                .computer_pairing
                .session
                .as_ref()
                .is_some_and(|session| session.fingerprint == was && session.step.ended())
            && next.as_deref() != Some(was.as_str())
        {
            s.data.computer_pairing.put_away();
        }
    }
    if let Some(adding) = s.panes.computers.adding_on(s.windows.id_of(which), pane)
        && next.as_deref() != Some(adding.target.as_str())
    {
        if adding.picking() {
            actions::close(s);
        } else if s.panes.computers.match_armed.is_some() {
            s.panes.computers.match_armed = None;
        }
    }
    let own = &mut s.windows.get_mut(which).panes.computers;
    let pick = own.panes.entry(pane).or_default();
    pick.open = next;
    pick.pair_again = None;
    pick.armed = None;
    pick.permission_ready = None;
    pick.unpair = None;
    pick.access = Default::default();
    pick.offered.borrow_mut().close();
    pick.shows_all = false;
    pick.sight.close_row();
    if let Some(id) = paired {
        crate::source::harness_programs::paired::open(s, window, pane, &id);
    }
    s.wake_for_poll();
}

fn toggle_removed(s: &mut App, which: impl Which, pane: u64) {
    s.windows
        .get_mut(which)
        .panes
        .computers
        .toggle_removed(pane);
    let open = s.windows.get(which).panes.computers.open(pane).is_some();
    if open && visible_open(s, which, pane).is_none() {
        put_away(s, which, pane, None);
    }
}

pub(super) fn opening_ready(s: &App) -> bool {
    let computers = &s.data.computers;
    // The account list decides which computer rows exist. The local inventory
    // supplies this computer's name and the rows' connection and trust state.
    computers.read.is_some()
        && (computers.inventory.is_some() || *s.data.computer_inventory_failed)
        && desktop::opening_ready(s)
        && crate::source::account_login::devices::opening_ready(s)
}

pub(super) fn approvals_answered(s: &App) -> bool {
    let approvals = &s.data.device_approvals;
    approvals.read.is_some() || approvals.failed.is_some()
}

/// Draws the Computers pane, independent of which Alfonso the window shows.
pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let held = &s.data.computers;
    let phone = phone_availability(s);
    let sign_in = phone == Availability::SignIn
        && (desktop::offers_sign_in(s) || s.panes.computers.storyboard.is_some());
    let reading = phone == Availability::Reading;
    let account_computers = &s.panes.computers.account_computers.rows;
    let (local, message, list) = match rules::view(held, Some(()), account_computers) {
        View::Notice(message) => {
            return Some(notice(s, pane, Component::Computers, message.words()));
        }
        View::Column {
            local,
            message,
            list,
            ..
        } => (
            local,
            message
                .filter(|message| {
                    !matches!(message, rules::Notice::Failed(_))
                        || s.data.start_anew.card().is_none()
                })
                .map(|message| message.while_joining(s.panes.computers.add_here.settling())),
            list,
        ),
    };
    let has_local = local.is_some();
    let p = &s.palette;
    let pick = s.window().panes.computers.panes.get(&pane);
    let removed = pick.is_some_and(|pick| pick.show_removed);
    let shown = rules::shown(held, removed);
    let shows_add = s.data.computer_add.shows_offer();
    let can_add = s.data.computer_add.offered();
    let width = if s.panes.computers.storyboard == Some(Storyboard::Narrow) {
        520.
    } else {
        rules::COLUMN
    };
    let mut content = col()
        .w_full()
        .max_w(width)
        .min_w(0.)
        .px(GUTTER)
        .pb(END)
        .gap(S8)
        .children(hub::cards(s, pane))
        .children(added::card(s))
        .children(shows_add.then(|| {
            heading("Computers", p)
                .child(rune::el().grow(1.).min_w(0.))
                .child(crate::ui::pressable(
                    crate::ui::action::button(
                        p,
                        alfonso_core::panes::computers::add_computer::OPEN,
                        crate::ui::action::Weight::Plain,
                        crate::ui::action::Size::Compact,
                        can_add,
                    )
                    .key(format!("computers-{pane}-add-computer")),
                    crate::dialog::add_computer::open,
                ))
        }))
        .children(list::rows(
            s,
            pane,
            local,
            shown,
            account_computers,
            list.and_then(|list| rules::removed_fold(list, removed)),
        ))
        .children(sign_in.then(|| phone_sign_in(s, pane)))
        .children(introductions::lines(s, pane))
        .children(
            message
                .filter(|message| {
                    phone != Availability::SignIn
                        && !reading
                        && !(has_local
                            && phone == Availability::Unknown
                            && matches!(
                                message,
                                rules::Notice::Reading | rules::Notice::WaitingForAccount
                            ))
                })
                .map(|message| computer_notice(message.words(), p)),
        )
        // The account list can arrive without another computer. Keep the
        // same room for its notice and help while awaiting that answer.
        .children(reading.then(|| {
            computer_notice(rules::Notice::Empty.words(), p)
                .opacity(0.)
                .inert()
                .a11y_hidden()
        }))
        .children(
            (shows_add || phone != Availability::SignIn && rules::in_account(held) || reading)
                .then(|| {
                    let help = missing::line_of(s, pane, shows_add);
                    if reading && !shows_add {
                        help.opacity(0.).inert().a11y_hidden()
                    } else {
                        help
                    }
                }),
        );
    let devices = held
        .inventory
        .as_ref()
        .map_or(&[][..], |i| i.devices.as_slice());
    let devices = rules::device_rows(devices, s.data.computers.names(), cursor(s, s.id(), pane));
    let add = phone == Availability::Add && crate::dialog::add_phone::offered(s);
    if devices.is_some() || add || reading {
        let caption = devices
            .as_ref()
            .map_or(rules::PHONES, |devices| devices.caption.as_str());
        let heading = heading(caption, p)
            .key(format!("computers-{pane}-phones"))
            .child(rune::el().grow(1.).min_w(0.))
            .children(add.then(|| add_phone(s, pane)))
            .children(reading.then(|| {
                let space = row().h(CONTROL_SMALL).min_w(0.).shrink().center_y();
                if devices.is_some() {
                    space.child(reading_phones(p))
                } else {
                    space
                }
            }));
        content = content.child(heading);
        content = content.child(match devices {
            Some(devices) => device_access::devices(s, pane, devices.rows),
            None => sheet(false, p).child(
                rune::text(if reading {
                    phone::READING_ACCOUNT
                } else {
                    phone::NONE
                })
                .font(QUESTION)
                .color(p.ink_3)
                .min_w(0.)
                .wrap(),
            ),
        });
    }
    content = content.children(removal::missing_ends(s, pane)).children(
        (!sign_in)
            .then(|| account_area(s, pane, list.map_or(&[], |list| &list.devices), has_local))
            .flatten(),
    );
    let scroll =
        sight::follow(s, s.id(), pane, viewport(pane, format!("computers-{pane}"))).child(content);
    Some(Drawn {
        body: col()
            .w_full()
            .grow(1.)
            .shrink()
            .min_w(0.)
            .min_h(0.)
            .child(scroll)
            .children(device_access::footer(s, pane, width)),
        count: None,
        bare: false,
        trailing: None,
        recessed: true,
        // The capped column starts at the left gutter, not in the centre.
        column: None,
    })
}

fn reading_phones(p: &Palette) -> El {
    rune::text(phone::READING_ACCOUNT)
        .font(QUESTION)
        .color(p.ink_3)
        .min_w(0.)
        .shrink()
        .truncate()
}

fn computer_notice(words: &str, p: &Palette) -> El {
    rune::text(words)
        .font(QUESTION)
        .color(p.ink_3)
        .pt(S4)
        .wrap()
}

fn phone_sign_in(s: &InWindow, pane: u64) -> El {
    gain_line(
        s,
        pane,
        Gain {
            title: phone::SIGN_IN_TITLE.into(),
            words: Some(phone::SIGN_IN_WORDS.into()),
            note: None,
            action: Some(GainAction::SignIn),
        },
        |_| {
            crate::ui::pressable(
                control(phone::SIGN_IN, &Control::Primary, Size::Form, &s.palette)
                    .key(format!("computers-{pane}-desktop-join")),
                open_account,
            )
        },
    )
}

fn phone_availability(s: &App) -> Availability {
    let availability = phone::availability(
        s.panes.computers.add_here.here(),
        rules::in_account(&s.data.computers),
    );
    if availability == Availability::Reading && matches!(s.data.computers.read, Some(Err(_))) {
        Availability::Unknown
    } else {
        availability
    }
}

pub(crate) fn phone_command(s: &App) -> Option<(Availability, &'static str)> {
    match phone_availability(s) {
        Availability::SignIn if desktop::offers_sign_in(s) => {
            Some((Availability::SignIn, phone::SIGN_IN_COMMAND))
        }
        Availability::Add if crate::dialog::add_phone::offered(s) => {
            Some((Availability::Add, phone::ADD_KEY.1))
        }
        _ => None,
    }
}

pub(crate) fn press_phone_command(s: &mut App, command: Availability, tx: &mut Tx) {
    if phone_command(s).map(|(action, _)| action) != Some(command) {
        return;
    }
    match command {
        Availability::SignIn => open_account(s, tx),
        Availability::Add => crate::dialog::add_phone::open(s, Purpose::Add, tx),
        _ => {}
    }
}

/// The phone at the cursor of `pane` that may prove itself again.
fn unproven_at(s: &App, which: impl Which, pane: u64) -> Option<String> {
    let device = rules::picked_device(&s.data.computers, cursor(s, which, pane))?;
    rules::add_phone::unproven(&device)
        .is_some_and(|unproven| unproven.again)
        .then_some(device.fingerprint)
}

/// Adds the keys of Add a phone… and Check this phone again… to the status
/// bar's list while they do something: their buttons name no key.
pub(crate) fn add_phone_hints(
    s: &InWindow,
    pane: Option<u64>,
    keys: &mut Vec<alfonso_core::pane_keys::Hint>,
) {
    let Some(pane) = pane.filter(|&pane| rename::hints(s, pane).is_none_or(types_nothing)) else {
        return;
    };
    let before = keys.iter().position(|(key, _)| *key == "e");
    let at = before.unwrap_or(keys.len());
    // Connected Devices' answers are read only once the cursor was moved or a
    // row is open, so that they don't build the status bar anew before.
    let pick = s.window().panes.computers.panes.get(&pane);
    let checks = pick
        .filter(|pick| pick.id.is_some() && crate::dialog::add_phone::offered(s))
        .and_then(|_| unproven_at(s, s.id(), pane))
        .map(|_| rules::add_phone::CHECK_KEY);
    // An open computer's row has its own `a`, which adds phones there.
    let own = visible_open(s, s.id(), pane).is_some_and(|open| {
        cursor_computer(s, s.id(), pane)
            .is_some_and(|computer| computer.fingerprint == open && computer.state == "paired")
    });
    let adds = (!own)
        .then(|| phone_command(s))
        .flatten()
        .map(|(_, label)| (phone::ADD_KEY.0, label));
    keys.splice(at..at, adds.into_iter().chain(checks));
}

/// Whether the keys `hints` names leave letters to the pane: while a name is
/// typed, they go into its field.
fn types_nothing(hints: alfonso_core::pane_keys::Hints) -> bool {
    hints == alfonso_core::pane_keys::COMPUTERS_RENAMEABLE
}

/// The keys of Add a phone… and Check this phone again…, which press their
/// buttons.
fn phone_key(s: &mut App, pane: u64, key: &str, tx: &mut Tx) -> bool {
    if key == phone::ADD_KEY.0
        && let Some((command, _)) = phone_command(s)
    {
        if !tx.key_repeat() {
            press_phone_command(s, command, tx);
        }
        return true;
    }
    let purpose = if key == phone::CHECK_KEY.0
        && crate::dialog::add_phone::offered(s)
        && let Some(phone) = unproven_at(s, tx.window_key(), pane)
    {
        Purpose::Check(phone)
    } else {
        return false;
    };
    if !tx.key_repeat() {
        crate::dialog::add_phone::open(s, purpose, tx);
    }
    true
}

/// Add a phone…, at the end of the phones' heading.
fn add_phone(s: &InWindow, pane: u64) -> El {
    crate::ui::pressable(
        action::button(
            &s.palette,
            rules::add_phone::OPEN,
            Weight::Plain,
            Size::Compact,
            true,
        )
        .key(format!("computers-{pane}-add-phone")),
        |s: &mut App, tx: &mut Tx| press_phone_command(s, Availability::Add, tx),
    )
}

fn heading(words: &str, p: &Palette) -> El {
    row()
        .w_full()
        .gap(S6)
        .pt(S10)
        .pb(S2)
        .center_y()
        .child(caption(words, p))
}

fn sheet(picked: bool, p: &Palette) -> El {
    let border = if picked { p.picked_rule } else { p.rule };
    col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .px(14.)
        .py(S12)
        .radius(RADIUS_PANEL)
        .fill(p.sheet)
        .border(1., border)
        .border_layout()
}

fn other_names<'a>(s: &'a App, list: &[Candidate]) -> Vec<&'a str> {
    list.iter()
        .filter(|c| c.state != "unavailable")
        .map(|c| called(s, &c.fingerprint))
        .collect()
}

fn account_area(s: &InWindow, pane: u64, list: &[Candidate], has_local: bool) -> Option<El> {
    use rules::desktop as account;
    let not_joined = Joining::NotJoined { ended: None };
    if let Some(scene) = s.panes.computers.storyboard {
        if scene == Storyboard::Joined {
            return Some(member_line(
                s,
                account::MEMBER,
                crate::ui::action::compact(s, &account::LEAVE.label, None, true, |_, _| {}),
            ));
        }
        let gain = account::gain(
            &not_joined,
            local_name(s),
            false,
            &other_names(s, list),
            &[],
            &[],
            &s.data.computers,
        )
        .unwrap();
        return Some(gain_line(s, pane, gain, |action| {
            control(
                action.label(&s.data.computers),
                &Control::Primary,
                Size::Form,
                &s.palette,
            )
        }));
    }
    desktop::area(s, pane, list).or_else(|| {
        // Until even this computer's row is known, describe the view without
        // offering to sign in on the strength of a read that hasn't answered.
        if has_local {
            return None;
        }
        let gain = account::gain(
            &not_joined,
            local_name(s),
            false,
            &other_names(s, list),
            &[],
            &[],
            &s.data.computers,
        )?;
        Some(gain_line(
            s,
            pane,
            Gain {
                words: None,
                action: None,
                ..gain
            },
            |_| unreachable!(),
        ))
    })
}

fn gain_line(s: &App, pane: u64, gain: Gain<'_>, button: impl FnOnce(GainAction<'_>) -> El) -> El {
    let p = &s.palette;
    let words = col()
        .min_w(0.)
        .shrink()
        .gap(S2)
        .child(line(gain.title, 12.5, SEMIBOLD, p.ink).wrap_anywhere())
        .children(
            [
                (gain.words, p.ink_2),
                (gain.note.map(str::to_owned), p.ink_3),
            ]
            .into_iter()
            .filter_map(|(words, ink)| Some(line(words?, 12., REGULAR, ink).wrap_anywhere())),
        );
    let area = sheet(false, p).gap(0.);
    let button = gain.action.map(button);
    if narrow(s, pane) {
        area.child(
            col()
                .min_w(0.)
                .items_start()
                .gap(S10)
                .child(words)
                .children(button),
        )
    } else {
        area.child(
            row()
                .min_w(0.)
                .center_y()
                .gap(S12)
                .child(words.grow(1.))
                .children(button),
        )
    }
}

fn member_line(s: &App, words: &str, button: El) -> El {
    row()
        .min_w(0.)
        .center_y()
        .gap(S12)
        .child(
            line(words, 12., REGULAR, s.palette.ink_3)
                .min_w(0.)
                .shrink()
                .grow(1.)
                .wrap_anywhere(),
        )
        .child(button)
}

fn computer_detail(
    s: &InWindow,
    pane: u64,
    id: &str,
    name: &str,
    mut detail: Detail,
    narrow: bool,
    approval_room: Option<f32>,
) -> El {
    let p = &s.palette;
    let changes = access::computer_changes(&s.data.computers, id);
    let armed = s
        .window()
        .panes
        .computers
        .panes
        .get(&pane)
        .and_then(|p| p.armed.as_ref())
        .is_some_and(|(armed, _)| armed == id);
    let question = unpair::question(s, s.id(), pane).filter(|question| question.computer == id);
    // While the computer is being removed from the account, nothing else on
    // its row can be pressed.
    let off = removal::on_way(s, id);
    let paired = !detail.buttons.is_empty();
    let buttons: Vec<_> = std::mem::take(&mut detail.buttons)
        .into_iter()
        .filter_map(|button| {
            let cap = button.cap;
            let drawn = match button.action {
                rules::RowAction::Add if !s.panes.computers.adding_open(&s.data.remote_pairing) => {
                    let id = id.to_owned();
                    let key = paired_controls::add_key(pane, &id);
                    let enabled = button.enabled && !off;
                    press_if(
                        enabled,
                        control_if(button.label, &Control::Plain, Size::Compact, enabled, p)
                            .key(key),
                        move |s: &mut App, tx: &mut Tx| {
                            actions::start(s, pane, &id, tx);
                            crate::ui::focus(tx, pane_key(pane));
                        },
                    )
                }
                // The question stands in its place, below.
                rules::RowAction::Unpair if question.is_some() => return None,
                rules::RowAction::Unpair => {
                    let id = id.to_owned();
                    let enabled = button.enabled && !changes.unpair_waits && !off;
                    let armed = armed && enabled;
                    let label = access::unpair_label(&button.label, armed, changes.unpairing);
                    let face = if armed {
                        action::button(p, label, Weight::Primary, Size::Compact, true).fill(p.ink)
                    } else {
                        action::button(p, label, Weight::Plain, Size::Compact, enabled)
                    }
                    .min_w(0.)
                    .shrink()
                    .focus_on_press()
                    .press_on_return();
                    let face = if !armed && !changes.unpairing {
                        face.label(format!("Unpair {name}"))
                    } else {
                        face
                    };
                    press_if(
                        enabled,
                        face.key(unpair::computer_key(pane, &id)),
                        move |s: &mut App, tx: &mut Tx| actions::unpair(s, pane, &id, tx),
                    )
                }
                _ => return None,
            };
            Some(removal::with_cap(drawn, cap, p))
        })
        .collect();
    let permissions = paired_controls::draw(s, pane, id, &mut detail, off);
    col()
        .min_w(0.)
        .gap(S8)
        .children(paired.then(|| programs::draw(s, pane, id, name)).flatten())
        .children((!paired).then(|| list::fact(rules::CONNECTION, detail.connection, false, p)))
        .children(
            detail
                .heard
                .map(|heard| line(heard, 11.5, REGULAR, p.ink_3).wrap()),
        )
        .children(
            detail
                .version
                .map(|version| list::fact(rules::VERSION, version, false, p)),
        )
        .children((!paired).then(|| {
            list::pairing_id(
                s,
                list::copy_key(pane, id),
                detail.pairing_id,
                id.to_owned(),
                true,
            )
        }))
        .children(introductions::paired_through(s, id))
        .children(permissions)
        .children(
            (!buttons.is_empty())
                .then(|| row().gap(S8).min_w(0.).shrink().pt(S4).children(buttons)),
        )
        // A computer that added nothing here has no question behind Unpair,
        // only its second press, so its lines stand under that.
        .children(
            (armed && !off)
                .then(|| rules::unpair::main_computer(&s.data.computers, id))
                .flatten()
                .map(|words| pairing::strip_words(words, p.ink_2)),
        )
        .children(
            (armed && !off)
                .then(|| removal::from_unpair(s, pane, id))
                .flatten(),
        )
        .children(match question.filter(|_| !off) {
            Some(question) => Some(unpair::block(s, pane, question, &changes, narrow)),
            None => changes
                .unpair_failure
                .map(|reason| line(reason, 11.5, REGULAR, p.write_failure(reason)).wrap()),
        })
        .children(
            (!off)
                .then(|| approvals::section(s, pane, id, name, approval_room))
                .flatten(),
        )
}

fn access_feedback(status: access::AccessStatus, p: &Palette) -> Option<El> {
    match status {
        access::AccessStatus::Changing => {
            Some(line(access::SYSTEM_PROMPT, 11.5, REGULAR, p.ink_3).wrap())
        }
        access::AccessStatus::Failed(reason) => {
            let ink = p.write_failure(&reason);
            Some(line(reason, 11.5, REGULAR, ink).wrap())
        }
        access::AccessStatus::Ready => None,
    }
}

/// Under a phone's name: why this computer doesn't confirm it, and the button
/// that lets it try again.
fn unproven(
    s: &InWindow,
    pane: u64,
    id: &str,
    name: &str,
    unproven: &rules::add_phone::Unproven,
) -> El {
    let p = &s.palette;
    let check = Purpose::Check(id.to_owned());
    let again = (unproven.again && crate::dialog::add_phone::offered(s)).then(|| {
        row().child(crate::ui::pressable(
            action::button(
                p,
                rules::add_phone::CHECK_AGAIN,
                Weight::Plain,
                Size::Compact,
                true,
            )
            .key(format!("computers-{pane}-check-phone-{id}"))
            .label(spoken::about(
                rules::add_phone::CHECK_AGAIN,
                name,
                sentences::Language::English,
            )),
            move |s: &mut App, tx: &mut Tx| {
                crate::dialog::add_phone::open(s, check.clone(), tx);
            },
        ))
    });
    col()
        .min_w(0.)
        .pl(NOTICE_INSET)
        .pr(S12)
        .pb(S10)
        .gap(S8)
        .child(
            rune::text(unproven.words.clone())
                .font(QUESTION)
                .color(p.ink_2)
                .min_w(0.)
                .wrap(),
        )
        .children(again)
}

fn device_vault(s: &InWindow, pane: u64, device: DeviceRow) -> Option<El> {
    let p = &s.palette;
    let target = Access::Vault(device.fingerprint.clone());
    let status = access::vault_status(&s.data.remote_pairing, &device.fingerprint);
    device.vault.map(|vault| {
        col()
            .min_w(0.)
            .pl(NOTICE_INSET)
            .pr(S12)
            .pb(S10)
            .gap(S8)
            .child(
                rune::text(vault.words)
                    .font(QUESTION)
                    .color(p.ink_2)
                    .min_w(0.)
                    .wrap(),
            )
            .child(
                row()
                    .gap(S8)
                    .center_y()
                    .min_w(0.)
                    .shrink()
                    .child(if matches!(status, access::AccessStatus::Changing) {
                        line(access::ALLOWING, 11.5, REGULAR, p.ink_2)
                    } else {
                        let words = remote::hold_words(s, vault.action, &target);
                        remote::hold_control(s, pane, vault.action, target).label(spoken::about(
                            words,
                            &device.spoken_name,
                            sentences::Language::English,
                        ))
                    })
                    .children(
                        vault
                            .key
                            .filter(|_| !matches!(status, access::AccessStatus::Changing))
                            .map(|key| key_cap(key, p)),
                    ),
            )
            .children(access_feedback(status, p))
    })
}

/// `control` with its press, or without one while it is drawn disabled.
fn press_if(enabled: bool, control: El, press: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    if enabled {
        control.on_press(press)
    } else {
        control
    }
}

fn control(label: impl Into<String>, look: &Control, size: Size, p: &Palette) -> El {
    control_if(label, look, size, true, p)
}

/// The weight of the shared flat command a sharing control's look asks for.
fn weight(look: &Control) -> Weight {
    match look {
        Control::Primary => Weight::Primary,
        Control::Plain | Control::Hold => Weight::Plain,
    }
}

/// A labelled command in the app's shared flat face, at the height its
/// place takes, drawn dimmed while `enabled` is false. A hold keeps its own
/// face, drawn by the caller.
fn control_if(
    label: impl Into<String>,
    look: &Control,
    size: Size,
    enabled: bool,
    p: &Palette,
) -> El {
    let label = label.into();
    if matches!(look, Control::Hold) {
        return control_face(label, look, p, None);
    }
    // The shared command leaves a click's focus where it was. Here a click
    // focuses the control, as the pane's keys expect: a key pressed next
    // goes to the control just clicked.
    in_pane(action::button(p, &label, weight(look), size, enabled).focus_on_press())
}

/// A command with its glyph before its words, such as Copy's.
fn control_with_glyph(
    label: impl Into<String>,
    look: &Control,
    size: Size,
    glyph: &'static Icon,
    p: &Palette,
) -> El {
    let label = label.into();
    let face = action::draw(
        p,
        &label,
        weight(look),
        size,
        Some(glyph),
        crate::ui::scale::ACTION_MAX_WIDTH,
    )
    .0;
    in_pane(face.focusable(true))
}

/// What every command in this pane adds to its face: its words may give way
/// when the pane is narrow, and the pane's cursor stands in for a focus
/// ring. It carries no press of its own. An enabled command takes clicks and
/// Space because it is focusable, and a disabled one passes a click on to
/// the pane, which then holds the keyboard.
fn in_pane(control: El) -> El {
    control.no_focus_ring().min_w(0.).shrink()
}

/// A sign-in way's choice, which keeps its own face and its mark.
fn control_with_mark(
    label: impl Into<String>,
    look: &Control,
    p: &Palette,
    mark: Option<El>,
) -> El {
    let button = control_face(label.into(), look, p, mark);
    if matches!(look, Control::Plain) {
        button.border(1., p.control_rule).border_layout()
    } else {
        button
    }
}

fn control_face(label: String, look: &Control, p: &Palette, mark: Option<El>) -> El {
    let (fill, ink, height, radius, size) = match look {
        Control::Plain => (Color::TRANSPARENT, p.ink, 28., 8., 12.5),
        Control::Primary => (p.main_fill, p.main_ink, 28., 8., 12.5),
        Control::Hold => (p.ink, p.sheet, 26., 7., 12.),
    };
    // A press stops at this button, never picking the card behind it or
    // starting a pairing, an access change, or a hold.
    let gap = if mark.is_some() { 6. } else { 0. };
    row()
        .role("button")
        .label(&label)
        .min_w(0.)
        .shrink()
        .focusable(true)
        .no_focus_ring()
        .h(height)
        .px(S12)
        .gap(gap)
        .center()
        .radius(radius)
        .fill(fill)
        .on_press(|_: &mut App| {})
        .children(mark)
        .child(
            line(label, size, SEMIBOLD, ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

/// Tab reaches the controls in the list and then the foot, before it goes on
/// to the next pane.
pub(crate) fn tab_key(s: &App, pane: u64, back: bool, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let approvers = approvers::controls(s, window, pane);
    let mut controls: Vec<_> = approvers.iter().map(|(key, _)| key.clone()).collect();
    controls.extend(paired_controls::tab_stops(s, window, pane));
    controls.extend(unpair::controls(s, window, pane));
    controls.extend(introductions::controls(s, window, pane));
    controls.extend(
        s.panes
            .computers
            .account_computers
            .rows
            .iter()
            .map(|one| account_only::button_key(pane, one)),
    );
    if phone_availability(s) == Availability::Add && crate::dialog::add_phone::offered(s) {
        controls.push(format!("computers-{pane}-add-phone"));
    }
    if phone_availability(s) == Availability::SignIn && desktop::offers_sign_in(s) {
        controls.push(format!("computers-{pane}-desktop-join"));
    }
    controls.extend(desktop::controls(s, pane));
    let in_list = controls.len();
    device_access::foot_controls(&InWindow::new(s, window), pane, &mut controls);
    let at = controls
        .iter()
        .position(|key| tx.focused() == Some(key.as_str()));
    let next = match at {
        Some(at) if back => at.checked_sub(1),
        Some(at) => Some(at + 1),
        None => (!back && tx.focused() == Some(pane_key(pane).as_str())).then_some(0),
    };
    let Some((at, key)) = next.and_then(|at| controls.get(at).map(|key| (at, key))) else {
        return false;
    };
    if let Some((_, row)) = approvers.get(at) {
        tx.scroll_into_view_in(format!("computers-{pane}"), row.clone());
        crate::ui::focus_when_shown(tx, key.clone());
        return true;
    }
    if let Some(one) = s
        .panes
        .computers
        .account_computers
        .rows
        .iter()
        .find(|one| account_only::button_key(pane, one) == *key)
    {
        tx.scroll_into_view_in(
            format!("computers-{pane}"),
            list::row_key(pane, &account_only::row_id(one)),
        );
        crate::ui::focus_when_shown(tx, key.clone());
        return true;
    }
    crate::ui::focus(tx, key.clone());
    if at < in_list {
        tx.scroll_into_view_in(format!("computers-{pane}"), key.clone());
    }
    true
}

/// Moves the cursor or handles a computer or device control's pane key.
pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    if ev.key == Key::ContextMenu
        && let Some(id) = cursor_computer(s, tx.window_key(), pane)
            .filter(|computer| computer.state == "paired")
            .map(|computer| computer.fingerprint.to_owned())
    {
        return list::pairing_menu(s, pane, &id, None, tx);
    }
    let key = match &ev.key {
        Key::Down => "down",
        Key::Up => "up",
        Key::Left => "left",
        Key::Right => "right",
        Key::Home => "home",
        Key::End => "end",
        Key::Enter => "enter",
        Key::Escape => "escape",
        Key::Text(letter) => letter.as_str(),
        _ => return false,
    };
    if key == "enter" && account_only::enter(s, pane, tx) {
        return true;
    }
    if removal::key(s, pane, key, tx) || onward::key(s, pane, key, tx) {
        return true;
    }
    if one_step::key(s, pane, key, tx) || device_access::key(s, pane, key, tx) {
        return true;
    }
    if desktop::key(s, pane, key, tx) {
        return true;
    }
    if rename::key(s, pane, key, tx) {
        return true;
    }
    let window = s.windows.id_of(tx.window_key());
    if key == "escape" && paired_controls::clear_ready(s, pane, tx) {
        return true;
    }
    if key == "escape" && unpair::question(s, window, pane).is_some() {
        if !tx.key_repeat() {
            unpair::close(s, pane, tx);
        }
        return true;
    }
    // Enter on a card's stop presses its button, as a click does.
    if key == "enter"
        && let Some(stop) = cursor(s, window, pane).map(str::to_owned)
        && (start_anew::press_stop(s, pane, &stop, tx)
            || shared_permissions::press_stop(s, pane, &stop, tx)
            || identity::press_stop(s, pane, &stop, tx)
            || hub_move::press_stop(s, pane, &stop, tx)
            || main_computer::press_stop(s, pane, &stop, tx))
    {
        return true;
    }
    if key == "enter"
        && cursor(s, window, pane) == Some(rules::hub::PAIR_STOP)
        && hub::stop(s).is_some()
    {
        hub::press(s, pane, tx);
        return true;
    }
    if local_network::key(s, key, tx) || introductions::key(s, pane, key, tx) {
        return true;
    }
    if key == rules::pairing::COPY_COMMAND_KEY
        && let Some((place, command)) = pairing::open_command(s, window, pane)
    {
        if !tx.key_repeat() {
            pairing::copy(s, pane, command, place, None, tx);
        }
        return true;
    }
    if key == rules::COPY_ID_KEY
        && let Some(id) = open_pairing_id(s, window, pane)
    {
        if !tx.key_repeat() {
            crate::panes::document::copy_text(s, id, tx);
        }
        return true;
    }
    if key == "enter" && adding_visible(s, window, pane).is_some() {
        return actions::key(s, pane, key, tx);
    }
    if pairing::key(s, pane, key, tx) {
        return true;
    }
    match rules::navigation(key) {
        Some(Navigation::ToggleRemoved) => toggle_removed(s, window, pane),
        Some(Navigation::Disclosure(disclosure)) => {
            let held = s.windows.get(window).panes.computers.panes.get(&pane);
            let removed = held.is_some_and(|p| p.show_removed);
            let id = cursor(s, window, pane);
            let Some(id) = id
                .filter(|id| {
                    rules::shows_computer(&s.data.computers, removed, id)
                        || rules::picked_device(&s.data.computers, Some(id)).is_some()
                })
                .map(str::to_owned)
            else {
                return false;
            };
            if !tx.key_repeat() {
                disclose(s, window, pane, &id, disclosure);
            }
        }
        Some(Navigation::Step(by)) => {
            if adding_visible(s, window, pane).is_some_and(Adding::picking)
                && let Some((_, _, adding)) = &mut s.panes.computers.adding
                && adding.move_pick(by, &s.data.remote_pairing)
            {
                return true;
            }
            let pick = s.windows.get(window).panes.computers.panes.get(&pane);
            if let Some(id) = rules::step(
                &s.data.computers,
                pick.is_some_and(|p| p.show_removed),
                &hub::stops(s, window, pane),
                pick.and_then(|p| p.id.as_deref()),
                by,
            ) {
                let target = if id == rules::hub::PAIR_STOP {
                    hub::pair_key(pane)
                } else if let Some(key) = start_anew::stop_key(pane, &id)
                    .or_else(|| shared_permissions::stop_key(pane, &id))
                    .or_else(|| identity::stop_key(pane, &id))
                    .or_else(|| hub_move::stop_key(pane, &id))
                    .or_else(|| main_computer::stop_key(pane, &id))
                {
                    key
                } else if rules::shows_computer(
                    &s.data.computers,
                    pick.is_some_and(|p| p.show_removed),
                    &id,
                ) {
                    list::row_key(pane, &id)
                } else {
                    format!("computers-{pane}-device-{id}")
                };
                if cursor(s, window, pane) != Some(&id) {
                    s.windows.get_mut(window).panes.computers.pick(pane, id);
                }
                tx.scroll_into_view_in(format!("computers-{pane}"), target);
            }
        }
        None => return actions::key(s, pane, key, tx) || phone_key(s, pane, key, tx),
    }
    true
}
