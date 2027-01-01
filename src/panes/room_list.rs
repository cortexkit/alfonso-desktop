//! Draw the shared room list and keep the room picked by the window.
//! Each window picks its own room: the pick lives in the window's
//! `PaneViews`, and the Room and Members panes of that window follow it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use alfonso_core::panes::room::shared;
use alfonso_core::panes::rooms::{self as rules, Card, List, ListKey, UnreadMark};
use rune::{Color, Cursor, El, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::{Drawn, GUTTER, HEAD, LINE_HEIGHT, STRIP_GAP, note, notice, room};
use crate::icons;
use crate::palette::Palette;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{S2, S8, S10, S12};
use crate::ui::{BOLD, REGULAR, SEMIBOLD, icon};
use crate::views::Component;

mod cards;
mod search;
pub(crate) use search::{hints, poll_search};

pub(super) const END: f32 = 14.;
const FADE: f32 = 18.;

/// The room this window picked, whether the list shows its ended rooms, and
/// which list panes drew cards.
#[derive(Default)]
pub struct State {
    picked: Option<String>,
    show_ended: bool,
    searches: HashMap<u64, search::Search>,
    /// List panes whose last draw had cards. Dismiss stands on a card, so
    /// Tab looks for it only in such a pane, never in one that shows a line
    /// of counts.
    cards_shown: RefCell<HashSet<u64>>,
}

impl State {
    /// The explicit choice, if any; core resolves the room actually shown.
    pub fn held(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    /// Shares the card's choice with the other panes of the place.
    pub(crate) fn pick(&mut self, id: String) {
        self.picked = Some(id);
    }

    fn toggle_ended(&mut self) {
        self.show_ended = !self.show_ended;
    }

    /// Seeds a search in a sample picture without sending keyboard events.
    pub(crate) fn sample_search(&mut self, pane: u64, query: &str) {
        self.searches.entry(pane).or_default().edit = rune::TextEdit::new(query);
    }
}

fn shown(s: &InWindow, size: [f32; 2], query: &str) -> List {
    let own = &s.window().panes.room_list;
    rules::list_matching(
        &s.data.rooms,
        &s.data.seen_rooms,
        own.held(),
        (own.show_ended, query),
        size,
        s.fleet_model().now,
        s.zone(),
    )
}

/// Draws the room list, which is about the whole window rather than an Alfonso.
pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let size = room(pane).unwrap_or([f32::MAX; 2]);
    let p = &s.palette;
    let hub = s
        .data
        .room_list_hub
        .as_ref()
        .map(|state| super::room_posts::shared::hub_notice(s, state).px(GUTTER));
    let own = &s.window().panes.room_list;
    let search = own.searches.get(&pane);
    let query = search.map_or("", |search| search.edit.text.as_str());
    let list = shown(s, size, query);
    let mut cards = own.cards_shown.borrow_mut();
    if matches!(list, List::Cards { .. } | List::NoMatch(_)) {
        cards.insert(pane);
    } else {
        cards.remove(&pane);
    }
    drop(cards);
    let (sections, empty, no_match) = match list {
        List::Notice(words) => return Some(notice(s, pane, Component::RoomList, &words)),
        List::Strip(summary) => {
            let mut view = strip(
                rules::ROOMS_TITLE,
                words(summary, 12.5, REGULAR, p.ink_2).nowrap(),
                p,
            );
            if let Some(hub) = hub {
                view.body = col()
                    .w_full()
                    .child(view.body.grow(0.).min_h(HEAD))
                    .child(hub);
            }
            return Some(view);
        }
        List::Cards { sections, empty } => (sections, empty, None),
        List::NoMatch(words) => (Vec::new(), None, Some(words)),
    };
    let content_key = format!("room-list-content-{pane}");
    let area_key = format!("room-list-area-{pane}");
    let matching = rules::searching(query);
    let mut content = col()
        .key(&content_key)
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .pb(END)
        .gap(S8);
    let mut creating = false;
    for (entry, status) in creations(s).filter(|_| !matching) {
        creating = true;
        let card = Card {
            id: entry.room_id.clone(),
            title: entry.title.clone(),
            detail: status.line.clone(),
            meeting: entry.kind == "meeting",
            ended: false,
            selected: s.window().panes.room_list.held() == Some(entry.room_id.as_str()),
            unread: None,
        };
        let status = if status.reason.is_some() {
            Some(super::room_posts::shared::delivery(
                s,
                pane,
                "list-create",
                status,
                None,
                shared::DISMISS,
            ))
        } else if status.line == shared::WAITING_FOR_HUB {
            // Keep the wait readable even in a card narrowed by its badge.
            Some(super::room_posts::shared::quiet_status(s, &status.line).wrap_anywhere())
        } else {
            None
        };
        content = content.child(draw_card(pane, card, p, status, false));
    }
    let key = viewport_key(pane);
    if let Some(words) = empty.filter(|_| !creating) {
        // In the scrolling viewport, inside the list's gutters and its
        // padding at the end.
        let room = super::empty_room(pane, &key, [2. * GUTTER, END]);
        content = content.child(super::empty(
            p,
            &icons::MESSAGES_SQUARE,
            &words,
            room,
            |short| note(short, p),
        ));
    }
    let has_rooms = !sections.is_empty() || creating;
    if !sections.is_empty() {
        content = content.child(cards::list(s, pane, sections, size[0]));
    }
    if let Some(words) = no_match {
        content = content.child(note(&words, p));
    }
    let show_search = !query.is_empty()
        || search.is_some_and(|search| search.focused)
        || (has_rooms && search::overflows(&area_key, &content_key));
    let area = col()
        .key(area_key)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .children(show_search.then(|| search::field(s, pane, search)))
        .child(scroll(key, size[1]).child(content));
    let body = col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .gap(S8)
        .children(hub)
        .child(area);
    Some(Drawn {
        // Only the full card list sits on the recessed sheet; the strip
        // and a notice keep the ordinary one.
        recessed: true,
        column: None,
        body,
        count: None,
        bare: false,
        trailing: Some(
            row()
                .key(new_room_key(pane))
                .size(22., 22.)
                .center()
                .radius(6.)
                .role("button")
                .label(rules::NEW_ROOM)
                .focusable(true)
                .press_on_return()
                .help(rules::NEW_ROOM_HINT)
                .cursor(Cursor::Pointer)
                .hover(p.sheet_3)
                .on_press(|s: &mut App, tx: &mut Tx| {
                    crate::dialog::new_room::open(s, tx.window_key())
                })
                .child(icon(&icons::PLUS, 12., p.ink)),
        ),
    })
}

pub(super) fn words(words: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
        .color(color)
}

fn caption(title: impl AsRef<str>, p: &Palette) -> El {
    words(title.as_ref().to_uppercase(), 10.5, SEMIBOLD, p.ink_3).nowrap()
}

pub(super) fn strip(title: &str, summary: El, p: &Palette) -> Drawn {
    Drawn {
        recessed: false,
        column: None,
        body: row()
            .w_full()
            .grow(1.)
            .center_y()
            .gap(STRIP_GAP)
            .px(GUTTER)
            .child(caption(title, p))
            .child(summary),
        bare: true,
        count: None,
        trailing: None,
    }
}

fn viewport_key(pane: u64) -> String {
    format!("rooms-{pane}")
}

fn card_key(pane: u64, room: &str) -> String {
    format!("room-card-{pane}-{room}")
}

pub(super) fn scroll(key: String, height: f32) -> El {
    crate::ui::scroll_fade(
        col()
            .key(key)
            .w_full()
            .min_w(0.)
            .grow(1.)
            .shrink()
            .min_h(0.)
            .scroll(ScrollSpec::default()),
        FADE.min((height - HEAD).max(0.) / 2.),
    )
}

fn draw_card(pane: u64, card: Card, p: &Palette, status: Option<El>, reached: bool) -> El {
    let (wash, accent) = p.room_tint(rules::hue(&card.id));
    let not_syncing = card.detail == shared::NOT_SYNCING;
    let label = if not_syncing {
        format!("{}: {}", card.title, shared::NOT_SYNCING)
    } else {
        card.title.clone()
    };
    let border = if reached {
        p.control_ring
    } else if card.selected {
        p.picked_rule
    } else {
        p.rule
    };
    let badge_border = p.room_badge_rule(accent.color());
    let badge = row()
        .size(32., 32.)
        .center()
        .radius(16.)
        .fill(wash.color())
        .border(1., badge_border)
        .border_layout()
        .child(if card.meeting {
            icon(&icons::USER, 32. * 0.42, accent.color())
        } else {
            words("#", 32. * 0.48, BOLD, accent.color()).nowrap()
        });
    let badge = if card.ended {
        badge.layer_opacity(0.6)
    } else {
        badge
    };
    let view = row()
        .key(card_key(pane, &card.id))
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S10)
        .px(S12)
        .py(S10)
        .radius(12.)
        .fill(p.sheet)
        .border(1., border)
        .border_layout()
        .role("button")
        .label(label)
        .focus_selected(reached || card.selected)
        .focusable(false)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            search::clicked(s, pane, &card.id, tx);
            pick(s, tx.window_key(), card.id.clone());
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        })
        .child(badge)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(S2)
                .child(
                    words(
                        card.title,
                        cards::TITLE_SIZE,
                        SEMIBOLD,
                        if card.ended { p.ink_3 } else { p.ink },
                    )
                    .wrap_anywhere()
                    .max_lines(2),
                )
                .child(status.unwrap_or_else(|| {
                    row()
                        .w_full()
                        .gap(S8)
                        .center_y()
                        .child(
                            words(
                                if not_syncing {
                                    "Not syncing".into()
                                } else {
                                    card.detail
                                },
                                DETAIL,
                                REGULAR,
                                p.ink_3,
                            )
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                        )
                        .children(card.unread.map(|mark| unread(mark, p)))
                })),
        );
    let view = if not_syncing {
        view.help(shared::NOT_SYNCING)
    } else {
        view
    };
    if card.selected || reached {
        view
    } else {
        view.hover_border(p.rule_2)
    }
}

fn creations(
    s: &App,
) -> impl Iterator<
    Item = (
        &alfonso_core::wire::rooms::shared::PendingCreation,
        shared::Delivery,
    ),
> {
    s.data
        .room_pending_creates
        .entries(&s.data.rooms)
        .filter_map(|entry| {
            let unlisted_wait =
                s.data.room_pending_creates.unlisted(entry) && s.data.room_list_hub.is_some();
            shared::creation_delivery(entry, unlisted_wait, &s.data.room_dismissals)
                .map(|status| (entry, status))
        })
}

/// The button at the end of list pane `pane`'s header that opens the new
/// room dialog.
fn new_room_key(pane: u64) -> String {
    format!("new-room-{pane}")
}

/// The key of that button while pane `pane` draws it: with the cards, or the
/// words for no rooms, and never beside a notice or in a strip.
pub(super) fn new_room_stop(s: &InWindow, pane: u64) -> Option<String> {
    draws_cards(s, pane).then(|| new_room_key(pane))
}

/// Whether list pane `pane` draws its cards rather than a notice or a strip.
/// Between two draws, when Rune tells no size, the last draw's list counts,
/// as in Members.
fn draws_cards(s: &InWindow, pane: u64) -> bool {
    let drawn = &s.window().panes.room_list.cards_shown;
    room(pane)
        .or_else(|| drawn.borrow().contains(&pane).then_some([f32::MAX; 2]))
        .is_some_and(|size| matches!(shown(s, size, ""), List::Cards { .. }))
}

/// The refused creations whose card in list pane `pane` offers Dismiss, by
/// the request each was sent under. A pane drawn as a strip has no cards.
pub(super) fn dismissals(s: &InWindow, pane: u64) -> Vec<String> {
    let refused: Vec<_> = creations(s)
        .filter_map(|(_, status)| status.dismiss)
        .map(|key| key.send_id)
        .collect();
    if refused.is_empty() || !draws_cards(s, pane) {
        return Vec::new();
    }
    refused
}

/// Picks room `id` in the window `which` names, as its Room and Members
/// panes then show. Another window keeps the room it picked.
pub(crate) fn pick(s: &mut App, which: impl Which, id: String) {
    s.windows.get_mut(which).panes.room_list.pick(id);
}

/// The size of a card's detail line, "Channel · just now".
const DETAIL: f32 = 11.5;

fn unread(mark: UnreadMark, p: &Palette) -> El {
    match mark {
        UnreadMark::Dot => el().size(8., 8.).radius(4.).fill(p.ink),
        // As tall as the detail line it sits in, so a card is the same
        // height with a count or without one.
        UnreadMark::Count { text, named } => row()
            .h(DETAIL * LINE_HEIGHT)
            .center_y()
            .px(7.)
            .radius(12.)
            .fill(if named { p.ink } else { p.sheet_3 })
            .child(
                words(
                    text,
                    11.,
                    SEMIBOLD,
                    if named { p.room_named_ink } else { p.ink_2 },
                )
                .nowrap(),
            ),
    }
}

pub(super) fn step_key(key: &Key) -> Option<isize> {
    Some(match key {
        Key::Up | Key::Left => -1,
        Key::Down | Key::Right => 1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::Text(letter) if matches!(letter.as_str(), "h" | "k") => -1,
        Key::Text(letter) if matches!(letter.as_str(), "j" | "l") => 1,
        _ => return None,
    })
}

/// A key pressed while the room list itself holds the keyboard.
pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    if let Some(handled) = search::list_key(s, pane, &ev.key, tx) {
        return handled;
    }
    if let Some(by) = step_key(&ev.key) {
        let pending: Vec<_> = creations(s)
            .map(|(entry, _)| entry.room_id.clone())
            .collect();
        if !pending.is_empty() {
            let state = &s.windows.get(tx.window_key()).panes.room_list;
            let ids: Vec<_> = pending
                .iter()
                .map(String::as_str)
                .chain(
                    rules::ordered(&s.data.rooms, state.show_ended)
                        .into_iter()
                        .map(|room| room.id.as_str()),
                )
                .collect();
            let selected = state
                .held()
                .and_then(|id| ids.iter().position(|room| *room == id));
            let next = if by == isize::MIN {
                0
            } else if by == isize::MAX {
                ids.len() - 1
            } else {
                selected.map_or(if by < 0 { ids.len() - 1 } else { 0 }, |at| {
                    at.saturating_add_signed(by).min(ids.len() - 1)
                })
            };
            let room = ids[next].to_owned();
            tx.scroll_into_view_in(viewport_key(pane), card_key(pane, &room));
            pick(s, tx.window_key(), room);
            return true;
        }
    }
    let state = &mut s.windows.get_mut(tx.window_key()).panes.room_list;
    if let Some(by) = step_key(&ev.key) {
        if let Some(next) = rules::step_room(&s.data.rooms, state.show_ended, state.held(), by) {
            tx.scroll_into_view_in(viewport_key(pane), card_key(pane, &next.id));
            state.pick(next.id.clone());
        }
        return true;
    }
    match &ev.key {
        Key::Text(letter) => match rules::list_key(letter) {
            Some(ListKey::New) => {
                crate::dialog::new_room::open(s, tx.window_key());
                true
            }
            Some(ListKey::ToggleEnded) => {
                state.toggle_ended();
                true
            }
            Some(ListKey::Search) | None => false,
        },
        _ => false,
    }
}

#[cfg(test)]
pub(super) mod tests;
