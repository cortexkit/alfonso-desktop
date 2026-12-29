//! "Move … to another computer": the small dialog that asks which of the
//! person's other computers keeps a sign-in from now on. Opening it and
//! choosing send nothing. Its one button names the computer, and its press
//! sends the one call, through the input gate, only while the sign-in and
//! every computer listed still read as they were drawn.
//!
//! It stays open while the vault makes the move, which can wait for the
//! person's own check of this computer, and says here why the vault didn't. It
//! closes once the vault's list says that the sign-in went; the row says the
//! rest. Closed before that, it stops nothing.

use alfonso_core::sign_ins::moving::{self as rules, Computer, Face, Stands};
use alfonso_core::sign_ins::state::RowKey;
use alfonso_core::sign_ins::uses::Listing;
use alfonso_core::wire::connectors::Connector;
use rune::{Cursor, El, Key, KeyEvent, Mods, Tx, col, el, row, text};

use super::{computers, move_key, offered, refused, stop_key};
use crate::dialog::one_holder::Held;
use crate::dialog::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, foot_action};
use crate::holder::pane_key;
use crate::icons;
use crate::panes::sign_ins::actions;
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{BODY, RADIUS_CARD, S4, S8, S10, S12, S16, TEXT, TITLE};
use crate::ui::tick::round_mark;

/// The dialog's width.
const WIDTH: f32 = 480.;
/// The widest the button that names the computer grows; a longer name is cut
/// there and stands whole in the list.
const BUTTON_WIDTH: f32 = 300.;
/// The line heights of a computer's name and of the line under it.
const NAME_LINE: f32 = 18.;
const NOTE_LINE: f32 = 17.;

pub(crate) const CANCEL: &str = "move-sign-in-cancel";
pub(crate) const MOVE: &str = "move-sign-in-move";

/// The row of the computer with the member id `member`.
pub(crate) fn choice_key(member: &str) -> String {
    format!("move-sign-in-to-{member}")
}

pub struct Opened {
    /// The pane and the listing the dialog was opened from.
    pane: u64,
    at: Listing,
    /// The computer the person chose, by its member id.
    picked: Option<String>,
    /// What the dialog shows, and the row it is about as it was listed then.
    drawn: Face,
    row: RowKey,
    /// How many times what the dialog shows has changed. Each press is drawn
    /// for one revision and acts in no other.
    revision: u64,
    opening: u64,
}

impl Opened {
    /// The sign-in's id in the vault.
    pub(crate) fn id(&self) -> &str {
        &self.at.id
    }

    /// What has the keyboard once the dialog closes: the button it was opened
    /// with, the one that took its place, or the page.
    pub(crate) fn return_focus(&self, s: &App) -> String {
        match listed(s, self.id()) {
            Some(row) if row.moving.is_some() => stop_key(self.pane, &self.at),
            Some(row) if rules::movable(row) => move_key(self.pane, &self.at),
            _ => pane_key(self.pane),
        }
    }

    /// Whether the dialog has nothing left to do or to say: the sign-in is on
    /// its way or gone from here, and no refusal waits to be read.
    pub(crate) fn over(&self, s: &App) -> bool {
        let vault = &s.panes.sign_ins.vault;
        let waits = vault.move_under_way(self.id()).is_some();
        let row = listed(s, self.id());
        let says = row.is_some_and(|row| refused(s, row).is_some());
        !waits && !says && !row.is_some_and(rules::movable)
    }
}

fn listed<'a>(s: &'a App, id: &str) -> Option<&'a Connector> {
    let rows = s.panes.sign_ins.vault.rows()?;
    rows.iter().find(|row| row.id == id)
}

/// What the dialog for the sign-in `id` shows now, with `picked` chosen. None
/// once the vault doesn't list it any more.
fn face(s: &App, id: &str, picked: Option<&str>) -> Option<(Face, RowKey)> {
    let vault = &s.panes.sign_ins.vault;
    let row = listed(s, id)?;
    let names = vault.names();
    let sent = vault.move_under_way(id);
    let stands = Stands {
        name: names.name(row),
        who: names.account(row).or_else(|| names.label(row)),
        picked,
        sent_to: sent.map(|step| step.to.as_str()),
        movable: rules::movable(row),
        // Not dimmed while the list is only read again: a press then is
        // refused by the vault's state, as on the page's other buttons.
        ready: vault.list_failure().is_none() && offered(s),
        notice: refused(s, row),
    };
    Some((Face::new(stands, computers(s)), vault.row_key(id)?))
}

fn opened(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.find(window)?.dialog.as_ref()? {
        Dialog::MoveSignIn(opened) => Some(opened),
        _ => None,
    }
}

/// The dialog in the window `tx` runs in, while it shows `revision` and all of
/// it still reads so: a computer that changed since, or the sign-in, ends what
/// was drawn before.
fn current<'a>(s: &'a App, revision: u64, tx: &Tx) -> Option<&'a Opened> {
    let opened = opened(s, s.windows.id_of(tx.window_key()))?;
    let (now, row) = face(s, opened.id(), opened.picked.as_deref())?;
    (opened.revision == revision && now == opened.drawn && row == opened.row).then_some(opened)
}

/// Whether some window shows this dialog for the sign-in `id`, so that a
/// refusal is said there and not under the row.
pub(super) fn open_for(s: &App, id: &str) -> bool {
    let held = Held::MoveSignIn(id.to_owned());
    let mut windows = s.windows.ids().into_iter();
    windows.any(|window| s.window_holds(&held, window))
}

/// Opens the dialog for the listing `at` over the window `tx` runs in. When
/// another window holds it, that window comes forward instead.
pub(super) fn open(s: &mut App, pane: u64, at: &Listing, tx: &mut Tx) {
    if tx.key_repeat() || s.forward_to_holder(&Held::MoveSignIn(at.id.clone()), tx) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let shown = s.windows.get(window);
    if shown.dialog.is_some() || shown.menu.is_some() {
        return;
    }
    // What the last try came to was read under the row.
    if refused_before(s, &at.id) {
        s.panes.sign_ins.vault.forget_move_refusal(&at.id);
    }
    if show(s, window, pane, at) {
        tx.instant();
    }
}

fn refused_before(s: &App, id: &str) -> bool {
    let vault = &Shown::peek(&s.panes.sign_ins).vault;
    vault.move_said(id).is_some()
}

fn show(s: &mut App, window: WindowId, pane: u64, at: &Listing) -> bool {
    let Some((drawn, row)) = face(s, &at.id, None) else {
        return false;
    };
    let opened = Opened {
        pane,
        at: at.clone(),
        picked: None,
        drawn,
        row,
        revision: 0,
        opening: crate::dialog::next_opening(),
    };
    s.open_dialog(window, Dialog::MoveSignIn(Box::new(opened)));
    true
}

/// Opens the dialog over a scene's window, which only looks: nothing it shows
/// can send.
pub(crate) fn open_in_scene(s: &mut App, at: &Listing) {
    let scene = s.windows.id_of(crate::state::SCENE);
    show(s, scene, 1, at);
}

/// The dialog in `window` goes: a refusal it said was read there.
pub(crate) fn closing(s: &mut App, window: WindowId) {
    let Some(id) = opened(s, window).map(|opened| opened.id().to_owned()) else {
        return;
    };
    if refused_before(s, &id) {
        s.panes.sign_ins.vault.forget_move_refusal(&id);
    }
}

/// Words again what each open dialog shows once anything in it changed. A draw
/// only reads, so the poll does this.
pub(crate) fn poll(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        changed |= follow(s, window);
    }
    changed
}

fn follow(s: &mut App, window: WindowId) -> bool {
    let Some(held) = opened(s, window) else {
        return false;
    };
    let Some((drawn, row)) = face(s, held.id(), held.picked.as_deref()) else {
        return false;
    };
    if drawn == held.drawn && row == held.row {
        return false;
    }
    if let Some(Dialog::MoveSignIn(opened)) = s.windows.get_mut(window).dialog.as_mut() {
        opened.drawn = drawn;
        opened.row = row;
        opened.revision += 1;
    }
    true
}

/// Chooses the computer `member`, as the dialog's `revision` showed it. It
/// sends nothing.
fn pick(s: &mut App, member: &str, revision: u64, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let can = current(s, revision, tx).is_some_and(|opened| {
        let mut computers = opened.drawn.computers.iter();
        computers.any(|one| one.member == member && opened.drawn.can_pick(one))
    });
    let window = s.windows.id_of(tx.window_key());
    if can && let Some(Dialog::MoveSignIn(opened)) = s.windows.get_mut(window).dialog.as_mut() {
        opened.picked = Some(member.to_owned());
        follow(s, window);
        tx.instant();
    }
}

/// The button's press, drawn for the dialog's `revision`: the one call, for
/// the computer the button names.
fn send(s: &mut App, revision: u64, tx: &mut Tx) {
    let Some((row, to)) = current(s, revision, tx).and_then(|opened| {
        let to = opened.drawn.target()?.member.clone();
        Some((opened.row.clone(), to))
    }) else {
        return;
    };
    actions::control(s, MOVE, tx, |state, input| {
        state.vault.press_move(&row, &to, input)
    });
    let window = s.windows.id_of(tx.window_key());
    follow(s, window);
    tx.instant();
}

/// Space on a focused computer chooses it, as Return and a press do; Up and
/// Down move between the ones that can be chosen. Escape is left to the modal,
/// which closes the dialog and sends nothing.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(opened) = opened(s, s.windows.id_of(tx.window_key())) else {
        return false;
    };
    let revision = opened.revision;
    let able: Vec<String> = opened
        .drawn
        .computers
        .iter()
        .filter(|one| opened.drawn.can_pick(one))
        .map(|one| one.member.clone())
        .collect();
    let focused = tx.focused().map(str::to_owned);
    let Some(at) = able
        .iter()
        .position(|member| focused.as_deref() == Some(choice_key(member).as_str()))
    else {
        return false;
    };
    match &ev.key {
        Key::Text(space) if space == " " => {
            pick(s, &able[at], revision, tx);
            true
        }
        Key::Down if at + 1 < able.len() => {
            crate::ui::focus(tx, choice_key(&able[at + 1]));
            true
        }
        Key::Up if at > 0 => {
            crate::ui::focus(tx, choice_key(&able[at - 1]));
            true
        }
        _ => false,
    }
}

/// Draws the dialog: why the last press moved nothing, what moving a sign-in
/// changes, the computers, that this computer may ask who it is, and Cancel
/// and the button that names the computer.
pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let face = &opened.drawn;
    let notice = face.notice.as_deref().map(|words| notice(s, words));
    let quiet = |words: &str| {
        text(words.to_owned())
            .font(TEXT.lh(NOTE_LINE))
            .color(p.ink_3)
            .min_w(0.)
            .wrap_anywhere()
    };
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12)
        .children(notice)
        .child(
            col()
                .min_w(0.)
                .gap(S4)
                .children(face.who.as_deref().map(quiet))
                .child(
                    text(rules::LEAD)
                        .font(BODY)
                        .color(p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                ),
        )
        // A press drawn for an earlier revision lands on no handler: Rune
        // sends pointer-up to the path pressed, and this parent's name
        // changes with each revision while each row keeps its own.
        .child(
            col()
                .key(format!(
                    "move-sign-in-{}-{}",
                    opened.opening, opened.revision
                ))
                .w_full()
                .min_w(0.)
                .child(list(s, face, opened.revision)),
        )
        .children((face.open || face.under_way).then(|| quiet(rules::MAY_ASK)));
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.hide_escape_hint();
    let leave = if face.open && !face.under_way {
        rules::CANCEL
    } else {
        rules::CLOSE
    };
    foot.actions
        .push(foot_action(s, CANCEL, leave, Weight::Plain).bind(|button| {
            button
                .cursor(Cursor::Pointer)
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(|s: &mut App, tx: &mut Tx| crate::dialog::close(s, tx))
        }));
    if face.open || face.under_way {
        foot.actions.push(move_button(s, opened));
    }
    Frame {
        width: WIDTH,
        label: face.title.clone(),
        ground: Ground::Flat(p.sheet),
        // The keyboard starts on the dialog itself, never on its button, so a
        // Return meant for something else moves nothing.
        focus_surface: true,
        scroll: true,
        head: Head::new(s, &face.title),
        body,
        foot,
    }
}

fn notice(s: &App, words: &str) -> El {
    let p = &s.palette;
    row()
        .key("move-sign-in-notice")
        .role("status")
        .label(words.to_owned())
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .padding(S10)
        .radius(RADIUS_CARD)
        .fill(p.ask_wash)
        .child(
            el().pt(1.)
                .child(icon(&icons::CIRCLE_ALERT, 16., p.ask_ink))
                .a11y_hidden(),
        )
        .child(
            text(words.to_owned())
                .font(BODY)
                .color(p.ask_ink)
                .min_w(0.)
                .shrink()
                .wrap()
                .a11y_hidden(),
        )
}

/// The button that names the computer, dimmed and taking no press until one
/// that can take the sign-in is chosen, and "Moving…" while the vault makes
/// the move.
fn move_button(s: &App, opened: &Opened) -> FootAction {
    let (face, revision) = (&opened.drawn, opened.revision);
    let ready = face.target().is_some();
    let (control, width) = action::draw(
        &s.palette,
        &face.button,
        Weight::Primary,
        Size::Form,
        None,
        BUTTON_WIDTH,
    );
    let control = control.key(MOVE);
    let control = if ready {
        control
            .cursor(Cursor::Pointer)
            .focusable(true)
            .tab_index(BODY_TAB)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| send(s, revision, tx))
    } else {
        control
            .disabled(true)
            .focusable(false)
            .cursor(Cursor::Default)
            .opacity(0.42)
    };
    FootAction::fixed(control, width).for_review(opened.opening, revision, None, None, ready)
}

/// The computers, each a radio button.
fn list(s: &App, face: &Face, revision: u64) -> El {
    let p = &s.palette;
    let count = face.computers.len();
    col()
        .key("move-sign-in-computers")
        .role("radiogroup")
        .label(rules::COMPUTERS)
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CARD + 1.)
        .fill(p.raised)
        .border(1., p.rule_2)
        .border_layout()
        .children(
            face.computers.iter().enumerate().map(|(at, computer)| {
                choice(s, face, computer, revision, [at == 0, at + 1 == count])
            }),
        )
}

fn choice(
    s: &App,
    face: &Face,
    computer: &Computer,
    revision: u64,
    [first, last]: [bool; 2],
) -> El {
    let p = &s.palette;
    let chosen = face.to.as_deref() == Some(&computer.member);
    let can = face.can_pick(computer);
    let line = computer.line();
    let row = row()
        .key(choice_key(&computer.member))
        .role("radio")
        .label(format!("{}, {line}", computer.name))
        .checked(chosen)
        .disabled(!can)
        .focusable(can)
        .tab_index(BODY_TAB)
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S10)
        .px(S12)
        .py(S10)
        // The chosen one's wash keeps to the list's round corners.
        .corners([
            if first { RADIUS_CARD } else { 0. },
            if first { RADIUS_CARD } else { 0. },
            if last { RADIUS_CARD } else { 0. },
            if last { RADIUS_CARD } else { 0. },
        ])
        .fill(if chosen { p.sheet_2 } else { p.raised })
        .border_sides([0., 0., if last { 0. } else { 1. }, 0.], p.rule)
        .border_layout()
        .child(round_mark(p, chosen, computer.can_take()))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .a11y_hidden()
                .child(
                    text(computer.name.clone())
                        .font(TITLE.lh(NAME_LINE))
                        .color(if computer.can_take() { p.ink } else { p.ink_3 })
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(
                    text(line)
                        .font(TEXT.lh(NOTE_LINE))
                        .color(p.ink_3)
                        .min_w(0.)
                        .wrap_anywhere(),
                ),
        );
    if can {
        let member = computer.member.clone();
        row.cursor(Cursor::Pointer)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| pick(s, &member, revision, tx))
    } else {
        row.cursor(Cursor::Default)
    }
}
