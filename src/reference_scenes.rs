//! Reference pictures: a page or a dialog each, full of believable work, for
//! comparing how a new page looks with the nearest one the person approved.
//! Every other scene is made to show one state; these show the whole window
//! as a person at work sees it. They start from the ordinary scenes and fill
//! in what those leave unread or empty, from `reference_scenes.json`: the
//! sample fleet's bakery and its projects, in invented words. Nothing here
//! sends or saves anything.

use std::sync::LazyLock;

use alfonso_core::{
    model::{Ask, Attached, Attachment, Source},
    panes::notes::List,
    wire::{
        Op, consent, login,
        memories::{Note, NotePage},
        projects::{
            catalog_uses,
            kinds::{self, Answer},
        },
        rooms::{Happening, Identity, Member, Room, RoomEvent, RoomRead},
    },
};
use serde_json::{Value, json};

use crate::{
    chat::{self, items::Item, levels::Level},
    dialog::{self, one_holder::By},
    panes,
    shown::Shown,
    source,
    state::App,
    views::{Component, Node},
    window_scenes::at_level,
};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("ref-focus", |s| linked(s, focus)),
    ("ref-chat", |s| linked(s, conversation)),
    ("ref-fleet", |s| linked(s, |s| as_in(s, "fleet"))),
    ("ref-collapsed", |s| linked(s, collapsed)),
    ("ref-ask", |s| linked(s, ask)),
    ("ref-approval", |s| linked(s, approval)),
    ("ref-room", |s| linked(s, room)),
    ("ref-projects", |s| {
        linked(s, |s| as_in(s, "projects-cards"))
    }),
    ("ref-catalog", |s| linked(s, catalog)),
    ("ref-settings", |s| {
        linked(s, panes::settings::appearance_scene)
    }),
    ("ref-status", |s| linked(s, status)),
    ("ref-sign-ins", |s| linked(s, sign_ins)),
];

/// Sets the window up as `scene` does, over a CortexKit that is connected and
/// healthy: the sample has no link, which the status bar would show as a fault.
fn linked(s: &mut App, scene: fn(&mut App)) {
    scene(s);
    panes::status_page::scenes::linked(s);
}

static SAMPLE: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("reference_scenes.json")).expect("the reference sample reads")
});

const HOUR_MS: i64 = 3_600_000;
const MINUTE_MS: i64 = 60_000;

fn rows(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).expect("the reference sample's values read")
}

/// `words` with the apostrophes the app itself writes.
fn curly(words: &str) -> String {
    words.replace('\'', "\u{2019}")
}

/// Sets the window up as the scene `name` does.
fn as_in(s: &mut App, name: &str) {
    let (_, show) = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .expect("a reference picture starts from a scene the table has");
    show(s);
}

fn focus(s: &mut App) {
    as_in(s, "focus");
    chat(s, whole_chat());
    notes(s);
}

/// One chat alone, beside the collapsed rail.
fn collapsed(s: &mut App) {
    as_in(s, "alone-everything");
    chat(s, whole_chat());
}

fn whole_chat() -> chat::sample::Sample {
    chat::sample::curly("whole").expect("the sample's whole chat")
}

/// Gives the Fonso in focus the chat `sample`.
fn chat(s: &mut App, sample: chat::sample::Sample) {
    let fonso = s.windows.scene().focus.clone();
    let chat = chat::pane::Chat::from_sample(sample, Level::Everything);
    s.put_chat(&fonso, chat);
}

/// Fills the Notes pane. Its notes are read from the chat its Fonso has on
/// this computer, and a sample Fonso given such a chat no longer shows the
/// chat the design has for it. So Notes stands in a group of its own here,
/// about Stella, whose chat no reference picture shows. The page counts and
/// frames only its outer group, so the picture looks like the page as it is.
fn notes(s: &mut App) {
    let Some(stella) = s.model.agents.iter_mut().find(|row| row.name == "Stella") else {
        return;
    };
    stella.project_id = Some(stella.project.clone());
    let stella = stella.clone();
    source::magic_context::notes_residence(s, &stella.id, "reference-notes");
    let mut root = s.view_of(s.windows.first_id()).root.clone();
    group_notes(&mut root, &stella.id);
    s.set_shown_root(root);

    let now = s.fleet_model().now;
    let notes = rows(&SAMPLE["notes"])
        .iter()
        .zip(1..)
        .map(|(note, id)| {
            let at = now - note["hours"].as_i64().unwrap_or_default() * HOUR_MS;
            Note {
                id,
                kind: "session".into(),
                status: "active".into(),
                content: text(&note["content"]),
                created_at: at,
                updated_at: at,
                session: None,
                condition: None,
                ready_reason: None,
            }
        })
        .collect();
    let mut list = List::default();
    list.answer(None, Ok(NotePage { notes, next: None }));
    let home = crate::magic_context::notes::home(s, &stella).expect("Stella has a chat");
    s.panes.notes.lists.insert(home, list);
}

/// Puts the page's Notes pane in a group about `fonso`.
fn group_notes(node: &mut Node, fonso: &str) {
    match node {
        Node::Split { children, .. } => {
            for child in children {
                group_notes(&mut child.node, fonso);
            }
        }
        Node::Group { root, .. } => group_notes(root, fonso),
        Node::Pane {
            component: Component::Notes,
            ..
        } => {
            *node = Node::Group {
                id: u64::MAX,
                agent: fonso.to_owned(),
                root: Box::new(node.clone()),
            };
        }
        Node::Pane { .. } => {}
    }
}

/// The chat at the level the person reads it at, with the two pictures its
/// Fonso sent in place of the empty tiles a chat shows while it reads them.
fn conversation(s: &mut App) {
    let mut sample = whole_chat();
    // The pictures come after the answered question, so that a small window,
    // which shows only the chat's end, shows them too.
    let sent = sample
        .items
        .iter()
        .position(|item| matches!(item, Item::Media { .. }));
    if let Some(at) = sent.filter(|at| matches!(sample.items.get(at + 1), Some(Item::Ask(_)))) {
        sample.items.swap(at, at + 1);
    }
    let mut pictures = PICTURES.into_iter().zip(1..);
    let sent = sample.items.iter_mut().filter_map(|item| match item {
        Item::Media { items, .. } => Some(items),
        _ => None,
    });
    for one in sent.flatten() {
        match one.media.kind.as_str() {
            "image" => {
                let Some(((name, svg), at)) = pictures.next() else {
                    continue;
                };
                let id = format!("reference-picture-{at}");
                one.media.name = Some(name.into());
                one.media.title = Some(name.into());
                one.media.artifact = Some(id.clone());
                [one.media.width, one.media.height] = PAGE.map(Some);
                Shown::quiet(&mut s.chat_files)
                    .by_artifact
                    .scene(&id, png(svg), PAGE);
            }
            "link" => one.media.title = Some("Kitchen list with pickup times".into()),
            _ => {}
        }
    }
    chat(s, sample);
    at_level(s, Level::Conversation);
    notes(s);
}

/// The order page as two pictures: two days next to each other, each hour as
/// wide as it is full, and a week with each hour in the colour of how full it
/// is. They hold no letters, since they are drawn without any font.
const PICTURES: [(&str, &str); 2] = [
    (
        "pickup-day.png",
        include_str!("reference_scenes/pickup-day.svg"),
    ),
    (
        "pickup-week.png",
        include_str!("reference_scenes/pickup-week.svg"),
    ),
];

/// The size of the pictured order pages, in pixels.
const PAGE: [u32; 2] = [720, 540];

fn png(svg: &str) -> Vec<u8> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).expect("the picture reads");
    let mut page = tiny_skia::Pixmap::new(PAGE[0], PAGE[1]).expect("the picture's size");
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut page.as_mut());
    page.encode_png().expect("the picture encodes")
}

/// The Asks place with a question of Clio's open: its background, three
/// options, a picture and a document, and one clarification she answered.
fn ask(s: &mut App) {
    let mut ask: Ask = read(&SAMPLE["ask"]);
    ask.attachments = rows(&SAMPLE["attachments"])
        .iter()
        .enumerate()
        .map(|(index, file)| Attachment {
            index,
            title: text(&file["title"]),
            what: Attached::File {
                artifact: format!("reference-attachment-{index}"),
                mime: file["mime"].as_str().map(str::to_owned),
                bytes: file["bytes"].as_u64(),
                source_path: None,
                attached_at_ms: file["at"].as_i64(),
                earlier: Vec::new(),
            },
        })
        .collect();
    ask.thread = read(&SAMPLE["thread"]);
    // Her answer was read before, so nothing in the dialog is marked new.
    let read = ask.thread.last().map(|entry| entry.at_ms);
    s.show_view_keyed(crate::views::NEEDS_PLACE);
    panes::ask_dialog::scenes::show_long(s, ask, alfonso_core::panes::ask_dialog::WIDTH, read);
}

/// The Asks place with a permission card of Milo's open. The card is the
/// recorded one for the use of an app, with Milo as the Fonso who asks, and
/// a program and words of his own work.
fn approval(s: &mut App) {
    const RECORDED: &str = include_str!(
        "../fixtures/cerebellum-agent-permission-v1/worker-app-control-phone-get.json"
    );
    let words = &SAMPLE["card"];
    let recorded: Value = serde_json::from_str(RECORDED).expect("the recorded card");
    let mut card = consent::card(&recorded).expect("the recorded card reads");
    let milo = s.model.agents.iter().find(|agent| agent.name == "Milo");
    card.agent = milo.map(|agent| agent.id.clone());
    card.subject = Some("Milo".into());
    card.via_worker = false;
    card.title = text(&words["title"]);
    card.prompt = text(&words["prompt"]);
    let program = text(&words["target"]);
    if let Some(app) = card.target.replace(program.clone()) {
        for option in &mut card.options {
            option.label = curly(&option.label.replace(&app, &program));
        }
    }
    card.facts = read(&words["facts"]);
    card.created_at = s.model.now - 2 * MINUTE_MS;
    card.expires_at = Some(s.model.now + 26 * MINUTE_MS);
    let id = card.id.clone();
    s.data.approvals.cards.insert(id.clone(), card);
    let asked = source::model(&s.data, s.model.now).asks;
    s.model.asks.extend(asked);
    s.show_view_keyed(crate::views::NEEDS_PLACE);
    panes::ask_dialog::open(s, By::Itself(s.windows.first_id()), &id);
}

/// A room of five Fonsos over the Focus page, open at the post that woke
/// Clio.
fn room(s: &mut App) {
    focus(s);
    let sample = &SAMPLE["room"];
    let now = s.model.now;
    let identity = |name: &str| Identity {
        harness: "opencode2".into(),
        session: format!("room-{}", name.to_lowercase()),
    };
    let members: Vec<Member> = rows(&sample["members"])
        .iter()
        .map(|name| {
            let name = text(name);
            let agent = s.model.agents.iter().find(|agent| agent.name == name);
            Member {
                identity: identity(&name),
                agent: agent.map(|agent| agent.id.clone()),
                role: if name == "Clio" { "chair" } else { "member" }.into(),
                entered: true,
                name,
            }
        })
        .collect();
    let events: Vec<RoomEvent> = rows(&sample["posts"])
        .iter()
        .zip(1..)
        .map(|(post, seq)| RoomEvent {
            seq,
            send_id: None,
            at: Some(now - post["ago"].as_i64().unwrap_or_default() * MINUTE_MS),
            author: Some(identity(&text(&post["who"])).into()),
            written_on: None,
            what: Happening::Post {
                text: text(&post["text"]),
                reply_to: post["reply_to"].as_u64(),
                urgent: false,
                verified_words: Vec::new(),
            },
            deliver: None,
        })
        .collect();
    let id = text(&sample["id"]);
    let last = events.len() as u64;
    let room = Room {
        id: id.clone(),
        title: text(&sample["title"]),
        mode: "channel".into(),
        state: "active".into(),
        member_count: Some(members.len() as u64),
        can_post: true,
        head_seq: last,
        updated_at: Some(now),
        unread: Some(0),
        mentions: Some(0),
        hub_fault: None,
    };
    let held = RoomRead {
        events,
        members,
        served: last,
        can_post: true,
    };
    s.data.rooms.read = true;
    s.data.rooms.rows.insert(id.clone(), room.clone());
    let (feed, writes) = s.data.sample_room_feed(&id);
    feed.begin_follow(writes, &room);
    feed.apply_follow(writes, &id, Ok((held, Vec::new())), None);
    *s.data.room_rows_version += 1;
    let woke = dialog::room::Woke {
        line: alfonso_core::panes::words::woke_line(
            "Clio",
            &alfonso_core::model::clock(now - 42 * MINUTE_MS, s.zone()),
            sentences::Language::English,
        ),
    };
    dialog::room::scenes::stage(s, &id, Some(6), Some(woke), None);
}

/// The Catalog with a memory pack picked that three projects use. The side
/// waits for the projects, their kinds and what each uses before it says so
/// and lets its button be pressed.
fn catalog(s: &mut App) {
    const PACK: &str = "@cortexkit/memory-swe";
    const USERS: [&str; 3] = ["bakery-orders", "bakery-kitchen", "phrasebook"];
    as_in(s, "catalog-all");
    // The list's own dates are later than the day these pictures show.
    for package in s.data.cloud_catalog.packages.iter_mut().flatten() {
        package.published_at = "2026-09-18T09:00:00Z".into();
        package.summary = curly(&package.summary);
    }
    panes::projects::fill_list(s);
    let projects = panes::projects::projects(s).unwrap_or_default();
    let users: Vec<String> = USERS
        .iter()
        .filter_map(|name| projects.iter().find(|(_, project)| project == name))
        .map(|(id, _)| id.clone())
        .collect();
    let fonsos: Vec<String> = s.model.agents.iter().map(|row| row.id.clone()).collect();
    panes::catalog::lifecycle_scenes::installed(s, |packages| {
        for package in packages {
            if package["name"] == PACK {
                package["used_by"]["projects"] = json!(users);
            } else if package["kind"] == "flow" {
                package["used_by"]["agents"] = json!(fonsos);
            }
        }
    });
    let kinds = panes::catalog::scenes::project_kinds(false);
    s.data.projects.kinds = Some(Answer::Read(kinds));
    let held = &mut *s.data.cloud_catalog;
    held.contexts = source::catalog_reads::Contexts::scene(Vec::new());
    let uses = json!({"result": {"package": PACK, "users": users
        .iter()
        .map(|id| json!({"user": {"kind": "project", "id": id}, "owner": "entorhinal", "detach": "auto"}))
        .collect::<Vec<_>>()}});
    let uses = serde_json::to_vec(&uses).expect("the pack's uses");
    let uses = kinds::answer(Op::CatalogUsedBy, Ok(uses), catalog_uses::used_by_reply);
    held.used_by.answered(PACK, uses);
}

/// The status page, with the sample fleet's creatures in the rail: under a
/// live source the window would wait for creatures the sample doesn't have.
fn status(s: &mut App) {
    as_in(s, "status-page-healthy");
    s.model.source = Source::Sample;
}

/// Sign-ins & keys with accounts, keys and a server of each kind, and the
/// first account open.
fn sign_ins(s: &mut App) {
    use panes::sign_ins::scenes as vault;
    let sample = &SAMPLE["sign_ins"];
    vault::rest(s);
    let listed = rows(&sample["rows"]).iter().map(|row| {
        let mut whole = json!({
            "incarnation": "sample", "status": {"state": "ok"}, "setup": [], "permissions": [],
            "identity": null, "fusiform_provider_id": null,
        });
        for (key, value) in row.as_object().into_iter().flatten() {
            whole[key] = value.clone();
        }
        // The vault names a server's sign-in by its own code for the address.
        if let Some(address) = row["resource"].as_str() {
            let code = login::server::address_label(address);
            whole["identity"] = json!(code);
            whole["label"] = json!(code);
        }
        whole
    });
    vault::outside::hold_rows(s, listed.collect());
    vault::outside::hold_overview(s, |overview| {
        let month = overview["search"][0]["month_starts_again_ms"].clone();
        overview["connections"] = sample["connections"].clone();
        overview["bots"] = json!([]);
        overview["search"] = rows(&sample["searches"])
            .iter()
            .map(|search| {
                json!({
                    "provider": search[0], "connected": true, "connection_id": search[0],
                    "credential": search[1], "monthly_limit": null,
                    "used_this_month": search[2], "month_starts_again_ms": month,
                })
            })
            .collect();
    });
    assert!(s.panes.sign_ins.vault.open_row(&text(&sample["opened"])));
}
