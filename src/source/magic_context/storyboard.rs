//! Windowless Magic Context samples with long, invented memories.

use super::{
    ATLAS, App, Destination, MagicView, PageStep, global_pages, memories, project_pages,
    summary_detail,
};
use alfonso_core::{
    magic_context::{
        memories::MemoryView,
        place::Tab,
        removed::{Existing, leftovers::LocalReview},
    },
    panes::notes::List,
    wire::projects::removed::RemovedProject,
};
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
    if let Some(shows) = story.strip_prefix("removed-") {
        removed_projects(s, shows);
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

/// What three removed projects left: one with memories and notes, one whose
/// name nobody knows, and one with notes alone. The first has a very long
/// name for `long`, and more of everything in the question before it is all
/// deleted.
fn removed_projects(s: &mut App, shows: &str) {
    const SITE: &str = "0f3a9c1e-5b7d-4a53-9d0e-6c1f2b8a7e44";
    let day = 24 * 60 * 60 * 1000;
    let now = s.fleet_model().now;
    let site = if shows.ends_with("long") {
        "The club’s old website, with the sign-up pages, the photo albums of the first ten years and the printed programs"
    } else {
        "Old website"
    };
    let (live, archived, notes) = if shows == "delete" {
        (412, 0, 38)
    } else {
        (12, 3, 4)
    };
    let stored = [
        (SITE, live, archived, notes),
        ("b81d44f0-2c9e-4f6a-8a17-90c3d5e2ab61", 31, 0, 2),
        ("5e7710ca-93d2-4b08-b6f5-1fd84a3c7720", 0, 0, 4),
    ]
    .into_iter()
    .enumerate()
    .map(
        |(i, (id, active, archived, notes))| memories::StoredProject {
            project: id.into(),
            memories: memories::CategoryCount {
                active,
                permanent: 0,
                archived,
            },
            notes,
            changed_at: now - (i as i64 + 2) * day,
            unmanaged: false,
        },
    );
    let stored: Vec<_> = stored.collect();
    let name = |at: usize, name: &str, days: i64| RemovedProject {
        project_id: stored[at].project.clone(),
        name: Some(name.into()),
        removed_at_ms: Some(now - days * day),
    };
    let names = vec![name(0, site, 9), name(2, "Raffle 2024", 40)];
    let projects = &mut *s.data.projects;
    projects.taken = Some(std::time::Instant::now());
    if shows == "menu-open" {
        // Few enough projects to see the list to its end.
        let rows = projects.registry.as_mut().unwrap().projects.as_mut();
        rows.unwrap().retain(|project| {
            ["Atlas", "Harbor"].contains(&project.name.as_str())
                || project.name.starts_with("Draft project")
        });
    }
    let held = &mut *s.data.magic_context;
    held.removed.take_stored(Ok(memories::StoredProjects {
        projects: stored,
        unmanaged_unchecked: false,
    }));
    held.removed.take_names(Some(names));
    held.removed.settle(Existing::Read {
        listing: projects.registry.as_ref().unwrap(),
        since: true,
    });
    let view = &mut *s.windows.scene_mut().magic;
    if let Some(menu) = shows.strip_prefix("menu") {
        project(held, view);
        open(held, view, "a:architecture", 1);
        view.show_removed = menu == "-open";
        view.project_cursor = Some("mc-removed-projects".into());
        held.dreamer.remove(ATLAS);
        return;
    }
    let base = held.project_stats[ATLAS].clone();
    let stats = memories::Stats {
        owner: SITE.into(),
        ..base
    };
    held.project_stats.insert(SITE.into(), stats);
    view.select(Destination::Project(SITE.into()), &mut held.pages);
    let template = project_pages().swap_remove(0);
    let categories = [("a:architecture", 4), ("b:project-rules", live - 4)];
    let words = [
        "The sign-up form of the old site sends its entries by mail to the club's secretary. Nothing keeps them after that.",
        "Photos of a walk stand in a folder with the walk's number as its name, so the new site can take the folders as they are.",
        "The old address goes on to the new site until the end of the year. Pages that have no new place lead to the start page.",
        "Ask the printer for the program's file before the old site goes: the site has it only as a picture.",
    ];
    let rows = words
        .into_iter()
        .enumerate()
        .map(|(i, content)| memories::Memory {
            id: 70 + i as u64,
            owner: SITE.into(),
            content: content.into(),
            category: categories[0].0.into(),
            importance: Some([82, 77, 74, 60][i]),
            status: "active".into(),
            safety_critical: None,
            ..template.clone()
        })
        .collect();
    pages(held, view, &categories, rows);
    let stats = held.project_stats.get_mut(SITE).unwrap();
    stats.by_category.get_mut(categories[0].0).unwrap().archived = archived;
    stats.total += archived;
    open(held, view, categories[0].0, 0);
    let hour = 60 * 60 * 1000;
    let written = [
        (
            50,
            "active",
            "Ask the old host how long they keep a copy of the site after the contract ends",
        ),
        (
            75,
            "active",
            "Move the photo albums\n\nThe albums of the first three years are only on the old site.\n\n- Take the folders as they are.\n- Check that every photo opens before the folder goes.\n- Tell Ada when the last one is over.",
        ),
        (
            300,
            "dismissed",
            "Look for a better picture for the start page",
        ),
        (
            420,
            "active",
            "The program of 2019 has two walks with the same number",
        ),
    ];
    let written = written
        .into_iter()
        .enumerate()
        .map(|(i, (hours, status, content))| memories::Note {
            id: 1 + i as u64,
            kind: "session".into(),
            status: status.into(),
            content: content.into(),
            created_at: now - (9 * 24 + hours) * hour,
            updated_at: now - (9 * 24 + hours) * hour,
            session: None,
            condition: None,
            ready_reason: None,
        })
        .collect();
    let mut list = List::default();
    list.answer(
        None,
        Ok(memories::NotePage {
            notes: written,
            next: None,
        }),
    );
    held.project_notes.insert(SITE.into(), list);
    let review = alfonso_core::wire::projects::removal::review::decode(
        alfonso_core::wire::projects::removal::review::Owner::MagicContext,
        include_bytes!("../../../fixtures/mc-project-removal-v2/review-sharing-on.json"),
        "0123456789abcdef0123456789abcdef",
    )
    .unwrap();
    let review = LocalReview::from_review(review).unwrap();
    let params = review.request(SITE).unwrap();
    held.leftovers.entry(SITE.into()).or_default().review = Some(review);
    let now = std::time::Instant::now();
    let dispatch = view.commands.entry(super::Slot::Leftovers).or_default();
    let mut reads = dispatch.show(Some(super::Target::Leftovers(SITE.into())), [params], now);
    let Some(super::CommandRead::List(read)) = reads.pop() else {
        unreachable!("new scene declaration")
    };
    let list = json!({"result":{"commands":[super::leftovers_declaration()]}});
    let mut previews = dispatch.apply_list(
        read,
        super::commands::decode_list(list.to_string().as_bytes()),
        now,
    );
    let Some(super::CommandRead::Preview(read)) = previews.pop() else {
        unreachable!("scene preview")
    };
    let body =
        include_str!("../../../fixtures/mc-user-commands-leftovers-delete-v1-pretag/preview.json");
    dispatch.apply_preview(&read, super::commands::decode(&super::envelope(body)));
    if shows == "notes" {
        view.close();
        view.select_tab(Tab::Notes);
        view.notes.open = Some(2);
        view.notes.reached = Some(2);
    }
    if shows.starts_with("delete") {
        let window = s.windows.first_id();
        let question = crate::magic_context::delete_all_question(s.magic_context(window)).unwrap();
        s.open_dialog(window, question);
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
