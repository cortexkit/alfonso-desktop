//! Pictures of permissions shared across computers, one for each state of the
//! Permissions list and its removal review, one with 64 computers and long
//! names, and one with a removed rule whose email may still be on its way. A
//! shared permission is one grant the person approved for several of their
//! computers at once.
//!
//! Each scene hands a made-up `permissions.list_all` reply to the app's own
//! list read, the path a live reply takes, so the core decoder, the record of
//! removals and the pane draw only what such a reply says. A line that no field
//! of the reply supplies (when a removal was asked for, a deadline, a reason v1
//! has no code for) is left out, never written in. The review opens, and its
//! scope is chosen, by the same calls a press makes. Nothing is sent and the
//! input gate is never asked: a sample window has no connection.

use alfonso_core::wire::permissions::{self, Identity};
use rune::{Key, KeyEvent, Mods, Tx};
use serde_json::{Value, json};

use crate::state::App;
use crate::views::Component;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("permission-still-starting-empty", |s| {
        still_starting(s, "no-module-local-desktop")
    }),
    ("permission-still-starting-rows", |s| {
        still_starting(s, "one-module-local-desktop")
    }),
    ("permission-restored", restored),
    ("permission-results-all", all),
    ("permission-results-local-only", local_only),
    ("permission-email-replies", email_replies),
    ("permission-removal-note", removal_note),
    ("permission-linked-group", |s| linked_group(s, false)),
    ("permission-linked-review", |s| linked_group(s, true)),
    ("permission-installed-module", installed_module),
    ("permission-module-problem", module_problem),
    (
        "permission-installed-module-denial",
        installed_module_denial,
    ),
    ("permission-results-revoke", revoke),
    ("permission-results-remaining", remaining),
    ("permission-results-here", here),
    ("permission-results-unpaired-computer", unpaired_computer),
    ("permission-results-detail", detail),
    ("permission-results-waiting", waiting),
    ("permission-results-refused", refused),
    ("permission-results-pending", pending),
    ("permission-results-complete", complete),
    ("permission-results-many", many),
    ("permission-workers", workers),
    ("permission-revoke-waits", waits),
    ("permission-module-away", away),
    ("permission-module-unread", unread),
    ("permission-changes", changes),
    ("permission-changes-left-out", changes_left_out),
];

fn still_starting(s: &mut App, case: &str) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    s.pin_sample_time(NOW);
    *s.data.this_computer = Some("studio".into());
    name_modules(s);
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-catalog-state-v1/cases.json"
    ))
    .unwrap();
    land(s, &vectors["cases"][case][0]["reply"]);
}

/// Approvals' recorded removal of a rule on this computer while an email of
/// it is still with Apple Mail: the lists and answers, in order.
pub(super) fn recorded_removal() -> Value {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-save-unconfirmed-v1/cases.json"
    ))
    .expect("the recorded removal is JSON");
    recorded["cases"]["sequence-local-desktop"].clone()
}

/// A recorded body as it comes on the wire.
pub(super) fn on_the_wire(body: &Value) -> Vec<u8> {
    json!({ "result": body }).to_string().into_bytes()
}

/// The pane the scenes show, alone on the page.
pub(super) const PANE: u64 = 2;

const MINUTE: i64 = 60_000;

/// 24 October 2026, 14:35 UTC: two and a half hours after the design
/// sample's own noon, so each answer a computer reports falls earlier the
/// same afternoon.
pub(crate) const NOW: i64 = 1_792_852_500_000;

/// The computer this app runs on in the scenes, and the other one.
const STUDIO: &str = "f358a05c4d1e9b27a6c3e8f0b5d2a7c1";
const PORTABLE: &str = "75bc40e39a2f6d18c4b7e0a3d5f1c8b2";

/// The module that keeps the scenes' permissions.
pub(super) const MODULE: &str = "github";

/// The module that can't be reached in the scenes about one.
pub(super) const AWAY: &str = "claustrum";

/// How the scene leaves the first card: its computers unfolded; reached
/// by the arrows, so its Revoke… shows, and unfolded; or reached and its
/// review open, on every computer or on this one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Unfolded,
    ReachedUnfolded,
    Review,
    ReviewHere,
}

/// One computer's entry under a shared permission, as the list gives it.
fn computer(machine: &str, name: &str, state: &str, at: Option<i64>, revision: u64) -> Value {
    let mut entry = json!({
        "machine_id": machine,
        "name": name,
        "name_source": "paired",
        "reason": null,
        "result_at_ms": at,
        "revision": at.map(|_| revision),
        "state": state,
    });
    if machine == STUDIO {
        entry["this_computer"] = true.into();
    }
    entry
}

/// A shared permission as the list gives it: its provider row `id`, the
/// grant's identity, who holds it, what it is for and covers, and the
/// computers it was sent to.
struct Shared<'a> {
    id: &'a str,
    grant_id: &'a str,
    digest: &'a str,
    holder: &'a str,
    subject: &'a str,
    scope: &'a str,
    granted_at: i64,
    computers: Vec<Value>,
}

impl Shared<'_> {
    fn row(self) -> Value {
        json!({
            "agent_id": self.holder,
            "fleet": {
                "computers": self.computers,
                "grant_id": self.grant_id,
                "record_digest": self.digest,
                "revoke_all": true,
                "row_key": format!("repository|{}|*", self.id),
            },
            "granted_at_ms": self.granted_at,
            "holder": {"agent_id": self.holder, "kind": "agent"},
            "id": self.id,
            "module": MODULE,
            "scope": "action_rule",
            "scope_label": self.scope,
            "subject_label": self.subject,
        })
    }
}

/// The permission the scenes are about: Ada's bot may comment on one
/// repository, on Studio and on Portable, as `computers` answered.
pub(super) fn website(computers: Vec<Value>) -> Value {
    Shared {
        id: "orchard-website-comments",
        grant_id: "3c1d9e7a0b5f4a2c8e6d1b9f7a3c5e20",
        digest: "9d4b2f6e1a8c3d7b5e0f9a2c4d6b8e1f3a5c7d9b2e4f6a8c1d3e5f7a9b2c4d60",
        holder: "Ada",
        subject: "Orchard bot \u{b7} orchard/website",
        scope: "post comments on issues and pull requests.",
        granted_at: NOW - 10 * MINUTE,
        computers,
    }
    .row()
}

/// Both computers applied the permission.
pub(super) fn both_applied() -> Vec<Value> {
    vec![
        computer(STUDIO, "Studio", "applied", Some(NOW - 3 * MINUTE), 3),
        computer(PORTABLE, "Portable", "applied", Some(NOW - 5 * MINUTE), 2),
    ]
}

/// The rest of the sample list: a permission on Studio alone, one Mika holds on
/// both computers, and one an Alfonso gave its own worker.
fn others() -> [Value; 3] {
    let library = Shared {
        id: "orchard-library-read",
        grant_id: "8f2a6c4e1d9b7a3f5c0e8d2b6a4f1c97",
        digest: "2e7c9a4f6b1d8e3a5c7f0b9d2a4e6c8f1b3d5a7e9c2f4b6d8a0e1c3f5a7b9d24",
        holder: "Ada",
        subject: "Orchard bot \u{b7} orchard/library",
        scope: "read issues and pull requests.",
        granted_at: NOW - 3 * 24 * 60 * MINUTE,
        computers: vec![computer(
            STUDIO,
            "Studio",
            "applied",
            Some(NOW - 3 * 24 * 60 * MINUTE),
            1,
        )],
    }
    .row();
    let review = Shared {
        id: "orchard-website-labels",
        grant_id: "5b9e3d7f2a6c1e8b4d0f7a3c9e5b2d61",
        digest: "7a1e5c9b3f8d2a6e4c0b7f1d9a3e5c8b2f6d4a0e8c1b5f3d7a9e2c6b4f8d1a35",
        holder: "Mika",
        subject: "Review bot \u{b7} orchard/website",
        scope: "read issues and apply labels.",
        granted_at: NOW - 2 * 24 * 60 * MINUTE,
        computers: vec![
            computer(
                STUDIO,
                "Studio",
                "applied",
                Some(NOW - 2 * 24 * 60 * MINUTE),
                1,
            ),
            computer(
                PORTABLE,
                "Portable",
                "applied",
                Some(NOW - 2 * 24 * 60 * MINUTE),
                1,
            ),
        ],
    }
    .row();
    let worker = json!({
        "agent_id": "Ada",
        "granted_at_ms": NOW - 24 * 60 * MINUTE,
        "holder": {"agent_id": "Ada", "kind": "worker"},
        "id": "orchard-website-triage",
        "module": MODULE,
        "scope": "action_rule",
        "scope_label": "read issues in orchard/website.",
        "subject_label": "Triage bot \u{b7} orchard/website",
    });
    [library, review, worker]
}

/// The whole list, with `first` as Ada's first permission.
pub(super) fn reply(first: Value) -> Value {
    let mut grants = vec![first];
    grants.extend(others());
    json!({
        "fleet_status_read_at_ms": NOW,
        "modules": [{"grants": grants, "module": MODULE, "status": "ok"}],
        "version": "permission-results-scene",
    })
}

/// A removal from every computer under the record the service keeps for
/// it, with each computer's answer to it.
fn everywhere(complete: bool, computers: Vec<Value>) -> Value {
    let mut removal = json!({
        "computers": computers,
        "record": {
            "digest": "c4e8a2f6b0d4e8c2a6f0b4d8e2c6a0f4b8d2e6c0a4f8b2d6e0c4a8f2b6d0e4c8",
            "id": "e1b5d9f3a7c1e5b9d3f7a1c5e9b3d7f1",
        },
        "scope": "all_computers",
    });
    if complete {
        removal["complete"] = true.into();
    }
    removal
}

/// Lands `reply` through the app's own list read: the read owed after a
/// revoke starts, though no pane is in sight, and `reply` answers it.
/// Nothing goes out: in a sample window no connection takes the read.
pub(super) fn land(s: &mut App, reply: &Value) {
    s.data.force_permission_read(true);
    let (ticket, _) = s
        .data
        .begin_permission_read(false)
        .expect("the owed read starts with none on its way");
    s.data
        .permission_read_landed(ticket, permissions::inventory(reply));
}

/// The identity of the first permission the list holds.
fn first_identity(s: &App) -> Identity {
    s.data
        .permissions
        .inventory
        .as_ref()
        .and_then(|inventory| inventory.grants.first())
        .and_then(|grant| grant.identity())
        .expect("the scene's first permission is shared")
}

/// A plain key on the pane, as the window hands it one.
fn pane_key(s: &mut App, key: Key, tx: &mut Tx) {
    let event = KeyEvent {
        key,
        mods: Mods::default(),
    };
    super::key(s, PANE, &event, tx);
}

/// The names the modules in the scenes' lists declare.
fn name_modules(s: &mut App) {
    s.data
        .apply_module_names(alfonso_core::wire::health::ModuleNames::from_catalog(
            &serde_json::from_value(json!({"op":"catalog.list","generation":1,"modules":[
                {"module_id":MODULE,"display_name":"GitHub","roles":[],"control_ops":[]},
                {"module_id":AWAY,"display_name":"Credential Vault","roles":[],"control_ops":[]},
                {"module_id":"team-rules","display_name":"Team rules","roles":[],"control_ops":[]},
                {"module_id":"prefrontal","display_name":"Agent Coordination","roles":[],"control_ops":[]},
                {"module_id":"cingulate","nonce_verified":true,"ready":true,"roles":[],"control_ops":[],
                 "capabilities":{"provides":["permissions-revoke-all/v1", "permissions-went-back/v1"],"requires":[],"must_never_reach":[]}}
            ]}))
            .expect("the scenes' module names"),
        ));
}

/// Calls the sample's first Fonso Ada, and gives it the rows of `reply` that
/// Ada holds.
fn name_ada(s: &mut App, reply: &mut Value) {
    // Keep the recording's displayed name, but attach one of its holders to
    // a sample fleet id so the picture exercises a known Fonso's avatar.
    let known = s.model.agents.first().cloned().expect("a sample Fonso");
    let known_id = known.id;
    s.model.agents[0].name = "Ada".into();
    for module in reply["modules"].as_array_mut().expect("modules") {
        // A module that can't be reached has only the rows last read.
        for rows in ["/grants", "/last_read/grants"] {
            let grants = module.pointer_mut(rows).and_then(Value::as_array_mut);
            for grant in grants.into_iter().flatten() {
                for holder in ["/agent_id", "/holder/agent_id"] {
                    if let Some(id) = grant.pointer_mut(holder).filter(|id| **id == "Ada") {
                        *id = json!(known_id.clone());
                    }
                }
            }
        }
    }
}

/// Shows the Permissions pane alone over `reply` at the scenes' time, and
/// leaves it as `look` says.
fn show(s: &mut App, reply: &Value, look: Look) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(NOW);
    name_modules(s);
    let mut reply = reply.clone();
    name_ada(s, &mut reply);
    land(s, &reply);
    let mut tx = Tx::default();
    if look != Look::Unfolded {
        // The pane holds the keyboard and the arrow reaches the first card.
        *s.windows.scene_mut().focused_pane = Some(PANE);
        pane_key(s, Key::Down, &mut tx);
    }
    match look {
        Look::ReachedUnfolded => pane_key(s, Key::Enter, &mut tx),
        Look::Unfolded => {
            let identity = first_identity(s);
            let starts_unfolded = s
                .data
                .permissions
                .inventory
                .as_ref()
                .and_then(|inventory| inventory.grants.first())
                .is_some_and(|grant| {
                    alfonso_core::panes::permissions::starts_unfolded(
                        &s.data.permission_removals,
                        grant,
                    )
                });
            s.windows
                .scene_mut()
                .panes
                .permissions
                .toggle(PANE, identity, starts_unfolded);
        }
        Look::Review | Look::ReviewHere => {
            let identity = first_identity(s);
            crate::dialog::permission_review::open(s, PANE, None, &identity, &mut tx);
            if look == Look::ReviewHere {
                crate::dialog::permission_review::scene_choose_here(s, &mut tx);
            }
        }
    }
}

/// The review as it opens, on every computer.
pub(super) fn restored(s: &mut App) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    name_modules(s);
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-went-back-v1/list-local-desktop.json"
    ))
    .unwrap();
    land(s, &recorded["reply"]);
}

fn all(s: &mut App) {
    show(s, &reply(website(both_applied())), Look::Review);
}

fn local_only(s: &mut App) {
    let mut row = website(both_applied());
    row["fleet"].as_object_mut().unwrap().remove("revoke_all");
    show(s, &reply(row), Look::Review);
}

pub(super) fn replies() -> Value {
    let recording: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-email-scope-v1.2/served-list-replies-reader.json"
    ))
    .expect("the replies recording is JSON");
    recording["reply"].clone()
}

fn email_replies(s: &mut App) {
    crate::pane_outside(s, Component::Permissions);
    if s.sample() {
        s.pin_sample_time(1_060_000);
        land(s, &replies());
    }
}

pub(super) const REMOVAL_NOTE: &str =
    "From now on, your Fonsos see your messages and results without it.";

/// No provider serves a note yet. Show how a future Team rules row reads.
pub(super) fn note_list(agent: &str) -> Value {
    json!({"version":"team-rules-note", "modules":[{
        "module":"team-rules", "status":"ok", "grants":[{
            "module":"team-rules", "id":"team-rules-example",
            "holder":{"kind":"agent", "agent_id":agent},
            "subject_label":"Change messages and results", "granted_at_ms":NOW - MINUTE,
            "removal_note":REMOVAL_NOTE
        }]
    }]})
}

fn removal_note(s: &mut App) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(NOW);
    name_modules(s);
    let agent = s.model.agents[0].id.clone();
    land(s, &note_list(&agent));
    *s.windows.scene_mut().focused_pane = Some(PANE);
    let mut tx = Tx::default();
    pane_key(s, Key::Down, &mut tx);
    pane_key(s, Key::Delete, &mut tx);
}

fn linked_group(s: &mut App, review: bool) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(1_600_000);
    name_modules(s);
    let agent = s.model.agents[0].id.clone();
    land(
        s,
        &crate::dialog::details::linked_permissions_sample(&agent),
    );
    if review {
        let parent = super::rules::elsewhere::listed(
            &s.data.permissions,
            &[],
            None,
            super::rules::Workers::default(),
        )
        .into_iter()
        .find(|row| row.grant.id == "bot-orchard" && !row.grant.dependents.is_empty())
        .map(|row| (row.index, row.grant.clone()));
        if let Some((index, grant)) = parent {
            super::revoke(
                s,
                PANE,
                super::By::Button(index),
                &grant,
                &mut Tx::default(),
            );
        }
    }
}

pub(super) fn installed_module_list() -> Value {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-installed-module-v1/list-all.json"
    ))
    .expect("the installed-module permissions recording");
    recorded["reply"].clone()
}

/// The recorded rows of an allowed module that doesn't work in the chats and
/// of a blocked one, in the list that Approvals makes of every module's.
pub(super) fn module_problem_list() -> Value {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../fixtures/module-hooks-permission-v1/permissions-list-problem.json"
    ))
    .expect("the recording of a module with a problem");
    let grants = &recorded["reply"]["result"]["grants"];
    json!({
        "modules": [{"module": "prefrontal", "status": "ok", "grants": grants}],
        "version": "sample",
    })
}

fn module_problem(s: &mut App) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(1_000_000 + MINUTE);
    name_modules(s);
    land(s, &module_problem_list());
}

fn installed_module(s: &mut App) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(1_000_000 + MINUTE);
    name_modules(s);
    land(s, &installed_module_list());
}

fn installed_module_denial(s: &mut App) {
    installed_module(s);
    if !s.sample() {
        return;
    }
    *s.windows.scene_mut().focused_pane = Some(PANE);
    let mut tx = Tx::default();
    pane_key(s, Key::End, &mut tx);
    pane_key(s, Key::Delete, &mut tx);
}

/// The review with this computer chosen alone.
fn revoke(s: &mut App) {
    show(s, &reply(website(both_applied())), Look::ReviewHere);
}

/// The permission was removed on this computer alone, as the kept row says: its
/// review offers only every computer.
fn remaining(s: &mut App) {
    show(s, &reply(removed_here()), Look::Review);
}

/// The row the list keeps after a removal on this computer alone.
fn removed_here() -> Value {
    let mut row = website(both_applied());
    row["revoke"] = json!({"scope": "this_computer"});
    row
}

/// The removal on this computer alone, its computers unfolded.
fn here(s: &mut App) {
    show(s, &reply(removed_here()), Look::ReachedUnfolded);
}

pub(super) fn unpaired_computer(s: &mut App) {
    here(s);
    super::history::scenes::offer(s, true);
    crate::panes::computers::desktop::scenes::one_app_pairing_missing(s);
}

/// Both computers applied the permission, unfolded.
fn detail(s: &mut App) {
    show(s, &reply(website(both_applied())), Look::ReachedUnfolded);
}

/// Portable hasn't answered the grant yet.
fn waiting(s: &mut App) {
    let computers = vec![
        computer(STUDIO, "Studio", "applied", Some(NOW - 3 * MINUTE), 3),
        computer(PORTABLE, "Portable", "pending", None, 0),
    ];
    show(s, &reply(website(computers)), Look::ReachedUnfolded);
}

/// Portable refused the grant, giving no reason the app has words for.
fn refused(s: &mut App) {
    let computers = vec![
        computer(STUDIO, "Studio", "applied", Some(NOW - 3 * MINUTE), 3),
        computer(PORTABLE, "Portable", "refused", Some(NOW - 5 * MINUTE), 2),
    ];
    show(s, &reply(website(computers)), Look::ReachedUnfolded);
}

/// A removal from every computer that Studio confirmed and Portable hasn't yet.
fn pending(s: &mut App) {
    let mut row = website(both_applied());
    row["revoke"] = everywhere(
        false,
        vec![
            computer(STUDIO, "Studio", "applied", Some(NOW - 3 * MINUTE), 1),
            computer(PORTABLE, "Portable", "pending", None, 0),
        ],
    );
    show(s, &reply(row), Look::Unfolded);
}

/// A removal from every computer that both confirmed.
fn complete(s: &mut App) {
    let mut row = website(both_applied());
    row["revoke"] = everywhere(
        true,
        vec![
            computer(STUDIO, "Studio", "applied", Some(NOW - 3 * MINUTE), 1),
            computer(PORTABLE, "Portable", "applied", Some(NOW - 3 * MINUTE), 1),
        ],
    );
    show(s, &reply(row), Look::Unfolded);
}

/// How many computers the large scene's permission was sent to.
pub(crate) const MANY: usize = 64;

/// The machine id of computer `n` (from 1) of the large scene. The first
/// half share their first 14 characters and the second half their first
/// 9, so each prefix grows past eight characters to tell them apart.
pub(crate) fn many_machine(n: usize) -> String {
    let start = if n <= MANY / 2 {
        "5a5a5a5a5a5a5a"
    } else {
        "5a5a5a5a5"
    };
    let id = format!("{start}{n:02x}{}", "0123456789abcdef0123456789abcdef");
    id[..32].to_owned()
}

/// The name of computer `n` (from 1) of the large scene: one long word,
/// numbered at its end, so the number shows only where the whole name
/// does.
pub(crate) fn many_name(n: usize) -> String {
    format!("Northernfieldstationobservatoryweatherworkstation{n}")
}

/// One permission sent to 64 computers with long names and machine ids that
/// share long starts, unfolded, among the other rows of the sample. The
/// computers answered in turn: applied, not yet, and refused.
fn many(s: &mut App) {
    let computers = (1..=MANY)
        .map(|n| {
            let machine = many_machine(n);
            let entry = match n % 3 {
                0 => computer(&machine, &many_name(n), "pending", None, 0),
                1 => computer(
                    &machine,
                    &many_name(n),
                    "applied",
                    Some(NOW - n as i64 * MINUTE),
                    2,
                ),
                _ => computer(
                    &machine,
                    &many_name(n),
                    "refused",
                    Some(NOW - n as i64 * MINUTE),
                    2,
                ),
            };
            if n == 1 {
                let mut entry = entry;
                entry["this_computer"] = true.into();
                return entry;
            }
            entry
        })
        .collect();
    let row = Shared {
        id: "northernfieldstationobservatory-weather-readings-archive-comments",
        grant_id: "0d6a2e8c4f1b7d3a9e5c0f8b2d6a4e17",
        digest: "4f8b2d6a0e4c8f2b6d0a4e8c2f6b0d4a8e2c6f0b4d8a2e6c0f4b8d2a6e0c4f86",
        holder: "Ada",
        subject: "Northernfieldstationobservatoryweatherbot \u{b7} \
                  northernfieldstationobservatory/weather-readings-archive",
        scope: "post comments on issues and pull requests in \
                northernfieldstationobservatory/weather-readings-archive and its forks.",
        granted_at: NOW - 10 * MINUTE,
        computers,
    }
    .row();
    show(s, &reply(row), Look::ReachedUnfolded);
}

/// The recorded listing of saved keys shared across computers
/// (`permissions-secret-fleet-served-v1.1`): the same key one Fonso holds
/// for itself and its workers and for itself alone, then a flow's, under
/// three headings. The rows go to the rail's first Fonso and were granted
/// ten minutes before the scenes' time. The recording's two one-use local
/// rows are left out, as the picture is about the key's two holders.
pub(crate) fn workers_reply(agent: &str) -> Value {
    let served: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-secret-fleet-served-v1.1/list-all.json"
    ))
    .expect("the recorded listing");
    let mut reply = served["reply"].clone();
    let rows = reply["modules"][0]["grants"]
        .as_array_mut()
        .expect("the recorded rows");
    rows.drain(..2);
    for row in rows {
        row["granted_at_ms"] = (NOW - 10 * MINUTE).into();
        if row["holder"]["kind"] == "agent" {
            row["agent_id"] = agent.into();
            row["holder"]["agent_id"] = agent.into();
        }
    }
    reply
}

fn workers(s: &mut App) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(NOW);
    let Some(agent) = crate::rail::order(&s.model, None)
        .first()
        .map(|agent| agent.id.clone())
    else {
        return;
    };
    land(s, &workers_reply(&agent));
}

/// Approvals' recorded removal of a rule while an email of it is still with
/// Apple Mail, among the other rows of the sample: the list as it is after the
/// answer, with the row marked as waiting, and the notice in the answer's own
/// words. The rule goes to the rail's first Fonso and was granted ten minutes
/// before the scenes' time.
fn waits(s: &mut App) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(NOW);
    let Some(agent) = crate::rail::order(&s.model, None)
        .first()
        .map(|agent| agent.id.clone())
    else {
        return;
    };
    let case = recorded_removal();
    let mut list = case["inventory_revoke_pending"].clone();
    let row = &mut list["modules"][0]["grants"][0];
    row["granted_at_ms"] = (NOW - 10 * MINUTE).into();
    row["agent_id"] = agent.clone().into();
    row["holder"]["agent_id"] = agent.into();
    list["modules"]
        .as_array_mut()
        .expect("the recorded modules")
        .push(json!({"grants": others(), "module": MODULE, "status": "ok"}));
    land(s, &list);
    let held = &mut s.data.permissions;
    let Some(row) = held
        .inventory
        .as_ref()
        .and_then(|list| list.grants.iter().find(|grant| grant.revoke_pending))
        .cloned()
    else {
        return;
    };
    let answer = on_the_wire(&case["revoke"]["reply"]);
    held.revoked(&row, permissions::revoke_outcome(Ok(answer)), None);
}

/// One key the module out of reach let `holder` use, as the list gives it.
pub(super) fn key_row(id: &str, holder: &str, scope: &str, days: i64) -> Value {
    json!({
        "agent_id": holder,
        "granted_at_ms": NOW - days * 24 * 60 * MINUTE,
        "holder": {"agent_id": holder, "kind": "agent"},
        "id": id,
        "module": AWAY,
        "scope": "api_key",
        "scope_label": scope,
        "subject_label": id,
    })
}

/// A list in which one module can't be reached and the other rows of the sample
/// come from one that answered. `last_read` is what the list gives of the
/// module out of reach. No recording of that member exists yet, so the scenes
/// and tests make it up, in the shape agreed with the service.
pub(super) fn away_reply(last_read: Option<Value>) -> Value {
    let mut entry = json!({"module": AWAY, "status": "unreachable"});
    if let Some(last_read) = last_read {
        entry["last_read"] = last_read;
    }
    json!({
        "fleet_status_read_at_ms": NOW,
        "modules": [entry, {"grants": others(), "module": MODULE, "status": "ok"}],
        "version": "permission-away-scene",
    })
}

/// The rows of the module out of reach, as they were read two and a half
/// hours before the scenes' time.
pub(super) fn kept_rows() -> Value {
    json!({
        "read_at_ms": NOW - 150 * MINUTE,
        "grants": [
            key_row("weather-key", "Ada", "use weather-key on api.weather.example", 12),
            key_row("maps-key", "Ada", "use maps-key on api.maps.example", 4),
            key_row("postcards-key", "Mika", "use postcards-key on api.postcards.example", 2),
        ],
    })
}

/// One module can't be reached: its permissions stay in their places as they
/// were last read, and the one the person removed meanwhile waits for it.
fn away(s: &mut App) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(NOW);
    name_modules(s);
    let mut kept = kept_rows();
    kept["grants"][1]["revoke_pending"] = json!({"requested_at_ms": NOW - MINUTE});
    land(s, &away_reply(Some(kept)));
    let held = &mut s.data.permissions;
    let Some(row) = held
        .inventory
        .as_ref()
        .and_then(|list| list.shown().find(|grant| grant.revoke_pending))
        .cloned()
    else {
        return;
    };
    let answer = on_the_wire(&json!({"outcome": "pending"}));
    held.revoked(&row, permissions::revoke_outcome(Ok(answer)), None);
}

/// One module can't be reached, and the list gives none of its earlier rows.
fn unread(s: &mut App) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(NOW);
    name_modules(s);
    land(s, &away_reply(None));
}

/// The recorded list `case` of the kinds of change always allowed, as Approvals
/// passes it on.
pub(super) fn changes_reply(case: &str) -> Value {
    let all: Vec<Value> = serde_json::from_str(include_str!(
        "../../../fixtures/ability-changes-v1-1223d-pretag/permissions.json"
    ))
    .expect("the recorded permissions are JSON");
    let mut entry = all
        .into_iter()
        .find(|sample| sample["case"] == case)
        .unwrap_or_else(|| panic!("no recorded sample {case}"))["reply"]
        .take();
    entry["module"] = "cerebellum".into();
    entry["status"] = "ok".into();
    json!({"modules": [entry], "version": case})
}

/// Three kinds of change Ada may always make, each in one place.
fn changes(s: &mut App) {
    let mut reply = changes_reply("a standing rule");
    let rows = reply["modules"][0]["grants"]
        .as_array_mut()
        .expect("the recorded row");
    let recorded = rows.pop().expect("the recorded row");
    let allowed = [
        (
            "Create events",
            "The calendar \u{201c}Private\u{201d} (iCloud)",
            3,
        ),
        (
            "Mark reminders as done",
            "The list \u{201c}Groceries\u{201d} (iCloud)",
            26,
        ),
        (
            "Edit events",
            "The calendar \u{201c}Team\u{201d} (iCloud)",
            72,
        ),
    ];
    rows.extend(
        allowed
            .iter()
            .enumerate()
            .map(|(at, (kind, place, hours))| {
                let mut row = recorded.clone();
                row["id"] = format!("change-rule-{at}").into();
                row["agent_id"] = "Ada".into();
                row["holder"]["agent_id"] = "Ada".into();
                row["subject_label"] = (*kind).into();
                row["scope_label"] = (*place).into();
                row["granted_at_ms"] = (NOW - hours * 60 * MINUTE).into();
                row
            }),
    );
    show_changes(s, reply);
}

/// The kinds of change always allowed couldn't be read; every other
/// permission still shows.
fn changes_left_out(s: &mut App) {
    let mut reply = changes_reply("the rules can't be read");
    reply["modules"]
        .as_array_mut()
        .expect("the recorded module")
        .push(json!({"grants": others(), "module": MODULE, "status": "ok"}));
    show_changes(s, reply);
}

fn show_changes(s: &mut App, mut reply: Value) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(NOW);
    name_modules(s);
    name_ada(s, &mut reply);
    land(s, &reply);
}
