//! This window’s open update rows and the changes they disclose.

use std::collections::BTreeSet;

use rune::{El, Tx, col, row};

use super::{App, Drawn, InWindow, Part, Pending, compact, note_prose, rules, styled};
use crate::shown::Shown;
use crate::ui::scale::{
    S8, S12, S16, TITLE, UPDATES_DETAIL, UPDATES_DIVIDER, UPDATES_NOTE_RADIUS, UPDATES_ROW_END,
};

type Open = BTreeSet<(String, String)>;

fn pair(part: &Pending) -> (String, String) {
    (part.id.clone(), part.to.clone())
}

/// A disclosure keeps its focus when the same update is opened or closed.
pub(super) fn row_key(pane: u64, part: &Pending) -> String {
    format!(
        "settings-updates-changes-{:016x}-{pane}",
        super::identity(&(&part.id, &part.to))
    )
}

pub(super) fn open(s: &InWindow, part: &Pending) -> bool {
    s.window().update_changes.contains(&pair(part))
}

/// Forget an open version only once the update list no longer offers it.
/// A refreshing or failed check keeps the last known list.
pub(crate) fn retain_changes(s: &mut App) {
    let windows = s.windows.ids();
    if windows
        .iter()
        .all(|id| Shown::peek(&s.windows.get(*id).update_changes).is_empty())
    {
        return;
    }
    let offered: Open = Shown::peek(&s.data.updates)
        .iter()
        .flat_map(|source| source.facts.computer().pending)
        .map(|part| pair(&part))
        .collect();
    for id in windows {
        Shown::apply(&mut s.windows.get_mut(id).update_changes, |open| {
            let before = open.len();
            open.retain(|version| offered.contains(version));
            before != open.len()
        });
    }
}

fn offered(s: &App) -> impl Iterator<Item = Pending> {
    Shown::peek(&s.data.updates)
        .iter()
        .flat_map(|source| source.shown(s, Part::Computer).pending)
        .filter(|part| part.changes.is_some())
}

/// A disclosure is local to this window and sends nothing. An update that
/// is no longer offered can't be opened.
pub(super) fn toggle(s: &mut App, part: &Pending, tx: &mut Tx) {
    let key = pair(part);
    if s.windows.has(tx.window_key()) && offered(s).any(|update| pair(&update) == key) {
        let open = &mut *s.windows.get_mut(tx.window_key()).update_changes;
        if !open.remove(&key) {
            open.insert(key);
        }
    }
}

pub(super) fn body(s: &App, part: &Pending, notes: &rules::Changes) -> El {
    match notes {
        rules::Changes::Listed(log) => versions(s, part, log),
        rules::Changes::WithCortexKit => styled(
            rules::CHANGES_WITH_CORTEXKIT,
            UPDATES_DETAIL,
            s.palette.ink_3,
        )
        .px(UPDATES_ROW_END)
        .pt(S8)
        .pb(S12)
        .min_w(0.)
        .wrap(),
    }
}

fn versions(s: &App, part: &Pending, log: &rules::Changelog) -> El {
    let earlier = log
        .earlier_missing
        .then(|| part.release_notes())
        .flatten()
        .map(|action| {
            let words = rules::EARLIER_CHANGES;
            let drawn = Drawn::Earlier(part.clone());
            let key = format!("earlier-changes-{:016x}", super::identity(part));
            crate::ui::pressable(
                compact::quiet_link(s, words, words).key(key),
                move |s: &mut App, tx| {
                    if super::still_offered(s, &drawn) {
                        super::act(s, action.clone(), tx);
                    }
                },
            )
        });
    col()
        .w_full()
        .min_w(0.)
        .px(UPDATES_ROW_END)
        // The row above fills to its edge under the pointer, so the first card
        // needs the room that it has below, too.
        .py(S12)
        .gap(S12)
        .children(log.entries.iter().map(|release| version(s, part, release)))
        .children(earlier)
}

fn version(s: &App, part: &Pending, release: &rules::ReleaseNote) -> El {
    let p = &s.palette;
    let day = date(s, release.published_at.as_deref());
    let mut name = format!("Version {}", release.version);
    if let Some((_, spoken)) = &day {
        name.push_str(", ");
        name.push_str(spoken);
    }
    col()
        .w_full()
        .min_w(0.)
        .role("group")
        .label(name)
        .key(format!(
            "update-version-{:016x}",
            super::identity(&(&part.id, &release.version))
        ))
        .px(UPDATES_ROW_END)
        .py(S12)
        .gap(S8)
        .fill(p.sheet)
        .radius(UPDATES_NOTE_RADIUS)
        .border(UPDATES_DIVIDER, p.rule)
        .border_layout()
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S16)
                .justify_between()
                .a11y_hidden()
                .child(
                    styled(&release.version, TITLE, p.ink)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                )
                .children(day.map(|(shown, _)| styled(shown, UPDATES_DETAIL, p.ink_3))),
        )
        .child(note_prose::draw(s, &release.notes))
        .children(release.truncated.then(|| {
            styled(rules::REST_ON_GITHUB, UPDATES_DETAIL, p.ink_3)
                .min_w(0.)
                .wrap()
        }))
}

fn date(s: &App, published_at: Option<&str>) -> Option<(String, String)> {
    use chrono::{DateTime, Datelike};

    let at = DateTime::parse_from_rfc3339(published_at?)
        .ok()?
        .timestamp_millis();
    let local = s.zone().at(at)?;
    let today = s.zone().at(s.fleet_model().now)?.date_naive();
    let day = match (local.date_naive() - today).num_days() {
        0 => return Some(("Today".into(), "today".into())),
        -1 => return Some(("Yesterday".into(), "yesterday".into())),
        _ if local.year() == today.year() => local.format("%-d %B"),
        _ => local.format("%-d %B %Y"),
    }
    .to_string();
    Some((day.clone(), day))
}
