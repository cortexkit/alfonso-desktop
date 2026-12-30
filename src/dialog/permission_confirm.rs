//! The dialog in which the person confirms permissions that count on
//! several of their computers and wait for them on this one, or lifts a
//! "no" that holds on several. It says every sentence that would be signed
//! and names the computers before its main button, which asks this computer
//! to check that it's the person. Only for one plugin that is switched on the
//! press can be enough by itself: this computer's second key signs it then,
//! and the button says "Turn on". Core has its words and its steps
//! (`alfonso_core::panes::permissions::everywhere::asked`).
//!
//! It stands over a Fonso's details as well, for the permissions of plugins
//! that a Save there switches on
//! (`crate::dialog::persona_config::plugin_sign`). That Save lies on its page
//! while the dialog asks and goes once Approvals has taken what was signed.
//!
//! Nothing outlives the dialog. While another one covers it, what it was to
//! sign is dropped and prepared again afterwards; once it closes, a check
//! still open signs nothing.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use alfonso_core::approval_registration::LocalState;
use alfonso_core::gate::Press;
use alfonso_core::panes::computer_check;
use alfonso_core::panes::permissions::everywhere::asked::{Asked, CanSign, Group};
use alfonso_core::panes::permissions::everywhere::{Asks, RowId};
use alfonso_core::panes::permissions::{CANCEL as CANCEL_WORDS, CLOSE as CLOSE_WORDS};
use alfonso_core::permission_sign::publish::Outcome;
use alfonso_core::permission_sign::{self, Current, Prepared, Refusal, Review, SignError};
use rune::{El, LiveRegion, Tx, col, el, row};

use super::permission_review::{button, footer, next_opening, plain};
use super::persona_config::plugin_sign;
use super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::panes::catalog::mark;
use crate::shown::Shown;
use crate::source::Data;
use crate::source::agent_dialogs::persona_config::{self as source, AccessAt};
use crate::source::approval_key::permission_page::{Asker, Opening, Returned};
use crate::source::approval_key::presence_ui::authorize;
use crate::source::approval_key::{local_setup, owner::Surface};
use crate::state::{App, InWindow, WindowId};
use crate::ui::faces::faces;
use crate::ui::scale::{RADIUS_CARD, S2, S6, S8, S10, S12, S16};
use crate::ui::{hand_if, icon};

/// Cancel, which closes the dialog and signs nothing.
pub(crate) const CANCEL: &str = "permission-confirm-cancel";
/// Close, once nothing is left to sign or everything is on its way.
pub(crate) const CLOSE: &str = "permission-confirm-close";
/// Confirm, or Allow again.
pub(crate) const CONFIRM: &str = "permission-confirm-main";
pub(crate) const SET_UP: &str = "permission-confirm-set-up-approvals";
/// Prepares once more what couldn't be prepared.
pub(crate) const TRY_AGAIN: &str = "permission-confirm-try-again";

const WIDTH: f32 = 500.;
const MARK: f32 = 14.;
/// The logo of the service a sentence names.
const LOGO: f32 = 18.;

pub struct Opened {
    /// The Permissions pane whose button opened it, which has the keyboard
    /// back once it closes; none over a Fonso's details.
    pane: Option<u64>,
    /// The opening of the page of a Fonso's details whose Save it confirms.
    page: Option<String>,
    /// This opening's number among all of this session.
    serial: u64,
    asked: Asked,
    /// What the main button drawn last would sign. A press is for that and
    /// for nothing else.
    drawn: RefCell<Option<Review>>,
    setup_drawn: local_setup::Drawn,
    /// How often that changed, the key that signs included.
    redrawn: Cell<u64>,
}

impl Opened {
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    pub(super) fn pane(&self) -> Option<u64> {
        self.pane
    }

    fn new(pane: Option<u64>, page: Option<String>, asked: Asked) -> Self {
        Self {
            pane,
            page,
            serial: next_opening(),
            asked,
            drawn: RefCell::default(),
            setup_drawn: local_setup::Drawn::default(),
            redrawn: Cell::default(),
        }
    }
}

/// Opens the dialog `asks` for the rows `rows` of the Permissions pane
/// `pane`, for the press `tx` handles. Nothing opens on a key's repeat,
/// under another dialog or menu, or for rows that no longer ask for it.
pub(crate) fn open(s: &mut App, pane: u64, asks: Asks, rows: &[RowId], tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let state = s.windows.get(window);
    if state.dialog.is_some() || state.menu.is_some() {
        return;
    }
    let asked = if s.sample() {
        state.panes.permissions.sample_asked(asks, rows)
    } else {
        let inventory = s.data.permissions.inventory.as_ref();
        inventory.and_then(|inventory| Asked::new(asks, rows, inventory))
    };
    let Some(asked) = asked else {
        return;
    };
    show(s, window, pane, asked);
    // What this computer has registered may have changed since it was read,
    // as with a card that opens.
    s.data.approval_keys.settings_card_opened();
    s.wake_for_poll();
    tx.instant();
}

/// Opens a picture's dialog, which can sign nothing.
pub(crate) fn show_sample(s: &mut App, pane: u64, asked: Asked) {
    if s.sample() {
        let window = s.windows.first_id();
        show(s, window, pane, asked);
    }
}

fn show(s: &mut App, window: WindowId, pane: u64, asked: Asked) {
    let opened = Dialog::PermissionConfirm(Box::new(Opened::new(Some(pane), None, asked)));
    s.open_dialog(window, opened);
}

/// Opens the dialog `asked` over the page that opened as `page`, whose Save
/// waits for it, and gives the dialog's number. No press opened it just now,
/// so the window waits out its usual time before a press on it counts.
pub(super) fn cover(s: &mut App, window: WindowId, page: &str, asked: Asked, tx: &mut Tx) -> u64 {
    let opened = Opened::new(None, Some(page.to_owned()), asked);
    let serial = opened.serial;
    let back = super::persona_config::SAVE.to_owned();
    let dialog = Dialog::PermissionConfirm(Box::new(opened));
    s.cover_with_reader(window, dialog, Some(back));
    let (number, now) = (s.windows.number(window), crate::gate::now(s));
    s.windows.get_mut(window).gate.moved(number, now);
    s.data.approval_keys.settings_card_opened();
    s.wake_for_poll();
    crate::ui::focus_when_shown(tx, super::SURFACE);
    tx.instant();
    serial
}

/// Opens a picture's dialog over a Fonso's details. It can sign nothing.
pub(super) fn cover_sample(s: &mut App, asked: Asked) {
    if s.sample() {
        let window = s.windows.first_id();
        let opened = Opened::new(None, None, asked);
        let dialog = Dialog::PermissionConfirm(Box::new(opened));
        s.cover_with_reader(window, dialog, None);
    }
}

/// Whether the dialog numbered `serial` is open in `window`, also under
/// another one.
pub(super) fn stands(s: &App, window: WindowId, serial: u64) -> bool {
    let window = s.windows.get(window);
    let covered = window.covered_dialogs.iter().map(|(dialog, _)| dialog);
    (window.dialog.as_ref().into_iter())
        .chain(covered)
        .any(|dialog| matches!(dialog, Dialog::PermissionConfirm(one) if one.serial == serial))
}

/// The dialog on top of `window`, when it is this one.
fn top(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::PermissionConfirm(opened) => Some(opened),
        _ => None,
    }
}

fn top_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    match s.windows.get_mut(window).dialog.as_mut()? {
        Dialog::PermissionConfirm(opened) => Some(opened),
        _ => None,
    }
}

fn page_opening(window: WindowId, serial: u64) -> Opening {
    Opening {
        window,
        serial,
        asker: Asker::Permissions,
    }
}

/// Whether what `opened` holds can be signed now, and what a press on it
/// would sign.
fn review(s: &App, opened: &Opened) -> Option<Result<Review, Refusal>> {
    let prepared = opened.asked.ready()?;
    let current = current(&s.data, opened.asked.asks_check(), s.model.now);
    Some(Review::of(prepared, &current))
}

/// Everything that a press in the dialog rests on, at `now_ms`: this
/// computer's second key, too, unless the dialog asks for the check.
fn current(data: &Data, asks_check: bool, now_ms: i64) -> Current<'_> {
    let second = &data.approval_keys.second.rules;
    Current {
        second_key: (!asks_check).then_some(second),
        ..data.page_current(now_ms)
    }
}

/// Whether this computer could sign `prepared` now, after its check of the
/// person, and what a press would sign.
pub(super) fn signs_now(s: &App, prepared: &Arc<Prepared>) -> (CanSign, Option<Review>, bool) {
    let review = Review::of(prepared, &s.data.page_current(s.model.now));
    let no_key = matches!(review, Err(Refusal::NoKey));
    let (signs, review) = can(s, review);
    (signs, review, no_key)
}

fn can(s: &App, review: Result<Review, Refusal>) -> (CanSign, Option<Review>) {
    match review {
        Ok(review) if review.by_press() => (CanSign::ByPress, Some(review)),
        Ok(review) => (CanSign::Yes, Some(review)),
        Err(Refusal::NoKey) => (no_key(s), None),
        Err(why) => (CanSign::Refused(why), None),
    }
}

/// Why no approval key of this app can sign here.
fn no_key(s: &App) -> CanSign {
    match s.data.approval_keys.registration.local_state() {
        Some(LocalState::Off | LocalState::Confirming) => CanSign::NotSetUp,
        // Registered: the key itself is still being looked up.
        None
        | Some(
            LocalState::Reading | LocalState::SettingUp | LocalState::TurningOff | LocalState::On,
        ) => CanSign::Checking,
        Some(_) => CanSign::NotNow,
    }
}

fn setup(s: &App, window: WindowId, serial: u64) -> Option<local_setup::Offer> {
    let seat = local_setup::seat(window, Surface::PermissionConfirm(serial), SET_UP);
    local_setup::offer(s, &seat)
}

fn setup_pressed(s: &mut App, serial: u64, step: &local_setup::Step, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = top(s, window).filter(|opened| opened.serial == serial) else {
        return;
    };
    if opened
        .page
        .as_ref()
        .is_none_or(|page| plugin_sign::asks(s, window, page, serial))
        && matches!(review(s, opened), Some(Err(Refusal::NoKey)))
        && setup(s, window, serial)
            .and_then(|offer| offer.step)
            .as_ref()
            == Some(step)
    {
        local_setup::pressed(
            s,
            local_setup::seat(window, Surface::PermissionConfirm(serial), SET_UP),
            step,
            tx,
        );
    }
}

/// The main button's press in the dialog numbered `serial`. Only what was
/// drawn is signed, and only while it is still so; everything else ends the
/// press.
fn press(s: &mut App, serial: u64, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if s.sample() || s.windows.get(window).menu.is_some() {
        return;
    }
    let Some(opened) = top(s, window).filter(|opened| opened.serial == serial) else {
        return;
    };
    if opened.page.is_some() && !s.data.signs_shared_permissions() {
        return;
    }
    let (Some(held), Some(drawn)) = (opened.asked.ready().cloned(), opened.drawn.borrow().clone())
    else {
        return;
    };
    let (asks_check, page) = (opened.asked.asks_check(), opened.page.clone());
    let press = s.press_kind(CONFIRM, tx);
    if press == Press::Refused {
        return;
    }
    let now = s.app_clock_ms();
    let same = match Review::of(&held, &current(&s.data, asks_check, now)) {
        Ok(review) if review == drawn => Ok(()),
        Ok(_) => Err(Refusal::Changed),
        Err(why) => Err(why),
    };
    // Without its Save nothing would become of what is signed.
    let same = match page {
        Some(page) if !plugin_sign::asks(s, window, &page, serial) => Err(Refusal::Changed),
        _ => same,
    };
    if let Err(why) = same {
        return refused(s, window, why);
    }
    if !authorize(s, window, CONFIRM, &drawn.operation(), press) {
        return;
    }
    let at = crate::gate::now(s);
    let opening = Arc::new(());
    let by_press = drawn.by_press();
    let job = permission_sign::start(
        &current(&s.data, asks_check, now),
        &held,
        &drawn,
        &opening,
        &mut s.windows.get_mut(window).gate,
        at,
    );
    let job = match job {
        Ok(job) => job,
        Err(why) => return refused(s, window, why),
    };
    let Some(signer) = s.page_signer(&job) else {
        return refused(s, window, Refusal::Unsigned(SignError::Failed));
    };
    if let Some(opened) = top_mut(s, window) {
        opened.asked.check_started(opening, by_press);
    }
    s.sign_page(job, signer, page_opening(window, serial));
    tx.instant();
}

/// Says in the dialog why a press came to nothing.
fn refused(s: &mut App, window: WindowId, why: Refusal) {
    alfonso_core::log_line!("permissions: nothing was signed or sent: {why:?}");
    if top_mut(s, window).is_some_and(|opened| opened.asked.refused(why)) {
        // The vault may keep the second key no more.
        s.data.approval_keys.second.rules.check_again();
        s.wake_for_poll();
    }
}

fn try_again(s: &mut App, serial: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some(opened) = top_mut(s, window).filter(|opened| opened.serial == serial)
        && opened.asked.try_again()
    {
        s.wake_for_poll();
    }
}

/// Takes what came back, compares each open dialog with the list and the
/// connection as they are now, and has prepared what is due. A dialog under
/// another one, or left as it was, isn't written. Returns whether anything
/// changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let here = s.windows.id_of(tx.window_key());
    let mut changed = false;
    let mut later = Vec::new();
    for step in s.data.page_returned(Asker::Permissions) {
        let window = step.opening().window;
        if window != here && s.windows.has(window) {
            later.push(step);
        } else {
            changed |= returned(s, window, step, tx);
        }
    }
    s.data.page_return_later(later);
    let epoch = s.data.page_epoch();
    if s.sample() {
        return changed;
    }
    for window in s.windows.ids() {
        // The plugins it is about are those of this computer.
        let left = top(s, window)
            .and_then(|opened| opened.asked.switched())
            .is_some_and(|switched| {
                !s.data.signs_shared_permissions()
                    || source::plugins_at(&s.data, &switched.fonso.id) != Some(AccessAt::Here)
            });
        if left && let Some(opened) = top_mut(s, window) {
            changed |= opened.asked.leaves();
        }
        let inventory = s.data.permissions.inventory.as_ref();
        let state = s.windows.get_mut(window);
        let mut due = None;
        Shown::apply(&mut state.covered_dialogs, |covered| {
            let mut dropped = false;
            for (dialog, _) in covered {
                if let Dialog::PermissionConfirm(opened) = dialog {
                    dropped |= opened.asked.put_aside();
                }
            }
            changed |= dropped;
            dropped
        });
        Shown::apply(&mut state.dialog, |dialog| {
            let Some(Dialog::PermissionConfirm(opened)) = dialog else {
                return false;
            };
            let mut moved = opened.asked.compare(inventory, epoch);
            if epoch.is_some()
                && let Some((asked, targets)) = opened.asked.begin_read()
            {
                let switched = opened.asked.switched().cloned();
                due = Some((
                    opened.serial,
                    asked,
                    opened.asked.action(),
                    targets,
                    switched,
                ));
                moved = true;
            }
            changed |= moved;
            moved
        });
        if let Some((serial, asked, action, targets, switched)) = due {
            let opening = page_opening(window, serial);
            match switched {
                Some(switched) => s.prepare_switches_again(opening, asked, switched),
                None => s.prepare_permissions(opening, asked, action, targets),
            }
        }
    }
    changed
}

/// One step that came back, for the dialog it was for while that is still
/// the one on top. Returns whether anything changed.
fn returned(s: &mut App, window: WindowId, step: Returned, tx: &mut Tx) -> bool {
    let serial = step.opening().serial;
    let open = s.windows.has(window) && top(s, window).is_some_and(|one| one.serial == serial);
    // A Save goes on by what became of the call, also with the dialog closed
    // while the records were on their way.
    if let Returned::Sent {
        outcome,
        save: Some(save),
        ..
    } = step
    {
        if open && top_mut(s, window).is_some_and(|opened| opened.asked.sent(outcome)) {
            super::close(s, tx);
        }
        let window = if s.windows.has(window) {
            window
        } else {
            s.windows.id_of(tx.window_key())
        };
        if outcome == Outcome::Taken {
            plugin_sign::published(s, window, *save, tx);
        } else {
            plugin_sign::not_published(s, window, *save, open.then_some(serial));
        }
        return true;
    }
    if !open {
        return false;
    }
    match step {
        Returned::Prepared { asked, answer, .. } => {
            top_mut(s, window).is_some_and(|opened| opened.asked.read_finished(asked, answer))
        }
        Returned::Signed { result, .. } => {
            if top(s, window).is_some_and(|opened| opened.page.is_some())
                && !s.data.signs_shared_permissions()
            {
                refused(s, window, Refusal::Changed);
                return true;
            }
            let Some(result) = result else {
                refused(s, window, Refusal::Unsigned(SignError::Failed));
                return true;
            };
            let now = s.app_clock_ms();
            let Some(opened) = top(s, window).filter(|one| one.asked.checking().is_some()) else {
                return false;
            };
            let current = current(&s.data, opened.asked.asks_check(), now);
            match permission_sign::signed(&current, opened.asked.checking(), *result) {
                Ok(publication) => {
                    let page = top(s, window).and_then(|opened| opened.page.clone());
                    let save = page.as_deref().and_then(|page| {
                        let signed = publication.plugins();
                        plugin_sign::take_signed(s, window, page, serial, signed)
                    });
                    if page.is_some() && save.is_none() {
                        refused(s, window, Refusal::Changed);
                        return true;
                    }
                    if let Some(opened) = top_mut(s, window) {
                        opened.asked.sending();
                    }
                    s.publish_permissions(
                        page_opening(window, serial),
                        Arc::new(publication),
                        save,
                    );
                }
                Err(why) => refused(s, window, why),
            }
            true
        }
        Returned::Sent { outcome, .. } => {
            if top_mut(s, window).is_some_and(|opened| opened.asked.sent(outcome)) {
                super::close(s, tx);
            }
            true
        }
    }
}

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let review = review(s, opened);
    let setup = (matches!(review, Some(Err(Refusal::NoKey))) || local_setup::scene_blocked(s))
        .then(|| setup(s, s.id(), opened.serial))
        .flatten();
    let setup_revision = opened.setup_drawn.keep(setup.as_ref());
    let (sign, review) = review.map_or((CanSign::Checking, None), |review| can(s, review));
    if *opened.drawn.borrow() != review {
        *opened.drawn.borrow_mut() = review;
        opened.redrawn.set(opened.redrawn.get() + 1);
    }
    let names = &s.data.module_names;
    let view = opened
        .asked
        .view(sign, &|module| names.name(module).to_owned(), &|ms| {
            alfonso_core::clock::from_minute(ms, s.model.now, s.zone())
        });
    let head = Head::new(s, view.title.clone());
    let status = |line: &str, warns: bool| {
        let (glyph, mark) = if warns {
            (&icons::INFO, p.warn)
        } else {
            (&icons::CLOCK, p.ink_3)
        };
        signed_line(glyph, line, mark, if warns { p.ink } else { p.ink_2 })
            .role("status")
            .live_region(LiveRegion::Polite)
    };
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12)
        .children(
            view.left_out
                .iter()
                .enumerate()
                .map(|(at, line)| status(line, true).key(format!("permission-confirm-left-{at}"))),
        )
        .children(view.together.map(|line| plain(line, p.ink_2)))
        .children(view.groups.iter().map(|group| permissions(s, group)))
        .children(view.after.map(|line| plain(line, p.ink_2)))
        .children(
            setup
                .as_ref()
                .map(|offer| status(&offer.note, true).key("permission-confirm-note")),
        )
        .children(
            view.note
                .as_ref()
                .filter(|_| setup.is_none())
                .map(|note| status(&note.words, note.warns).key("permission-confirm-note")),
        );
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.hide_escape_hint();
    let serial = opened.serial;
    // Closing takes nothing back once the records are on their way.
    let closes = view.sending || view.main.is_none() && !view.try_again;
    let leave = if closes {
        button(s, CLOSE, CLOSE_WORDS, super::close)
    } else {
        button(s, CANCEL, CANCEL_WORDS, super::close)
    };
    if view.main.is_none() && !view.try_again {
        foot.actions.push(leave);
    } else {
        foot.leading = Some(leave);
    }
    if view.try_again {
        foot.actions
            .push(button(s, TRY_AGAIN, "Try again", move |s, tx| {
                try_again(s, serial, tx);
            }));
    }
    if let Some(offer) = setup {
        let ready = offer.ready();
        let weight = if ready {
            Weight::Primary
        } else {
            Weight::Preparing
        };
        foot.actions.push(
            foot_action(s, SET_UP, &offer.label, weight)
                .bind(move |button| {
                    let button = button
                        .focusable(ready)
                        .disabled(!ready)
                        .cursor(hand_if(ready))
                        .tab_index(BODY_TAB);
                    match offer.step {
                        Some(step) => {
                            button
                                .press_on_return()
                                .on_press(move |s: &mut App, tx: &mut Tx| {
                                    setup_pressed(s, serial, &step, tx)
                                })
                        }
                        None => button,
                    }
                })
                .for_review(serial, setup_revision, None, None, ready),
        );
    } else if let Some(main) = view.main {
        let mut spoken = main.words.to_owned();
        if main.checks {
            // The button's spoken label says it, so the note is silent.
            let check = computer_check::badge();
            foot.actions
                .push(footer(s, check).bind(|note| note.a11y_hidden()));
            spoken = format!("{spoken}, {}", computer_check::badge_spoken(check));
        }
        let weight = if main.ready {
            Weight::Primary
        } else {
            Weight::Preparing
        };
        let look = foot_action(s, CONFIRM, main.words, weight).bind(|button| {
            let button = button
                .label(spoken)
                .focusable(main.ready)
                .disabled(!main.ready)
                .cursor(hand_if(main.ready))
                .tab_index(BODY_TAB);
            if !main.ready {
                return button;
            }
            button
                .press_on_return()
                .on_press(move |s: &mut App, tx: &mut Tx| press(s, serial, tx))
        });
        // A press that began on what stood here before must not end on this.
        let revision = opened.asked.revision() + opened.redrawn.get();
        foot.actions
            .push(look.for_review(serial, revision, None, None, main.ready));
    }
    Frame {
        width: WIDTH,
        label: view.title,
        ground: Ground::Flat(p.sheet_2),
        // The keyboard starts on the dialog itself, never on its main
        // button, so a Return meant for something else confirms nothing.
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// A small sign and the line it stands before.
fn signed_line(glyph: &'static rune::Icon, line: &str, mark: rune::Color, ink: rune::Color) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S6)
        .child(el().pt(S2).child(icon(glyph, MARK, mark)).a11y_hidden())
        .child(plain(line, ink).grow(1.).shrink())
}

/// The sentences that count on the same computers, each with the Fonso it is
/// about before it and the logo of the service it names at its end, and
/// those computers.
fn permissions(s: &InWindow, group: &Group) -> El {
    let p = &s.palette;
    let count = group.sentences.len();
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            col()
                .role("list")
                .w_full()
                .min_w(0.)
                .radius(RADIUS_CARD)
                .fill(p.sheet)
                .border(1., p.rule)
                .border_layout()
                .children(group.sentences.iter().enumerate().map(|(at, sentence)| {
                    row()
                        .role("listitem")
                        .w_full()
                        .min_w(0.)
                        .px(S12)
                        .py(S8)
                        .border_sides([0., 0., if at + 1 < count { 1. } else { 0. }, 0.], p.rule)
                        .border_layout()
                        .center_y()
                        .gap(S10)
                        .children(sentence.who.as_ref().and_then(|who| faces(s, who)))
                        .child(plain(&sentence.words, p.ink).grow(1.).shrink())
                        .children(
                            sentence
                                .service
                                .as_deref()
                                .map(|package| mark::service(s, package, LOGO)),
                        )
                })),
        )
        .child(signed_line(
            &icons::MONITOR,
            &group.computers,
            p.ink_3,
            p.ink_2,
        ))
}
