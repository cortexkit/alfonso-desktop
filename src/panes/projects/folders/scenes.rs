//! Pictures of the Project form's new folder choices, each named
//! `projects-folder-<state>` after the state it draws.
//!
//! The form is the one the Bakehouse workspace's Add a project… opens, on
//! Studio (this computer) or on Workshop, a paired Windows computer, as the
//! placement scenes pair them. Every read the state needs is answered here
//! through the same calls the window's own answers go through: the GitHub
//! accounts and repositories, the workspace's folder, and a job's start, status
//! and the list read after it. The answers are made for the pictures; nothing
//! here reads, sends or saves, and no Add is pressed.

use alfonso_core::panes::projects::folders::{
    StartWith,
    draft::Refusal,
    jobs::{Attempt, Demand},
    root::{Parent, Root},
    vault::Call,
};
use alfonso_core::wire::outbox;
use alfonso_core::wire::projects::{
    Listing,
    folder_jobs::{
        Added, Answer, Contents, Counts, FailReason, JobState, JobStatus, Started, Unconfirmed,
    },
    github::{AccountType, Declined, Installation, Page, Read, Repository, Transport},
};
use rune::{TextEdit, Tx};
use serde_json::json;

use super::super::places_scenes::{WORKSHOP, adding, offline, on};
use super::super::scenes::CK;
use super::*;

/// Registered in `scene_table.rs`. Every one needs `--sample`, as the
/// placement pictures do.
pub(crate) const FOLDER_SCENES: &[crate::Scene] = &[
    ("projects-folder-source", |s| offline(s, source)),
    ("projects-folder-empty", |s| offline(s, empty)),
    ("projects-folder-parent", |s| offline(s, parent)),
    ("projects-folder-github", |s| offline(s, github)),
    ("projects-folder-offline", |s| offline(s, github_off)),
    ("projects-folder-public", |s| offline(s, public)),
    ("projects-folder-remote", |s| offline(s, remote)),
    ("projects-folder-progress", |s| offline(s, progress)),
    ("projects-folder-done", |s| offline(s, done)),
    ("projects-folder-cancelled", |s| offline(s, cancelled)),
    ("projects-folder-exists", |s| offline(s, exists)),
    ("projects-folder-duplicate", |s| offline(s, duplicate)),
    ("projects-folder-declined", |s| offline(s, declined)),
    ("projects-folder-cannot-ask", |s| offline(s, cannot_ask)),
    ("projects-folder-private", |s| offline(s, private)),
    ("projects-folder-none", |s| offline(s, none)),
    ("projects-folder-git-accounts", |s| offline(s, git_accounts)),
    ("projects-folder-git-access", |s| offline(s, git_access)),
    ("projects-folder-git-first", |s| offline(s, git_first)),
    ("projects-folder-git-last", |s| offline(s, git_last)),
    ("projects-folder-git-none", |s| offline(s, git_none)),
    ("projects-folder-git-account", |s| offline(s, git_account)),
    ("projects-folder-git-wait", |s| offline(s, git_wait)),
    ("projects-folder-git-trust", |s| offline(s, git_trust)),
    ("projects-folder-github-connect", |s| {
        offline(s, |s| connection(s, Connection::NotConnected))
    }),
    ("projects-folder-github-waiting", |s| {
        offline(s, |s| connection(s, Connection::Waiting))
    }),
    ("projects-folder-github-refused", |s| {
        offline(s, |s| {
            connection(s, crate::source::connect_github::missing_sign_in())
        })
    }),
    ("projects-folder-github-already", |s| offline(s, already)),
];

use alfonso_core::sign_ins::connect_github::State as Connection;

fn connection(s: &mut App, state: Connection) {
    s.windows.scene_mut().gate.look_only();
    git_none(s);
    name(s, GARDEN);
    s.data.github_connection.state = state;
}

/// studio-labs/garden chosen, which a project of the list has already.
fn already(s: &mut App) {
    github(s);
    for agent in &mut s.model.agents {
        if let Some(repository) = agent
            .reference_project
            .as_mut()
            .and_then(|project| project.repository.as_mut())
            .filter(|repository| repository.name == "bakery-kitchen")
        {
            repository.owner = "Studio-Labs".into();
            repository.name = "garden".into();
        }
    }
}

/// The public address the pictures clone, and the name it suggests.
const ADDRESS: &str = "https://example.org/studio/garden.git";
const GARDEN: &str = "garden";
/// The GitHub accounts the pictures' vault lists, by installation id.
const STUDIO_LABS: u64 = 7;
const OAK_STUDIO: u64 = 9;
/// The account this desktop is joined to in the pictures on Workshop.
const JOINED: &str = "desk-fingerprint";

/// The form on Studio, emptied, with `start` picked from Start with.
fn studio(s: &mut App, start: StartWith) {
    adding(s);
    with_form(s, |form| {
        form.project_name = TextEdit::default();
        form.project_folder = None;
        form.git = None;
        form.no_folder = start == StartWith::NoFolder;
        form.new.draft.set_start(start);
    });
    let caller = principal(s);
    with_form(s, |form| {
        form.new.caller = caller;
        // The picture has no connection to this computer's daemon; Add is
        // drawn as it is while connected, and a press sends nothing.
        form.new.pictured = true;
    });
}

/// The form on Workshop, with `start` picked, for this desktop joined to
/// a CortexKit account, which a paired computer's new folders need.
fn workshop(s: &mut App, start: StartWith) {
    adding(s);
    crate::source::desktop_account::Driver::scene_joined(s, JOINED);
    on(s, WORKSHOP, |form| {
        form.project_name = TextEdit::default();
        form.project_folder = None;
        form.git = None;
        form.new.draft.set_start(start);
    });
    let caller = principal(s);
    with_form(s, |form| form.new.caller = caller);
}

fn with_form(s: &mut App, change: impl FnOnce(&mut Form)) {
    if let Some(form) = s.panes.projects.form.as_mut() {
        change(form);
    }
}

/// The Name field, typed.
fn name(s: &mut App, name: &str) {
    with_form(s, |form| {
        form.new.name = TextEdit::new(name);
        form.new.draft.edit_name(name);
    });
}

/// The Address field, typed: the name follows it.
fn address(s: &mut App) {
    with_form(s, |form| {
        form.new.address = TextEdit::new(ADDRESS);
        form.new.draft.edit_address(ADDRESS);
        follow_name(&mut form.new);
    });
}

/// The pane the form is open in.
fn pane(s: &App) -> u64 {
    s.panes.projects.form.as_ref().map_or(0, |form| form.pane)
}

/// Existing folder, with Start with open over the form.
fn source(s: &mut App) {
    studio(s, StartWith::ExistingFolder);
    let pane = pane(s);
    start_menu(s, pane, &mut Tx::default());
}

/// New empty folder, named notes.
fn empty(s: &mut App) {
    studio(s, StartWith::NewEmptyFolder);
    name(s, "notes");
}

/// New empty folder in a workspace whose folder the fresh read found
/// missing: the form asks for one.
fn parent(s: &mut App) {
    empty(s);
    if let Some((_, Some(listing))) = s.data.projects.form_list.as_mut() {
        for row in listing.workspaces.iter_mut().flatten() {
            if row.workspace_id.as_deref() == Some(CK) {
                row.root = Some(None);
            }
        }
    }
    with_form(s, |form| {
        let mut parent = Parent::refresh(form.read);
        parent.read(form.read, Root::Missing);
        // The picker opens on Choose… only.
        parent.take_prompt();
        form.new.parent = Some(parent);
    });
}

fn installation(id: u64, login: &str, kind: AccountType, contents_read: bool) -> Installation {
    Installation {
        installation_id: id,
        account_login: login.into(),
        account_type: kind,
        contents_read,
    }
}

/// studio-labs, an organization; garden-dev, a person's own; and
/// oak-studio, which hasn't accepted the permission to read files.
fn accounts() -> Vec<Installation> {
    vec![
        installation(STUDIO_LABS, "studio-labs", AccountType::Organization, true),
        installation(8, "garden-dev", AccountType::User, true),
        installation(OAK_STUDIO, "oak-studio", AccountType::User, false),
    ]
}

fn repository(full_name: &str, private: bool) -> Repository {
    Repository {
        full_name: full_name.into(),
        default_branch: "main".into(),
        private,
    }
}

/// studio-labs's first page of repositories, and whether a further page
/// follows it.
fn first_page(more: bool) -> Page {
    Page {
        repositories: vec![
            repository("studio-labs/garden", true),
            repository("studio-labs/seeds", false),
        ],
        cursor: more.then(|| "page-2".into()),
    }
}

/// The form's own next vault read (the accounts, or else the first page of
/// the account chosen), answered with `answer` when it is for that read.
fn vault_read(s: &mut App, answer: VaultAnswer) {
    let Some(caller) = principal(s) else {
        return;
    };
    let now = crate::gate::now(s);
    let state = &mut *s.panes.projects;
    let Some(form) = state.form.as_mut() else {
        return;
    };
    let cooldowns = &mut state.folders.owner.cooldowns;
    let picker = &mut form.new.draft.github;
    let Some(out) = picker.next_read(&caller, cooldowns) else {
        return;
    };
    match (answer, out.call) {
        (VaultAnswer::Accounts(read), Call::Accounts) => {
            picker.answer_accounts(out.ticket, read, &caller, cooldowns, now);
        }
        (VaultAnswer::Repositories(read), Call::Repositories { .. }) => {
            picker.answer_repositories(out.ticket, read, &caller, cooldowns, now);
        }
        _ => {}
    }
}

/// GitHub repository picked, with the accounts read answered `read`.
fn github_read(s: &mut App, read: Read<Vec<Installation>>) {
    studio(s, StartWith::GithubRepository);
    vault_read(s, VaultAnswer::Accounts(read));
}

/// The accounts listed and studio-labs chosen, with its first page read.
fn studio_labs(s: &mut App, more: bool) {
    github_read(s, Read::Listed(accounts()));
    with_form(s, |form| {
        form.new.draft.choose_account(STUDIO_LABS);
    });
    vault_read(s, VaultAnswer::Repositories(Read::Listed(first_page(more))));
}

/// studio-labs/garden chosen: its name is suggested for the folder.
fn github(s: &mut App) {
    studio_labs(s, false);
    with_form(s, |form| {
        form.new.draft.choose_repository("studio-labs/garden");
        follow_name(&mut form.new);
    });
}

/// GitHub repository access is off on this computer.
fn github_off(s: &mut App) {
    github_read(s, Read::Declined(Declined::Unavailable));
}

/// Public HTTPS address, typed.
fn public(s: &mut App) {
    studio(s, StartWith::PublicAddress);
    address(s);
}

/// Public HTTPS address on Workshop, confirmed there.
fn remote(s: &mut App) {
    workshop(s, StartWith::PublicAddress);
    address(s);
}

/// A job on Workshop, started from the address, whose one status read
/// says `state`, with `counts` and `contents`.
fn job(s: &mut App, state: JobState, counts: Counts, contents: Option<Contents>) {
    remote(s);
    let Some(principal) = principal(s) else {
        return;
    };
    let Some(form) = s.panes.projects.form.as_ref() else {
        return;
    };
    let Ok(source) = form.new.draft.source() else {
        return;
    };
    let computer = computer(form);
    let key = outbox::new_id();
    let Some(attempt) = Attempt::new(&principal, computer.clone(), CK, GARDEN, source, &key) else {
        return;
    };
    let now = crate::gate::now(s);
    let owner = &mut s.panes.projects.folders.owner;
    if owner.dispatch(attempt).is_err() {
        return;
    }
    owner.answered(
        &computer,
        &key,
        Answer::Reply(Started {
            job_id: "job-garden".into(),
        }),
    );
    // The watch opens, then the job is read once.
    owner.demand(&principal, now);
    owner.watch_opened(&computer);
    let status = JobStatus {
        job_id: "job-garden".into(),
        state,
        counts,
        contents,
    };
    for demand in owner.demand(&principal, now) {
        if let Demand::Read(job) = demand {
            owner.job_read(&job, Answer::Reply(status.clone()), now);
        }
    }
    // A job done reads Workshop's list once, which shows the project.
    for demand in owner.demand(&principal, now) {
        if let Demand::Readback { job, read } = demand {
            owner.readback(&job, read, Some(&added_listing()));
        }
    }
}

/// Workshop's list once the garden project was added in Bakehouse.
fn added_listing() -> Listing {
    serde_json::from_value(json!({
        "workspaces": [{"workspaceId": CK, "name": "Bakehouse", "root": r"D:\Work\Projects"}],
        "projects": [{
            "projectId": "garden", "name": GARDEN, "workspaceId": CK,
            "roots": [r"D:\Work\Projects\garden"],
            "rootRecords": [{"root": r"D:\Work\Projects\garden", "approval": {"state": "approved"}}],
        }],
    }))
    .expect("a listing in the served shape")
}

/// Cloning, with 600 of 1,000 objects received.
fn progress(s: &mut App) {
    let counts = Counts {
        received_bytes: None,
        objects: Some(600),
        total_objects: Some(1000),
    };
    job(s, JobState::Cloning, counts, None);
}

/// Done, its folder holding links to submodules and large files.
fn done(s: &mut App) {
    let added = Added {
        project_id: "garden".into(),
        path: r"D:\Work\Projects\garden".into(),
    };
    let contents = Contents {
        has_submodules: true,
        has_lfs: true,
    };
    job(s, JobState::Done(added), Counts::default(), Some(contents));
}

fn cancelled(s: &mut App) {
    job(s, JobState::Cancelled, Counts::default(), None);
}

/// Studio refused the Add: a folder named notes is there already.
fn exists(s: &mut App) {
    empty(s);
    with_form(s, |form| form.new.draft.refused(Refusal::FolderExists));
}

fn duplicate(s: &mut App) {
    job(
        s,
        JobState::Failed(FailReason::RootKeyExists {
            project_id: Some(super::super::scenes::MC.into()),
        }),
        Counts::default(),
        None,
    );
    failed_job(s);
}

/// Nobody confirmed the Add: the form is as it was, with why under it.
fn declined(s: &mut App) {
    empty(s);
    with_form(s, |form| {
        form.new.note = Some(not_confirmed(Unconfirmed::Declined, None, None));
    });
}

/// The same where the computer can't ask, with the service's own advice.
fn cannot_ask(s: &mut App) {
    let mut description: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/server-describe-operator-prompt-v1/setup-required.json"
    ))
    .expect("the sample description");
    let prompt: Option<OperatorPrompt> =
        serde_json::from_value(description["operator_prompt"].take()).expect("its prompt");
    empty(s);
    with_form(s, |form| {
        form.new.note = Some(not_confirmed(Unconfirmed::CannotAsk, None, prompt.as_ref()));
    });
}

/// The clone asked for credentials: the address isn't public.
fn private(s: &mut App) {
    public(s);
    with_form(s, |form| form.new.draft.failed(&FailReason::UrlNotPublic));
}

/// No folder, for a project named Reading list.
fn none(s: &mut App) {
    studio(s, StartWith::NoFolder);
    with_form(s, |form| form.project_name = TextEdit::new("Reading list"));
}

/// The accounts listed, none chosen, with the GitHub App menu open.
fn git_accounts(s: &mut App) {
    github_read(s, Read::Listed(accounts()));
    let pane = pane(s);
    account_menu(s, pane, &mut Tx::default());
}

/// oak-studio chosen: it can't read files.
fn git_access(s: &mut App) {
    github_read(s, Read::Listed(accounts()));
    with_form(s, |form| {
        form.new.draft.choose_account(OAK_STUDIO);
    });
}

/// studio-labs's first page, with a further page, and the Repository menu
/// open.
fn git_first(s: &mut App) {
    studio_labs(s, true);
    let pane = pane(s);
    repository_menu(s, pane, &mut Tx::default());
}

/// Both of studio-labs's pages read, the last with no further page, and
/// the Repository menu open.
fn git_last(s: &mut App) {
    studio_labs(s, true);
    more_page(
        s,
        Read::Listed(Page {
            repositories: vec![repository("studio-labs/tools", false)],
            cursor: None,
        }),
    );
    let pane = pane(s);
    repository_menu(s, pane, &mut Tx::default());
}

/// More repositories… pressed, answered with `read`.
fn more_page(s: &mut App, read: Read<Page>) {
    let Some(caller) = principal(s) else {
        return;
    };
    let now = crate::gate::now(s);
    let state = &mut *s.panes.projects;
    let Some(form) = state.form.as_mut() else {
        return;
    };
    let cooldowns = &mut state.folders.owner.cooldowns;
    let picker = &mut form.new.draft.github;
    if let Some(out) = picker.more(&caller, cooldowns, now) {
        picker.answer_repositories(out.ticket, read, &caller, cooldowns, now);
    }
}

fn git_none(s: &mut App) {
    github_read(s, Read::Listed(Vec::new()));
}

fn git_account(s: &mut App) {
    github_read(s, Read::Declined(Declined::SignInRequired));
}

/// GitHub asked to wait a minute before the next page of studio-labs's
/// repositories.
fn git_wait(s: &mut App) {
    studio_labs(s, true);
    more_page(
        s,
        Read::Declined(Declined::RateLimited {
            retry_after: std::time::Duration::from_secs(60),
        }),
    );
}

fn git_trust(s: &mut App) {
    github_read(s, Read::Transport(Transport::NotTrusted));
}
