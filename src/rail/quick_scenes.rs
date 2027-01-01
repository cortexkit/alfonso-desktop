//! Pictures of quick sessions on several computers and without a project: the
//! form, its list of computers, the rail's list and the question before a
//! session is deleted. They are drawn from the design sample, over links that
//! carry nothing ([`scene`]).

use rune::Tx;
use serde_json::{Value, json};

use super::{quick_delete, quick_folder, quick_form};
use crate::Scene;
use crate::source::quick_sessions::area;
use crate::source::quick_sessions::deletes::Asked;
use crate::source::quick_sessions::forms;
use crate::source::quick_sessions::scene::{self, Peer, Session, Stands};
use crate::state::App;
use alfonso_core::panes::quick_sessions::{OpenDraftId, OwnerKey};
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::folder_browse;
use alfonso_core::wire::quick_sessions::{ModelWords, described};

pub(crate) const SCENES: &[Scene] = &[
    ("quick-form-no-project", |s| {
        form(s);
    }),
    ("quick-form-folder", folder),
    ("quick-form-elsewhere", elsewhere),
    ("quick-form-browse", browse),
    ("quick-form-folder-elsewhere", folder_elsewhere),
    ("quick-form-needs-update", needs_update),
    ("quick-form-folder-missing", |s| refused(s, 0)),
    ("quick-form-folder-broad", |s| refused(s, 1)),
    ("quick-form-folder-silent", |s| refused(s, 2)),
    ("quick-form-project", project),
    ("quick-form-no-login-fits", |s| {
        empty_models(s, "no_login_fits")
    }),
    ("quick-form-switched-off", |s| {
        empty_models(s, "switched_off")
    }),
    ("quick-form-keys-withheld", |s| {
        crate::source::vault_access::sample(&mut s.data);
        empty_models(s, "keys_withheld");
    }),
    ("quick-form-keys-withheld-elsewhere", |s| {
        crate::source::vault_access::sample(&mut s.data);
        if let Some(id) = form(s) {
            forms::pick_computer(s, id, &OwnerKey::new(WORKSHOP));
            forms::pick_runner(s, id, 2);
            scene::read_without_models(s, id, WORKSHOP, "keys_withheld");
        }
    }),
    ("quick-form-computers", computers),
    ("quick-rail", rail),
    ("quick-rail-menu", rail_menu),
    ("quick-rail-delete", rail_delete),
    ("quick-rail-rename", rail_rename),
    ("quick-rail-stopped", |s| {
        sample_sessions(s, None, true);
    }),
    ("quick-rail-folders", rail_folders),
    ("quick-rail-activity", |s| rail_activity(s, false, false)),
    ("quick-rail-activity-folders", |s| {
        rail_activity(s, true, false)
    }),
    ("quick-rail-activity-offline", |s| {
        rail_activity(s, false, true)
    }),
    ("quick-session", session),
    ("chat-restore-session", |s| {
        if sample(s) {
            scene::open(s, STUDIO, "bread");
            if let Some(chat) = area::visit(s, s.windows.first_id()).map(|v| v.shown.chat.listed())
            {
                crate::chat::scenes::restore_folder::waiting(s, &chat);
            }
        }
    }),
    ("quick-session-model", |s| {
        session_model(s);
    }),
    ("quick-session-model-picker", |s| {
        session_picker(s);
    }),
    ("quick-session-model-refused", session_refused),
    ("quick-delete-own-folder", delete),
    ("quick-delete-elsewhere", delete_elsewhere),
    ("quick-delete-picked-folder", delete_picked),
];

/// The sample's computers, by machine id. The person sits at Studio.
const STUDIO: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const WORKSHOP: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const LAPTOP: &str = "cccccccccccccccccccccccccccccccc";
const SHED: &str = "dddddddddddddddddddddddddddddddd";
const ATTIC: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

const PEERS: [(Peer, &str); 4] = [
    (
        Peer {
            id: WORKSHOP,
            stands: Stands::Ready,
        },
        "Workshop",
    ),
    (
        Peer {
            id: LAPTOP,
            stands: Stands::NoLink,
        },
        "Laptop",
    ),
    (
        Peer {
            id: SHED,
            stands: Stands::Lacks,
        },
        "Shed",
    ),
    (
        Peer {
            id: ATTIC,
            stands: Stands::Asked,
        },
        "Attic",
    ),
];

/// The sample window with its computers paired and their sessions listed.
/// Whether the picture may be drawn: a window that isn't the sample's reads
/// the person's own fleet, which nothing is made up in.
fn sample(s: &mut App) -> bool {
    fleet(s, None)
}

fn fleet(s: &mut App, offline: Option<&str>) -> bool {
    sample_sessions(s, offline, false)
}

fn sample_sessions(s: &mut App, offline: Option<&str>, stopped: bool) -> bool {
    if !(s.run().uses_sample_data() && s.sample() && s.live.is_none()) {
        return false;
    }
    s.show_page("Focus");
    let device = |id: &str, name: &str| Device {
        fingerprint: id.to_owned(),
        name: Some(name.to_owned()),
        class: "computer".into(),
        tunnel: "established".into(),
        ..Device::default()
    };
    s.data.computers.inventory = Some(Inventory {
        name: Some("Studio".into()),
        devices: PEERS
            .iter()
            .map(|(peer, name)| device(peer.id, name))
            .collect(),
        ..Inventory::default()
    });
    scene::computers(s, STUDIO, &PEERS.map(|(peer, _)| peer));
    let here = (STUDIO, "Studio");
    let there = (WORKSHOP, "Workshop");
    scene::sessions(
        s,
        &[
            Session {
                id: "windows",
                computer: there,
                title: Some("Why did the Windows check fail?"),
                folder: scene::Place::Project(r"D:\Work\bakery-orders"),
                minutes_old: 3,
                run: Some(("idle", 2)),
                failure: stopped.then_some((2, 2)),
            },
            Session {
                id: "flour",
                computer: here,
                title: Some("Which flour for a soft white loaf?"),
                folder: scene::Place::Own,
                minutes_old: 18,
                run: None,
                failure: None,
            },
            Session {
                id: "bread",
                computer: here,
                title: Some("Sort my bread recipes"),
                folder: scene::Place::Picked,
                minutes_old: 31,
                run: None,
                failure: None,
            },
            Session {
                id: "notes",
                computer: here,
                title: Some("Check the release notes"),
                folder: scene::Place::Project("/Users/ada/Work/trail-club"),
                minutes_old: 47,
                run: Some(("working", 1)),
                failure: None,
            },
            Session {
                id: "walk",
                computer: there,
                title: Some("Plan a walk for a rainy Sunday with two children and a dog"),
                folder: scene::Place::Own,
                minutes_old: 160,
                run: Some(("working", 0)),
                failure: None,
            },
            Session {
                id: "garden",
                computer: here,
                title: None,
                folder: scene::Place::Project("/Users/ada/garden"),
                minutes_old: 400,
                run: None,
                failure: None,
            },
        ],
        offline,
    );
    true
}

/// A new form as it opens, with a message typed.
fn form(s: &mut App) -> Option<OpenDraftId> {
    sample(s).then(|| scene::form(s, WORDS)).flatten()
}

fn empty_models(s: &mut App, reason: &str) {
    if sample(s) {
        scene::form_with_models(s, WORDS, Some(reason));
    }
}

const WORDS: &str = "How long does a sourdough starter keep in the fridge?";

/// The same with a folder of this computer picked.
fn folder(s: &mut App) {
    if let Some(id) = form(s) {
        forms::folder_picked(s, id, Ok(Some(described::PICKED_FOLDER.into())));
    }
}

/// The same on a paired computer.
fn elsewhere(s: &mut App) {
    on_workshop(s);
}

fn on_workshop(s: &mut App) -> Option<OpenDraftId> {
    let id = form(s)?;
    forms::pick_computer(s, id, &OwnerKey::new(WORKSHOP));
    scene::read(s, id, WORKSHOP);
    // Model Runner, whose models the sample has.
    forms::pick_runner(s, id, 2);
    Some(id)
}

/// Workshop's folders, looked through from that form.
fn browse(s: &mut App) {
    let Some(id) = on_workshop(s) else {
        return;
    };
    quick_form::choose_any_folder(s, id, &mut Tx::default());
    let window = s.windows.first_id();
    let Some(browser) = quick_folder::browser_mut(s, window) else {
        return;
    };
    let named = |name: &str, path: &str| json!({"name": name, "path": path});
    let places = json!({"result": {"places": [
        {"kind": "home", "label": "Home", "path": r"C:\Users\ada"},
        {"kind": "drive", "label": "Windows", "path": r"C:\"},
        {"kind": "drive", "label": "Work", "path": r"D:\"},
    ]}});
    let page = json!({"result": {
        "name": "ada", "path": r"C:\Users\ada", "total": 4,
        "parents": [named(r"C:\", r"C:\"), named("Users", r"C:\Users")],
        "folders": [
            named("Documents", r"C:\Users\ada\Documents"),
            named("Garden plans", r"C:\Users\ada\Garden plans"),
            named("Pictures", r"C:\Users\ada\Pictures"),
            named("Recipes", r"C:\Users\ada\Recipes"),
        ],
    }});
    let bytes = |value: &Value| value.to_string().into_bytes();
    if let Some((request, _)) = browser.start() {
        browser.finish_places(request, folder_browse::places_reply(Ok(bytes(&places))));
    }
    browser.open(None, r"C:\Users\ada");
    if let Some((request, _)) = browser.start() {
        browser.finish_page(request, folder_browse::page_reply(Ok(bytes(&page))));
    }
}

/// The form with one of Workshop's folders picked.
fn folder_elsewhere(s: &mut App) {
    if let Some(id) = on_workshop(s) {
        forms::pick_any_folder(s, id, r"C:\Users\ada\Recipes".to_owned());
    }
}

/// The form on a computer that opens sessions only in a project.
fn needs_update(s: &mut App) {
    if sample(s) {
        scene::needs_project(s, STUDIO);
        scene::form(s, WORDS);
    }
}

/// The form after its computer refused the folder picked, for the `at`th of
/// the three reasons.
fn refused(s: &mut App, at: usize) {
    if let Some(id) = form(s) {
        forms::folder_picked(s, id, Ok(Some(described::PICKED_FOLDER.into())));
        let (code, words) = described::FOLDER_REFUSALS[at];
        forms::scene_refused(s, id, code, words);
    }
}

/// The same with a project picked, whose folder then has its row.
fn project(s: &mut App) {
    if let Some(id) = form(s) {
        forms::pick_project(s, id, "p-bakery-orders");
    }
}

/// The open list of computers: one ready beside this one, one without a
/// link, one that lacks quick sessions and one that hasn't said yet.
fn computers(s: &mut App) {
    if let Some(id) = form(s) {
        quick_form::open_computers(s, id, &mut Tx::default());
    }
}

/// The rail with the sessions of two computers, some without a project.
fn rail(s: &mut App) {
    sample(s);
}

fn second_row(s: &mut App) -> Option<alfonso_core::panes::quick_sessions::RowKey> {
    if !sample(s) {
        return None;
    }
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    super::sessions::rows_in_order(s, s.windows.first_id())
        .into_iter()
        .nth(1)
}

fn rail_menu(s: &mut App) {
    if let Some(row) = second_row(s) {
        super::sessions::menu::show(s, &row, [132., 199.], &mut Tx::default());
    }
}

fn rail_delete(s: &mut App) {
    if let Some(row) = second_row(s)
        && let Some(asked) = Asked::listed(s, &row)
    {
        quick_delete::open(s, &asked, &mut Tx::default());
    }
}

fn rail_rename(s: &mut App) {
    let Some(row) = second_row(s) else {
        return;
    };
    s.data
        .quick_sessions
        .show_rename_in_picture(row.owner.clone());
    if let Some(asked) = Asked::listed(s, &row) {
        super::session_name::start(s, &asked, &mut Tx::default());
    }
}

/// The same grouped by folder, where those without a project stand under a
/// heading of their own.
fn rail_folders(s: &mut App) {
    if sample(s) {
        s.windows.scene_mut().quick_sessions.sort = crate::source::quick_sessions::Sort::Folder;
    }
}

fn rail_activity(s: &mut App, folders: bool, offline: bool) {
    if fleet(s, offline.then_some(WORKSHOP)) {
        let window = s.windows.scene_mut();
        // Move the divider far enough to show all six sessions and their
        // headings without scrolling, even when grouped by folder.
        window.rail_split.rows = Some(5);
        if folders {
            window.quick_sessions.sort = crate::source::quick_sessions::Sort::Folder;
        }
    }
}

/// A session without a project, open.
fn session(s: &mut App) {
    if sample(s) {
        scene::open(s, STUDIO, "flour");
    }
}

/// A session on a computer that changes the model of one that runs: the model
/// under the message box is a button. The box holds words. Whether it is
/// drawn.
fn session_model(s: &mut App) -> bool {
    if !sample(s) {
        return false;
    }
    let efforts = json!(["low", "medium", "high", "xhigh"]);
    let model = |provider: &str, model: &str, fast: bool| {
        let tiers = if fast {
            json!(["standard", "fast"])
        } else {
            json!(["standard"])
        };
        json!({"provider": provider, "model": model, "variants": efforts,
            "default_variant": "high", "service_tiers": tiers, "billing": "subscription"})
    };
    let models = json!({"result": {"catalog_version": "41", "runner_module": "broca", "models": [
        model("anthropic", "claude-opus-4-7", true),
        model("anthropic", "claude-sonnet-5-5", false),
        model("anthropic", "claude-haiku-4-5", false),
        model("openai", "gpt-5.5", true),
        model("openai", "gpt-5.4-mini", false),
    ]}});
    scene::changes_models(s, STUDIO, &models);
    scene::open(s, STUDIO, "flour");
    let window = s.windows.first_id();
    let number = s.windows.number(window);
    if let Some(chat) = area::visit(s, window).map(|visit| visit.shown.chat.clone()) {
        let draft = s.data.quick_sessions.chats.draft_mut(number, &chat);
        draft.words.after = rune::TextEdit::new("And how long should it rise in a cold kitchen?");
    }
    true
}

/// The model picker over the session of [`session_model`], as a press on its
/// model opens it. Whether it is drawn.
fn session_picker(s: &mut App) -> bool {
    if !session_model(s) {
        return false;
    }
    let asked = asked(s);
    if let Some(asked) = &asked {
        let from = crate::dialog::SURFACE.to_owned();
        crate::dialog::choose_model::open_session(s, asked, from, &mut Tx::default());
    }
    asked.is_some()
}

/// The picker of [`session_picker`] after a change that nobody could tell the
/// end of, and that turned out not to have gone through.
fn session_refused(s: &mut App) {
    if session_picker(s) {
        let words = ModelWords {
            first: "This computer",
            inside: "this computer",
        };
        crate::dialog::choose_model::scene_note(s, words.still_old());
    }
}

/// The question before a session goes with its own folder, on the computer
/// the folder is on.
fn delete(s: &mut App) {
    ask(s, STUDIO, "flour");
}

/// The same for a session on another computer, whose folder can't be shown
/// here.
fn delete_elsewhere(s: &mut App) {
    ask(s, WORKSHOP, "walk");
}

/// The same for a session in a folder the person picked, which stays.
fn delete_picked(s: &mut App) {
    ask(s, STUDIO, "bread");
}

fn ask(s: &mut App, owner: &str, id: &str) {
    if !sample(s) {
        return;
    }
    scene::open(s, owner, id);
    if let Some(asked) = asked(s) {
        quick_delete::open(s, &asked, &mut Tx::default());
    }
}

/// The session the picture's window shows, and its visit.
fn asked(s: &App) -> Option<Asked> {
    area::visit(s, s.windows.first_id()).map(|visit| Asked::visit(visit.shown.clone(), visit.at()))
}
