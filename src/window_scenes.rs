//! Scenes that draw a whole window: the fleet, an ask, an approval, a place or
//! a reader, each filled from recorded replies or the sample fleet. The table
//! that names them for a picture is in `lib.rs`, and window tests start from
//! them too.

use super::*;

/// Draws the live fleet from disconnected recordings. The recordings use
/// different session ids; the usage rows use Sam's session id here so the
/// live model can put its cache figures on his card.
pub(crate) fn live_fleet_scene(s: &mut App) {
    use alfonso_core::wire::{
        Link, asks, avatars::StoredGenome, decode, residence, snapshot, steps,
    };
    use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
    use serde_json::{Value, json};

    const SAM: &str = "agent_0000000000000003";
    let mut data = source::Data::new(Link::Connected {
        modules: 3,
        ready: 3,
    });
    let identity: Value = serde_json::from_slice(include_bytes!(
        "../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ))
    .expect("pinned identity records");
    let identity: AgentFleetIdentityReply = decode(identity[0]["reply"].to_string().as_bytes())
        .expect("the first identity reply is a full list");
    let Presence::Present(agents) = identity.agents else {
        panic!("the pinned fleet lists its identities");
    };
    data.fleet.replace(agents);

    let avatars: Value = serde_json::from_slice(include_bytes!(
        "../fixtures/agent-identity-reads-v1/avatar-read.json"
    ))
    .expect("pinned avatar records");
    let mut asked = Vec::new();
    let genomes: Vec<StoredGenome> = avatars[0]["reply"]["result"]["avatars"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let genome: StoredGenome = serde_json::from_value(row.clone()).unwrap();
            asked.push((
                genome.agent_id.clone(),
                row["fingerprint"].as_str().unwrap().into(),
            ));
            genome
        })
        .collect();
    data.genomes.apply(asked, Some(genomes));

    let rows: Value = serde_json::from_slice(include_bytes!(
        "../fixtures/fleet-two-call-v3/core-served.json"
    ))
    .expect("pinned fleet status");
    for row in rows["full"]["result"]["agents"].as_array().unwrap() {
        let row: residence::Residence = serde_json::from_value(row.clone()).unwrap();
        data.residences.rows.insert(row.agent_id.clone(), row);
    }
    data.residences.read = true;

    let usage: Value =
        serde_json::from_slice(include_bytes!("../fixtures/usage-steps-v1/reply-page.json"))
            .expect("pinned step feed page");
    let feed: Vec<_> = usage["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["session"] == "ses_ex_a")
        .map(|row| {
            let mut row = row.clone();
            row["session"] = json!("session-current");
            row
        })
        .collect();
    let reply = decode(
        json!({"result": {"rows": feed, "through": usage["through"]}})
            .to_string()
            .as_bytes(),
    )
    .expect("pinned step rows in one complete page");
    data.steps.apply(steps::Event::Reply(reply));
    data.steps
        .apply(steps::Event::State(steps::FeedState::Live));

    let pending: Value =
        serde_json::from_slice(include_bytes!("../fixtures/ask-head-agent-v1/records.json"))
            .expect("pinned ask records");
    let (mut pending, _) = asks::pending(
        json!({"result": pending["list_pending_for_user"]})
            .to_string()
            .as_bytes(),
    )
    .expect("pinned list of asks");
    // Use one ask for Sam, whose fleet row reports one waits on the person.
    pending.truncate(1);
    pending[0].head_agent = Some(SAM.into());
    data.asks.apply(snapshot::Update::All {
        rows: pending,
        at: None,
    });

    *s.model = source::model(&data, 100_000);
    *s.data = data;
    *s.windows.scene_mut().focus = SAM.to_string();
    s.show_pane_alone(SAM.to_string(), Component::Fleet);
}

pub(crate) fn live_needs_scene(s: &mut App) {
    live_needs_readings(s);
    pane_alone(s, Component::Needs);
}

/// Which pinned ask an ask dialog scene opens.
#[derive(Clone, Copy)]
pub(crate) enum AskScene {
    Plain,
    Form,
    Files,
    Replied,
    Closed,
}

/// Loads a pinned approval and shows the sample's Asks place behind it.
/// The same model builder places the card and gives the dialog its words.
pub(crate) fn approval_sample(s: &mut App, which: ApprovalScene) -> String {
    use alfonso_core::wire::consent;
    use serde_json::Value;

    let vector = |json| serde_json::from_str::<Value>(json).expect("pinned approval");
    let value = match which {
        ApprovalScene::Ordinary | ApprovalScene::Danger | ApprovalScene::Long => {
            vector(include_str!(
                "../fixtures/cerebellum-agent-permission-v1/worker-app-control-phone-get.json"
            ))["result"]
                .clone()
        }
        ApprovalScene::Typed => vector(include_str!(
            "../fixtures/sealed-text-v1.1/desktop-card-reply.json"
        ))["result"]
            .clone(),
        ApprovalScene::Vault => vector(include_str!(
            "../fixtures/desktop-dev-cards-v1/secret-use-list.json"
        ))["reply"]["result"]["records"][0]
            .clone(),
        ApprovalScene::VaultBatch => vector(include_str!(
            "../fixtures/cingulate-secret-use-approval-v1/batch-phone-get.json"
        )),
        ApprovalScene::Flow => vector(include_str!(
            "../fixtures/basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
        )),
        ApprovalScene::FlowUpdate => vector(include_str!(
            "../fixtures/basal-flow-install-cards-served-v1.2/agent-update-v2-desktop-get.json"
        )),
        ApprovalScene::Consent => vector(include_str!(
            "../fixtures/consent-phone-v1/other-list-pending.json"
        ))["result"]["records"][2]
            .clone(),
    };
    let mut card = consent::card(value.get("result").unwrap_or(&value)).expect("pinned card");
    if let Some(Ok(alfonso_core::wire::vault_cards::VaultCard::SecretUse { items })) = &card.vault
        && let Some(until) = items
            .iter()
            .map(|item| item.decoded.request_expires_at_ms)
            .min()
    {
        // The signed fixture is historical; start the sample model at the
        // time its requests were still usable, without editing the payloads.
        *s.model = alfonso_core::model::Model::sample(until - 30_000);
    }
    if !matches!(which, ApprovalScene::Flow | ApprovalScene::FlowUpdate) {
        card.agent = rail::order(&s.model, None).first().map(|a| a.id.clone());
    }
    if let Some(agent) = s
        .model
        .agents
        .iter_mut()
        .find(|a| Some(&a.id) == card.agent.as_ref())
    {
        agent.name = "Sable".into();
    }
    card.created_at = s.model.now - 2 * 60_000;
    if card.vault.is_none() {
        card.expires_at = Some(s.model.now + 26 * 60_000);
    }
    if let ApprovalScene::Ordinary | ApprovalScene::Long | ApprovalScene::Danger = which {
        card.facts = vec![
            ("Purpose".into(), "Check the export preview".into()),
            ("Window".into(), "Storyboard".into()),
        ];
        card.round = 4;
    }
    if let ApprovalScene::Long = which {
        let long = "StoryboardPreviewAccessibilityVerification".repeat(2);
        if let Some(agent) = s
            .model
            .agents
            .iter_mut()
            .find(|a| Some(&a.id) == card.agent.as_ref())
        {
            agent.name = long.clone();
        }
        card.title = format!("Review {long}");
        card.prompt = format!("May the preview of {long} proceed?");
        card.requester = format!("{long}Reader");
        card.target = Some(format!("{long}Window"));
        card.facts = vec![(format!("{long}Purpose"), format!("Check {long}"))];
        for (i, option) in card.options.iter_mut().enumerate() {
            option.label = format!("{} {long}", option.label);
            option.detail = Some(format!("For preview {} of {long}", i + 1));
        }
    }
    let id = card.id.clone();
    s.data.approvals.cards.clear();
    s.data.approvals.cards.insert(id.clone(), card);
    let mut read = source::model(&s.data, s.model.now);
    s.model.asks = std::mem::take(&mut read.asks);
    s.show_view_keyed(views::NEEDS_PLACE);
    id
}

/// Cingulate's recorded desktop reply for a Spending Tracker approval.
/// Move the dates to the sample clock and point the scope at the sample
/// fleet's first Alfonso so the card can name it.
pub(crate) fn spend_card_scene(s: &mut App, overall: bool) {
    use alfonso_core::wire::consent;
    use serde_json::{Value, json};

    let mut reply: Value = serde_json::from_slice(if overall {
        include_bytes!(
            "../fixtures/consent-requester-astrocyte-v1/overall-limit-desktop-get-reply.json"
        )
        .as_slice()
    } else {
        include_bytes!(
            "../fixtures/consent-requester-astrocyte-v1/alfonso-limit-desktop-get-reply.json"
        )
        .as_slice()
    })
    .expect("the recorded reply");
    let result = &mut reply["result"];
    result["createdAtMs"] = json!(s.model.now - 2 * 60_000);
    result["expiresAtMs"] = json!(s.model.now + 26 * 60_000);
    if let (Some(agent_id), Some(agent)) = (
        result.pointer_mut("/scope/agent_id"),
        rail::order(&s.model, None).first(),
    ) {
        *agent_id = json!(agent.id);
    }
    let card = consent::card(&reply).expect("the card reads");
    let id = card.id.clone();
    s.data.approvals.cards.clear();
    s.data.approvals.cards.insert(id.clone(), card);
    let mut read = source::model(&s.data, s.model.now);
    s.model.asks = std::mem::take(&mut read.asks);
    s.show_view_keyed(views::NEEDS_PLACE);
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
}

pub(crate) fn approval_scene(s: &mut App, which: ApprovalScene) {
    let id = approval_sample(s, which);
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    crate::panes::ask_dialog::vault_access_scenes::picture_confirming_home(s);
}

/// Opens a pinned ask in the dialog over the Asks place. The ask is put
/// under the first Alfonso on the rail, so its header has a name and a
/// creature, and asked three hours before the sample's clock, since the
/// pinned replies were recorded at made-up times long past.
pub(crate) fn ask_scene(s: &mut App, which: AskScene) {
    use alfonso_core::model::ClosedAsk;
    use alfonso_core::wire::asks;
    use serde_json::{Value, json};

    let vector = |text| serde_json::from_str::<Value>(text).expect("pinned reply");
    let bytes = |value: &Value| serde_json::to_vec(value).expect("reply body");
    let asks_in = |body: &Value| {
        let (rows, _) = asks::pending(&bytes(body)).expect("pinned asks");
        rows.into_iter().map(|row| row.ask).collect::<Vec<_>>()
    };
    let Some(agent) = rail::order(&s.model, None).first().map(|a| a.id.clone()) else {
        return;
    };
    s.show_view_keyed(views::NEEDS_PLACE);
    if let AskScene::Closed = which {
        let reply = vector(include_str!("../fixtures/ask-closed-v1/answered-form.json"));
        let mut read = asks::closed(&bytes(&reply["reply"]));
        // Closed three hours before the sample's clock, as the row says.
        let closed_at = s.model.now - 3 * 3_600_000;
        if let Ok(Some((_, closing))) = &mut read {
            use alfonso_core::model::Closing;
            match closing {
                Closing::Answered { at, .. }
                | Closing::Dismissed { at, .. }
                | Closing::Cancelled { at, .. }
                | Closing::Proceeded { at, .. } => *at = closed_at,
                Closing::WithFonso => {}
            }
        }
        let Ok(Some((ask, _))) = &read else {
            panic!("the pinned closed ask reads whole")
        };
        let row = ClosedAsk {
            id: ask.id.clone(),
            question: ask.q.clone(),
            outcome: "answered".into(),
            answer: ask.answer.clone(),
            closed_at,
            ..ClosedAsk::default()
        };
        s.model
            .closed_asks
            .entry(agent.clone())
            .or_default()
            .insert(0, row.clone());
        crate::panes::ask_dialog::open_closed(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &agent,
            &row,
        );
        // The read a live window would make once the dialog is open.
        crate::panes::ask_dialog::land_closed(s, &row.id, read);
        return;
    }
    let mut ask = match which {
        AskScene::Plain => asks_in(
            &vector(include_str!(
                "../fixtures/desktop-operator-v1/ask-list-pending-for-user.json"
            ))["reply"],
        )
        .into_iter()
        .find(|ask| !ask.options.is_empty())
        .expect("a pinned ask with options"),
        AskScene::Form => {
            let records = vector(include_str!("../fixtures/ask-form-v1.1/records.json"));
            asks_in(&json!({ "result": [records["kinds_get"]] })).remove(0)
        }
        AskScene::Files => {
            let read = vector(include_str!(
                "../fixtures/ask-attachments-v1/ask-read-both.json"
            ));
            asks_in(&json!({ "result": [read["reply"]["result"]] })).remove(0)
        }
        AskScene::Replied | AskScene::Closed => {
            let reply = vector(include_str!(
                "../fixtures/ask-thread-deliver-v1/reply-desktop.json"
            ));
            asks_in(&json!({ "result": [reply["get"]] })).remove(0)
        }
    };
    let shift = s.model.now - 3 * 3_600_000 - ask.at;
    ask.agent = agent;
    ask.at += shift;
    for entry in &mut ask.thread {
        entry.at_ms += shift;
    }
    let id = ask.id.clone();
    s.model.asks.retain(|held| held.id != id);
    s.model.asks.push(ask);
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
}

/// The plain sample ask with a long question and three options, two of
/// which wrap in the dialog's one column, and option `readied` as a first
/// press leaves it.
pub(crate) fn ask_long_options_scene(s: &mut App, readied: Option<usize>) {
    ask_scene(s, AskScene::Plain);
    s.close_dialog(s.windows.first_id());
    let Some(ask) = s.model.asks.last_mut() else {
        return;
    };
    ask.q = "Should an unfinished order stay on the order page after the shop closes, so \
             that the customer can still send it the next morning?"
        .into();
    let template = ask.options[0].clone();
    ask.options = [
        (
            "Keep it overnight, as a setting that each shop can turn on",
            true,
        ),
        (
            "Keep it overnight for every shop, starting with the next one",
            false,
        ),
        ("Clear it at closing", false),
    ]
    .into_iter()
    .map(|(label, rec)| alfonso_core::model::AskOption {
        label: label.into(),
        detail: None,
        rec,
        ..template.clone()
    })
    .collect();
    let id = ask.id.clone();
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    if let Some(index) = readied {
        crate::panes::ask_dialog::picture_readied(s, s.windows.first_id(), index);
    }
}

pub(crate) fn ask_thread_scene(s: &mut App, opened: bool) {
    use alfonso_core::wire::ask_calls::Standing;
    use chat::items::{AskReplyCard, Item, Opens};

    ask_scene(s, AskScene::Plain);
    s.close_dialog(s.windows.first_id());
    let now = s.model.now;
    let Some(ask) = s.model.asks.last_mut() else {
        return;
    };
    let place = chat::sample::thread_example(ask, now);
    let (id, agent, question) = (ask.id.clone(), ask.agent.clone(), ask.q.clone());
    s.show_alone(agent.clone());
    s.chats.insert(
        agent.clone(),
        chat::pane::Chat::new(
            vec![Item::AskReply(AskReplyCard {
                id: "thread-example".into(),
                ask: Some(id.clone()),
                place: place.clone(),
                earlier: None,
            })],
            false,
            String::new(),
            Level::Conversation,
        ),
    );
    if opened {
        let row = Standing::Checking.closed_row(&id, &question);
        let opens = Opens {
            ask: row.id,
            outcome: row.outcome,
            answer: row.answer,
            closed_at: row.closed_at,
        };
        panes::ask_dialog::open_at_from_chat(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &agent,
            &opens,
            &question,
            place,
        );
    }
}

/// Opens `which`'s pinned ask and lands `result` as the reply to an answer
/// sent from it: the person's own `words`, or for a form its answers as
/// they start. Nothing is sent: the reply is put where one from Prefrontal
/// lands.
pub(crate) fn ask_reply_scene(
    s: &mut App,
    which: AskScene,
    words: Option<&str>,
    result: Result<Option<Vec<alfonso_core::model::ThreadEntry>>, Refused>,
) {
    use alfonso_core::wire::{Op, asks};
    ask_scene(s, which);
    let Some(ask) = s.model.asks.last().cloned() else {
        return;
    };
    let params = match (&ask.form, words) {
        (Some(form), _) => {
            let entered: Vec<_> = form
                .questions
                .iter()
                .map(alfonso_core::panes::ask_dialog::answer::first_entered)
                .collect();
            let answers =
                alfonso_core::panes::ask_dialog::answer::form_answers(Some(form), &entered)
                    .unwrap_or_default();
            asks::form_params(&ask.id, &answers, form.revision, s.model.now)
        }
        (None, words) => asks::answer_params(&ask.id, words.unwrap_or_default(), s.model.now),
    };
    s.data.ask_replies.push(source::AskReply {
        sent: source::AskSend {
            ask: ask.id.clone(),
            edition: None,
            field: Some(crate::panes::ask_dialog::ANSWER),
            question: false,
            closes: true,
        },
        send: asks::PhotoSend::new(Op::CoreAskAnswer, params, Vec::new()),
        result,
    });
}

/// Pinned inventory with a worker's permission and one unreachable module.
pub(crate) fn live_permission_readings(s: &mut App) {
    use alfonso_core::wire::permissions;
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .expect("pinned permissions reply");
    s.model.source = alfonso_core::model::Source::Live;
    s.model.now = fixture["now_ms"]
        .as_i64()
        .expect("pinned permissions clock");
    s.data
        .permissions
        .apply_read(permissions::inventory(&fixture["reply"]));
}

/// Shows how a revoke that is on its way or was refused looks, without a send.
pub(crate) fn permission_scene(s: &mut App, refused: bool) {
    use alfonso_core::panes::permissions::{Workers, picked};
    use alfonso_core::wire::permissions::{Holder, Revoke};

    live_permission_readings(s);
    pane_outside(s, Component::Permissions);
    let held = &mut s.data.permissions;
    let first = picked(held, None, Workers::default(), Some(0)).unwrap();
    let outcome = if refused {
        let grant = held
            .inventory
            .as_mut()
            .unwrap()
            .grants
            .iter_mut()
            .find(|grant| grant.id == first.id && grant.module == first.module)
            .unwrap();
        grant.holder = Holder::Module {
            id: "sample".into(),
            label: Some("Longholdernameforthefieldstationobservatory".into()),
        };
        grant.subject = "Northernfieldstationobservatorythatcollectsweatherreadings".into();
        grant.scope =
            "The collections kept by Northernfieldstationobservatorythatcollectsweatherreadings"
                .into();
        Revoke::Refused(
            "The module refused (thispermissionmustberevokedbytheoriginaladministrator).".into(),
        )
    } else {
        Revoke::Sending
    };
    held.revoked(&first, outcome, None);
}

/// Shows a revoke cingulate saved to apply later, as on a computer paired
/// with others, named `computer`: the notice over the list, the row it was
/// answered for, and a second row the list marks as waiting. Nothing is sent.
pub(crate) fn permission_pending_scene(s: &mut App, computer: &str) {
    use alfonso_core::panes::permissions::{Workers, picked};
    use alfonso_core::wire::permissions::Revoke;

    live_permission_readings(s);
    pane_outside(s, Component::Permissions);
    let held = &mut s.data.permissions;
    let grant = picked(held, None, Workers::default(), Some(0)).unwrap();
    held.revoked(&grant, Revoke::Pending(None), Some(computer.into()));
    let waiting = picked(held, None, Workers::default(), Some(1)).unwrap();
    if let Some(row) = held
        .inventory
        .as_mut()
        .and_then(|inventory| inventory.grants.iter_mut().find(|g| g.id == waiting.id))
    {
        row.revoke_pending = true;
    }
}

/// The pinned permissions in the first Alfonso's group, which lists only
/// what that Alfonso and its workers hold. The pinned holder is given to
/// the first Alfonso and one of its grants to the second, so the group
/// leaves that one out.
pub(crate) fn permission_group_scene(s: &mut App) {
    use alfonso_core::wire::permissions::Holder;

    live_permission_readings(s);
    let order = rail::order(&s.model, None);
    let [first, second] = [0, 1].map(|at| order.get(at).map(|agent| agent.id.clone()));
    let (Some(first), Some(second)) = (first, second) else {
        return;
    };
    if let Some(inventory) = s.data.permissions.inventory.as_mut() {
        for (at, grant) in inventory.grants.iter_mut().enumerate() {
            match &mut grant.holder {
                Holder::Agent { id: agent, .. } => {
                    agent.clone_from(if at == 0 { &second } else { &first });
                }
                Holder::Worker(agent) => agent.clone_from(&first),
                _ => {}
            }
        }
    }
    pane_alone(s, Component::Permissions);
}

pub(crate) fn commands_view_scene(s: &mut App, down: usize) {
    panes::commands::open(s, s.windows.first_id());
    panes::commands::scene_query(s, "GO TO");
    let event = KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    };
    for _ in 0..down {
        panes::commands::key(s, &event, &mut Tx::default());
    }
}

/// Long sample questions show that the list cuts the end of a question
/// before it cuts the asker's name and the time.
pub(crate) fn commands_ask_scene(s: &mut App) {
    let Some(example) = s.model.asks.first().cloned() else {
        return;
    };
    for at in 1..=12 {
        let mut ask = example.clone();
        ask.id = format!("sample-review-{at}");
        ask.q = format!(
            "Sample review {at}: should the field guide include a separate chapter for each kind of bird seen at the lake since the start of winter?"
        );
        s.model.asks.push(ask);
    }
    panes::commands::open(s, s.windows.first_id());
    panes::commands::scene_query(s, "sample review");
}

/// The sample split between two made-up workspaces.
pub(crate) fn workspace_scene(s: &mut App) {
    use alfonso_core::model::Workspace;

    for (at, agent) in s.model.agents.iter_mut().enumerate() {
        let (id, name) = if at < 3 {
            ("alder", "Alder Studio")
        } else {
            ("birch", "Birch Lab")
        };
        agent.workspace = Some(Workspace {
            id: id.into(),
            name: name.into(),
        });
    }
}

/// Pinned bare list reply with a join and a removal, but no connection.
pub(crate) fn live_device_approval_readings(s: &mut App) {
    device_approval_readings(s, "read_each_answerable_kind");
}

/// One of Callosum's pinned list replies, by its case id, with no connection.
pub(crate) fn device_approval_readings(s: &mut App, case: &str) {
    device_approval_sample(
        s,
        include_str!("../fixtures/device-approval-ops-v1/cases.json"),
        case,
    );
}

pub(crate) fn device_approvals_unreadable(s: &mut App) {
    live_computers_readings(s);
    live_permission_readings(s);
    device_approval_sample(
        s,
        include_str!("../fixtures/device-approval-ops-v1.8/cases.json"),
        "read_counts_what_it_cannot_read",
    );
    s.show_view_keyed("Computers");
}

fn device_approval_sample(s: &mut App, sample: &str, case: &str) {
    use alfonso_core::wire::device_approvals;
    let fixture: serde_json::Value = serde_json::from_str(sample).expect("pinned account replies");
    let list = fixture["cases"]
        .as_array()
        .expect("approval cases")
        .iter()
        .find(|recorded| recorded["id"] == case)
        .expect("pinned approvals list");
    let (list, skipped) = device_approvals::cards(&list["reply"]).expect("valid pinned reply");
    s.model.source = alfonso_core::model::Source::Live;
    s.model.now = list.cards[0].created_at.expect("pinned approval clock");
    s.data.device_approvals.landed(Ok((list, skipped)));
}

/// Opens a question over the Computers place from its pinned replies. A
/// removal's code is read from its card behind the dialog, never the dialog.
pub(crate) fn device_answer_scene(s: &mut App, index: usize, cancel: bool, refused: bool) {
    use alfonso_core::wire::device_approvals::{Answer, Decision};
    use panes::device_approvals::dialog;

    live_computers_readings(s);
    live_permission_readings(s);
    live_device_approval_readings(s);
    s.show_view_keyed("Computers");
    let mut card = s.data.device_approvals.pending().remove(index);
    if refused {
        card.device_name = "Mountainfieldstationobservatorycomputerwiththeweatherarchive".into();
    }
    s.data
        .device_approvals
        .landed(Ok((vec![card.clone()].into(), vec![])));
    let decision = if cancel {
        Decision::Cancel
    } else {
        Decision::Approve
    };
    dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        card,
        decision,
    );
    if refused {
        dialog::recorded_refusal(s, "1234-5678 9012", Answer::Refused(
            "Your account refused this (thisdeviceisnoteligiblefortheaccountwhilethepreviouscomputerhasaccess).".into(),
        ));
    }
}

pub(crate) fn live_needs_readings(s: &mut App) {
    use alfonso_core::wire::{asks, consent, decode, device_approvals, residence};
    use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
    use serde_json::Value;

    let vector = |text| serde_json::from_str::<Value>(text).expect("pinned reply");
    let bytes = |value: &Value| serde_json::to_vec(value).expect("reply body");
    let identity = vector(include_str!(
        "../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ));
    let identity: AgentFleetIdentityReply =
        decode(&bytes(&identity[0]["reply"])).expect("full identity reply");
    let Presence::Present(agents) = identity.agents else {
        panic!("pinned fleet lists Fonsos")
    };
    s.data.fleet.replace(agents);
    let fleet = vector(include_str!(
        "../fixtures/fleet-two-call-v3/core-served.json"
    ));
    for row in fleet["full"]["result"]["agents"]
        .as_array()
        .expect("fleet rows")
    {
        let row: residence::Residence = serde_json::from_value(row.clone()).expect("fleet row");
        s.data.residences.rows.insert(row.agent_id.clone(), row);
    }
    s.data.residences.read = true;

    let asks = vector(include_str!(
        "../fixtures/desktop-operator-v1/ask-list-pending-for-user.json"
    ));
    s.data
        .asks
        .apply((asks::source().full)(&bytes(&asks["reply"])).expect("pending asks reply"));
    let notice = vector(include_str!(
        "../fixtures/consent-watch-pending-v1/live-02-created.json"
    ));
    let approved = consent::card(&notice["card"]).expect("pending approval card");
    s.data.approvals.apply(consent::Update::All(vec![approved]));
    let devices = vector(include_str!(
        "../fixtures/device-approval-ops-v1/cases.json"
    ));
    let devices = devices["cases"]
        .as_array()
        .expect("device approval cases")
        .iter()
        .find(|case| case["id"] == "read_each_answerable_kind")
        .expect("device approvals reply");
    s.data
        .device_approvals
        .landed(device_approvals::cards(&devices["reply"]));

    // The pinned replies were recorded on different fleets, so the asks
    // name Alfonsos the identity list here doesn't hold. The model puts such
    // asks under no Alfonso, which is what the pane then shows.
    *s.model = source::model(&s.data, 45_000);
}

/// Shows the `component` pane of the first Alfonso on the rail as a live
/// window draws it while that Alfonso's board, work and timeline are unread.
/// The sample has all three, so they are taken away and the model is marked
/// live; nothing else about a live window is imitated.
pub(crate) fn unread(s: &mut App, component: Component) {
    let Some(agent) = rail::order(&s.model, None)
        .first()
        .map(|agent| agent.id.clone())
    else {
        return;
    };
    s.model.source = alfonso_core::model::Source::Live;
    s.model.boards.remove(&agent);
    s.model.work.remove(&agent);
    s.model.timeline.remove(&agent);
    s.show_pane_alone(agent, component);
}

/// Draws the Context pane's live form with pinned wire replies instead of
/// the built-in sample from `fixtures/sample.json`. The window is still
/// disconnected.
pub(crate) fn live_context_scene(s: &mut App) {
    if let Some(agent) = live_context_readings(s) {
        s.show_pane_alone(agent, Component::Context);
    }
}

/// The Context breakdown pane on the same pinned replies.
pub(crate) fn live_breakdown_scene(s: &mut App) {
    if let Some(agent) = live_context_readings(s) {
        s.show_pane_alone(agent, Component::Breakdown);
    }
}

/// Shows a recorded context breakdown with its cursor, and optionally the
/// same recorded part shown beside a delegated transcript. No read is queued.
pub(crate) fn breakdown_part_scene(
    s: &mut App,
    row: alfonso_core::context_parts::Row,
    reader: bool,
    long: bool,
) {
    use alfonso_core::context_parts::Row;
    use alfonso_core::panes::breakdown;
    use alfonso_core::wire::context::{self, SessionRef};
    use dialog::work::scene::{long_recorded_part, recorded_part};

    let agent = rail::order(&s.model, None)[0].id.clone();
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/mc-app-read-samples-v26/token-breakdown-long.json"
    ))
    .expect("pinned breakdown sample");
    let session: SessionRef =
        serde_json::from_value(sample["request"]["params"]["session"].clone())
            .expect("pinned context session");
    let result = context::result_of(sample["response"].to_string().as_bytes())
        .expect("pinned context reply");
    let mut reply = context::breakdown(&result).expect("pinned breakdown");
    if long {
        let alfonso = s.model.agents.iter_mut().find(|a| a.id == agent).unwrap();
        alfonso.name = "LongAlfonsoNameWithNoSpaces".repeat(12);
        if let Some(unknown) = reply
            .parts
            .iter_mut()
            .find(|part| part.part == "history_raw")
        {
            unknown.part = "LongPartNameWithNoSpaces".repeat(16);
        }
    }
    let cursor = breakdown::live_shown(&reply)
        .openable(breakdown::hosted(&session))
        .position(|part| Row::of_part(part) == Some(row))
        .expect("the requested part is in the recorded legend");
    stage_context_breakdown(s, &agent, &session, reply);
    s.show_pane_alone(agent.clone(), Component::Breakdown);
    *s.windows.scene_mut().focused_pane = Some(2);
    s.windows
        .scene_mut()
        .panes
        .breakdown
        .pick(2, &agent, cursor);
    if reader {
        let name = s.agent(&agent).unwrap().name.clone();
        let part = if long {
            long_recorded_part(row)
        } else {
            recorded_part(row)
        };
        dialog::context_part::stage(s, s.windows.first_id(), name, session, part, 2);
    }
}

/// Replays quota limits, credit and saved resets without connecting.
pub(crate) fn live_quotas_scene(s: &mut App) {
    live_quota_readings(s);
    pane_alone(s, Component::Quotas);
}

pub(crate) fn live_quota_readings(s: &mut App) {
    use alfonso_core::wire::quota::{Event, reply};
    use serde_json::{Value, from_slice, to_vec};

    let mut usage: Value = from_slice(include_bytes!("../fixtures/quota-wire-v1/usage-get.json"))
        .expect("the pinned quota reply");
    let rows = usage["result"].as_array_mut().expect("quota reply rows");
    let claude = rows
        .iter_mut()
        .find(|row| row["provider"] == "claude")
        .expect("the pinned Claude account");
    // The kinds arrived in a later recording of just that saved-reset field.
    claude["savedResets"] = from_slice(include_bytes!(
        "../fixtures/quota-wire-v3/usage-get-row-saved-resets.json"
    ))
    .expect("the pinned Claude kinds");
    rows.insert(
        3,
        from_slice(include_bytes!(
            "../fixtures/quota-wire-v2/usage-get-row-before.json"
        ))
        .expect("the pinned Codex account with multiple resets"),
    );
    s.data.quotas.apply(Event::Read(
        reply(&to_vec(&usage).unwrap()).expect("the pinned readings"),
    ));
    s.model.source = alfonso_core::model::Source::Live;
    s.model.now = chrono::DateTime::parse_from_rfc3339("2026-01-15T13:35:00Z")
        .expect("a clock shortly after the pinned readings")
        .timestamp_millis();
}

pub(crate) fn chat_mention_scene(s: &mut App, typed: &str) {
    use chat::items::{Item, Said, User};

    composer_scene_names(s, false);
    let Some(id) = s.model.agents.first().map(|agent| agent.id.clone()) else {
        return;
    };
    let rounds = [
        (
            "What should we put on the trail map?",
            "Mark the overlook and the public water fountain. They are both open all afternoon.",
        ),
        (
            "Can walkers cross the stream?",
            "The north footbridge is dry. From there the lower path goes straight to the meadow.",
        ),
        (
            "What about a shorter route for families?",
            "The orchard path is half a mile and passes the picnic tables. The sign by the gate has the opening times.",
        ),
    ];
    let items = rounds
        .into_iter()
        .enumerate()
        .flat_map(|(index, (question, reply))| {
            [
                Item::User(User {
                    id: format!("question-{index}"),
                    text: question.into(),
                    quote: None,
                    changed_by: Vec::new(),
                    about: None,
                    photos: 0,
                    files: Vec::new(),
                    sending: None,
                    time: "10:15".into(),
                }),
                Item::Said(Said {
                    id: format!("reply-{index}"),
                    markdown: reply.into(),
                    rich: None,
                    quote: None,
                    about: None,
                    time: "10:16".into(),
                }),
            ]
        })
        .collect();
    s.chats.insert(
        id.clone(),
        chat::pane::Chat::new(items, false, String::new(), Level::Conversation),
    );
    s.show_alone(id.clone());
    let pane = s.windows.scene().view.root.panes()[0].0;
    composer_mentions::scene(
        s,
        composer_mentions::BoxAt::Chat { pane, agent: id },
        Some(typed),
    );
}

/// The pinned step feed's one recorded page, as tests replay it.
#[cfg(test)]
pub(crate) fn cache_feed_page() -> serde_json::Value {
    let mut page: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/usage-steps-v1/reply-page.json"))
            .expect("pinned step feed page");
    // This one page is all the recording holds.
    page["next"] = serde_json::Value::Null;
    page
}

/// Replays one caught-up step feed `page` without connecting to
/// Subconscious, as a live window would have read it.
#[cfg(test)]
pub(crate) fn apply_cache_feed(s: &mut App, page: serde_json::Value) {
    use alfonso_core::wire::{
        decode,
        steps::{Event, FeedState},
    };
    let envelope = serde_json::to_vec(&serde_json::json!({ "result": page })).unwrap();
    s.data.steps.apply(Event::Reply(
        decode(&envelope).expect("pinned step feed reply"),
    ));
    s.data.steps.apply(Event::State(FeedState::Live));
    s.model.source = alfonso_core::model::Source::Live;
}

/// Replays Callosum's bare account list and device snapshots with no connection.
pub(crate) fn live_computers_readings(s: &mut App) {
    use alfonso_core::wire::computers::{self, DeviceEvent};
    use serde_json::Value;

    fn read_cases(fixture: &str) -> Vec<Value> {
        let mut pinned: Value = serde_json::from_str(fixture).expect("pinned Computers cases");
        match pinned["cases"].take() {
            Value::Array(cases) => cases,
            _ => panic!("pinned cases array"),
        }
    }

    let pairing = read_cases(include_str!(
        "../fixtures/computer-pairing-ops-v12/cases.json"
    ));
    let remote = read_cases(include_str!("../fixtures/remote-pairing-ops-v2/ops.json"));
    fn case<'a>(vectors: &'a [Value], id: &str) -> &'a Value {
        vectors
            .iter()
            .find(|case| case["id"] == id)
            .expect("pinned Computers reply")
    }
    let bytes = |body: &Value| serde_json::to_vec(body).expect("bare Callosum reply");
    let list = case(&pairing, "candidates_synced");
    let list = computers::list_reply(&bytes(&list["reply"])).expect("pinned account computers");
    assert!(list.1.is_empty());
    s.data.computers.apply_read(Ok(list));
    let local = case(&pairing, "devices_watch_first_notice");
    let (mut inventory, unreadable) =
        computers::inventory(&bytes(&local["notices"][0])).expect("pinned local inventory");
    let remote = case(&remote, "devices-read-computer-and-held-phone");
    let (remote, remote_unreadable) =
        computers::inventory(&bytes(&remote["outcome"]["reply"])).expect("pinned remote devices");
    assert!(unreadable.is_empty() && remote_unreadable.is_empty());
    // One vector names this computer; the other supplies the remotely added
    // devices. Their roster entries are disjoint.
    inventory.devices.extend(remote.devices);
    s.data
        .computers
        .apply_devices(DeviceEvent::Snapshot(inventory));
    s.model.source = alfonso_core::model::Source::Live;
    s.model.now = 1_800_000_046_000;
}

pub(crate) fn live_computers_scene(s: &mut App) {
    live_computers_readings(s);
    pane_alone(s, Component::Computers);
}

/// Replays a Basal overview and the details of its owned flow, with no link.
pub(crate) fn live_flows_readings(s: &mut App) {
    use alfonso_core::wire::flows;

    let overview = serde_json::from_str(include_str!("../fixtures/flows-phone-v1/overview.json"))
        .expect("pinned flow overview");
    let detail = serde_json::from_str(include_str!("../fixtures/flows-phone-v1/details.json"))
        .expect("pinned flow details");
    let (overview, unreadable) = flows::overview(&overview).expect("flow overview body");
    let (detail, detail_unreadable) = flows::details(&detail).expect("flow details body");
    s.model.now = overview.as_of;
    s.model.source = alfonso_core::model::Source::Live;
    let id = detail.flow.id.clone();
    s.data.flows.apply_list(None, Ok((overview, unreadable)));
    s.data
        .flows
        .apply_details(id.clone(), Ok((detail, detail_unreadable)));
    alfonso_core::panes::flows::pick(&mut s.data.flows, id);
}

/// The reply a pinned wire vector holds, whether it pins the body itself or
/// the body's text.
pub(crate) fn pinned_reply(fixture: &str) -> serde_json::Value {
    let vector: serde_json::Value = serde_json::from_str(fixture).expect("pinned wire vector");
    let reply = &vector["reply"];
    match reply.as_str() {
        Some(body) => serde_json::from_str(body).expect("pinned reply body"),
        None => reply.clone(),
    }
}

/// Fills the Artifacts place's list from pinned replies, with no connection
/// to Subconscious, and returns its key. The scope's own pages name each row's Alfonso and
/// project; the rows from one Alfonso's pages, added to them, name neither,
/// so they stand under "No project".
pub(crate) fn live_place_readings(s: &mut App) -> String {
    place_pages(s, Vec::new())
}

/// [`live_place_readings`], with `extra` artifact records added to the
/// scope's first page.
pub(crate) fn place_pages(s: &mut App, extra: Vec<serde_json::Value>) -> String {
    use alfonso_core::wire::artifacts;
    use serde_json::Value;

    s.model.source = alfonso_core::model::Source::Live;
    s.model.now = 1_700_000_100_000;
    let key = panes::artifacts::place_key(s, state::SCENE);
    let mut files = pinned_reply(include_str!(
        "../fixtures/content-list-for-user-v1/artifact-first-page.json"
    ));
    let items = files["result"]["items"].as_array_mut().unwrap();
    items.extend(extra);
    let operator = pinned_reply(include_str!(
        "../fixtures/artifact-list-operator-v1/operator-page.json"
    ));
    items.push(operator["result"]["items"][0].clone());
    for fixture in [
        include_str!("../fixtures/artifact-reader-v1/get-file.json"),
        include_str!("../fixtures/artifact-reader-v1/get-source-file.json"),
        include_str!("../fixtures/artifact-reader-v1/get-link.json"),
    ] {
        items.push(pinned_reply(fixture)["result"].clone());
    }
    let mut reviews = pinned_reply(include_str!(
        "../fixtures/content-list-for-user-v1/review-first-page.json"
    ));
    let rows = reviews["result"]["reviews"].as_array_mut().unwrap();
    for fixture in [
        include_str!("../fixtures/review-list-v1/first-page.json"),
        include_str!("../fixtures/review-list-v1/diff-row.json"),
    ] {
        rows.push(pinned_reply(fixture)["reviews"][0].clone());
    }
    let bytes = |body: &Value| serde_json::to_vec(body).unwrap();
    let files = artifacts::decode_artifact_list(&bytes(&files)).expect("pinned artifact list");
    let reviews = artifacts::decode_review_list(&bytes(&reviews)).expect("pinned reviews");
    for (page, unreadable) in [files, reviews] {
        assert!(
            unreadable.is_empty(),
            "unreadable recordings: {unreadable:?}"
        );
        s.data.artifacts.apply_page(&key, true, Ok(page), &[]);
    }
    key
}

/// A Markdown document made up for the reader's pictures, with each part a
/// document can hold. No module's reply holds Markdown bytes, so it comes
/// from none.
pub(crate) const SCENE_DOCUMENT: &str = "# Planting the north bed

The soil is **ready by mid April**, once the frost has passed. The
[seed list](https://example.com/seeds) has what to order.

- Turn the bed and add compost
- Sow the beans in two rows
- Water every second evening

| Row | Crop | Spacing |
|-----|------|---------|
| 1 | Beans | 10 cm |
| 2 | Peas | 5 cm |

```
water(days = 2, litres = 6)
```
";

/// The bytes pinned `artifact.read` replies hold, in order, decoded from
/// their base64.
pub(crate) fn pinned_bytes(fixtures: &[&str]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for fixture in fixtures {
        let reply = pinned_reply(fixture);
        let encoded = reply["result"]["content_b64"]
            .as_str()
            .expect("pinned bytes");
        bytes.extend(base64(encoded));
    }
    bytes
}

/// Standard base64, as the pinned reads carry bytes. Only the reader's
/// scenes read it.
pub(crate) fn base64(text: &str) -> Vec<u8> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let (mut out, mut held, mut bits) = (Vec::new(), 0u32, 0);
    for six in text.bytes().filter_map(value) {
        held = (held << 6) | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    out
}

/// The Artifacts place with every kind of row the reader shows, from
/// pinned replies with no connection to Subconscious, and the reads the
/// reader would make of them already answered. Returns the place's key.
///
/// What no pinned reply holds is made up here: the records of the picture
/// and the binary file, whose bytes are pinned reads with no record beside
/// them; the Markdown document and its record; the two texts of the stored
/// versions a review compares, whose bytes are not pinned; and the notes of
/// that review, which come from another pinned review.
pub(crate) fn live_reader_readings(s: &mut App) -> String {
    use std::sync::Arc;

    use alfonso_core::wire::artifacts::{Address, Content};
    use alfonso_core::wire::reviews;
    use serde_json::{Value, json};

    let record = |id: &str, title: &str, mime: &str, size: usize| {
        json!({
            "artifact_id": id, "title": title, "mime": mime, "byte_count": size,
            "sealed": true, "kind": "file", "created_at": 1_700_000_000_000_i64,
        })
    };
    let picture = pinned_bytes(&[include_str!(
        "../fixtures/artifact-reader-v1/read-image.json"
    )]);
    let binary = pinned_bytes(&[
        include_str!("../fixtures/artifact-reader-v1/read-paged-1.json"),
        include_str!("../fixtures/artifact-reader-v1/read-paged-2.json"),
    ]);
    let key = place_pages(
        s,
        vec![
            record(
                "art_0000000000000004",
                "art_0000000000000004.png",
                "image/png",
                picture.len(),
            ),
            record(
                "art_0000000000000005",
                "art_0000000000000005.bin",
                "application/octet-stream",
                binary.len(),
            ),
            record(
                "art_scene_document",
                "planting.md",
                "text/markdown",
                SCENE_DOCUMENT.len(),
            ),
        ],
    );
    let mut hold = |artifact: &str, mime: &str, bytes: Vec<u8>| {
        s.data.artifacts.set_content(
            Address::Artifact(artifact.to_owned()).key(),
            Content::Bytes {
                mime: mime.to_owned(),
                bytes: Arc::new(bytes),
                sealed: true,
                at: std::time::Instant::now(),
            },
        );
    };
    hold("art_0000000000000004", "image/png", picture);
    hold("art_0000000000000005", "application/octet-stream", binary);
    hold(
        "art_scene_document",
        "text/markdown",
        SCENE_DOCUMENT.as_bytes().to_vec(),
    );
    hold(
        "<snapshot-artifact-1>",
        "text/markdown",
        b"# Plan\n\nSow in three phases.\nWater twice a week.\n".to_vec(),
    );
    hold(
        "<snapshot-artifact-2>",
        "text/markdown",
        b"# Plan\n\nSow in two phases.\nWater twice a week.\n".to_vec(),
    );

    let wrapped = |body: &Value| serde_json::to_vec(&json!({ "result": body })).unwrap();
    // The review of a file, with versions from one pinned review and the
    // notes and thread of another.
    let versions: Value = serde_json::from_str(include_str!(
        "../fixtures/review-snapshots-v1/review-get.json"
    ))
    .unwrap();
    let (mut detail, _) =
        reviews::decode_detail(&wrapped(&versions["reply"])).expect("pinned review");
    detail.id = "rv_documents_newer".into();
    let noted: Value =
        serde_json::from_str(include_str!("../fixtures/reviews-v1/second-round.json")).unwrap();
    let (noted, _) = reviews::decode_detail(&wrapped(&noted["round"]["reply"]["review"]))
        .expect("pinned review with notes");
    detail.notes = noted.notes;
    s.data
        .reviews
        .apply_read("rv_documents_newer".into(), Ok((detail, Vec::new())));
    // The review of a code change, with its first page of files.
    let diff: Value =
        serde_json::from_str(include_str!("../fixtures/reviews-v1/diff-review.json")).unwrap();
    let (detail, _) = reviews::decode_detail(&wrapped(&diff["create"]["reply"]["review"]))
        .expect("pinned code change");
    s.data
        .reviews
        .apply_read("rv_documents_diff".into(), Ok((detail, Vec::new())));
    let files = reviews::decode_changes(&wrapped(&diff["firstPage"]["reply"]))
        .expect("pinned files of the change");
    s.data.reviews.apply_changes(
        "rv_documents_diff".into(),
        Ok(files),
        false,
        std::time::Instant::now(),
    );
    key
}

/// The reader on a code change that went on by a round whose files weren't
/// kept, so that those of the round before still show.
pub(crate) fn reader_files_not_kept(s: &mut App) {
    use alfonso_core::wire::reviews::{FILES_NOT_KEPT, Unread};

    const REVIEW: &str = "rv_documents_diff";
    reader_scene(s, REVIEW);
    let mut detail = s.data.reviews.by_id[REVIEW].detail.clone().unwrap();
    let mut round = detail.rounds.last().unwrap().clone();
    round.number += 1;
    detail.rounds.push(round);
    s.data.apply_review(REVIEW.into(), Ok((detail, Vec::new())));
    let refused = Err(Unread::ForGood(FILES_NOT_KEPT.into()));
    s.data.apply_review_changes(REVIEW.into(), refused, false);
}

/// The Artifacts place with the reader on the row `id`.
pub(crate) fn reader_scene(s: &mut App, id: &str) {
    let key = live_reader_readings(s);
    s.windows.scene_mut().panes.artifacts.pick(&key, id);
    s.show_view_keyed("Artifacts");
}

/// The Artifacts place over an empty list, read from pinned replies.
pub(crate) fn reader_empty_scene(s: &mut App) {
    use alfonso_core::wire::artifacts;

    s.model.source = alfonso_core::model::Source::Live;
    s.model.now = 1_700_000_100_000;
    let key = panes::artifacts::place_key(s, crate::state::SCENE);
    let bytes = |fixture| serde_json::to_vec(&pinned_reply(fixture)).unwrap();
    let (files, _) = artifacts::decode_artifact_list(&bytes(include_str!(
        "../fixtures/content-list-for-user-v1/artifact-empty.json"
    )))
    .expect("pinned empty list");
    let (reviews, _) = artifacts::decode_review_list(&bytes(include_str!(
        "../fixtures/content-list-for-user-v1/review-empty.json"
    )))
    .expect("pinned empty reviews");
    s.data.artifacts.apply_page(&key, true, Ok(files), &[]);
    s.data.artifacts.apply_page(&key, true, Ok(reviews), &[]);
    s.show_view_keyed("Artifacts");
}

/// Replays artifact and review replies without connecting. The files from
/// the reader vectors are put into the list envelope alongside its links.
pub(crate) fn live_artifacts_scene(s: &mut App) {
    if let Some(agent) = live_artifacts_with(s, Vec::new()) {
        s.show_pane_alone(agent, Component::Artifacts);
    }
}

/// The readings of [`live_artifacts_scene`], with `extra` artifact records
/// added to the Alfonso's list, without changing what the window shows.
/// Returns the Alfonso's id, which keys the list.
pub(crate) fn live_artifacts_with(s: &mut App, extra: Vec<serde_json::Value>) -> Option<String> {
    use alfonso_core::wire::artifacts;
    use serde_json::{Value, json};

    let reply = pinned_reply;
    let agent = rail::order(&s.model, None).first().map(|a| a.id.clone())?;
    let mut files = reply(include_str!(
        "../fixtures/artifact-list-operator-v1/operator-page.json"
    ));
    let items = files["result"]["items"].as_array_mut().unwrap();
    items.extend(extra);
    let another = reply(include_str!(
        "../fixtures/artifact-list-operator-v1/operator-page-2.json"
    ));
    items.push(another["result"]["items"][0].clone());
    for fixture in [
        include_str!("../fixtures/artifact-reader-v1/get-file.json"),
        include_str!("../fixtures/artifact-reader-v1/get-source-file.json"),
    ] {
        items.push(reply(fixture)["result"].clone());
    }
    let page: Value = serde_json::from_str(include_str!(
        "../fixtures/page-bundle-v1/manifest-with-omitted.json"
    ))
    .expect("pinned page manifest");
    for (title, at) in [
        ("index.html", 1_700_000_000_003_i64),
        ("img/icon.png", 1_700_000_000_002_i64),
    ] {
        let file = &page["manifest"]["files"][title];
        items.push(json!({
            "artifact_id": file["artifact"], "title": title,
            "mime": file["mime"], "byte_count": file["size"], "sealed": true,
            "created_at": at, "kind": "file",
            "owner_agent_id": agent,
        }));
    }

    let mut reviews = reply(include_str!("../fixtures/review-list-v1/first-page.json"));
    let mut diff = reply(include_str!("../fixtures/review-list-v1/diff-row.json"));
    let diff = &mut diff["reviews"][0];
    // Give the diff a reply older than the other rows so only its new reply
    // puts it first. The recorded plan review has not received a reply.
    for field in ["createdAtMs", "updatedAtMs", "lastAgentReplyAtMs"] {
        diff[field] = json!(1_699_999_999_999_i64);
    }
    diff["agentReplies"] = json!(1);
    reviews["reviews"]
        .as_array_mut()
        .unwrap()
        .push(diff.clone());

    let files = artifacts::decode_artifact_list(&serde_json::to_vec(&files).unwrap())
        .expect("pinned artifact list");
    // The review vectors pin the bare result; the wire decoder takes the envelope.
    let reviews =
        artifacts::decode_review_list(&serde_json::to_vec(&json!({"result": reviews})).unwrap())
            .expect("pinned review list");
    for reading in [files, reviews] {
        let (page, unreadable) = reading;
        assert!(
            unreadable.is_empty(),
            "unreadable recordings: {unreadable:?}"
        );
        s.data.artifacts.apply_page(&agent, true, Ok(page), &[]);
    }
    s.model.source = alfonso_core::model::Source::Live;
    Some(agent)
}

pub(crate) fn live_context_map_scene(s: &mut App) {
    context_map_scene(s, false, false, false);
}

/// Pairs the pinned context readings with a recorded transcript so the map
/// has live messages and a named tool call without connecting to the daemon.
pub(crate) fn context_map_scene(s: &mut App, kind: bool, conversation: bool, picked: bool) {
    let Some((agent, _)) = context_map_recording(s) else {
        return;
    };
    s.show_pane_alone(agent.clone(), Component::ContextMap);
    panes::context_map::stage(s, 2, &agent, kind, conversation, picked);
}

pub(crate) fn context_map_recording(s: &mut App) -> Option<(String, serde_json::Value)> {
    use alfonso_core::live_context::home_session;
    use alfonso_core::wire::context::{self, States};

    let agent = live_context_readings(s)?;
    let key = home_session(&agent, &s.data.residences).expect("pinned home");
    let session = s
        .data
        .runners
        .context_ref(key.clone())
        .expect("pinned runner");
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/mc-app-read-samples-v18/states.json"
    ))
    .expect("pinned context states sample");
    let response =
        context::result_of(sample["response"].to_string().as_bytes()).expect("pinned states reply");
    let states = context::states(&response).expect("pinned states");
    let States::Ready { messages, .. } = &states else {
        panic!("pinned states must be ready");
    };
    let mut page = chat::scenes::reply(include_bytes!(
        "../fixtures/phone-reader-say-v3/04-newest-page-without-say.json"
    ));
    let rows = page["messages"]
        .as_array_mut()
        .expect("a page has messages");
    rows.retain_mut(|message| {
        let Some(state) = messages
            .iter()
            .find(|state| message["messageId"] == state.message_id)
        else {
            return false;
        };
        // The recordings were taken separately. Align the user/agent role
        // and the read call's key with what Magic Context recorded about them.
        if state
            .items
            .iter()
            .flatten()
            .any(|item| item.origin.is_some())
        {
            message["role"] = "user".into();
        }
        if message["messageId"] == "m2" {
            for part in message["parts"].as_array_mut().into_iter().flatten() {
                if part["tool"] == "read" {
                    part["partKey"] = "tool".into();
                }
            }
        }
        true
    });
    page["nextBeforeOrdinal"] = serde_json::Value::Null;
    page["nextBeforeCursor"] = serde_json::Value::Null;
    name_the_senders(&mut page, messages);
    chat::scenes::hold_page(s, &key, &page);
    s.data.tell_chat(&key, &None);
    let now = std::time::Instant::now();
    s.data.map_states.show(std::slice::from_ref(&session));
    let held = s.data.chat_messages.of(&key, None);
    let held = held.expect("the pinned chat is held");
    let request = s
        .data
        .map_states
        .request(&session, held, now)
        .expect("pinned states are due");
    s.data.map_states.begin(&request, now);
    s.data.map_states.apply(&request, Ok(states));
    Some((agent, page))
}

/// Says of each recorded row who sent it, by what Magic Context recorded. If
/// nothing did, the list would have no entry for a row that someone else than the
/// person sent.
fn name_the_senders(
    page: &mut serde_json::Value,
    states: &[alfonso_core::wire::context::MessageState],
) {
    use alfonso_core::wire::context::Origin;

    for row in page["messages"].as_array_mut().into_iter().flatten() {
        let state = states.iter().find(|it| row["messageId"] == *it.message_id);
        let mut items = state.iter().flat_map(|state| state.items.iter().flatten());
        match items.find_map(|item| item.origin.as_ref()) {
            Some(Origin::Notice { sender }) => {
                row["notice"] = serde_json::json!({ "sender": sender });
            }
            Some(Origin::Agent { agent_id, name }) => {
                row["speaksFor"] = serde_json::json!({"agentId": agent_id, "name": name});
            }
            _ => {}
        }
    }
}

/// The Focus view before or after opening the map's largest box. There is
/// enough recorded chat after the target to show the jump to its top.
pub(crate) fn focus_context_chat(
    s: &mut App,
    which: impl state::Which,
    level: Level,
    reveal: bool,
) -> Option<(String, u64, serde_json::Value)> {
    let (agent, mut page) = context_map_recording(s)?;
    let messages = page["messages"].as_array_mut()?;
    let tail = messages
        .iter()
        .find(|message| message["role"] == "user")?
        .clone();
    let last = messages.last()?["ordinal"].as_u64()?;
    for n in 0..32 {
        let mut next = tail.clone();
        next["messageId"] = format!("later-{n}").into();
        next["ordinal"] = (last + 1 + n).into();
        messages.push(next);
    }
    s.show_page("Focus");
    let mut root = s.windows.scene().view.root.clone();
    let pane = root
        .panes()
        .into_iter()
        .find(|(_, component)| component.is_chat())?
        .0;
    root.set_agent(root.group_of(pane)?, &agent);
    root.set_chat_detail(
        pane,
        chat::levels::Detail {
            level: Some(level),
            ..Default::default()
        },
    );
    root.show_tab(pane, Component::ContextMap);
    s.set_shown_root(root);
    panes::context_map::stage(s, pane, &agent, false, false, true);
    let key = s.data.chat_of(&agent)?;
    chat::scenes::hold_page(s, &key, &page);
    if reveal {
        panes::context_map::open_picked(s, which, pane, &agent, None);
    }
    s.pane_focus(None, pane, true);
    Some((agent, pane, page))
}

/// Gives the first Alfonso on the rail a home session and what Magic
/// Context's pinned replies say about it, as a live window holds them once
/// its reads have answered, and marks the model live. Returns that Alfonso.
pub(crate) fn live_context_readings(s: &mut App) -> Option<String> {
    use alfonso_core::wire::context::{self, SessionRef};

    let agent = rail::order(&s.model, None).first().map(|a| a.id.clone())?;
    let breakdown: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/mc-app-read-samples-v18/token-breakdown.json"
    ))
    .expect("pinned breakdown sample");
    let meta: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/mc-app-read-samples-v26/meta.json"
    ))
    .expect("pinned meta sample");
    let session: SessionRef =
        serde_json::from_value(breakdown["request"]["params"]["session"].clone())
            .expect("pinned context session");
    let response = |sample: &serde_json::Value| {
        context::result_of(sample["response"].to_string().as_bytes()).expect("pinned context reply")
    };
    stage_context_breakdown(
        s,
        &agent,
        &session,
        context::breakdown(&response(&breakdown)).expect("pinned breakdown"),
    );
    s.data.metas.set_asked(&session);
    s.data.metas.apply(
        &session,
        Ok(context::meta(&response(&meta)).expect("pinned meta")),
    );
    s.model.now = meta["response"]["result"]["as_of_ms"]
        .as_i64()
        .expect("pinned reply time");
    Some(agent)
}

pub(crate) fn stage_context_breakdown(
    s: &mut App,
    agent: &str,
    session: &alfonso_core::wire::context::SessionRef,
    reply: alfonso_core::wire::context::Breakdown,
) {
    let row = serde_json::from_value(serde_json::json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": session.harness, "session": session.session, "state": "active"},
    }))
    .expect("sample home in the fleet view");
    s.data.residences.rows.insert(agent.into(), row);
    s.data.residences.read = true;
    s.data.runners.answered(
        (session.harness.clone(), session.session.clone()),
        Ok(Some(session.runner.clone())),
        None,
        std::time::Instant::now(),
    );
    s.data.breakdowns.set_asked(session);
    s.data.breakdowns.apply(session, Ok(reply));
    s.model.source = alfonso_core::model::Source::Live;
}

pub(crate) fn at_level(s: &mut App, level: Level) {
    let agent = s.windows.scene().focus.clone();
    s.chat_pick(s.windows.first_id(), &agent, level);
}

/// Shows the chat of the `nth` Alfonso on the rail in a view of its own,
/// at `level` if one is given.
pub(crate) fn alone(s: &mut App, nth: usize, level: Option<Level>) {
    let Some(agent) = rail::order(&s.model, None)
        .get(nth)
        .map(|agent| agent.id.clone())
    else {
        return;
    };
    if let Some(level) = level {
        s.chat_pick(s.windows.first_id(), &agent, level);
    }
    s.show_alone(agent);
}

/// Shows a title bar with steps available before the first frame.
pub(crate) fn history_scene(s: &mut App, back: bool, third_page: bool) {
    s.show_page("Focus");
    s.note_place();
    s.show_page("Transcripts");
    s.note_place();
    if third_page {
        s.show_page("Fleet");
        s.note_place();
    }
    if back
        && let Some(to) = {
            let place = s.place_of(s.windows.first_id());
            s.windows.scene_mut().pages.history.back(place)
        }
    {
        s.show_view_keyed(&to.view);
        let place = s.place_of(s.windows.first_id());
        s.windows.scene_mut().pages.history.arrived(place);
    }
}
