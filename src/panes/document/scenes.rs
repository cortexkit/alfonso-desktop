//! Fictional files that let a headless window picture all document shapes.

use std::{sync::Arc, time::Instant};

#[cfg(test)]
use alfonso_core::wire::artifacts::Described;
use alfonso_core::{
    history::Document,
    model::{AskKind, Attached, Attachment},
    wire::artifacts::Content,
};

use super::{Reply, open};
use crate::{panes::ask_dialog, state::App};

pub(crate) use super::folder::scenes::FOLDER_SCENES;
pub(crate) use super::notes::scene::{NoteScene, note_scene};

pub(crate) const MARKDOWN_PATH: &str = "/Work/garden/planting-plan.md";
pub(crate) const SOURCE_PATH: &str = "/Work/garden/plan.rs";
pub(crate) const IMAGE_PATH: &str = "/Work/garden/plan.png";
pub(crate) const UNKNOWN_PATH: &str = "/Work/garden/plan.bin";
pub(crate) const SIDE_PATH: &str = "/Work/garden/season.md";
pub(super) const VIDEO: &[u8] = b"the bytes of the checked video";

pub(crate) const FRONT_MATTER_SCENES: &[crate::Scene] = &[
    ("document-front-matter", front_matter),
    ("document-program-refused", program_refused),
    ("link-names-another-site", |s| {
        misled_link(s);
    }),
    ("link-names-another-site-asked", |s| {
        misled_link(s);
        let misled = alfonso_core::link_text::misled("github.com/login", MISLED);
        crate::dialog::link_question::picture(s, misled.expect("they name two sites"));
    }),
];

const MISLED: &str = "https://evil.example/login?next=%2Fbuilds%2F1225&from=github.com";

/// A chat with a link whose words name another site than the one it leads to.
fn misled_link(s: &mut App) {
    let Some(agent) = crate::chat::scenes::show(s) else {
        return;
    };
    let said = format!(
        "The build is green. Its log is behind a sign-in: go to [github.com/login]({MISLED}) first, then open the newest run.\n\nThe [release notes](https://example.org/notes) list what changed."
    );
    let page = serde_json::json!({"messages": [
        {"messageId": "asked", "ordinal": 1, "role": "user",
         "parts": [{"type": "text", "text": "Where can I read the log of the last build?"}]},
        {"messageId": "told", "ordinal": 2, "role": "assistant",
         "completedAtMs": 2000, "createdAtMs": 2000,
         "parts": [{"type": "message", "level": "chat", "callId": "say", "partIndex": 0,
                    "partKey": "0", "text": said}]},
    ]});
    let level = crate::chat::levels::Level::Conversation;
    crate::chat::scenes::give_page(s, &agent, &page, level);
}

/// A program whose name turns the reading direction round, which the
/// computer's own apps didn't open.
fn program_refused(s: &mut App) {
    const PATH: &str = "/Work/garden/invoice\u{202e}fdp.jar";
    s.documents.samples.insert(
        PATH.into(),
        Reply::File(b"PK\x03\x04\x14\0\x08\0".to_vec().into()),
    );
    open(s, file(PATH, None, false), None);
    if let Some(view) = super::active_mut(&mut s.windows.scene_mut().dialog) {
        view.action_error = Some(super::outside::action_failure(
            alfonso_core::panes::document::FileCommand::OpenInDefaultApp,
            alfonso_open_with::PROGRAM_REFUSAL.into(),
        ));
    }
}

fn front_matter(s: &mut App) {
    let source = "---\ntitle: 'North garden'\nseason: Spring\nweather: [sun, rain]\ncoordinates:\n  east: 12\n  north: 8\nfieldReferenceNumber: NC2026GardenSurveyAfterTheFirstRain\n---\n";
    s.documents.samples.insert(
        MARKDOWN_PATH.into(),
        Reply::File(format!("{source}{PLAN}").into_bytes().into()),
    );
    open(s, file(MARKDOWN_PATH, None, false), None);
}

pub(super) fn sample_video() -> Document {
    Document::Held {
        known: None,
        name: "spring-video.mp4".into(),
        mime: "video/mp4".into(),
        bytes: Arc::from(VIDEO),
    }
}

pub(crate) fn video(s: &mut App) {
    // A windowless draw shows the reader, not the native video surface.
    open(s, sample_video(), None);
}

const PLAN: &str = "# Planting plan\n\nThe **north bed** gets morning sun. Keep its soil damp until the first leaves open.\n\n## Before planting\n\n1. Mark the rows with twine.\n2. Water the ground.\n3. Leave room for the wheelbarrow.\n\nThe [season notes](season.md) give the first and last planting dates. See the [weather report](https://example.org/weather).\n\n> Move the mint into a pot before its roots take over the bed.\n\n| Row | Plant |\n|---|---|\n| North | Peas |\n| West | Beans |\n";

pub(crate) fn tasks(s: &mut App) {
    let bytes = b"# Planting checklist\n\n- [x] Mark the rows.\n- [~] Water the north bed.\n- [ ] Bring the seeds.\n";
    open(
        s,
        Document::Held {
            known: None,
            name: "planting-checklist.md".into(),
            mime: "text/markdown".into(),
            bytes: Arc::from(bytes.as_slice()),
        },
        None,
    );
}

pub(crate) fn files(s: &mut App, lines: usize) {
    // The linked sample file belongs to a session, just like a real chat file.
    s.data.owners.apply_answer(
        ("sample".into(), "garden".into()),
        Some(alfonso_core::wire::fleet::Owner::Agent(
            "agent_garden".into(),
        )),
        false,
    );
    let samples = &mut s.documents.samples;
    samples.insert(
        MARKDOWN_PATH.into(),
        Reply::File(PLAN.as_bytes().to_vec().into()),
    );
    samples.insert(
        SIDE_PATH.into(),
        Reply::File(b"# Season notes\n\nStart in April.".to_vec().into()),
    );
    let source = (1..=lines)
        .map(|i| format!("    let row_{i} = bed.reserve({i});\n"))
        .collect::<String>();
    samples.insert(SOURCE_PATH.into(), Reply::File(source.into_bytes().into()));
    samples.insert(
        UNKNOWN_PATH.into(),
        Reply::File(b"abc\0def".to_vec().into()),
    );
    samples.insert(IMAGE_PATH.into(), Reply::File(image().into()));
}

fn image() -> Vec<u8> {
    include_bytes!("scene-garden.png").to_vec()
}

/// A small picture's bytes, for a test that needs a stored picture.
#[cfg(test)]
pub(super) fn picture() -> Vec<u8> {
    image()
}

pub(super) fn large_image() -> Arc<[u8]> {
    Arc::from(include_bytes!("scene-garden-large.jpg").as_slice())
}

pub(crate) fn large_picture(s: &mut App, percent: u16) {
    open(
        s,
        Document::Held {
            known: None,
            name: "The garden beds.jpg".into(),
            mime: "image/jpeg".into(),
            bytes: large_image(),
        },
        None,
    );
    if let Some(reader) = super::active_mut(&mut s.windows.scene_mut().dialog)
        && percent != 0
    {
        let corner = if percent == 300 { -10_000. } else { 0. };
        reader.picture.view = Some(alfonso_core::panes::viewport::View {
            x: corner,
            y: corner,
            k: f32::from(percent) / 100.,
        });
    }
}

pub(crate) fn file(path: &str, line: Option<u32>, chat: bool) -> Document {
    Document::File {
        path: path.into(),
        line,
        last_line: None,
        from: chat.then(|| ("sample".into(), "garden".into())),
    }
}

pub(crate) fn standalone(s: &mut App, path: &str, line: Option<u32>) {
    files(s, 180);
    open(s, file(path, line, path == MARKDOWN_PATH), None);
}

/// A scene and a window test read held bytes, never the named disk file.
pub(crate) fn sample_call_file(s: &mut App, path: &str, bytes: Vec<u8>) {
    s.documents
        .samples
        .insert(path.into(), Reply::File(bytes.into()));
}

#[cfg(test)]
pub(crate) fn sample_call_file_missing(s: &mut App, path: &str) {
    let (words, retry) = super::rules::file_failure(alfonso_core::wire::files::Failure::Missing);
    s.documents
        .samples
        .insert(path.into(), Reply::Failed(words, retry));
}

pub(crate) fn call_file(s: &mut App, path: &str, anchor: super::rules::line_anchor::Anchor) {
    let window = s.windows.first_id();
    let view = super::call_file_reader(s, path.into(), Some(anchor));
    super::cover(s, window, view, None);
}

pub(crate) fn open_in_menu(s: &mut App) {
    standalone(s, MARKDOWN_PATH, None);
    super::outside::show_menu(s, s.windows.first_id(), Some(Ok(sample_apps())));
}

pub(crate) fn changed_copy(s: &mut App) {
    let id = "art_planting_plan";
    hold_artifact(
        s,
        id,
        "Planting plan.md",
        "text/markdown",
        PLAN.as_bytes().to_vec(),
    );
    open(s, Document::Artifact { id: id.into() }, None);
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(s.model.now.max(0) as u64);
    let which = s.windows.first_id();
    if let Some(view) = super::active_mut(&mut s.windows.get_mut(which).dialog) {
        view.copy.state = alfonso_core::wire::download::CopyState::Changed(Some(time));
    }
}

pub(crate) fn sample_apps() -> Vec<alfonso_open_with::App> {
    // Recorded choices keep the menu the same on systems with different apps.
    [
        "TextEdit.app",
        "Brave Browser.app",
        "Sublime Text.app",
        "Zed.app",
    ]
    .into_iter()
    .map(|name| alfonso_open_with::App {
        id: name.into(),
        name: name.into(),
        is_default: name == "TextEdit.app",
    })
    .collect()
}

pub(crate) fn source_width(s: &mut App, width: Option<f32>) {
    files(s, 60);
    let long =
        "The north path runs between the gardens and joins the lane past the old depot. ".repeat(7);
    let code = format!(
        "// Routes that stay open after the rain\nfn north_path() -> &'static str {{\n    let survey = \"{long}\";\n    survey\n}}\n"
    );
    s.documents
        .samples
        .insert(SOURCE_PATH.into(), Reply::File(code.into_bytes().into()));
    s.documents.layout.width = width;
    open(s, file(SOURCE_PATH, None, false), None);
}

pub(crate) fn embedded_html_source(s: &mut App) {
    attached(s, Some(1));
    let Some(view) = super::active_mut(&mut s.windows.scene_mut().dialog) else {
        return;
    };
    view.source_face = true;
    let artifact = super::sample_key(&view.document);
    let long =
        "Check the north path after rain before bringing the survey group through. ".repeat(5);
    let html = format!(
        "<!doctype html>\n<html lang=\"en\">\n  <head>\n    <title>Path survey</title>\n  </head>\n  <body>\n    <h1>Path survey</h1>\n    <p>{long}</p>\n  </body>\n</html>\n"
    );
    s.documents.samples.insert(
        artifact,
        Reply::Stored(None, content("text/html", html.into_bytes())),
    );
}

pub(crate) fn ask(s: &mut App) -> String {
    let held = s
        .model
        .asks
        .iter_mut()
        .find(|ask| ask.kind == AskKind::Ask && !ask.options.is_empty())
        .expect("an ask in the design sample");
    held.id = "ask_504c414e".into();
    held.context = None;
    held.why = None;
    held.scope = None;
    held.attachments.clear();
    for (at, (name, mime, bytes)) in [
        (
            "planting-plan.md",
            "text/markdown",
            PLAN.as_bytes().to_vec(),
        ),
        (
            "planting-plan.html",
            "text/html",
            b"<!doctype html>\n<title>Planting plan</title>\n<h1>Planting plan</h1>".to_vec(),
        ),
        ("planting-plan.png", "image/png", image()),
        ("row-notes.txt", "text/plain", b"North bed first.".to_vec()),
        ("tools.txt", "text/plain", b"Twine and spade.".to_vec()),
        ("order.txt", "text/plain", b"Order more peas.".to_vec()),
        (
            "supplies.txt",
            "text/plain",
            b"Check the water barrel.".to_vec(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let artifact = format!("art_{at:08x}");
        let name = name.to_owned();
        held.attachments.push(Attachment {
            index: at,
            title: name.clone(),
            what: Attached::File {
                artifact: artifact.clone(),
                mime: Some(mime.into()),
                bytes: Some(bytes.len() as u64),
                source_path: Some(format!("/Work/garden/{name}")),
                earlier: Vec::new(),
                attached_at_ms: None,
            },
        });
        s.documents
            .samples
            .insert(artifact, Reply::Stored(None, content(mime, bytes)));
    }
    held.id.clone()
}

pub(crate) fn content(mime: &str, bytes: Vec<u8>) -> Content {
    Content::Bytes {
        mime: mime.into(),
        bytes: Arc::new(bytes),
        sealed: true,
        at: Instant::now(),
    }
}

/// Has the stored Markdown file `artifact` read as `text` in a picture.
pub(crate) fn stored_markdown(s: &mut App, artifact: &str, text: &str) {
    let content = content("text/markdown", text.as_bytes().to_vec());
    let reply = Reply::Stored(None, content);
    s.documents.samples.insert(artifact.into(), reply);
}

pub(crate) fn attached(s: &mut App, at: Option<usize>) {
    let id = ask(s);
    ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    if at.is_some() {
        ask_dialog::set_reading(s, at, None);
    }
}

pub(crate) fn find(s: &mut App, scene: FindScene) {
    let (query, current) = match scene {
        FindScene::Markdown | FindScene::None | FindScene::Narrow => {
            let source = PLAN.replace(
                "## Before planting",
                "```text\nnorth: peas\n```\n\n## Before planting",
            );
            let path = if matches!(scene, FindScene::Narrow) {
                s.documents.layout = s
                    .documents
                    .layout
                    .with_width(alfonso_core::panes::ask_dialog::NARROWEST);
                let long = "PlantingPlanBeforeTheFirstMeasurementAfterTheRain".repeat(5);
                format!("/Work/{long}/{long}.md")
            } else {
                MARKDOWN_PATH.to_owned()
            };
            s.documents
                .samples
                .insert(path.clone(), Reply::File(source.into_bytes().into()));
            open(s, file(&path, None, false), None);
            fill_find_sample(s);
            match scene {
                FindScene::None => ("greenhouse", 0),
                FindScene::Narrow => ("north", 0),
                _ => ("north", 2),
            }
        }
        FindScene::Source => {
            standalone(s, SOURCE_PATH, None);
            fill_find_sample(s);
            ("reserve", 2)
        }
        FindScene::Notes => {
            note_scene(s, NoteScene::Cards);
            ("tail", 0)
        }
        FindScene::Ask => {
            attached(s, Some(0));
            fill_find_sample(s);
            ("north", 0)
        }
    };
    super::active_mut(&mut s.windows.scene_mut().dialog)
        .expect("the sample document is open")
        .sample_find(query, current);
}

pub(crate) enum FindScene {
    Markdown,
    None,
    Narrow,
    Source,
    Notes,
    Ask,
}

fn fill_find_sample(s: &mut App) {
    let view =
        super::active_mut(&mut s.windows.scene_mut().dialog).expect("the sample document is open");
    let reply = s.documents.samples[&super::sample_key(&view.document)].clone();
    view.show(reply, (&s.data, &s.drafts), &s.model);
    view.started = true;
}

pub(crate) fn long(s: &mut App) {
    let words = "PlantingPlanReleaseCandidateSeptemberAfterTheRain".repeat(5);
    let path = format!("/Work/{words}/{words}.md");
    s.documents.samples.insert(
        path.clone(),
        Reply::Failed(
            format!("The file could not be read: {words}.").repeat(2),
            true,
        ),
    );
    open(s, file(&path, None, true), None);
}

#[cfg(test)]
pub(super) fn artifact(s: &mut App) -> String {
    let id = "art_31415926".to_owned();
    let title = "Artifact planting plan.md";
    s.documents.samples.insert(
        id.clone(),
        Reply::Stored(
            Some(Described {
                made_by: None,
                title: title.into(),
                kind: "file".into(),
                mime: "text/markdown".into(),
                byte_count: Some(PLAN.len() as u64),
                source_path: None,
                url: None,
            }),
            content("text/markdown", PLAN.as_bytes().to_vec()),
        ),
    );
    id
}

/// The pinned transcript fixtures give the cards, but not their diff bytes.
/// `now` tells today's times from other days'.
pub(super) fn changes_items(
    page: &[u8],
    now: i64,
    zone: alfonso_core::clock::Zone,
) -> Vec<crate::chat::items::Item> {
    use crate::source::chat_list::Sample;
    use alfonso_chat::rows::steps::Thing;
    let page = crate::chat::scenes::reply(page);
    let things = Sample::of_page(&page)
        .things_at(now, zone, sentences::Language::English)
        .into_iter();
    things
        .filter_map(|thing| match thing {
            Thing::Item(item) => Some((*item).clone()),
            Thing::Entry(_) => None,
        })
        .collect()
}

pub(super) const CHANGES_PAGE: &[u8] =
    include_bytes!("../../../fixtures/phone-reader-say-diff-v2/01-newest-page.json");
const EXAMPLE_DIFF: &str = include_str!("example.diff");

/// The first change from the sample transcript, with the rest of that
/// conversation behind it. The other cards are not part of this picture.
pub(super) fn changes_chat(s: &mut App, items: Vec<crate::chat::items::Item>) -> Option<String> {
    let id = crate::rail::order(&s.model, None).first()?.id.clone();
    s.show_alone(id.clone());
    *s.windows.scene_mut().status_scene_focus = Some(2);
    s.chats.insert(
        id.clone(),
        crate::chat::pane::Chat::new(
            items,
            false,
            String::new(),
            crate::chat::levels::Level::Conversation,
        ),
    );
    Some(id)
}

/// Local examples of each state of the changes reader. No connection is
/// needed: only card metadata came with the recorded chat.
pub(crate) fn changes(s: &mut App, how: ChangesScene) {
    use crate::chat::items::Item;
    if !s.sample() {
        return;
    }
    let mut items = changes_items(CHANGES_PAGE, s.model.now, s.zone());
    let mut kept = false;
    items.retain(|item| match item {
        Item::Changes(card) => {
            let keep = !kept && card.media.as_ref().is_some_and(|media| media.pr.is_some());
            kept |= keep;
            keep
        }
        _ => true,
    });
    if matches!(how, ChangesScene::Long) {
        for item in &mut items {
            if let Item::Changes(card) = item
                && let Some(media) = &mut card.media
            {
                let media = Arc::make_mut(media);
                if let Some(repo) = &mut media.repo {
                    repo.name = "EasternRidgeFieldObservations".repeat(8);
                }
                if let Some(file) = media.files.first_mut() {
                    file.path = "observatory/calibration/".repeat(12) + "report.rs";
                }
            }
        }
    }
    let Some(id) = changes_chat(s, items) else {
        return;
    };
    let media = s.chats[&id].newest_changes().expect("sample change card");
    if matches!(how, ChangesScene::OneColumn) {
        s.documents.layout.width = Some(820.);
    }
    if matches!(how, ChangesScene::Card) {
        return;
    }
    let document = Document::Changes {
        media: Box::new((*media).clone()),
    };
    // The original example's files all fit at once. Add a second hunk to
    // the first file so the picture of the next file has a scroll to show.
    let hunk = "@@ -204,52 +204,52 @@ fn measure_row(\n-    let limit = available.width;\n+    let limit = available.width.max(0.);\n".to_owned()
        + &"     let measured = observation.measure(limit);\n".repeat(51);
    let diff = EXAMPLE_DIFF
        .replace(
            "diff --git a/assets/logo.png",
            &format!("{hunk}diff --git a/assets/logo.png"),
        )
        .replace("assets/icon.png", &media.files[1].path)
        .replace("assets/logo.png", media.files[1].from.as_deref().unwrap())
        .replace("ports/liboccipital_ffi.a", &media.files[2].path);
    let reply = match how {
        ChangesScene::Reading => None,
        ChangesScene::Failed => Some(Reply::Failed(
            alfonso_core::wire::artifacts::READ_DENIED.into(),
            true,
        )),
        ChangesScene::Long => Some(Reply::Failed(
            format!("{}.", "AnObservatoryWithAnExceptionallyLongName".repeat(12)),
            false,
        )),
        _ => Some(Reply::Stored(
            None,
            content("text/x-diff", diff.into_bytes()),
        )),
    };
    if matches!(how, ChangesScene::Later | ChangesScene::Reading) {
        let mut opened = super::Opened::new(s, document);
        opened.started = true;
        if let Some(reply) = reply {
            opened.show(reply, (&s.data, &s.drafts), &s.model);
        }
        if let super::Body::Changes(view) = &opened.body {
            view.key(
                &rune::KeyEvent {
                    key: rune::Key::Text("n".into()),
                    mods: rune::Mods::default(),
                },
                &mut rune::Tx::default(),
            );
        }
        s.open_dialog(
            s.windows.first_id(),
            crate::dialog::Dialog::Document(Box::new(opened)),
        );
    } else {
        if let Some(reply) = reply {
            s.documents
                .samples
                .insert(media.artifact.clone().unwrap(), reply);
        }
        open(s, document, None);
    }
}

pub(crate) enum ChangesScene {
    Card,
    Open,
    OneColumn,
    Later,
    Reading,
    Failed,
    Long,
}

const REVISION_FIRST: &str = "# Crossing the bay\n\nRetire the spare bell.\n\n";
const REVISION_CONTEXT: &str = "The north pier has a sheltered landing.\n\nRead the tide board before untying.\n\nKeep both ends of the dock line aboard.\n\nCarry drinking water for the whole crew.\n\nThe green buoy marks the shallow bank.\n\n";
const REVISION_END: &str = "Keep the log in the dry locker.\n\n## Evening watch\n\nRecord the time and direction of the wind.\n\n";
pub(super) const OLD_REVISION: &str = "bay-plan-first";
pub(super) const NEW_REVISION: &str = "bay-plan-second";

pub(super) fn revision_text(long: bool) -> (String, String) {
    let extended = if long {
        format!(
            "## {}\n\nBring the {}.\n\n",
            "HarbourMasterDepartureChecklist".repeat(6),
            "UnusuallyLongWeatherproofNavigationNotebook".repeat(5)
        )
    } else {
        String::new()
    };
    let old = format!(
        "{REVISION_FIRST}{REVISION_CONTEXT}Pack the copper lamp for the crossing.\n\n{REVISION_END}"
    );
    let new = format!(
        "# Crossing the bay\n\n{extended}{REVISION_CONTEXT}Pack the silver lamp for the crossing.\n\n{REVISION_END}## Arrival\n\nTie up along the landing before unloading.\n\n- Carry the lamp to the lookout.\n"
    );
    (old, new)
}

pub(super) fn revised_attachment(
    s: &mut App,
    old: &str,
    new: &str,
    seen: bool,
    comparable: bool,
    long: bool,
) -> (String, Document) {
    use alfonso_core::{model::FileVersion, panes::document::attachment_at};
    let id = ask(s);
    let held = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
    held.attachments.truncate(1);
    let file = &mut held.attachments[0];
    file.title = if long {
        format!("{}.md", "HarbourMasterDepartureChecklist".repeat(8))
    } else {
        "Crossing the bay.md".into()
    };
    let name = file.title.clone();
    file.what = Attached::File {
        artifact: NEW_REVISION.into(),
        mime: Some("text/markdown".into()),
        bytes: Some(new.len() as u64),
        source_path: Some(format!("/Work/bay/{name}")),
        attached_at_ms: Some(1_738_579_200_000),
        earlier: vec![FileVersion {
            artifact: OLD_REVISION.into(),
            byte_count: old.len() as u64,
            sha256: None,
            attached_at_ms: Some(1_738_492_800_000),
        }],
    };
    let document = attachment_at(held, 0).expect("stored attachment");
    if seen {
        s.documents
            .opened
            .entry(id.clone())
            .or_default()
            .insert(0, OLD_REVISION.into());
    }
    for (key, mime, bytes) in [
        (
            OLD_REVISION,
            if comparable {
                "text/markdown"
            } else {
                "application/octet-stream"
            },
            if comparable {
                old.as_bytes()
            } else {
                b"\0\xff"
            },
        ),
        (NEW_REVISION, "text/markdown", new.as_bytes()),
    ] {
        s.documents.samples.insert(
            key.into(),
            Reply::Stored(None, content(mime, bytes.to_vec())),
        );
    }
    (id, document)
}

/// A fictional attachment comparison opened beside its ask.
pub(crate) fn revision(
    s: &mut App,
    action: Option<alfonso_core::markdown_changes::view::Action>,
    long: bool,
) {
    use alfonso_core::{markdown_changes::view, panes::document::attachment_history};
    let (old, new) = revision_text(long);
    let (ask, document) = revised_attachment(s, &old, &new, false, true, long);
    let model = &mut *s.model;
    let question = model.asks.iter_mut().find(|row| row.id == ask).unwrap();
    question.q = if long {
        format!(
            "Check the {} before departure?",
            "HarbourApproachInstructions".repeat(6)
        )
    } else {
        "Is the plan ready for the crossing?".into()
    };
    question.options[0].label = "Use the revised plan".into();
    if long {
        question.why = Some(format!(
            "Confirm the {}.",
            "WeatherproofNavigationReference".repeat(6)
        ));
    }
    if let Some(other) = question.options.get_mut(1) {
        other.label = "Keep checking the route".into();
    }
    if let Some(agent) = model
        .agents
        .iter_mut()
        .find(|agent| agent.id == question.agent)
    {
        agent.name = if long {
            "HarbourMasterCoordinator".repeat(6)
        } else {
            "Marlin".into()
        };
    }
    ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &ask,
    );
    ask_dialog::set_reading(s, Some(0), None);
    super::select(
        s,
        s.windows.first_id(),
        document.clone(),
        Some(OLD_REVISION.into()),
    );
    let history = attachment_history(&document, &s.model.asks).expect("two versions");
    let heading = history
        .changes_heading(OLD_REVISION, None, s.zone())
        .expect("older version");
    let mut state = view::View::new(&old, &new, heading);
    if let Some(action) = action {
        state.act(action);
    }
    let opened =
        super::active_mut(&mut s.windows.scene_mut().dialog).expect("the file beside the ask");
    opened.markdown_changes = Some(super::comparison::View::new(
        (OLD_REVISION.into(), NEW_REVISION.into()),
        state,
    ));
}

/// Holds stored artifact `id`, a file named `title`, as its read would
/// answer, for a picture that reads nothing.
pub(crate) fn hold_artifact(s: &mut App, id: &str, title: &str, mime: &str, bytes: Vec<u8>) {
    let described = alfonso_core::wire::artifacts::Described {
        made_by: None,
        kind: "file".into(),
        title: title.into(),
        mime: mime.into(),
        url: None,
        byte_count: Some(bytes.len() as u64),
        source_path: None,
    };
    s.documents.samples.insert(
        id.into(),
        Reply::Stored(Some(described), content(mime, bytes)),
    );
}
