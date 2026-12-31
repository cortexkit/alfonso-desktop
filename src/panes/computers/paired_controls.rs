//! The paired computer's permission switches. Giving a device permission is
//! still a physical hold; pressing the switch only shows the hold button.

use std::rc::Rc;

use alfonso_core::panes::computers::actions::{self as rules_access, AccessStatus};
use alfonso_core::panes::computers::{self as rules, Control, Detail, Switch, SwitchTone};
use alfonso_core::wire::Op;
use alfonso_core::wire::device_access::Aggregate;
use alfonso_core::wire::remote_pairing::Class;
use rune::{El, Key, Mods, Tx, col, row, text};

use super::{
    actions::{self, Access, AccessInput},
    control_if, device_access, remote,
};
use crate::state::{App, InWindow, WindowId};
use crate::ui::{
    action::Size,
    scale::{COMPUTER_PERMISSION, COMPUTER_PERMISSION_REVIEW, META, S2, S8},
};

pub(super) fn draw(
    s: &InWindow,
    pane: u64,
    id: &str,
    detail: &mut Detail,
    off: bool,
) -> Option<El> {
    let caption = detail.sharing_caption.take()?;
    let p = &s.palette;
    let changes = rules_access::computer_changes(&s.data.computers, id);
    let shares_busy = s.data.computers.sharing.is_some();
    let permissions_busy = s
        .data
        .remote_pairing
        .sending(Op::CallosumRemotePairingPermissionSet);
    let status = rules_access::permission_status(&s.data.remote_pairing, id);
    let permissions = permissions(s, id, std::mem::take(&mut detail.permissions));
    let change = s
        .panes
        .computers
        .last_permission
        .as_ref()
        .filter(|(computer, _)| computer == id)
        .map(|(_, key)| key.as_str());
    let failed_share = s
        .panes
        .computers
        .last_share
        .as_ref()
        .filter(|(computer, ..)| computer == id)
        .map(|(_, module, share)| (module.as_str(), share.as_str()));
    let mut group = col().min_w(0.).child(
        crate::panes::flows::caption(&caption, p)
            .min_w(0.)
            .wrap_anywhere()
            .pb(S2),
    );
    for (index, (share, item)) in std::mem::take(&mut detail.switches).into_iter().enumerate() {
        let share_id = (share.module.as_str(), share.share.as_str());
        let sending = changes.sharing == Some(share_id);
        let failed = failed_share.map_or(index == 0, |failed| failed == share_id);
        let enabled = !off && !shares_busy;
        let key = share_key(pane, id, &share.module, &share.share);
        let face = if matches!(item.tone, SwitchTone::Review) && !sending {
            control_if(item.action, &item.control, Size::Compact, enabled, p)
                .label(format!("Review {}", item.label))
        } else {
            switch_face(s, &item, !off && (!shares_busy || sending), sending)
        };
        let id = id.to_owned();
        let face = bind(face, key, enabled, move |s, tx| {
            clear_ready(s, pane, tx);
            actions::share(s, &id, share.clone(), tx);
        });
        let failure = failed.then_some(changes.sharing_failure).flatten();
        group = group.child(line_with(s, &item, face, failure.map(|why| (why, true))));
    }
    let mut permissions = permissions.into_iter().peekable();
    while let Some((target, item)) = permissions.next() {
        let key = target.key();
        let relevant =
            change == Some(key.as_str()) || (change.is_none() && permissions.peek().is_none());
        let sending = relevant && matches!(status, AccessStatus::Changing);
        let feedback = if relevant {
            match &status {
                AccessStatus::Changing => Some((rules_access::SYSTEM_PROMPT, false)),
                AccessStatus::Failed(reason) => Some((reason.as_str(), true)),
                AccessStatus::Ready => None,
            }
        } else {
            None
        };
        let enabled = !off && !permissions_busy;
        let ready = ready(s, pane) == Some(key.as_str());
        let face = if enabled
            && matches!(item.control, Control::Hold)
            && (ready || remote::held(s, &target).is_some())
        {
            hold(s, pane, &item, target)
        } else {
            let face = switch_face(s, &item, !off && (!permissions_busy || sending), sending);
            bind(face, target.button(pane), enabled, move |s, tx| {
                let Some(change) = target.change(s, tx.window_key(), pane) else {
                    return;
                };
                if change.hold.is_some() {
                    set_ready(s, pane, Some(key.clone()), tx);
                    crate::ui::focus(tx, target.button(pane));
                } else {
                    clear_ready(s, pane, tx);
                    let press = actions::press_kind(s, &key, tx);
                    actions::access(s, pane, target.clone(), AccessInput::Press, press, tx);
                }
            })
        };
        group = group.child(line_with(s, &item, face, feedback));
    }
    Some(group)
}

fn permissions(
    s: &App,
    id: &str,
    items: Vec<(Class, Switch)>,
) -> impl Iterator<Item = (Access, Switch)> + use<> {
    let computer =
        rules::introductions::computer_switch(&s.data.computers, id, false, super::local_name(s));
    let id = id.to_owned();
    let extra = computer.map(|item| (Access::Computers(id.clone()), item));
    items
        .into_iter()
        .map(move |(class, item)| (Access::Permission(id.clone(), class), item))
        .chain(extra)
}

fn line_with(s: &InWindow, item: &Switch, face: El, feedback: Option<(&str, bool)>) -> El {
    let p = &s.palette;
    col()
        .min_w(0.)
        .gap(S2)
        .child(
            row()
                .min_w(0.)
                .shrink()
                .gap(S8)
                .center_y()
                .min_h(32.)
                // Two lines get the room above and below that one line has.
                .py(if item.note.is_some() { S8 } else { 0. })
                .child(
                    col()
                        .min_w(0.)
                        .shrink()
                        .grow(1.)
                        .child(
                            text(item.label.as_str())
                                .font(COMPUTER_PERMISSION)
                                .color(p.ink)
                                .wrap_anywhere(),
                        )
                        .children(
                            item.note
                                .map(|note| text(note).font(META).color(p.ink_3).wrap()),
                        )
                        .children(matches!(item.tone, SwitchTone::Review).then(|| {
                            text(item.status)
                                .font(COMPUTER_PERMISSION_REVIEW)
                                .color(p.page_warning)
                                .wrap()
                        })),
                )
                .child(face),
        )
        .children(feedback.map(|(words, refused)| {
            text(words)
                .font(META)
                .color(if refused {
                    p.write_failure(words)
                } else {
                    p.ink_3
                })
                .wrap()
        }))
}

fn switch_face(s: &InWindow, item: &Switch, enabled: bool, sending: bool) -> El {
    let state = match item.tone {
        SwitchTone::Off => Aggregate::Off,
        SwitchTone::On | SwitchTone::Review => Aggregate::On,
    };
    device_access::switch_face(&s.palette, state, false, !enabled || sending)
        .label(&item.label)
        .opacity(if sending { 0.45 } else { 1. })
}

pub(super) fn activation(key: &Key) -> Option<&'static str> {
    match key {
        Key::Enter => Some("Enter"),
        Key::Text(text) if text == " " => Some("Space"),
        _ => None,
    }
}

fn bind(face: El, key: String, enabled: bool, press: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let face = face.key(key.clone()).focusable(enabled);
    if !enabled {
        return face.disabled(true);
    }
    let press = Rc::new(press);
    let pointer = press.clone();
    face.focus_on_press()
        .on_press(move |s: &mut App, tx: &mut Tx| pointer(s, tx))
        .on_key(move |s: &mut App, event, tx| {
            if tx.focused() != Some(&key)
                || event.mods != Mods::default()
                || activation(&event.key).is_none()
            {
                return false;
            }
            if !tx.key_repeat() {
                press(s, tx);
            }
            true
        })
}

fn ready<'a>(s: &'a InWindow<'_>, pane: u64) -> Option<&'a str> {
    s.window()
        .panes
        .computers
        .panes
        .get(&pane)?
        .permission_ready
        .as_deref()
}

fn set_ready(s: &mut App, pane: u64, key: Option<String>, tx: &mut Tx) -> bool {
    let own = &s.windows.get(tx.window_key()).panes.computers;
    if own
        .panes
        .get(&pane)
        .and_then(|pick| pick.permission_ready.as_ref())
        == key.as_ref()
    {
        return false;
    }
    let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
    own.panes.entry(pane).or_default().permission_ready = key;
    tx.instant();
    true
}

pub(super) fn clear_ready(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    set_ready(s, pane, None, tx)
}

fn hold(s: &InWindow, pane: u64, item: &Switch, target: Access) -> El {
    let key = target.key();
    let pointer = key.clone();
    let button = target.button(pane);
    remote::hold_control(s, pane, item.action, target.clone())
        .focus_on_press()
        .label(format!(
            "{}: {}",
            remote::hold_words(s, item.action, &target),
            item.label
        ))
        .on_any_press(move |s: &mut App, _, at: rune::PointerEvent, tx| {
            if !(0. ..=at.w).contains(&at.x) || !(0. ..=at.h).contains(&at.y) {
                clear_ready(s, pane, tx);
                s.cancel_computer_hold(&pointer, tx);
            }
        })
        .on_key(move |s: &mut App, event, tx| {
            if tx.focused() != Some(&button) || event.mods != Mods::default() {
                return false;
            }
            if event.key == Key::Escape {
                return clear_ready(s, pane, tx) | s.cancel_computer_hold(&key, tx);
            }
            let Some(input) = activation(&event.key) else {
                return false;
            };
            if !tx.key_repeat() {
                let press = s.key_press(tx);
                actions::access(
                    s,
                    pane,
                    target.clone(),
                    AccessInput::Key(input.into()),
                    press,
                    tx,
                );
            }
            true
        })
}

fn share_key(pane: u64, id: &str, module: &str, share: &str) -> String {
    format!("computers-{pane}-share-{id}-{module}-{share}")
}

pub(super) fn add_key(pane: u64, id: &str) -> String {
    format!("computers-{pane}-add-to-{id}")
}

pub(super) fn tab_stops(s: &App, window: WindowId, pane: u64) -> Vec<String> {
    if super::unpair::question(s, window, pane).is_some() {
        return Vec::new();
    }
    let Some(id) = super::visible_open(s, window, pane) else {
        return Vec::new();
    };
    let Some(computer) = super::pairing::computer(s, id) else {
        return Vec::new();
    };
    if computer.state != "paired"
        || super::removal::on_way(s, id)
        || s.panes.computers.account.pairings_ended.contains(id)
        || super::onward::view(s, window, pane, computer).is_some()
    {
        return Vec::new();
    }
    let mut keys = Vec::new();
    let device = rules::details(s.data.computers.inventory.as_ref(), id);
    if s.data.computers.sharing.is_none() {
        keys.extend(
            device
                .and_then(|device| device.shares.as_ref())
                .into_iter()
                .flatten()
                .map(|share| share_key(pane, id, &share.module, &share.share)),
        );
    }
    if device.is_some()
        && !s
            .data
            .remote_pairing
            .sending(Op::CallosumRemotePairingPermissionSet)
    {
        let items = rules::permission_switches(device, false, super::local_name(s));
        keys.extend(permissions(s, id, items).map(|(target, _)| target.button(pane)));
    }
    if !s.panes.computers.adding_open(&s.data.remote_pairing) {
        keys.push(add_key(pane, id));
    }
    keys
}
