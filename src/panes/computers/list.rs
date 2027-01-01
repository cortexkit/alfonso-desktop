//! The computer rows share a single surface. Rune builds only those near the viewport.

use std::rc::Rc;

use alfonso_core::panes::computers::account_only::Row;
use alfonso_core::panes::computers::pairing as pairing_rules;
use alfonso_core::panes::computers::{self as rules, Disclosure, Fold, Link, Mark, ThisComputer};
use alfonso_core::wire::computers::Candidate;
use rune::{Cursor, El, GrowthSpec, TextStyle, col, el, row, text};

use super::{
    Storyboard, account_only, computer_detail, cursor, disclose, local_name, narrow, pane_key,
    remote, toggle_removed,
};
use crate::dialog::frame_text;
use crate::icons::{CHEVRON_DOWN, CHEVRON_RIGHT, COPY};
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::computer_name;
use crate::ui::scale::{CONTROL_CHIP, RADIUS_CONTROL, S4, S6, S8, S10, S12, TEXT};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon, key_cap, pressable};

const HEAD: f32 = 38.;
pub(super) const INSET: f32 = 14.;
const DISCLOSURE_WIDTH: f32 = 14.;
const MARK_WIDTH: f32 = 8.;
pub(super) const NAME_INSET: f32 = INSET + DISCLOSURE_WIDTH + S8 + MARK_WIDTH + S8;
pub(super) const DETAIL_INSET: f32 = 37.;
const REMOVED: &str = "removed-computers";

enum Entry {
    Here(ThisComputer),
    Account(Candidate),
    AccountOnly(String, Row),
    Adding(String, Box<alfonso_core::wire::computer_add::Row>),
    Removed(String, Fold),
}

impl Entry {
    fn id(&self) -> &str {
        match self {
            Self::Here(_) => rules::LOCAL_ROW,
            Self::Account(c) => &c.fingerprint,
            Self::AccountOnly(id, _) => id,
            Self::Adding(id, _) => id,
            Self::Removed(..) => REMOVED,
        }
    }
}

fn list_key(pane: u64) -> String {
    format!("computer-rows-{pane}")
}

/// The key of the Copy control beside the pairing id in row `id`.
pub(super) fn copy_key(pane: u64, id: &str) -> String {
    format!("computers-{pane}-copy-id-{id}")
}

pub(super) fn row_key(pane: u64, id: &str) -> String {
    format!("{}/{id}", list_key(pane))
}

fn head_key(pane: u64, id: &str) -> String {
    format!("computers-{pane}-computer-{id}")
}

pub(super) fn pairing_menu(
    s: &mut App,
    pane: u64,
    id: &str,
    point: Option<rune::PointerPress>,
    tx: &mut rune::Tx,
) -> bool {
    if super::removal::on_way(s, id)
        || !super::pairing::computer(s, id).is_some_and(|computer| computer.state == "paired")
    {
        return false;
    }
    let item = crate::menu::Item::copy(alfonso_core::menus::COPY_PAIRING_ID, id.to_owned());
    let menu = if let Some(point) = point {
        crate::menu::Opened::from_rows_at(
            [point.x, point.y],
            "Computer",
            [alfonso_core::menus::Row::Command(item)],
            |item| item,
        )
        .expect("a menu with one command")
    } else {
        crate::menu::Opened::new(head_key(pane, id), "Computer", vec![item])
    };
    menu.return_to(pane_key(pane)).show(s, tx);
    true
}

pub(super) fn rows(
    s: &InWindow,
    pane: u64,
    local: Option<ThisComputer>,
    shown: Vec<Candidate>,
    account_computers: &[Row],
    removed: Option<(String, Fold)>,
) -> Option<El> {
    let window = s.id();
    let local_network = local
        .as_ref()
        .is_some_and(|here| here.local_network_refused);
    let mut entries: Vec<_> = local.map(Entry::Here).into_iter().collect();
    let mut removed = removed.map(|(heading, fold)| Entry::Removed(heading, fold));
    let mut account_computers = account_computers
        .iter()
        .map(|one| Entry::AccountOnly(account_only::row_id(one), one.clone()));
    let mut adding: Vec<_> = super::added::entries(s, &shown)
        .into_iter()
        .map(|one| {
            let id = one
                .fingerprint
                .clone()
                .unwrap_or_else(|| format!("adding-{}", one.request));
            Entry::Adding(id, Box::new(one))
        })
        .collect();
    for computer in shown {
        if computer.state == "unavailable" {
            entries.append(&mut adding);
            entries.extend(&mut account_computers);
            entries.extend(removed.take());
        }
        // A provisional row uses the computer's own slot as soon as the
        // service lists it, and becomes the ordinary row under the same key.
        if let Some(at) = adding
            .iter()
            .position(|row| row.id() == computer.fingerprint)
        {
            entries.push(adding.remove(at));
        } else {
            entries.push(Entry::Account(computer));
        }
    }
    entries.append(&mut adding);
    entries.extend(account_computers);
    entries.extend(removed);
    if entries.is_empty() {
        return None;
    }
    // The row builders run during layout. Read the opened row's state here
    // so a kept pane refreshes when a hold, code or last-heard time changes.
    if s.window()
        .panes
        .computers
        .open(pane)
        .is_some_and(|id| id != rules::LOCAL_ROW)
    {
        let _ = (
            &*s.windows.get(window).holds,
            &*s.data.remote_pairing,
            &*s.panes.computers,
            &*s.data.main_computer,
            &*s.data.hub_commands,
            s.data.sign_ins_transport_epoch,
            s.fleet_model().now,
        );
        if let Some(id) = s.window().panes.computers.open(pane) {
            let _ = crate::source::harness_programs::paired::line(s, window, pane, id);
        }
    }
    // A pairing changes a row's summary even while the row is closed, and so
    // does removing the computer from the account.
    let _ = &*s.data.computer_pairing;
    let _ = &*s.data.device_removal;
    let _ = &*s.data.computer_add_news;
    // This computer's open row shows its name and the field that renames
    // it, from the rename's state and the field's text.
    if s.window().panes.computers.open(pane) == Some(rules::LOCAL_ROW) {
        let _ = (&*s.data.computers, &*s.panes.computers);
        // The local row is built during layout; keep the pane subscribed here.
        let _ = &*s.data.approvers;
    }
    // An open row, this computer's or a paired one's, shows its approvals
    // row, which draws from the approval keys. A typed confirmation's
    // Confirm there depends on the width its words had at the last layout,
    // read here so a resize builds the pane again.
    let approval_room = s.window().panes.computers.open(pane).and_then(|id| {
        let _ = s.data.approval_keys.seen();
        super::approvals::room(s, pane, id)
    });
    let focused = crate::panes::shows_ring(s, pane);
    let picked = cursor(s, window, pane).map(str::to_owned);
    let narrow = narrow(s, pane);
    // A long name may give way, but the connection still needs room to read.
    let status_space = crate::panes::room(pane).map_or(156., |[width, _]| (width / 3.).min(156.));
    let count = entries.len();
    let entries = Rc::new(entries);
    let keys = Rc::clone(&entries);
    let p = &s.palette;
    Some(
        col()
            .key(list_key(pane))
            .role("list")
            .label("Computers")
            .w_full()
            .min_w(0.)
            .radius(12.)
            .clip_rounded(12.)
            .fill(p.sheet)
            .border(1., p.rule)
            .border_layout()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                HEAD,
                move |_: &App, i| keys[i].id().to_owned().into(),
                move |s: &App, i| {
                    // Rune builds the rows in sight later, handing each the app.
                    let s = &InWindow::new(s, window);
                    let entry = &entries[i];
                    let id = entry.id();
                    let open = s.window().panes.computers.open(pane) == Some(id);
                    let selected = picked.as_deref() == Some(id);
                    let head = Head {
                        pane,
                        id,
                        open,
                        selected,
                        focused,
                        status_space,
                    };
                    let item = match entry {
                        Entry::Here(here) => col()
                            .child(head.draw(s, &here.name, &here.whole, here.summary, None))
                            .children(local_network.then(|| super::local_network::line(s, pane)))
                            .children(open.then(|| {
                                detail_column()
                                    .children(super::rename::name_row(s, pane))
                                    .child(pairing_id(
                                        s,
                                        copy_key(pane, id),
                                        here.pairing_id.clone(),
                                        here.fingerprint.clone(),
                                        true,
                                    ))
                                    .children(super::approvals::here_section(
                                        s,
                                        pane,
                                        approval_room,
                                        narrow,
                                    ))
                            })),
                        Entry::Account(computer) => {
                            account_row(s, head, computer, narrow, approval_room)
                        }
                        Entry::AccountOnly(_, one) => account_only::draw_row(s, pane, one),
                        Entry::Adding(_, one) => super::added::list_row(s, one, HEAD),
                        Entry::Removed(heading, fold) => removed_row(s, pane, heading, fold),
                    };
                    let item = if i != 0 {
                        item.child(
                            el().absolute(0., 0.)
                                .w_full()
                                .h(1.)
                                .fill(s.palette.rule)
                                .a11y_hidden(),
                        )
                    } else {
                        item
                    };
                    item.min_w(0.).w_full()
                },
            ),
    )
}

struct Head<'a> {
    pane: u64,
    id: &'a str,
    open: bool,
    selected: bool,
    focused: bool,
    status_space: f32,
}

impl Head<'_> {
    fn draw(&self, s: &App, name: &str, full: &str, summary: &str, mark: Option<Mark>) -> El {
        let p = &s.palette;
        let ink = if matches!(mark, Some(Mark::Removed)) {
            p.ink_3
        } else {
            p.ink
        };
        self.control(s, format!("{full}, {summary}"), mark)
            .h(HEAD)
            .child(
                computer_name(s, name, |words| super::line(words, 13., SEMIBOLD, ink)).help(full),
            )
            .child(
                super::line(summary, 12., REGULAR, p.ink_3)
                    .min_w(self.status_space)
                    .grow(1.)
                    .shrink()
                    .truncate(),
            )
    }

    fn control(&self, s: &App, label: String, mark: Option<Mark>) -> El {
        let p = &s.palette;
        let id = self.id.to_owned();
        let pane = self.pane;
        row()
            .key(head_key(pane, &id))
            .role("button")
            .label(label)
            .expanded(self.open)
            .focusable(false)
            .focus_selected(self.selected)
            .cursor(Cursor::Pointer)
            .px(INSET)
            .gap(S8)
            .w_full()
            .min_w(0.)
            .center_y()
            .fill(if self.selected && self.focused {
                p.sheet_2
            } else {
                rune::Color::TRANSPARENT
            })
            .child(
                icon(
                    if self.open {
                        &CHEVRON_DOWN
                    } else {
                        &CHEVRON_RIGHT
                    },
                    DISCLOSURE_WIDTH,
                    p.ink_3,
                )
                .a11y_hidden(),
            )
            .child(status_mark(mark, p).a11y_hidden())
            .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                if cursor(s, tx.window_key(), pane) != Some(id.as_str()) {
                    let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
                    own.pick(pane, id.clone());
                }
                disclose(s, tx.window_key(), pane, &id, Disclosure::Toggle);
                crate::ui::focus(tx, pane_key(pane));
            })
    }
}

fn status_mark(mark: Option<Mark>, p: &Palette) -> El {
    let dot = el().size(MARK_WIDTH, MARK_WIDTH).radius(MARK_WIDTH / 2.);
    match mark {
        Some(Mark::Paired(link)) => dot.fill(match link {
            Link::Up => p.ok,
            Link::Coming => p.warn,
            Link::Down => p.ink_4,
            Link::Unknown => p.ink_3,
        }),
        Some(Mark::Unpaired) => dot.border(1., p.ink_3).border_layout(),
        Some(Mark::Removed) => dot.border(1., p.ink_4).border_layout(),
        None => dot,
    }
}

fn detail_column() -> El {
    col()
        .key("computer-details")
        .gap(S8)
        .pl(DETAIL_INSET)
        .pr(INSET)
        .pb(S12)
        .min_w(0.)
}

pub(super) fn fact(label: &str, value: String, mono: bool, p: &Palette) -> El {
    let size = 12.;
    let style = TextStyle::new(size, REGULAR).lh(size * crate::panes::LINE_HEIGHT);
    row()
        .min_w(0.)
        .gap(S10)
        .items_start()
        .child(super::line(label, size, REGULAR, p.ink_3).w(88.).nowrap())
        .child(
            text(value)
                .font(if mono { style.mono() } else { style })
                .color(p.ink_2)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// A Copy with no border, drawn as its glyph and `label`. A screen reader
/// calls it `spoken`.
pub(super) fn quiet_copy(
    key: String,
    label: &str,
    spoken: String,
    p: &Palette,
    press: impl Fn(&mut App, &mut rune::Tx) + Clone + 'static,
) -> El {
    pressable(
        row()
            .key(key)
            .role("button")
            .label(spoken)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .h(CONTROL_CHIP)
            .px(S6)
            .gap(S4)
            .center_y()
            .radius(RADIUS_CONTROL)
            .hover(p.sheet_2)
            .child(icon(&COPY, 14., p.ink_2).a11y_hidden())
            .child(frame_text(label, 11., 15., MEDIUM, p.ink_2).a11y_hidden()),
        press,
    )
}

/// A computer's pairing id, which a person checks by hand against another
/// screen or types into a `ck` command there. It reads in groups of four
/// (`shown`) and can be selected; Copy puts `bare` on the clipboard, the
/// id without the spaces, as the command takes it. `keyed` while the pane's
/// copy key copies it too, and not a command the row shows.
pub(super) fn pairing_id(
    s: &InWindow,
    key: String,
    shown: String,
    bare: String,
    keyed: bool,
) -> El {
    let p = &s.palette;
    let size = 12.;
    let style = TextStyle::new(size, REGULAR)
        .lh(size * crate::panes::LINE_HEIGHT)
        .mono();
    let off = super::removal::on_way(s, &bare);
    let copy = quiet_copy(key, "Copy", "Copy pairing id".into(), p, move |s, tx| {
        if !super::removal::on_way(s, &bare) {
            crate::panes::document::copy_text(s, bare.clone(), tx);
        }
    })
    .disabled(off)
    .focusable(!off);
    // The controls stand as tall as one line of the id, so the label, the
    // id's first line and Copy share a line even when a narrow pane wraps
    // the id.
    row()
        .min_w(0.)
        .gap(S10)
        .items_start()
        .child(
            super::line(rules::PAIRING_ID, size, REGULAR, p.ink_3)
                .w(88.)
                .nowrap(),
        )
        .child(
            text(shown)
                .font(style)
                .color(p.ink_2)
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
                // As with the app's other text: selectable, except in a
                // window a script drives.
                .selectable(!s.window().gate.looks_only()),
        )
        .child(
            row()
                .center_y()
                .gap(5.)
                .child(copy)
                .children((keyed && !off).then(|| key_cap(rules::COPY_ID_KEY, p))),
        )
}

fn account_row(
    s: &InWindow,
    head: Head<'_>,
    computer: &Candidate,
    narrow: bool,
    approval_room: Option<f32>,
) -> El {
    let device = rules::details(s.data.computers.inventory.as_ref(), head.id);
    let has_link = s.panes.computers.linked.contains(head.id)
        || (s.panes.computers.storyboard == Some(Storyboard::Joined) && computer.state == "paired");
    let names = s.data.computers.names();
    let called = names.of(head.id);
    let (name, whole) = called.map_or((rules::UNNAMED, rules::UNNAMED), |called| {
        (called.label(), called.whole())
    });
    let ended = s.panes.computers.account.pairings_ended.contains(head.id);
    let steps = ended
        && head.open
        && s.window()
            .panes
            .computers
            .panes
            .get(&head.pane)
            .and_then(|pick| pick.pair_again.as_deref())
            == Some(head.id);
    if ended && !steps {
        let ended = rules::pairing_ended(whole);
        let id = head.id.to_owned();
        let button = crate::ui::action::compact(s, rules::PAIR_AGAIN, None, true, move |s, tx| {
            super::open_pair_again(s, &id, tx);
        })
        .key(format!("computers-{}-pair-again-{}", head.pane, head.id));
        let line = head
            .control(s, ended.clone(), Some(Mark::Unpaired))
            .min_h(HEAD)
            .py(S6)
            .grow(1.)
            .shrink()
            .child(
                text(ended)
                    .font(TEXT)
                    .color(s.palette.ink_3)
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere(),
            );
        return row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S8)
            .pr(INSET)
            .child(line)
            .child(button);
    }
    let named = Candidate {
        name: name.into(),
        ..computer.clone()
    };
    let mut card = rules::card(
        &named,
        device,
        head.open,
        local_name(s),
        has_link,
        s.fleet_model().now,
        s.zone(),
    );
    rules::with_version(&mut card, device);
    let off = super::removal::on_way(s, head.id);
    let summary = if let Some(status) = super::removal::status(s, head.id) {
        let platform = device
            .and_then(|device| device.platform.as_deref())
            .map(rules::platform);
        platform.map_or_else(
            || status.to_owned(),
            |platform| format!("{platform} · {status}"),
        )
    } else if steps {
        String::new()
    } else if pairing_rules::under_way(&s.data.computer_pairing, head.id) {
        pairing_rules::summary(computer)
    } else {
        card.summary
    };
    let header = head.draw(s, &card.name, whole, &summary, Some(card.mark));
    let header = if computer.state == "paired" && !off {
        let id = head.id.to_owned();
        let pane = head.pane;
        header.on_secondary_press(move |s: &mut App, point, tx| {
            pairing_menu(s, pane, &id, Some(point), tx);
        })
    } else {
        header
    };
    col().child(header).children(card.detail.map(|detail| {
        let whole_name =
            || (name != whole).then(|| fact("Name", whole.to_owned(), false, &s.palette));
        let body = || detail_column().children(whole_name());
        if let Some(note) = pairing_rules::offline_note(
            computer,
            &s.data.computer_pairing,
            s.fleet_model().now,
            s.zone(),
        ) {
            // A lost computer doesn't answer, so its row offers the removal,
            // too.
            return body()
                .child(super::pairing::strip_words(note, s.palette.ink_2))
                .children(super::removal::row_button_alone(s, head.pane, head.id));
        }
        // The pairing strip replaces the usual details until the two computers
        // pair. It can then go on to pairing the desktop app in the same place.
        // While the computer is being removed from the account, nothing goes
        // on in its row.
        let onward = (!off)
            .then(|| super::onward::strip(s, head.pane, computer, narrow, approval_room))
            .flatten();
        let strip = onward.or_else(|| {
            pairing_rules::shows(computer, &s.data.computer_pairing)
                .then(|| super::pairing::strip(s, head.pane, computer, narrow, !off))
        });
        if let Some(strip) = strip {
            let keyed = super::pairing::open_command(s, s.id(), head.pane).is_none();
            let first_line = if computer.state == "paired" {
                super::programs::draw(s, head.pane, head.id, &card.name)
            } else {
                Some(pairing_id(
                    s,
                    copy_key(head.pane, head.id),
                    detail.pairing_id,
                    head.id.to_owned(),
                    keyed,
                ))
            };
            return body()
                .children(first_line)
                .child(strip)
                .children(super::removal::row_button_alone(s, head.pane, head.id));
        }
        // What this app still needs to show anything of that computer comes
        // first: whoever came here for that finds it without reading the rest.
        let needs = (!off)
            .then(|| super::desktop::on_computer(s, head.pane, head.id, &card.name))
            .flatten();
        let panel = remote::panel(s, head.pane, head.id);
        let panel = panel.filter(|_| !off && !super::desktop::confirms_here(s, head.id));
        detail_column()
            .children(needs)
            .children(whole_name())
            .child(computer_detail(
                s,
                head.pane,
                head.id,
                &card.name,
                detail,
                narrow,
                approval_room,
            ))
            .children(super::introductions::still_paired(s, computer))
            .children(panel)
            .children(super::removal::row_button_alone(s, head.pane, head.id))
    }))
}

fn removed_row(s: &App, pane: u64, heading: &str, fold: &Fold) -> El {
    let p = &s.palette;
    row()
        .key(format!("removed-computers-{pane}"))
        .role("button")
        .label(fold.label)
        .expanded(fold.open)
        .focusable(false)
        .cursor(Cursor::Pointer)
        .h(HEAD)
        .px(INSET)
        .gap(S8)
        .center_y()
        .child(icon(
            if fold.open {
                &CHEVRON_DOWN
            } else {
                &CHEVRON_RIGHT
            },
            14.,
            p.ink_3,
        ))
        .child(super::caption(heading, p))
        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
            toggle_removed(s, tx.window_key(), pane);
            crate::ui::focus(tx, pane_key(pane));
        })
}
