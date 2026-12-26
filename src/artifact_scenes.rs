//! Artifacts place pictures replayed from pinned replies, without sending.

use alfonso_core::artifacts_list::PlaceFilter;
use alfonso_core::panes::reader::Writing;
use alfonso_core::wire::artifacts::{self, Address};
use alfonso_core::wire::reviews::Note;

use crate::panes;
use crate::state::App;

const REVIEW: &str = "rv_documents_newer";
const PROJECT: &str = "project-a";
const LONG: &str =
    "PneumonoultramicroscopicsilicovolcanoconiosisPneumonoultramicroscopicsilicovolcanoconiosis";

pub(super) fn notes(s: &mut App) {
    crate::reader_scene(s, REVIEW);
    s.panes.reader.notes.pick(REVIEW, "n2");
    s.panes.reader.scene_notes = true;
    *s.windows.scene_mut().status_scene_focus = Some(2);
}

fn picked(s: &App) -> Note {
    s.data.reviews.by_id[REVIEW].detail.as_ref().unwrap().notes[1].clone()
}

fn on(s: &App) -> crate::panes::document::notes::OnReview {
    panes::reader::on_review(s, s.data.reviews.by_id[REVIEW].detail.as_ref().unwrap())
        .expect("the sample review names its file")
}

/// The reply field open under the picked note.
pub(super) fn reply(s: &mut App) {
    notes(s);
    *s.windows.scene_mut().status_scene_focus = None;
    let (on, note) = (on(s), picked(s).id);
    let window = s.windows.first_id();
    s.windows.get_mut(window).panes.reader.fields.insert(
        2,
        panes::reader::drafts::Field::Reply {
            on,
            note,
            editing: None,
            was: String::new(),
            text: rune::TextEdit::new(""),
            back: None,
        },
    );
}

pub(super) fn reason(s: &mut App) {
    notes(s);
    *s.windows.scene_mut().status_scene_focus = None;
    let (on, note) = (on(s), picked(s));
    crate::dialog::note::open(s, s.windows.first_id(), on, &note, Writing::WontFix);
}

/// Done pressed on the picked note: it waits, with Undo, until the person
/// sends their drafts. The picture holds the mark itself; drawing it writes
/// nothing.
pub(super) fn done(s: &mut App) {
    notes(s);
    let (on, note) = (on(s), picked(s).id);
    let mut drafts = alfonso_core::wire::notes::Notes::new(on.subject);
    drafts.mark(
        &on.review,
        &note,
        alfonso_core::wire::reviews::MarkState::Done,
        None,
    );
    s.panes.reader.scene_drafts = Some((drafts, None));
}

pub(super) fn unseen(s: &mut App) {
    crate::reader_scene(s, "art_scene_document");
    let key = panes::artifacts::place_key(s, crate::state::SCENE);
    let listing = s.data.artifacts.by_agent.get_mut(&key).unwrap();
    let row = listing.rows.iter_mut().find(|row| row.id == REVIEW);
    let summary = std::sync::Arc::make_mut(row.unwrap())
        .review
        .as_mut()
        .unwrap();
    // The thread in the pinned detail has an agent reply. The pinned list
    // predates it, so show the same row with the reply's arrival recorded.
    summary.last_agent_reply_at = Some(s.model.now - 1);
}

/// The rail's choices and the project-specific page, ready before the
/// picker opens. The full page can still be shown again.
pub(super) fn filter_readings(s: &mut App, long: bool) {
    let names = [
        ("agent_aaaaaaaa", "Ada", PROJECT, "A"),
        ("agent_bbbbbbbb", "Bea", "project-b", "B"),
    ];
    for (agent, (id, name, project, title)) in s.model.agents.iter_mut().zip(names) {
        agent.id = id.into();
        agent.name = if long {
            format!("{name} {LONG}")
        } else {
            name.into()
        };
        agent.project_id = Some(project.into());
        agent.project = if long {
            format!("{title} {LONG}")
        } else {
            title.into()
        };
    }
    crate::live_place_readings(s);
    let key = panes::artifacts::place_key_for(
        s,
        s.windows.first_id(),
        &PlaceFilter::Project(PROJECT.into()),
    );
    let bytes = |fixture| serde_json::to_vec(&crate::pinned_reply(fixture)).unwrap();
    let (files, _) = artifacts::decode_artifact_list(&bytes(include_str!(
        "../fixtures/content-list-for-user-v1/artifact-project-filter.json"
    )))
    .expect("pinned project artifacts");
    let (reviews, _) = artifacts::decode_review_list(&bytes(include_str!(
        "../fixtures/content-list-for-user-v1/review-project-filter.json"
    )))
    .expect("pinned project reviews");
    s.data.artifacts.apply_page(&key, true, Ok(files), &[]);
    s.data.artifacts.apply_page(&key, true, Ok(reviews), &[]);
    s.show_view_keyed("Artifacts");
}

pub(super) fn filtered(s: &mut App) {
    filter_readings(s, false);
    panes::artifacts::refine(s, crate::state::SCENE, PlaceFilter::Project(PROJECT.into()));
    *s.windows.scene_mut().status_scene_focus = Some(1);
}

pub(super) fn long_filter(s: &mut App) {
    filter_readings(s, true);
    panes::artifacts::refine(s, crate::state::SCENE, PlaceFilter::Project(PROJECT.into()));
    panes::commands::open_artifacts_filter(s, s.windows.first_id());
}

pub(super) fn long(s: &mut App) {
    notes(s);
    *s.windows.scene_mut().status_scene_focus = None;
    let key = panes::artifacts::place_key(s, crate::state::SCENE);
    let row = s
        .data
        .artifacts
        .by_agent
        .get_mut(&key)
        .unwrap()
        .rows
        .iter_mut()
        .find(|row| row.id == REVIEW)
        .unwrap();
    let row = std::sync::Arc::make_mut(row);
    row.title = LONG.repeat(2);
    row.review.as_mut().unwrap().title = row.title.clone();
    let mut note = picked(s);
    note.text = LONG.repeat(4);
    let other = Note {
        id: "n3".into(),
        state: "wont_fix".into(),
        reason: Some(LONG.repeat(3)),
        ..note.clone()
    };
    for changed in [&note, &other] {
        s.data.reviews.apply_note(REVIEW, changed.clone());
    }
    let on = on(s);
    crate::dialog::note::open(s, s.windows.first_id(), on, &note, Writing::WontFix);
}

/// The source a scene's HTML rows show: the list names each file's size,
/// not its bytes, and a scene reads nothing.
const PAGE_SOURCE: &str = "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <title>Spring planting plan</title>\n  <link rel=\"stylesheet\" href=\"style.css\">\n</head>\n<body>\n  <h1 class=\"title\">Spring planting plan</h1>\n  <p>Beds two and three take the early peas.</p>\n</body>\n</html>\n";

/// The Artifacts place over Prefrontal's default list, from its pinned
/// reply: a file attached to two questions, which Prefrontal folds into one
/// row, and a published page. The reader shows the first, an HTML file; a
/// scene has no window to show a page in, so it shows the source.
pub(super) fn questions(s: &mut App) {
    page_list(s, false);
}

/// [`questions`] with long words where the list and the reader show a
/// name or a title.
pub(super) fn page_long(s: &mut App) {
    page_list(s, true);
}

fn page_list(s: &mut App, long: bool) {
    s.model.source = alfonso_core::model::Source::Live;
    let key = panes::artifacts::place_key(s, crate::state::SCENE);
    let mut files = crate::pinned_reply(include_str!(
        "../fixtures/artifacts-list-v1/list-default.json"
    ));
    let items = files["result"]["items"].as_array_mut().unwrap();
    if long {
        for item in items.iter_mut() {
            let title = format!("{LONG}-{}", item["title"].as_str().unwrap());
            item["title"] = title.into();
            item["agentName"] = format!("Caller {LONG}").into();
        }
    }
    let ids: Vec<String> = items
        .iter()
        .map(|item| item["artifact_id"].as_str().unwrap().to_owned())
        .collect();
    let bytes = |body: &serde_json::Value| serde_json::to_vec(body).unwrap();
    let (files, _) = artifacts::decode_artifact_list(&bytes(&files)).expect("pinned default list");
    let reviews = crate::pinned_reply(include_str!(
        "../fixtures/content-list-for-user-v1/review-empty.json"
    ));
    let (reviews, _) = artifacts::decode_review_list(&bytes(&reviews)).expect("pinned reviews");
    s.data.artifacts.apply_page(&key, true, Ok(files), &[]);
    s.data.artifacts.apply_page(&key, true, Ok(reviews), &[]);
    for id in ids {
        s.data.artifacts.set_content(
            Address::Artifact(id).key(),
            panes::document::scenes::content("text/html", PAGE_SOURCE.as_bytes().to_vec()),
        );
    }
    s.show_view_keyed("Artifacts");
}

/// An Alfonso's artifacts on the Focus page, on the tab of the pane that
/// holds them, read from pinned replies, with a picture and a Markdown
/// document added, their bytes held as if read. No pinned reply holds a
/// picture large enough to see or a Markdown document's bytes, so these
/// two are made up: the reader scenes' garden picture and
/// `crate::SCENE_DOCUMENT`. Returns the Alfonso's id, which keys its list,
/// and the pane. The Markdown document is named `title`.
fn focus_artifacts(s: &mut App, title: &str) -> (String, u64) {
    use crate::views::Component;
    use serde_json::json;

    let picture = include_bytes!("panes/document/scene-garden.png").to_vec();
    let record = |id: &str, title: &str, mime: &str, size: usize, at: i64| {
        json!({
            "artifact_id": id, "title": title, "mime": mime, "byte_count": size,
            "sealed": true, "kind": "file", "created_at": at,
        })
    };
    let agent = crate::live_artifacts_with(
        s,
        vec![
            record(
                PICTURE,
                "garden.png",
                "image/png",
                picture.len(),
                1_700_000_000_005,
            ),
            record(
                DOCUMENT,
                title,
                "text/markdown",
                crate::SCENE_DOCUMENT.len(),
                1_700_000_000_004,
            ),
        ],
    )
    .expect("the sample has a Fonso");
    panes::document::scenes::hold_artifact(s, PICTURE, "garden.png", "image/png", picture);
    panes::document::scenes::hold_artifact(
        s,
        DOCUMENT,
        title,
        "text/markdown",
        crate::SCENE_DOCUMENT.into(),
    );
    s.show_page("Focus");
    s.scene_show_alfonso(&agent);
    let window = s.windows.first_id();
    let pane = alfonso_core::history::PaneTab::of(&s.view_of(window).root)
        .into_iter()
        .find(|tab| tab.tabs.contains(&Component::Artifacts))
        .map(|tab| tab.pane)
        .expect("the Focus page holds Artifacts on a pane's tab");
    s.show_tab(window, pane, Component::Artifacts);
    (agent, pane)
}

const PICTURE: &str = "art_scene_picture";
const DOCUMENT: &str = "art_scene_document";

/// The Focus page's Artifacts with the Markdown document picked: the
/// picked card's look.
pub(super) fn focus_picked(s: &mut App) {
    let (agent, pane) = focus_artifacts(s, "planting.md");
    s.windows.scene_mut().panes.artifacts.pick(&agent, DOCUMENT);
    *s.windows.scene_mut().status_scene_focus = Some(pane);
}

/// The reader over the Focus page, opened from its Artifacts on the row
/// `row`, as Return or a double click opens it, with the Markdown document
/// named `title`.
fn focus_reading(s: &mut App, row: &str, title: &str) {
    let (agent, pane) = focus_artifacts(s, title);
    let document = s.data.artifacts.by_agent[&agent]
        .rows
        .iter()
        .find(|listed| listed.id == row)
        .and_then(|row| alfonso_core::artifacts_list::reading(row))
        .expect("the reader shows the row");
    let listed = panes::document::listed::Listed {
        pane,
        list: agent,
        row: row.into(),
    };
    panes::document::listed::stage(s, document, listed);
}

pub(super) fn reading_picture(s: &mut App) {
    focus_reading(s, PICTURE, "planting.md");
}

pub(super) fn reading_markdown(s: &mut App) {
    focus_reading(s, DOCUMENT, "planting.md");
}

/// [`reading_markdown`] with a name too long for the reader's head.
pub(super) fn reading_long(s: &mut App) {
    focus_reading(s, DOCUMENT, &format!("{LONG}.md"));
}
