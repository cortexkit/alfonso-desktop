//! The stdio form without a window: names and slugs, programs and paths, the
//! entry each filled-in form comes to, checked against the adapter's own
//! settings schema, and the sandboxes a computer offers.

use serde_json::{Value, json};

use super::super::local::{self, NAME_IN_USE};
use super::choices::{self, Offered, Sandbox};
use super::entry::{self, Entry, EnvValue};
use super::form::{self, Blocked, Checked, Form};
use super::{Latest, Reading};
use crate::panes::connections::tools::shared::Shared;
use crate::wire::connections::{Overview, decode_overview};
use crate::wire::mcp_adapter::stand_ins::{choice, with_choices};
use crate::wire::mcp_adapter::{Access, List, decode_change, decode_list};
use crate::wire::settings::{Edit, EditAction, Show, decode_show};

use Access::{FoldersInternet, FoldersOffline, Full};

const NOTES: &str = "/home/ada/Notes";
const GENERATION: u64 = 12;

/// The adapter's settings holding `servers`.
fn show(servers: &Value) -> Show {
    show_layers(servers, servers)
}

/// The same, with the person's own layer holding `own`.
fn show_layers(effective: &Value, own: &Value) -> Show {
    let body = json!({
        "base_generation": GENERATION,
        "effective": { "servers": effective },
        "layers": [
            { "document": { "servers": {} }, "layer": "default" },
            { "document": { "servers": own }, "layer": "user" },
        ],
        "module_id": "mcp-stdio-adapter",
        "op": "config.show",
        "sources": {},
        "stamped": true,
    });
    decode_show(&serde_json::to_vec(&body).unwrap()).unwrap()
}

fn recorded_overview() -> Value {
    serde_json::from_slice(fixture_bytes!("connections-local-mcp-v1.2/overview.json")).unwrap()
}

fn overview() -> Overview {
    decode_overview(&serde_json::to_vec(&recorded_overview()).unwrap()).unwrap()
}

fn list(body: &[u8]) -> List {
    decode_list(body).unwrap()
}

/// Every sandbox offered, as recorded.
fn all() -> List {
    list(fixture_bytes!("connectors-local-mcp-v1/list.json"))
}

/// A computer that offers no sandbox, as recorded.
fn no_sandbox() -> List {
    list(fixture_bytes!("connectors-local-mcp-v1/list-windows.json"))
}

/// A list offering each limited sandbox, or not for the reason given.
fn offering(internet: Option<Option<&str>>, offline: Option<Option<&str>>) -> List {
    list(&with_choices(Some(json!([
        choice("folders_internet", internet),
        choice("folders_offline", offline),
        choice("full", None),
    ]))))
}

fn read_choices(form: &mut Form, list: &List) {
    let asked = form.ask_choices();
    form.choices_answered(asked, Some(list));
}

/// A form with every read answered: no servers in the settings, the recorded
/// overview, and the sandboxes of `offered`.
fn form_on(offered: &List) -> Form {
    let mut form = Form::default();
    let asked = form.ask_settings();
    form.settings_answered(asked, Some(&show(&json!({}))));
    let sent = Shared::default().overview_sent();
    form.overview_sent(sent);
    form.overview_answered(sent, Some(&overview()));
    read_choices(&mut form, offered);
    form
}

/// The same, with a name and a program that may be reviewed.
fn filled_on(offered: &List) -> Form {
    let mut form = form_on(offered);
    form.edit_name("Notes index");
    form.edit_program("notes-index");
    form
}

fn filled() -> Form {
    filled_on(&all())
}

fn type_args(form: &mut Form, args: &[String]) {
    for (index, arg) in args.iter().enumerate() {
        form.add_arg();
        form.edit_arg(index, arg);
    }
}

fn pick(form: &mut Form, access: Access) -> bool {
    let mut sandbox = form.sandbox().clone();
    let chosen = sandbox.choose(access, form.offered());
    form.set_sandbox(sandbox);
    chosen
}

fn add_folder(form: &mut Form, folder: &str) -> bool {
    let mut sandbox = form.sandbox().clone();
    let added = sandbox.add_folder(folder);
    form.set_sandbox(sandbox);
    added
}

fn blocked(form: &Form) -> Blocked {
    form.check().expect_err("Review… is disabled")
}

fn reviewed(form: &Form) -> Checked {
    form.check().expect("Review… can be pressed")
}

// Names and slugs.

#[test]
fn a_slug_is_lowercase_words_joined_by_single_hyphens() {
    for (name, slug) in [
        ("Notes index", "notes-index"),
        ("notes-index", "notes-index"),
        ("Café à la carte", "caf-la-carte"),
        ("  A -- B__C!! ", "a-b-c"),
        ("42", "42"),
        ("!!", ""),
        ("Заметки", ""),
        // The Kelvin sign lowercases to an ASCII k, and İ to an ASCII i with
        // a mark. Neither is an ASCII letter in the name.
        ("\u{212a}elvin", "elvin"),
        ("\u{130}x", "x"),
    ] {
        assert_eq!(entry::slug(name), slug, "{name:?}");
    }
}

#[test]
fn a_name_is_held_to_the_rules_of_a_servers_name_and_must_give_a_slug() {
    let mut form = filled();
    for (name, problem) in [
        ("", Some(Blocked::NameEmpty)),
        ("a".repeat(64).as_str(), None),
        ("é1".repeat(32).as_str(), None),
        ("a".repeat(65).as_str(), Some(Blocked::Name)),
        (" Notes", Some(Blocked::Name)),
        ("Notes ", Some(Blocked::Name)),
        ("Notes\u{202e}index", Some(Blocked::Name)),
        ("Çok güzel notlar", None),
        ("★ !!", Some(Blocked::NameWithoutSlug)),
        ("Notes index", None),
    ] {
        form.edit_name(name);
        assert_eq!(form.name_problem(), problem, "{name:?}");
        assert_eq!(form.check().err(), problem, "{name:?}");
        if let Ok(checked) = form.check() {
            assert_eq!(checked.name, name, "the name goes as typed");
            assert!(crate::wire::connections::add_mcp::slug_ok(&checked.slug));
        }
    }
    assert_eq!(Blocked::NameEmpty.words(), Blocked::Name.words());
    assert_eq!(
        Blocked::Name.words(),
        Some("Name the server: up to 64 characters, with no spaces at either end.")
    );
    assert_eq!(
        Blocked::NameWithoutSlug.words(),
        Some("Choose another name. It needs at least one letter from A to Z or one digit.")
    );
}

/// A slug is taken by the settings, in effect or in one layer alone, by an
/// overview row's `server`, added or not, and by the package Service
/// Connections would give it, which a remote server may hold.
#[test]
fn a_taken_slug_is_refused_wherever_it_is_held() {
    let words = Blocked::NameInUse.words();
    assert_eq!(words, Some(NAME_IN_USE));

    let mut form = filled();
    assert_eq!(form.check().err(), None);
    let held = json!({ "notes-index": { "command": "other" } });
    for show in [show(&held), show_layers(&json!({}), &held)] {
        let mut form = filled();
        let asked = form.ask_settings();
        assert!(form.settings_answered(asked, Some(&show)));
        assert_eq!(blocked(&form), Blocked::NameInUse);
        // The same name to the reader, with another slug, is free.
        form.edit_name("Notes index 2");
        assert_eq!(reviewed(&form).slug, "notes-index-2");
    }

    // Both rows of the recorded overview: one added, one not added yet.
    for name in ["Acme files", "acme notes"] {
        form.edit_name(name);
        assert_eq!(blocked(&form), Blocked::NameInUse, "{name}");
    }

    // A remote server that names no local server, but holds the package.
    let mut remote = recorded_overview();
    let row = remote["connections"][0].as_object_mut().unwrap();
    row.shift_remove("server");
    row.shift_remove("kind");
    row["plugin"] = json!("@local/plugin-notes-index");
    row["name"] = json!("Another name");
    let remote = decode_overview(&serde_json::to_vec(&remote).unwrap()).unwrap();
    assert_eq!(local::plugin("notes-index"), "@local/plugin-notes-index");
    let mut form = filled();
    let mut clock = Shared::default();
    clock.overview_sent();
    assert!(form.overview_answered(clock.overview_sent(), Some(&remote)));
    assert_eq!(blocked(&form), Blocked::NameInUse);
    // A connection's display name takes nothing.
    form.edit_name("Another name");
    assert_eq!(reviewed(&form).slug, "another-name");
}

/// Removing an installed server frees its name as soon as the overview no
/// longer has it, as long as the settings don't hold it either.
#[test]
fn a_removed_servers_name_is_free_once_the_overview_no_longer_has_it() {
    let mut form = filled();
    form.edit_name("Acme files");
    assert_eq!(blocked(&form), Blocked::NameInUse);
    let mut left = recorded_overview();
    assert_eq!(left["connections"][0]["server"], "acme-files");
    left["connections"].as_array_mut().unwrap().remove(0);
    let left = decode_overview(&serde_json::to_vec(&left).unwrap()).unwrap();
    let mut clock = Shared::default();
    clock.overview_sent();
    assert!(form.overview_answered(clock.overview_sent(), Some(&left)));
    assert_eq!(reviewed(&form).slug, "acme-files");
}

#[test]
fn nothing_is_reviewed_until_both_the_settings_and_the_overview_are_read() {
    let mut clock = Shared::default();
    let mut form = Form::default();
    form.edit_name("Notes index");
    form.edit_program("notes-index");
    read_choices(&mut form, &all());
    assert_eq!(blocked(&form), Blocked::NamesUnread);
    assert_eq!(Blocked::NamesUnread.words(), None);

    // One of them alone isn't enough.
    let asked = form.ask_settings();
    form.settings_answered(asked, Some(&show(&json!({}))));
    assert_eq!(blocked(&form), Blocked::NamesUnread);
    let sent = clock.overview_sent();
    form.overview_sent(sent);
    assert!(form.overview_answered(sent, Some(&overview())));
    assert_eq!(form.check().err(), None);

    // A later read of either that fails takes the answer away again.
    let words = Some("Couldn\u{2019}t check which names are in use.");
    let failed = clock.overview_sent();
    assert!(form.overview_answered(failed, None));
    assert_eq!(blocked(&form), Blocked::NamesUnchecked);
    assert_eq!(blocked(&form).words(), words);
    let again = clock.overview_sent();
    form.overview_sent(again);
    assert_eq!(blocked(&form), Blocked::NamesUnread, "Try again is out");
    form.overview_answered(again, Some(&overview()));
    assert_eq!(form.check().err(), None);
    let asked = form.ask_settings();
    assert!(form.settings_answered(asked, None));
    assert_eq!(blocked(&form).words(), words);
    // What is known to be taken still shows as taken.
    form.edit_name("Acme files");
    assert_eq!(form.name_problem(), Some(Blocked::NameInUse));
    assert_eq!(form.names_problem(), Some(Blocked::NamesUnchecked));
}

/// Settings of another module, of a project or of a layer below the
/// person's, and settings whose servers can't be read, say nothing of which
/// names are free.
#[test]
fn other_settings_never_stand_in_for_the_adapters_own() {
    let own = show(&json!({}));
    let mut without = own.clone();
    without.effective = json!({});
    for (show, reading) in [
        (own.clone(), Reading::Read),
        (without, Reading::Read),
        (
            Show {
                module_id: "sample-reader".into(),
                ..own.clone()
            },
            Reading::Failed,
        ),
        (
            Show {
                project_id: Some("A".into()),
                ..own.clone()
            },
            Reading::Failed,
        ),
        (
            Show {
                through: Some("default".into()),
                ..own.clone()
            },
            Reading::Failed,
        ),
        (
            Show {
                effective: json!({ "servers": [] }),
                ..own.clone()
            },
            Reading::Failed,
        ),
    ] {
        let mut form = Form::default();
        let asked = form.ask_settings();
        form.settings_answered(asked, Some(&show));
        assert_eq!(form.settings_reading(), reading, "{show:?}");
    }
    let mut form = Form::default();
    let asked = form.ask_settings();
    let servers = json!({ "acme": { "command": "npx" } });
    form.settings_answered(asked, Some(&show(&servers)));
    let settings = form.settings().unwrap();
    assert_eq!(settings.generation(), GENERATION);
    assert_eq!(Value::Object(settings.servers().clone()), servers);
}

/// An answer to an older read changes nothing once a newer one answered, and
/// no answer from before a link change counts.
#[test]
fn the_newest_read_of_the_names_wins_and_a_link_change_ends_them_all() {
    let mut clock = Shared::default();
    let mut form = filled();
    clock.overview_sent();
    let (older, newer) = (clock.overview_sent(), clock.overview_sent());
    let mut empty = overview();
    empty.connections.clear();
    empty.not_added.clear();
    form.edit_name("Acme files");
    assert!(form.overview_answered(newer, Some(&empty)));
    assert!(!form.overview_answered(older, Some(&overview())));
    assert!(!form.overview_answered(older, None));
    assert_eq!(form.check().err(), None);

    let (older, newer) = (form.ask_settings(), form.ask_settings());
    let held = show(&json!({ "acme-files": { "command": "npx" } }));
    assert!(!form.settings_answered(older, Some(&held)));
    assert_eq!(form.check().err(), None);
    assert!(form.settings_answered(newer, Some(&held)));
    assert!(!form.settings_answered(older, None));
    assert_eq!(blocked(&form), Blocked::NameInUse);

    let (choices, settings, sent) = (
        form.ask_choices(),
        form.ask_settings(),
        clock.overview_sent(),
    );
    form.link_changed();
    assert!(!form.choices_answered(choices, Some(&all())));
    assert!(!form.settings_answered(settings, Some(&held)));
    assert!(!form.overview_answered(sent, Some(&overview())));
    assert_eq!(form.settings_reading(), Reading::Waiting);
    assert_eq!(form.overview_reading(), Reading::Waiting);
    assert_eq!(form.offered().reading(), Reading::Waiting);
    assert_eq!(form.name(), "Acme files", "what was typed stays");
    assert_eq!(form.sandbox().picked(), Some(FoldersInternet));
}

// The program and its arguments.

#[test]
fn a_program_is_a_name_or_an_absolute_path_and_never_a_command_line() {
    let mut form = filled();
    for allowed in [
        "npx",
        "notes-index",
        "python3.12",
        "/usr/local/bin/notes",
        "/Applications/My Notes.app/Contents/MacOS/notes",
        r"C:\Program Files\x\y.exe",
        "d:/tools/y.exe",
        r"\\server\tools\y.exe",
    ] {
        form.edit_program(allowed);
        assert_eq!(reviewed(&form).entry.command, allowed);
    }
    for refused in [
        "npx -y thing",
        "./server",
        "../server",
        "~/bin/x",
        "bin/server",
        r"bin\server",
        r"\server",
        " npx",
        "npx\t-y",
    ] {
        form.edit_program(refused);
        assert_eq!(blocked(&form), Blocked::Program, "{refused}");
    }
    assert_eq!(
        blocked(&form).words(),
        Some("Enter a program name or its full path. Arguments go in their own fields.")
    );
    form.edit_program("");
    assert_eq!(blocked(&form), Blocked::ProgramEmpty);
    assert_eq!(blocked(&form).words(), Some(form::PROGRAM_RULE));
}

#[test]
fn each_argument_is_its_own_field_kept_byte_for_byte() {
    let mut form = filled();
    let typed = ["--path=a b", "", " x ", "-y", "\"q\"", "é\n$HOME", "-y"];
    for (index, arg) in typed.iter().enumerate() {
        form.add_arg();
        assert_eq!(form.edit_arg(index, arg), !arg.is_empty());
    }
    assert!(!form.edit_arg(typed.len(), "none"));
    let checked = reviewed(&form);
    assert_eq!(checked.entry.args, typed);
    assert_eq!(checked.entry.value()["args"], json!(typed));
    assert!(form.remove_arg(1));
    assert!(!form.remove_arg(typed.len() - 1));
    assert_eq!(
        reviewed(&form).entry.value()["args"],
        json!(["--path=a b", " x ", "-y", "\"q\"", "é\n$HOME", "-y"])
    );
    while form.remove_arg(0) {}
    assert_eq!(reviewed(&form).entry.value().get("args"), None);
}

/// The review's one line never lets two different programs look the same.
#[test]
fn the_review_quotes_only_what_would_read_as_something_else() {
    let line = |command: &str, args: &[&str]| {
        Entry {
            command: command.into(),
            args: args.iter().map(|&arg| arg.into()).collect(),
            ..reviewed(&filled()).entry
        }
        .program_line()
    };
    for (command, args, shown) in [
        ("notes-index", &["--local"][..], "notes-index --local"),
        ("npx", &["-y", "a b", "a", "b"][..], r#"npx -y "a b" a b"#),
        ("npx", &[""][..], r#"npx """#),
        (
            "npx",
            &[r#"say "hi""#, r#"""#][..],
            r#"npx "say \"hi\"" "\"""#,
        ),
        (
            r"C:\Program Files\x\y.exe",
            &[r"C:\Notes\"][..],
            r#""C:\Program Files\x\y.exe" C:\Notes\"#,
        ),
        // The backslash before the closing quote is doubled, so the line
        // can't be read as going on past it.
        ("npx", &[r"a b\", "c"][..], r#"npx "a b\\" c"#),
        ("npx", &[r#"a b\" c"#][..], r#"npx "a b\\\" c""#),
    ] {
        assert_eq!(line(command, args), shown);
    }
}

// Folders.

#[test]
fn a_path_is_absolute_with_no_part_that_leads_elsewhere() {
    for allowed in [
        "/",
        NOTES,
        "/home/ada/Notes/",
        "/home/ada/a.b",
        "/home/ada/.notes/..x",
        "/home/ada/My Notes",
        "C:\\",
        r"C:\Users\Ada\Notes",
        "c:/Users/Ada",
        r"\\server\share\Notes",
    ] {
        assert!(entry::folder_ok(allowed), "{allowed}");
    }
    for refused in [
        "",
        "Notes",
        "./Notes",
        "~/Notes",
        " /home/ada",
        "C:Notes",
        r"\Notes",
        "1:/Notes",
        "/home/ada/../bo",
        "/home/./ada",
        "/home/ada/..",
        r"C:\Users\..\Bo",
        r"C:\Users\Ada/..",
        r"\\server\share\.",
    ] {
        assert!(!entry::folder_ok(refused), "{refused}");
    }
}

#[test]
fn inside_goes_by_whole_parts_of_the_path() {
    for (path, folder) in [
        (NOTES, NOTES),
        ("/home/ada/Notes/", NOTES),
        (NOTES, "/home/ada/Notes/"),
        ("/home/ada/Notes/2024/May", NOTES),
        (NOTES, "/"),
        (r"C:\Users\Ada\Notes\x", r"c:\users\ada\NOTES"),
        ("C:/Users/Ada/Notes", r"C:\Users\Ada"),
        (r"C:\Users", r"C:\"),
        (r"\\Server\Share\Notes", r"\\server\share\"),
    ] {
        assert!(entry::inside(path, folder), "{path} in {folder}");
    }
    for (path, folder) in [
        ("/home/ada/Notes2", NOTES),
        ("/home/ada", NOTES),
        // Letter case counts in every path but a Windows one.
        ("/home/ada/notes", NOTES),
        (r"C:\Users\Ada\Notes2", r"C:\Users\Ada\Notes"),
        (r"D:\Users\Ada", r"C:\Users"),
        // Only ASCII letters' case is ignored.
        (r"C:\Users\Ada\É", r"C:\Users\Ada\é"),
        (r"\\server\other", r"\\server\share"),
        (r"\\C:\Users", r"C:\"),
        ("Notes", NOTES),
        (NOTES, ""),
        // A backslash is part of a name in such a path.
        (r"/home/ada/Notes\x", NOTES),
    ] {
        assert!(!entry::inside(path, folder), "{path} in {folder}");
    }
}

#[test]
fn a_folder_added_twice_is_kept_once() {
    let mut form = filled();
    assert!(add_folder(&mut form, NOTES));
    assert!(!add_folder(&mut form, NOTES));
    assert!(!add_folder(&mut form, "/home/ada/Notes/"));
    assert!(add_folder(&mut form, "/home/ada/notes"));
    assert!(add_folder(&mut form, r"C:\Notes"));
    assert!(!add_folder(&mut form, r"c:\NOTES\"));
    // A folder that may not be one never gets in.
    assert!(!add_folder(&mut form, "/home/ada/../bo"));
    assert!(!add_folder(&mut form, "Notes"));
    let folders = json!([NOTES, "/home/ada/notes", r"C:\Notes"]);
    assert_eq!(reviewed(&form).entry.value()["folders"], folders);

    let mut sandbox = form.sandbox().clone();
    assert!(!sandbox.remove_folder(3));
    assert!(sandbox.remove_folder(1));
    assert_eq!(sandbox.folders(), [NOTES, r"C:\Notes"]);
}

#[test]
fn a_working_folder_must_lie_in_a_selected_folder_of_a_limited_sandbox() {
    let mut form = filled();
    add_folder(&mut form, "/srv/data");
    add_folder(&mut form, NOTES);
    for inside in [NOTES, "/home/ada/Notes/2024", "/home/ada/Notes/"] {
        form.edit_working_folder(inside);
        assert_eq!(reviewed(&form).entry.value()["cwd"], inside);
    }
    for outside in ["/home/ada/Notes2", "/home/ada", "/"] {
        form.edit_working_folder(outside);
        assert_eq!(blocked(&form), Blocked::WorkingFolderOutside, "{outside}");
    }
    assert_eq!(
        blocked(&form).words(),
        Some("The working folder is outside the folders the program can write to.")
    );
    assert_eq!(
        form::DIDNT_START_OUTSIDE,
        "The server didn\u{2019}t start. Its working folder is outside the folders it can write to."
    );
    // With no sandbox there is nothing to be outside of.
    assert!(pick(&mut form, Full));
    assert_eq!(reviewed(&form).entry.value()["cwd"], "/");
    for refused in ["Notes", "/home/ada/Notes/../x", "~/Notes"] {
        form.edit_working_folder(refused);
        assert_eq!(blocked(&form), Blocked::WorkingFolder, "{refused}");
    }
    assert_eq!(
        blocked(&form).words(),
        Some(
            "Enter the folder\u{2019}s full path. Parts named \u{201c}.\u{201d} or \u{201c}..\u{201d} aren\u{2019}t allowed."
        )
    );
}

#[test]
fn a_limited_sandbox_with_no_folder_leaves_the_working_folder_out_and_keeps_its_text() {
    let mut form = filled();
    form.edit_working_folder(NOTES);
    for access in [FoldersInternet, FoldersOffline] {
        pick(&mut form, access);
        assert!(form.sandbox().starts_in_temporary_folder());
        let checked = reviewed(&form);
        assert_eq!(checked.entry.cwd, None);
        assert_eq!(checked.entry.value().get("cwd"), None);
        assert_eq!(form.working_folder(), NOTES);
    }
    assert_eq!(
        choices::TEMPORARY_FOLDER,
        "The program starts in its temporary folder."
    );
    // With a folder, or with no sandbox, it is used again.
    add_folder(&mut form, NOTES);
    assert!(!form.sandbox().starts_in_temporary_folder());
    assert_eq!(reviewed(&form).entry.cwd.as_deref(), Some(NOTES));
    let mut form = filled();
    form.edit_working_folder(NOTES);
    pick(&mut form, Full);
    assert!(!form.sandbox().starts_in_temporary_folder());
    assert_eq!(reviewed(&form).entry.cwd.as_deref(), Some(NOTES));
}

// The entry.

/// Every combination of what may be filled in, each compared whole with an
/// entry written out here, and each taken by the adapter's own schema.
#[test]
fn every_filled_in_form_gives_exactly_one_entry_the_schema_takes() {
    let inside = "/home/ada/Notes/2024";
    let args = [
        (&[][..], json!({})),
        (
            &["--local", "", "a b"][..],
            json!({ "args": ["--local", "", "a b"] }),
        ),
    ];
    let plain = ("REGION", EnvValue::Plain("eu west".into()));
    let secret = (
        "TOKEN",
        EnvValue::Vault("apikey:mcp-env-notes-index:TOKEN".into()),
    );
    let (region, token) = (
        json!({ "value": "eu west" }),
        json!({ "credential_ref": { "vault_ref": "apikey:mcp-env-notes-index:TOKEN" } }),
    );
    let env = [
        (vec![], json!({})),
        (vec![plain.clone()], json!({ "env": { "REGION": region } })),
        (vec![secret.clone()], json!({ "env": { "TOKEN": token } })),
        (
            vec![plain, secret],
            json!({ "env": { "REGION": region, "TOKEN": token } }),
        ),
    ];
    let folders = json!([NOTES, "/srv/data"]);
    let internet = json!({ "access": "folders_internet" });
    let internet_in = json!({ "access": "folders_internet", "folders": folders });
    let offline = json!({ "access": "folders_offline" });
    let offline_in = json!({ "access": "folders_offline", "folders": folders });
    let sandboxes = [
        (Full, false, "", json!({ "access": "full" })),
        (Full, true, "", json!({ "access": "full" })),
        (
            Full,
            false,
            inside,
            json!({ "access": "full", "cwd": inside }),
        ),
        (
            Full,
            true,
            inside,
            json!({ "access": "full", "cwd": inside }),
        ),
        (FoldersInternet, false, "", internet.clone()),
        (FoldersInternet, false, inside, internet),
        (FoldersInternet, true, "", internet_in.clone()),
        (
            FoldersInternet,
            true,
            inside,
            json!({ "access": "folders_internet", "folders": folders, "cwd": inside }),
        ),
        (FoldersOffline, false, "", offline.clone()),
        (FoldersOffline, false, inside, offline),
        (FoldersOffline, true, "", offline_in.clone()),
        (
            FoldersOffline,
            true,
            inside,
            json!({ "access": "folders_offline", "folders": folders, "cwd": inside }),
        ),
    ];
    let mut seen = 0;
    for (typed, args_member) in &args {
        for (variables, env_member) in &env {
            for (access, with_folders, working, sandbox_members) in &sandboxes {
                let mut form = filled();
                for (index, arg) in typed.iter().enumerate() {
                    form.add_arg();
                    form.edit_arg(index, arg);
                }
                if *with_folders {
                    add_folder(&mut form, NOTES);
                    add_folder(&mut form, "/srv/data");
                }
                pick(&mut form, *access);
                form.edit_working_folder(working);
                let mut checked = reviewed(&form);
                for (name, value) in variables {
                    checked.entry.env.insert((*name).to_owned(), value.clone());
                }

                let mut expected = json!({ "command": "notes-index" });
                for members in [args_member, env_member, sandbox_members] {
                    for (name, value) in members.as_object().unwrap() {
                        expected[name] = value.clone();
                    }
                }
                assert_eq!(checked.entry.value(), expected);
                schema::takes("notes-index", &expected).unwrap();
                assert_eq!(
                    (checked.name.as_str(), checked.slug.as_str()),
                    ("Notes index", "notes-index")
                );
                assert_eq!(checked.generation, GENERATION);
                assert_eq!(
                    checked.entry.edit(&checked.slug),
                    Edit {
                        module_id: "mcp-stdio-adapter".into(),
                        layer: "user".into(),
                        path: "/servers/notes-index".into(),
                        workspace_id: None,
                        project_id: None,
                        action: EditAction::Set(expected),
                    }
                );
                seen += 1;
            }
        }
    }
    assert_eq!(seen, 96);
}

#[test]
fn an_entry_whose_last_variable_was_removed_has_no_env() {
    let mut entry = reviewed(&filled()).entry;
    let before = entry.value();
    entry
        .env
        .insert("REGION".into(), EnvValue::Plain("eu".into()));
    assert_eq!(entry.value()["env"], json!({ "REGION": { "value": "eu" } }));
    entry.env.remove("REGION");
    assert_eq!(entry.value(), before);
    assert_eq!(
        before,
        json!({ "command": "notes-index", "access": "folders_internet" })
    );
}

#[test]
fn windows_paths_reach_the_entry_as_typed() {
    let mut form = filled();
    form.edit_program(r"C:\Program Files\notes\notes.exe");
    add_folder(&mut form, r"C:\Users\Ada\Notes");
    add_folder(&mut form, r"\\server\share");
    form.edit_working_folder(r"c:\users\ada\notes\2024");
    let entry = reviewed(&form).entry.value();
    let expected = json!({
        "command": r"C:\Program Files\notes\notes.exe",
        "access": "folders_internet",
        "folders": [r"C:\Users\Ada\Notes", r"\\server\share"],
        "cwd": r"c:\users\ada\notes\2024",
    });
    assert_eq!(entry, expected);
    schema::takes("notes-index", &expected).unwrap();
}

/// The schema reader the entries are checked with refuses what the adapter's
/// schema refuses, so an entry it takes has passed something.
#[test]
fn the_schema_reader_refuses_what_the_schema_does() {
    let entry = json!({ "command": "npx", "access": "folders_internet", "folders": [NOTES] });
    schema::takes("notes", &entry).unwrap();
    for (member, value) in [
        ("command", Value::Null),
        ("command", json!(["npx"])),
        ("access", json!("everything")),
        ("folders", json!(["Notes"])),
        ("folders", json!([NOTES, NOTES])),
        ("args", json!(["-y", 1])),
        ("cwd", json!(1)),
        ("env", json!({ "A=B": { "value": "x" } })),
        ("env", json!({ "A": "x" })),
        ("env", json!({ "A": { "secret": "x" } })),
        ("sandbox", json!(true)),
    ] {
        let mut wrong = entry.clone();
        wrong[member] = value;
        assert!(schema::takes("notes", &wrong).is_err(), "{wrong}");
    }
    assert!(schema::takes("notes", &json!({ "access": "full" })).is_err());
    assert!(schema::takes("Notes", &entry).is_err());
}

// The sandboxes.

/// The usual sandbox is picked when it is there. Where it isn't, the person
/// picks, and gets none of the others unasked.
#[test]
fn a_new_program_starts_with_the_internet_on_or_with_nothing_picked() {
    let missing = Some(Some("bubblewrap_missing"));
    for (offered, picked) in [
        (all(), Some(FoldersInternet)),
        (offering(None, missing), Some(FoldersInternet)),
        (offering(missing, None), None),
        (offering(missing, missing), None),
        (offering(Some(None), None), None),
        // Only one of the two for that reason isn't a computer without any.
        (offering(Some(Some("windows_runs_as_you")), None), None),
        (offering(Some(Some("windows_runs_as_you")), missing), None),
        (
            list(fixture_bytes!(
                "connectors-local-mcp-v1/list-no-servers.json"
            )),
            None,
        ),
        (no_sandbox(), Some(Full)),
    ] {
        let mut form = filled_on(&offered);
        assert_eq!(form.sandbox().picked(), picked, "{offered:?}");
        if picked.is_none() {
            assert_eq!(blocked(&form), Blocked::NoSandbox);
            assert_eq!(blocked(&form).words(), Some("Choose a sandbox."));
            assert!(pick(&mut form, Full), "the person may pick it");
            assert_eq!(reviewed(&form).entry.access, Full);
        }
    }
}

/// A limited sandbox keeps Docker from starting anything, so the usual first
/// pick would leave the person with a server that never starts.
#[test]
fn a_containers_program_starts_without_a_sandbox_and_is_called_isolated() {
    let missing = Some(Some("bubblewrap_missing"));
    let run = ["run".to_owned(), "-i".to_owned(), "notes".to_owned()];
    for (program, title, line) in [
        (
            "docker",
            "Isolated (Docker)",
            "Docker keeps this server apart from your computer.",
        ),
        (
            "/usr/bin/podman",
            "Isolated (Podman)",
            "Podman keeps this server apart from your computer.",
        ),
    ] {
        for offered in [all(), offering(missing, missing), no_sandbox()] {
            // Typed before the sandboxes are read, typed after, and imported.
            let mut before = Form::default();
            before.edit_program(program);
            type_args(&mut before, &run);
            read_choices(&mut before, &offered);
            let mut after = form_on(&offered);
            after.edit_program(program);
            type_args(&mut after, &run);
            let mut imported = form_on(&offered);
            imported.fill("Notes", program, &run, "");
            for form in [before, after, imported] {
                assert_eq!(form.sandbox().picked(), Some(Full), "{program} {offered:?}");
                let container = form.container();
                assert_eq!(choices::title_for(Full, container), title);
                assert_eq!(choices::kept_apart(Full, container), Some(line));
                assert_eq!(form.offered().notice(Full, container), None);
                for limited in [FoldersInternet, FoldersOffline] {
                    assert_eq!(
                        choices::title_for(limited, container),
                        choices::title(limited)
                    );
                    assert_eq!(choices::kept_apart(limited, container), None);
                }
            }
        }
    }
    assert_eq!(choices::title_for(Full, None), choices::title(Full));
    assert_eq!(choices::kept_apart(Full, None), None);
}

/// The name and the line under it follow the arguments as they are typed. The
/// sandbox doesn't: Docker can start in no limited one, whatever it is asked.
#[test]
fn a_docker_command_is_called_isolated_only_while_it_opens_nothing() {
    let apart = Some("Docker keeps this server apart from your computer.");
    let opened = Some("This Docker command gives the server access to parts of your computer.");
    let as_you =
        Some("The program can read and change files and use the internet with your permissions.");
    let mut form = filled();
    form.edit_program("docker");
    let said = |form: &Form| {
        assert_eq!(form.sandbox().picked(), Some(Full));
        let container = form.container();
        (
            choices::title_for(Full, container),
            choices::kept_apart(Full, container),
            form.offered().notice(Full, container),
        )
    };
    let none = choices::title(Full);
    assert_eq!(
        said(&form),
        (none, None, as_you),
        "nothing is asked of it yet"
    );
    for _ in 0..4 {
        form.add_arg();
    }
    form.edit_arg(0, "run");
    form.edit_arg(1, "--rm");
    form.edit_arg(3, "notes");
    form.edit_arg(2, "-i");
    assert_eq!(said(&form), ("Isolated (Docker)", apart, None));
    form.edit_arg(2, "-v=/:/host");
    assert_eq!(said(&form), (none, None, opened));
    form.edit_arg(2, "--network=none");
    assert_eq!(said(&form), ("Isolated (Docker)", apart, None));
    form.edit_arg(1, "--privileged");
    assert_eq!(said(&form), (none, None, opened));
    form.remove_arg(1);
    assert_eq!(said(&form), ("Isolated (Docker)", apart, None));
    form.fill(
        "Notes",
        "docker",
        &["mcp", "gateway", "run"].map(String::from),
        "",
    );
    assert_eq!(said(&form), (none, None, as_you));
    form.fill(
        "Notes",
        "podman",
        &["run", "--privileged", "notes"].map(String::from),
        "",
    );
    assert_eq!(
        said(&form),
        (
            none,
            None,
            Some("This Podman command gives the server access to parts of your computer.")
        )
    );

    // A limited sandbox is called what it always is, and warns of nothing.
    for limited in [FoldersInternet, FoldersOffline] {
        let container = form.container();
        assert_eq!(
            choices::title_for(limited, container),
            choices::title(limited)
        );
        assert_eq!(form.offered().notice(limited, container), None);
    }

    // The arguments change the name of the person's own pick, never the pick.
    form.fill("Notes", "docker", &["run", "notes"].map(String::from), "");
    pick(&mut form, Full);
    form.edit_arg(1, "-v");
    assert_eq!(said(&form), (none, None, opened));
    pick(&mut form, FoldersOffline);
    form.edit_arg(1, "notes");
    assert_eq!(form.sandbox().picked(), Some(FoldersOffline));
}

/// Running without a sandbox was picked for the container alone, so no other
/// program gets it by taking the container's place.
#[test]
fn a_program_in_a_containers_place_gets_its_own_first_sandbox() {
    let mut form = filled();
    assert_eq!(form.sandbox().picked(), Some(FoldersInternet));
    form.edit_program("docker");
    assert_eq!(form.sandbox().picked(), Some(Full));
    // Another container and another argument change nothing of it, nor do the
    // choices read again.
    form.edit_program("podman");
    form.add_arg();
    form.edit_arg(0, "run");
    read_choices(&mut form, &all());
    assert_eq!(form.sandbox().picked(), Some(Full));
    let mut moved = form.moved();
    for form in [&mut form, &mut moved] {
        form.edit_program("podman-mcp");
        // While the moved form has yet to read the sandboxes nothing is picked.
        read_choices(form, &all());
        assert_eq!(form.sandbox().picked(), Some(FoldersInternet));
    }
    // Where the usual one isn't offered, the person picks one again.
    let missing = Some(Some("bubblewrap_missing"));
    let mut form = filled_on(&offering(missing, None));
    form.edit_program("docker");
    assert_eq!(form.sandbox().picked(), Some(Full));
    form.edit_program("npx");
    assert_eq!(blocked(&form), Blocked::NoSandbox);
}

/// Done makes what stands on the sandbox page the person's own, whichever
/// program it was picked for.
#[test]
fn an_edited_command_never_changes_the_sandbox_the_person_picked() {
    for (from, picked, to) in [
        ("docker", FoldersInternet, "podman"),
        ("docker", FoldersOffline, "npx"),
        ("docker", Full, "npx"),
        ("npx", FoldersInternet, "docker"),
        ("npx", FoldersOffline, "docker"),
        ("npx", Full, "docker"),
    ] {
        let mut form = form_on(&all());
        form.edit_program(from);
        pick(&mut form, picked);
        let mut moved = form.moved();
        read_choices(&mut moved, &all());
        for form in [&mut form, &mut moved] {
            form.edit_program(to);
            assert_eq!(form.sandbox().picked(), Some(picked), "{from} to {to}");
            form.fill("Notes", from, &[], "");
            assert_eq!(form.sandbox().picked(), Some(picked), "{to} to {from}");
        }
    }
    // Folders added on that page are for the sandbox picked there.
    let mut form = filled();
    add_folder(&mut form, NOTES);
    form.edit_program("docker");
    assert_eq!(form.sandbox().picked(), Some(FoldersInternet));
    assert_eq!(form.sandbox().folders(), [NOTES]);
}

#[test]
fn a_computer_with_no_sandbox_offers_nothing_to_change() {
    let mut form = filled_on(&no_sandbox());
    let offered = form.offered();
    assert!(offered.only_without());
    assert!(!offered.changeable(Some(Full)));
    let words = "This computer doesn\u{2019}t limit the program. It can read and change files and use the internet with your permissions.";
    assert_eq!(offered.notice(Full, None), Some(words));
    for access in [FoldersInternet, FoldersOffline] {
        assert_eq!(offered.why_not(access), Some(words));
    }
    for access in [FoldersInternet, FoldersOffline] {
        assert!(!pick(&mut form, access), "a disabled one can't be picked");
    }
    assert_eq!(
        reviewed(&form).entry.value(),
        json!({ "command": "notes-index", "access": "full" })
    );

    let offered = filled();
    let offered = offered.offered();
    assert!(!offered.only_without());
    assert!(offered.changeable(Some(Full)));
    assert_eq!(
        offered.notice(Full, None),
        Some("The program can read and change files and use the internet with your permissions.")
    );
    assert_eq!(offered.notice(FoldersInternet, None), None);
}

/// Choices that are missing, as before the adapter's first check, malformed,
/// incomplete or repeated, and a read that failed, all say the same and stop
/// the review. None is ever read as a computer without a sandbox.
#[test]
fn unread_choices_stop_the_review_and_are_never_full_access() {
    let (internet, offline, full) = (
        choice("folders_internet", None),
        choice("folders_offline", None),
        choice("full", None),
    );
    let mut form = filled();
    pick(&mut form, Full);
    let mut fresh = Form::default();
    for choices in [
        None,
        Some(json!("full")),
        Some(json!([full])),
        Some(json!([internet, offline, full, full])),
    ] {
        let body = list(&with_choices(choices));
        for form in [&mut form, &mut fresh] {
            read_choices(form, &body);
            assert_eq!(form.offered().reading(), Reading::Failed);
            assert_eq!(form.sandbox_problem(), Some(Blocked::SandboxesUnchecked));
            assert_eq!(form.offered().choices(), None);
            assert!(!form.offered().only_without());
            for access in Access::ALL {
                assert!(!form.offered().available(access));
            }
        }
    }
    assert_eq!(fresh.sandbox().picked(), None);
    assert_eq!(blocked(&form), Blocked::SandboxesUnchecked);
    assert_eq!(
        blocked(&form).words(),
        Some("Couldn\u{2019}t check which sandboxes this computer offers.")
    );
    assert_eq!(form.sandbox().picked(), Some(Full), "the pick stays");

    // Try again waits without a word, and a failed read says the same again.
    let asked = form.ask_choices();
    assert_eq!(blocked(&form), Blocked::SandboxesUnread);
    assert_eq!(blocked(&form).words(), None);
    assert!(form.choices_answered(asked, None));
    assert_eq!(blocked(&form), Blocked::SandboxesUnchecked);

    // The adapter's first check has its answer: the usual sandbox is picked
    // only now.
    read_choices(&mut fresh, &all());
    assert_eq!(fresh.sandbox().picked(), Some(FoldersInternet));
}

/// Each watch notice sends a fresh read, and only the read sent last counts.
#[test]
fn each_notice_reads_again_and_the_newest_read_wins() {
    let notice = fixture_bytes!("connectors-local-mcp-v1/watch-notice.json");
    let mut form = filled();
    let mut asked = Vec::new();
    for _ in 0..2 {
        assert!(decode_change(notice).is_some());
        asked.push(form.ask_choices());
    }
    let [older, newer] = asked[..] else {
        panic!("one read for each notice");
    };
    assert!(form.choices_answered(newer, Some(&no_sandbox())));
    assert!(!form.choices_answered(older, Some(&all())));
    assert!(!form.choices_answered(older, None));
    assert!(form.offered().only_without());

    // The older answer coming first is no better: a newer read is out.
    let (older, newer) = (form.ask_choices(), form.ask_choices());
    assert!(!form.choices_answered(older, Some(&all())));
    assert!(form.offered().only_without());
    assert!(form.choices_answered(newer, Some(&all())));
    assert!(!form.offered().only_without());
    // Neither does an answer count for another opening's form.
    let mut other = Form::default();
    let asked = form.ask_choices();
    other.ask_choices();
    assert!(!other.choices_answered(asked, Some(&all())));
}

/// Nothing but the person's own press changes the pick.
#[test]
fn a_picked_sandbox_that_goes_away_stays_picked_and_stops_the_review() {
    let mut form = filled();
    add_folder(&mut form, NOTES);
    let gone = offering(Some(Some("launcher_missing")), None);
    read_choices(&mut form, &gone);
    let stopped = |form: &Form| {
        assert_eq!(form.sandbox().picked(), Some(FoldersInternet));
        assert_eq!(form.sandbox().folders(), [NOTES]);
        blocked(form)
    };
    let words =
        "A part of CortexKit that this sandbox needs is missing. Update CortexKit, then try again.";
    assert_eq!(stopped(&form), Blocked::SandboxUnavailable(words));
    assert_eq!(stopped(&form).words(), Some(words));

    // An import, a failed read and a retry leave it too.
    form.fill("Notes index", "npx", &["-y".into()], "");
    assert_eq!(stopped(&form), Blocked::SandboxUnavailable(words));
    let asked = form.ask_choices();
    form.choices_answered(asked, None);
    assert_eq!(stopped(&form), Blocked::SandboxesUnchecked);
    let moved = form.moved();
    assert_eq!(moved.sandbox(), form.sandbox());

    // Even when only running without one is left, the person picks it.
    read_choices(&mut form, &no_sandbox());
    assert_eq!(
        stopped(&form),
        Blocked::SandboxUnavailable(choices::RUNS_AS_YOU)
    );
    assert!(form.offered().changeable(form.sandbox().picked()));
    assert!(pick(&mut form, Full));
    assert_eq!(reviewed(&form).entry.access, Full);

    // And a sandbox that comes back isn't picked again.
    read_choices(&mut form, &all());
    assert_eq!(form.sandbox().picked(), Some(Full));
    let mut form = filled_on(&gone);
    read_choices(&mut form, &all());
    assert_eq!(form.sandbox().picked(), None);
    let mut moved = form.moved();
    read_choices(&mut moved, &all());
    assert_eq!(moved.sandbox().picked(), None, "it had its first answer");
}

#[test]
fn every_reason_has_its_sentence_and_no_sentence_names_a_system() {
    for (reason, words) in [
        (
            Some("windows_runs_as_you"),
            "This computer doesn\u{2019}t limit the program. It can read and change files and use the internet with your permissions.",
        ),
        (
            Some("launcher_missing"),
            "A part of CortexKit that this sandbox needs is missing. Update CortexKit, then try again.",
        ),
        (
            Some("bubblewrap_missing"),
            "Install bubblewrap on this computer to use this sandbox.",
        ),
        (
            Some("bubblewrap_too_old"),
            "Bubblewrap on this computer is too old for this sandbox. It needs version 0.8.0 or newer.",
        ),
        (
            Some("user_namespaces_blocked"),
            "This computer\u{2019}s system settings block this sandbox.",
        ),
        (
            Some("landlock_unavailable"),
            "This computer\u{2019}s system doesn\u{2019}t support this sandbox.",
        ),
        (
            Some("network_off_unenforceable"),
            "This computer can\u{2019}t keep the program off the internet.",
        ),
        (
            Some("a reason from later"),
            "This computer can\u{2019}t use this sandbox right now.",
        ),
        (
            None,
            "This computer can\u{2019}t use this sandbox right now.",
        ),
    ] {
        let mut offered = Offered::default();
        let asked = offered.ask();
        offered.answered(asked, Some(&offering(None, Some(reason))));
        assert_eq!(offered.why_not(FoldersOffline), Some(words), "{reason:?}");
        assert_eq!(offered.why_not(FoldersInternet), None);
        for system in ["Windows", "macOS", "Mac", "Linux"] {
            assert!(!words.contains(system), "{words}");
        }
    }
}

#[test]
fn a_sandbox_says_what_the_program_can_reach() {
    let folders = [NOTES.to_owned(), "/srv/data".to_owned()];
    let read = Some("Everything except keys, logins and CortexKit\u{2019}s data.");
    let browser = Some(
        "With a limited sandbox, the program can\u{2019}t open your browser. If it signs in through the browser, it has to run without a sandbox.",
    );
    for (access, title, internet) in [
        (
            FoldersInternet,
            "Write to selected folders \u{b7} internet on",
            "On. The program can send files it reads over the internet.",
        ),
        (
            FoldersOffline,
            "Write to selected folders \u{b7} internet off",
            "Off. The program can\u{2019}t connect to the internet.",
        ),
    ] {
        assert_eq!(choices::title(access), title);
        assert_eq!(choices::internet(access), Some(internet));
        assert_eq!(choices::can_read(access), read);
        assert_eq!(choices::browser_note(access), browser);
        assert_eq!(
            choices::can_write(access, &folders).as_deref(),
            Some("/home/ada/Notes, /srv/data, its temporary folder and its package cache.")
        );
        assert_eq!(
            choices::can_write(access, &[]).as_deref(),
            Some("Its temporary folder and package cache only.")
        );
    }
    assert_eq!(choices::title(Full), "No sandbox \u{b7} runs as you");
    assert_eq!(choices::can_read(Full), None);
    assert_eq!(choices::can_write(Full, &folders), None);
    assert_eq!(choices::internet(Full), None);
    assert_eq!(choices::browser_note(Full), None);
    assert_eq!(Some(choices::NO_BROWSER), browser);
    assert_eq!(
        choices::NO_FOLDERS,
        "No folders selected. The program starts in its temporary folder."
    );
}

// The form as a whole.

/// Cancel on the sandbox page drops the copy it worked on.
#[test]
fn the_sandbox_page_works_on_a_copy() {
    let mut form = filled();
    let mut page = form.sandbox().clone();
    assert!(page.choose(FoldersOffline, form.offered()));
    assert!(!page.choose(FoldersOffline, form.offered()));
    assert!(page.add_folder(NOTES));
    assert_eq!(form.sandbox().picked(), Some(FoldersInternet));
    assert!(form.sandbox().folders().is_empty());
    assert!(form.set_sandbox(page.clone()));
    assert!(!form.set_sandbox(page.clone()));
    assert_eq!(form.sandbox(), &page);
    assert_eq!(Sandbox::default().picked(), None);
}

#[test]
fn an_import_fills_the_program_and_never_the_sandbox() {
    let mut form = filled();
    pick(&mut form, FoldersOffline);
    add_folder(&mut form, NOTES);
    let sandbox = form.sandbox().clone();
    form.fill("Files", "npx -y files", &["a b".into()], NOTES);
    assert_eq!(form.sandbox(), &sandbox);
    assert_eq!((form.name(), form.program()), ("Files", "npx -y files"));
    assert_eq!(
        (form.args(), form.working_folder()),
        (&["a b".to_owned()][..], NOTES)
    );
    assert_eq!(blocked(&form), Blocked::Program, "a command is never split");
    form.edit_program("npx");
    assert_eq!(reviewed(&form).entry.args, ["a b"]);
    form.fill("", "npx", &[], "");
    assert_eq!(blocked(&form), Blocked::NameEmpty);
}

#[test]
fn a_moved_form_keeps_what_was_typed_and_reads_everything_again() {
    let mut form = filled();
    form.add_arg();
    form.edit_working_folder(NOTES);
    pick(&mut form, Full);
    let mut moved = form.moved();
    assert_eq!(moved.name(), form.name());
    assert_eq!(moved.program(), form.program());
    assert_eq!(moved.args(), form.args());
    assert_eq!(moved.working_folder(), form.working_folder());
    assert_eq!(moved.sandbox(), form.sandbox());
    assert_eq!(blocked(&moved), Blocked::NamesUnread);
    let asked = form.ask_settings();
    assert!(!moved.settings_answered(asked, Some(&show(&json!({})))));
}

/// Continue waits for every read the form can't go without, and again for one
/// that failed.
#[test]
fn the_form_waits_for_every_read() {
    let mut form = Form::default();
    assert!(form.waits());
    read_choices(&mut form, &all());
    assert!(form.waits());
    let mut clock = Shared::default();
    let sent = clock.overview_sent();
    form.overview_sent(sent);
    form.overview_answered(sent, Some(&overview()));
    assert!(form.waits(), "the settings");
    let asked = form.ask_settings();
    form.settings_answered(asked, Some(&show(&json!({}))));
    assert!(!form.waits());
    read_choices(&mut form, &list(&with_choices(None)));
    assert!(form.waits());
    read_choices(&mut form, &all());
    form.overview_answered(clock.overview_sent(), None);
    assert!(form.waits());
    assert!(filled().moved().waits());
}

/// Only what the person changed under Advanced is written, and a number that
/// can't be stops the form.
#[test]
fn a_changed_limit_is_written_and_a_wrong_one_stops_the_form() {
    use super::advanced::Field;
    let mut form = filled();
    let left = reviewed(&form).entry.value();
    for member in [
        "deadline_ms",
        "idle_ttl_ms",
        "frame_ceiling_bytes",
        "cache_tools_list",
    ] {
        assert!(left.get(member).is_none(), "{member} was left alone");
    }
    form.advanced_mut().edit(Field::Deadline, "60");
    form.advanced_mut().set_remember(false);
    let entry = reviewed(&form).entry;
    assert_eq!(entry.value()["deadline_ms"], 60_000);
    assert_eq!(entry.value()["cache_tools_list"], false);
    assert!(entry.value().get("idle_ttl_ms").is_none());
    assert_eq!(form.moved().advanced(), form.advanced());
    form.advanced_mut().edit(Field::Idle, "0");
    let Blocked::Limit(Field::Idle, words) = blocked(&form) else {
        panic!("{:?}", blocked(&form));
    };
    assert_eq!(words, "Enter a whole number of minutes, 1 or more.");
}

#[test]
fn an_answer_changes_something_only_when_it_differs() {
    let mut latest = Latest::default();
    let asked = latest.ask();
    assert!(latest.answer(asked, Some(1)));
    assert!(!latest.answer(asked, Some(2)), "one answer for each read");
    let asked = latest.ask();
    assert_eq!(latest.value(), Some(&1), "kept until the read answers");
    assert!(!latest.answer(asked, Some(1)));
    let asked = latest.ask();
    assert!(latest.answer(asked, None));
    assert_eq!((latest.reading(), latest.value()), (Reading::Failed, None));
    let asked = latest.ask();
    assert_eq!(latest.reading(), Reading::Waiting);
    latest.retire();
    assert!(!latest.answer(asked, Some(3)));
    assert_eq!(latest.reading(), Reading::Waiting);
}

/// Judges an entry by the adapter's recorded settings schema, keyword by
/// keyword. A keyword it doesn't know panics, so nothing the schema asks for
/// is passed over.
mod schema {
    use regex::Regex;
    use serde_json::{Value, json};

    /// Whether the schema takes `entry` as the server `slug`, or what it
    /// refuses.
    pub fn takes(slug: &str, entry: &Value) -> Result<(), String> {
        let reply: Value = serde_json::from_slice(fixture_bytes!(
            "config-settings-v1/schema-mcp-access.reply.json"
        ))
        .unwrap();
        let settings = json!({ "servers": { slug: entry } });
        check(&reply["schema"], &settings, "")
    }

    fn check(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
        for (keyword, rule) in schema.as_object().unwrap() {
            let ok = match keyword.as_str() {
                "$schema" | "title" | "description" | "default" => true,
                // What a missing member needs is read with its siblings.
                note if note.starts_with("x-ck-") => true,
                "type" => match rule.as_str().unwrap() {
                    "object" => value.is_object(),
                    "array" => value.is_array(),
                    "string" => value.is_string(),
                    "boolean" => value.is_boolean(),
                    "integer" => value.is_i64() || value.is_u64(),
                    other => panic!("a type this reader doesn't know: {other}"),
                },
                "enum" => rule.as_array().unwrap().contains(value),
                "pattern" => value
                    .as_str()
                    .is_none_or(|text| matches(rule.as_str().unwrap(), text)),
                "minimum" => value.as_f64().is_none_or(|n| n >= rule.as_f64().unwrap()),
                "uniqueItems" => value.as_array().is_none_or(|items| {
                    items
                        .iter()
                        .enumerate()
                        .all(|(at, item)| !items[..at].contains(item))
                }),
                "items" => {
                    for (index, item) in value.as_array().into_iter().flatten().enumerate() {
                        check(rule, item, &format!("{at}/{index}"))?;
                    }
                    true
                }
                "properties" | "patternProperties" | "unevaluatedProperties" => {
                    members(schema, value, at)?;
                    true
                }
                other => panic!("a keyword this reader doesn't know: {other}"),
            };
            if !ok {
                return Err(format!("{at}: {keyword}"));
            }
        }
        Ok(())
    }

    fn members(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
        let Some(members) = value.as_object() else {
            return Ok(());
        };
        let named = schema["properties"].as_object();
        let patterns = schema["patternProperties"].as_object();
        for (name, rule) in named.into_iter().flatten() {
            if rule["x-ck-required"] == true && !members.contains_key(name) {
                return Err(format!("{at}/{name}: missing"));
            }
        }
        for (name, member) in members {
            let rules: Vec<&Value> = named
                .and_then(|named| named.get(name))
                .into_iter()
                .chain(
                    patterns
                        .into_iter()
                        .flatten()
                        .filter(|(pattern, _)| matches(pattern, name))
                        .map(|(_, rule)| rule),
                )
                .collect();
            if rules.is_empty() && schema["unevaluatedProperties"] == false {
                return Err(format!("{at}/{name}: not a member"));
            }
            for rule in rules {
                check(rule, member, &format!("{at}/{name}"))?;
            }
        }
        Ok(())
    }

    fn matches(pattern: &str, text: &str) -> bool {
        Regex::new(pattern).unwrap().is_match(text)
    }
}
