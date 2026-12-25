//! Pictures of the Simulator tab with no daemon, in three states (an Alfonso at its
//! limit, the same Alfonso at another limit, and a limit with no Alfonso), one with
//! long words in every place a name or a title goes, one at 30,000 tokens (more
//! than the limit could once be set to) and one whose field was left with a number
//! Magic Context doesn't take. The memories' kinds, importance and sizes are fixed
//! across the scenes; their words are made up.

use alfonso_core::magic_context::{
    place::{Destination, Tab},
    simulator::{Answer, HasNow, Query, Ranking, Who},
};
use alfonso_core::wire::memories::{self, fit::Fit};
use serde_json::{Value, json};
use std::time::Instant;

use super::super::{ATLAS, project_pages, scene as base_scene};
use crate::state::App;

/// Which picture.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Story {
    Rest,
    Limit,
    LimitOnly,
    Long,
    /// An Alfonso at 30,000 tokens beside the project's 4,000.
    High,
    /// An Alfonso at its limit, its field left with 499.
    OutOfRange,
}

/// The rows the pictures show: id, words, kind, importance (none for one
/// not scored), size in tokens, and its mark.
struct Drawn {
    id: u64,
    words: &'static str,
    kind: &'static str,
    importance: Option<i64>,
    tokens: u64,
    permanent: bool,
    safety: bool,
}

const fn drawn(
    id: u64,
    words: &'static str,
    kind: &'static str,
    importance: Option<i64>,
    tokens: u64,
) -> Drawn {
    Drawn {
        id,
        words,
        kind,
        importance,
        tokens,
        permanent: false,
        safety: false,
    }
}

const FIRST: [Drawn; 5] = [
    Drawn {
        permanent: true,
        ..drawn(
            1101,
            "A resent order cannot reuse its old `orderNumber`: the kitchen list and the till return the already-saved order, so sending it again must make a new order under a new number.",
            "CONSTRAINTS",
            Some(72),
            43,
        )
    },
    drawn(
        1138,
        "The shop's pause switch accepts closing from any surface (till, phone, kitchen tablet) and halts new orders and card payments, but opening requires a person signed in at the counter to prevent a timer from reopening the shop (house rule 3).",
        "ARCHITECTURE",
        Some(85),
        63,
    ),
    Drawn {
        safety: true,
        ..drawn(
            1175,
            "Cake picture licensing constraints: Loaf Library (crumbly/loaf-library) is for private use only (except icons-* and borders-*, which are free) and its photos must never be copied into bakery-orders. FreshBake, tiny-oven, and Flour Kit (kneadworks) are free for shops and may be shown on the page, with their makers named.",
            "CONSTRAINTS",
            Some(82),
            75,
        )
    },
    drawn(
        1212,
        "Since 12 Oct 2026 (new page, version 3) the order page is one app written in TypeScript, for phones, tablets and the shop's computer: package and program `bakery-orders` at the repository root (`src/`), over `packages/menu` (prices, no pages).",
        "ARCHITECTURE",
        Some(78),
        229,
    ),
    drawn(
        1249,
        "The slip printer listens on the shop's network as a plain device: any computer on the same Wi-Fi that knows its name and sends the greeting can print an order by its number; the kitchen box stamps each slip copy: kitchen.",
        "ARCHITECTURE",
        Some(78),
        259,
    ),
];

/// The last three memories in the context at the project's limit.
const LAST_IN: [Drawn; 3] = [
    drawn(
        1286,
        "Ada's picture of the customers (the shop's room, 9 Nov 2026): the order page serves three groups of people: regulars, first-time visitors and offices. The group is kept in the customer list's own field `customer_kind`.",
        "ARCHITECTURE",
        Some(75),
        242,
    ),
    drawn(
        1323,
        "bakery-orders sends all changes of an order through a closed, typed `Step` list, now in the menu package (packages/menu/src/steps.ts). Every change names a Step, never a string, so the kitchen's whole work is that list.",
        "ARCHITECTURE",
        Some(74),
        79,
    ),
    drawn(
        1360,
        "Following the kitchen list succeeds before the list examines the shop's sign-in; a refusal closes the list's stream and is carried only by its last message, so every screen on the wall must check how its stream ended.",
        "ARCHITECTURE",
        Some(74),
        81,
    ),
];

/// The first memories left out at the project's limit, which fit at
/// 10,000.
const FIRST_OUT: [Drawn; 3] = [
    drawn(
        1397,
        "Helpers on the order page run only minute-long local checks (scripts/check --quick) plus one full order on the test shop, through the page's `?shop=test` address, with the tests for what changed. They never send one to the real kitchen.",
        "PROJECT_RULES",
        None,
        180,
    ),
    drawn(
        1434,
        "Printing a slip must keep the same slip number on retry so the kitchen bakes it at most once; never print again automatically.",
        "PROJECT_RULES",
        None,
        32,
    ),
    drawn(
        1471,
        "In bakery-orders, start scripts/print-test only after the slip printer's self-test has ended, never in the same minute. The test reads the paper size and saves the kitchen box's settings when it starts.",
        "PROJECT_RULES",
        None,
        132,
    ),
];

const OUT_AT_TEN: Drawn = drawn(
    1508,
    "The counter's protected buttons (refund, price change) act only through the till's own check: a half-second wait once the window settles, one-use approval dropped on closing or moving the window, and keyboard presses distinguished from touches.",
    "PROJECT_RULES",
    None,
    61,
);

const OUT_AT_TWENTY: [Drawn; 2] = [
    drawn(
        1545,
        "A menu test must fail if the cake list declares a cake with no allergies, weight or price, or if any page reads its prices from the address line.",
        "PROJECT_RULES",
        None,
        37,
    ),
    drawn(
        1582,
        "Order forms must not fill in all their missing answers at once; defaults must be set per field with a written reason so that a renamed field fails loudly instead of silently saving empty answers in the shop's list.",
        "PROJECT_RULES",
        None,
        52,
    ),
];

/// When the Alfonso's present set was chosen: 14:02 on the sample's day.
const CHOSEN_AT_MS: i64 = 1_699_970_520_000;
const PROJECT_MEMORIES: u64 = 1_060;

fn candidate(row: &Drawn, state: &str) -> Value {
    json!({"id": row.id, "level": "project", "category": row.kind,
        "importance": row.importance, "tokens": row.tokens, "state": state})
}

/// Rows the pictures don't show, standing in the ranking between the ones
/// it does.
fn filler(id: u64, importance: i64, state: &str) -> Value {
    json!({"id": id, "level": "project", "category": "ARCHITECTURE",
        "importance": importance, "tokens": 60, "state": state})
}

struct Shape {
    limit: u64,
    budget: Option<u32>,
    session: bool,
    shown: u64,
    left_out: u64,
    on_mural: u64,
    project_tokens: u64,
    candidates: Vec<Value>,
}

fn ranking(shape: Shape) -> Ranking {
    let total = shape.limit + 4_000;
    let session = shape
        .session
        .then(|| json!({"harness": "opencode2", "runner": "thalamus-harness", "session": "s"}));
    let fit: Fit = serde_json::from_value(json!({
        "project": ATLAS,
        "session": session,
        "limit": {"tokens": shape.limit,
            "source": if shape.budget.is_some() { "override" } else { "setting" }},
        "tokenizer": if shape.session {
            json!({"kind": "exact", "model": "anthropic/claude-opus-5-5"})
        } else {
            json!({"kind": "estimate", "model": null})
        },
        "pool": {"total_tokens": total, "profile_fixed_tokens": 4_000,
            "minimum_tokens": {"global": total / 6, "workspace": total / 16, "project": total * 3 / 8},
            "updates_allowance_tokens": total / 4},
        "used_tokens": {"global": 2_140, "workspace": 610, "project": shape.project_tokens,
            "total": 2_750 + shape.project_tokens},
        "counts": {"shown": shape.shown, "left_out": shape.left_out,
            "on_mural": shape.on_mural, "hidden": 0},
        "mural": if shape.session { "drawn" } else { "model_unknown" },
        "memory": "on",
        "current": if shape.session { json!({"chosen_at_ms": CHOSEN_AT_MS}) } else { Value::Null },
        "candidates": shape.candidates,
        "next": "story-next",
    }))
    .expect("the pictures' ranking reads");
    Ranking {
        fit,
        as_of_ms: CHOSEN_AT_MS,
    }
}

/// The ranking at the project's limit, 4,000: thirty-one memories fit.
fn at_setting(session: bool) -> Ranking {
    let mut rows: Vec<Value> = FIRST.iter().map(|row| candidate(row, "shown")).collect();
    rows.extend((0..23).map(|at| filler(90_000 + at, 74 + (at % 4) as i64, "shown")));
    rows.extend(LAST_IN.iter().map(|row| candidate(row, "shown")));
    rows.extend(FIRST_OUT.iter().map(|row| candidate(row, "left_out")));
    rows.extend((0..20).map(|at| filler(91_000 + at, 60, "left_out")));
    ranking(Shape {
        limit: 4_000,
        budget: None,
        session,
        shown: 31,
        left_out: 1_012,
        on_mural: 17,
        project_tokens: 5_230,
        candidates: rows,
    })
}

/// The ranking at 10,000: the first three left out at 4,000 fit now, and
/// thirty-five more after them.
fn at_ten() -> Ranking {
    above_setting(10_000)
}

/// The ranking at `limit`, above the project's 4,000, as the pictures draw
/// it at 10,000: the first three left out at 4,000 fit, and thirty-five
/// more after them.
fn above_setting(limit: u32) -> Ranking {
    let mut rows: Vec<Value> = FIRST.iter().map(|row| candidate(row, "shown")).collect();
    rows.extend((0..23).map(|at| filler(90_000 + at, 74 + (at % 4) as i64, "shown")));
    rows.extend(LAST_IN.iter().map(|row| candidate(row, "shown")));
    rows.extend(FIRST_OUT.iter().map(|row| candidate(row, "shown")));
    rows.extend((0..35).map(|at| filler(91_000 + at, 60, "shown")));
    rows.push(candidate(&OUT_AT_TEN, "left_out"));
    rows.extend((0..10).map(|at| filler(92_000 + at, 50, "left_out")));
    ranking(Shape {
        limit: u64::from(limit),
        budget: Some(limit),
        session: true,
        shown: 69,
        left_out: 991,
        on_mural: 0,
        project_tokens: 11_230,
        candidates: rows,
    })
}

/// The ranking at 20,000 with no Alfonso: about 128 fit.
fn at_twenty() -> Ranking {
    let mut rows: Vec<Value> = FIRST[..4]
        .iter()
        .map(|row| candidate(row, "shown"))
        .collect();
    rows.extend((0..20).map(|at| filler(90_000 + at, 75, "shown")));
    rows.extend(OUT_AT_TWENTY.iter().map(|row| candidate(row, "left_out")));
    ranking(Shape {
        limit: 20_000,
        budget: Some(20_000),
        session: false,
        shown: 128,
        left_out: 932,
        on_mural: 0,
        project_tokens: 21_230,
        candidates: rows,
    })
}

fn memory(template: &memories::Memory, row: &Drawn) -> memories::Memory {
    memories::Memory {
        id: row.id,
        content: row.words.into(),
        category: row.kind.into(),
        owner: ATLAS.into(),
        importance: row.importance,
        status: if row.permanent { "permanent" } else { "active" }.into(),
        safety_critical: Some(row.safety),
        ..template.clone()
    }
}

/// The project, its one Alfonso and the place, with the names the pictures
/// use.
fn setting_up(s: &mut App, long: bool) {
    base_scene(s, "story-memories");
    let (project, workspace, alfonso) = if long {
        (
            "Observatory calibration, survey planning and long-exposure archive",
            "Northern hemisphere instruments and field stations",
            "Cartographer of the southern survey charts",
        )
    } else {
        ("bakery-orders", "bakery", "Clio")
    };
    s.data.projects.registry = Some(
        serde_json::from_value(json!({
            "projects": [{"projectId": ATLAS, "name": project, "workspaceId": "wk-bakery"}],
            "workspaces": [{"workspaceId": "wk-bakery", "name": workspace}],
        }))
        .expect("the pictures' projects read"),
    );
    let stats = s
        .data
        .magic_context
        .project_stats
        .get_mut(ATLAS)
        .expect("the scene's project");
    stats.by_category = [(
        "project:architecture".to_owned(),
        memories::CategoryCount {
            active: PROJECT_MEMORIES,
            permanent: 0,
            archived: 0,
        },
    )]
    .into();
    stats.total = PROJECT_MEMORIES;
    for agent in &mut s.model.agents {
        if agent.project_id.as_deref() == Some(ATLAS) {
            agent.project_id = None;
        }
    }
    let agent = &mut s.model.agents[0];
    agent.project_id = Some(ATLAS.into());
    agent.name = alfonso.into();
    let agent = agent.id.clone();
    // The Alfonso's home chat, as Magic Context names it.
    let key = ("opencode2".to_owned(), "s".to_owned());
    s.data.residences.rows.insert(
        agent.clone(),
        serde_json::from_value(json!({
            "agentId": agent, "activity": "idle",
            "residence": {"harness": key.0, "session": key.1, "state": "active"},
        }))
        .expect("the pictures' home chat reads"),
    );
    s.data.runners.answered(
        key,
        Ok(Some("thalamus-harness".into())),
        None,
        Instant::now(),
    );
    let view = &mut *s.windows.scene_mut().magic;
    view.select(
        Destination::Project(ATLAS.into()),
        &mut s.data.magic_context.pages,
    );
    view.select_tab(Tab::Simulator);
    view.scene_focus = false;
}

pub(crate) fn scene(s: &mut App, story: Story) {
    setting_up(s, story == Story::Long);
    let session = alfonso_core::wire::context::SessionRef {
        harness: "opencode2".into(),
        runner: "thalamus-harness".into(),
        session: "s".into(),
    };
    let query = |session: Option<&alfonso_core::wire::context::SessionRef>, budget| Query {
        project: ATLAS.into(),
        session: session.cloned(),
        budget,
    };
    let template = project_pages().swap_remove(0);
    let held = &mut s.data.magic_context.simulator;
    for row in FIRST
        .iter()
        .chain(&LAST_IN)
        .chain(&FIRST_OUT)
        .chain(std::iter::once(&OUT_AT_TEN))
        .chain(&OUT_AT_TWENTY)
    {
        held.words.insert(row.id, Some(memory(&template, row)));
    }
    let view = &mut s.windows.scene_mut().magic.simulator;
    match story {
        Story::Rest | Story::OutOfRange => {
            held.set(
                query(Some(&session), None),
                Answer::Ranked(Box::new(at_setting(true))),
            );
            held.set_has_now(
                session,
                HasNow {
                    memories: Some(29),
                    updates: Some(6),
                },
            );
        }
        Story::Limit | Story::Long => {
            held.set(
                query(Some(&session), None),
                Answer::Ranked(Box::new(at_setting(true))),
            );
            held.set(
                query(Some(&session), Some(10_000)),
                Answer::Ranked(Box::new(at_ten())),
            );
            view.limit = Some(10_000);
        }
        Story::High => {
            held.set(
                query(Some(&session), None),
                Answer::Ranked(Box::new(at_setting(true))),
            );
            held.set(
                query(Some(&session), Some(30_000)),
                Answer::Ranked(Box::new(above_setting(30_000))),
            );
            view.limit = Some(30_000);
        }
        Story::LimitOnly => {
            held.set(
                query(None, None),
                Answer::Ranked(Box::new(at_setting(false))),
            );
            held.set(
                query(None, Some(20_000)),
                Answer::Ranked(Box::new(at_twenty())),
            );
            view.who = Some(Who::LimitOnly);
            view.limit = Some(20_000);
        }
    }
    view.field = rune::TextEdit::new(alfonso_core::model::number(f64::from(
        view.limit.unwrap_or(4_000),
    )));
    if story == Story::OutOfRange {
        // As the field stands once the person has typed 499 and pressed
        // Return: their words stay, and the list stays at the setting.
        view.field = rune::TextEdit::new("499");
        view.typing = true;
        view.rejected = Some("499".into());
    }
    // Headless pictures read nothing, so the rows in sight are all of them.
    view.sight = 0..40;
}
