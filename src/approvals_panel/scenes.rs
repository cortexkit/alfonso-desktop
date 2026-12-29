//! Made-up approvals for inspecting the title bar and its panel.

use alfonso_core::model::AskKind;
use alfonso_core::wire::device_approvals::{Card, Kind};

use super::{Focus, Opened, ordered, rules};
use crate::state::App;

pub fn bar(s: &mut App) {
    prepare(s, 2, false, true);
}

pub fn none(s: &mut App) {
    prepare(s, 0, false, false);
    use alfonso_core::wire::{snapshot::Update, user_notices::FirstPage};
    s.data.notices.apply(Update::All {
        rows: vec![FirstPage(Default::default())],
        at: None,
    });
}

pub fn soon(s: &mut App) {
    prepare(s, 2, true, true);
}

pub fn panel(s: &mut App) {
    soon(s);
    reach_first(s);
}

pub fn eight(s: &mut App) {
    prepare(s, 7, true, true);
    reach_first(s);
}

pub fn asks(s: &mut App) {
    soon(s);
    s.show_view_keyed(crate::views::NEEDS_PLACE);
}

pub fn long(s: &mut App) {
    soon(s);
    let long = "Uncharacteristicallylongunbrokenwords".repeat(7);
    let who = s.model.agents[0].id.clone();
    s.model.agents[0].name = long.clone();
    if let Some(ask) = s
        .model
        .asks
        .iter_mut()
        .find(|ask| ask.id == "sample-approval-0")
    {
        ask.agent = who;
        ask.label = Some(long.clone());
        ask.q = format!("{long}, will you read this {long} question before it expires?");
    }
    let mut devices = s.data.device_approvals.pending();
    devices[0].device_name = long;
    s.data
        .device_approvals
        .landed(Ok((devices.into(), Vec::new())));
    reach_first(s);
}

/// The list with a change made in a settings file waiting among the cards,
/// as it shows while Settings is closed.
pub fn settings_change(s: &mut App) {
    soon(s);
    crate::panes::settings::waiting_change_scene(s, false);
    reach_first(s);
}

/// The list with one Fonso's change of the settings.
pub fn settings_fonso(s: &mut App) {
    soon(s);
    crate::panes::settings::fonsos_change_scene(s);
    reach_first(s);
}

/// The list with the offer to protect the settings. It never stands beside a
/// change that waits: one waits only once the protection is on.
pub fn settings_offer(s: &mut App) {
    soon(s);
    crate::panes::settings::protection_offer_scene(s);
    reach_first(s);
}

/// The list over the page holding only `cards` among the approvals, its
/// first row reached, for another area's pictures.
pub(crate) fn only(s: &mut App, cards: Vec<alfonso_core::wire::consent::Card>) {
    prepare(s, 0, false, false);
    s.data.approvals.cards.clear();
    for card in cards {
        s.data.approvals.cards.insert(card.id.clone(), card);
    }
    let read = crate::source::model(&s.data, s.model.now);
    s.model.asks.extend(
        read.asks
            .into_iter()
            .filter(|ask| ask.kind == AskKind::Approval),
    );
    reach_first(s);
}

/// The paired computer the paired scenes' cards wait on, and its name as the
/// Computers list shows it.
const TEST_VM: (&str, &str) = ("test-vm-fingerprint", "Test VM");

/// The flow runner's install cards as a paired phone reads them, waiting on
/// Test VM beside this computer's cards, which the Computers list names.
/// The first is due in 40 minutes, the second has no deadline.
fn paired_cards(s: &mut App) -> Vec<alfonso_core::wire::consent::Card> {
    use alfonso_core::wire::computers::{Candidate, Candidates};
    use alfonso_core::wire::consent::{self, Update};

    let mut list: serde_json::Value = serde_json::from_str(include_str!(
        "../../fixtures/basal-flow-install-cards-served-v1.2/phone-list-pending.json"
    ))
    .expect("pinned list");
    let records = list["result"]["records"]
        .as_array_mut()
        .expect("pinned cards");
    records.truncate(2);
    for record in records {
        let id = record["elicitationId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        record["elicitationId"] = format!("vm-{id}").into();
    }
    let body = serde_json::to_vec(&list).expect("list body");
    let (mut cards, _, _) = consent::page(&body).expect("pinned list");
    let now = s.model.now;
    for (at, card) in cards.iter_mut().enumerate() {
        card.created_at = now - 4 * 60_000 * (at as i64 + 1);
        card.expires_at = (at == 0).then_some(now + 40 * 60_000);
    }
    s.data
        .approvals
        .apply_there(TEST_VM.0, Update::All(cards.clone()));
    s.data.scene_paired(TEST_VM.0);
    s.data.computers.read = Some(Ok(Candidates {
        registry: "synced".into(),
        devices: vec![Candidate {
            fingerprint: TEST_VM.0.into(),
            name: TEST_VM.1.into(),
            platform: "macos".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        }],
        automatic_shares: None,
    }));
    let read = crate::source::model(&s.data, now);
    s.model.asks.extend(
        read.asks
            .into_iter()
            .filter(|ask| cards.iter().any(|card| card.id == ask.id)),
    );
    cards
}

/// The list with two of the flow runner's cards waiting on Test VM, each
/// named with it, sorted among this computer's cards and a device.
pub fn paired(s: &mut App) {
    soon(s);
    paired_cards(s);
    reach_first(s);
}

/// A card waiting on Test VM that says it needs the person's check, which
/// Test VM can't take from this app: from the start only Decline is
/// offered, and the card says where to approve it.
pub fn paired_presence(s: &mut App) {
    prepare(s, 0, false, false);
    let mut card = paired_cards(s).remove(0);
    card.require_presence = Some(true);
    let id = card.id.clone();
    s.data.approvals.apply_there(
        TEST_VM.0,
        alfonso_core::wire::consent::Update::Changed(Box::new(card)),
    );
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
}

fn reach_first(s: &mut App) {
    let panel = rules::Panel::new(&ordered(s), true);
    *s.windows.scene_mut().approvals_panel = Some(Opened {
        panel,
        focus: Focus::default(),
    });
}

pub(super) fn prepare(s: &mut App, n: usize, soon: bool, device: bool) {
    crate::notices_panel::scene(s, crate::notices_panel::Scene::Rest);
    crate::notices_panel::dismiss(s, s.windows.first_id());
    s.model.asks.retain(|ask| ask.kind == AskKind::Ask);
    let now = s.model.now;
    let base = s.model.asks[0].clone();
    let agent = s.model.agents[0].id.clone();
    for agent in &mut s.model.agents {
        agent.pending = None;
    }
    let other = s.model.asks.iter().filter(|ask| ask.agent != agent).count();
    s.model.agents[0].pending = Some(105 - other as u64);
    for i in 0..n {
        let mut ask = base.clone();
        ask.id = format!("sample-approval-{i}");
        ask.kind = AskKind::Approval;
        ask.agent = if i == 0 { agent.clone() } else { String::new() };
        ask.at = now - 60_000 * (i as i64 + 1);
        ask.expires = Some(
            now + if i == 0 && soon {
                180_000
            } else {
                (i as i64 + 1) * 6_960_000
            },
        );
        ask.label = Some(
            if i == 0 {
                "Outside the sandbox"
            } else {
                "New flow"
            }
            .into(),
        );
        ask.will = (i != 0).then(|| alfonso_core::module_names::PREFRONTAL.into());
        ask.q = match i {
            0 => "Run one command outside the sandbox?".into(),
            1 => "Install “GitHub activity for one repository”?".into(),
            _ => format!("Install “Daily progress report for project {}”?", i + 1),
        };
        s.model.asks.push(ask);
    }
    let cards = if device {
        vec![Card {
            kind: Kind::Join,
            id: "sample-device".into(),
            device_name: "MacBook Air".into(),
            platform: "macos".into(),
            fingerprint: String::new(),
            code: None,
            created_at: Some(now),
            due_at: Some(now + 47 * 3_600_000),
            hold: None,
            replaces: false,
            computer_pair: false,
            revision: None,
        }]
    } else {
        Vec::new()
    };
    s.data
        .device_approvals
        .landed(Ok((cards.into(), Vec::new())));
}

/// A browser request with no deadline, or a nearer timed command with two
/// more requests. Neither sample relies on a live session or permissions.
pub(super) fn chat(s: &mut App, timed: bool) {
    use alfonso_core::wire::consent::{self, Update};
    use serde_json::json;
    let agent = s.model.agents[0].id.clone();
    s.show_alone(agent.clone());
    let now = s.model.now;
    let card = |id: &str, title: &str, target: &str, expiry: Option<i64>| {
        consent::card(&json!({"elicitationId":id,"kind":"consent","state":"pending",
            "title":title,"requesterName":"Browser and Computer Use","subject":{"agentId":agent},
            "createdAtMs":now,"target":{"label":target}, "urgency": if expiry.is_none() {"high"} else {"normal"},
            "expiresAtMs":expiry,"options":[{"id":"deny","label":"Don’t allow","effect":"decline"}]})).unwrap()
    };
    let mut cards = vec![card(
        "browser",
        "Allow access in your Chrome",
        "console.example.org",
        None,
    )];
    if timed {
        cards.extend([
            card(
                "command",
                "Run one command outside the sandbox?",
                "",
                Some(now + 120_000),
            ),
            card(
                "application",
                "Allow access to Editor?",
                "Editor",
                Some(now + 600_000),
            ),
        ]);
    }
    s.data.approvals.apply(Update::All(cards));
    s.model.asks = crate::source::model(&s.data, now).asks;
}

/// Three automation install cards side by side for the v1.10 `author` rules:
/// one from a verified Fonso the fleet holds, one whose author names only a
/// scope, and one whose author names an `agent_id` no Fonso in the fleet has.
/// Their `author` blocks are placed on served flow cards the way Approvals
/// serves them.
pub(crate) fn author_cards(s: &App) -> Vec<alfonso_core::wire::consent::Card> {
    use alfonso_core::wire::consent;
    use serde_json::{Value, json};

    let pinned: Value = serde_json::from_str(include_str!(
        "../../fixtures/basal-flow-install-cards-v1.10/agent.json"
    ))
    .expect("pinned v1.10 agent capture");
    let mut fonso_author = pinned["params"]["flow_install"]["author"].clone();
    let Some(fonso) = s.model.agents.first() else {
        return Vec::new();
    };
    fonso_author["agent_id"] = json!(fonso.id.clone());

    let cases = [
        (
            include_str!(
                "../../fixtures/basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
            ),
            fonso_author,
        ),
        (
            include_str!(
                "../../fixtures/basal-flow-install-cards-served-v1.2/agent-update-v2-desktop-get.json"
            ),
            json!({"scope": "scope-of-ag_vector_sample"}),
        ),
        (
            include_str!(
                "../../fixtures/basal-flow-install-cards-served-v1.2/max-explanation-desktop-get.json"
            ),
            json!({"scope": "scope-of-ag_vector_sample", "agent_id": "agent_outside_the_fleet_999"}),
        ),
    ];
    cases
        .into_iter()
        .enumerate()
        .map(|(index, (raw, author))| {
            let mut record: Value = serde_json::from_str(raw).expect("pinned served card");
            record = record["result"].clone();
            record["flowInstall"]["author"] = author;
            let mut card = consent::card(&record).expect("served flow card decodes");
            let now = s.model.now;
            card.created_at = now - 2 * 60_000 * (index as i64 + 1);
            card.expires_at = Some(now + (20 + 10 * index as i64) * 60_000);
            card
        })
        .collect()
}

/// The Approvals list showing the three cards `author_cards` builds: only the
/// first belongs to its Fonso and shows that Fonso's creature and name.
pub fn flow_authors(s: &mut App) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let cards = author_cards(s);
    only(s, cards);
}

/// The approval dialog for the Fonso-authored card from `author_cards`.
pub fn flow_author_dialog(s: &mut App) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let cards = author_cards(s);
    let Some(first) = cards.first() else {
        return;
    };
    let id = first.id.clone();
    s.data.approvals.cards.clear();
    for card in cards {
        s.data.approvals.cards.insert(card.id.clone(), card);
    }
    let read = crate::source::model(&s.data, s.model.now);
    s.model.asks = read.asks;
    s.show_view_keyed(crate::views::NEEDS_PLACE);
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
}

/// The title bar's approvals pictures, joined to the rest in `scene_table`.
pub(crate) const SCENES: &[crate::Scene] = &[
    ("approvals-flow-authors", flow_authors),
    ("approval-flow-author", flow_author_dialog),
    ("approvals-bar", bar),
    ("approvals-none", none),
    ("approvals-soon", soon),
    ("approvals-list", panel),
    ("approval-chat-browser", |s| chat(s, false)),
    ("approval-chat-timed", |s| chat(s, true)),
    ("approvals-list-eight", eight),
    ("approvals-asks", asks),
    ("approvals-long", long),
    ("approvals-settings-change", settings_change),
    ("approvals-settings-fonso", settings_fonso),
    ("approvals-settings-offer", settings_offer),
    ("approvals-list-paired", paired),
    ("approval-paired-presence", paired_presence),
];
