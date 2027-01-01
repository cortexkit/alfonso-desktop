//! The README’s Focus picture, with invented readings on the sample window.

use alfonso_core::{
    appearance::Theme,
    model::{ClosedAsk, Event},
    wire::{
        asks,
        board::Board,
        consent,
        context::{Breakdown, Count, Meta, Part, SessionRef, Threshold},
        details::Details,
        memories::{Note, NotePage},
        snapshot,
    },
};
use serde_json::{Value, json};

use crate::{
    creatures, panes,
    rail::split::RailSplit,
    source,
    state::App,
    views::{Axis, Component, Extent, Node},
    window_scenes,
};

use super::super::{levels::Level, say_media};

const PICTURE: &[u8] = include_bytes!("../../../fixtures/rune-chat/pickup-times.png");
const PICTURE_SIZE: [u32; 2] = [1120, 620];
const CLIO: &str = "Clio";
// The chat page and the readings share a fixed window clock.
const NOW: i64 = 1_700_000_000_000;
const MINUTE: i64 = 60_000;

pub(crate) fn show(s: &mut App) {
    if !s.sample() {
        return;
    }
    s.pick_theme(Theme::Light);
    s.pin_sample_time(NOW);
    s.model.agents.retain(|agent| {
        matches!(
            agent.id.as_str(),
            CLIO | "Celia" | "Mae" | "Colin" | "Stella" | "Conrad"
        )
    });
    creatures::scenes::give_sample_avatars(s);
    let clio = s
        .model
        .agents
        .iter_mut()
        .find(|agent| agent.id == CLIO)
        .unwrap();
    clio.project_id = Some(clio.project.clone());
    clio.status = "The pickup page has the shop’s hours. Checking it on a phone.".into();
    let window = s.windows.scene_mut();
    *window.focus = CLIO.into();
    *window.rail_split = RailSplit::new(Some(9));
    s.edit_shown(|page| page.edit_root(|root| assert!(fit_breakdown(root))));

    context(s);
    notes(s);
    chat(s);
    board_and_timeline(s);
    approval(s);

    let readings = source::model(&s.data, s.model.now);
    s.model.boards = readings.boards;
    s.model.asks = readings.asks;
    s.model.asks_unread = readings.asks_unread;
    s.model.timeline = readings.timeline;
    s.model.closed_asks = readings.closed_asks;
    panes::status_page::scenes::linked(s);
}

/// Keep all six legend rows visible when the pane uses one column.
fn fit_breakdown(root: &mut Node) -> bool {
    match root {
        Node::Group { root, .. } => fit_breakdown(root),
        Node::Split { axis, children } => children.iter_mut().any(|child| {
            if *axis == Axis::Column
                && matches!(
                    child.node,
                    Node::Pane {
                        component: Component::Breakdown,
                        ..
                    }
                )
                && let Extent::Px(height) = &mut child.size
            {
                *height += 24.;
                true
            } else {
                fit_breakdown(&mut child.node)
            }
        }),
        Node::Pane { .. } => false,
    }
}

fn context(s: &mut App) {
    // The notes and Context panes look up the same session as the chat reader.
    let session = SessionRef {
        harness: "opencode2".into(),
        runner: "thalamus-harness".into(),
        session: "readme-pickup".into(),
    };
    let parts: Vec<_> = [
        ("history_raw", 141_000),
        ("tool_calls_results", 78_000),
        ("history_summaries", 52_000),
        ("system_prompt", 34_000),
        ("tool_definitions", 13_000),
        ("project_docs", 8_000),
    ]
    .into_iter()
    .map(|(part, tokens)| Part {
        part: part.into(),
        tokens: Some(tokens),
        estimate: false,
        count: None,
    })
    .collect();
    let window = 1_000_000;
    let breakdown = Breakdown {
        managed: true,
        total: Some(Count {
            tokens: Some(parts.iter().filter_map(|part| part.tokens).sum()),
            source: Some("provider".into()),
        }),
        window: Some(Count {
            tokens: Some(window),
            source: Some("usage".into()),
        }),
        parts,
        unattributed: Some(0),
        items: None,
    };
    window_scenes::stage_context_breakdown(s, CLIO, &session, breakdown);
    s.data.metas.set_asked(&session);
    s.data.metas.apply(
        &session,
        Ok(Meta {
            compartment_count: 7,
            newest_compartment_at_ms: Some(NOW - 12 * MINUTE),
            queued_stamp_count: 0,
            compartment_in_progress: false,
            historian_failure_count: 0,
            historian_failures_since_success: Some(0),
            historian_last_error: None,
            historian_last_error_at_ms: None,
            memory_block_count: 0,
            cache_ttl: None,
            last_response_time_ms: Some(NOW - MINUTE),
            execute_threshold: Some(Threshold {
                percentage: 65.,
                tokens: Some(window * 65 / 100),
                source: "default".into(),
            }),
            memory_packs: None,
        }),
    );
}

fn chat(s: &mut App) {
    let page: Value = serde_json::from_str(include_str!("../../../fixtures/rune-chat/readme.json"))
        .expect("the README chat reads");
    say_media::scene_picture(s, "pickup-sketch", PICTURE.to_vec(), PICTURE_SIZE);
    super::give_page(s, CLIO, &page, Level::Conversation);
}

fn notes(s: &mut App) {
    let clio = s.model.agent(CLIO).expect("Clio is on the sample rail");
    let home = crate::magic_context::notes::home(s, clio).expect("Clio has a home session");
    let notes = [
        "Six orders per ten-minute slot.",
        "The shop closes at noon on the 24th.",
        "Amber means a time is nearly full.",
    ]
    .into_iter()
    .zip(1..)
    .map(|(content, id)| Note {
        id,
        kind: "session".into(),
        status: "active".into(),
        content: content.into(),
        created_at: NOW - i64::try_from(id).unwrap() * MINUTE,
        updated_at: NOW - i64::try_from(id).unwrap() * MINUTE,
        session: None,
        condition: None,
        ready_reason: None,
    })
    .collect();
    s.panes
        .notes
        .lists
        .entry(home)
        .or_default()
        .answer(None, Ok(NotePage { notes, next: None }));
}

fn board_and_timeline(s: &mut App) {
    let lane = s.model.boards[CLIO]
        .iter()
        .find(|lane| lane.title == "Pickup planner")
        .expect("the sample board has a pickup lane")
        .clone();
    let (pane, _) = s
        .shown_panes(s.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Board)
        .expect("Focus shows Clio’s board");
    panes::board::open_scene_lane(s, pane, CLIO, &lane.id);
    s.data.apply_board(
        CLIO.into(),
        Ok(Board::Ready {
            version: "pickup-planner".into(),
            lanes: vec![lane],
            unreadable: Vec::new(),
        }),
    );

    let timeline = [
        ("work", "Started checking the pickup page on a phone"),
        ("ask", "Ada chose amber for nearly full times"),
        ("board", "Added the shop’s opening hours"),
    ]
    .into_iter()
    .zip(1..)
    .map(|((kind, text), minutes)| Event {
        at: NOW - minutes * MINUTE,
        kind: kind.into(),
        text: text.into(),
    })
    .collect();
    let color = ClosedAsk {
        id: "pickup-color".into(),
        question: "Which color should times have that are nearly full?".into(),
        outcome: "answered".into(),
        answer: Some("Amber, like the shop’s signs".into()),
        closed_at: NOW - MINUTE,
        ..Default::default()
    };
    let answered = asks::listed_closed(CLIO, &color);
    let now = crate::gate::now(s);
    s.data
        .ask_calls
        .apply_ending(&color.id, Ok(Some(answered)), now);
    let details = Details {
        timeline,
        closed_asks: vec![color],
        ..Default::default()
    };
    s.data
        .apply_agent_details(CLIO.into(), Ok((details, Vec::new())));
}

fn approval(s: &mut App) {
    s.data.asks.apply(snapshot::Update::All {
        rows: Vec::new(),
        at: None,
    });
    let card = consent::card(&json!({
        "elicitationId": "pickup-preview-approval",
        "kind": "consent",
        "state": "pending",
        "createdAtMs": NOW - MINUTE,
        "title": "Read the pickup page?",
        "prompt": "Clio wants to check that a screen reader finds every field on the pickup page.",
        "requesterName": "Browser",
        "target": {"kind": "app", "label": "Firefox"},
        "subject": {"agentId": CLIO, "label": CLIO},
        "default": "decline",
        "options": [
            {"id": "once", "label": "Allow once", "effect": "grant"},
            {"id": "decline", "label": "Don’t allow", "effect": "decline"}
        ]
    }))
    .expect("the pickup preview approval reads");
    s.data.approvals.apply(consent::Update::All(vec![card]));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{settle, top_of, window_starting};

    #[test]
    fn readme_scene_shows_consistent_context() {
        let mut rt = window_starting((1440., 1040.), show);
        settle(&mut rt, 3);
        assert!(top_of(&rt, "326k").is_some());
        assert!(top_of(&rt, "/ 1m").is_some());

        let (pane, _) = rt
            .state
            .shown_panes(rt.state.windows.first_id())
            .into_iter()
            .find(|(_, component)| *component == Component::Breakdown)
            .expect("Focus shows Clio’s context breakdown");
        let elements = rt.elements();
        for (part, amount) in [
            ("history_raw", "141k"),
            ("tool_calls_results", "78k"),
            ("history_summaries", "52k"),
            ("system_prompt", "34k"),
            ("tool_definitions", "13k"),
            ("project_docs", "8k"),
        ] {
            let row = format!("/breakdown-part-{pane}-{part}/");
            assert!(
                elements.iter().any(|el| {
                    !el.exiting
                        && el.path.contains(&row)
                        && el.text.as_deref() == Some(amount)
                        && el.visible[2] >= el.rect[2] - 0.5
                        && el.visible[3] >= el.rect[3] - 0.5
                }),
                "{part} does not show all of {amount}"
            );
        }
        assert!(top_of(&rt, "Reasoning").is_none());
    }
}
