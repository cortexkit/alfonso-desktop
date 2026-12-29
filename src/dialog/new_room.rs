//! The New room dialog holds a title field and draws the choices core gives it.

use std::rc::Rc;

use alfonso_core::model::Model;
use alfonso_core::panes::rooms::{
    NEW_ROOM,
    creation::{self, Create, Draft, Policy},
};
use alfonso_core::wire::{
    attempt,
    rooms::{NotCreated, NotDone, shared::Receipt},
};
use rune::{
    Cursor, El, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, WakeKey, col, el, row,
    text_input,
};

use crate::panes::LINE_HEIGHT;
use crate::shown::Shown;
use crate::source::{Data, screen_reader::Target};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::choice_card::{Card, Mark, form_choice};
use crate::ui::tick::tick_box;
use crate::ui::{REGULAR, SEMIBOLD, avatar, form_edge, form_field};

use super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Hint, Weight, form_button, words};
use crate::ui::scale::{CLEAR, CONTROL_FIELD, RADIUS_CARD, S4, S8, S10, S16};

const TITLE: &str = "room-title";
const LIST: &str = "room-invite-agents";
const LIST_FRAME: &str = "room-invite-frame";
const CREATE: &str = "create-room";
const CANCEL: &str = "create-room-cancel";
/// Wide enough for the two choices of who may join to say their sentence on
/// one line each.
const WIDTH: f32 = 496.;
/// Each window's one wake for the end of the wait the room hub asked of
/// its New room form. Any number no other wake in the window uses.
const WAKE: WakeKey = WakeKey::new(0x524f_4f4d_4d41_4b45);

/// A New room showing in this window, with its own editor and reply to wait for.
pub struct Opened {
    title: TextEdit,
    draft: Draft,
    sending: Option<String>,
}

impl Opened {
    /// Whether the person filled something in and no room is made of it.
    pub(super) fn holds_changes(&self) -> bool {
        self.sending.is_none() && self.draft.filled(&self.title.text)
    }
}

/// Opens the form; no request is sent until Create passes the gate.
pub fn open(s: &mut App, which: impl Which) {
    s.open_dialog(
        which,
        Dialog::NewRoom(Box::new(Opened {
            title: TextEdit::new(""),
            draft: Draft::new(attempt().1),
            sending: None,
        })),
    );
}

fn opened(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::NewRoom(opened)) => Some(opened),
        _ => None,
    }
}

/// Whether `dialog` is the form that sent the room `id`.
fn sent(dialog: &Dialog, id: &str) -> bool {
    matches!(dialog, Dialog::NewRoom(opened) if opened.sending.as_deref() == Some(id))
}

/// The New room form the window `window` shows, if any.
fn form_in(s: &App, window: WindowId) -> Option<&Opened> {
    match &*s.windows.get(window).dialog {
        Some(Dialog::NewRoom(opened)) => Some(opened),
        _ => None,
    }
}

/// A press on Create, or Return in the title. The person's own pointer or
/// keyboard creates the room at once; any other press first asks the
/// system to confirm it (the computer check), and the room is created once
/// that is confirmed, if the form still holds what was pressed
/// ([`crate::source::screen_reader::perform`]).
fn create(s: &mut App, tx: &mut Tx) {
    let press = s.press_kind(CREATE, tx);
    let window = s.windows.id_of(tx.window_key());
    let Some(dialog) = opened(s, window) else {
        return;
    };
    // A blank title says why before anything is asked; a refused press, or
    // one while the room is on its way, does nothing. The request built
    // here is the one the confirmed press sends.
    let Create::Ready { operation, params } = dialog.draft.prepare(&dialog.title.text, press)
    else {
        return;
    };
    // An Alfonso picked to invite who has since left the fleet, or whose
    // name the fleet's own list no longer gives as shown, makes Create
    // offer nothing: the press asks, says and sends nothing.
    let Some(reviewed) = form_in(s, window)
        .and_then(|form| form.draft.review(&form.title.text, &s.model, &s.data.fleet))
    else {
        return;
    };
    let reviewed = Rc::new(reviewed);
    // Each arrival that changes the fleet is compared with the names the
    // form showed; one that leaves the fleet as it was costs one comparison
    // of versions.
    let mut seen = Shown::version(&s.data.fleet);
    let arrival = {
        let reviewed = Rc::clone(&reviewed);
        move |data: &Data, _: &Model| {
            let version = Shown::version(&data.fleet);
            if version == seen {
                return true;
            }
            seen = version;
            reviewed.named_in(&data.fleet)
        }
    };
    let id = operation.target.clone();
    // The same form, opened once, still holds exactly what was pressed, and
    // its invitees are still shown and listed under the same names. The
    // comparison only borrows.
    let current = move |s: &App, owner: WindowId| {
        let form = form_in(s, owner)?;
        form.draft
            .still(&form.title.text, &reviewed, &s.model, &s.data.fleet)
            .then(|| operation.clone())
    };
    crate::source::screen_reader::perform(
        s,
        tx,
        CREATE,
        creation::CHECK.into(),
        press,
        Target::new(current, arrival),
        move |s, _| {
            let dialog = opened(s, window).expect("the form the press was reviewed in");
            dialog.draft.sent();
            dialog.sending = Some(id.clone());
            s.room_create(&id, params);
        },
    );
}

/// Shows the answer only in the form that asked, even if another one is now open.
pub fn finished(s: &mut App, id: &str, title: &str, result: Result<Receipt, NotCreated>) {
    let result = result.map(|receipt| {
        let room = receipt.room_id.clone();
        s.data
            .room_pending_creates
            .accepted(&s.data.rooms, receipt, title.into(), id.into());
        room
    });
    // The reply goes back to the window whose dialog sent it, wherever the
    // keyboard is now and whether or not another dialog covers it; once that
    // dialog has closed, there is none to tell.
    let Some(window) = s.window_holding_dialog(|dialog| sent(dialog, id)) else {
        return;
    };
    // A wait the room hub asks for starts when its answer lands.
    let now = crate::gate::now(s);
    let Some(Dialog::NewRoom(dialog)) = s.dialog_in_mut(window, |dialog| sent(dialog, id)) else {
        return;
    };
    if let Some(room) = dialog.draft.finished(result, || attempt().1, now) {
        // The room opens in the window whose dialog made it.
        crate::panes::room_list::pick(s, window, room);
        s.close_dialog_that(window, |dialog| sent(dialog, id));
    } else {
        dialog.sending = None;
    }
}

/// Each window's poll: once the wait the room hub asked of this window's
/// New room form is over, Create turns on again. Nothing is sent then, and
/// no press made during the wait is kept: only a fresh press creates the
/// room. Until the wait's end the window asks for one wake at that time,
/// so a window at rest still draws Create turned on. True when Create
/// turned on.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let now = crate::gate::now(s);
    // Looked at before it is taken: taking the form to change it is a write,
    // and builds the dialog again.
    let Some(left) = form_in(s, window).and_then(|form| form.draft.wait_left(now)) else {
        return false;
    };
    if !left.is_zero() {
        tx.wake_after_key(WAKE, left);
        return false;
    }
    let dialog = opened(s, window).expect("the form whose wait ended");
    dialog.draft.end_wait(now);
    true
}

/// Gives the invite list its own arrows and toggle keys, not the title's Return.
pub fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || tx.focused() != Some(LIST) {
        return false;
    }
    let key = match &ev.key {
        Key::Up => "up",
        Key::Down => "down",
        Key::Enter => "enter",
        Key::Text(t) if t == " " => "space",
        _ => return false,
    };
    let agents = creation::agents(&s.model);
    let Some(dialog) = opened(s, tx.window_key()) else {
        return false;
    };
    let handled = dialog.draft.list_key(key, &agents);
    if handled && let Some(at) = dialog.draft.cursor {
        tx.scroll_into_view_in(LIST, format!("room-invite-agent-{at}"));
    }
    handled
}

fn caption(value: &str, ink: rune::Color) -> El {
    words(value.to_uppercase(), 10., SEMIBOLD, ink)
}

fn policy(s: &InWindow, draft: &Draft, policy: &Policy) -> El {
    let window = s.id();
    let open = policy.open;
    let selected = draft.open() == open;
    form_choice(
        s,
        Card {
            key: if open { "join-open" } else { "join-invited" }.into(),
            label: policy.label,
            detail: &[policy.detail.to_owned()],
            mark: Mark::Radio(selected),
            current: selected,
            aside: None,
            note: None,
            danger: false,
        },
        move |s: &mut App, _: &mut Tx| {
            if let Some(dialog) = opened(s, window) {
                dialog.draft.pick_policy(open);
            }
        },
    )
    .tab_index(BODY_TAB)
}

/// Draws the form's title, policy, Alfonsos and the words on its Create button.
pub(super) fn draw(s: &InWindow, dialog: &Opened) -> Frame {
    let window = s.id();
    let p = &s.palette;
    let field = text_input(
        &dialog.title,
        TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT),
    );
    let field = form_field(field, p)
        .key(TITLE)
        .label(creation::TITLE)
        .single_line()
        .placeholder(creation::TITLE, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .h(CONTROL_FIELD)
        .align_y(rune::Align::Center)
        .w_full()
        .px(S10)
        .tab_index(BODY_TAB)
        .autofocus()
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| opened(s, window).map(|opened| &mut opened.title))
        })
        // Each change to the title's text counts, an undo too, so a computer
        // check waiting on Create ends even when the words come back the same.
        // Moving the caret changes no text and leaves the check waiting.
        .on_input_change(move |s: &mut App, _| {
            if let Some(dialog) = opened(s, window) {
                dialog.draft.title_edited();
            }
        })
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.key != Key::Enter || ev.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                create(s, tx);
            }
            true
        });
    let draft = &dialog.draft;
    let agents = creation::agents(&s.model);
    let height = (8. + 32. * agents.len() as f32).min(240.);
    let seat = col()
        .w_full()
        .min_w(0.)
        .padding(S4)
        .children(agents.iter().enumerate().map(|(at, agent)| {
            let selected = draft.invited(&agent.id);
            let id = agent.id.clone();
            row()
                .key(format!("room-invite-agent-{at}"))
                .role("checkbox")
                .label(creation::invite_label(&agent.name))
                .checked(selected)
                .focusable(false)
                .h(32.)
                .w_full()
                .min_w(0.)
                .center_y()
                .px(S8)
                .gap(S8)
                .radius(6.)
                .fill(if draft.cursor == Some(at) {
                    p.sheet_2
                } else {
                    p.sheet
                })
                .hover(p.sheet_2)
                .cursor(Cursor::Pointer)
                .child(tick_box(p, selected, true))
                .child(avatar(s, agent, 20.))
                .child(
                    words(agent.name.clone(), 12.5, REGULAR, p.ink)
                        .truncate()
                        .shrink(),
                )
                .on_press(move |s: &mut App| {
                    if let Some(dialog) = opened(s, window) {
                        dialog.draft.toggle(&id);
                    }
                })
        }));
    let list = col()
        .key(LIST)
        .role("list")
        .label(creation::AGENTS)
        .focusable(true)
        .tab_index(BODY_TAB)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .child(seat);
    // The edge stands round the list, not on it: a list that scrolls fades
    // where it goes on, and its own edge would fade away with its rows.
    let list = col()
        .key(LIST_FRAME)
        .w_full()
        .h(height)
        .min_h(0.)
        .shrink()
        .radius(RADIUS_CARD)
        .border(1., form_edge(p))
        .border_layout()
        .child(list);
    let hints: [Hint; 3] = [
        (&["↑", "↓"], creation::MOVE_INVITEE_HINT),
        (&["Space", "Return"], creation::TOGGLE_INVITEE_HINT),
        (&["Return"], creation::CREATE_HINT),
    ];
    let mut foot = Foot::new(hints);
    foot.cancel = true;
    foot.actions.push(form_button(
        s,
        CANCEL,
        creation::CANCEL,
        Weight::Plain,
        super::close_pressed,
    ));
    // While the room hub's asked-for wait lasts, Create is drawn off and
    // takes no press: a press then would only be turned away again.
    let held = draft.held();
    foot.actions.push(
        form_button(
            s,
            CREATE,
            draft.button(s.data.room_list_hub.is_some()),
            if held {
                Weight::Preparing
            } else {
                Weight::Primary
            },
            create,
        )
        .bind(|button| {
            if held {
                button
                    .disabled(true)
                    .focusable(false)
                    .cursor(Cursor::Default)
            } else {
                button
            }
        }),
    );
    Frame {
        width: WIDTH,
        label: NEW_ROOM.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, NEW_ROOM),
        body: col()
            .w_full()
            .padding(S16)
            .gap(14.)
            .child(field)
            .child(
                // Each caption keeps clear of the choices under it.
                col()
                    .w_full()
                    .gap(CLEAR)
                    .child(caption(creation::JOIN, p.ink_3))
                    .child(
                        row().w_full().min_w(0.).equal_columns(2).gap(S8).children(
                            creation::POLICIES
                                .iter()
                                .map(|choice| policy(s, draft, choice)),
                        ),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .gap(CLEAR)
                    .child(
                        row()
                            .w_full()
                            .min_w(0.)
                            .center_y()
                            .child(caption(creation::AGENTS, p.ink_3))
                            .child(el().grow(1.))
                            .child(words(draft.invited_count(), 11., REGULAR, p.ink_3)),
                    )
                    .child(list),
            )
            .children(
                draft
                    .note()
                    .map(|note| words(note, 12., REGULAR, p.write_failure(note))),
            ),
        foot,
    }
}

/// Opens a filled form for a picture, without passing through any send path.
pub fn scene(s: &mut App, title: &str, refusal: Option<&str>) {
    let agents = creation::agents(&s.model);
    open(s, s.windows.first_id());
    let dialog = opened(s, s.windows.first_id()).expect("the room form was just opened");
    dialog.title = TextEdit::new(title);
    dialog.draft.pick_policy(true);
    for agent in agents.iter().take(2) {
        dialog.draft.toggle(&agent.id);
    }
    if let Some(reason) = refusal {
        let now = crate::gate::now(s);
        let dialog = opened(s, s.windows.first_id()).expect("the room form was just opened");
        dialog.draft.finished(
            Err(NotDone::Refused(reason.to_string()).into()),
            || attempt().1,
            now,
        );
    }
}

#[cfg(test)]
mod tests;
