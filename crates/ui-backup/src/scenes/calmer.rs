use serde_json::json;

use super::*;

fn overview(s: &mut App, overview: &Value) {
    s.data.backup.overview = Some(serde_json::from_value(overview.clone()).unwrap());
}

pub(super) fn enrollment(s: &mut App, needs_account: bool) {
    s.show_view_keyed(rules::TITLE);
    let setup = if needs_account {
        json!({"state": "needs_account", "invitation": "unknown"})
    } else {
        json!({"state": "off", "invitation": "not_invited"})
    };
    overview(s, &json!({"state": "off", "setup": setup}));
    s.data.backup.points = Some(Vec::new());
}

pub(super) fn folder_not_saved(s: &mut App) {
    story(s, "rest");
    let all: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/engram-folder-did-not-fit-1230-pretag/replies.json"
    ))
    .unwrap();
    overview(
        s,
        &all["overview-project-folder-did-not-fit"]["reply"]["result"],
    );
}

pub(super) fn point(s: &mut App, parts: bool) {
    story(s, "opened");
    let mut point = super::point();
    point.captured_at = SAMPLED + 150 * 60_000;
    point.entries = Some(10);
    point.deletable_reason = None;
    let where_ = top(&point);
    s.pin_sample_time(point.captured_at + 60_000);
    if let Some(overview) = s.data.backup.overview.as_mut() {
        overview.last_backup_at = Some(point.captured_at);
        overview.next_backup_at = Some(point.captured_at + 86_400_000);
    }
    s.data.backup.usage = Some(
        serde_json::from_value(json!({
            "usedBytes": 27_000_000, "limitBytes": 50_000_000_000_u64,
            "liveBytes": 27_000_000,
        }))
        .unwrap(),
    );
    s.data.backup.points = Some(vec![point]);
    if let Some(computer) = s
        .data
        .backup
        .computers
        .as_mut()
        .and_then(|list| list.first_mut())
    {
        computer.name = Some("cedar".into());
    }
    let entries = [
        ("prefrontal/chat", "module_db", 6_100_000),
        ("basal/tasks", "folder", 595_000),
        ("occipital/database", "module_db", 2_000_000),
        ("occipital/writer-lease", "folder", 200_000),
        ("magic-context/memories", "module_db", 9_800_000),
        ("claustrum/keys", "module_db", 328_000),
        ("broca/history", "module_db", 5_800_000),
        ("astrocyte/spending", "module_db", 1_600_000),
        ("engram/settings", "settings", 96_000),
        ("repo/mira/Project notes", "repo", 212_000),
    ]
    .into_iter()
    .map(|(entry, kind, size)| {
        serde_json::from_value(json!({"entry": entry, "kind": kind, "size": size})).unwrap()
    })
    .collect();
    s.data.backup.seed_listing(
        where_,
        Listing {
            entries,
            read: true,
            ..Listing::default()
        },
    );
    if parts {
        let pane = s
            .shown_panes(s.windows.first_id())
            .into_iter()
            .find(|(_, component)| *component == alfonso_desktop::views::Component::Backup)
            .unwrap()
            .0;
        let view = &mut s.windows.scene_mut().of_mut::<State>().view;
        view.module_parts = true;
        view.hovered_part = Some((pane, 2));
    }
}

pub(super) fn long(s: &mut App) {
    point(s, false);
    let point = s.data.backup.points.as_ref().unwrap()[0].clone();
    let place = top(&point);
    let mut listing = s.data.backup.listing(&place).unwrap().clone();
    listing.entries.last_mut().unwrap().entry = format!(
        "repo/mira/{}",
        "ConsolidatedProjectNotesAndCustomerCorrespondence".repeat(7)
    );
    s.data.backup.seed_listing(place, listing);
    if let Some(computer) = s
        .data
        .backup
        .computers
        .as_mut()
        .and_then(|list| list.first_mut())
    {
        computer.name = Some("ComputerWithALongName".repeat(7));
    }
}
