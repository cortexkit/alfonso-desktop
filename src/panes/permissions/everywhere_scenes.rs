//! Pictures of the Permissions page with answers that count on several of
//! the person's computers: one permission that waits for this computer's
//! check, a "no" and a permission it stops; four that wait, with the offer
//! to confirm them together; and the dialogs that confirm one, all four,
//! the two left after two of them changed, and that lift a "no" for one
//! Fonso and for every Fonso.
//!
//! Each scene hands a made-up list to the app's own list read, as the other
//! scenes of this page do. What waits, what is a "no" on several computers,
//! the sentences and the computers' names are made up beside it, since no
//! list says them yet. Nothing is signed or sent.

use alfonso_core::panes::lasting::{Computers, Sentence, Switched, Who};
use alfonso_core::panes::permissions::everywhere::{Asks, Everywhere, Known, Record, RowId};
use alfonso_core::wire::permissions::Effect;
use rune::Tx;
use serde_json::{Value, json};

use super::scenes::{NOW, PANE, land};
use crate::dialog::permission_confirm;
use crate::panes::catalog::sample_logos;
use crate::state::App;
use crate::views::Component;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("permission-everywhere-page", page),
    ("permission-everywhere-page-long", page_long),
    ("permission-everywhere-waiting", four),
    ("permission-everywhere-confirm", confirm_one),
    ("permission-everywhere-confirm-all", confirm_all),
    ("permission-everywhere-confirm-changed", confirm_changed),
    ("permission-everywhere-allow-again", allow_again),
    ("permission-everywhere-allow-again-all", allow_again_all),
];

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;

const STUDIO: &str = "f358a05c4d1e9b27a6c3e8f0b5d2a7c1";
const LAPTOP: &str = "75bc40e39a2f6d18c4b7e0a3d5f1c8b2";
/// Service Connections, and Browser and Computer Use.
const CONNECTIONS: &str = "plexus";
const BROWSER: &str = "cerebellum";

/// One permission or "no" of the scenes.
#[derive(Clone, Copy)]
struct Entry<'a> {
    module: &'a str,
    id: &'a str,
    /// The name of the Fonso that holds it; none for every Fonso.
    holder: Option<&'a str>,
    subject: &'a str,
    /// The plugin of the service the subject names.
    service: Option<&'static str>,
    scope: &'a str,
    sentence: &'a str,
    stands: Stands,
    age: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
    /// Counts on both computers.
    Counts,
    /// Given on the laptop; this computer still asks for the check.
    Waits,
    No,
    /// Counts nowhere while the "no" with this id stands.
    StoppedBy(&'static str),
}

const NO: Entry<'static> = Entry {
    module: CONNECTIONS,
    id: "no-mail-example",
    holder: None,
    subject: "Send email with Gmail",
    service: Some(sample_logos::GMAIL),
    scope: "to anyone at example.com",
    sentence: "No Fonso may send email with Gmail to anyone at example.com.",
    stands: Stands::No,
    age: 2 * DAY,
};

const NOTION: Entry<'static> = Entry {
    module: CONNECTIONS,
    id: "cedar-notion",
    holder: Some("Cedar"),
    subject: "Notion",
    service: Some(sample_logos::NOTION),
    scope: "read and change pages",
    sentence: "Cedar may use Notion",
    stands: Stands::Waits,
    age: 10 * MINUTE,
};

const STOPPED: Entry<'static> = Entry {
    module: CONNECTIONS,
    id: "cedar-mail-press",
    holder: Some("Cedar"),
    subject: "Send email with Gmail",
    service: Some(sample_logos::GMAIL),
    scope: "to press@example.com",
    sentence: "Cedar may send email with Gmail to press@example.com",
    stands: Stands::StoppedBy("no-mail-example"),
    age: 5 * DAY,
};

const MARBLE: Entry<'static> = Entry {
    module: BROWSER,
    id: "marble-docs",
    holder: Some("Marble"),
    subject: "Open websites",
    service: None,
    scope: "example.net and everything below it",
    sentence: "Marble may open example.net and everything below it",
    stands: Stands::Counts,
    age: 3 * DAY,
};

const PAGE: [Entry<'static>; 4] = [NOTION, STOPPED, MARBLE, NO];

const WAITING: [Entry<'static>; 6] = [
    NOTION,
    Entry {
        module: BROWSER,
        id: "cedar-site",
        holder: Some("Cedar"),
        subject: "Open websites",
        service: None,
        scope: "example.org and everything below it",
        sentence: "Cedar may open example.org and everything below it",
        stands: Stands::Waits,
        age: 25 * MINUTE,
    },
    Entry {
        module: CONNECTIONS,
        id: "cedar-mail-zoe",
        holder: Some("Cedar"),
        subject: "Send email with Gmail",
        service: Some(sample_logos::GMAIL),
        scope: "to zoe@example.org",
        sentence: "Cedar may send email with Gmail to zoe@example.org",
        stands: Stands::Waits,
        age: 40 * MINUTE,
    },
    Entry {
        module: BROWSER,
        id: "marble-site",
        holder: Some("Marble"),
        subject: "Open websites",
        service: None,
        scope: "www.example.com only",
        sentence: "Marble may open www.example.com only",
        stands: Stands::Waits,
        age: 55 * MINUTE,
    },
    MARBLE,
    NO,
];

fn row_id(entry: &Entry<'_>) -> RowId {
    RowId {
        module: entry.module.into(),
        id: entry.id.into(),
    }
}

/// `id` as `length` hexadecimal digits, as a record's own values are.
fn digits(id: &str, length: usize) -> String {
    id.bytes()
        .cycle()
        .take(length.div_ceil(2))
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()[..length]
        .to_owned()
}

/// `entry` as a row of the list, held by the Fonso whose id `agent` gives
/// for its name.
fn row(entry: &Entry<'_>, agent: &dyn Fn(&str) -> String) -> Value {
    let at = NOW - entry.age;
    let computer = |machine: &str, name: &str, applied: bool| {
        json!({
            "machine_id": machine,
            "name": name,
            "name_source": "paired",
            "reason": null,
            "result_at_ms": applied.then_some(at + MINUTE),
            "revision": applied.then_some(1),
            "state": if applied { "applied" } else { "pending" },
        })
    };
    let mut studio = computer(STUDIO, "studio", entry.stands != Stands::Waits);
    studio["this_computer"] = true.into();
    let holder = match entry.holder {
        Some(name) => json!({"kind": "agent", "agent_id": agent(name)}),
        None => json!({"kind": "any", "label": "Every Fonso"}),
    };
    let mut row = json!({
        "fleet": {
            "computers": [studio, computer(LAPTOP, "laptop", true)],
            "grant_id": digits(entry.id, 32),
            "record_digest": digits(entry.id, 64),
            "row_key": entry.id,
        },
        "granted_at_ms": at,
        "holder": holder,
        "id": entry.id,
        "module": entry.module,
        "scope": "action_rule",
        "scope_label": entry.scope,
        "subject_label": entry.subject,
    });
    if entry.stands == Stands::No {
        row["effect"] = "deny".into();
    }
    row
}

fn known(entries: &[Entry<'_>], agent: &dyn Fn(&str) -> String) -> Everywhere {
    let services = entries
        .iter()
        .filter_map(|entry| Some((row_id(entry), entry.service?.to_owned())))
        .collect();
    let rows = entries
        .iter()
        .filter_map(|entry| {
            let sentence = Sentence {
                words: entry.sentence.into(),
                who: Some(match entry.holder {
                    Some(name) => Who::Fonsos(vec![agent(name)]),
                    None => Who::Everyone,
                }),
                service: entry.service.map(str::to_owned),
            };
            let record = Record {
                digest: digits(entry.id, 64),
                rows: vec![(row_id(entry), sentence)],
                computers: Computers {
                    names: vec!["studio".into(), "laptop".into()],
                    unknown: 0,
                    asked: "studio".into(),
                },
            };
            let known = match entry.stands {
                Stands::Counts => return None,
                Stands::Waits => Known::Waiting(record),
                Stands::No => Known::No {
                    record,
                    fonso: entry.holder.map(str::to_owned),
                },
                Stands::StoppedBy(id) => Known::Stopped(RowId {
                    module: entry.module.into(),
                    id: id.into(),
                }),
            };
            Some((row_id(entry), known))
        })
        .collect();
    Everywhere {
        computer: None,
        rows,
        services,
    }
}

/// Shows the page alone over `entries`. The sample fleet's first two Fonsos
/// go by the names the entries use, so each heading shows its Fonso's
/// picture.
fn show(s: &mut App, entries: &[Entry<'_>]) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(NOW);
    sample_logos::hold(s);
    let names = ["Cedar", "Marble"];
    for (agent, name) in s.model.agents.iter_mut().zip(names) {
        agent.name = name.into();
    }
    let held: Vec<(String, String)> = s
        .model
        .agents
        .iter()
        .take(names.len())
        .map(|agent| (agent.name.clone(), agent.id.clone()))
        .collect();
    let agent = |name: &str| {
        held.iter()
            .find(|(held, _)| held == name)
            .map_or_else(|| name.to_owned(), |(_, id)| id.clone())
    };
    let module = |module: &str| {
        let grants: Vec<Value> = entries
            .iter()
            .filter(|entry| entry.module == module)
            .map(|entry| row(entry, &agent))
            .collect();
        json!({"grants": grants, "module": module, "status": "ok"})
    };
    land(
        s,
        &json!({
            "fleet_status_read_at_ms": NOW,
            "modules": [module(CONNECTIONS), module(BROWSER)],
            "version": "permission-everywhere-scene",
        }),
    );
    // The list's reader marks a "no" shared by several computers as one
    // nothing may act on, since it knows no way to lift one yet.
    if let Some(inventory) = &mut s.data.permissions.inventory {
        for grant in &mut inventory.grants {
            if grant.effect == Effect::Deny
                && let Some(shared) = &mut grant.shared
            {
                shared.flaw = None;
            }
        }
    }
    s.windows.scene_mut().panes.permissions.everywhere = Switched::sample(known(entries, &agent));
}

/// One that waits, a "no", and a permission it stops.
pub(super) fn page(s: &mut App) {
    show(s, &PAGE);
}

/// The same with long words in every place a name goes.
fn page_long(s: &mut App) {
    let mut entries = PAGE;
    entries[0].subject = "Printmaking workshop registrations and supplies";
    entries[0].scope = "read and change every page, database and comment in the workspace \
                        willow-street-studio-and-printmaking-workshop";
    entries[1].subject = "Send email with the Willow Street studio's shared Gmail account";
    entries[3].scope = "to anyone at a-very-long-organisation-name-for-press-enquiries.example.com";
    entries[3].sentence = "No Fonso may send email with the Willow Street studio's shared Gmail \
                           account to anyone at \
                           a-very-long-organisation-name-for-press-enquiries.example.com.";
    show(s, &entries);
}

/// Four that wait.
pub(super) fn four(s: &mut App) {
    show(s, &WAITING);
}

/// The rows of the scene with four that wait, in the list's order.
pub(super) fn waiting_rows() -> Vec<RowId> {
    WAITING
        .iter()
        .filter(|entry| entry.stands == Stands::Waits)
        .map(row_id)
        .collect()
}

fn confirm_one(s: &mut App) {
    page(s);
    ask(s, Asks::Confirm, &[row_id(&NOTION)]);
}

fn confirm_all(s: &mut App) {
    four(s);
    ask(s, Asks::Confirm, &waiting_rows());
}

fn confirm_changed(s: &mut App) {
    confirm_all(s);
    let window = s.windows.first_id();
    permission_confirm::leave_out(s, window, &waiting_rows()[1..3]);
}

/// Lifting a "no" for one Fonso.
fn allow_again(s: &mut App) {
    let no = Entry {
        holder: Some("Cedar"),
        sentence: "Cedar may not send email with Gmail to anyone at example.com.",
        ..NO
    };
    show(s, &[NOTION, no, MARBLE]);
    ask(s, Asks::AllowAgain, &[row_id(&no)]);
}

/// Lifting a "no" for every Fonso.
fn allow_again_all(s: &mut App) {
    page(s);
    ask(s, Asks::AllowAgain, &[row_id(&NO)]);
}

/// Opens the dialog as the row's own button does.
fn ask(s: &mut App, asks: Asks, rows: &[RowId]) {
    if s.sample() {
        permission_confirm::open(s, PANE, asks, rows, &mut Tx::default());
    }
}
