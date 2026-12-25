//! The page after a save, without a window: the digest of the saved entry,
//! checked against the adapter's own recorded entries
//! (`fixtures/mcp-server-entry-v1`), the wait for the adapter, and what one
//! press sends and comes to. [`Window`] stands in for the window and the
//! runtime and writes down every request they would send. Replies are
//! recorded, or made from recorded ones; nothing is sent anywhere.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::super::super::dialog::Dialog;
use super::super::super::local::Adopts;
use super::super::super::picks::{Fact, Standing};
use super::super::advanced::Limits;
use super::super::entry::EnvValue;
use super::*;
use crate::panes::catalog::mcp;
use crate::panes::connections::tools::shared::Shared;
use crate::wire::Request;
use crate::wire::connections::add_mcp::{adopt_reply, server_digest};
use crate::wire::connections::decode_overview;
use crate::wire::mcp_adapter::{Access, decode_list};
use crate::wire::settings::decode_show;

const NAME: &str = "Notes";
const SLUG: &str = "notes";
const FOLDER: &str = "/Users/sam/Projects/notes";
/// The digest of [`reviewed`], worked out apart from this app's code.
const DIGEST: &str = "e0e9f2dd7a47d2ec1e33654b218c8d26ed5ab9eda9f0d86abc7483eaba7e9994";
const LIST: &[u8] = fixture_bytes!("connectors-local-mcp-v1/list.json");
const LIST_BEFORE: &[u8] = fixture_bytes!("connectors-local-mcp-v1/list-no-servers.json");

fn sample(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).expect("a pinned sample")
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The program the person saved, with the sandbox, the folders and the
/// working folder of the server `notes` in the adapter's recorded list.
fn reviewed() -> Entry {
    Entry {
        command: "npx".into(),
        args: vec!["-y".into(), "@acme/mcp-notes".into()],
        env: BTreeMap::from([
            ("MODE".into(), EnvValue::Plain("preview".into())),
            (
                "TOKEN".into(),
                EnvValue::Vault("apikey:mcp-env-notes:TOKEN".into()),
            ),
        ]),
        access: Access::FoldersInternet,
        folders: vec![FOLDER.into(), "/Users/sam/Projects/journal".into()],
        cwd: Some(FOLDER.into()),
        limits: Limits::default(),
    }
}

/// The least a program can be saved with.
fn bare() -> Entry {
    Entry {
        command: "notes".into(),
        args: Vec::new(),
        env: BTreeMap::new(),
        access: Access::Full,
        folders: Vec::new(),
        cwd: None,
        limits: Limits::default(),
    }
}

/// The adapter's settings with `entry` saved as the server `slug`, as
/// Subconscious answers them: in effect, each member the entry leaves out
/// has the default the adapter's recorded schema gives it, and `sources`
/// says so.
fn saved_as(slug: &str, entry: &Value) -> Value {
    fn mark(sources: &mut Value, at: String, value: &Value, from: &str) {
        match value.as_object() {
            Some(members) if !members.is_empty() && !members.contains_key("vault_ref") => {
                for (name, value) in members {
                    mark(sources, format!("{at}/{name}"), value, from);
                }
            }
            _ => sources[at] = json!(from),
        }
    }
    let schema = sample(fixture_bytes!(
        "config-settings-v1/schema-mcp-access.reply.json"
    ));
    let servers = &schema["schema"]["properties"]["servers"]["patternProperties"];
    let members = servers["^[a-z0-9-]{1,64}$"]["properties"]
        .as_object()
        .expect("the members of a server's entry");
    let (mut held, mut sources) = (json!({}), json!({}));
    for (member, rule) in members {
        let (value, from) = match (entry.get(member), rule.get("default")) {
            (Some(value), _) => (value, "user"),
            (None, Some(default)) => (default, "default"),
            (None, None) => continue,
        };
        held[member] = value.clone();
        mark(
            &mut sources,
            format!("/servers/{slug}/{member}"),
            value,
            from,
        );
    }
    json!({
        "base_generation": 13,
        "effective": { "servers": { slug: held } },
        "layers": [
            { "document": { "servers": {} }, "layer": "default" },
            { "document": { "servers": { slug: entry } }, "layer": "user" },
        ],
        "module_id": "mcp-stdio-adapter",
        "op": "config.show",
        "sources": sources,
        "stamped": true,
    })
}

fn show(body: &Value) -> Show {
    decode_show(&bytes(body)).unwrap()
}

fn saved(entry: &Entry) -> Show {
    show(&saved_as(SLUG, &entry.value()))
}

fn list(body: &[u8]) -> List {
    decode_list(body).unwrap()
}

/// The recorded list after `change` to its row of the server `notes`.
fn list_with(change: impl FnOnce(&mut Value)) -> List {
    let mut body = sample(LIST);
    let row = &mut body["rows"][1];
    assert_eq!(row["id"], "mcp:notes");
    change(row);
    list(&bytes(&body))
}

/// The recorded overview, with its installed server and its program not
/// installed named `installed` and `found`.
fn overview(installed: &str, found: &str) -> Overview {
    let mut body = sample(fixture_bytes!("connections-local-mcp-v1.2/overview.json"));
    body["connections"][0]["server"] = json!(installed);
    body["connections"][0]["plugin"] = json!(local::plugin(installed));
    body["connections"][1]["server"] = json!(found);
    body["connections"][1]["server_digest"] = json!(DIGEST);
    decode_overview(&bytes(&body)).unwrap()
}

fn fleet() -> Vec<Candidate> {
    picks::candidates(
        [("ada", "Ada"), ("bo", "Bo"), ("cy", "Cy")].map(|(id, name)| Fact {
            id,
            name,
            workspace: None,
            standing: Standing::Here { binding: 1 },
        }),
    )
}

/// What the client hands over for the recorded refusal `code`.
fn refusal(code: &str) -> Result<Vec<u8>, CallError> {
    let cases = sample(fixture_bytes!(
        "connections-local-mcp-v1.2/adopt-refusals.json"
    ));
    let body = &cases[code]["reply"]["body"];
    let mut error = ErrorBody::new(
        body["code"].as_str().unwrap(),
        body["message"].as_str().unwrap(),
    );
    error.detail = body.get("detail").cloned();
    Err(CallError::Module(error))
}

fn added() -> Result<Vec<u8>, CallError> {
    let cases = sample(fixture_bytes!("connections-local-mcp-v1.2/adopt.json"));
    Ok(bytes(&cases["no_picks"]["reply"]["body"]))
}

fn lost() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown(
        std::io::Error::other("the link went").into(),
    ))
}

/// One window with the page open, and the runtime behind every window: the
/// holds, the overview's clock, and the requests sent, in order.
struct Window {
    page: Install,
    saved: Instant,
    adopts: Adopts,
    clock: Shared,
    link: Option<u64>,
    sent: Vec<&'static str>,
    adds: Vec<Value>,
}

impl Window {
    /// The page as it opens, and the reads it sends.
    fn open() -> (Self, Reads) {
        let saved = Instant::now();
        let mut window = Self {
            page: Install::new(1, NAME, SLUG, reviewed(), saved),
            saved,
            adopts: Adopts::default(),
            clock: Shared::default(),
            link: Some(1),
            sent: Vec::new(),
            adds: Vec::new(),
        };
        let reads = window.page.reads();
        window.send(reads);
        (window, reads)
    }

    /// The same once both reads show the program loaded.
    fn loaded() -> Self {
        let (mut window, reads) = Self::open();
        window.load(reads);
        assert_eq!(window.page.shows(), Shows::Ready);
        window
    }

    fn send(&mut self, reads: Reads) {
        self.sent.extend(reads.settings.map(|_| "config.show"));
        self.sent.extend(reads.list.map(|_| "connectors.list"));
    }

    /// Answers `reads` with the saved entry and the recorded list.
    fn load(&mut self, reads: Reads) {
        if let Some(asked) = reads.settings {
            self.page
                .settings_answered(asked, Some(&saved(&reviewed())));
        }
        if let Some(asked) = reads.list {
            self.page.list_answered(asked, Some(&list(LIST)));
        }
    }

    fn approval(&self) -> Result<LocalApproval, Blocked> {
        let held = self.adopts.held(self.page.slug());
        self.page.approval(held, &fleet(), self.link)
    }

    /// Install server, as the window presses it once the gate let it through.
    /// None, with nothing sent, where it can't be pressed.
    fn press(&mut self) -> Option<u64> {
        let approval = self.approval().ok()?;
        let attempt = self.adopts.start(&approval.plan.server)?;
        self.page.pressed(attempt);
        let request: Request = approval.plan.request().unwrap();
        self.sent.push("connections.add_mcp");
        self.adds.push(sample(&request.2));
        Some(attempt)
    }

    /// The press `attempt` ended with `reply`, wherever its page is by now.
    fn answer(&mut self, attempt: u64, reply: Result<Vec<u8>, CallError>) -> After {
        self.adopts.ended(attempt);
        let after = self.page.report(attempt, &adopt_reply(reply));
        if matches!(after, After::ReadOverview | After::Settle) {
            self.sent.push("connections.overview");
        }
        after
    }

    /// The requests sent since the last call.
    fn sent(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.sent)
    }

    /// Does everything that sends something, a press apart, and says what
    /// was sent.
    fn all_but_a_press(&mut self) -> Vec<&'static str> {
        self.sent();
        self.link = Some(9);
        self.page.link_changed(self.saved);
        for ask in [Install::reads, Install::list_changed, Install::try_again] {
            let reads = ask(&mut self.page);
            self.send(reads);
            self.load(reads);
        }
        self.page.expire(self.saved + 10 * WAIT);
        self.sent()
    }
}

// The digest.

/// The formula is checked against every entry the adapter recorded with the
/// digest it gave.
#[test]
fn every_recorded_entry_gives_its_recorded_digest() {
    let replies = [
        fixture!("mcp-server-entry-v1/no-cwd.json"),
        fixture!("mcp-server-entry-v1/credential-ref.json"),
        fixture!("mcp-server-entry-v1/plain-value.json"),
    ]
    .map(|reply| sample(reply.as_bytes()));
    for reply in &replies {
        let digest = server_digest(&reply["entry"]).unwrap();
        assert_eq!(json!(digest), reply["server_digest"], "{}", reply["server"]);
        assert!(add_mcp::digest_ok(&digest));
    }
    // The adapter lists the same digests.
    let listed = sample(fixture_bytes!("mcp-server-entry-v1/server-list.json"));
    for row in listed["servers"].as_array().unwrap() {
        let reply = replies
            .iter()
            .find(|reply| reply["server"] == row["server"])
            .expect("a recorded entry for each listed server");
        assert_eq!(row["server_digest"], reply["server_digest"]);
    }
    // The first has no working folder, and empty `args` and `env`. An entry
    // that leaves the two out is the same program.
    assert_eq!(replies[0]["entry"].get("cwd"), None);
    assert_eq!(
        json!(server_digest(&json!({ "command": "mcp-example" }))),
        replies[0]["server_digest"]
    );
    assert_eq!(server_digest(&json!({ "args": [] })), None);
}

/// Only the program is in the digest: its sandbox and everything else in
/// the entry are not.
#[test]
fn entries_that_differ_only_in_their_sandbox_have_one_digest() {
    let entry = reviewed();
    let digest = |entry: &Entry| server_digest(&entry.value()).unwrap();
    assert_eq!(digest(&entry), DIGEST);
    let same = [
        Entry {
            access: Access::FoldersOffline,
            ..entry.clone()
        },
        Entry {
            access: Access::Full,
            ..entry.clone()
        },
        Entry {
            folders: vec!["/Users/sam/Projects".into()],
            ..entry.clone()
        },
    ];
    for other in &same {
        assert_ne!(other.value(), entry.value());
        assert_eq!(digest(other), DIGEST, "{other:?}");
    }
    // As the settings hold it in effect, with every default.
    let effective = saved_as(SLUG, &entry.value())["effective"]["servers"][SLUG].clone();
    assert_eq!(effective["deadline_ms"], 120_000);
    assert_eq!(server_digest(&effective).unwrap(), DIGEST);
    let others = [
        Entry {
            command: "npx2".into(),
            ..entry.clone()
        },
        Entry {
            args: vec!["-y @acme/mcp-notes".into()],
            ..entry.clone()
        },
        Entry {
            env: BTreeMap::new(),
            ..entry.clone()
        },
        Entry { cwd: None, ..entry },
    ];
    for other in &others {
        assert_ne!(digest(other), DIGEST, "{other:?}");
    }
}

// The settings read after the save.

#[test]
fn the_saved_entry_is_the_reviewed_one_with_nothing_but_defaults_added() {
    for entry in [
        reviewed(),
        bare(),
        Entry {
            access: Access::FoldersOffline,
            ..bare()
        },
    ] {
        let body = saved_as(SLUG, &entry.value());
        // Each default is there in effect, so the two are never equal.
        assert_ne!(body["effective"]["servers"][SLUG], entry.value());
        assert!(holds_reviewed(&show(&body), SLUG, &entry), "{entry:?}");
        assert!(!holds_reviewed(&show(&body), "other", &entry));
    }
}

/// One member that isn't as it was reviewed makes it another entry: a
/// changed one, one more that somebody wrote, and a default that isn't the
/// one the person saw.
#[test]
fn any_other_member_makes_it_another_entry() {
    let changes = [
        ("command", json!("other")),
        ("args", json!(["-y"])),
        ("env", json!({ "TOKEN": { "value": "preview" } })),
        ("access", json!("full")),
        ("folders", json!([FOLDER])),
        ("cwd", json!("/Users/sam")),
        ("disabled", json!(true)),
        ("disabled", json!(false)),
        ("deadline_ms", json!(1)),
    ];
    for (member, value) in changes {
        let mut entry = reviewed().value();
        entry[member] = value;
        let body = saved_as(SLUG, &entry);
        assert!(
            !holds_reviewed(&show(&body), SLUG, &reviewed()),
            "{member}: {}",
            entry[member]
        );
    }
    for (member, value) in [
        ("args", json!(["--all"])),
        ("folders", json!([FOLDER])),
        ("env", json!({ "MODE": { "value": "all" } })),
        ("disabled", json!(true)),
        ("cwd", json!(FOLDER)),
    ] {
        let mut body = saved_as(SLUG, &bare().value());
        body["effective"]["servers"][SLUG][member] = value;
        let as_default = holds_reviewed(&show(&body), SLUG, &bare());
        assert!(!as_default, "{member}");
    }
    // A member the entry lost, and no entry at all.
    let mut body = saved_as(SLUG, &reviewed().value());
    let held = body["effective"]["servers"][SLUG].as_object_mut().unwrap();
    held.shift_remove("cwd");
    assert!(!holds_reviewed(&show(&body), SLUG, &reviewed()));
}

/// The digest a press names is of the entry the settings hold. While they
/// hold another one, whatever the form held, nothing can be pressed.
#[test]
fn a_press_names_the_digest_of_the_entry_in_effect() {
    let window = Window::loaded();
    let approval = window.approval().unwrap();
    assert_eq!(approval.plan.server_digest, DIGEST);

    let (mut window, reads) = Window::open();
    window
        .page
        .list_answered(reads.list.unwrap(), Some(&list(LIST)));
    let another = Entry {
        args: vec!["-y".into(), "@acme/mcp-other".into()],
        ..reviewed()
    };
    let asked = reads.settings.unwrap();
    assert!(window.page.settings_answered(asked, Some(&saved(&another))));
    assert_eq!(window.page.shows(), Shows::Changed);
    assert_eq!(window.press(), None);
    assert!(window.all_but_a_press().is_empty(), "only Close is left");
    assert_eq!(window.page.shows(), Shows::Changed);
}

/// Settings of another module, a project or one layer say nothing of the
/// save, and neither do settings without the entry: the page never calls
/// that a changed program.
#[test]
fn settings_that_say_nothing_of_the_save_never_count_as_changed() {
    let body = saved_as(SLUG, &reviewed().value());
    for (member, value) in [
        ("module_id", "claustrum"),
        ("project_id", "a-project"),
        ("through", "user"),
    ] {
        let (mut window, reads) = Window::open();
        let mut body = body.clone();
        body[member] = json!(value);
        window
            .page
            .settings_answered(reads.settings.unwrap(), Some(&show(&body)));
        assert_eq!(window.page.shows(), Shows::NotLoaded, "{member}");
    }

    // They may not show the save yet: the next event reads them again too.
    let (mut window, reads) = Window::open();
    let before = show(&saved_as("other", &reviewed().value()));
    let asked = reads.settings.unwrap();
    assert!(!window.page.settings_answered(asked, Some(&before)));
    window
        .page
        .list_answered(reads.list.unwrap(), Some(&list(LIST)));
    assert_eq!(window.page.shows(), Shows::Waiting);
    let reads = window.page.list_changed();
    assert!(reads.settings.is_some() && reads.list.is_some());
    window.load(reads);
    assert_eq!(window.page.shows(), Shows::Ready);
    // From then on an event reads the list alone.
    assert_eq!(window.page.list_changed().settings, None);
}

// The wait.

#[test]
fn install_waits_with_reads_alone_until_the_list_holds_the_reviewed_program() {
    let (mut window, reads) = Window::open();
    assert_eq!(window.sent(), ["config.show", "connectors.list"]);
    let waits = |window: &mut Window| {
        assert_eq!(window.page.shows(), Shows::Waiting);
        assert_eq!(
            window.approval(),
            Err(Blocked::Page(Shows::Waiting)),
            "Install server is disabled"
        );
        assert_eq!(window.press(), None);
        assert_eq!(window.page.notice(), None);
    };
    assert_eq!(
        Shows::Waiting.words(),
        Some("Waiting for this computer to load the program\u{2026}")
    );
    waits(&mut window);
    let asked = reads.settings.unwrap();
    window
        .page
        .settings_answered(asked, Some(&saved(&reviewed())));
    waits(&mut window);

    // No row yet, one of another sandbox or other folders, two rows, and one
    // that can't be read. Each event of the watch reads the list again.
    let twice = {
        let mut body = sample(LIST);
        let row = body["rows"][1].clone();
        body["rows"].as_array_mut().unwrap().push(row);
        list(&bytes(&body))
    };
    let mut asked = reads.list.unwrap();
    for other in [
        list(LIST_BEFORE),
        list_with(|row| row["id"] = json!("mcp:notes-2")),
        list_with(|row| row["access"]["effective"] = json!("folders_offline")),
        list_with(|row| row["access"]["effective"] = json!("full")),
        list_with(|row| row["access"]["effective"] = json!("a sandbox from later")),
        list_with(|row| row["access"]["folders"] = json!([FOLDER])),
        list_with(|row| row["access"]["folders"] = json!([])),
        twice,
        list_with(|row| row["status"] = json!("ready")),
    ] {
        window.page.list_answered(asked, Some(&other));
        waits(&mut window);
        let reads = window.page.list_changed();
        window.send(reads);
        asked = reads.list.unwrap();
    }
    assert!(window.page.list_answered(asked, Some(&list(LIST))));
    assert_eq!(window.page.shows(), Shows::Ready);
    assert_eq!(Shows::Ready.words(), None);
    assert!(window.approval().is_ok());
    assert!(window.sent().iter().all(|sent| *sent == "connectors.list"));

    // A program that starts, stops or is refused is still the one reviewed.
    let asked = window.page.list_changed().list.unwrap();
    let refused = list_with(|row| row["status"] = json!({ "state": "refused" }));
    window.page.list_answered(asked, Some(&refused));
    assert_eq!(window.page.shows(), Shows::Ready);
    // One whose sandbox is another by now isn't.
    let asked = window.page.list_changed().list.unwrap();
    window.page.list_answered(
        asked,
        Some(&list_with(|row| row["access"]["effective"] = json!("full"))),
    );
    waits(&mut window);
}

/// Where the program has no sandbox, the adapter's row has no folders.
#[test]
fn a_program_without_a_sandbox_is_loaded_too() {
    let entry = Entry {
        access: Access::Full,
        ..reviewed()
    };
    let mut page = Install::new(1, NAME, SLUG, entry.clone(), Instant::now());
    let reads = page.reads();
    page.settings_answered(reads.settings.unwrap(), Some(&saved(&entry)));
    let row = list_with(|row| row["access"] = json!({ "effective": "full", "folders": [] }));
    page.list_answered(reads.list.unwrap(), Some(&row));
    assert_eq!(page.shows(), Shows::Ready);
}

/// Only the newest read counts, and none of another opening.
#[test]
fn an_older_answer_never_loads_the_program() {
    let (mut window, reads) = Window::open();
    let asked = reads.settings.unwrap();
    window
        .page
        .settings_answered(asked, Some(&saved(&reviewed())));
    let newer = window.page.list_changed().list.unwrap();
    let older = reads.list.unwrap();
    assert!(!window.page.list_answered(older, Some(&list(LIST))));
    assert!(!window.page.list_answered(older, None));
    assert_eq!(window.page.shows(), Shows::Waiting);
    window.page.list_answered(newer, Some(&list(LIST_BEFORE)));
    assert_eq!(window.page.shows(), Shows::Waiting);

    let (mut other, others) = Window::open();
    assert!(!other.page.list_answered(newer, None));
    assert!(!other.page.settings_answered(asked, None));
    assert_eq!(other.page.shows(), Shows::Waiting);
    other.load(others);
    assert_eq!(other.page.shows(), Shows::Ready);
}

#[test]
fn thirty_seconds_after_the_save_only_try_again_reads() {
    let (mut window, reads) = Window::open();
    let asked = reads.settings.unwrap();
    window
        .page
        .settings_answered(asked, Some(&saved(&reviewed())));
    window
        .page
        .list_answered(reads.list.unwrap(), Some(&list(LIST_BEFORE)));
    let end = window.saved + Duration::from_secs(30);
    assert_eq!(window.page.deadline(), Some(end));
    assert!(!window.page.expire(end - Duration::from_millis(1)));
    assert_eq!(window.page.shows(), Shows::Waiting);
    assert!(window.page.expire(end));
    assert_eq!(window.page.shows(), Shows::NotLoaded);
    assert_eq!(
        Shows::NotLoaded.words(),
        Some(
            "The program is saved, but this computer hasn\u{2019}t loaded it yet, so it isn\u{2019}t installed."
        )
    );
    assert_eq!(window.press(), None);
    window.sent();
    assert_eq!(window.page.deadline(), None);
    assert_eq!(window.page.list_changed(), Reads::default());
    assert_eq!(window.page.reads(), Reads::default());

    // Try again reads the list once, and its answer decides.
    for (answer, shows) in [
        (Some(list(LIST_BEFORE)), Shows::NotLoaded),
        (None, Shows::NotLoaded),
        (Some(list(LIST)), Shows::Ready),
    ] {
        let reads = window.page.try_again();
        window.send(reads);
        assert_eq!(window.sent(), ["connectors.list"]);
        assert_eq!(window.page.shows(), Shows::Waiting);
        assert_eq!(window.page.try_again(), Reads::default());
        assert!(
            window
                .page
                .list_answered(reads.list.unwrap(), answer.as_ref())
        );
        assert_eq!(window.page.shows(), shows);
    }
    assert_eq!(window.page.try_again(), Reads::default());
    assert!(window.press().is_some());
    assert_eq!(window.sent(), ["connections.add_mcp"]);

    // A page that is ready stays so.
    let mut window = Window::loaded();
    assert_eq!(window.page.deadline(), None);
    assert!(!window.page.expire(window.saved + 2 * WAIT));
    assert_eq!(window.page.shows(), Shows::Ready);
}

#[test]
fn a_failed_read_ends_the_wait_at_once_and_try_again_reads_what_is_missing() {
    let (mut window, reads) = Window::open();
    assert!(window.page.list_answered(reads.list.unwrap(), None));
    assert_eq!(window.page.shows(), Shows::NotLoaded);
    // The other read's answer still counts, so only the list is read again.
    let asked = reads.settings.unwrap();
    assert!(
        !window
            .page
            .settings_answered(asked, Some(&saved(&reviewed())))
    );
    assert_eq!(window.page.shows(), Shows::NotLoaded);
    let reads = window.page.try_again();
    assert_eq!(reads.settings, None);
    window.load(reads);
    assert_eq!(window.page.shows(), Shows::Ready);

    let (mut window, reads) = Window::open();
    window
        .page
        .list_answered(reads.list.unwrap(), Some(&list(LIST)));
    assert!(window.page.settings_answered(reads.settings.unwrap(), None));
    assert_eq!(window.page.shows(), Shows::NotLoaded);
    // Settings that don't hold the program after Try again end it too.
    let reads = window.page.try_again();
    window
        .page
        .list_answered(reads.list.unwrap(), Some(&list(LIST)));
    let without = show(&saved_as("other", &reviewed().value()));
    assert!(
        window
            .page
            .settings_answered(reads.settings.unwrap(), Some(&without))
    );
    assert_eq!(window.page.shows(), Shows::NotLoaded);
    let reads = window.page.try_again();
    assert!(reads.settings.is_some());
    window.load(reads);
    assert_eq!(window.page.shows(), Shows::Ready);
}

// The press.

/// The add names what was typed and what the settings hold, once. Neither a
/// slug as the name nor a row in the overview is asked for.
#[test]
fn one_press_sends_one_install_with_no_picks_or_with_two() {
    for picks in [&[][..], &["cy", "ada"]] {
        let mut window = Window::loaded();
        assert!(!add_mcp::slug_ok(window.page.name()));
        window.sent();
        for id in picks {
            assert!(window.page.toggle_pick(id, &fleet()));
        }
        let attempt = window.press().unwrap();
        assert_eq!(window.sent(), ["connections.add_mcp"]);
        let expected: &[&str] = if picks.is_empty() {
            &[]
        } else {
            &["ada", "cy"]
        };
        assert_eq!(window.adds[0]["method"], "connections.add_mcp");
        assert_eq!(
            window.adds[0]["params"],
            json!({
                "name": "Notes",
                "picks": expected,
                "server": "notes",
                "server_digest": DIGEST,
            })
        );
        // Out, it can't be pressed again, from here or anywhere else.
        assert_eq!(window.page.shows(), Shows::Pressed);
        assert_eq!(window.approval(), Err(Blocked::Page(Shows::Pressed)));
        assert_eq!(window.press(), None);
        assert_eq!(window.answer(attempt, added()), After::Close);
        assert_eq!(window.press(), None);
        assert!(window.all_but_a_press().is_empty());
        assert_eq!(window.adds.len(), 1);
    }
}

#[test]
fn a_press_approves_exactly_the_plan_the_page_shows() {
    let mut window = Window::loaded();
    let approval = window.approval().unwrap();
    assert_eq!(approval.opening, 1);
    assert_eq!(approval.operation, local::operation(&approval.plan));
    assert_eq!(window.page.asks(), local::NO_PICKS);
    let revision = window.page.revision();
    window.page.toggle_pick("bo", &fleet());
    assert_eq!(window.page.asks(), local::WITH_PICKS);
    assert_ne!(window.page.revision(), revision);
    assert_ne!(window.approval().unwrap().operation, approval.operation);
    assert!(!window.page.toggle_pick("dee", &fleet()));

    // A pick that changed or left since, no link and a hold stop it.
    let held = window.page.approval(true, &fleet(), Some(1));
    assert_eq!(held, Err(Blocked::Held));
    let gone = window.page.approval(false, &fleet()[..1], Some(1));
    assert_eq!(gone, Err(Blocked::Picks(vec!["bo".into()])));
    let unlinked = window.page.approval(false, &fleet(), None);
    assert_eq!(unlinked, Err(Blocked::NoLink));
    window.page.toggle_pick("bo", &fleet());
    assert_eq!(window.approval().unwrap().plan, approval.plan);
}

/// The two refusals that say the program can't be reached yet: nothing goes
/// again by itself, and a fresh press needs a row read after the refusal.
#[test]
fn a_program_not_reached_yet_is_read_again_and_pressed_again_by_the_person() {
    for code in ["server_not_configured", "adapter_unavailable"] {
        let mut window = Window::loaded();
        for round in 1..=2 {
            window.sent();
            let attempt = window.press().unwrap();
            assert_eq!(window.answer(attempt, refusal(code)), After::Nothing);
            assert_eq!(window.page.shows(), Shows::NotLoaded, "{code}");
            assert_eq!(window.page.shows().words(), Some(NOT_LOADED));
            assert_eq!(window.page.notice(), None);
            assert_eq!(window.press(), None, "{code}");
            assert_eq!(window.page.list_changed(), Reads::default());
            assert_eq!(window.sent(), ["connections.add_mcp"], "{code}");

            let reads = window.page.try_again();
            window.send(reads);
            assert_eq!(window.sent(), ["connectors.list"], "{code}");
            assert_eq!(window.press(), None, "the row was read before");
            window.load(reads);
            assert_eq!(window.page.shows(), Shows::Ready);
            assert_eq!(window.adds.len(), round, "{code}");
        }
        assert!(window.press().is_some());
        assert_eq!(window.adds[0], window.adds[2]);
    }
}

#[test]
fn a_changed_program_leaves_only_close() {
    let mut window = Window::loaded();
    window.sent();
    let attempt = window.press().unwrap();
    assert_eq!(
        window.answer(attempt, refusal("server_changed")),
        After::Nothing
    );
    assert_eq!(window.page.shows(), Shows::Changed);
    assert_eq!(
        window.page.shows().words(),
        Some(
            "The program\u{2019}s settings changed after you saved them, so it isn\u{2019}t installed. Close this and install it from the list."
        )
    );
    assert_eq!(window.page.closing(), None, "it says so itself");
    assert_eq!(window.press(), None);
    assert_eq!(window.page.try_again(), Reads::default());
    assert_eq!(window.page.reads(), Reads::default());
    assert_eq!(window.sent(), ["connections.add_mcp"]);
    assert!(window.all_but_a_press().is_empty());
    assert_eq!(window.page.shows(), Shows::Changed);
}

/// What the page says of every refusal: its own words where the ones for a
/// program the Catalog lists would be untrue here.
#[test]
fn no_refusal_says_what_is_untrue_of_a_program_just_saved() {
    let cases = sample(fixture_bytes!(
        "connections-local-mcp-v1.2/adopt-refusals.json"
    ));
    for code in cases.as_object().unwrap().keys() {
        let mut window = Window::loaded();
        let attempt = window.press().unwrap();
        window.answer(attempt, refusal(code));
        let said = match window.page.notice() {
            Some(Notice::Refused { refusal, key_saved }) => {
                assert!(!key_saved);
                refused(refusal)
            }
            Some(other) => panic!("{code}: {other:?}"),
            None => window.page.shows().words(),
        };
        let expected = match code.as_str() {
            "server_not_configured" | "adapter_unavailable" => Some(NOT_LOADED),
            "server_changed" => Some(CHANGED),
            "server_already_added" => Some(local::ALREADY_INSTALLED),
            "server_name_in_use" => Some(local::NAME_IN_USE),
            // The dialog has the words for these, whatever is installed.
            _ => None,
        };
        assert_eq!(said, expected, "{code}");
        assert_eq!(window.adds.len(), 1);
    }
    for (refusal, words) in [
        (Refusal::ServerNotConfigured, NOT_LOADED),
        (Refusal::AdapterUnavailable, NOT_LOADED),
        (Refusal::ServerChanged, CHANGED),
    ] {
        assert_eq!(refused(&refusal), Some(words));
    }
    assert_eq!(refused(&Refusal::TooOld), None);
    assert_eq!(refused(&Refusal::Declined), None);
}

/// After a declined check, a fleet that lost a pick, or a request that never
/// left, the person can press again.
#[test]
fn a_press_that_installed_nothing_can_be_made_again() {
    let mut window = Window::loaded();
    window.page.toggle_pick("ada", &fleet());
    let attempt = window.press().unwrap();
    window.answer(attempt, Ok(bytes(&json!({ "outcome": "declined" }))));
    assert_eq!(
        window.page.notice(),
        Some(&Notice::Refused {
            refusal: Refusal::Declined,
            key_saved: false
        })
    );
    assert_eq!(window.page.picks().len(), 1, "everything is kept");

    let attempt = window.press().unwrap();
    assert_eq!(window.page.notice(), None);
    let unknown = ErrorBody::new("unknown_agent", "no such agent");
    window.answer(attempt, Err(CallError::Module(unknown)));
    assert_eq!(window.approval(), Err(Blocked::ReviewPicks));
    window.page.toggle_pick("bo", &fleet());

    let attempt = window.press().unwrap();
    // One of the errors that prove the request never left.
    let unsent = CallError::DaemonTooOld {
        daemon_ver: "0.1.0".into(),
    };
    window.answer(attempt, Err(unsent));
    assert!(matches!(
        window.page.notice(),
        Some(Notice::NotSent {
            key_saved: false,
            ..
        })
    ));
    assert!(window.approval().is_ok());
    assert_eq!(window.adds.len(), 3, "one for each press");
}

// An unknown outcome.

#[test]
fn a_lost_answer_is_settled_by_one_overview_read_and_no_second_install() {
    for (listed, notice, shows) in [
        (true, Notice::InList, Shows::Installed),
        (false, Notice::MaybeNotAdded, Shows::Ready),
    ] {
        let mut window = Window::loaded();
        window.sent();
        let early = window.clock.overview_sent();
        let attempt = window.press().unwrap();
        assert_eq!(window.answer(attempt, lost()), After::Settle);
        let sent = window.clock.overview_sent();
        window.page.settle_sent(sent);
        assert_eq!(window.page.notice(), Some(&Notice::Uncertain));
        assert_eq!(window.page.shows(), Shows::Pressed);
        assert_eq!(window.press(), None);
        // A read sent before the settling one can't say it isn't there.
        let without = overview("acme-files", "acme-notes");
        assert!(!window.page.overview_answered(early, Some(&without)));
        assert!(!window.page.overview_answered(early, None));

        let answer = if listed {
            overview(SLUG, "acme-notes")
        } else {
            overview("acme-files", SLUG)
        };
        assert!(window.page.overview_answered(sent, Some(&answer)));
        assert_eq!(window.page.notice(), Some(&notice));
        assert_eq!(window.page.shows(), shows);
        assert_eq!(window.page.closing(), None, "nobody knows it isn't there");
        assert_eq!(
            window.sent(),
            ["connections.add_mcp", "connections.overview"]
        );
        // Only where it isn't listed can the person press once more.
        assert_eq!(window.press().is_some(), !listed);
    }

    // A read that can't go, or fails, settles nothing: the person may press.
    for sends in [false, true] {
        let mut window = Window::loaded();
        let attempt = window.press().unwrap();
        window.answer(attempt, lost());
        if sends {
            let sent = window.clock.overview_sent();
            window.page.settle_sent(sent);
            assert!(window.page.overview_answered(sent, None));
        } else {
            window.page.settle_unsent();
        }
        assert_eq!(window.page.notice(), Some(&Notice::MaybeNotAdded));
        assert!(window.approval().is_ok());
        assert_eq!(window.adds.len(), 1);
    }
}

#[test]
fn a_program_service_connections_has_already_is_not_installed_again() {
    let mut window = Window::loaded();
    let attempt = window.press().unwrap();
    assert_eq!(
        window.answer(attempt, refusal("server_already_added")),
        After::ReadOverview
    );
    assert_eq!(window.page.shows(), Shows::Installed);
    assert_eq!(window.press(), None);

    // Another window installed it from the Catalog's list.
    let mut window = Window::loaded();
    let sent = window.clock.overview_sent();
    let others = overview("acme-files", SLUG);
    assert!(!window.page.overview_answered(sent, Some(&others)));
    assert!(window.approval().is_ok());
    let installed = overview(SLUG, "acme-notes");
    assert!(window.page.overview_answered(sent, Some(&installed)));
    assert_eq!(window.page.shows(), Shows::Installed);
    assert_eq!(window.press(), None);
}

// The link, the window and closing.

/// Reads and answers of an old link count for nothing, and a press lost with
/// it is an unknown outcome like any other.
#[test]
fn a_link_change_reads_again_and_sends_no_install() {
    let mut window = Window::loaded();
    let old = window.page.list_changed();
    window.sent();
    let revision = window.page.revision();
    let changed_at = window.saved + 5 * WAIT;
    window.link = Some(2);
    window.page.link_changed(changed_at);
    assert_ne!(window.page.revision(), revision);
    assert_eq!(window.page.shows(), Shows::Waiting);
    assert!(
        !window
            .page
            .list_answered(old.list.unwrap(), Some(&list(LIST)))
    );
    assert_eq!(window.press(), None);
    // A program that was loaded gets the whole wait again.
    assert_eq!(window.page.deadline(), Some(changed_at + WAIT));
    let reads = window.page.reads();
    window.send(reads);
    assert_eq!(window.sent(), ["config.show", "connectors.list"]);
    window.load(reads);

    let attempt = window.press().unwrap();
    window.page.link_changed(changed_at);
    assert_eq!(window.page.shows(), Shows::Pressed, "it is still out");
    assert_eq!(window.answer(attempt, lost()), After::Settle);
    window.page.link_changed(changed_at);
    assert_eq!(window.page.notice(), Some(&Notice::MaybeNotAdded));
    assert_eq!(
        window.all_but_a_press(),
        ["config.show", "connectors.list", "connectors.list"],
        "reads alone"
    );
    assert_eq!(window.adds.len(), 1);

    // One that wasn't keeps what is left of the wait after the save, and
    // Try again's lost reads end theirs.
    let (mut window, _) = Window::open();
    window.page.link_changed(window.saved + WAIT / 2);
    assert_eq!(window.page.deadline(), Some(window.saved + WAIT));
    window.page.expire(window.saved + WAIT);
    let _ = window.page.try_again();
    window.page.link_changed(window.saved + 2 * WAIT);
    assert_eq!(window.page.shows(), Shows::NotLoaded);
}

/// Closed or moved while its install is out, the opening sends nothing more.
/// Its request keeps the hold everywhere until it ends, and its answer
/// changes nothing in another opening.
#[test]
fn a_request_already_out_keeps_its_hold_and_its_answer_changes_no_other_opening() {
    for reply in [added(), refusal("server_changed"), lost()] {
        let mut window = Window::loaded();
        window.page.toggle_pick("ada", &fleet());
        window.page.toggle_pick("bo", &fleet());
        let attempt = window.press().unwrap();
        let moved = window.page.moved(2, window.saved);
        let closed = std::mem::replace(&mut window.page, moved);
        assert_eq!(closed.opening(), 1);
        drop(closed);

        assert_eq!(window.page.opening(), 2);
        assert_eq!(window.page.name(), NAME);
        assert_eq!(picks::ids(window.page.picks()), ["ada", "bo"]);
        assert_eq!(window.page.shows(), Shows::Waiting, "it reads for itself");
        let reads = window.page.reads();
        window.load(reads);
        assert_eq!(window.approval(), Err(Blocked::Held));
        assert_eq!(window.press(), None);

        let before = (window.page.revision(), window.page.shows());
        assert_eq!(window.answer(attempt, reply), After::Nothing);
        assert_eq!((window.page.revision(), window.page.shows()), before);
        assert_eq!(window.page.notice(), None);
        assert_eq!(window.adds.len(), 1);
        assert!(window.approval().is_ok(), "the hold ended with it");
    }

    // An opening that can't be pressed any more stays so when it moves.
    let mut window = Window::loaded();
    let attempt = window.press().unwrap();
    window.answer(attempt, refusal("server_changed"));
    let moved = window.page.moved(2, window.saved);
    assert_eq!(moved.shows(), Shows::Changed);
}

/// Closing leaves the program in the settings, and the page says so. The app
/// lists nothing by itself: the program shows as not installed once an
/// overview lists it, and the Catalog's own install then sends once.
#[test]
fn a_closed_page_leaves_the_program_to_be_installed_from_the_list() {
    let (window, _) = Window::open();
    let words = "The program is saved. You can install it later from the list.";
    assert_eq!(window.page.closing(), Some(words));
    let mut window = Window::loaded();
    assert_eq!(window.page.closing(), Some(words));
    let attempt = window.press().unwrap();
    assert_eq!(window.page.closing(), None, "it may be installed by then");
    window.answer(attempt, refusal("adapter_unavailable"));
    assert_eq!(window.page.closing(), Some(words));

    let Window {
        page, mut adopts, ..
    } = window;
    drop(page);
    let stale = overview("acme-files", "acme-notes");
    assert_eq!(local::listed(&stale, SLUG), None);
    // The Catalog's rows are the overview's own, all of them for no search.
    assert_eq!(local::matching(&stale, "").len(), stale.not_added.len());
    let refreshed = overview("acme-files", SLUG);
    let row = local::listed(&refreshed, SLUG).expect("a row of its own");
    assert_eq!(mcp::NOT_INSTALLED, "Not installed");
    assert_eq!(local::matching(&refreshed, SLUG), [row]);

    // That install names the row's slug, and asks nothing of this page.
    let mut dialog = Dialog::local(row);
    let approval = dialog.local_approval(false, &fleet(), Some(1)).unwrap();
    assert_eq!(approval.plan.name, SLUG);
    assert_eq!(approval.plan.server_digest, DIGEST);
    let attempt = adopts.start(SLUG).unwrap();
    dialog.local_pressed(&approval, attempt);
    assert_eq!(adopts.start(SLUG), None);
    adopts.ended(attempt);
    let refused = adopt_reply(refusal("adapter_unavailable"));
    assert_eq!(dialog.local_report(attempt, &refused), After::Nothing);
    let Some(Notice::Refused { refusal, .. }) = dialog.notice() else {
        panic!("{:?}", dialog.notice());
    };
    assert_eq!(local::refused(refusal), Some(local::UNAVAILABLE));
}
