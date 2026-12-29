//! Pictures of Install MCP server… over the Catalog: the page a server is set
//! up on in each of its states, and the pages after it. Each opens the
//! dialog in the scene's window as the person would leave it, from sample
//! data only; nothing is sent from a picture. A picture has no daemon link,
//! so the picks' Install server is drawn as it stands once a link is there.

use alfonso_core::panes::catalog::add_server::dialog::{Dialog as Core, Method};
use alfonso_core::panes::catalog::add_server::picks::Candidate;
use alfonso_core::panes::catalog::add_server::reserve::{Reservations, Step};
use alfonso_core::panes::catalog::add_server::stdio::advanced::Defaults;
use alfonso_core::panes::connections::tools::shared::Stamp;
use alfonso_core::wire::connections::{Connection, Health, Origin, Overview};
use rune::TextEdit;

use super::Opened;
use super::server_scenes::SCENES as SERVERS;
use super::stdio::scenes::SCENES as PROGRAMS;
use crate::dialog::Dialog;
use crate::state::App;

/// The address the sample scenes use.
const URL: &str = "https://demo.example/mcp";
/// The name they give it.
const NAME: &str = "Demo service";
/// The Alfonsos the picks picture picks.
const PICKED: [&str; 2] = ["Clio", "Alma"];

/// Every picture of the dialog: these, those of the stdio pages, and those of
/// an installed program's side and the change of its sandbox.
pub(crate) const SCENES: &[crate::Scene] = &{
    const BEFORE: usize = HTTP.len() + PROGRAMS.len();
    let mut all = [HTTP[0]; BEFORE + SERVERS.len()];
    let mut at = 0;
    while at < all.len() {
        all[at] = if at < HTTP.len() {
            HTTP[at]
        } else if at < BEFORE {
            PROGRAMS[at - HTTP.len()]
        } else {
            SERVERS[at - BEFORE]
        };
        at += 1;
    }
    all
};

pub(super) const HTTP: &[crate::Scene] = &[
    ("add-server-paste-several", |s| {
        let mut opened = Opened::new(true, Defaults::default());
        opened.stdio = super::stdio::scenes::empty();
        paste(&mut opened, SEVERAL);
        show(s, opened);
    }),
    ("add-server-paste-unreadable", |s| {
        let mut opened = Opened::new(true, Defaults::default());
        opened.stdio = super::stdio::scenes::empty();
        paste(&mut opened, "{\"servers\": [\"npx -y notes-index\"]}");
        show(s, opened);
    }),
    ("add-server-paste-filled", |s| {
        let mut opened = Opened::new(true, Defaults::default());
        opened.stdio = super::stdio::scenes::empty();
        paste(
            &mut opened,
            "NOTES_TOKEN=example-1234 npx -y @acme/notes-index --local",
        );
        show(s, opened);
    }),
    ("add-server-http", |s| show(s, http())),
    ("add-server-http-filled", |s| show(s, form(Method::Browser))),
    ("add-server-key", |s| show(s, form(Method::Key))),
    ("add-server-anon", |s| show(s, form(Method::Anonymous))),
    ("add-server-http-errors", |s| {
        let mut opened = form(Method::Key);
        type_url(&mut opened, "http://demo.example/mcp");
        opened.key = TextEdit::default().secure();
        opened.core.key_edited(false);
        opened.seen.tried = true;
        show(s, opened);
    }),
    ("add-server-picks", picks),
    ("add-server-signin", sign_in),
    ("add-server-long", long),
];

/// A configuration naming a program, a server with its key and one that can't
/// be installed.
const SEVERAL: &str = r#"{"mcpServers": {
  "Project files": {"command": "npx", "args": ["-y", "server-filesystem"]},
  "Demo service": {"url": "https://demo.example/mcp", "headers": {"X-API-Key": "example-key"}},
  "Notes": {"url": "https://notes.example/team-b", "type": "sse"}
}}"#;

/// The Catalog behind the sample scenes: its plugins, one picked.
fn background(s: &mut App) {
    let (_, catalog) = crate::panes::catalog::connection_scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "catalog-ok")
        .expect("the Catalog's picture");
    catalog(s);
}

fn show(s: &mut App, opened: Opened) {
    background(s);
    let window = s.windows.first_id();
    s.place_dialog(window, Dialog::AddServer(Box::new(opened)));
}

/// HTTP picked, with nothing filled in.
fn http() -> Opened {
    let mut opened = Opened::new(true, Defaults::default());
    opened.stdio.set_shown(false);
    opened
}

/// The page for a server at an address with the pictures' address, connecting
/// by `method`.
fn form(method: Method) -> Opened {
    let mut opened = http();
    type_url(&mut opened, URL);
    opened.core.choose_method(method);
    if method == Method::Key {
        opened.header = TextEdit::new("X-API-Key");
        opened.core.edit_header("X-API-Key");
        // A made-up key, drawn as dots.
        opened.key = TextEdit::new("example-1234").secure();
        opened.core.key_edited(true);
    }
    opened
}

fn type_url(opened: &mut Opened, url: &str) {
    opened.url = TextEdit::new(url);
    opened.core.edit_url(url);
    opened.core.name_from_url();
    opened.name = TextEdit::new(opened.core.name());
}

/// `text` pasted to fill the page in from.
fn paste(opened: &mut Opened, text: &str) {
    if let Some(chosen) = opened.import.paste(text.to_owned().into()) {
        opened.fill(chosen);
    }
}

/// The review with the pictures' name, and two Alfonsos picked.
fn review(s: &App, method: Method, name: &str, url: &str) -> Opened {
    let mut opened = http();
    type_url(&mut opened, url);
    opened.core.choose_method(method);
    opened.core.continue_to_review();
    opened.name = TextEdit::new(name);
    opened.core.edit_name(name);
    let candidates = super::offered(s, &opened);
    for picked in PICKED {
        if let Some(candidate) = candidates.iter().find(|one| one.name == picked) {
            opened.core.toggle_pick(&candidate.id.clone(), &candidates);
        }
    }
    opened
}

fn picks(s: &mut App) {
    background(s);
    let opened = review(s, Method::Browser, NAME, URL);
    let window = s.windows.first_id();
    s.place_dialog(window, Dialog::AddServer(Box::new(opened)));
}

/// Long words wherever a name or an address goes.
fn long(s: &mut App) {
    background(s);
    let url = "https://a-server-with-a-rather-long-host-name.example-company-domain.test/team/very/long/path/to/its/mcp?workspace=engineering-and-design";
    let opened = review(
        s,
        Method::Browser,
        "A server name that runs on past the edge of the field",
        url,
    );
    let window = s.windows.first_id();
    s.place_dialog(window, Dialog::AddServer(Box::new(opened)));
}

/// Sign in to ‹name› once the overview lists the added server waiting for
/// its sign-in, and the vault offers one.
fn sign_in(s: &mut App) {
    background(s);
    let mut opened = review(s, Method::Browser, NAME, URL);
    let candidates = super::offered(s, &opened);
    added(&mut opened.core, &candidates);
    if let Some(need) = opened.sign_in_need() {
        // The Catalog's own sign-in stays in the list beside it.
        let linear = crate::panes::sign_ins::scenes::outside::account(
            "oauth:linear",
            "Linear",
            "ada@example.com",
        );
        crate::panes::sign_ins::connect_samples::added_server_row(s, &need, vec![linear]);
    }
    let window = s.windows.first_id();
    s.place_dialog(window, Dialog::AddServer(Box::new(opened)));
}

/// Takes `core` through a browser add that Service Connections answered,
/// and an overview read since that lists the server waiting for its
/// sign-in.
fn added(core: &mut Core, candidates: &[Candidate]) {
    const ID: &str = "plugin-added__demo";
    let link = 1;
    let mut reservations = Reservations::default();
    let Ok(approval) = core.approval(None, candidates, Some(link)) else {
        return;
    };
    let Ok((attempt, _)) = reservations.start(&approval, None) else {
        return;
    };
    core.pressed(&approval, attempt, link);
    let body = serde_json::json!({ "connection_id": ID, "state": "auth_required" });
    let reply = serde_json::to_vec(&body).expect("an answer encodes");
    for step in reservations.added(attempt, Ok(reply)) {
        if let Step::Report(report) = step {
            core.report(&report);
        }
    }
    let sent = Stamp::default();
    core.overview_sent(attempt, sent);
    let overview = Overview {
        connections_complete: true,
        digest: "picture".into(),
        connections: vec![Connection {
            connection_id: ID.into(),
            name: Some(NAME.into()),
            account: None,
            credential: None,
            plugin: None,
            url: Some(URL.into()),
            origin: Some(Origin::Added),
            kind: None,
            server_digest: None,
            server: None,
            command: None,
            args: Vec::new(),
            enabled_for: None,
            tools: None,
            start_error: None,
            purpose: None,
            env_var: None,
            missing_scopes: Vec::new(),
            missing_access: Vec::new(),
            ask_for_access: None,
            needs_access: None,
            change: None,
            problem: None,
            state: Health::AuthRequired,
        }],
        not_added: Vec::new(),
        bots: Vec::new(),
        search: Vec::new(),
    };
    core.overview_answered(sent, Some(&overview));
}
