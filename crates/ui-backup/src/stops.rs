//! The buttons Tab stops at on the Backup & Restore place, in the order the
//! page draws them: Pause, the running job's, what stands over the restore
//! points or the one opened with its boxes, the storage limit and the Recovery
//! card's. The restore points and the rows of one opened are the arrows'.
//! Restore… on a row is `r`.

use alfonso_core::panes::backup::delete::{self as deleting, Deletable};
use alfonso_core::panes::backup::recovery::Button as Offer;
use alfonso_core::panes::backup::{self as rules, export as exports};
use alfonso_core::wire::backup::Place;

use super::jobs::{self, Button as JobButton};
use super::{Rows, boxes, cannot_ask, dialog, draw, own, point_of, recovery, removal, rows};
use alfonso_desktop::panes::stops::Stop;
use alfonso_desktop::state::InWindow;

pub(crate) fn of(s: &InWindow, pane: u64) -> Vec<Stop> {
    // While backup is being set up, Tab is Rune's and goes to every control.
    if own(s, s.id()).replacement.is_some()
        || super::shows_setup(s, s.id())
        || !super::page_ready(s)
    {
        return Vec::new();
    }
    let button = |name: &str| Stop::new(format!("backup-{pane}-{name}"));
    let held = &s.data.backup;
    let on = held.overview.as_ref().is_none_or(rules::is_on);
    let mut stops = Vec::new();
    let toggling = held.toggle.as_ref().is_some_and(|writing| writing.out);
    if held.overview.is_some() && on && !toggling {
        let toggle = draw::toggle_key(pane);
        // The line under the page's title stands before the button at its end.
        stops.extend(cannot_ask::stop(s, &toggle, held.toggle.as_ref()));
        stops.push(Stop::new(toggle));
    }
    let export = own(s, s.id()).export_problem.as_ref();
    let page = alfonso_desktop::holder::pane_key(pane);
    stops.extend(cannot_ask::stop(s, &page, export));
    stops.extend(job(s, pane));
    match &own(s, s.id()).open {
        Some(place) => {
            stops.push(button("back"));
            stops.extend(opened(s, pane, place));
        }
        None => stops.extend(points(s, pane)),
    }
    if on {
        stops.extend(limit(s, pane));
    }
    if let Some(keys) = recovery::lock_stops(s, pane) {
        stops.extend(keys.map(Stop::new));
    } else {
        let moving = held.recovery.as_ref().is_some_and(|moving| moving.out);
        let face = recovery::face(s);
        stops.extend(recovery::more_info(&face, pane).map(|info| Stop::new(info.sign_key())));
        if face
            .button
            .is_some_and(|offer| !(offer == Offer::Move && moving))
        {
            stops.push(button("recovery"));
        }
        stops.extend(recovery::set_up(s, pane).map(Stop::new));
    }
    stops.extend(removal::stops(s, pane));
    if !alfonso_desktop::area::unpaired_backup_computers(s).is_empty() {
        stops.push(Stop::new(draw::computers_link_key(pane)));
    }
    stops
}

/// The job card's buttons, then its details of damaged files and Copy for a
/// folder that couldn't be opened.
fn job(s: &InWindow, pane: u64) -> Vec<Stop> {
    let held = &s.data.backup;
    let Some(job) = held.job.as_ref() else {
        return Vec::new();
    };
    let line = jobs::line(job, None);
    let cancelling = held.cancel.as_ref().is_some_and(|writing| writing.out);
    let mut stops: Vec<Stop> = line
        .buttons
        .iter()
        .filter(|button| !(**button == JobButton::Cancel && cancelling))
        .map(|button| Stop::new(draw::job_button_key(pane, *button)))
        .collect();
    let cancel = draw::job_button_key(pane, JobButton::Cancel);
    stops.extend(line.lines.iter().filter_map(|said| {
        let couldnt = draw::cancel_cannot_ask(s, said);
        cannot_ask::shown(s, &cancel, couldnt).map(Stop::new)
    }));
    if line.damaged.iter().any(|file| file.detail.is_some()) {
        stops.push(Stop::new(draw::details_key(pane)));
    }
    let unopened = own(s, s.id())
        .open_failure
        .failure()
        .is_some_and(|failure| job.folder.as_deref() == Some(failure.path()));
    if unopened && line.buttons.contains(&JobButton::Show) {
        stops.push(Stop::new(draw::OPEN_FAILURE_COPY.into()));
    }
    stops
}

/// What stands between the restore points: each computer's Delete older… and a
/// removed one's Delete all…, the box they open, and Try again under the last
/// one.
fn points(s: &InWindow, pane: u64) -> Vec<Stop> {
    let held = &s.data.backup;
    let Some(points) = held.points.as_deref().filter(|points| !points.is_empty()) else {
        return Vec::new();
    };
    let in_row = |key: String, row: String| Stop::in_list(key, format!("backup-{pane}"), row);
    let (now, zone) = (s.shown_now(), s.zone());
    let mut stops = Vec::new();
    for group in rules::groups(points, held.computers.as_deref(), now, zone) {
        if deleting::offers_older(group.points.iter().copied()) {
            stops.push(in_row(
                boxes::older_key(pane, group.computer),
                draw::group_row(group.computer),
            ));
        }
        if rules::removed_computer(group.computer, held.computers.as_deref()).is_some() {
            stops.push(in_row(
                boxes::all_key(pane, group.computer),
                draw::group_row(group.computer),
            ));
        }
        let Some((span, held)) = boxes::shown_older(s, s.id(), group.computer) else {
            continue;
        };
        let row = draw::older_row(group.computer);
        if span.is_some() && !boxes::deleting(s) {
            stops.push(in_row(boxes::spans_key(pane), row.clone()));
        }
        let offered = held.is_some_and(|held| {
            held.read_failure.is_none()
                && !held.sending()
                && !held.reading
                && held
                    .plan
                    .as_ref()
                    .is_some_and(|plan| !plan.delete.is_empty())
        });
        let write = held.and_then(|held| held.write.as_ref());
        if offered {
            let confirm = format!("backup-{pane}-older-confirm");
            let couldnt = write.is_some_and(|writing| writing.cannot_ask);
            let set_up = cannot_ask::shown(s, &confirm, couldnt);
            stops.extend(set_up.map(|key| in_row(key, row.clone())));
            stops.push(in_row(confirm, row.clone()));
        }
        stops.push(in_row(format!("backup-{pane}-box-close"), row));
    }
    if held.older_unread() {
        stops.push(in_row(
            format!("backup-{pane}-older-again"),
            draw::OLDER_UNREAD_ROW.into(),
        ));
    }
    stops
}

/// Export… and Delete… of the restore point opened, then the box one of them
/// opened.
fn opened(s: &InWindow, pane: u64, place: &Place) -> Vec<Stop> {
    let button = |name: &str| Stop::new(format!("backup-{pane}-{name}"));
    let Some(point) = point_of(s, s.id(), place).filter(|_| boxes::at_top(place)) else {
        return Vec::new();
    };
    let parts = own(s, s.id()).module_parts;
    let rows = rows(s, place, parts);
    if let Rows::Parts(parts) = rows {
        if place.manifest_id.is_none() || s.data.backup.changed_points.contains(place) {
            return Vec::new();
        }
        return (0..parts.len())
            .map(|at| {
                Stop::in_list(
                    dialog::row_button(pane, at),
                    format!("backup-{pane}-parts-list"),
                    format!("backup-parts-{at}"),
                )
            })
            .collect();
    }
    let mut stops = Vec::new();
    if exports::offered(point) {
        stops.push(Stop::new(boxes::export_key(pane)));
    }
    if matches!(deleting::deletable(point), Deletable::Offered) && !boxes::previewing(s, point) {
        stops.push(Stop::new(boxes::delete_key(pane)));
    }
    if let Some((_, held)) = boxes::shown_delete(s, s.id()) {
        if held.read_failure.is_some() {
            stops.push(button("box-close"));
        } else if let Some(plan) = &held.plan {
            if deleting::one_kept(plan).is_none() && !held.sending() && !held.reading {
                let confirm = format!("backup-{pane}-delete-confirm");
                stops.extend(cannot_ask::stop(s, &confirm, held.write.as_ref()));
                stops.push(Stop::new(confirm));
            }
            stops.push(button("box-close"));
        }
    }
    if let Some((_, _, writing)) = boxes::shown_export(s, s.id()) {
        if !writing.is_some_and(|writing| writing.out) {
            let confirm = format!("backup-{pane}-export-confirm");
            stops.push(button("export-change"));
            let refused = boxes::export_refused(s, s.id());
            stops.extend(cannot_ask::stop(s, &confirm, refused));
            stops.push(Stop::new(confirm));
        }
        stops.push(button("box-close"));
    }
    if matches!(rows, Rows::Entries(entries) if !entries.parts.is_empty()) {
        stops.push(Stop::in_list(
            format!("backup-{pane}-contents"),
            format!("backup-{pane}-entry-list"),
            "backup-entry-0".into(),
        ));
    }
    stops
}

/// The storage limit's button, or its field with Save and Cancel.
fn limit(s: &InWindow, pane: u64) -> Vec<Stop> {
    let Some((_, writing)) = boxes::shown_limit(s, s.id()) else {
        return vec![Stop::new(boxes::change_key(pane))];
    };
    let mut stops = vec![Stop::new(boxes::field_key(pane))];
    if !writing.is_some_and(|writing| writing.out) {
        let save = format!("backup-{pane}-limit-save");
        stops.extend(cannot_ask::stop(s, &save, writing));
        stops.push(Stop::new(save));
    }
    stops.push(Stop::new(format!("backup-{pane}-limit-cancel")));
    stops
}
