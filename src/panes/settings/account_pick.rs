//! "Add an account": the sheet a preferred account order on the Routing page
//! opens to add one of the accounts Routing lists. Which accounts there are
//! comes from the window's own read of Routing's list
//! (`source::settings_reads::accounts`); how each is named, and which
//! changes the order takes, are core's (`routing::accounts`,
//! `routing::order_edit`).
//!
//! Opening the sheet, searching, moving between accounts, picking one,
//! Cancel, Escape and a press outside change no setting. Only the sheet's
//! own Add account changes the draft, once: it appends the exact id picked,
//! and only while that account is still in the window's latest good read,
//! still shown by the search, still not on the order, and while the page,
//! the draft, the order, the connection and the routing provider are all
//! as they were drawn.

use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::panes::model_dialog::provider_mark;
use alfonso_core::panes::settings::editing::{Draft, ListEdit, Target};
use alfonso_core::panes::settings::routing::accounts::{self, Position};
use alfonso_core::panes::settings::routing::{self as rules, OrderRule, OrderView, Stored};
use alfonso_core::panes::settings::{Page, words};
use alfonso_core::wire::settings::DraftKey;
use rune::{
    Color, Cursor, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, TextEdit, Tx, col, row, text,
    text_input,
};
use serde_json::Value;

use super::{act, editable, fields, routing, views};
use crate::dialog::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::shown::Shown;
use crate::source::settings_reads::Driver;
use crate::source::settings_reads::accounts::Inventory;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, LABEL, RADIUS_CARD, RADIUS_CONTROL, S6, S8, S10, S12, SETTINGS_ROW_TITLE, TEXT,
};

/// The sheet's width.
const WIDTH: f32 = 515.;
/// The room at the sheet's sides before the search and the accounts.
const INSET: f32 = 20.;
/// The search field's height, and the room above and below it.
const SEARCH_HEIGHT: f32 = 35.;
const SEARCH_ABOVE: f32 = 14.;
const SEARCH_BELOW: f32 = 6.;
/// An account's usual height; a long name or id wraps and makes it taller.
const ROW: f32 = 53.;
/// A provider's mark beside an account.
const MARK: f32 = 20.;
/// The most the list of accounts takes before it scrolls; a short window
/// gives it less, so the foot stays in sight.
const LIST_MOST: f32 = 330.;
/// The least room the list keeps, about one account.
const LIST_LEAST: f32 = 60.;
/// The room the sheet's head, foot, search and the window's margins take
/// around the list, which a short window leaves the list less of.
const AROUND_LIST: f32 = 49. + 64. + SEARCH_ABOVE + SEARCH_HEIGHT + SEARCH_BELOW + 2. * 16. + 12.;

/// The line under the list that says why nothing can be added now.
pub(crate) const LOCKED: &str = "account-pick-locked";
const LOCKED_LINE: f32 = 40.;

/// The sheet's title, and its button that adds the account picked.
pub(crate) const TITLE: &str = "Add an account";
pub(crate) const ADD_ACCOUNT: &str = "Add account";
/// The page's button that opens the sheet.
pub(crate) const OPEN: &str = "Add account\u{2026}";
const CANCEL_WORDS: &str = "Cancel";
const SEARCH_WORDS: &str = "Search accounts or providers";
/// What the list says while a read is out, once a read failed or was
/// refused, when Routing lists no account, and when the search finds none.
pub(crate) const LOADING: &str = "Loading accounts\u{2026}";
pub(crate) const FAILED: &str = "Couldn't load accounts";
pub(crate) const TRY_AGAIN: &str = "Try again";
pub(crate) const NONE_TO_ADD: &str = "No accounts to add";
pub(crate) const NO_MATCH: &str = "No accounts match";
/// The status of an account the order already holds; it wins over
/// [`accounts::UNAVAILABLE`].
pub(crate) const ALREADY_LISTED: &str = "Already listed";
/// What a screen reader calls the list of accounts.
const ACCOUNTS: &str = "Accounts";

pub(crate) const SEARCH: &str = "account-pick-search";
pub(crate) const LIST: &str = "account-pick-list";
const ROWS: &str = "account-pick-rows";
pub(crate) const STATUS: &str = "account-pick-status";
pub(crate) const RETRY: &str = "account-pick-retry";
pub(crate) const CANCEL: &str = "account-pick-cancel";
pub(crate) const ADD: &str = "account-pick-add";

/// The element key of the account `id` in the list, which stays with that
/// exact id whatever the list around it.
pub(crate) fn row_key(id: &str) -> String {
    format!("account-pick-{}", exact(id))
}

/// Part of an element's key that stands for `id` exactly: letters, digits,
/// `.`, `_` and `-` as they are, every other byte as `%` and two hex
/// digits, so two different ids never give the same key.
fn exact(id: &str) -> String {
    use std::fmt::Write as _;
    let mut part = String::with_capacity(id.len());
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-') {
            part.push(char::from(byte));
        } else {
            let _ = write!(part, "%{byte:02X}");
        }
    }
    part
}

/// Numbers each opening, so a press left from an earlier sheet never acts
/// in a later one.
static OPENINGS: AtomicU64 = AtomicU64::new(0);

/// The sheet open over one window, for one order of one draft.
pub struct Opened {
    /// The page's Add account…, which takes the keyboard back when the
    /// sheet closes by Cancel, Escape or a press outside.
    pub(crate) return_focus: String,
    key: DraftKey,
    path: String,
    opening: u64,
    edit: TextEdit,
    /// The account picked and the read whose reply listed it. A pick holds
    /// only against that read: a later read, or none, leaves nothing
    /// picked.
    picked: Option<Pick>,
    /// How many times the pick or the search changed since the sheet
    /// opened. Add account is drawn for one revision and acts in no other,
    /// even one that reads alike again.
    revision: u64,
}

impl Opened {
    pub(crate) fn holds_changes(&self) -> bool {
        self.picked.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pick {
    request: u64,
    account: String,
}

/// What a press on an account order's controls was drawn over: the order's
/// setting in its draft, as [`Target`] records it, the routing provider
/// and the connection then, and the order and the draft as they read. A
/// press acts only while every one of these still holds, so a press left
/// over from before any of them changed, even one changed back, does
/// nothing.
#[derive(Clone)]
pub(super) struct Drawn {
    pub(super) target: Target,
    /// The version of the module catalog: any change of which module
    /// provides routing, even one changed back, retires the press.
    names: u64,
    epoch: Option<u64>,
    pub(super) view: OrderView,
    draft: Option<Draft>,
}

impl Drawn {
    /// The order at `path` in `key`'s draft as it reads now.
    pub(super) fn now(s: &App, key: &DraftKey, path: &str) -> Option<Self> {
        Some(Self {
            target: fields::target(s, key, path),
            names: Shown::version(&s.data.module_names),
            epoch: s.data.sign_ins_transport_epoch,
            view: routing::order_view(s, key, path)?,
            draft: s.data.settings.drafts.get(key).cloned(),
        })
    }

    /// Whether everything the press was drawn over still holds, and the
    /// order is still edited with Routing's accounts.
    fn holds(&self, s: &App) -> bool {
        let key = &self.target.key;
        let path = &self.target.path;
        self.names == Shown::version(&s.data.module_names)
            && self.epoch == s.data.sign_ins_transport_epoch
            && !s.data.module_names.relisting()
            && routing::order_rule(s, key, path) == OrderRule::Picker
            && routing::order_view(s, key, path).as_ref() == Some(&self.view)
            && s.data.settings.drafts.get(key) == self.draft.as_ref()
    }

    /// Makes `edit` to the order through core's account-order rules, for a
    /// press in window `which`, while the press still holds; true when the
    /// draft took it.
    pub(super) fn edit(&self, s: &mut App, which: impl Which, edit: ListEdit<'static>) -> bool {
        if !self.holds(s) {
            return false;
        }
        let role = routing::role(s, &self.target.key.module_id);
        let path = self.target.path.clone();
        act(s, which, &self.target, |forms| {
            rules::order_edit(forms, role, &path, edit)
        }) == Some(true)
    }

    /// "Use default order": takes the provider's own order out through
    /// core's rules, while the press still holds; true when it did.
    pub(super) fn reset(&self, s: &mut App, which: impl Which) -> bool {
        if !self.holds(s) {
            return false;
        }
        let role = routing::role(s, &self.target.key.module_id);
        let path = self.target.path.clone();
        act(s, which, &self.target, |forms| {
            rules::order_reset(forms, role, &path)
        }) == Some(true)
    }
}

/// The ids the order holds on its own, which an account must not be among
/// to be added; none while it isn't set, as a provider's first account
/// starts a list of its own.
fn own_ids(view: &OrderView) -> &[String] {
    match &view.own {
        Stored::Ids(ids) => ids,
        Stored::Unset | Stored::Unreadable => &[],
    }
}

/// Why an account can't be picked: [`ALREADY_LISTED`] while the order's
/// own list holds it, whether or not it can be used, else
/// [`accounts::UNAVAILABLE`] while none of its sign-ins can be used.
fn refusal(position: &Position, own: &[String]) -> Option<&'static str> {
    if own.contains(&position.account_id) {
        Some(ALREADY_LISTED)
    } else {
        position.status()
    }
}

/// Opens the sheet over the window `tx` runs in, for the order at `path`
/// of `key`'s draft, and asks for a fresh read of Routing's accounts unless
/// one is already out. Only on the Routing page, while the order can be
/// changed there. It changes no setting.
pub(super) fn open(s: &mut App, key: &DraftKey, path: &str, return_focus: String, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let which = tx.window_key();
    let window = s.windows.get(which);
    if window.dialog.is_some()
        || window.menu.is_some()
        || !editable(s, which, key)
        || !on_page(s, which, key, path)
        || s.data.module_names.relisting()
        || routing::order_rule(s, key, path) != OrderRule::Picker
        || !routing::order_view(s, key, path).is_some_and(|view| view.readable())
    {
        return;
    }
    let opened = Opened {
        return_focus,
        key: key.clone(),
        path: path.to_owned(),
        opening: OPENINGS.fetch_add(1, Ordering::Relaxed) + 1,
        edit: TextEdit::new(""),
        picked: None,
        revision: 0,
    };
    s.open_dialog(which, Dialog::AccountPick(Box::new(opened)));
    read_again(s, which, key, path);
    tx.instant();
}

/// For a scene: the sheet open over the scene's window for the order at
/// `path` of `key`'s draft, with `picked` (the read whose list it is from,
/// and the account) picked. It asks for no read and changes no setting;
/// the scene gives the window its accounts
/// (`Driver::sample_accounts`).
pub(super) fn scene(s: &mut App, key: &DraftKey, path: &str, picked: Option<(u64, &str)>) {
    let which = s.windows.first_id();
    let Some(pane) = super::settings_pane(s, which) else {
        return;
    };
    let opened = Opened {
        return_focus: fields::control_key(pane, path),
        key: key.clone(),
        path: path.to_owned(),
        opening: OPENINGS.fetch_add(1, Ordering::Relaxed) + 1,
        edit: TextEdit::new(""),
        picked: picked.map(|(request, account)| Pick {
            request,
            account: account.to_owned(),
        }),
        revision: 0,
    };
    s.open_dialog(which, Dialog::AccountPick(Box::new(opened)));
}

/// Asks for a fresh read for the window's visit to the order, unless one is
/// out, and wakes the poll that sends it.
fn read_again(s: &mut App, which: impl Which, key: &DraftKey, path: &str) {
    let owner = Driver::owner(s, which);
    if Driver::read_accounts_again(&mut s.data, owner, key, path) {
        s.wake_for_poll();
    }
}

/// Whether window `which` still shows the page of the order at `path`.
fn on_page(s: &App, which: impl Which, key: &DraftKey, path: &str) -> bool {
    s.windows.has(which)
        && matches!(&views(s, which).page, Page::Values(id, at) if *id == key.module_id && at == path)
}

fn opened_of(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::AccountPick(opened) => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::AccountPick(opened) => Some(opened),
        _ => None,
    }
}

/// What the sheet offers now, read from the window's visit and the draft.
struct Offer<'a> {
    inventory: Stock<'a>,
    own: Vec<String>,
}

/// What the window's visit to the order has to offer.
enum Stock<'a> {
    Loading,
    Failed,
    Listed {
        request: u64,
        positions: &'a [Position],
    },
}

/// What window `which`'s visit to the order offers the sheet: the accounts
/// of its latest good read, while that read holds over the connection the
/// window has now.
fn offer<'a>(s: &'a App, which: WindowId, opened: &Opened) -> Offer<'a> {
    let owner = Driver::owner(s, which);
    let visit = Driver::accounts(&s.data, owner, &opened.key, &opened.path);
    let inventory = match visit.map(|visit| (visit.reading(), &visit.inventory)) {
        Some((true, _) | (false, Inventory::Loading)) => Stock::Loading,
        Some((
            false,
            Inventory::Listed {
                request,
                epoch,
                positions,
            },
        )) if *epoch == s.data.sign_ins_transport_epoch => Stock::Listed {
            request: *request,
            positions: &positions[..],
        },
        _ => Stock::Failed,
    };
    let own = routing::order_view(s, &opened.key, &opened.path)
        .map(|view| own_ids(&view).to_vec())
        .unwrap_or_default();
    Offer { inventory, own }
}

impl Offer<'_> {
    /// The accounts the search shows, in Routing's order.
    fn found(&self, typed: &str) -> Vec<&Position> {
        match &self.inventory {
            Stock::Listed { positions, .. } => accounts::find(positions, typed),
            _ => Vec::new(),
        }
    }

    /// The account the sheet holds picked: picked from this very read,
    /// shown by the search, and one the order can take.
    fn picked<'p>(&'p self, opened: &Opened) -> Option<&'p Position> {
        let Stock::Listed { request, .. } = &self.inventory else {
            return None;
        };
        let pick = opened
            .picked
            .as_ref()
            .filter(|pick| pick.request == *request)?;
        self.found(&opened.edit.text)
            .into_iter()
            .find(|position| position.account_id == pick.account)
            .filter(|position| refusal(position, &self.own).is_none())
    }
}

/// Picks `account` as listed by read `request`, when the sheet in the
/// window `tx` runs in still shows it as one the order can take. It
/// changes no setting.
fn pick(s: &mut App, request: u64, account: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = opened_of(s, which) else {
        return;
    };
    let offer = offer(s, which, opened);
    let pickable = matches!(offer.inventory, Stock::Listed { request: now, .. } if now == request)
        && offer.found(&opened.edit.text).into_iter().any(|position| {
            position.account_id == account && refusal(position, &offer.own).is_none()
        });
    let picked = Some(Pick {
        request,
        account: account.to_owned(),
    });
    if !pickable || opened.picked == picked {
        return;
    }
    if let Some(opened) = opened_mut(s, which) {
        opened.picked = picked;
        opened.revision += 1;
    }
    tx.instant();
}

/// The search changed: a pick it hides is no pick any more, so Add account
/// needs one the person can see.
fn query_changed(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = opened_of(s, which) else {
        return;
    };
    let offer = offer(s, which, opened);
    let hidden = opened.picked.as_ref().is_some_and(|pick| {
        !offer
            .found(&opened.edit.text)
            .iter()
            .any(|position| position.account_id == pick.account)
    });
    if let Some(opened) = opened_mut(s, which) {
        if hidden {
            opened.picked = None;
        }
        opened.revision += 1;
    }
    tx.scroll_to_instant(LIST, 0., 0.);
    tx.instant();
}

/// What Add account was drawn for: the sheet's opening and revision, the
/// read and the account picked, and the order as the sheet showed it.
struct Confirm {
    opening: u64,
    revision: u64,
    request: u64,
    account: String,
    drawn: Drawn,
}

/// Add account: appends the account picked to the order, once, through
/// core's account-order rules, then closes the sheet. Only while the sheet
/// is the very revision Add account was drawn for, the read that listed the
/// account is still the window's latest good one over the same connection,
/// the search still shows it, and the order can still take it.
fn confirm(s: &mut App, drawn: &Confirm, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = opened_of(s, which) else {
        return;
    };
    if opened.opening != drawn.opening || opened.revision != drawn.revision {
        return;
    }
    let offer = offer(s, which, opened);
    let still = offer
        .picked(opened)
        .is_some_and(|position| position.account_id == drawn.account)
        && matches!(offer.inventory, Stock::Listed { request, .. } if request == drawn.request);
    let (key, path) = (opened.key.clone(), opened.path.clone());
    if !still || !on_page(s, which, &key, &path) {
        return;
    }
    let account = Value::String(drawn.account.clone());
    if drawn.drawn.edit(s, which, ListEdit::Append(account)) {
        crate::dialog::close_now(s, tx);
        tx.instant();
    }
}

/// Try again: a fresh read of Routing's accounts, unless one is out.
fn try_again(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = opened_of(s, which) else {
        return;
    };
    let (key, path) = (opened.key.clone(), opened.path.clone());
    if on_page(s, which, &key, &path) {
        read_again(s, which, &key, &path);
    }
    tx.instant();
}

fn cancel(s: &mut App, tx: &mut Tx) {
    crate::dialog::close(s, tx);
    tx.instant();
}

/// A press a test keeps to make later.
#[cfg(test)]
pub(crate) type KeptPress = Box<dyn Fn(&mut App, &mut Tx)>;

/// The account the sheet in window `which` holds picked, and Add account's
/// press exactly as the sheet would draw it now, for a test to press later,
/// after the sheet has changed under it. None while nothing is picked.
#[cfg(test)]
pub(crate) fn add_as_drawn(s: &App, which: impl Which) -> Option<(String, KeptPress)> {
    let which = s.windows.id_of(which);
    let opened = opened_of(s, which)?;
    let offer = offer(s, which, opened);
    let account = offer.picked(opened)?.account_id.clone();
    let Stock::Listed { request, .. } = offer.inventory else {
        return None;
    };
    let drawn = Confirm {
        opening: opened.opening,
        revision: opened.revision,
        request,
        account: account.clone(),
        drawn: Drawn::now(s, &opened.key, &opened.path)?,
    };
    Some((
        account,
        Box::new(move |s: &mut App, tx: &mut Tx| confirm(s, &drawn, tx)),
    ))
}

/// The ids of the accounts the sheet lists that can be picked, in order.
fn pickable_ids(s: &App, which: WindowId) -> Vec<String> {
    let Some(opened) = opened_of(s, which) else {
        return Vec::new();
    };
    let offer = offer(s, which, opened);
    offer
        .found(&opened.edit.text)
        .into_iter()
        .filter(|position| refusal(position, &offer.own).is_none())
        .map(|position| position.account_id.clone())
        .collect()
}

/// Down in the search moves to the first account that can be picked.
fn search_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || ev.key != Key::Down {
        return false;
    }
    let which = s.windows.id_of(tx.window_key());
    if let Some(first) = pickable_ids(s, which).first() {
        let key = row_key(first);
        tx.scroll_into_view_in(LIST, key.clone());
        crate::ui::focus(tx, key);
    }
    true
}

/// Up and Down move between the accounts that can be picked, Up from the
/// first back to the search; Space picks the account the keyboard is on,
/// as Return and a press do. Escape is left to the sheet, which closes it
/// and changes nothing.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let which = s.windows.id_of(tx.window_key());
    let ids = pickable_ids(s, which);
    let focused = tx.focused().map(str::to_owned);
    let Some(at) = ids
        .iter()
        .position(|id| focused.as_deref() == Some(row_key(id).as_str()))
    else {
        return false;
    };
    match &ev.key {
        Key::Text(space) if space == " " => {
            let request =
                opened_of(s, which).and_then(|opened| match offer(s, which, opened).inventory {
                    Stock::Listed { request, .. } => Some(request),
                    _ => None,
                });
            if let Some(request) = request {
                pick(s, request, &ids[at], tx);
            }
            true
        }
        Key::Down => {
            if let Some(next) = ids.get(at + 1) {
                let key = row_key(next);
                tx.scroll_into_view_in(LIST, key.clone());
                crate::ui::focus(tx, key);
            }
            true
        }
        Key::Up => {
            match at.checked_sub(1).and_then(|before| ids.get(before)) {
                Some(before) => {
                    let key = row_key(before);
                    tx.scroll_into_view_in(LIST, key.clone());
                    crate::ui::focus(tx, key);
                }
                None => crate::ui::focus(tx, SEARCH),
            }
            true
        }
        _ => false,
    }
}

/// Draws the sheet: the title with Close, the search, the accounts or what
/// stands in their place, and Cancel and Add account.
pub(crate) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let p = &s.palette;
    let which = s.id();
    let offer = offer(s, which, opened);
    let picked = offer.picked(opened);
    // While no setting here can be changed, the sheet says why and keeps
    // what was picked.
    let locked = super::routing_page::says_locked(s, &opened.key);
    let around = AROUND_LIST + if locked.is_some() { LOCKED_LINE } else { 0. };
    let list_room = (window[1] - around).clamp(LIST_LEAST, LIST_MOST);
    let body = col()
        .w_full()
        .min_w(0.)
        .shrink()
        .min_h(0.)
        .child(search(s, opened))
        .child(results(s, opened, &offer, picked, list_room))
        .children(locked.map(|why| {
            row()
                .w_full()
                .min_w(0.)
                .min_h(LOCKED_LINE)
                .px(INSET)
                .center_y()
                .child(
                    text(why)
                        .key(LOCKED)
                        .role("status")
                        .label(why)
                        .font(TEXT)
                        .color(p.ink_2)
                        .min_w(0.)
                        .wrap(),
                )
        }));
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.actions.push(
        foot_action(s, CANCEL, CANCEL_WORDS, Weight::Plain).bind(|button| {
            button
                .cursor(Cursor::Pointer)
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(cancel)
        }),
    );
    let request = match offer.inventory {
        Stock::Listed { request, .. } => Some(request),
        _ => None,
    };
    let confirm_with = picked
        .filter(|_| locked.is_none())
        .zip(request)
        .zip(Drawn::now(s, &opened.key, &opened.path))
        .map(|((position, request), drawn)| Confirm {
            opening: opened.opening,
            revision: opened.revision,
            request,
            account: position.account_id.clone(),
            drawn,
        });
    let ready = confirm_with.is_some();
    foot.actions.push(
        foot_action(
            s,
            ADD,
            ADD_ACCOUNT,
            if ready {
                Weight::Primary
            } else {
                Weight::Preparing
            },
        )
        .bind(|button| match confirm_with {
            Some(drawn) => button
                .cursor(Cursor::Pointer)
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(move |s: &mut App, tx: &mut Tx| confirm(s, &drawn, tx)),
            None => button
                .disabled(true)
                .focusable(false)
                .cursor(Cursor::Default),
        })
        // A press held down while the pick, the search or the read changed
        // lands on no handler: the button's parent is named for what it
        // was drawn over.
        .for_review(
            opened.opening,
            opened.revision,
            s.data.sign_ins_transport_epoch,
            request,
            ready,
        ),
    );
    Frame {
        width: WIDTH,
        label: TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        // The search and the foot stay; only the accounts scroll.
        scroll: false,
        head: Head::new(s, TITLE),
        body,
        foot,
    }
}

/// The search over the accounts, which takes the keyboard as the sheet
/// opens.
fn search(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let window = s.id();
    row()
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pt(SEARCH_ABOVE)
        .pb(SEARCH_BELOW)
        .child(
            row()
                .h(SEARCH_HEIGHT)
                .min_h(SEARCH_HEIGHT)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .px(S10)
                .gap(S8)
                .center_y()
                .radius(RADIUS_CARD)
                .fill(p.sheet_2)
                .child(icon(&icons::SEARCH, 16., p.ink_3).a11y_hidden())
                .child(
                    text_input(&opened.edit, BODY)
                        .key(SEARCH)
                        .label(SEARCH_WORDS)
                        .single_line()
                        .placeholder(SEARCH_WORDS, p.ink_3)
                        .color(p.ink)
                        .caret(p.ink, p.text_selection)
                        .min_w(0.)
                        .grow(1.)
                        .tab_index(BODY_TAB)
                        .autofocus()
                        .no_focus_ring()
                        .on_input_key(search_key)
                        .on_edit(move |s: &mut App| {
                            s.editor_or_spare(|s| {
                                opened_mut(s, window).map(|opened| &mut opened.edit)
                            })
                        })
                        .on_input_change(query_changed),
                ),
        )
}

/// The accounts the search shows, in a list that scrolls within
/// `room`; or, in their place, what the read or the search came to.
fn results(
    s: &InWindow,
    opened: &Opened,
    offer: &Offer<'_>,
    picked: Option<&Position>,
    room: f32,
) -> El {
    let (request, positions) = match &offer.inventory {
        Stock::Loading => return status(s, LOADING, false),
        Stock::Failed => return status(s, FAILED, true),
        Stock::Listed { request, positions } => (*request, *positions),
    };
    if positions.is_empty() {
        return status(s, NONE_TO_ADD, false);
    }
    let found = offer.found(&opened.edit.text);
    if found.is_empty() {
        return status(s, NO_MATCH, false);
    }
    let rows: Vec<Line> = found
        .into_iter()
        .map(|position| Line {
            position: position.clone(),
            refusal: refusal(position, &offer.own),
            picked: picked.is_some_and(|picked| picked.account_id == position.account_id),
        })
        .collect();
    let selected = picked.map(|position| row_key(&position.account_id));
    let count = rows.len();
    let keys: Vec<String> = rows
        .iter()
        .map(|line| row_key(&line.position.account_id))
        .collect();
    col()
        .key(LIST)
        .w_full()
        .min_w(0.)
        .max_h(room)
        .shrink()
        .min_h(0.)
        .role("radiogroup")
        .label(ACCOUNTS)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key(ROWS)
                .w_full()
                .min_w(0.)
                .px(S10)
                .pt(S6)
                .pb(S12)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    ROW,
                    move |_: &App, at| std::borrow::Cow::Owned(keys[at].clone()),
                    move |s: &App, at| account_line(s, &rows[at], request),
                )
                .reveal_selected(true)
                .virtual_selected_row(selected.as_deref()),
        )
}

/// One account as the list shows it.
struct Line {
    position: Position,
    /// Why it can't be picked, shown as its status.
    refusal: Option<&'static str>,
    picked: bool,
}

/// One account: its provider's mark, its title and subtitle, which wrap
/// rather than cut the end of an exact id off, and a check on the account
/// picked or the reason one can't be picked. A press, or Return on it,
/// only picks it.
fn account_line(s: &App, line: &Line, request: u64) -> El {
    let p = &s.palette;
    let position = &line.position;
    let enabled = line.refusal.is_none();
    let spoken = [
        Some(position.title.as_str()),
        Some(position.subtitle.as_str()).filter(|subtitle| !subtitle.is_empty()),
        line.refusal,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let ink = if enabled { p.ink } else { p.ink_3 };
    let face = row()
        .key(row_key(&position.account_id))
        .role("radio")
        .label(spoken)
        .checked(line.picked)
        .disabled(!enabled)
        .focusable(enabled)
        .tab_index(BODY_TAB)
        .w_full()
        .min_w(0.)
        .min_h(ROW)
        .px(S12)
        .py(S6)
        .gap(S12)
        .center_y()
        .radius(RADIUS_CONTROL)
        .child(mark(&position.providers, ink).a11y_hidden())
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .a11y_hidden()
                .child(
                    text(position.title.clone())
                        .font(SETTINGS_ROW_TITLE)
                        .color(ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .children((!position.subtitle.is_empty()).then(|| {
                    // The third ink falls below 4.5:1 on the picked wash, so
                    // a picked row's subtitle takes the second.
                    text(position.subtitle.clone())
                        .font(TEXT)
                        .color(if line.picked { p.ink_2 } else { p.ink_3 })
                        .min_w(0.)
                        .wrap_anywhere()
                })),
        )
        .children(line.refusal.map(|why| {
            crate::ui::kit::tag(s, why, crate::ui::kit::Tone::Plain, None).a11y_hidden()
        }))
        .children(
            line.picked
                .then(|| icon(&icons::CHECK, 16., p.picked_mark).a11y_hidden()),
        );
    if !enabled {
        return face;
    }
    let account = position.account_id.clone();
    let face = face
        .cursor(Cursor::Pointer)
        .press_on_return()
        .on_press(move |s: &mut App, tx: &mut Tx| pick(s, request, &account, tx));
    if line.picked {
        face.fill(p.picked_wash)
    } else {
        face.hover_fill(p.sheet_2)
    }
}

/// The mark of the one provider that lists an account, from the models.dev
/// logos, or the first letter of its id in a ring when there is none; an
/// account several providers list shows the mark for people.
pub(super) fn mark(providers: &[String], ink: Color) -> El {
    let [provider] = providers else {
        return icon(&icons::USERS, MARK, ink);
    };
    let mark = provider_mark(provider);
    match crate::provider_marks::mark(&mark.id) {
        Some(glyph) => icon(glyph, MARK, ink),
        None => row()
            .size(MARK, MARK)
            .center()
            .radius(crate::ui::scale::pill(MARK))
            .border(MARK * (1.2 / 16.), ink)
            .border_layout()
            .child(text(mark.letter).font(LABEL).color(ink).nowrap()),
    }
}

/// What stands in the list's place: the read under way, a read that failed
/// with Try again, no accounts at all, or none the search finds.
fn status(s: &InWindow, words: &'static str, retry: bool) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .min_h(LIST_LEAST * 2.)
        .px(INSET)
        .py(S12)
        .gap(S8)
        .center()
        .child(
            text(words)
                .key(STATUS)
                .role("status")
                .label(words)
                .font(BODY)
                .color(p.ink_2)
                .min_w(0.)
                .wrap(),
        )
        .children(retry.then(|| {
            crate::ui::action::button(
                p,
                TRY_AGAIN,
                Weight::Plain,
                crate::ui::action::Size::Compact,
                true,
            )
            .key(RETRY)
            .focusable(true)
            .tab_index(BODY_TAB)
            .cursor(Cursor::Pointer)
            .press_on_return()
            .on_press(try_again)
        }))
}

/// The words for a saved entry's spoken label: its place in the order and
/// how it reads.
pub(super) fn spoken_row(at: usize, title: &str, subtitle: Option<&str>) -> String {
    match subtitle {
        Some(subtitle) => format!("{}. {title}, {subtitle}", at + 1),
        None => format!("{}. {title}", at + 1),
    }
}

/// The spoken label of the buttons that move an entry, as the generic
/// list's moves say them.
pub(super) fn move_words(up: bool, title: &str) -> String {
    words::move_named(if up { words::MOVE_UP } else { words::MOVE_DOWN }, title)
}
