//! Windowless Magic Context samples with long, invented memories.

use super::{
    ATLAS, App, Destination, MagicView, PageStep, global_pages, memories, project_pages,
    summary_detail,
};
use alfonso_core::magic_context::memories::MemoryView;
use rune::TextEdit;
use serde_json::json;

const LONG: &str = "Before changing a walk that members have already signed up for, explain what changes, who gets an email, and how to go back to the old plan. Keep each change small enough that one person can check it before breakfast. Leave a short note with the date, the reason, and anything that still has to be checked outdoors.";

pub(super) fn seed(s: &mut App, story: &str) {
    let active = [
        "Aperture",
        "Atlas",
        "Baseline",
        "Brightroom",
        "Cabinet",
        "Cartography",
        "Catalogue",
        "Compass",
        "Courtyard",
        "Drafting",
        "Field Notes",
        "Garden",
        "Harbor",
        "Instrument",
        "Landmarks",
        "Library",
        "Notebook",
        "Observatory",
        "Postcards",
        "Workshop",
    ];
    let projects = active
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let id = if name == "Atlas" {
                ATLAS.to_owned()
            } else {
                format!("story-{i}")
            };
            (id, name.to_owned(), 162 + 57 * i as u64)
        })
        .chain((1..=5).map(|i| (format!("draft-{i}"), format!("Draft project {i}"), 0)));
    let mut entries = Vec::new();
    let held = &mut *s.data.magic_context;
    let base = held.project_stats[ATLAS].clone();
    for (id, name, count) in projects {
        entries.push(json!({"projectId": id, "name": name, "workspaceId": "wk-studio"}));
        if id == ATLAS {
            continue;
        }
        held.project_stats.insert(
            id.clone(),
            memories::Stats {
                owner: id,
                total: count,
                by_category: (count > 0)
                    .then(|| ("project:architecture".into(), count_of(count)))
                    .into_iter()
                    .collect(),
                ..base.clone()
            },
        );
    }
    s.data.projects.registry = Some(
        serde_json::from_value(json!({
            "projects": entries,
            "workspaces": [{"workspaceId":"wk-studio","name":"Studio"}]
        }))
        .unwrap(),
    );
    if let Some(agent) = s.model.agents.first_mut() {
        agent.project_id = Some(ATLAS.into());
    }
    if let Some(shows) = story.strip_prefix("workspace-") {
        workspace(s, shows);
        return;
    }
    let view = &mut *s.windows.scene_mut().magic;
    if view.destination == Destination::You {
        you(held, view, story == "opened");
    } else {
        project(held, view);
        if matches!(story, "memories" | "switch" | "edited" | "left") {
            open(held, view, "a:architecture", 1);
        }
        if let Some(changed) = story.strip_prefix("changed") {
            open(held, view, "a:architecture", 0);
            changed_elsewhere(held, view, changed);
        }
        if matches!(story, "edited" | "left") {
            let draft = view.draft.as_mut().unwrap();
            let words = format!("{} Ask before the list is printed.", draft.says.text);
            draft.says = TextEdit::new(&words);
            draft.importance = TextEdit::new("85");
        }
        if story == "left" {
            open(held, view, "a:architecture", 0);
        }
        if story == "switch" {
            view.project_cursor = Some(format!("mc-project-{ATLAS}"));
            held.you.as_mut().unwrap().pending_observations = Some(1);
            held.dreamer.remove(ATLAS);
        }
    }
}

/// Somebody else changed the open memory after the person did: its text,
/// with `-all` the category and the importance too, and with `-long` into a
/// text longer than its box shows.
fn changed_elsewhere(held: &mut super::Place, view: &mut MagicView, changed: &str) {
    let draft = view.draft.as_mut().unwrap();
    let words = format!("{} Print the number on the badge too.", draft.says.text);
    draft.says = TextEdit::new(&words);
    let mut detail = held.details[&draft.id].clone();
    let memory = &mut detail.memory;
    memory.content = "The website follows the club's yearly program for the name of a walk, and the printed program follows the website. A walk keeps its number for good, so a photo always finds its walk.".into();
    match changed {
        "-all" => {
            memory.category = "c:constraints".into();
            memory.importance = Some(80);
        }
        "-long" => memory.content = [memory.content.as_str(), LONG, LONG, LONG].join("\n\n"),
        _ => {}
    }
    view.accept_detail(&detail);
    held.details.insert(detail.memory.id, detail);
}

fn count_of(active: u64) -> memories::CategoryCount {
    memories::CategoryCount {
        active,
        permanent: 0,
        archived: 0,
    }
}

/// Gives the scene's list exactly these categories and rows, read afresh.
fn pages(
    held: &mut super::Place,
    view: &mut MagicView,
    categories: &[(&str, u64)],
    rows: Vec<memories::Memory>,
) {
    let stats = if let Some(project) = view.project() {
        held.project_stats.get_mut(project).unwrap()
    } else if let Some(workspace) = view.workspace() {
        held.workspace_stats.get_mut(workspace).unwrap()
    } else {
        held.you.as_mut().unwrap()
    };
    stats.by_category = categories
        .iter()
        .map(|&(key, count)| (key.to_owned(), count_of(count)))
        .collect();
    stats.total = categories.iter().map(|&(_, count)| count).sum();
    view.memories = MemoryView::new(view.memories.key().clone());
    held.pages = Default::default();
    view.closed.clear();
    for &(key, count) in categories {
        let memories: Vec<_> = rows
            .iter()
            .filter(|row| row.category == key)
            .cloned()
            .collect();
        if memories.is_empty() {
            view.closed.insert(key.to_owned());
            continue;
        }
        let owner = view.destination.owner();
        let read = view
            .memories
            .begin_page(&mut held.pages, Some(key), PageStep::Start)
            .unwrap();
        let next = (count > memories.len() as u64).then(|| "sample-next-page".into());
        held.pages.apply_page(
            &read,
            Ok(memories::MemoryPage {
                level: owner.level,
                owner: owner.owner.unwrap_or_else(|| "self".into()),
                memories,
                next,
            }),
        );
    }
}

fn project(held: &mut super::Place, view: &mut MagicView) {
    held.you.as_mut().unwrap().pending_observations = Some(0);
    let template = project_pages().swap_remove(0);
    let categories = [
        ("a:architecture", 238),
        ("b:project-rules", 61),
        ("c:constraints", 144),
        ("d:config-values", 562),
    ];
    let words = [
        "The website follows the club's yearly program for the name of a walk. Keep the walk's lasting number alongside the shown title so a new title never separates a walk from its photos.",
        "A seat is taken once when the member presses Sign up. A second try or a late reply must not take another seat without a new press, even if the form looked exactly as it did before.",
        "Draw the route from the same map file on every device. Keep the differences between phones at the edge, where each one reports the layers and the picture sizes it can really show.",
        "Keep weather service details out of the walk page. A page asks for one day's forecast, and the weather part replies with the numbers or a reason tied to that day.",
        "An open map keeps its place and zoom when the photo next to it is replaced. Only a press on Show on map can ask the large map to move to a different part of the route.",
        "The sign-up page redraws for a new member or a change people can see. A page does not keep a clock to ask again for the same waiting list while nobody is signing up.",
        "Keep walk descriptions independent of the map supplier, so a saved route can be shown on a page without a network connection or an account.",
        LONG,
        "Walk a new route once before printing it in the yearly program. A route that looks short on the map is not proof that it suits the group that asked for it.",
    ];
    let importance = [85, 80, 78, 78, 78, 74, 72, 96, 77];
    let rows = words
        .into_iter()
        .enumerate()
        .map(|(i, content)| memories::Memory {
            id: 1 + i as u64,
            content: content.into(),
            category: categories[usize::from(i >= 7)].0.into(),
            importance: Some(importance[i]),
            status: if i == 6 { "permanent" } else { "active" }.into(),
            safety_critical: Some(i == 1 || i == 7),
            ..template.clone()
        })
        .collect();
    pages(held, view, &categories, rows);
    let stats = held.project_stats.get_mut(ATLAS).unwrap();
    stats.by_category.get_mut(categories[0].0).unwrap().archived = 30;
    stats.total += 30;
}

/// The workspace of the walking club's projects, and what each of its
/// pictures shows of it. A second workspace and projects in none stand after
/// it, as in most people's lists.
const STUDIO: &str = "wk-studio";

fn workspace(s: &mut App, shows: &str) {
    let long = shows == "long";
    let studio = if long {
        "The walking club, its photo albums, its printed yearly programs and its map room"
    } else {
        "Studio"
    };
    let place = |at: usize| match at {
        0..9 | 20.. => Some(STUDIO),
        9..15 => Some("wk-kitchen"),
        _ => None,
    };
    let projects = s.data.projects.registry.take().unwrap().projects.unwrap();
    let entries: Vec<_> = projects
        .iter()
        .enumerate()
        .map(|(at, project)| {
            json!({"projectId": project.id(), "name": project.name, "workspaceId": place(at)})
        })
        .collect();
    s.data.projects.registry = Some(
        serde_json::from_value(json!({
            "projects": entries,
            "workspaces": [
                {"workspaceId": STUDIO, "name": studio},
                {"workspaceId": "wk-kitchen", "name": "Village kitchen"},
            ],
        }))
        .unwrap(),
    );
    let held = &mut *s.data.magic_context;
    let view = &mut *s.windows.scene_mut().magic;
    for (id, count) in [(STUDIO, 260), ("wk-kitchen", 48)] {
        held.workspace_stats.insert(
            id.into(),
            memories::Stats {
                level: memories::Level::Workspace,
                owner: id.into(),
                total: count,
                by_category: [("a:project-rules".into(), count_of(count))].into(),
                pending_observations: None,
            },
        );
    }
    if matches!(shows, "line" | "long") {
        project(held, view);
        // Few enough memories to see the end of the list.
        let rows: Vec<_> = view
            .memories
            .page(&held.pages, Some("a:architecture"))
            .unwrap()
            .rows()
            .unwrap()[..if long { 2 } else { 4 }]
            .to_vec();
        let count = rows.len() as u64;
        pages(
            held,
            view,
            &[("a:architecture", count), ("c:constraints", 12)],
            rows,
        );
        open(held, view, "a:architecture", 1);
        return;
    }
    view.select(Destination::Workspace(STUDIO.into()), &mut held.pages);
    if shows == "unlisted" {
        held.workspace_stats.remove(STUDIO);
        held.workspaces_unlisted.insert(STUDIO.into());
        return;
    }
    let template = project_pages().swap_remove(0);
    let categories = [
        ("a:project-rules", 118),
        ("b:naming", 37),
        ("c:constraints", 105),
    ];
    let words = [
        "Every page of the club, the site and the printed program alike, names a walk by its number first, so a member can find the same walk in all three.",
        "Ask a second person to read a page before it goes to the members. A date or a meeting point that is wrong costs more than a day's delay.",
        "Photos are kept once, in the album they were taken for. Another project shows them from there and never keeps a copy of its own.",
        "A member's telephone number stays in the sign-up list. No other project shows it, prints it or passes it on.",
        "Use the same four colours for easy, middling, long and steep walks everywhere.",
        "Write place names as they stand on the signs along the way, not as an older map spells them.",
    ];
    let importance = [84, 80, 76, 92, 71, 68];
    let rows = words
        .into_iter()
        .enumerate()
        .map(|(i, content)| memories::Memory {
            id: 40 + i as u64,
            level: memories::Level::Workspace,
            owner: STUDIO.into(),
            content: content.into(),
            category: categories[usize::from(i >= 5)].0.into(),
            importance: Some(importance[i]),
            status: if i == 0 { "permanent" } else { "active" }.into(),
            safety_critical: Some(i == 3),
            ..template.clone()
        })
        .collect();
    pages(held, view, &categories, rows);
    let stats = held.workspace_stats.get_mut(STUDIO).unwrap();
    stats.by_category.get_mut(categories[0].0).unwrap().archived = 202;
    stats.total += 202;
    open(held, view, categories[0].0, 1);
    if shows == "menu" {
        view.project_cursor = Some(format!("mc-workspace-{STUDIO}"));
        held.you.as_mut().unwrap().pending_observations = Some(1);
        held.dreamer.remove(ATLAS);
    }
}

/// Opens the memory at `at` of `category` in the scene's window.
fn open(held: &mut super::Place, view: &mut MagicView, category: &str, at: usize) {
    let mut detail = summary_detail();
    detail.memory = view
        .memories
        .page(&held.pages, Some(category))
        .unwrap()
        .rows()
        .unwrap()[at]
        .clone();
    let id = detail.memory.id;
    held.details.insert(id, detail);
    view.open(id, held);
}

fn you(held: &mut super::Place, view: &mut MagicView, opened: bool) {
    let mut template = global_pages().swap_remove(0);
    template.source.kind = Some("historian".into());
    let categories = [
        ("a:boundaries", 3),
        ("b:communication", 2),
        ("c:preferences", 2),
        ("d:working-style", 11),
        ("e:engineering-practice", 29),
    ];
    let words = [
        "Discuss changes to a walk that has already been announced before telling the people who signed up. Once a date is settled, show it the same way everywhere.",
        "Keep to the photo album that was asked for, and leave nearby albums that look untidy as they are. Write down any other problem instead of quietly adding it to the day's work.",
        LONG,
        "Prefers a dark page for reading a long recipe or a map at night. Keep the letters big enough to read from the other side of a small kitchen.",
        "Likes a short, definite suggestion, especially when it says which walk or cake it is about and how much time it would take.",
    ];
    let rows: Vec<_> = words
        .into_iter()
        .enumerate()
        .map(|(i, content)| memories::Memory {
            id: 20 + i as u64,
            content: if i == 2 {
                [content, content, content, content, content].join(" ")
            } else {
                content.into()
            },
            category: categories[if i < 3 { 0 } else { 2 }].0.into(),
            ..template.clone()
        })
        .collect();
    let sample = rows[2].clone();
    pages(held, view, &categories, rows);
    held.you.as_mut().unwrap().pending_observations = Some(1);
    if let Some(rows) = &mut held.observations {
        rows.truncate(1);
        let row = &mut rows[0];
        row.content = "When comparing two walks, use a small table with the units in the top row, then name the biggest difference in one short sentence under it.".into();
        row.proposed_category = Some(categories[2].0.into());
    }
    if opened {
        let id = sample.id;
        view.open(id, held);
        let mut detail = summary_detail();
        detail.history[0].after = Some(sample.content.clone());
        detail.history[0].before = None;
        detail.memory = sample;
        view.accept_detail(&detail);
        held.details.insert(id, detail);
    }
}
