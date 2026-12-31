//! The parts of the Permissions place that the Fonso's details use without
//! taking the place's filters, focus or folding state with them.

use super::{
    App, By, Grant, InWindow, Row, WindowId, elsewhere, mail_connections, removal_note, rules,
    shared,
};
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::panes::permissions::{SharedRow, View, Workers};
use alfonso_core::wire::permissions::Permissions;
use rune::{El, Tx};

use crate::dialog::details::{PermissionsPress, permissions_machine};
use crate::source::permission_reads::paired::{removal_link, revoke_link};

pub(crate) fn held<'a>(s: &'a App, agent: &str) -> Option<&'a Permissions> {
    Some(match permissions_machine(&s.data, agent) {
        Some(machine) => s.data.permission_computer(machine)?.held,
        None if matches!(s.data.shown_source(agent), ShownSource::Local) => &s.data.permissions,
        None => return None,
    })
}

pub(crate) fn view(s: &App, window: WindowId, agent: &str, workers: Workers, query: &str) -> View {
    let machine = permissions_machine(&s.data, agent);
    let Some(held) = held(s, agent) else {
        return if machine.is_some() {
            View::Reading
        } else {
            View::Failed(alfonso_core::wire::permissions::NO_LINK.to_owned())
        };
    };
    let computers = (held.needs_computer_names() || machine.is_some())
        .then(|| crate::panes::projects::computer_labels(s));
    let called = s.data.machines();
    let shown = rules::Shown {
        alfonso: Some(agent),
        names: &s.data.module_names,
        computers: computers.as_ref(),
        called: &called,
        connections: mail_connections(&s.data),
        computer: held
            .inventory
            .as_ref()
            .filter(|inventory| {
                inventory.catalog_incomplete
                    || (!inventory.last_read.is_empty()
                        && !s.data.links.paired_computers().is_empty())
            })
            .and_then(|_| s.data.this_label()),
        zone: s.zone(),
    };
    let now = s.fleet_model().now;
    let everywhere = &s.windows.get(window).panes.permissions.everywhere;
    let (mut view, computer) = if let Some(machine) = machine {
        elsewhere::with_source(s, machine, true, |one| {
            Some((
                rules::elsewhere::view_on(
                    one,
                    s.data.project_computers.this_computer(),
                    Some(everywhere),
                    &s.model,
                    shown,
                    workers,
                    now,
                ),
                one.name.to_owned(),
            ))
        })
        .unwrap_or((View::Reading, String::new()))
    } else {
        (
            rules::elsewhere::view(
                &rules::elsewhere::Here {
                    held,
                    removals: &s.data.permission_removals,
                    machine: None,
                    everywhere: Some(everywhere),
                },
                &[],
                &s.model,
                shown,
                workers,
                None,
                now,
            ),
            s.data.this_label().unwrap_or("This computer").to_owned(),
        )
    };
    if let View::List(list) = &mut view
        && !query.trim().is_empty()
    {
        let mut rows = rules::elsewhere::listed(held, &[], Some(agent), workers);
        rules::filter(&mut rows, query, |_| computer.clone());
        let visible: std::collections::BTreeSet<_> =
            rows.into_iter().map(|one| one.index).collect();
        let groups = list.given.iter_mut().chain(
            list.workers
                .iter_mut()
                .flat_map(|workers| &mut workers.groups),
        );
        for group in groups {
            group.rows.retain(|row| visible.contains(&row.index));
        }
    }
    view
}

pub(crate) fn mark(s: &InWindow, row: &Row, size: f32) -> El {
    super::service_mark(s, s.id(), row, size)
}

pub(crate) fn notice(s: &App, notice: &rules::Notice) -> El {
    shared::notice(notice, &s.palette)
}

pub(crate) fn computers(s: &InWindow, row: &Row) -> Vec<El> {
    match &row.shared {
        Some(SharedRow::Card(card)) => (0..card.computers.len())
            .map(|at| shared::computer_line(card, at, s.zone(), s.palette.rule, &s.palette))
            .collect(),
        _ => Vec::new(),
    }
}

fn shared_revoke(row: &Row) -> Option<&rules::Card> {
    match &row.shared {
        Some(SharedRow::Card(card))
            if card.scopes.is_some()
                && !row
                    .standing
                    .as_ref()
                    .is_some_and(rules::everywhere::Standing::is_no) =>
        {
            Some(card)
        }
        _ => None,
    }
}

pub(crate) fn unavailable<'a>(s: &App, row: &'a Row) -> Option<&'a str> {
    let one = row.there.as_ref()?;
    one.off.as_deref().or_else(|| {
        if (row.revoke.is_some() && revoke_link(&s.data, &one.machine, &one.grant).is_none())
            || (shared_revoke(row).is_some() && removal_link(&s.data, &one.machine).is_none())
        {
            Some(alfonso_core::wire::permissions::NO_LINK)
        } else {
            None
        }
    })
}

pub(crate) fn revokes(s: &App, row: &Row) -> bool {
    unavailable(s, row).is_none() && (row.revoke.is_some() || shared_revoke(row).is_some())
}

pub(crate) fn revoke(s: &InWindow, row: &Row, pressed: PermissionsPress, tab: i32) -> Option<El> {
    if !revokes(s, row) {
        return None;
    }
    let machine = row.there.as_ref().map(|one| one.machine.clone());
    let (caption, face, grant, shared) = if let Some(card) = shared_revoke(row) {
        let caption = shared::review_caption(row);
        let grant = held(s, pressed.agent())?
            .inventory
            .as_ref()?
            .shown()
            .find(|grant| grant.identity().as_ref() == Some(&card.identity))?
            .clone();
        (
            caption,
            shared::review_face(caption, &s.palette),
            grant,
            Some(card.identity.clone()),
        )
    } else {
        let control = row.revoke.as_ref()?;
        (
            control.label,
            super::button_face(control.label, false, &s.palette),
            control.grant.clone(),
            None,
        )
    };
    let index = row.index;
    Some(crate::ui::pressable(
        rune::el()
            .key(pressed.key())
            .role("button")
            .label(caption)
            .focusable(true)
            .tab_index(tab)
            .keyboard_focus_only()
            .cursor(rune::Cursor::Pointer)
            .shrink_by(0.)
            .child(face.a11y_hidden()),
        move |s: &mut App, tx: &mut Tx| {
            press_revoke(
                s,
                (&grant, index),
                (machine.as_deref(), shared.as_ref()),
                &pressed,
                tx,
            );
        },
    ))
}

pub(crate) fn press_revoke(
    s: &mut App,
    (grant, index): (&Grant, usize),
    (machine, shared): (Option<&str>, Option<&super::Identity>),
    pressed: &PermissionsPress,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    if !pressed.can_open(s, window) {
        return;
    }
    let same = held(s, pressed.agent())
        .and_then(|held| rules::picked(held, Some(pressed.agent()), pressed.workers(), Some(index)))
        .is_some_and(|row| &row == grant);
    if !same {
        return;
    }
    if let Some(identity) = shared {
        crate::dialog::permission_review::open_in_details(
            s,
            machine,
            identity,
            pressed.clone(),
            tx,
        );
    } else if let Some(machine) = machine {
        removal_note::open_there_from(s, 0, machine, grant, Some(pressed.clone()), tx);
    } else {
        super::revoke_from(s, 0, By::Button(index), grant, Some(pressed.clone()), tx);
    }
}
