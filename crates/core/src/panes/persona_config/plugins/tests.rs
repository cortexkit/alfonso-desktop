use std::future::{Future, ready};
use std::task::{Context, Poll, Waker};

use serde_json::{Value, json};

use super::*;
use crate::wire::cloud_catalog::Reply;

mod confirmed;
mod signed;

const NOTION: &str = "@cortexkit/plugin-notion";
const DRIVE: &str = "@cortexkit/plugin-drive";
const AGENT: &str = "agent_0000000000000001";

/// Service Connections' recorded list (`fixtures/plugin-access-v1.8`) of two
/// installed plugins, Notion's granted.
fn listed() -> Vec<Access> {
    let set: Value = serde_json::from_str(fixture!("plugin-access-v1.8/list.json")).unwrap();
    wire::listed(set["granted"].to_string().as_bytes()).expect("the pinned list")
}

fn package(name: &str, summary: &str, counts: Option<(u64, u64)>) -> Package {
    let mut row = json!({
        "name": name,
        "kind": "plugin",
        "latest_version": "1.0.0",
        "summary": summary,
        "first_party": true,
        "published_at": "2026-01-01T00:00:00Z",
    });
    if let Some((reads, writes)) = counts {
        row["plugin"] = json!({"reads": reads, "writes": writes});
    }
    serde_json::from_value(row).unwrap()
}

/// A directory whose Notion entry names Notion's plugin.
fn directory() -> Directory {
    let entry = |id: &str, name: &str, plugin: Option<&str>| {
        json!({
            "id": id, "seq": 1, "status": "active", "state": "listed",
            "name": name, "summary": "", "plugin": plugin,
            "connect": {"url": "https://example.com/mcp", "auth": {"method": "oauth"}},
        })
    };
    let body = json!({
        "entries": [entry("notion", "Notion", Some(NOTION)), entry("sentry", "Sentry", None)],
        "next_cursor": "v1.1",
    });
    let mut directory = Directory::default();
    let read = directory.read(|_| {
        ready(Ok(Reply {
            status: 200,
            etag: None,
            body: body.to_string().into_bytes(),
        }))
    });
    match std::pin::pin!(read).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(result) => result.expect("the directory reads"),
        Poll::Pending => unreachable!("the answer is at hand"),
    }
    directory
}

fn rows(section: &Section) -> &[PluginRow] {
    match &section.body {
        Body::Rows(rows) => rows,
        other => panic!("rows expected, got {other:?}"),
    }
}

fn read(list: &[Access]) -> Read<'_> {
    Read {
        list: Some(list),
        failed: None,
        place: Place::Here,
    }
}

#[test]
fn before_a_read_and_for_an_alfonso_elsewhere_nothing_is_listed() {
    let directory = Directory::default();
    let catalog = Catalog {
        packages: None,
        directory: &directory,
        connected: &[],
    };
    let switches = Switches::default();
    let unread = Read {
        list: None,
        failed: None,
        place: Place::Here,
    };
    let shown = section(&unread, &catalog, &switches);
    assert_eq!(shown.body, Body::Unread(NOT_READ_YET.into()));
    assert_eq!(shown.count, None);
    let failed = Read {
        failed: Some("Service Connections isn\u{2019}t running right now."),
        ..unread
    };
    assert_eq!(
        section(&failed, &catalog, &switches).body,
        Body::Unread("Service Connections isn\u{2019}t running right now.".into())
    );
    let list = listed();
    let elsewhere = Read {
        place: Place::Elsewhere,
        ..read(&list)
    };
    assert_eq!(
        section(&elsewhere, &catalog, &switches).body,
        Body::Unread(NOT_READ_YET.into()),
        "this computer's list doesn't tell another computer's plugins"
    );
}

#[test]
fn an_empty_list_says_none_is_installed() {
    let directory = Directory::default();
    let catalog = Catalog {
        packages: None,
        directory: &directory,
        connected: &[],
    };
    let shown = section(&read(&[]), &catalog, &Switches::default());
    assert_eq!(shown.body, Body::NoneInstalled);
    assert_eq!(shown.count, None);
}

/// The name in Service Connections' own list (its next version's) stands where
/// the app would show the package's short name: with nothing in the Catalog,
/// and for a plugin on a paired computer. A name from the Catalog stays first.
#[test]
fn a_plugin_the_catalog_does_not_name_has_the_name_of_its_list() {
    let set: Value = serde_json::from_str(fixture!("plugin-access-v1.14/list.json")).unwrap();
    let list = wire::listed(set["granted"].to_string().as_bytes()).unwrap();
    let mut titled = package(DRIVE, "", None);
    titled.title = Some("Drive".into());
    let (none, notion) = (Directory::default(), directory());
    let studio = Place::Paired {
        name: Some("Studio"),
        switchable: true,
    };
    let titles = |packages: &[Package], directory: &Directory, place| -> Vec<String> {
        let catalog = Catalog {
            packages: Some(packages),
            directory,
            connected: &[],
        };
        let read = Read {
            place,
            ..read(&list)
        };
        let shown = section(&read, &catalog, &Switches::default());
        rows(&shown).iter().map(|row| row.title.clone()).collect()
    };
    let own = ["Drive files", "Notion workspace"];
    assert_eq!(titles(&[], &none, Place::Here), own);
    let untitled = package(DRIVE, "Reads files.", None);
    assert_eq!(titles(&[untitled], &none, Place::Here), own);
    assert_eq!(titles(std::slice::from_ref(&titled), &notion, studio), own);
    assert_eq!(titles(&[titled], &notion, Place::Here), ["Drive", "Notion"]);
}

/// A title is the one the catalog's row gives, then the directory's name for
/// the service whose plugin it is, otherwise the package's short name; the line is the catalog's
/// description and counts, with dashes for counts the catalog doesn't give.
#[test]
fn rows_take_their_words_from_the_directory_and_the_catalog() {
    let list = listed();
    let directory = directory();
    let packages = [
        package(NOTION, "Read and update Notion pages.", Some((4, 3))),
        package(DRIVE, "Find files.", None),
    ];
    let catalog = Catalog {
        packages: Some(&packages),
        directory: &directory,
        connected: &[],
    };
    let shown = section(&read(&list), &catalog, &Switches::default());
    assert_eq!(shown.count.as_deref(), Some("1 of 2 on"));
    let [drive, notion] = rows(&shown) else {
        panic!("two rows")
    };
    assert_eq!(
        (drive.title.as_str(), drive.line.as_deref(), drive.check),
        (
            "plugin-drive",
            Some("Find files. Reads \u{2013} \u{b7} Changes \u{2013}"),
            Check::Off
        )
    );
    assert_eq!(
        (notion.title.as_str(), notion.line.as_deref(), notion.check),
        (
            "Notion",
            Some("Read and update Notion pages. Reads 4 \u{b7} Changes 3"),
            Check::On
        )
    );
    assert!(drive.checkable && notion.checkable);
    assert!(drive.opens && notion.opens, "each opens in the Catalog");
    // The package's own title names it, with or without a directory.
    let mut titled = packages.clone();
    titled[0].title = Some("Notion workspace".into());
    titled[1].title = Some("Google Drive".into());
    for directory in [&directory, &Directory::default()] {
        let catalog = Catalog {
            packages: Some(&titled),
            directory,
            connected: &[],
        };
        let shown = section(&read(&list), &catalog, &Switches::default());
        let titles: Vec<&str> = rows(&shown).iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["Google Drive", "Notion workspace"]);
    }
    // Before the catalog's list answers: the short name and dashes.
    let unknown = Catalog {
        packages: None,
        directory: &Directory::default(),
        connected: &[],
    };
    let shown = section(&read(&list), &unknown, &Switches::default());
    assert_eq!(rows(&shown)[1].title, "plugin-notion");
    assert_eq!(rows(&shown)[1].line.as_deref(), Some(NO_COUNTS));
}

/// A plugin whose server names its tools has no counts and no dashes in
/// their place. Its row says what the catalog says of it, and that it is
/// connected once it is, but nothing of its tools: with neither to say, it
/// has no line. A plugin with counts keeps them either way, and one on a
/// paired computer has no line.
#[test]
fn a_plugin_whose_server_names_its_tools_says_nothing_of_them() {
    let list = listed();
    let line = |summary: &str, connected: &[&str], place: Place<'_>| {
        let mut notion = package(NOTION, summary, None);
        notion.plugin = Some(serde_json::from_value(json!({"tools": "from_server"})).unwrap());
        let packages = [notion, package(DRIVE, "Find files.", Some((2, 1)))];
        let catalog = Catalog {
            packages: Some(&packages),
            directory: &Directory::default(),
            connected,
        };
        let read = Read {
            place,
            ..read(&list)
        };
        let shown = section(&read, &catalog, &Switches::default());
        let [drive, notion] = rows(&shown) else {
            panic!("two rows")
        };
        let counts = (place == Place::Here).then_some("Find files. Reads 2 \u{b7} Changes 1");
        assert_eq!(drive.line.as_deref(), counts);
        notion.line.clone()
    };
    let words = "Read and update Notion pages.";
    for summary in ["", "  "] {
        assert_eq!(line(summary, &[DRIVE], Place::Here), None);
        assert_eq!(
            line(summary, &[NOTION], Place::Here).as_deref(),
            Some("Connected")
        );
    }
    assert_eq!(line(words, &[], Place::Here).as_deref(), Some(words));
    assert_eq!(
        line(words, &[DRIVE, NOTION], Place::Here).as_deref(),
        Some("Read and update Notion pages. Connected")
    );
    assert_eq!(line(words, &[NOTION], studio(true)), None);
}

/// Switching a plugin on only changes the draft: its row is tinted, says
/// Save will ask this computer to confirm, and counts as on. Switching it
/// back is no change.
#[test]
fn a_switch_changes_only_the_draft() {
    let list = listed();
    let directory = Directory::default();
    let catalog = Catalog {
        packages: None,
        directory: &directory,
        connected: &[],
    };
    let mut switches = Switches::default();
    assert!(switches.toggle(&list, DRIVE));
    assert_eq!(
        switches.changes(Some(&list), Servers::NONE),
        [Switch {
            package: DRIVE.into(),
            on: true,
            server: ServerDigest::None,
            signed: None,
        }]
    );
    let shown = section(&read(&list), &catalog, &switches);
    assert_eq!(shown.count.as_deref(), Some("2 of 2 on"));
    let drive = &rows(&shown)[0];
    assert!(drive.changed);
    assert_eq!(drive.check, Check::On);
    assert_eq!(
        drive.confirm.as_deref(),
        Some("Saving asks you to verify it\u{2019}s you before plugin-drive can be used.")
    );
    assert!(switches.toggle(&list, NOTION), "turning one off");
    let shown = section(&read(&list), &catalog, &switches);
    let notion = &rows(&shown)[1];
    assert!(notion.changed);
    assert_eq!(
        notion.confirm, None,
        "turning off needs no extra prompt here"
    );
    assert!(switches.toggle(&list, DRIVE));
    assert!(switches.toggle(&list, NOTION));
    assert!(switches.changes(Some(&list), Servers::NONE).is_empty());
    assert_eq!(switches.pending(Some(&list)), PluginSave::default());
    assert!(!switches.toggle(&list, "@cortexkit/not-listed"));
}

/// A time-limited permission can remain after the switch is off. Its
/// Permissions row names the removal, not a second switch in Plugins.
#[test]
fn a_partial_grant_is_off_and_only_permissions_can_remove_its_row() {
    use crate::wire::permissions;
    let bytes = fixture!("plugin-access-v1.8/list-partial-grant.json");
    let partial: Value = serde_json::from_str(bytes).unwrap();
    let listed = wire::listed(bytes.as_bytes()).unwrap();
    let directory = directory();
    let catalog = Catalog {
        packages: None,
        directory: &directory,
        connected: &[],
    };
    let mut switches = Switches::default();
    let shown = section(&read(&listed), &catalog, &switches);
    let [notion] = rows(&shown) else {
        panic!("one installed plugin")
    };
    assert_eq!(notion.check, Check::Off);
    assert!(notion.checkable);
    assert!(switches.changes(Some(&listed), Servers::NONE).is_empty());
    assert!(switches.toggle(&listed, NOTION));
    assert_eq!(
        switches.changes(Some(&listed), Servers::NONE),
        [Switch {
            package: NOTION.into(),
            on: true,
            server: ServerDigest::None,
            signed: None,
        }]
    );

    // Both recordings use the same permission id. Put the recorded row
    // in the list envelope that Approvals supplies to the app.
    let pair: Value =
        serde_json::from_str(fixture!("plugin-access-v1.8/list-two-grants.json")).unwrap();
    let id = partial["result"]["plugins"][0]["permission_id"]
        .as_str()
        .unwrap();
    assert_eq!(pair["permission_before"]["id"], id);
    let inventory = json!({
        "modules": [{"module": "plexus", "status": "ok", "grants": [pair["permission_before"]]}],
        "version": "partial-grant",
    });
    let mut held = permissions::Permissions::default();
    held.apply_read(permissions::inventory(&inventory));
    let grant = &held.inventory.as_ref().unwrap().grants[0];
    assert!(crate::panes::permissions::revocable(&held, grant));
    assert_eq!(
        permissions::revoke_params(grant),
        json!({"module":"plexus","id":id})
    );
}

/// A refused or declined check leaves the plugin off, says so on its row,
/// and lets the person switch it again; a call on its way holds its switch.
#[test]
fn a_declined_check_leaves_the_plugin_off_and_says_so() {
    let list = listed();
    let directory = Directory::default();
    let catalog = Catalog {
        packages: None,
        directory: &directory,
        connected: &[],
    };
    let mut switches = Switches::default();
    switches.toggle(&list, DRIVE);
    let sent = switches.changes(Some(&list), Servers::NONE);
    switches.start(&sent);
    assert!(switches.sending());
    assert!(
        !rows(&section(&read(&list), &catalog, &switches))[0].checkable,
        "its call is on its way"
    );
    assert!(!switches.toggle(&list, DRIVE));
    assert_eq!(
        switches.finish_after(&sent[0], Err(Refusal::Declined), 0),
        Some(false)
    );
    assert_eq!(
        switches.finish_after(&sent[0], Ok(State::Granted), 0),
        None,
        "answered once"
    );
    let drive = rows(&section(&read(&list), &catalog, &switches))[0].clone();
    assert_eq!(drive.check, Check::Off);
    assert!(!drive.changed);
    assert_eq!(
        drive.refused.as_deref(),
        Some("Verifying it\u{2019}s you didn\u{2019}t complete, so plugin-drive stays off.")
    );
    assert!(switches.changes(Some(&list), Servers::NONE).is_empty());
    assert!(switches.toggle(&list, DRIVE), "switched again");
    assert_eq!(
        rows(&section(&read(&list), &catalog, &switches))[0].refused,
        None
    );
}

#[test]
fn an_accepted_switch_holds_until_the_list_shows_it() {
    let list = listed();
    let mut switches = Switches::default();
    switches.toggle(&list, DRIVE);
    let sent = switches.changes(Some(&list), Servers::NONE);
    switches.start(&sent);
    assert_eq!(
        switches.finish_after(&sent[0], Ok(State::Granted), 0),
        Some(true)
    );
    assert!(!switches.sending());
    assert_eq!(switches.on(&list[0]), Some(true));
    let mut after = list.clone();
    after[0].state = State::Granted;
    assert!(switches.changes(Some(&after), Servers::NONE).is_empty());
}

/// A state this app doesn't know shows its plugin with a switch the person
/// can't change.
#[test]
fn an_unknown_state_cant_be_switched() {
    let list = vec![Access {
        package: NOTION.into(),
        state: State::Other,
        shared: false,
        title: None,
        record: None,
    }];
    let directory = Directory::default();
    let catalog = Catalog {
        packages: None,
        directory: &directory,
        connected: &[],
    };
    let mut switches = Switches::default();
    assert!(!switches.toggle(&list, NOTION));
    let shown = section(&read(&list), &catalog, &switches);
    assert_eq!(shown.count.as_deref(), Some("0 of 1 on"));
    let row = &rows(&shown)[0];
    assert_eq!((row.check, row.checkable), (Check::Greyed, false));
}

#[test]
fn every_refusal_has_its_own_words() {
    let title = "Google Drive";
    for (refusal, on, words) in [
        (
            Refusal::Declined,
            true,
            "Verifying it\u{2019}s you didn\u{2019}t complete, so Google Drive stays off.",
        ),
        (
            Refusal::CheckIncomplete,
            true,
            "Verifying it\u{2019}s you didn\u{2019}t complete, so Google Drive stays off.",
        ),
        (
            Refusal::CheckIncomplete,
            false,
            "Verifying it\u{2019}s you didn\u{2019}t complete, so Google Drive stays on.",
        ),
        (
            Refusal::NotInstalled,
            true,
            "Google Drive isn\u{2019}t installed on this computer any more, so it stays off.",
        ),
        (
            Refusal::InstallChanged,
            true,
            "Google Drive changed in the meantime, so it stays off. Save again to use it as it is now.",
        ),
        (
            Refusal::NotWritten,
            false,
            "Service Connections couldn\u{2019}t save the change, so Google Drive stays on.",
        ),
        (
            Refusal::NotPrepared,
            true,
            "Couldn\u{2019}t prepare the permissions. Google Drive stays off.",
        ),
        (
            Refusal::GrantChanged,
            true,
            "Google Drive changed in the meantime, so it stays off. Save again to use it as it is now.",
        ),
        (
            Refusal::NotYet,
            true,
            "Service Connections can\u{2019}t take this yet, so Google Drive stays off for now.",
        ),
        (
            Refusal::Unreached("Service Connections can\u{2019}t be reached right now.".into()),
            true,
            "Service Connections can\u{2019}t be reached right now. Google Drive stays off.",
        ),
    ] {
        assert_eq!(refusal_words(&refusal, title, on), words);
    }
}

/// Prefrontal's batch alone is the operation it always was. With plugin
/// switches, one operation names every call the press sends, in order.
#[test]
fn one_press_authorizes_exactly_the_calls_it_sends() {
    let configure = crate::wire::agent_configuration::configure(AGENT, &[], 3, "key-1").unwrap();
    assert_eq!(save_operation(AGENT, None, &[]), None);
    assert_eq!(
        save_operation(AGENT, Some(&configure), &[]),
        Some(configure.operation())
    );
    let switches = [
        Switch {
            package: DRIVE.into(),
            on: true,
            server: ServerDigest::None,
            signed: None,
        },
        Switch {
            package: NOTION.into(),
            on: false,
            server: ServerDigest::None,
            signed: None,
        },
    ];
    let operation = save_operation(AGENT, Some(&configure), &switches).unwrap();
    assert_eq!(
        (operation.kind, operation.target.as_str()),
        (SAVE_KIND, AGENT)
    );
    let calls: Value = serde_json::from_str(&operation.choice).unwrap();
    assert_eq!(calls[0]["method"], "agent.configure");
    assert_eq!(
        calls[1],
        json!({"method": "plugin_access.grant", "params": {"agent_id": AGENT, "package": DRIVE}})
    );
    assert_eq!(
        calls[2],
        json!({"method": "plugin_access.revoke", "params": {"agent_id": AGENT, "package": NOTION}})
    );
    let alone = save_operation(AGENT, None, &switches[..1]).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&alone.choice).unwrap(),
        json!([{"method": "plugin_access.grant", "params": {"agent_id": AGENT, "package": DRIVE}}])
    );
}

fn studio(switchable: bool) -> Place<'static> {
    Place::Paired {
        name: Some("Studio"),
        switchable,
    }
}

/// A paired computer's rows come from its own list alone: the package's
/// short name, no description or counts and no way into this computer's
/// Catalog, even where this computer's catalog and directory know the
/// package.
#[test]
fn a_paired_computers_rows_take_nothing_from_this_computers_catalog() {
    let list = listed();
    let directory = directory();
    let packages = [
        package(NOTION, "Read and update Notion pages.", Some((4, 3))),
        package(DRIVE, "Find files.", Some((1, 1))),
    ];
    let catalog = Catalog {
        packages: Some(&packages),
        directory: &directory,
        connected: &[],
    };
    let there = Read {
        place: studio(true),
        ..read(&list)
    };
    let mut switches = Switches::default();
    let shown = section(&there, &catalog, &switches);
    assert_eq!(shown.count.as_deref(), Some("1 of 2 on"));
    let [drive, notion] = rows(&shown) else {
        panic!("two rows")
    };
    for (row, title, check) in [
        (drive, "plugin-drive", Check::Off),
        (notion, "plugin-notion", Check::On),
    ] {
        assert_eq!(
            (row.title.as_str(), row.line.as_deref(), row.check),
            (title, None, check)
        );
        assert!(row.checkable && !row.opens);
    }
    assert!(switches.toggle(&list, DRIVE));
    let drive = rows(&section(&there, &catalog, &switches))[0].clone();
    assert!(drive.changed);
    assert_eq!(
        drive.confirm.as_deref(),
        Some("Saving asks you to verify it\u{2019}s you before plugin-drive can be used."),
        "the check still runs on the device the person uses"
    );
}

/// Until a list read over the link and offers the computer shares now
/// answers, an earlier one stays in sight with every switch held.
#[test]
fn a_list_from_an_earlier_link_holds_every_switch() {
    let list = listed();
    let directory = Directory::default();
    let catalog = Catalog {
        packages: None,
        directory: &directory,
        connected: &[],
    };
    let mut switches = Switches::default();
    switches.toggle(&list, DRIVE);
    let shown = section(
        &Read {
            place: studio(false),
            ..read(&list)
        },
        &catalog,
        &switches,
    );
    assert!(rows(&shown).iter().all(|row| !row.checkable));
}

/// No plugin on the paired computer says so by its name, or as another
/// computer when it has none, with no Catalog to open; a failed read there
/// says why, as on this computer.
#[test]
fn a_paired_computer_with_none_installed_or_unread_says_so() {
    let directory = Directory::default();
    let catalog = Catalog {
        packages: None,
        directory: &directory,
        connected: &[],
    };
    let switches = Switches::default();
    let shown = section(
        &Read {
            place: studio(true),
            ..read(&[])
        },
        &catalog,
        &switches,
    );
    assert_eq!(shown.body, Body::NoneThere);
    assert_eq!(shown.count, None);
    for name in [None, Some(""), Some("  ")] {
        let unnamed = Place::Paired {
            name,
            switchable: true,
        };
        let shown = section(
            &Read {
                place: unnamed,
                ..read(&[])
            },
            &catalog,
            &switches,
        );
        assert_eq!(shown.body, Body::NoneThere);
    }
    let failed = Read {
        list: None,
        failed: Some("Service Connections can\u{2019}t be reached right now."),
        place: studio(true),
    };
    assert_eq!(
        section(&failed, &catalog, &switches).body,
        Body::Unread("Service Connections can\u{2019}t be reached right now.".into())
    );
}

/// Where a refusal says where the plugin is installed, or whose Service
/// Connections turned the app away, a switch sent to a paired computer
/// names that computer; every other refusal reads as on this computer.
#[test]
fn a_paired_refusal_names_the_computer_it_came_from() {
    let title = "plugin-drive";
    for (name, refusal, words) in [
        (
            Some("Studio"),
            Refusal::NotInstalled,
            "plugin-drive isn\u{2019}t installed on Studio any more, so it stays off.",
        ),
        (
            None,
            Refusal::NotInstalled,
            "plugin-drive isn\u{2019}t installed on another computer any more, so it stays off.",
        ),
        (
            Some("Studio"),
            Refusal::NotAdmitted,
            "Studio didn\u{2019}t let this app switch plugins, so plugin-drive stays off.",
        ),
        (
            None,
            Refusal::NotAdmitted,
            "Another computer didn\u{2019}t let this app switch plugins, so plugin-drive stays off.",
        ),
        (
            Some("Studio"),
            Refusal::Declined,
            "Verifying it\u{2019}s you didn\u{2019}t complete, so plugin-drive stays off.",
        ),
    ] {
        assert_eq!(refusal_words_on(&refusal, title, true, name), words);
    }
    let list = listed();
    let directory = Directory::default();
    let catalog = Catalog {
        packages: None,
        directory: &directory,
        connected: &[],
    };
    let mut switches = Switches::default();
    switches.toggle(&list, DRIVE);
    let sent = switches.changes(Some(&list), Servers::NONE);
    switches.start(&sent);
    switches.finish_after(&sent[0], Err(Refusal::NotInstalled), 0);
    let shown = section(
        &Read {
            place: studio(true),
            ..read(&list)
        },
        &catalog,
        &switches,
    );
    assert_eq!(
        rows(&shown)[0].refused.as_deref(),
        Some("plugin-drive isn\u{2019}t installed on Studio any more, so it stays off.")
    );
}

const FILES: &str = "@local/plugin-acme-files";

/// The overview Service Connections recorded with one added local server,
/// whose plugin is `FILES`.
fn local_overview() -> Overview {
    crate::wire::connections::decode_overview(fixture_bytes!(
        "connections-local-mcp-v1.6/overview.json"
    ))
    .expect("the pinned overview")
}

fn off(package: &str) -> Access {
    Access {
        package: package.into(),
        state: State::None,
        shared: false,
        title: None,
        record: None,
    }
}

/// A grant of a local server's plugin names the digest the overview the
/// person saw gives for that server, exactly as Service Connections
/// recorded the request; a plugin served from an address names none, and
/// neither does a revoke. The press names the same calls.
#[test]
fn a_local_servers_grant_names_the_digest_seen_and_a_remote_one_none() {
    let recorded: Value =
        serde_json::from_str(fixture!("connections-local-mcp-v1.6/grant.json")).unwrap();
    let agent = "local-picks-ada";
    let overview = local_overview();
    let list = vec![
        off(FILES),
        off(DRIVE),
        Access {
            package: NOTION.into(),
            state: State::Granted,
            shared: false,
            title: None,
            record: None,
        },
    ];
    let mut switches = Switches::default();
    for package in [FILES, DRIVE, NOTION] {
        assert!(switches.toggle(&list, package), "{package}");
    }
    let sent = switches.changes(Some(&list), Servers::of(Some(&overview)));
    let digest = recorded["accepted"]["request"]["params"]["server_digest"]
        .as_str()
        .unwrap();
    assert_eq!(
        sent.iter().map(|switch| &switch.server).collect::<Vec<_>>(),
        [
            &ServerDigest::Seen(digest.into()),
            &ServerDigest::None,
            &ServerDigest::None
        ]
    );
    assert!(sent.iter().all(Switch::sendable));
    let bodies: Vec<Value> = sent
        .iter()
        .map(|switch| serde_json::from_slice(&switch.request(agent).body()).unwrap())
        .collect();
    assert_eq!(bodies[0], recorded["accepted"]["request"]);
    assert_eq!(
        bodies[1],
        json!({"method": "plugin_access.grant", "params": {"agent_id": agent, "package": DRIVE}})
    );
    assert_eq!(
        bodies[2],
        json!({"method": "plugin_access.revoke", "params": {"agent_id": agent, "package": NOTION}})
    );
    let operation = save_operation(agent, None, &sent).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&operation.choice).unwrap(),
        Value::Array(bodies)
    );
}

/// A plugin that is, or may be, a local server's, with no digest in the
/// overview the person saw, is held back: its grant is no call of the
/// press, and its row says the program can't be checked. Turning it off
/// needs no digest.
#[test]
fn a_local_server_without_a_digest_seen_is_held_back() {
    let overview = local_overview();
    let servers = Servers::of(Some(&overview));
    assert_eq!(
        Servers::NONE.digest(FILES),
        ServerDigest::Unknown,
        "no overview read"
    );
    assert_eq!(Servers::NONE.digest(DRIVE), ServerDigest::None);
    assert_eq!(
        servers.digest("@local/plugin-acme-other"),
        ServerDigest::Unknown,
        "a server the person added that no row describes"
    );
    assert_eq!(
        servers.digest(DRIVE),
        ServerDigest::None,
        "a catalog plugin"
    );
    let mut without = overview.clone();
    without.connections[0].server_digest = None;
    assert_eq!(
        Servers::of(Some(&without)).digest(FILES),
        ServerDigest::Unknown
    );
    without.connections[0].server_digest = Some(String::new());
    assert_eq!(
        Servers::of(Some(&without)).digest(FILES),
        ServerDigest::Unknown
    );
    let mut twice = overview.clone();
    let mut other = twice.connections[0].clone();
    other.connection_id = "plugin-added__acme_files_2".into();
    other.kind = None;
    twice.connections.push(other.clone());
    assert_eq!(
        Servers::of(Some(&twice)).digest(FILES),
        ServerDigest::Unknown,
        "a local row that isn't the plugin's only one"
    );
    // A server the person added at an address holds an `@local/` package
    // too, and names no digest.
    let remote = Overview {
        connections: vec![other],
        ..overview.clone()
    };
    assert_eq!(Servers::of(Some(&remote)).digest(FILES), ServerDigest::None);

    let list = vec![off(FILES), off(DRIVE)];
    let mut switches = Switches::default();
    switches.toggle(&list, FILES);
    switches.toggle(&list, DRIVE);
    let sent = switches.changes(Some(&list), Servers::NONE);
    assert!(!sent[0].sendable() && sent[1].sendable());
    assert_eq!(
        save_operation(AGENT, None, &sent[..1]),
        None,
        "a held grant is no call"
    );
    let operation = save_operation(AGENT, None, &sent).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&operation.choice).unwrap(),
        json!([{"method": "plugin_access.grant", "params": {"agent_id": AGENT, "package": DRIVE}}])
    );
    switches.hold_back(&sent[0], Refusal::ServerUnchecked);
    assert!(!switches.sending());
    let directory = Directory::default();
    let catalog = Catalog {
        packages: None,
        directory: &directory,
        connected: &[],
    };
    let files = rows(&section(&read(&list), &catalog, &switches))[0].clone();
    assert_eq!(files.check, Check::Off);
    assert_eq!(
        files.refused.as_deref(),
        Some(
            "This computer couldn\u{2019}t check the program behind plugin-acme-files, so it stays off. Save again in a moment."
        )
    );

    // Granted, turning it off names no server, whatever the overview.
    let granted = vec![Access {
        package: FILES.into(),
        state: State::Granted,
        shared: false,
        title: None,
        record: None,
    }];
    let mut switches = Switches::default();
    switches.toggle(&granted, FILES);
    let sent = switches.changes(Some(&granted), Servers::NONE);
    assert_eq!(sent[0].server, ServerDigest::None);
    assert!(sent[0].sendable());
}

#[test]
fn a_local_servers_refusals_have_their_own_words() {
    assert_eq!(
        refusal_words(&Refusal::ServerChanged, "Files", true),
        "The program behind Files changed since you saw it, so it stays off. Check it in the Catalog, then save again."
    );
    assert_eq!(
        refusal_words(&Refusal::ServerUnchecked, "Files", true),
        "This computer couldn\u{2019}t check the program behind Files, so it stays off. Save again in a moment."
    );
    assert_eq!(
        refusal_words_on(&Refusal::ServerUnchecked, "Files", true, Some("Studio")),
        "The program behind Files on Studio can\u{2019}t be checked from here, so it stays off."
    );
}
