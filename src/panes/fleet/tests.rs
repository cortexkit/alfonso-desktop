use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of, window_starting};
use alfonso_core::wire::{Link, fleet::IdentityUpdate};
use rune::Runtime;

const SAM: &str = "agent_0000000000000003";
const ADA: &str = "agent_0000000000000001";
const LONG_FLEET: usize = 120;
const VIEWPORT: &str = "fleet-scroll-2";
const ROWS: &str = "fleet-rows-2";

const CACHE_CARD_SIZE: [f32; 2] = [282., 380.];

#[test]
fn paused_fleet_card_and_sidebar_share_the_retry_line_without_resizing() {
    use crate::rail_scenes::{PAUSE_NEXT, pause_fleet};

    let active = |rt: &Runtime<App>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap()
    };
    let mut rt = window_starting((1440., 900.), |s| pause_fleet(s, false));
    settle(&mut rt, 4);
    let card = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.label.as_deref() == Some("Mae")
                && e.key.as_deref().is_some_and(|key| key.contains("-card-"))
        })
        .unwrap();
    let card_key = card.key.as_deref().unwrap();
    let rail = active(&rt, "rail-Mae");
    let colin = active(&rt, "rail-Colin").rect;
    let celia = active(&rt, "rail-Celia").rect;
    rt.update(|s, _| pause_fleet(s, true));
    settle(&mut rt, 4);
    let words = "Paused, next try 2 Jan 23:15";
    let why = "Paused: the account’s usage limit was reached. Next try: 2 Jan 23:15.";
    let label = format!("Mae, {why}");
    for key in ["rail-Mae", card_key] {
        let element = active(&rt, key);
        assert_eq!(element.help.as_deref(), Some(why));
        assert_eq!(element.label.as_deref(), Some(label.as_str()));
    }
    assert_eq!(active(&rt, "rail-Mae").rect, rail.rect);
    assert_eq!(active(&rt, "rail-Colin").rect, colin);
    assert_eq!(active(&rt, "rail-Celia").rect, celia);
    assert_eq!(active(&rt, card_key).rect[2..], card.rect[2..]);
    let drawn = |rt: &Runtime<App>, words| {
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(words) && !e.text_cut)
            .count()
    };
    assert_eq!(drawn(&rt, words), 2);

    rt.update(|s, _| s.model.now = PAUSE_NEXT);
    settle(&mut rt, 4);
    assert_eq!(drawn(&rt, words), 0);
    assert_eq!(drawn(&rt, "Paused"), 2);
    assert_eq!(active(&rt, "rail-Mae").rect, rail.rect);

    rt.update(|s, _| pause_fleet(s, false));
    settle(&mut rt, 4);
    assert_eq!(drawn(&rt, "Paused"), 0);
    assert_eq!(active(&rt, "rail-Mae").rect, rail.rect);
}

fn cache_card() -> Runtime<App> {
    fn draw(s: &App, _: &mut rune::Cx<App>) -> El {
        let agent = s.model.agent("Clio").unwrap();
        let [w, h] = CACHE_CARD_SIZE;
        let rep = CardRep::for_size(w, h);
        let content = rules::card(&s.model, agent, rep, w);
        let cache = content
            .parts
            .iter()
            .find_map(|part| match part {
                CardPart::Cache(cache) => Some(cache),
                _ => None,
            })
            .expect("the card has a cache footer");
        let (_, bars) = rules::mini_bars(
            cache.turns,
            cache.bars_width,
            rules::FOOT,
            rules::spec_of_turn,
            |b| b.size,
        );
        assert_eq!(bars.len(), 34, "the card draws a full strip");
        let s = &crate::state::InWindow::new(s, crate::state::FIRST);
        let layout = RowLayout::measure(std::slice::from_ref(&content), rep, CACHE_CARD_SIZE);
        card(s, 2, agent, content, &layout, (false, false))
    }
    let app = App::with_config(
        crate::state::Options {
            sample: true,
            ..Default::default()
        },
        None,
        true,
    );
    let [w, h] = CACHE_CARD_SIZE;
    let mut rt = Runtime::new(app, draw, (w, h), rune::Env::new(false, 1.));
    rt.frame(0.);
    rt
}

fn reference_fleet(size: (f32, f32)) -> Runtime<App> {
    let scene = crate::reference_scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "ref-fleet")
        .unwrap()
        .1;
    let mut rt = window_starting(size, scene);
    settle(&mut rt, 4);
    rt
}

fn on_card(rt: &Runtime<App>, name: &str) -> Vec<rune::runtime::ElementInfo> {
    let elements = rt.elements();
    let card = elements
        .iter()
        .find(|e| {
            !e.exiting
                && e.label.as_deref() == Some(name)
                && e.key.as_deref().is_some_and(|key| key.contains("-card-"))
        })
        .unwrap();
    let path = format!("{}/", card.path);
    elements
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&path))
        .collect()
}

fn chart_and_rate<'a>(
    card: &'a [rune::ElementInfo],
    rate: &str,
) -> (&'a rune::ElementInfo, &'a rune::ElementInfo) {
    let rate = card
        .iter()
        .find(|e| e.text.as_deref() == Some(rate))
        .unwrap();
    let chart = card
        .iter()
        .find(|e| e.parent == rate.parent && e.role == "image")
        .unwrap();
    (chart, rate)
}

#[test]
fn the_project_and_program_use_the_width_below_name_and_state() {
    let rt = reference_fleet((1728., 1080.));
    let card = on_card(&rt, "Clio");
    let text = |words: &str| {
        card.iter()
            .find(|e| e.text.as_deref() == Some(words))
            .unwrap()
    };
    let place = text("bakery-orders · OpenCode 2");
    let name = text("Clio");
    let state = text("Working · 9m");
    assert!(
        !place.text_cut,
        "the project and program fit below the state"
    );
    assert!(state.rect[1] < place.rect[1] && name.rect[1] < place.rect[1]);
    assert!(state.rect[0] > name.rect[0] && place.rect[0] == name.rect[0]);
    assert!(place.rect[0] + place.rect[2] >= state.rect[0] + state.rect[2]);
}

#[test]
fn the_fleet_status_and_reply_use_whole_lines_before_the_chart() {
    use alfonso_core::model::{Entry, Piece};

    let mut rt = reference_fleet((1728., 1080.));
    let abel = rt
        .state
        .model
        .agents
        .iter()
        .find(|a| a.name == "Abel")
        .unwrap();
    let status_words = abel.status.clone();
    let id = abel.id.clone();
    let chart = |rt: &Runtime<App>| chart_and_rate(&on_card(rt, "Abel"), "97.0%").0.rect;
    let previous = chart(&rt);
    let reply = "The search results get a closer look every day. ".repeat(30);
    rt.update(|s, _| {
        s.model.transcripts.insert(
            id,
            vec![Entry::Agent {
                turns: None,
                working: false,
                parts: vec![Piece::Text {
                    text: reply.clone(),
                }],
            }],
        );
    });
    settle(&mut rt, 4);
    let card = on_card(&rt, "Abel");
    let text = |words: &str| {
        card.iter()
            .find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|text| text.starts_with(words))
            })
            .unwrap()
    };
    // Two or three whole lines, as wide as the system's typeface makes them.
    let status = text(&status_words).text_size.unwrap()[1];
    assert!([40., 60.].contains(&status), "{status}");
    let reply = text("The search results get a closer look");
    let lines = reply.text_size.unwrap()[1] / REPLY_TYPE.line_height;
    assert!(
        reply.text_cut && lines > 3. && (lines - lines.round()).abs() < 0.05,
        "{lines} lines"
    );
    let remaining = previous[1] - reply.rect[1] - reply.rect[3] - S8;
    assert!(
        (-0.5..REPLY_TYPE.line_height).contains(&remaining),
        "{remaining} points left"
    );
    assert_eq!(
        chart(&rt),
        previous,
        "a longer reply must not move the chart"
    );
}

#[test]
fn the_fleet_chart_without_context_keeps_its_rate_at_the_left() {
    let rt = reference_fleet((1728., 1080.));
    let card = on_card(&rt, "Conrad");
    let (chart, rate) = chart_and_rate(&card, "95.9%");
    let widest = card
        .iter()
        .map(|e| e.rect[0] + e.rect[2])
        .fold(0., f32::max);
    assert!(
        rate.rect[0] + rate.rect[2] + S24 < widest,
        "the rate follows the chart rather than hugging the right edge"
    );
    assert!((rate.rect[0] - chart.rect[0] - chart.rect[2] - S8).abs() <= 0.5);
}

#[test]
fn fleet_grid_rows_align_bands_across_long_short_and_missing_content() {
    use alfonso_core::model::{AgentState, AskKind, Entry, Piece, Running};

    for size in [(1728., 1080.), (1440., 900.), (1280., 800.)] {
        let mut rt = reference_fleet(size);
        let cards: Vec<_> = shown(&rt.state, crate::state::FIRST)
            .into_iter()
            .map(|agent| (agent.id.clone(), agent.name.clone()))
            .collect();
        let elements = rt.elements();
        let viewport = elements
            .iter()
            .filter_map(|e| e.key.as_deref())
            .find(|key| key.starts_with("fleet-scroll-"))
            .unwrap();
        let first = elements
            .iter()
            .find(|e| {
                e.key.as_deref().is_some_and(|key| {
                    key.contains("-card-") && key.ends_with(&format!("-{}", cards[0].0))
                })
            })
            .unwrap();
        let [_, y, w, h] = first.rect;
        let columns = elements
            .iter()
            .filter(|e| {
                e.rect[1] == y && e.key.as_deref().is_some_and(|key| key.contains("-card-"))
            })
            .count();
        assert!(columns > 1, "no neighboring cards at {size:?}");
        let rich = CardRep::for_size(w, h) == CardRep::Rich;
        let board = rt
            .state
            .model
            .lane_counts(rt.state.model.agent(&cards[0].0).unwrap());
        assert!(!board.is_empty());
        rt.update(|s, _| {
            let ask = s
                .model
                .asks
                .iter()
                .find(|ask| ask.kind == AskKind::Ask && ask.kept.is_none())
                .unwrap()
                .clone();
            s.model.asks.clear();
            let now = s.model.now;
            for (row, members) in cards.chunks(columns).enumerate() {
                for (col, (id, _)) in members.iter().enumerate() {
                    let agent = s.model.agents.iter_mut().find(|a| a.id == *id).unwrap();
                    // Report one pending ask on each agent to preserve their order,
                    // but only list an ask for the first card of each row.
                    agent.pending = Some(1);
                    agent.state = AgentState::Working;
                    agent.since = now - (row * columns + col) as i64;
                    agent.status = if col == 0 {
                        "Waiting for the morning order count. ".repeat(12)
                    } else {
                        "Ready for pickup.".into()
                    };
                    agent.lanes = Some(board.clone());
                    agent.running = Some(Running {
                        masons: if col < 2 { col as u32 + 1 } else { 0 },
                        sidekicks: 0,
                        consults: 0,
                        campaigns: 0,
                    });
                    if col == 0 {
                        let mut ask = ask.clone();
                        ask.id = format!("order-check-{row}");
                        ask.agent.clone_from(id);
                        s.model.asks.push(ask);
                    }
                    if col < 2 {
                        s.model.transcripts.insert(
                            id.clone(),
                            vec![Entry::Agent {
                                turns: None,
                                working: false,
                                parts: vec![Piece::Text {
                                    text: "The new labels are ready.".repeat(col + 1),
                                }],
                            }],
                        );
                    } else {
                        s.model.transcripts.remove(id);
                    }
                }
            }
        });
        for (row, members) in cards.chunks(columns).enumerate() {
            rt.update(|_, tx| tx.scroll_to_y(viewport, row as f32 * (h + rules::GRID_GAP)));
            settle(&mut rt, 4);
            let cards: Vec<_> = members.iter().map(|(_, name)| on_card(&rt, name)).collect();
            let tells = |card: &[rune::ElementInfo], words: &str| {
                card.iter()
                    .find(|e| e.text.as_deref() == Some(words))
                    .map(|e| e.rect[1])
            };
            let assert_level = |kind, tops: Vec<f32>| {
                assert!(
                    tops.iter().all(|&y| (y - tops[0]).abs() < 0.05),
                    "{kind} on row {} at {size:?}: {tops:?}",
                    row + 1
                );
            };
            assert!(tells(&cards[0], "1 ask").is_some());
            assert!(cards[1..].iter().all(|card| tells(card, "1 ask").is_none()));
            for (caption, count) in [
                ("BOARD", cards.len()),
                ("RUNNING", cards.len().min(2)),
                ("LAST REPLY", if rich { cards.len().min(2) } else { 0 }),
            ] {
                let tops: Vec<_> = cards
                    .iter()
                    .filter_map(|card| tells(card, caption))
                    .collect();
                assert_eq!(
                    tops.len(),
                    count,
                    "{caption} on row {} at {size:?}",
                    row + 1
                );
                assert_level(caption, tops);
            }
            let charts = cards
                .iter()
                .map(|card| {
                    card.iter()
                        .find(|e| e.role == "image" && (e.rect[3] - rules::FOOT).abs() < 0.05)
                        .unwrap()
                        .rect[1]
                })
                .collect();
            assert_level("cache chart", charts);
            if cards.len() > 1 {
                let (long, short) = (
                    cards[0]
                        .iter()
                        .find(|e| {
                            e.text
                                .as_deref()
                                .is_some_and(|t| t.starts_with("Waiting for the morning"))
                        })
                        .unwrap(),
                    cards[1]
                        .iter()
                        .find(|e| e.text.as_deref() == Some("Ready for pickup."))
                        .unwrap(),
                );
                assert_eq!(long.rect[3], short.rect[3], "the status reserve is shared");
                assert!(long.text_cut && !short.text_cut);
            }
        }
    }
}

#[test]
fn full_fleet_cache_strip_mounts_one_element_and_keeps_the_card_within_54() {
    let rt = cache_card();
    // Card, head and status: 12; two needs pills: 7; four board lanes
    // with nine segments: 16; running work: 6; last reply: 3; footer: 10.
    let bound = 12 + 7 + 16 + 6 + 3 + 10;
    assert!(
        rt.stats.layout_nodes <= bound,
        "full card mounted {} elements, expected at most {bound}",
        rt.stats.layout_nodes
    );
    let elements = rt.elements();
    let hit = elements
        .iter()
        .find(|e| e.text.as_deref() == Some("94.7%"))
        .unwrap();
    let siblings: Vec<_> = elements
        .iter()
        .enumerate()
        .filter(|(_, e)| e.parent == hit.parent)
        .collect();
    let [(strip, drawing), (_, percentage)] = siblings.as_slice() else {
        panic!("the strip and the percentage should be the only siblings");
    };
    assert_eq!(percentage.text, hit.text);
    assert_eq!(drawing.role, "image", "the strip is a drawing");
    assert!(
        !elements.iter().any(|e| e.parent == Some(*strip)),
        "the strip mounts no children"
    );
}

#[test]
fn fleet_card_cache_strip_keeps_the_accessibility_subtree() {
    fn remove_bounds(node: &mut serde_json::Value) {
        let node = node.as_object_mut().unwrap();
        node.remove("bounds");
        if let Some(children) = node.get_mut("children").and_then(|v| v.as_array_mut()) {
            for child in children {
                remove_bounds(child);
            }
        }
    }
    let rt = cache_card();
    let key = card_key(2, "Clio");
    let mut actual = a11y_at(&rt.accessibility_json(), &key).unwrap().clone();
    remove_bounds(&mut actual);
    // What the card with individual bar elements exposes, without font-dependent bounds.
    let children: Vec<_> = [
        "Working · 9m",
        "bakery-orders · OpenCode 2",
        "Planning the pickup times with Ada. Paper sketch first, then a test page with real hours.",
        "2 asks",
        "1 approval",
        "BOARD",
        "RUNNING",
        "1 sidekick",
        "LAST REPLY",
        "Paper first. Most open questions now are about the order of the steps, and a sketch shows that in minutes. I’ll keep it honest: it only shows what the page can do.",
        "94.7%",
        "326k",
        "/ 1m",
    ].map(|name| serde_json::json!({"role": "label", "name": name})).into();
    assert_eq!(
        actual,
        serde_json::json!({"role": "button", "key": key, "name": "Clio", "actions": ["click"], "children": children})
    );
}

fn long_fleet() -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, tx| {
        let template = s.model.agents[0].clone();
        s.model.agents = (0..LONG_FLEET)
            .map(|index| {
                let name = format!("Test Fonso {index:03}");
                let mut agent = template.clone();
                agent.id.clone_from(&name);
                agent.name = name;
                agent
            })
            .collect();
        s.show_pane_alone(s.model.agents[0].id.clone(), Component::Fleet);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 4);
    rt
}

fn long_grid(rt: &Runtime<App>) -> (usize, f32) {
    let [_, _, w, h] = rect_of(rt, VIEWPORT).unwrap();
    let (columns, _, height) = rules::grid_fit(w, h, LONG_FLEET);
    (columns, height)
}

fn a11y_at<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if node["key"].as_str() == Some(key) {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| a11y_at(child, key))
}

#[test]
fn long_fleet_builds_only_cards_in_and_near_the_viewport() {
    let mut rt = long_fleet();
    let (columns, height) = long_grid(&rt);
    let viewport_h = rect_of(&rt, VIEWPORT).unwrap()[3];
    // At the top only the overscan below the viewport can contain rows.
    // Rounding up and allowing one boundary row covers a partial last row.
    let stride = height + rules::GRID_GAP;
    let bound = (((1. + OVERSCAN) * viewport_h / stride).ceil() as usize + 1) * columns;
    rt.state.windows.first().panes.fleet.built.set(0);
    rt.update(|s, _| {
        // Measure the rows built on a cache miss, not the zero-build idle case.
        let _: &mut alfonso_core::model::Model = &mut s.model;
    });
    rt.frame(0.);
    let built = rt.state.windows.first().panes.fleet.built.get();
    eprintln!("Fleet built {built} of {LONG_FLEET} cards; bound {bound}");
    assert!(
        built >= columns && built <= bound,
        "built {built} cards, expected {columns}–{bound}"
    );
}

#[test]
fn fleet_down_reveals_and_rings_a_card_beyond_the_viewport() {
    let mut rt = long_fleet();
    let [_, top, _, vh] = rect_of(&rt, VIEWPORT).unwrap();
    let (columns, height) = long_grid(&rt);
    let first_below = ((vh - rules::GRID_PAD) / (height + rules::GRID_GAP)).ceil() as usize;
    let agent_id = shown(&rt.state, crate::state::FIRST)[first_below * columns]
        .id
        .clone();
    let key = card_key(2, &agent_id);
    assert!(rect_of(&rt, &key).is_none_or(|r| r[1] >= top + vh));
    press(&mut rt, Key::Home);
    for _ in 1..first_below {
        press(&mut rt, Key::Down);
    }
    press(&mut rt, Key::Down);
    let reached = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&key))
        .expect("the reached card is built");
    assert!(
        reached.rect[1] >= top && reached.rect[1] + reached.rect[3] <= top + vh + 0.01,
        "the reached card is outside the viewport: {:?} versus {top}..{}",
        reached.rect,
        top + vh
    );
    let shown_now = shown(&rt.state, crate::state::FIRST);
    assert_eq!(
        rt.state
            .windows
            .first()
            .panes
            .fleet
            .cursor(2, &rt.state.windows.first().focus, &shown_now),
        Some(first_below * columns),
    );
    assert!(!reached.focused, "the ring is not keyboard focus");
    // The card is in sight in the frame that handled the key. Rune may take
    // several more frames to bring a border to a new colour, so let those
    // run before reading the ring's colour.
    settle(&mut rt, 40);
    let reached = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&key))
        .unwrap();
    let agent = rt.state.model.agent(&agent_id).unwrap();
    assert_eq!(
        reached.border_color,
        Some(accent(Some(agent), &rt.state.palette).color())
    );
}

#[test]
fn fleet_end_then_return_opens_the_last_alfonso_with_or_without_a_frame_between_keys() {
    for separate_frames in [false, true] {
        let mut rt = long_fleet();
        let last = shown(&rt.state, crate::state::FIRST)
            .last()
            .unwrap()
            .id
            .clone();
        let key = card_key(2, &last);
        assert!(rect_of(&rt, &key).is_none());
        rt.key(KeyEvent {
            key: Key::End,
            mods: Mods::default(),
        });
        if separate_frames {
            rt.frame(0.);
            let [_, top, _, vh] = rect_of(&rt, VIEWPORT).unwrap();
            let [_, y, _, h] = rect_of(&rt, &key).expect("End builds the last row");
            assert!(y >= top && y + h <= top + vh + 0.01);
        }
        press(&mut rt, Key::Enter);
        assert_eq!(*rt.state.windows.first().focus, last);
    }
}

#[test]
fn fleet_wheel_builds_every_row_crossing_the_viewport_in_one_frame() {
    let mut rt = long_fleet();
    let [x, y, w, h] = rect_of(&rt, VIEWPORT).unwrap();
    let (columns, row_h) = long_grid(&rt);
    let stride = row_h + rules::GRID_GAP;
    let row_keys: Vec<_> = shown(&rt.state, crate::state::FIRST)
        .chunks(columns)
        .map(|row| row_key(2, columns, &row[0].id))
        .collect();
    rt.wheel(x + w / 2., y + h / 2., -1.25 * h);
    rt.frame(0.);
    let tree = rt.accessibility_json();
    let scrolled = a11y_at(&tree, VIEWPORT).unwrap()["scroll"][1]
        .as_f64()
        .unwrap() as f32;
    assert!(
        scrolled > h / 2.,
        "wheel must move past the old overscan: {scrolled}"
    );
    for (index, key) in row_keys.iter().enumerate() {
        let expected = y + rules::GRID_PAD + stride * index as f32 - scrolled;
        if expected < y + h && expected + row_h > y {
            let [_, actual, _, height] = rect_of(&rt, key).unwrap_or_else(|| {
                panic!("missing visible row {index} after wheel scroll {scrolled}")
            });
            // A row's box holds its cards and the space under them; the
            // last row has none.
            let below = if index + 1 < row_keys.len() {
                rules::GRID_GAP
            } else {
                0.
            };
            assert!(
                (actual - expected).abs() < 1.1 && (height - row_h - below).abs() < 0.01,
                "visible row {index} is out of place: {actual} instead of {expected}"
            );
        }
    }
}

// With no rows kept beyond the viewport, Rune builds every row of a list
// whose rows have a gap between them once the viewport's edge lies in that
// gap: the edge is then inside no row, which Rune reads as rows still
// missing. So each row carries the space under it, and the list has no gap. This walks the pane through
// more than one row's height in small steps, so that its top edge and its
// bottom edge each cross from one row to the next, and counts the cards
// every draw builds.
#[test]
fn fleet_builds_only_the_rows_in_sight_at_every_scroll_position() {
    let mut rt = long_fleet();
    let [x, y, w, h] = rect_of(&rt, VIEWPORT).unwrap();
    let (columns, row_h) = long_grid(&rt);
    let stride = row_h + rules::GRID_GAP;
    let bound = ((h / stride).ceil() as usize + 1) * columns;
    let offset = |rt: &Runtime<App>| {
        a11y_at(&rt.accessibility_json(), VIEWPORT).unwrap()["scroll"][1]
            .as_f64()
            .unwrap() as f32
    };
    let start = offset(&rt);
    let steps = (stride + 2. * rules::GRID_GAP).ceil() as usize;
    for step in 1..=steps {
        rt.wheel(x + w / 2., y + h / 2., -1.);
        rt.state.windows.first().panes.fleet.built.set(0);
        rt.update(|s, _| {
            // Count the cards built at this offset, not the ones already kept.
            let _: &mut alfonso_core::model::Model = &mut s.model;
        });
        rt.frame(0.);
        let built = rt.state.windows.first().panes.fleet.built.get();
        assert!(
            built >= columns && built <= bound,
            "after {step} steps one draw built {built} cards, expected {columns} to {bound}"
        );
    }
    // The walk means something only if it went through a whole row and its
    // space, in steps too small to jump over that space.
    let walked = offset(&rt) - start;
    assert!(
        walked >= stride && walked <= 2. * steps as f32,
        "{steps} wheel steps moved the pane {walked} points; a row and its space are {stride}"
    );
}

#[test]
fn fleet_screen_reader_gets_list_size_position_and_built_card_names() {
    let rt = long_fleet();
    let (columns, _) = long_grid(&rt);
    let tree = rt.accessibility_json();
    let list = a11y_at(&tree, ROWS).unwrap();
    let agents = shown(&rt.state, crate::state::FIRST);
    assert_eq!(list["role"], "list");
    assert_eq!(list["name"], "Fonsos");
    assert_eq!(list["setSize"], agents.len().div_ceil(columns));
    let built = list["children"].as_array().unwrap();
    assert!(!built.is_empty());
    for (index, row) in built.iter().enumerate() {
        assert_eq!(row["role"], "list-item");
        assert_eq!(row["position"], index + 1);
        for agent in agents.chunks(columns).nth(index).unwrap() {
            let card = a11y_at(row, &card_key(2, &agent.id)).unwrap();
            assert_eq!(card["role"], "button");
            assert_eq!(card["name"], agent.name);
        }
    }
    let last_row = agents.chunks(columns).last().unwrap();
    assert!(a11y_at(list, &row_key(2, columns, &last_row[0].id)).is_none());
}

#[test]
fn fleet_screen_reader_scroll_mounts_further_rows() {
    let mut rt = long_fleet();
    let before = rt.accessibility_json();
    let old = a11y_at(&before, ROWS).unwrap()["children"]
        .as_array()
        .unwrap();
    let last = old.last().unwrap()["position"].as_u64().unwrap();
    assert!(rt.accessibility_action(VIEWPORT, rune::accesskit::Action::ScrollDown, None));
    rt.frame(0.);
    let after = rt.accessibility_json();
    let new = a11y_at(&after, ROWS).unwrap()["children"]
        .as_array()
        .unwrap();
    assert!(
        new.iter()
            .any(|row| row["position"].as_u64().unwrap() > last)
    );
}

#[test]
fn fleet_tab_does_not_enter_the_built_card_buttons() {
    let mut rt = long_fleet();
    let cards = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("fleet-2-card-"))
        })
        .collect::<Vec<_>>();
    assert!(!cards.is_empty());
    assert!(cards.iter().all(|e| !e.focusable));
    press(&mut rt, Key::Tab);
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some(pane_key(2).as_str()));
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn names(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter_map(|element| {
            (element.role == "button"
                && element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("fleet-2-card-")))
            .then_some(element.label)
            .flatten()
        })
        .collect()
}

#[test]
fn fleet_cards_show_the_pinned_fleet_and_open_its_alfonso() {
    let mut rt = window_of((1280., 700.));
    rt.update(|s, tx| {
        crate::live_fleet_scene(s);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 4);
    assert_eq!(names(&rt), ["Sam", "Ada", "Lin"]);
    for words in [
        "Working the fleet wire",
        "1 ask",
        "BOARD",
        "RUNNING",
        "1 mason",
        "2 sidekicks",
        "1 consult",
        "98.9%",
    ] {
        assert!(
            top_of(&rt, words).is_some(),
            "the pinned card draws {words}"
        );
    }
    assert!(top_of(&rt, "Reading…").is_none());

    press(&mut rt, Key::Home);
    press(&mut rt, Key::Text("l".into()));
    press(&mut rt, Key::Enter);
    assert_eq!(
        *rt.state.windows.first().focus,
        ADA,
        "Enter uses the same open as the rail"
    );
    let sam = rect_of(&rt, &card_key(2, SAM)).unwrap();
    click(&mut rt, sam);
    assert_eq!(
        *rt.state.windows.first().focus,
        SAM,
        "clicking the card also opens its Fonso"
    );
}

/// The live fleet holds no chat, so its cards have no last reply to show.
#[test]
fn a_card_draws_no_reply_caption_or_leading_dot_with_nothing_to_go_with_them() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        crate::live_fleet_scene(s);
        let lone = s.model.agents.iter_mut().find(|a| a.id == SAM).unwrap();
        lone.project.clear();
        lone.harness = "opencode2".into();
    });
    settle(&mut rt, 4);
    let card = rect_of(&rt, &card_key(2, SAM)).expect("Sam's card");
    assert_eq!(
        CardRep::for_size(card[2], card[3]),
        CardRep::Rich,
        "only the largest card shows a reply"
    );
    let drawn: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|el| !el.exiting)
        .filter_map(|el| el.text)
        .collect();
    assert!(
        !drawn.iter().any(|words| words == "LAST REPLY"),
        "a caption stands over no reply"
    );
    let harness: Vec<_> = drawn.iter().filter(|w| w.contains("OpenCode")).collect();
    assert!(
        harness.contains(&&"OpenCode 2".to_owned()),
        "the runner stands alone without a project: {harness:?}"
    );
}

/// The card cuts off what runs past its edge, so a kind of running work that
/// doesn't fit is counted instead of drawn, and still spoken.
#[test]
fn a_cards_running_row_draws_only_whole_kinds_and_says_them_all() {
    for (size, kinds) in [
        ((980., 640.), ["1 mason", "2 sidekicks", "+1"].as_slice()),
        (
            (1280., 800.),
            ["1 mason", "2 sidekicks", "1 consult"].as_slice(),
        ),
    ] {
        let mut rt = window_of(size);
        rt.update(|s, _| crate::live_fleet_scene(s));
        settle(&mut rt, 4);
        let card = rect_of(&rt, &card_key(2, SAM)).expect("Sam's card");
        let inside = card[0] + card[2] - 1. - rules::GRID_PAD;
        let elements = rt.elements();
        let caption = elements
            .iter()
            .find(|e| e.text.as_deref() == Some("RUNNING") && !e.exiting)
            .expect("the row's caption");
        let row: Vec<_> = elements
            .iter()
            .filter(|e| {
                let mid = e.rect[1] + e.rect[3] / 2.;
                !e.exiting
                    && e.text.is_some()
                    && e.rect[0] > caption.rect[0]
                    && e.rect[0] < card[0] + card[2]
                    && mid > caption.rect[1]
                    && mid < caption.rect[1] + caption.rect[3]
            })
            .collect();
        let drawn: Vec<_> = row.iter().filter_map(|e| e.text.as_deref()).collect();
        assert_eq!(drawn, kinds, "at {size:?}");
        for e in row {
            let end = e.rect[0] + e.rect[2];
            assert!(
                end <= inside + 0.5,
                "at {size:?} {:?} ends at {end}, past the card's inside at {inside}",
                e.text
            );
        }
        assert!(
            elements.iter().any(
                |e| !e.exiting && e.label.as_deref() == Some("1 mason, 2 sidekicks, 1 consult")
            ),
            "at {size:?} the row doesn't say all the running work"
        );
    }
}

#[test]
fn fleet_down_reaches_the_next_row_of_cards() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        s.show_pane_alone(
            s.windows.get(tx.window_key()).focus.clone(),
            Component::Fleet,
        );
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 4);
    let names = names(&rt);
    assert_eq!(&names[..4], ["Clio", "Celia", "Colin", "Mae"]);
    let at = |rt: &Runtime<App>, name: &str| {
        let id = &rt
            .state
            .model
            .agents
            .iter()
            .find(|a| a.name == name)
            .unwrap()
            .id;
        rect_of(rt, &card_key(2, id)).unwrap()
    };
    let [x, y, ..] = at(&rt, "Clio");
    assert_eq!(at(&rt, "Colin")[1], y);
    let mc = at(&rt, "Mae");
    assert_eq!(mc[0], x);
    assert!(mc[1] > y);
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(
        rt.state
            .model
            .agent(&rt.state.windows.first().focus)
            .unwrap()
            .name,
        "Mae"
    );
}

#[test]
fn fleet_notice_distinguishes_unread_failed_and_answered_empty() {
    let mut rt = window_of((520., 500.));
    rt.update(|s, _| {
        s.show_pane_alone(String::new(), Component::Fleet);
        *s.data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        *s.model = crate::source::model(&s.data, 100_000);
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Reading…").is_some());
    assert!(names(&rt).is_empty());

    let failed = "Fonsos and Projects didn’t answer in time.";
    rt.update(|s, _| {
        s.data
            .apply_fleet_identity(IdentityUpdate::Failed(failed.into()))
    });
    rt.frame(0.);
    assert!(top_of(&rt, failed).is_some());
    assert!(top_of(&rt, "Reading…").is_none());

    rt.update(|s, _| {
        s.data
            .apply_fleet_identity(IdentityUpdate::Listed(Vec::new()))
    });
    rt.frame(0.);
    assert!(top_of(&rt, failed).is_none());
    assert!(top_of(&rt, "Reading…").is_none());
    assert!(names(&rt).is_empty());
}

#[test]
fn kept_rows_fleet() {
    use crate::screen_tests::kept_rows::List;

    let mut rt = long_fleet();
    assert!(rect_of(&rt, &card_key(2, &rt.state.model.agents[0].id)).is_some());
    assert!(rect_of(&rt, &card_key(2, &rt.state.model.agents[LONG_FLEET - 1].id)).is_none());
    let rows = List::Fleet.measure(&mut rt, "fleet", Some(2));
    let before = List::Fleet.count();
    let name = "A revised Fonso";
    rt.update(|s, _| s.model.agents[0].name = name.into());
    settle(&mut rt, 4);
    assert!(List::Fleet.count() > before);
    assert!(top_of(&rt, name).is_some());
    rows.assert_kept();
}

// A card's ground is its creature's own background colour, as the avatar
// library gives it, not a paler mix of the creature's colour with the sheet.
#[test]
fn a_cards_ground_is_its_creatures_background_colour() {
    const SIZE: (u32, u32) = (900, 700);
    const WILD: &str = include_str!("../../../fixtures/avatar-image-v1/wild-port-0022.hex");
    let mut rt = window_of((SIZE.0 as f32, SIZE.1 as f32));
    rt.update(|s, _| {
        crate::live_fleet_scene(s);
        // Ada's pinned creature is a classic one, which has no background;
        // a wild genome under the same fingerprint gives her one.
        let (_, row) = s
            .data
            .genomes
            .by_agent
            .get_mut(ADA)
            .expect("the pinned fleet gives Ada a creature");
        row.genome = WILD.into();
        row.avatar_type = avatar::WILD.into();
        row.version = Some(2);
    });
    let coloured = |rt: &Runtime<App>| {
        rt.state
            .model
            .agents
            .iter()
            .any(|agent| agent.id == ADA && agent.ground.is_some())
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !coloured(&rt) && std::time::Instant::now() < deadline {
        rt.frame(1. / 60.);
    }
    assert!(coloured(&rt), "Ada's creature was never coloured");
    settle(&mut rt, 2);

    let expected = avatar::background_colour(&hex::decode(WILD.trim()).unwrap(), avatar::WILD, 2)
        .expect("wild has a background");
    let [x, y, w, _] = rect_of(&rt, &card_key(2, ADA)).expect("Ada's card is drawn");
    let image = crate::screen_tests::gpu::Pictures::sized(SIZE.0, SIZE.1).capture(&mut rt);
    // Just inside the card's top border, where its gradient starts.
    let (px, py) = ((x + w / 2.).round() as usize, (y + 3.).round() as usize);
    let at = (py * SIZE.0 as usize + px) * 4;
    let drawn = &image[at..at + 3];
    let near = drawn
        .iter()
        .zip([expected.r, expected.g, expected.b])
        .all(|(&drawn, expected)| drawn.abs_diff(expected) <= 3);
    assert!(
        near,
        "the card's top is {drawn:?}, its creature's background {:?}",
        [expected.r, expected.g, expected.b]
    );
}

/// A card's share read from cache over its newest turns reads "≈" and is
/// said "about" only when a turn the rate counts was estimated: here
/// Spending Tracker's pinned crash, judged so that the rate counts it.
#[test]
fn a_cards_cache_rate_is_approximate_only_over_a_counted_estimate() {
    use serde_json::json;

    let rate = |estimated: bool| {
        let mut rt = window_of((1280., 800.));
        rt.update(move |s, _| {
            let agent = crate::panes::cache::scenes::fleet_with_estimates(s, |rows| {
                let crash = &mut rows[2];
                crash["verdict"] = json!("stable");
                crash["cache_read"] = json!(36_000);
                crash["prompt"] = json!(36_064);
                if !estimated {
                    crash.as_object_mut().unwrap().remove("estimated");
                }
            });
            assert_eq!(agent, SAM);
        });
        settle(&mut rt, 3);
        let card = rect_of(&rt, &card_key(2, SAM)).expect("Sam's card");
        let shown = rt
            .elements()
            .into_iter()
            .filter(|el| !el.exiting)
            .find(|el| el.text.as_deref().is_some_and(|t| t.ends_with("99.8%")))
            .expect("Sam's card shows its rate");
        // The mark takes room: the rate still stands whole inside its card.
        let [wide, _] = shown.text_size.expect("the rate is laid out");
        assert!(wide <= shown.rect[2] + 0.5, "the rate is cut short");
        assert!(shown.rect[0] + shown.rect[2] <= card[0] + card[2] + 0.5);
        (shown.text.unwrap_or_default(), shown.label)
    };
    assert_eq!(
        rate(true),
        ("≈99.8%".to_string(), Some("about 99.8%".to_string()))
    );
    let (plain, said) = rate(false);
    assert_eq!(plain, "99.8%");
    assert!(
        !said.is_some_and(|said| said.contains("about")),
        "a measured rate is said as shown"
    );
}
