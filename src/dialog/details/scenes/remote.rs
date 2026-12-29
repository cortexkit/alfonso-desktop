//! Pictures of what this computer can change about an Alfonso that a paired
//! computer holds, one per panel: the rows at rest; the rows before approvals
//! are set up for that computer; choosing the computer to move it to; archiving
//! it with the account's backup keys; a holder that needs a password to protect
//! the file; and retiring it. Alba lives on Studio, whose project folders are
//! Linux paths.
//!
//! What Studio answers is its recorded replies, kept whole, with the picture's
//! Alfonso, project, folders and computers put in. Studio's link is a picture's
//! own (`offers::scene`): its catalog shares every operation and it sends
//! nothing. No path can be typed; the folder picker's own pictures are in
//! `browse.rs`.

use alfonso_core::approval_registration::{ConnectedDevices, Permission};
use alfonso_core::panes::approval_key::{KeyState, Remote};
use alfonso_core::panes::details_dialog::computer::{Origin, Picker};
use alfonso_core::panes::details_dialog::folders::remote::Asked;
use alfonso_core::panes::details_dialog::shown_source::{ComputerLink, Holder, ShownSource};
use alfonso_core::panes::details_dialog::{Page, Reading};
use alfonso_core::wire::archive::Targets;
use alfonso_core::wire::asks::Pending;
use alfonso_core::wire::bindings::{BindingState, Computer};
use alfonso_core::wire::snapshot::Update;
use alfonso_core::wire::{agent_details, agent_move, projects};
use rune::Tx;
use serde_json::{Value, json};

use super::elsewhere::{away, rename};
use super::{CLEAR, WORK, opened_mut, start};
use crate::dialog::agent_scenes;
use crate::shown::{Shown, ShownBy};
use crate::source::approval_key::View;
use crate::state::{App, SCENE};

/// The paired computer that holds the Alfonso, and the Alfonso's name, as
/// the panels give them.
const HOLDER: &str = "Studio";
const NAME: &str = "Alba";
/// The project's folders on Studio: where Alba starts, and one more.
const STARTS: &str = "/home/ada/Atlas";
const NOTES: &str = "/home/ada/Atlas-notes";
/// The other computers Studio lists, by member id: Office can take Alba,
/// and Laptop's memory module reads an older form of its data.
const OFFICE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const LAPTOP: &str = "cccccccccccccccccccccccccccccccc";

const ARCHIVE: &str = include_str!("../../../../fixtures/paired-app-actions-v1/archive.json");
const MOVE: &str = include_str!("../../../../fixtures/paired-app-actions-v1/move.json");
const ENUMERATE: &str = include_str!("../../../../fixtures/project-resolve-v1/enumerate.json");
const RESOLVE: &str = include_str!("../../../../fixtures/project-resolve-v1/resolve.json");

/// How Studio says it would protect an archive of Alba.
#[derive(Clone, Copy)]
pub(in crate::dialog::details) enum Protection {
    AccountKeys,
    Password,
}

/// The rows at rest: every change Studio shares, approvals set up.
pub(super) fn actions(s: &mut App) {
    story(s, true);
}

/// The rows before approvals are set up for Studio: the note offers the
/// setup, and the changes that need an approval are off.
pub(super) fn key(s: &mut App) {
    story(s, false);
}

/// Choosing where to move Alba: Studio's list of computers, read there,
/// with Office picked.
pub(super) fn moving(s: &mut App) {
    let Some((id, holder)) = story(s, true) else {
        return;
    };
    let Some(link) = s.data.computer_bindings.get(&holder.fingerprint) else {
        return;
    };
    let origin = Origin {
        link: ComputerLink {
            pair: holder.pair(),
            generation: link.number,
        },
        name: holder.name.clone(),
    };
    let targets = targets(&id, &holder.member, Protection::AccountKeys);
    // Studio's own list of moves, as recorded: none takes Alba away.
    let moves = agent_move::moves_listing(Ok(bytes(&recorded(MOVE, "agent.moves"))));
    let now = crate::gate::now(s);
    let Some(opened) = opened_mut(s, SCENE) else {
        return;
    };
    opened.change_page(Page::Computer(Picker::default()));
    opened.computer.open_holder_choice(origin);
    // The choice's two reads of Studio go out, then answer.
    opened.computer.reads_at(&id, true, true, now);
    opened.computer.listed(Ok(targets));
    opened.computer.checked(&id, moves);
    let Some(opened) = super::super::opened(s, SCENE) else {
        return;
    };
    let tiles = super::super::computer::tiles(s, opened);
    let Some(at) = tiles.iter().position(|tile| tile.member == OFFICE) else {
        return;
    };
    if let Some(opened) = opened_mut(s, SCENE)
        && let Page::Computer(picker) = &mut opened.page
    {
        picker.pick(&tiles, at);
    }
}

/// The archive's confirmation, with Studio protecting the file with the
/// account's backup keys.
pub(super) fn archive(s: &mut App) {
    archiving(s, Protection::AccountKeys);
}

/// The same, with Studio needing a password, which is never typed here.
pub(super) fn password(s: &mut App) {
    archiving(s, Protection::Password);
}

/// Retire's confirmation, with Studio's preview of Alba's open work.
pub(super) fn retire(s: &mut App) {
    retiring(s, Some(WORK), Protection::AccountKeys, true);
}

/// The same with nothing open on Studio, where archiving Alba there is
/// possible, so Archive instead is offered.
pub(super) fn retire_instead(s: &mut App) {
    retiring(s, Some(CLEAR), Protection::AccountKeys, true);
}

/// The details of Alba, held on Studio, read from there, its folders
/// listed and its start checked there. Returns Alba's id and Studio as
/// the details show it.
pub(in crate::dialog::details) fn story(
    s: &mut App,
    approvals_set_up: bool,
) -> Option<(String, Holder)> {
    start(s, false, false);
    let id = away(s, HOLDER, true)?;
    rename(s, &id, NAME);
    let BindingState::Bound(binding) = ShownBy::peek(&s.data.bindings).binding(&id) else {
        return None;
    };
    let Computer::Paired { fingerprint, .. } = &binding.computer else {
        return None;
    };
    let fingerprint = fingerprint.clone();
    let member = s.data.places.by_agent.get(&id)?.holder_box.clone()?;
    // A window's first poll hands the account's paired computers to the
    // lookup of links, and a picture's account has none. That poll runs
    // here, before this computer is paired with Studio, so that it can't
    // take Studio away again when the picture's first frame polls.
    crate::source::desktop_account::poll(s, &mut Tx::default());
    // This computer is paired with Studio, the computer the place names.
    s.data.links.account.paired = vec![alfonso_fed::PairedComputer {
        fingerprint: fingerprint.clone(),
        box_id: Some(member),
    }];
    crate::source::agent_dialogs::details::offers::scene(&mut s.data, &fingerprint);
    s.data
        .approval_keys
        .scene(&fingerprint, approvals(approvals_set_up));
    let ShownSource::Paired(holder) = s.data.shown_source(&id) else {
        return None;
    };
    folders(s, &id, &holder)?;
    Some((id, holder))
}

/// What this computer's key store and Studio's Connected Devices hold for
/// approvals: set up on both, or on neither.
fn approvals(set_up: bool) -> View {
    let ready = View {
        app: None,
        key: KeyState::Found {
            password_only: false,
        },
        remote: Remote::Registered { ours: true },
        devices: Some(ConnectedDevices::Registered),
        permission: Some(Permission::Eligible),
        permission_note: None,
        again_typed: None,
        vault: None,
        busy: None,
        setup_failure: None,
        turn_off_failure: None,
        typed: None,
        typed_expired: false,
    };
    if set_up {
        return ready;
    }
    View {
        key: KeyState::Missing,
        remote: Remote::None,
        devices: Some(ConnectedDevices::NotRegistered),
        permission: Some(Permission::Off),
        ..ready
    }
}

/// Studio's answers for the Folders row: Alba's project and the folder it
/// starts in, the project's two folders, and the start resolved to the
/// first, so only the second can be removed.
fn folders(s: &mut App, id: &str, holder: &Holder) -> Option<()> {
    let project = s.agent(id)?.project_id.clone()?;
    let detail = s.data.details.by_agent.get_mut(id)?;
    detail.project = Some(alfonso_core::references::Project {
        id: project.clone(),
        name: Some("Atlas".into()),
        repository: None,
    });
    detail.working_root = Some(STARTS.into());
    let roots = vec![STARTS.to_owned(), NOTES.to_owned()];
    let mut listed = recorded(ENUMERATE, "enumerate");
    let mut row = listed["result"]["projects"][0].clone();
    row["projectId"] = json!(project);
    row["name"] = json!("Atlas");
    row["roots"] = json!(roots);
    row["rootRecords"] = json!([]);
    listed["result"]["projects"] = json!([row]);
    let listing = projects::listing(&bytes(&listed)).expect("the recorded list");
    let mut resolved = recorded(RESOLVE, "resolve");
    resolved["result"]["projectId"] = json!(project);
    resolved["result"]["canonicalRoot"] = json!(STARTS);
    resolved["result"]["matchedRoot"] = json!(STARTS);
    let resolution = projects::resolution(&bytes(&resolved)).expect("the recorded resolution");
    let folders = &mut opened_mut(s, SCENE)?.folders;
    // Both reads of Studio go out, then answer.
    folders.start_reading_there();
    folders.listing = Reading::Read(listing);
    let request = folders.start_resolving(Asked {
        binding: holder.agent_binding,
        project,
        working: STARTS.into(),
        roots,
    })?;
    folders.finish_resolving(request, Ok(resolution));
    Some(())
}

/// The archive form, opened from the rows, with Studio's reads answered:
/// nothing open, and the file protected as `protection` says.
fn archiving(s: &mut App, protection: Protection) {
    let Some((id, holder)) = story(s, true) else {
        return;
    };
    super::super::archive::enter(s, &mut Tx::default());
    let work = open_work(CLEAR);
    let targets = targets(&id, &holder.member, protection);
    let Some(opened) = opened_mut(s, SCENE) else {
        return;
    };
    let phase = opened.phase;
    let Some(form) = opened.archive.as_mut() else {
        return;
    };
    // The form's two reads of Studio go out, then answer.
    form.begin_reads(&mut Vec::new(), &id, true, phase);
    form.work = Reading::Read(work.expect("the recorded open work"));
    form.finish_holder(&id, Ok(targets));
}

/// Retire's confirmation, with Studio's preview of the open work from the
/// recorded reply `work`, or a preview that went unanswered for none; its
/// protection as `protection` says; approvals set up as `approvals_set_up`
/// says; and Studio's own list of the asks waiting on the person.
pub(in crate::dialog::details) fn retiring(
    s: &mut App,
    work: Option<&str>,
    protection: Protection,
    approvals_set_up: bool,
) {
    let Some((id, holder)) = story(s, approvals_set_up) else {
        return;
    };
    asks_there(s, &id, &holder.fingerprint);
    super::super::open_retire(s, &mut Tx::default());
    let work = work.map_or(Err(agent_details::Failure::Unanswered), open_work);
    let targets = targets(&id, &holder.member, protection);
    let Some(opened) = opened_mut(s, SCENE) else {
        return;
    };
    let Page::Retire(retire) = &mut opened.page else {
        return;
    };
    // Both reads of Studio go out, then answer.
    retire.start_preview(true);
    retire.finish_preview(work);
    retire.protection.start();
    retire.finish_protection(&id, Ok::<_, ()>(targets));
}

/// Studio lists the asks Alba has open, in full, as its own.
fn asks_there(s: &mut App, id: &str, computer: &str) {
    let rows: Vec<Pending> = s
        .agent_model(id)
        .asks()
        .open
        .into_iter()
        .map(|ask| Pending {
            ask: ask.clone(),
            hire_decision: None,
            asker_session: None,
            asker_agent: None,
            head_agent: None,
            settled: false,
            deliver: None,
            revision: 1,
            reply_deliver: Vec::new(),
            revision_deliver: None,
            review_notice: None,
        })
        .collect();
    Shown::apply(&mut s.data.asks, |asks| {
        asks.apply_there(computer, Update::All { rows, at: None })
    });
}

/// Studio's recorded list of computers, which also says how it would
/// protect an archive: Alba's, listing Studio itself (`holder`), Office
/// and Laptop.
fn targets(id: &str, holder: &str, protection: Protection) -> Targets {
    let word = match protection {
        Protection::AccountKeys => "account_keys",
        Protection::Password => "password_required",
    };
    let mut reply = agent_scenes::value(ARCHIVE)
        .as_array()
        .expect("a sample set")
        .iter()
        .find(|case| {
            case["op"] == "agent.archive_targets" && case["reply"]["result"]["protection"] == word
        })
        .expect("a recorded list of computers")["reply"]
        .clone();
    reply["result"]["agent_id"] = json!(id);
    reply["result"]["targets"] = json!([
        {"box": holder, "can_take": true, "name": HOLDER, "reasons": [], "record_written_at": 700},
        {"box": OFFICE, "can_take": true, "name": "Office", "reasons": [], "record_written_at": 700},
        {"box": LAPTOP, "can_take": false, "name": "Laptop", "reasons": [
            {"kind": "version_pair_untested", "module": "magic-context", "ref_kind": "agent",
             "writes": "magic-context/v3", "reads": ["magic-context/v2"]},
        ], "record_written_at": 700},
    ]);
    agent_move::targets_reply(Ok(bytes(&reply))).expect("the recorded list of computers")
}

/// The open work of the recorded reply in `sample`, as Studio gives it.
fn open_work(sample: &str) -> Result<agent_details::OpenWork, agent_details::Failure> {
    agent_details::open_work_reply(Ok(bytes(&agent_scenes::value(sample)["reply"])))
}

/// The reply of the first recorded case of `method` in the sample set
/// `set`.
fn recorded(set: &str, method: &str) -> Value {
    agent_scenes::value(set)
        .as_array()
        .expect("a sample set")
        .iter()
        .find(|case| case["op"] == method || case["request"]["method"] == method)
        .unwrap_or_else(|| panic!("no recorded {method}"))["reply"]
        .clone()
}

fn bytes(value: &Value) -> Vec<u8> {
    value.to_string().into_bytes()
}
