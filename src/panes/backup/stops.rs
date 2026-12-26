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
use super::{boxes, draw, own, point_of, recovery};
use crate::panes::stops::Stop;
use crate::state::InWindow;

pub(crate) fn of(s: &InWindow, pane: u64) -> Vec<Stop> {
    // While backup is being set up, Tab is Rune's and goes to every control.
    if super::shows_setup(s, s.id()) {
        return Vec::new();
    }
    let button = |name: &str| Stop::new(format!("backup-{pane}-{name}"));
    let held = &s.data.backup;
    let on = held.overview.as_ref().is_none_or(rules::is_on);
    let mut stops = Vec::new();
    let toggling = held.toggle.as_ref().is_some_and(|writing| writing.out);
    if held.overview.is_some() && on && !toggling {
        stops.push(button("toggle"));
    }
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
    let moving = held.recovery.as_ref().is_some_and(|moving| moving.out);
    if recovery::face(s)
        .button
        .is_some_and(|offer| !(offer == Offer::Move && moving))
    {
        stops.push(button("recovery"));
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

/// What stands between the restore points: each computer's Delete older…, the
/// box it opens, and Try again under the last one.
fn points(s: &InWindow, pane: u64) -> Vec<Stop> {
    let held = &s.data.backup;
    let Some(points) = held.points.as_deref().filter(|points| !points.is_empty()) else {
        return Vec::new();
    };
    let in_row = |key: String, row: String| Stop::in_list(key, format!("backup-{pane}"), row);
    let (now, zone) = (s.fleet_model().now, s.zone());
    let mut stops = Vec::new();
    for group in rules::groups(points, held.computers.as_deref(), now, zone) {
        if deleting::offers_older(group.points.iter().copied()) {
            stops.push(in_row(
                boxes::older_key(pane, group.computer),
                draw::group_row(&group.name),
            ));
        }
        let Some((_, held)) = boxes::shown_older(s, s.id(), group.computer) else {
            continue;
        };
        let row = draw::older_row(group.computer);
        if !boxes::deleting(s) {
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
        if offered {
            stops.push(in_row(format!("backup-{pane}-older-confirm"), row.clone()));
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
                stops.push(button("delete-confirm"));
            }
            stops.push(button("box-close"));
        }
    }
    if let Some((_, _, writing)) = boxes::shown_export(s, s.id()) {
        if !writing.is_some_and(|writing| writing.out) {
            stops.extend([button("export-change"), button("export-confirm")]);
        }
        stops.push(button("box-close"));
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
        stops.push(Stop::new(format!("backup-{pane}-limit-save")));
    }
    stops.push(Stop::new(format!("backup-{pane}-limit-cancel")));
    stops
}
