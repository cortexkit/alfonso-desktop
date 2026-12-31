use std::collections::{BTreeMap, BTreeSet};

use alfonso_desktop::state::App;
use rune::Runtime;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Item {
    pub(super) key: String,
    pub(super) words: String,
    pub(super) bounds: [i32; 4],
    pub(super) pane: String,
}

pub(super) type Picture = Vec<Item>;

pub(super) fn take(rt: &Runtime<App>) -> Picture {
    take_from(rt, |_| true)
}

/// Tabs, navigation, and headings stay in place while the body waits.
pub(super) fn body(rt: &Runtime<App>, settings: bool) -> Picture {
    take_from(rt, |parts| {
        if settings {
            parts.contains(&"settings-results")
        } else {
            parts.last().copied() != Some(pane_of(parts))
                && !parts.iter().any(|key| {
                    matches!(
                        *key,
                        "pane-heading"
                            | "group-heading"
                            | "analytics-heading"
                            | "backup-heading"
                            | "chat-composer"
                            | "catalog-toolbar"
                            | "projects-toolbar"
                            | "room-header"
                            | "room-composer"
                    ) || key.starts_with("grip-")
                })
        }
    })
}

pub(super) fn slots(rt: &Runtime<App>, key: &str) -> BTreeSet<String> {
    rt.elements()
        .into_iter()
        .filter(|item| !item.exiting && item.key.as_deref() == Some(key))
        .map(|item| pane_of(&item.path.split('/').collect::<Vec<_>>()).to_owned())
        .collect()
}

/// A chat doesn't use the generic reading line: its own reading line and
/// message box can already stand together at the deadline.
pub(super) fn reading_slots(rt: &Runtime<App>) -> BTreeSet<String> {
    let mut reading = slots(rt, "opening-reading");
    reading.extend(
        body(rt, false)
            .into_iter()
            .filter_map(|item| (item.words == "Reading the chat…").then_some(item.pane)),
    );
    reading
}

fn pane_of<'a>(path: &[&'a str]) -> &'a str {
    path.iter()
        .copied()
        .find(|key| {
            key.strip_prefix("pane-")
                .is_some_and(|id| id.parse::<u64>().is_ok())
        })
        .unwrap_or_default()
}

fn take_from(rt: &Runtime<App>, include: impl Fn(&[&str]) -> bool) -> Picture {
    let elements = rt.elements();
    let mut picture = Vec::new();
    for element in &elements {
        if element.exiting || element.visible[2] <= 0. || element.visible[3] <= 0. {
            continue;
        }
        // Compare the open page and its dialog, not the shared rail, the status
        // bar or the buttons that Windows' title bar has.
        let parts: Vec<_> = element.path.split('/').collect();
        if !include(&parts)
            || parts.iter().any(|key| {
                matches!(*key, "rail" | "status" | "title-bar") || key.starts_with("creature-")
            })
            || element.role == "progressbar"
            || (element.key.as_deref()).is_some_and(|key| key.starts_with("rune-caption-"))
        {
            continue;
        }
        let words = element.text.as_deref().or_else(|| {
            (element.focusable || matches!(element.role, "button" | "row" | "listitem"))
                .then_some(element.label.as_deref())
                .flatten()
        });
        let Some(words) = words.map(str::trim).filter(|words| !words.is_empty()) else {
            continue;
        };
        picture.push(Item {
            key: element.key.clone().unwrap_or_default(),
            words: words.split_whitespace().collect::<Vec<_>>().join(" "),
            bounds: element.rect.map(|points| points.round() as i32),
            pane: pane_of(&parts).to_owned(),
        });
    }
    picture.sort_unstable();
    picture
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Finding {
    pub(super) kind: char,
    pub(super) what: String,
}

pub(super) struct Delta {
    pub(super) findings: BTreeSet<Finding>,
    pub(super) changed: usize,
}

fn waiting(item: &Item) -> bool {
    let first = item.words.split_whitespace().next().unwrap_or_default();
    matches!(
        first.trim_end_matches(['.', '…']),
        "Reading" | "Finding" | "Looking" | "Checking" | "Loading" | "Waiting" | "Connecting"
    )
}

fn group(picture: &[Item]) -> BTreeMap<(&str, &str), Vec<&Item>> {
    let mut by_identity = BTreeMap::<_, Vec<_>>::new();
    for item in picture {
        by_identity
            .entry((item.key.as_str(), item.words.as_str()))
            .or_default()
            .push(item);
    }
    by_identity
}

pub(super) fn compare(before: &[Item], after: &[Item]) -> Delta {
    let before = group(before);
    let mut after = group(after);
    let mut gone = Vec::new();
    let mut findings = BTreeSet::new();
    let mut changed = 0;
    for ((key, words), mut old) in before {
        let mut new = after.remove(&(key, words)).unwrap_or_default();
        // Repeated labels (for instance each row's menu) first match the copy
        // that is still in place. Inserting a row above them isn't a re-key.
        old.retain(|item| {
            let Some(at) = new.iter().position(|copy| copy.bounds == item.bounds) else {
                return true;
            };
            new.remove(at);
            false
        });
        for item in old.drain(..old.len().min(new.len())) {
            let other = new.remove(0);
            if item.bounds != other.bounds {
                changed += 1;
                findings.insert(Finding {
                    kind: 'b',
                    what: describe(item),
                });
            }
        }
        gone.extend(old);
        if !new.is_empty() {
            after.insert((key, words), new);
        }
    }
    let mut came: Vec<_> = after.into_values().flatten().collect();
    for item in gone {
        // The text box can grow to fit a longer result without changing its
        // place. Any other items pushed by it still count separately.
        if waiting(item)
            && let Some(at) = came
                .iter()
                .position(|other| other.bounds[..2] == item.bounds[..2])
        {
            came.remove(at);
            continue;
        }
        changed += 1;
        findings.insert(Finding {
            kind: 'a',
            what: describe(item),
        });
    }
    changed += came.len();
    Delta { findings, changed }
}

pub(super) fn describe(item: &Item) -> String {
    if item.key.is_empty() {
        item.words.clone()
    } else {
        format!("{} [{}]", item.words, item.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(words: &str, y: i32) -> Item {
        Item {
            key: String::new(),
            words: words.into(),
            bounds: [0, y, 80, 20],
            pane: String::new(),
        }
    }

    #[test]
    fn finds_missing_and_moved_content_but_not_a_waiting_line_replaced_in_place() {
        let before = [item("Reading…", 0), item("First row", 20), item("Save", 40)];
        let after = [item("Ready", 0), item("Save", 20)];
        let delta = compare(&before, &after);
        assert_eq!(delta.changed, 2);
        assert_eq!(
            delta
                .findings
                .into_iter()
                .map(|f| f.kind)
                .collect::<Vec<_>>(),
            ['a', 'b']
        );
    }

    #[test]
    fn identical_controls_keep_their_boxes_when_another_is_added() {
        let before = [item("More", 10), item("More", 30)];
        let after = [item("More", 0), item("More", 10), item("More", 30)];
        let delta = compare(&before, &after);
        assert_eq!(delta.changed, 1);
        assert!(delta.findings.is_empty());
    }
}
