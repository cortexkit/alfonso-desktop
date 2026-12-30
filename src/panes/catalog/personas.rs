//! The Catalog's private personas and the persona buttons: this computer's
//! private personas as rows of the list, New persona… over the Personas
//! list, and what a press on a persona card's button opens.
//!
//! Every button acts only on what it was drawn for. Its press works out
//! what the card would show now and opens something only when that is the
//! same persona, on the same computer, over the same connection
//! (`alfonso_core::panes::persona_editor::pressed`).

use alfonso_core::panes::catalog::{self as rules, Chip, Pick, installed_row};
use alfonso_core::panes::persona_authoring::ComputerId;
use alfonso_core::panes::persona_editor::{
    self as persona, Drawn, Entry, Offers, Opens, Origin, Press, Subject, renewals,
};
use alfonso_core::phrases::Sentences as _;
use alfonso_core::wire::cloud_catalog::browse::{Kind, Package};
use alfonso_core::wire::persona_authoring::private::{ForkedFrom, ListRow};
use alfonso_core::wire::persona_authoring::{ExactVersion, PackageName, SlotReference};
use rune::{Cursor, El, Tx, row, text};

use super::super::GUTTER;
use super::{ROW_PAD, command, mark, own, row_key, row_text, surface};
use crate::state::{App, InWindow, Which};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{CATALOG_ORIGIN, RADIUS_CARD, S8, S10, S12, TITLE, TOOL_DESCRIPTION};

/// The room between a card's buttons.
const BUTTON_GAP: f32 = 14.;

/// The computer whose private personas the Catalog lists: this one. Its
/// name may change; this never does.
pub(crate) const HERE: &str = "this-computer";

/// This computer's name, when it is known.
pub(crate) fn computer_name(s: &App) -> Option<&str> {
    s.data.this_label()
}

/// The private personas the list of window `which` shows, once a read of
/// them has answered over the current connection.
pub(crate) fn shown_private(s: &App, which: impl Which) -> Vec<&ListRow> {
    let own = own(s, which);
    s.data.persona_list.list().map_or_else(Vec::new, |list| {
        persona::shown_private(list, own.chip, &own.query.text)
    })
}

/// The private persona `slot` as the list of window `which` shows it.
pub(crate) fn private_row<'a>(
    s: &'a App,
    which: impl Which,
    slot: &SlotReference,
) -> Option<&'a ListRow> {
    shown_private(s, which)
        .into_iter()
        .find(|row| row.slot() == slot)
}

/// The title the Catalog gives the persona `name`, when its list holds it.
pub(crate) fn base_title<'a>(s: &'a App, name: &PackageName) -> Option<&'a str> {
    s.data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .find(|package| package.name == name.as_str())?
        .title
        .as_deref()
}

/// The line that says an update of what `row` builds on waits for an edit.
pub(super) fn waiting_line(s: &App, row: &ListRow) -> Option<String> {
    let update = renewals::waiting(row)?;
    let title = base_title(s, &update.package);
    Some(renewals::waiting_line(update, title))
}

/// The row of private persona `row` in the list of pane `pane`.
pub(super) fn private_list_row(s: &InWindow, pane: u64, row: &ListRow) -> El {
    let p = &s.palette;
    let pick = Pick::Private(row.slot().clone());
    if own(s, s.id()).chip == Chip::Personas {
        return persona_row(
            s,
            pane,
            pick,
            row.title(),
            row.description(),
            waiting_line(s, row),
        );
    }
    let picked = s.window().panes.catalog.pick.as_ref() == Some(&pick);
    let place = persona::private_line(computer_name(s));
    let waits = waiting_line(s, row);
    let label = [row.title(), row.description(), place.as_str()]
        .into_iter()
        .chain(waits.as_deref())
        .collect::<Vec<_>>()
        .sentences();
    surface(picked, p)
        .key(row_key(pane, &pick))
        .role("button")
        .label(label)
        .focusable(true)
        .focus_selected(picked)
        .child(mark::draw(s, Kind::Persona, None, mark::Mark::Row))
        .child(
            row_text()
                .child(
                    text(row.title())
                        .font(TITLE)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                // The person's own words for the persona, drawn as plain text.
                .child(
                    text(row.description())
                        .font(TOOL_DESCRIPTION)
                        .color(p.ink_2)
                        .min_w(0.)
                        .wrap_anywhere()
                        .max_lines(3),
                )
                .child(
                    text(place)
                        .font(CATALOG_ORIGIN)
                        .color(p.link_ink)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                )
                .children(waits.map(|waits| {
                    text(waits)
                        .font(CATALOG_ORIGIN)
                        .color(p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere()
                })),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| super::pick_row(s, pane, pick.clone(), tx))
}

pub(super) fn installed_list_row(s: &InWindow, pane: u64, package: &Package) -> Option<El> {
    installed_row(package, s.data.cloud_catalog.installed.as_ref())?;
    let pick = Pick::Package(package.name.clone());
    Some(persona_row(
        s,
        pane,
        pick,
        package.title.as_deref().unwrap_or(&package.name),
        &package.summary,
        None,
    ))
}

fn persona_row(
    s: &InWindow,
    pane: u64,
    pick: Pick,
    title: &str,
    summary: &str,
    note: Option<String>,
) -> El {
    let p = &s.palette;
    let picked = own(s, s.id()).pick.as_ref() == Some(&pick);
    let label = [title, summary]
        .into_iter()
        .chain(note.as_deref())
        .collect::<Vec<_>>()
        .sentences();
    let controls = drawn_for(s, s.id(), &pick).into_iter().flat_map(|drawn| {
        let is_private = matches!(pick, Pick::Private(_));
        let main = if is_private { Press::Edit } else { Press::Fork };
        let mut controls = Vec::new();
        if offers(s).allows(main) {
            let control = row_action_key(pane, &pick, main.words());
            let (drawn, pick, back) = (drawn.clone(), pick.clone(), control.clone());
            controls.push(
                command(p, main.words(), Weight::Plain, Size::Compact, true)
                    .key(control)
                    .label(format!("{} {title}", main.words()))
                    .press_on_return()
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        press_row(s, &pick, &drawn, main, &back, tx)
                    }),
            );
        }
        if is_private
            && offers(s)
                .presses(drawn.subject.as_ref())
                .iter()
                .any(|press| *press != Press::Edit)
        {
            let more = rules::personas::MORE;
            let control = row_action_key(pane, &pick, more);
            let open = s
                .window()
                .menu
                .as_ref()
                .is_some_and(|menu| menu.anchored_to(&control));
            let pick = pick.clone();
            controls.push(crate::menu::trigger(
                command(p, more, Weight::Plain, Size::Compact, true)
                    .key(control.clone())
                    .label(format!("More for {title}"))
                    .press_on_return()
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        open_more(s, pane, &pick, &drawn, &control, tx)
                    }),
                open,
            ));
        }
        controls
    });
    // A press on the card opens the persona, up to its buttons. So the room
    // around the words belongs to them, and the card itself shows the arrow.
    surface(picked, p)
        .px(0.)
        .py(0.)
        .gap(0.)
        .cursor(Cursor::Default)
        .child(
            row_text()
                .grow(1.)
                .pl(S10)
                .pr(S8)
                .py(ROW_PAD)
                .radius(RADIUS_CARD)
                .cursor(Cursor::Pointer)
                .key(row_key(pane, &pick))
                .role("button")
                .label(label)
                .focusable(true)
                .focus_selected(picked)
                .child(
                    text(title)
                        .font(TITLE)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(
                    text(summary)
                        .font(TOOL_DESCRIPTION)
                        .color(p.ink_2)
                        .min_w(0.)
                        .wrap_anywhere()
                        .max_lines(3),
                )
                .children(note.map(|note| {
                    text(note)
                        .font(CATALOG_ORIGIN)
                        .color(p.ink_3)
                        .min_w(0.)
                        .wrap_anywhere()
                }))
                .on_press({
                    let pick = pick.clone();
                    move |s: &mut App, tx: &mut Tx| super::pick_row(s, pane, pick.clone(), tx)
                }),
        )
        .child(
            row()
                .center_y()
                .gap(BUTTON_GAP)
                .pr(S10)
                .py(ROW_PAD)
                .children(controls),
        )
}

fn row_action_key(pane: u64, pick: &Pick, action: &str) -> String {
    format!("{}-{action}", row_key(pane, pick))
}

fn open_more(s: &mut App, pane: u64, pick: &Pick, drawn: &Drawn, back: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if own(s, window).chip != Chip::Personas || drawn_for(s, window, pick).as_ref() != Some(drawn) {
        return;
    }
    let items = offers(s)
        .presses(drawn.subject.as_ref())
        .into_iter()
        .filter(|press| *press != Press::Edit)
        .map(|one| {
            let (drawn, pick, back) = (drawn.clone(), pick.clone(), back.to_owned());
            let mut item = crate::menu::Item::action(one.words(), move |s, tx| {
                press_row(s, &pick, &drawn, one, &back, tx)
            });
            item.destructive = one == Press::Delete;
            item
        })
        .collect::<Vec<_>>();
    if !items.is_empty() {
        crate::menu::Opened::new(back.into(), rules::personas::MORE, items)
            .bound_to(s.view_of(tx.window_key()).id.clone(), Some(pane))
            .show(s, tx);
    }
}

/// The buttons this computer can answer for now.
fn offers(s: &App) -> Offers {
    s.data.persona_list.offers
}

/// Whether New persona… stands over the list in `window`: while the chips
/// show the personas and this computer can keep one.
pub(super) fn offers_new(s: &App, window: impl Which) -> bool {
    own(s, window).chip == Chip::Personas && offers(s).allows(Press::New)
}

/// Presses New persona… from the keyboard, on pane `pane`.
pub(super) fn press_new(s: &mut App, pane: u64, tx: &mut Tx) {
    let drawn = new_drawn(s);
    press(s, pane, &drawn, Press::New, tx);
}

/// New persona…, beneath the chips.
pub(super) fn new_persona(s: &InWindow, pane: u64) -> Option<El> {
    if !offers_new(s, s.id()) {
        return None;
    }
    let drawn = new_drawn(s);
    Some(
        row().w_full().min_w(0.).px(GUTTER).pb(S12).child(
            command(
                &s.palette,
                persona::NEW_PERSONA,
                Weight::Plain,
                Size::Form,
                true,
            )
            .on_press(move |s: &mut App, tx: &mut Tx| {
                press(s, pane, &drawn, Press::New, tx);
            })
            .press_on_return()
            .key(button_key(pane, Press::New)),
        ),
    )
}

/// The key of a persona button on pane `pane`.
pub(crate) fn button_key(pane: u64, press: Press) -> String {
    let name = match press {
        Press::New => "new",
        Press::Edit => "edit",
        Press::Fork => "fork",
        Press::Publish => "publish",
        Press::Delete => "delete",
    };
    format!("catalog-{pane}-persona-{name}")
}

/// What New persona… is drawn for: this computer over the current
/// connection.
fn new_drawn(s: &App) -> Drawn {
    Drawn {
        computer: ComputerId::new(HERE),
        generation: s.data.persona_list.generation,
        subject: None,
    }
}

/// What the side of window `which` would draw a persona card for now: the
/// private persona picked, or the Catalog persona picked when it is
/// installed here at an exact version. None for anything else.
pub(crate) fn drawn_now(s: &App, which: impl Which) -> Option<Drawn> {
    let which = s.windows.id_of(which);
    drawn_for(s, which, own(s, which).pick.as_ref()?)
}

fn drawn_for(s: &App, which: crate::state::WindowId, pick: &Pick) -> Option<Drawn> {
    let subject = match pick {
        Pick::Private(slot) => {
            let row = private_row(s, which, slot)?;
            Subject::Private {
                slot: row.slot().clone(),
                title: row.title().to_owned(),
            }
        }
        Pick::Package(name) => {
            let package = super::shown_packages(s, which)
                .into_iter()
                .find(|package| &package.name == name && package.kind == Kind::Persona)?;
            let installed = installed_row(package, s.data.cloud_catalog.installed.as_ref())?;
            Subject::Installed {
                release: ForkedFrom {
                    name: PackageName::parse(&installed.name)?,
                    version: ExactVersion::parse(&installed.version)?,
                },
                title: rules::package_label(&package.name, package.title.as_deref()),
            }
        }
        Pick::Server(_)
        | Pick::LocalServer(_)
        | Pick::NotInstalled(_)
        | Pick::Entry(_)
        | Pick::LocalOnly { .. } => return None,
    };
    Some(Drawn {
        subject: Some(subject),
        ..new_drawn(s)
    })
}

pub(super) fn row_tab(s: &App, pane: u64, back: bool, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let own = own(s, window);
    if own.chip != Chip::Personas {
        return false;
    }
    let Some(pick) = own.pick.as_ref() else {
        return false;
    };
    let Some(drawn) = drawn_for(s, window, pick) else {
        return false;
    };
    let presses = offers(s).presses(drawn.subject.as_ref());
    let mut keys = match pick {
        Pick::Private(_) => [
            presses
                .contains(&Press::Edit)
                .then_some(Press::Edit.words()),
            presses
                .iter()
                .any(|press| *press != Press::Edit)
                .then_some(rules::personas::MORE),
        ],
        _ => [
            presses
                .contains(&Press::Fork)
                .then_some(Press::Fork.words()),
            None,
        ],
    }
    .into_iter()
    .flatten()
    .map(|one| row_action_key(pane, pick, one));
    let first = keys.next();
    let second = keys.next();
    let pane_key = crate::holder::pane_key(pane);
    let row = row_key(pane, pick);
    let next = match tx.focused() {
        Some(at) if !back && (at == pane_key || at == row) => first,
        Some(at) if Some(at) == first.as_deref() => {
            if back {
                Some(pane_key.clone())
            } else {
                second
            }
        }
        Some(at) if back && Some(at) == second.as_deref() => first,
        _ => None,
    };
    let Some(next) = next else { return false };
    if next != pane_key {
        tx.scroll_into_view_in(
            super::list_key(pane),
            super::slot_key(pane, &super::Item::Row(pick.clone())),
        );
    }
    crate::ui::focus_when_shown(tx, next);
    true
}

/// The buttons of the card drawn as `drawn` that this computer can answer
/// for, the first the main one; none when it can answer for none.
pub(super) fn buttons(s: &InWindow, pane: u64, drawn: &Drawn) -> Option<El> {
    let p = &s.palette;
    let presses = offers(s).presses(drawn.subject.as_ref());
    if presses.is_empty() {
        return None;
    }
    let row = row()
        .w_full()
        .min_w(0.)
        .gap(BUTTON_GAP)
        .flex_wrap()
        .children(presses.iter().enumerate().map(|(at, &one)| {
            let weight = match one {
                _ if at == 0 => Weight::Primary,
                Press::Delete => Weight::PlainDanger,
                _ => Weight::Plain,
            };
            let drawn = drawn.clone();
            command(p, one.words(), weight, Size::Compact, true)
                .key(button_key(pane, one))
                .press_on_return()
                .on_press(move |s: &mut App, tx: &mut Tx| press(s, pane, &drawn, one, tx))
        }));
    Some(row)
}

/// Whether the private persona cards have a Publish… button.
pub(super) fn publishes(s: &App) -> bool {
    offers(s).allows(Press::Publish)
}

/// `press` on a button drawn as `drawn` on pane `pane`: opens what it names
/// when the card would still be drawn the same now.
fn press(s: &mut App, pane: u64, drawn: &Drawn, press: Press, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    // The computer may have stopped serving it since the button was drawn.
    if !offers(s).allows(press) {
        return;
    }
    let now = match press {
        Press::New => (own(s, window).chip == Chip::Personas).then(|| new_drawn(s)),
        _ => drawn_now(s, window),
    };
    dispatch(
        s,
        window,
        drawn,
        now.as_ref(),
        press,
        button_key(pane, press),
    );
}

fn press_row(s: &mut App, pick: &Pick, drawn: &Drawn, press: Press, back: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if own(s, window).chip != Chip::Personas || tx.key_repeat() || !offers(s).allows(press) {
        return;
    }
    let now = drawn_for(s, window, pick);
    dispatch(s, window, drawn, now.as_ref(), press, back.to_owned());
}

fn dispatch(
    s: &mut App,
    window: crate::state::WindowId,
    drawn: &Drawn,
    now: Option<&Drawn>,
    press: Press,
    back: String,
) {
    let Some(opens) = persona::pressed(drawn, now, press) else {
        return;
    };
    let computer = computer_name(s).map(str::to_owned);
    match opens {
        Opens::Editor(start) => {
            let entry = Entry {
                start,
                computer: drawn.computer.clone(),
                generation: drawn.generation,
                origin: Origin::Catalog,
            };
            crate::dialog::persona_editor::open(s, window, entry, computer, back);
        }
        Opens::Publish { slot, title } => {
            crate::dialog::persona_publish::open(s, window, slot, title, computer, back);
        }
        Opens::Delete { slot, title } => {
            crate::dialog::persona_save::open_delete(s, window, slot, title, computer, back);
        }
    }
}

/// Presses a persona button drawn as `drawn` on pane `pane`, as a press
/// that began on an earlier frame would land.
#[cfg(test)]
pub(crate) fn press_as_drawn(s: &mut App, pane: u64, drawn: &Drawn, one: Press, tx: &mut Tx) {
    press(s, pane, drawn, one, tx);
}
