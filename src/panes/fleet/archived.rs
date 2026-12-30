//! Quiet, selectable archive cards in the Fleet place.

use std::{cell::Cell, rc::Rc};

use alfonso_core::panes::archive::{self as rules, ComputerFiles};
use alfonso_core::views::PageInfo as _;
use alfonso_core::wire::archive::{self as wire, LockReason};
use rune::{
    Cursor, El, FileDialogOptions, Key, KeyEvent, Mods, Phase, PhysicalInput, Tx, col, row, text,
};

use crate::dialog::{Weight, foot_action};
use crate::panes::stops::Stop;
use crate::source::{archive, archive_fleet as source};
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{S6, S8, S10, S12, TEXT};
use crate::ui::{REGULAR, SEMIBOLD, accent, avatar};

const HERE: &str = "local";

pub(super) struct DeleteVisibility {
    file: String,
    visible: Rc<Cell<bool>>,
}

#[derive(Clone)]
pub(super) struct Card {
    id: String,
    agent: Option<String>,
    name: Option<String>,
    subtitle: String,
    here: bool,
}

impl Card {
    fn title(&self) -> &str {
        self.name.as_deref().unwrap_or(rules::FILE)
    }
}

pub(crate) fn date(s: &App, created_at: i64, long: bool) -> String {
    s.zone().at(created_at).map_or_else(
        || "—".into(),
        |date| {
            date.format(if long {
                "%-d %B %Y, %H:%M"
            } else {
                "%-d %B, %H:%M"
            })
            .to_string()
        },
    )
}

/// The archive cards the window's Fleet shows. With a filter on the rail,
/// a card shows only while its Alfonso is in the fleet and the filter
/// admits it: a file nothing ties to a listed Alfonso shows with every
/// workspace alone.
pub(super) fn cards(s: &App, which: impl Which) -> Vec<Card> {
    let list = &s.windows.get(which).rail_list;
    let computers = [ComputerFiles {
        computer: HERE,
        listing: s.data.archive_fleet.listing.as_ref(),
    }];
    let rows = rules::archived_group(
        s.model
            .agents
            .iter()
            .filter_map(|agent| agent.place.as_ref()),
        &computers,
        false,
    );
    rows.into_iter()
        .filter_map(|item| {
            let agent = item.location.and_then(|place| s.agent(&place.agent_id));
            if !list.is_all() && !agent.is_some_and(|agent| list.admits(agent)) {
                return None;
            }
            let file = item.file_here(HERE);
            let label = file
                .filter(|file| !file.locked)
                .and_then(|file| file.label.as_ref());
            // The model's places carry what every page calls a computer. A file
            // alone has only the name its computer had then, without its id.
            let source = match item.location {
                Some(place) => place.archived_on_name.clone(),
                None => {
                    let sent = label.map(|label| label.computer_name.as_str());
                    s.data.machines().label("", sent)
                }
            };
            let when = file.map(|file| date(s, file.created_at, false));
            Some(Card {
                id: item.archive_id.into(),
                agent: agent.map(|agent| agent.id.clone()),
                name: agent
                    .map(|agent| agent.name.clone())
                    .or_else(|| label.map(|label| label.name.clone())),
                subtitle: rules::archive_age(when.as_deref(), source.as_deref()),
                here: file.is_some(),
            })
        })
        .collect()
}

fn card_key(pane: u64, file: &str) -> String {
    format!("fleet-{pane}-archive-{file}")
}

fn row_key(pane: u64, file: &str) -> String {
    format!("{pane}-archive-row-{file}")
}
pub(crate) fn delete_key(pane: u64, file: &str) -> String {
    format!("fleet-{pane}-delete-{file}")
}

fn again_key(pane: u64) -> String {
    format!("fleet-{pane}-archive-again")
}

fn pick_key(pane: u64) -> String {
    format!("fleet-{pane}-from-file")
}

fn bring_key(pane: u64, file: &str) -> String {
    format!("fleet-{pane}-bring-{file}")
}

fn save_key(pane: u64, file: &str) -> String {
    format!("fleet-{pane}-save-{file}")
}

fn retire_key(pane: u64, file: &str) -> String {
    format!("fleet-{pane}-retire-{file}")
}

/// The controls Tab stops at under the fleet, in the order drawn: the file picker, Try again
/// while the files are `unread`, one of the `cards`, and what the picked card
/// offers. The cards themselves are one stop, the picked one or the first;
/// the arrows go from there to the others.
pub(super) fn stops(s: &InWindow, pane: u64, cards: &[Card], unread: bool) -> Vec<Stop> {
    let mut stops = vec![];
    if !cards.is_empty() && source::can_pick(s) {
        stops.push(Stop::new(pick_key(pane)));
    }
    if unread {
        stops.push(Stop::new(again_key(pane)));
    }
    let picked = cards
        .iter()
        .position(|card| picked(s, s.id(), pane, &card.id));
    let at = picked.unwrap_or(0);
    let Some(card) = cards.get(at) else {
        return stops;
    };
    let columns = columns(s, s.id(), pane);
    let row = row_key(pane, &cards[at / columns * columns].id);
    let mut stop = |key| stops.push(Stop::in_row(key, row.clone()));
    stop(card_key(pane, &card.id));
    let file = card.here.then(|| source::local_file(s, &card.id)).flatten();
    if picked.is_some() && file.is_some() {
        stop(bring_key(pane, &card.id));
        stop(save_key(pane, &card.id));
        if card.agent.is_some() {
            stop(retire_key(pane, &card.id));
        }
        if deletable(s, s.id(), pane, &card.id).is_some() {
            stop(delete_key(pane, &card.id));
        }
    }
    stops
}

/// How many cards stand in a row, as last drawn.
fn columns(s: &App, which: impl Which, pane: u64) -> usize {
    let own = &s.windows.get(which).panes.fleet;
    let columns = own.archived_columns.borrow().get(&pane).copied();
    columns.unwrap_or(1)
}

fn picked(s: &App, which: impl Which, pane: u64, file: &str) -> bool {
    s.windows
        .get(which)
        .panes
        .fleet
        .archived
        .get(&pane)
        .is_some_and(|held| held == file)
}

#[cfg(test)]
pub(crate) fn picked_in(s: &App, which: impl Which, pane: u64, file: &str) -> bool {
    picked(s, which, pane, file)
}

fn select(s: &mut App, pane: u64, file: &str, tx: &mut Tx) {
    if !picked(s, tx.window_key(), pane, file) {
        let own = &mut s.windows.get_mut(tx.window_key()).panes.fleet;
        own.archived.insert(pane, file.into());
        tx.instant();
    }
}

/// Open Fleet and pick the card named by the Fonso's current place, not by
/// the name that might be shared with another Fonso or an older file.
pub(crate) fn open_fonso(s: &mut App, agent: &str, tx: &mut Tx) {
    let Some(place) = s.data.archived_place(agent) else {
        return;
    };
    let file = place.archive_id.clone();
    let fleet = s
        .views()
        .iter()
        .find(|view| view.is_page() && view.template_name() == "Fleet")
        .map(|view| view.id.clone());
    match fleet {
        Some(id) => s.open_view(&id, tx),
        None => crate::pages::add(s, "Fleet", tx),
    }
    let which = s.windows.id_of(tx.window_key());
    if s.view_of(which).template_name() != "Fleet" {
        return;
    }
    let Some((pane, _)) = s
        .shown_panes(which)
        .into_iter()
        .find(|(_, kind)| *kind == crate::views::Component::Fleet)
    else {
        return;
    };
    if let Some(file) = file {
        let list = &s.windows.get(which).rail_list;
        if !list.is_all() && s.agent(agent).is_some_and(|agent| !list.admits(agent)) {
            s.windows.get_mut(which).rail_list.clear();
        }
        select(s, pane, &file, tx);
        s.windows
            .get_mut(which)
            .panes
            .fleet
            .archive_reveal
            .insert(pane, file);
    } else {
        let own = &mut s.windows.get_mut(which).panes.fleet;
        own.archived.remove(&pane);
        own.archive_reveal.remove(&pane);
    }
    tx.instant();
}

/// Picks archived recording `file` in pane `pane` of the one window a
/// scene opens.
pub(crate) fn pick_recording(s: &mut App, pane: u64, file: &str) {
    let own = &mut s.windows.scene_mut().panes.fleet;
    own.archived.insert(pane, file.into());
}

pub(super) fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(focus) = tx.focused() else {
        return false;
    };
    let prefix = format!("fleet-{pane}-archive-");
    let file = focus.strip_prefix(&prefix);
    let from_pane = focus == crate::holder::pane_key(pane);
    if !(file.is_some() || from_pane && ev.key == Key::End) {
        return false;
    }
    let by = match &ev.key {
        Key::Up | Key::Left => -1,
        Key::Down | Key::Right => 1,
        Key::Text(letter) if letter == "k" || letter == "h" => -1,
        Key::Text(letter) if letter == "j" || letter == "l" => 1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        _ => return false,
    };
    let cards = cards(s, tx.window_key());
    if cards.is_empty() {
        return false;
    }
    let at = file
        .and_then(|file| cards.iter().position(|row| row.id == file))
        .unwrap_or(0);
    let next = at.saturating_add_signed(by).min(cards.len() - 1);
    let key = card_key(pane, &cards[next].id);
    let columns = columns(s, tx.window_key(), pane);
    select(s, pane, &cards[next].id, tx);
    tx.scroll_into_view(row_key(pane, &cards[next / columns * columns].id));
    crate::ui::focus_when_shown(tx, key);
    true
}

/// The room the heading and the line about files that couldn't be read take
/// under the fleet's cards, where no archive card stands with them.
pub(super) const UNREAD_HEIGHT: f32 = super::rules::GRID_PAD + 16. + S8 + UNREAD_LINE;
const UNREAD_LINE: f32 = 28.;

/// The heading over the archive cards, with how many there are.
fn heading(s: &InWindow, pane: u64, count: usize) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(super::line(rules::ARCHIVED, 12., SEMIBOLD, s.palette.ink_2))
        .children(
            (count > 0).then(|| super::line(count.to_string(), 12., REGULAR, s.palette.ink_3)),
        )
        .children((count > 0 && source::can_pick(s)).then(|| {
            crate::ui::action::compact(s, rules::BRING_BACK_FROM_FILE, None, true, source::pick)
                .key(pick_key(pane))
                .press_on_return()
                .min_w(0.)
                .shrink()
        }))
}

/// Says that the archive files here couldn't be read, with Try again.
fn unread_line(s: &InWindow, pane: u64) -> El {
    row()
        .w_full()
        .min_w(0.)
        .h(UNREAD_LINE)
        .gap(S8)
        .center_y()
        .child(
            text(rules::ARCHIVE_UNREAD)
                .font(TEXT)
                .color(s.palette.ink_3)
                .role("status")
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(
            crate::ui::action::compact(s, rules::TRY_AGAIN, None, true, |s, _| {
                source::try_list_again(s);
            })
            .key(again_key(pane)),
        )
}

pub(super) fn group(
    s: &InWindow,
    pane: u64,
    w: f32,
    cards: Vec<Card>,
    follows: bool,
    unread: bool,
) -> Option<El> {
    let window = s.id();
    if cards.is_empty() {
        return unread.then(|| {
            col()
                .w_full()
                .pt(if follows { super::rules::GRID_PAD } else { 0. })
                .gap(S8)
                .child(heading(s, pane, 0))
                .child(unread_line(s, pane))
        });
    }
    let columns = if w >= 680. { 2 } else { 1 };
    let own = &s.window().panes.fleet;
    if own.archived_columns.borrow().get(&pane) != Some(&columns) {
        own.archived_columns.borrow_mut().insert(pane, columns);
    }
    let pad = super::rules::GRID_PAD;
    let gap = super::rules::GRID_GAP;
    let cw = ((w - pad * 2. - gap * (columns - 1) as f32) / columns as f32).max(0.);
    // Expanding every row would push the selected file out of view, especially
    // when the person selected one near the end of a long list.
    let expanded = cards
        .iter()
        .position(|card| card.here && picked(s, window, pane, &card.id))
        .map(|at| at / columns);
    let tall = if cw >= 320. { 224. } else { 284. };
    let height = move |r| if Some(r) == expanded { tall } else { 112. };
    let count = cards.len();
    // On the first draw after navigation, the last grid widths may be from
    // another layout. Scroll the row for the columns that actually stand here.
    let reveal = own.archive_reveal.get(&pane).and_then(|file| {
        let at = cards.iter().position(|card| &card.id == file)?;
        let row = row_key(pane, &cards[at / columns * columns].id);
        let card = card_key(pane, file);
        let file = file.clone();
        Some(
            rune::el()
                .key(format!("fleet-{pane}-reveal-{file}"))
                .on_mount(move |s: &mut App, tx| {
                    let own = &mut s.windows.get_mut(tx.window_key()).panes.fleet;
                    if own.archive_reveal.get(&pane) == Some(&file) {
                        own.archive_reveal.remove(&pane);
                        tx.scroll_into_view_in(format!("fleet-scroll-{pane}"), row.clone());
                        crate::ui::focus_when_shown(tx, card.clone());
                    }
                }),
        )
    });
    let order = Rc::new(cards);
    let keys = order.clone();
    Some(
        col()
            .w_full()
            .pt(if follows { pad } else { 0. })
            .gap(S8)
            .child(heading(s, pane, count))
            .children(unread.then(|| unread_line(s, pane)))
            .child(
                col()
                    .key(format!("fleet-{pane}-archive-rows"))
                    .role("list")
                    .label(rules::ARCHIVED)
                    .w_full()
                    .growth(rune::GrowthSpec::default())
                    .virtual_rows(
                        count.div_ceil(columns),
                        112. + gap,
                        move |_: &App, r| row_key(pane, &keys[r * columns].id).into(),
                        move |s: &App, r| {
                            // Rune builds the rows in sight later, handing each the app.
                            let s = &InWindow::new(s, window);
                            let start = r * columns;
                            // A line of the list holds the cards that stand
                            // side by side.
                            let cards = &order[start..(start + columns).min(count)];
                            let names: Vec<&str> = cards.iter().map(Card::title).collect();
                            row()
                                .role("listitem")
                                .label(names.join(", "))
                                .w_full()
                                .gap(gap)
                                .pb(gap)
                                .children(
                                    cards.iter().map(|card| {
                                        draw(s, pane, card, cw, height(r), &cards[0].id)
                                    }),
                                )
                        },
                    )
                    .virtual_row_heights(move |_: &App, r| height(r) + gap)
                    .virtual_overscan(0., 0.),
            )
            .children(reveal),
    )
}

fn draw(s: &InWindow, pane: u64, card: &Card, w: f32, h: f32, first: &str) -> El {
    let p = &s.palette;
    let id = &card.id;
    let reached = picked(s, s.id(), pane, id);
    let name = card.title();
    let mut tile = col()
        .size(w, h)
        .min_w(0.)
        .shrink()
        .padding(S12)
        .gap(S6)
        .radius(12.)
        .fill(p.sheet)
        .border(
            1.,
            if reached {
                accent(None, p).color()
            } else {
                p.rule
            },
        )
        .border_layout();
    let header = row()
        .key(card_key(pane, id))
        .role("button")
        .label(format!("{name}, {}", card.subtitle))
        .focusable(true)
        .center_y()
        .w_full()
        .min_w(0.)
        .shrink()
        .gap(S10)
        .cursor(Cursor::Pointer)
        .children(
            card.agent
                .as_deref()
                .and_then(|id| s.agent(id))
                .map(|agent| avatar(s, agent, 30.).a11y_hidden()),
        )
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .child(super::line(name, 14., SEMIBOLD, p.ink).truncate())
                .child(super::line(&card.subtitle, 12., REGULAR, p.ink_3).truncate()),
        )
        .on_press({
            let id = id.clone();
            let row = row_key(pane, first);
            move |s: &mut App, tx: &mut Tx| {
                select(s, pane, &id, tx);
                tx.scroll_into_view(row.clone());
            }
        });
    tile = tile.child(header);
    let file = card.here.then(|| source::local_file(s, id)).flatten();
    let location = match (file, s.data.this_label()) {
        (Some(file), _) if card.name.is_none() && file.locked => {
            Some(rules::locked_row_words(file.reason.unwrap_or(LockReason::Password)).to_owned())
        }
        (Some(_), Some(computer)) => Some(rules::file_location(computer)),
        (Some(_), None) => None,
        (None, _) if s.data.archive_fleet.listing.is_some() => {
            Some(rules::BRING_BACK_WHERE_FILE_IS.into())
        }
        _ => None,
    };
    if let Some(location) = location {
        tile = tile.child(words(s, location, p.ink_2));
    }
    if let Some(file) = file.filter(|_| reached) {
        tile = tile.child(actions(s, pane, id, card.agent.as_deref(), w));
        if !file.spent {
            let warning = if file.locked || card.name.is_none() {
                rules::DELETE_UNNAMED_WARNING.into()
            } else {
                rules::delete_warning(name)
            };
            tile = tile.child(words(s, warning, p.ink_2));
        }
        tile = tile.child(delete_button(s, pane, file));
        if let Some(source::Write::Failed(error)) = s.data.archive_fleet.deletes.get(id) {
            let facts = rules::Facts {
                name,
                computer: s.data.this_label().unwrap_or("This computer"),
                source_computer: None,
                holder_name: None,
                modules: &[],
            };
            let line = rules::delete_result_words(error, &facts, s.data.operator_prompt());
            tile = tile.child(words(s, line, p.danger).role("status"));
        } else if let Some(copy) = s.data.archive_fleet.copies.get(id) {
            let line = match copy {
                archive::Copy::Idle => None,
                archive::Copy::Saving { percent, .. } => Some(rules::saving_copy(*percent)),
                archive::Copy::Saved(path) => {
                    Some(rules::copy_saved_to(&path.display().to_string()))
                }
                archive::Copy::Failed(_) => Some(rules::COPY_FAILED.into()),
                archive::Copy::PickerFailed(words) => Some((*words).into()),
            };
            if let Some(line) = line {
                let ink = if matches!(copy, archive::Copy::PickerFailed(_)) {
                    p.danger
                } else {
                    p.ink_2
                };
                tile = tile.child(words(s, line, ink).role("status"));
            }
        }
    }
    tile
}

fn words(_s: &App, line: impl AsRef<str>, ink: rune::Color) -> El {
    text(line.as_ref())
        .font(rune::TextStyle::new(12., REGULAR).lh(12. * crate::panes::LINE_HEIGHT))
        .color(ink)
        .min_w(0.)
        .max_lines(2)
}

fn actions(s: &App, pane: u64, file: &str, agent: Option<&str>, width: f32) -> El {
    let id = file.to_owned();
    let bring = foot_action(s, "fleet-archive-bring", rules::BRING_BACK, Weight::Primary)
        .into_control()
        .key(bring_key(pane, file))
        .focusable(true)
        .min_w(0.)
        .shrink()
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if picked(s, tx.window_key(), pane, &id) {
                crate::dialog::restore::open_card(s, &id, tx);
            }
        });
    let id = file.to_owned();
    let saving = matches!(
        s.data.archive_fleet.copies.get(file),
        Some(archive::Copy::Saving { .. })
    );
    let save_label = if saving {
        rules::CANCEL
    } else {
        rules::SAVE_COPY
    };
    let save = foot_action(s, "fleet-archive-save", save_label, Weight::Plain)
        .into_control()
        .key(save_key(pane, file))
        .focusable(true)
        .min_w(0.)
        .shrink()
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if saving && picked(s, tx.window_key(), pane, &id) {
                archive::cancel_card_copy(s, &id);
                tx.instant();
            } else if !saving {
                choose_copy(s, pane, &id, tx);
            }
        });
    let retire = agent.map(|agent| {
        let agent = agent.to_owned();
        let file = file.to_owned();
        foot_action(s, "fleet-archive-retire", rules::RETIRE, Weight::Plain)
            .into_control()
            .key(retire_key(pane, &file))
            .focusable(true)
            .min_w(0.)
            .shrink()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if picked(s, tx.window_key(), pane, &file)
                    && source::local_file(s, &file).is_some()
                    && s.agent(&agent)
                        .and_then(|agent| agent.place.as_ref())
                        .is_some_and(|place| {
                            place.is_archived() && place.archive_id.as_deref() == Some(&file)
                        })
                {
                    crate::dialog::details::open_agent_retirement(s, &agent, tx);
                }
            })
    });
    if width >= 320. {
        row().center_y()
    } else {
        col()
    }
    .w_full()
    .min_w(0.)
    .gap(S6)
    .children([bring, save])
    .children(retire)
}

fn choose_copy(s: &mut App, pane: u64, file: &str, tx: &mut Tx) {
    if !picked(s, tx.window_key(), pane, file)
        || source::local_file(s, file).is_none()
        || matches!(
            s.data.archive_fleet.copies.get(file),
            Some(archive::Copy::Saving { .. })
        )
        || !s.allows("fleet-archive-save", &wire::save_copy_operation(file), tx)
    {
        return;
    }
    let view = s.view_of(tx.window_key()).id.clone();
    let file = file.to_owned();
    if matches!(
        s.data.archive_fleet.copies.get(&file),
        Some(archive::Copy::PickerFailed(_))
    ) {
        s.data.archive_fleet.copies.remove(&file);
    }
    tx.save_file(
        FileDialogOptions {
            title: rules::SAVE_COPY.into(),
            ..Default::default()
        },
        move |s: &mut App, answer, tx| {
            use crate::ui::file_dialog::{Kind, answer as picked_file};
            let answer = picked_file(answer, Kind::Save, "archived Fonsos: save window");
            if s.view_of(tx.window_key()).id == view
                && picked(s, tx.window_key(), pane, &file)
                && s.shown_panes(tx.window_key())
                    .contains(&(pane, crate::views::Component::Fleet))
            {
                match answer {
                    Ok(Some(path)) => archive::copy_from_card(s, file, path, tx),
                    Ok(None) => {}
                    Err(words) => {
                        s.data
                            .archive_fleet
                            .copies
                            .insert(file, archive::Copy::PickerFailed(words));
                    }
                }
            }
        },
    );
}

pub(crate) fn delete_hold(
    s: &App,
    which: impl Which,
    pane: u64,
    file: &str,
) -> Option<std::time::Duration> {
    if !s
        .windows
        .get(which)
        .panes
        .fleet
        .delete_visible
        .borrow()
        .get(&pane)
        .is_some_and(|seen| seen.file == file && seen.visible.get())
    {
        return None;
    }
    deletable(s, which, pane, file).map(|_| rules::DELETE_HOLD)
}

fn deletable<'a>(s: &'a App, which: impl Which, pane: u64, file: &str) -> Option<&'a wire::File> {
    if !picked(s, which, pane, file)
        || matches!(
            s.data.archive_fleet.deletes.get(file),
            Some(source::Write::Sending)
        )
        || matches!(
            s.data.archive_fleet.copies.get(file),
            Some(archive::Copy::Saving { .. })
        )
    {
        return None;
    }
    source::local_file(s, file)
}

fn held_input(key: &Key) -> Option<&'static str> {
    match key {
        Key::Enter => Some("Enter"),
        Key::Text(letter) if letter == " " => Some("Space"),
        _ => None,
    }
}

fn delete_button(s: &InWindow, pane: u64, file: &wire::File) -> El {
    let window = s.id();
    use alfonso_core::gate::Press;
    let key = delete_key(pane, &file.archive_id);
    let id = file.archive_id.clone();
    let enabled = deletable(s, window, pane, &id).is_some();
    let button = foot_action(
        s,
        "fleet-archive-delete",
        rules::DELETE_FILE,
        Weight::PlainDanger,
    )
    .into_control()
    .key(&key)
    .min_w(0.)
    .shrink()
    .focusable(enabled)
    .disabled(!enabled);
    let progress =
        s.windows.get(window).holds.progress(&key).or_else(|| {
            (s.data.archive_fleet.delete_preview.as_ref() == Some(&id)).then_some(0.55)
        });
    let visible = {
        let mut drawn = s.window().panes.fleet.delete_visible.borrow_mut();
        let seen = drawn.entry(pane).or_insert_with(|| DeleteVisibility {
            file: id.clone(),
            visible: Rc::new(Cell::new(false)),
        });
        if seen.file != id {
            *seen = DeleteVisibility {
                file: id.clone(),
                visible: Rc::new(Cell::new(false)),
            };
        }
        Rc::clone(&seen.visible)
    };
    let drag_id = id.clone();
    button
        .clip_rounded(6.)
        .on_visible_any(move |on, tx| {
            if visible.get() != on {
                visible.set(on);
            }
            tx.live_only();
        })
        .children(progress.map(|progress| {
            row()
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .a11y_hidden()
                .children([
                    rune::el()
                        .grow(progress.max(0.001))
                        .h_full()
                        .fill(s.palette.danger.alpha(0.22)),
                    rune::el().grow((1. - progress).max(0.001)).h_full(),
                ])
        }))
        .on_drag(move |s: &mut App, drag, tx| match drag.phase {
            Phase::Down => s.begin_archive_delete(
                pane,
                &drag_id,
                None,
                Press::of_pointer(false, drag.clicks as usize),
                tx,
            ),
            Phase::Up => {
                s.release_archive_delete(None, tx);
            }
            Phase::Move => {}
        })
        .on_key(move |s: &mut App, ev, tx| {
            let Some(input) = held_input(&ev.key) else {
                return false;
            };
            if ev.mods == Mods::default() && !tx.key_repeat() {
                let press = s.key_press(tx);
                s.begin_archive_delete(pane, &id, Some(input.to_owned()), press, tx);
            }
            true
        })
        .on_key_up(move |s: &mut App, ev, tx| {
            held_input(&ev.key).is_some_and(|key| s.release_archive_delete(Some(key), tx))
        })
        .on_physical_input(move |s: &mut App, input, tx| {
            if matches!(input, PhysicalInput::FocusLost) {
                s.reset_focus_lost(tx);
            }
            false
        })
}
