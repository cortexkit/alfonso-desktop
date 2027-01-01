use alfonso_core::model::Source;
use std::{cell::RefCell, rc::Rc};

use alfonso_core::wire::artifacts::{self, Artifacts, Fetch, Scope};
use rune::Runtime;

use super::*;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, press_return, recessed, rect_of, settle, top_of, window_of};

mod dialog;
mod plans;

const DIFF: &str = "repository ed8aa69..1a202a3";

fn live_window() -> (Runtime<App>, String) {
    live_window_of((520., 900.))
}

fn live_window_of(size: (f32, f32)) -> (Runtime<App>, String) {
    let mut rt = window_of(size);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, tx| {
        crate::live_artifacts_scene(s);
        tx.focus(crate::holder::pane_key(2), false);
    });
    settle(&mut rt, 2);
    (rt, agent)
}

#[test]
fn live_artifacts_shows_new_replies_then_recent_and_has_no_older_control() {
    let (rt, agent) = live_window();
    let y = |words| top_of(&rt, words).unwrap_or_else(|| panic!("missing {words}"));
    let order = [
        "NEW REPLIES",
        DIFF,
        "RECENT",
        "index.html",
        "img/icon.png",
        "plan.md",
        "Report",
        "Plan",
        "source-note.txt",
        "file.txt",
    ];
    assert!(order.windows(2).all(|w| y(w[0]) < y(w[1])));
    assert!(
        rt.state.data.artifacts.continues(&agent),
        "the pinned reply has a cursor"
    );
    assert!(top_of(&rt, "Show more").is_none());
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.label.as_deref() == Some("Show more artifacts"))
    );
}

#[test]
fn artifact_keys_and_pointer_pick_a_button_and_return_on_a_code_change_opens_the_place() {
    let (mut rt, agent) = live_window();
    let picked = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("artifact-2-"))
                    && e.item_selected
                    && !e.exiting
            })
            .map(|e| (e.role, e.label.unwrap()))
    };
    assert_eq!(picked(&rt), Some(("button", DIFF.into())));
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert_eq!(picked(&rt), Some(("button", "index.html".into())));

    let report = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("Report"))
        .unwrap();
    click(&mut rt, report.rect);
    assert_eq!(picked(&rt), Some(("button", "Report".into())));
    // Return opens a row in the reading dialog (`dialog` below), but the
    // dialog has nothing to read in a review of a code change: Return on
    // one opens the Artifacts place on it, whose reader draws it.
    rt.key(KeyEvent {
        key: Key::Home,
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert_eq!(picked(&rt), Some(("button", DIFF.into())));
    let row = rt
        .state
        .windows
        .first()
        .panes
        .artifacts
        .held(&agent)
        .unwrap()
        .to_owned();
    press_return(&mut rt, false);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Artifacts");
    let place = crate::panes::artifacts::place_key(&rt.state, crate::state::FIRST);
    assert_eq!(
        rt.state.windows.first().panes.artifacts.held(&place),
        Some(row.as_str())
    );
    assert_eq!(
        *rt.state.windows.first().panes.artifacts.filter(),
        PlaceFilter::Alfonso(agent)
    );
}

#[test]
fn the_picked_card_has_a_soft_fill_inside_the_usual_hairline() {
    let (rt, _) = live_window();
    let p = &rt.state.palette;
    let cards: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("artifact-2-"))
                && !e.exiting
        })
        .collect();
    let picked = cards
        .iter()
        .find(|e| e.item_selected)
        .expect("the first card is picked");
    assert_eq!(picked.fill, p.sheet_2, "the picked card's fill");
    assert_eq!(
        picked.border_color,
        Some(p.rule),
        "the picked card keeps the usual hairline"
    );
    let other = cards
        .iter()
        .find(|e| !e.item_selected)
        .expect("a card that is not picked");
    assert_eq!(other.fill, p.sheet);
    assert_eq!(other.border_color, Some(p.rule));
}

#[test]
fn unread_failed_and_empty_artifacts_say_what_core_knows() {
    let (mut rt, agent) = live_window();
    rt.update(|s, _| *s.data.artifacts = Artifacts::default());
    rt.frame(0.);
    assert!(top_of(&rt, "Reading artifacts…").is_some());
    // The pane is tall, so an empty list shows its title and line.
    assert!(top_of(&rt, "No artifacts yet").is_none());
    let failed = "Agent Coordination didn’t answer in time.";
    rt.update(|s, _| {
        s.data
            .apply_artifact_page(&agent, true, Err(failed.into()), &[])
    });
    rt.frame(0.);
    assert!(top_of(&rt, failed).is_some());
    assert!(top_of(&rt, "No artifacts yet").is_none());

    let empty = |vector: &str| {
        let vector: serde_json::Value = serde_json::from_str(vector).unwrap();
        serde_json::to_vec(&vector["reply"]).unwrap()
    };
    let (files, _) = artifacts::decode_artifact_list(&empty(include_str!(
        "../../../fixtures/content-list-for-user-v1/artifact-empty.json"
    )))
    .unwrap();
    let (reviews, _) = artifacts::decode_review_list(&empty(include_str!(
        "../../../fixtures/content-list-for-user-v1/review-empty.json"
    )))
    .unwrap();
    rt.update(|s, _| {
        s.data.artifacts.apply_page(&agent, true, Ok(files), &[]);
        s.data.artifacts.apply_page(&agent, true, Ok(reviews), &[]);
    });
    rt.frame(0.);
    assert!(top_of(&rt, "No artifacts yet").is_some());
    assert!(top_of(&rt, failed).is_none());
    rt.update(|s, _| {
        s.data
            .apply_artifact_page(&agent, true, Err(failed.into()), &[])
    });
    rt.frame(0.);
    assert!(top_of(&rt, "No artifacts yet").is_some());
    assert!(
        top_of(
            &rt,
            "Showing the last artifacts read. The latest read failed."
        )
        .is_some()
    );
}

#[test]
fn sample_artifacts_shows_the_answered_empty_list() {
    let mut rt = window_of((760., 170.));
    rt.update(|s, _| crate::pane_alone(s, Component::Artifacts));
    settle(&mut rt, 2);
    assert_eq!(rt.state.model.source, Source::Sample);
    assert!(top_of(&rt, "ARTIFACTS").is_some());
    assert!(top_of(&rt, "0").is_some());
    assert!(top_of(&rt, "No artifacts yet.").is_some());
    assert!(top_of(&rt, "Reading artifacts…").is_none());
}

/// A window on the Artifacts place, its list read from pinned replies.
fn place_window(size: (f32, f32)) -> (Runtime<App>, String) {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        crate::live_place_readings(s);
        s.show_view_keyed("Artifacts");
    });
    settle(&mut rt, 2);
    let key = crate::panes::artifacts::place_key(&rt.state, crate::state::FIRST);
    (rt, key)
}

/// Every key that moves the pick brings the card it picks wholly into the
/// list's viewport, down a list several times as tall and back up it, and
/// after the wheel has taken the last pick out of sight.
#[test]
fn the_picked_card_is_always_brought_into_sight() {
    for size in [(980., 640.), (520., 400.)] {
        let (mut rt, agent) = live_window_of(size);
        rt.update(|s, _| {
            let page = crate::pinned_reply(FIRST_PAGE);
            let items: Vec<_> = (0..40_i64)
                .map(|n| {
                    let mut item = page["result"]["items"][0].clone();
                    item["artifact_id"] = format!("art_more_{n:02}").into();
                    item["title"] = format!("Document {n:02}").into();
                    item["created_at"] = (1_700_000_000_000 - n * 60_000).into();
                    item
                })
                .collect();
            let body = serde_json::json!({ "result": { "items": items, "nextCursor": null } });
            let (files, unreadable) =
                artifacts::decode_artifact_list(&serde_json::to_vec(&body).unwrap()).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            let list = crate::rail::order(&s.model, None)[0].id.clone();
            s.data.artifacts.apply_page(&list, false, Ok(files), &[]);
        });
        settle(&mut rt, 2);
        let rows = {
            let listing = held(&rt.state, &agent).unwrap();
            artifacts_list::rows(&agent, &listing.rows, &rt.state.data.seen_reviews).len()
        };
        let list = viewport(2, &agent);
        let [x, top, w, h] = rect_of(&rt, &list).expect("the list");
        let reach = |rt: &mut Runtime<App>, key: Key| {
            let what = format!("{size:?} {key:?}");
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            settle(rt, 2);
            let own = &rt.state.windows.first().panes.artifacts;
            let id = own.held(&agent).expect("a picked row").to_owned();
            let [_, y, _, tall] = rect_of(rt, &card_key(2, &id)).expect("the picked card is built");
            assert!(
                y >= top - 0.01 && y + tall <= top + h + 0.01,
                "{what}: the picked card is at {y}..{}, the list shows {top}..{}",
                y + tall,
                top + h
            );
            id
        };
        let last = reach(&mut rt, Key::End);
        let first = reach(&mut rt, Key::Home);
        for (key, end) in [(Key::Down, &last), (Key::Up, &first)] {
            let mut id = String::new();
            for _ in 1..rows {
                id = reach(&mut rt, key.clone());
            }
            assert_eq!(id, *end, "{size:?}: {key:?} walks the whole list");
        }
        rt.wheel(x + w / 2., top + h / 2., -2. * h);
        settle(&mut rt, 2);
        reach(&mut rt, Key::Down);
    }
}

/// Where the control a screen reader calls `label` is drawn. The list's
/// controls leave the keyboard on the pane, so they take no focus of their
/// own.
fn spoken(rt: &Runtime<App>, label: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some(label) && !e.exiting)
        .map(|e| e.rect)
}

/// The list pane of the Artifacts place's default layout.
const PLACE_LIST: u64 = 1;

#[test]
fn the_place_lists_every_alfonsos_rows_kept_together_by_project() {
    let (rt, key) = place_window((1000., 700.));
    assert!(
        key.starts_with('@'),
        "the place reads a scope's list: {key}"
    );
    let y = |words| top_of(&rt, words).unwrap_or_else(|| panic!("missing {words}"));
    // The filter stands over the rows, then each project's rows under its
    // name; the rows with no project come first here, as they are newest.
    let order = ["Every artifact", "NO PROJECT", "plan.md", "A"];
    assert!(
        order.windows(2).all(|w| y(w[0]) < y(w[1])),
        "{:?}",
        order.map(y)
    );
    // Each project's artifacts and reviews stand together under its name.
    let a = [y("A"), y("Document 3"), y("a 1234567..abcdef1")];
    let b = [y("B"), y("Document 2"), y("review-2.md")];
    for project in [a, b] {
        assert!(project[0] < project[1] && project[0] < project[2]);
    }
    let (a_end, b_end) = (a[1].max(a[2]), b[1].max(b[2]));
    assert!(
        a_end < b[0] || b_end < a[0],
        "two projects' rows are mixed: {a:?} {b:?}"
    );
    // A row of a scope's list names its Alfonso.
    assert!(
        rt.elements().iter().any(|e| e
            .text
            .as_deref()
            .is_some_and(|t| t.starts_with("Ada \u{b7} "))),
        "a card names its Fonso"
    );
    let filter = spoken(&rt, "Showing Every artifact. Show another project or Fonso")
        .expect("the filter is a control with its spoken label");
    assert!(filter[1] < y("NO PROJECT"));
    assert!(spoken(&rt, "Show more artifacts").is_some());
    assert!(top_of(&rt, "Show more").is_some());
    assert!(
        recessed(&rt, PLACE_LIST),
        "the list sits on the recessed sheet"
    );
}

#[test]
fn the_place_list_is_read_only_while_it_is_in_sight_on_a_live_window() {
    use crate::source::artifact_reads::place_shown;

    let (mut rt, key) = place_window((1000., 700.));
    assert_eq!(
        place_shown(&rt.state, crate::state::FIRST),
        Some(key.clone())
    );
    // Another place in view: nothing to read.
    rt.update(|s, _| s.show_view_keyed("Rooms"));
    settle(&mut rt, 1);
    assert_eq!(place_shown(&rt.state, crate::state::FIRST), None);
    // An Alfonso's own list keeps its own reads; it is not the place's.
    rt.update(|s, _| crate::pane_alone(s, Component::Artifacts));
    settle(&mut rt, 1);
    assert_eq!(
        place_shown(&rt.state, crate::state::FIRST),
        None,
        "a Fonso's list was taken for the place's"
    );
    // The design sample reads nothing.
    rt.update(|s, _| {
        s.show_view_keyed("Artifacts");
        s.model.source = Source::Sample;
    });
    settle(&mut rt, 1);
    assert_eq!(place_shown(&rt.state, crate::state::FIRST), None);
}

#[test]
fn the_places_keys_pick_open_the_filter_and_ask_for_older_rows() {
    // Tall enough for the older-page control to be in sight.
    let (mut rt, key) = place_window((1400., 1200.));
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(PLACE_LIST), false));
    rt.frame(0.);
    let first = rt
        .state
        .windows
        .first()
        .panes
        .artifacts
        .held(&key)
        .map(str::to_owned);
    assert!(
        first.is_some(),
        "the row the reader shows is the picked one"
    );
    let press = |rt: &mut Runtime<App>, key: Key| {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.);
    };
    press(&mut rt, Key::Down);
    let picked = rt
        .state
        .windows
        .first()
        .panes
        .artifacts
        .held(&key)
        .map(str::to_owned);
    assert!(
        picked.is_some() && picked != first,
        "Down picks the second row"
    );
    press(&mut rt, Key::Text("f".into()));
    assert!(spoken(&rt, "Show the artifacts of…").is_some());
    press(&mut rt, Key::Escape);
    assert_eq!(
        rt.state
            .windows
            .first()
            .panes
            .artifacts
            .held(&key)
            .map(str::to_owned),
        picked,
        "f and Return keep the pick"
    );
    assert_eq!(
        crate::panes::artifacts::place_key(&rt.state, crate::state::FIRST),
        key,
        "f changes nothing the list is narrowed to"
    );
    press(&mut rt, Key::Text("m".into()));
    assert_eq!(
        rt.state.panes.artifacts.take_more(),
        HashSet::from([key.clone()]),
        "m asks for the next page"
    );
    let more = spoken(&rt, "Show more artifacts").unwrap();
    click(&mut rt, more);
    assert_eq!(
        rt.state.panes.artifacts.take_more(),
        HashSet::from([key]),
        "a press asks for the next page"
    );
    assert!(
        rt.state.panes.artifacts.take_more().is_empty(),
        "asking forgets it"
    );
}

#[test]
fn the_filter_uses_core_order_and_words_narrows_the_list_and_can_clear_it() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, tx| {
        s.model.agents.truncate(2);
        crate::artifact_scenes::filter_readings(s, false);
        tx.focus(crate::holder::pane_key(PLACE_LIST), false);
    });
    settle(&mut rt, 2);
    let all = place_key(&rt.state, crate::state::FIRST);
    let press = |rt: &mut Runtime<App>, key| {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.);
    };
    press(&mut rt, Key::Text("f".into()));
    assert!(spoken(&rt, "Show the artifacts of…").is_some());
    let ordered = || {
        let list = &rt.state.windows.first().rail_list;
        let choices = artifacts_list::filter_choices(
            &crate::rail::order(&rt.state.model, Some(list)),
            &PlaceFilter::Everything,
        );
        std::iter::once(choices.everything.title)
            .chain(choices.projects.into_iter().map(|choice| choice.title))
            .chain(choices.alfonsos.into_iter().map(|(_, choice)| choice.title))
            .collect::<Vec<_>>()
    };
    let mut options: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "option" && e.path.contains("command-list") && !e.exiting)
        .collect();
    options.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    let labels: Vec<_> = options.iter().filter_map(|e| e.label.clone()).collect();
    assert_eq!(labels, ordered(), "core's picker order is drawn");
    assert!(top_of(&rt, "PROJECTS").is_some());
    assert!(top_of(&rt, "FONSOS").is_some());
    assert!(top_of(&rt, "Showing").is_some());
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(
        *rt.state.windows.first().panes.artifacts.filter(),
        PlaceFilter::Project("project-a".into())
    );
    assert_ne!(place_key(&rt.state, crate::state::FIRST), all);
    assert!(top_of(&rt, "Document 3").is_some());
    assert!(top_of(&rt, "Document 2").is_none());
    let chip = spoken(&rt, "Showing A. Show another project or Fonso")
        .expect("the chip shows the selected project");
    click(&mut rt, chip);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(place_key(&rt.state, crate::state::FIRST), all);
    assert!(top_of(&rt, "Document 2").is_some());
}

#[test]
fn selecting_an_artifact_keeps_the_previous_file_until_its_bytes_arrive() {
    artifact_reader_with_its_replacement_held(false);
}

#[test]
fn selecting_an_unreadable_artifact_replaces_the_old_title_and_body_together() {
    artifact_reader_with_its_replacement_held(true);
}

fn artifact_reader_with_its_replacement_held(failed: bool) {
    use crate::source::reader_reads;
    use alfonso_core::wire::artifacts::Content;
    use std::{sync::Arc, time::Instant};

    const FIRST: &str = "art_waiting_first";
    const NEXT: &str = "art_waiting_next";
    const OLD: &str = "Contents of the first file";
    const NEW: &str = "Contents of the second file";
    const FAILURE: &str = "The second file could not be read.";
    let content = |words: &str| Content::Bytes {
        mime: "text/plain".into(),
        bytes: Arc::new(words.as_bytes().to_vec()),
        sealed: true,
        at: Instant::now(),
    };
    let mut rt = window_of((1728., 1080.));
    let file = |id: &str, title: &str, at: i64| {
        let mut file = crate::pinned_reply(include_str!(
            "../../../fixtures/artifact-reader-v1/get-file.json"
        ))["result"]
            .clone();
        file["artifact_id"] = id.into();
        file["title"] = title.into();
        file["created_at"] = at.into();
        file
    };
    rt.update(|s, _| {
        crate::place_pages(
            s,
            vec![
                file(FIRST, "First file.txt", 1_700_000_100_000),
                file(NEXT, "Second file.txt", 1_700_000_099_000),
            ],
        );
        s.show_view_keyed("Artifacts");
    });
    settle(&mut rt, 4);
    let key = place_key(&rt.state, crate::state::FIRST);
    let id = |rt: &Runtime<App>, artifact| {
        rt.state.data.artifacts.by_agent[&key]
            .rows
            .iter()
            .find(|row| {
                row.artifact
                    .as_ref()
                    .is_some_and(|record| record.artifact_id == artifact)
            })
            .unwrap()
            .id
            .clone()
    };
    let (initial, next) = (id(&rt, FIRST), id(&rt, NEXT));
    let initial_card =
        rect_of(&rt, &card_key(PLACE_LIST, &initial)).expect("the first file is listed");
    click(&mut rt, initial_card);
    settle(&mut rt, 4);
    rt.update(|s, _| {
        let wants = crate::panes::reader::wanted(s);
        assert!(wants.content.iter().any(|id| id == FIRST));
        s.data.artifacts.showing_content(&wants.content);
        s.data.apply_reader_content(FIRST.into(), content(OLD));
    });
    settle(&mut rt, 4);
    assert!(top_of(&rt, OLD).is_some());
    let list = crate::holder::pane_key(PLACE_LIST);
    let next_card = card_key(PLACE_LIST, &next);
    let in_reader = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.path.contains("-of-") && e.text.as_deref() == Some(words))
    };
    let bounds = |rt: &Runtime<App>| [rect_of(rt, &list), rect_of(rt, &next_card)];
    rt.update(|_, tx| tx.scroll_into_view_in(viewport(PLACE_LIST, &key), &next_card));
    settle(&mut rt, 3);
    let before = bounds(&rt);
    let old_text = in_reader(&rt, OLD).unwrap();
    let old_title = in_reader(&rt, "First file.txt").unwrap();
    assert_eq!(old_text.opacity, 1.);
    click(&mut rt, before[1].expect("next file is listed"));
    settle(&mut rt, 4);
    assert_eq!(
        rt.state.windows.first().panes.artifacts.held(&key),
        Some(next.as_str())
    );
    let wants = crate::panes::reader::wanted(&rt.state);
    let due = reader_reads::due(&rt.state.data, &wants, None);
    assert!(
        due.content
            .iter()
            .any(|address| address.artifact_id() == NEXT)
    );
    rt.update(|s, _| {
        s.data.artifacts.showing_content(&wants.content);
        reader_reads::begin(&mut s.data, &due);
    });
    for _ in 0..66 {
        rt.frame(1. / 60.);
        let body = in_reader(&rt, OLD).expect("the first file's body is still shown");
        let title = in_reader(&rt, "First file.txt").expect("its own title stays with it");
        assert_eq!(
            (body.path, body.rect, body.opacity),
            (old_text.path.clone(), old_text.rect, 0.55)
        );
        assert_eq!(
            (title.path, title.rect, title.opacity),
            (old_title.path.clone(), old_title.rect, 0.55)
        );
        assert!(in_reader(&rt, "Second file.txt").is_none());
    }
    assert_eq!(bounds(&rt), before);
    let reply = if failed {
        Content::Failed {
            reason: FAILURE.into(),
            at: Instant::now(),
        }
    } else {
        content(NEW)
    };
    rt.update(|s, _| s.data.apply_reader_content(NEXT.into(), reply));
    settle(&mut rt, 4);
    assert_eq!(
        in_reader(&rt, if failed { FAILURE } else { NEW })
            .unwrap()
            .opacity,
        1.
    );
    assert!(in_reader(&rt, "Second file.txt").is_some());
    assert!(in_reader(&rt, OLD).is_none());
    assert!(in_reader(&rt, "First file.txt").is_none());
}

#[test]
fn the_artifacts_filter_keeps_the_old_list_and_reader_until_the_new_list_answers() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, tx| {
        s.model.agents.truncate(2);
        crate::artifact_scenes::filter_readings(s, false);
        tx.focus(crate::holder::pane_key(PLACE_LIST), false);
    });
    settle(&mut rt, 3);
    let all = place_key(&rt.state, crate::state::FIRST);
    assert!(top_of(&rt, "Document 2").is_some());
    let cards = |rt: &Runtime<App>| {
        let rows = format!("artifacts-{PLACE_LIST}-rows");
        rt.elements()
            .into_iter()
            .filter(|e| {
                !e.exiting && e.path.contains(&rows) && (e.key.is_some() || e.text.is_some())
            })
            .map(|e| (e.path, e.rect, e.text))
            .collect::<Vec<_>>()
    };
    let before = cards(&rt);
    assert!(!before.is_empty());
    let reader = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter(|e| {
                !e.exiting && e.path.contains("reader-") && (e.key.is_some() || e.text.is_some())
            })
            .map(|e| (e.path, e.rect, e.text))
            .collect::<Vec<_>>()
    };
    let side = reader(&rt);
    assert!(!side.is_empty());
    let opacity = |rt: &Runtime<App>| {
        let content = format!("artifacts-{PLACE_LIST}-content");
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(&content))
            .unwrap()
            .opacity
    };
    rt.key(KeyEvent {
        key: Key::Text("f".into()),
        mods: Mods::default(),
    });
    rt.frame(0.);
    let b = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "option" && e.label.as_deref() == Some("B"))
        .unwrap();
    click(&mut rt, b.rect);
    settle(&mut rt, 3);
    let chosen = place_key(&rt.state, crate::state::FIRST);
    assert_ne!(chosen, all);
    assert_eq!(super::drawn_place_key(&rt.state, crate::state::FIRST), all);
    assert_eq!(cards(&rt), before);
    assert_eq!(opacity(&rt), 1.);
    rt.frame(0.13);
    settle(&mut rt, 3);
    assert_eq!(cards(&rt), before);
    assert_eq!(reader(&rt), side);
    assert_eq!(opacity(&rt), 0.55);

    rt.update(|s, _| {
        let body = serde_json::to_vec(&crate::pinned_reply(include_str!(
            "../../../fixtures/content-list-for-user-v1/artifact-project-filter.json"
        )))
        .unwrap();
        let (files, _) = alfonso_core::wire::artifacts::decode_artifact_list(&body).unwrap();
        s.data.artifacts.apply_page(&chosen, true, Ok(files), &[]);
        let body = serde_json::to_vec(&crate::pinned_reply(include_str!(
            "../../../fixtures/content-list-for-user-v1/review-project-filter.json"
        )))
        .unwrap();
        let (reviews, _) = alfonso_core::wire::artifacts::decode_review_list(&body).unwrap();
        s.data.artifacts.apply_page(&chosen, true, Ok(reviews), &[]);
    });
    settle(&mut rt, 3);
    assert_eq!(
        super::drawn_place_key(&rt.state, crate::state::FIRST),
        chosen
    );
    assert_eq!(opacity(&rt), 1.);
    assert_ne!(cards(&rt), before);
}

#[test]
fn m_requests_one_older_page_with_the_held_cursors_and_never_without_a_page() {
    let (mut rt, scope) = place_window((1728., 1080.));
    let requests = Rc::new(RefCell::new(Vec::new()));
    let sent = requests.clone();
    rt.update(move |s, tx| {
        s.panes.artifacts.place_calls = Some(Box::new(move |data, key, fetch| {
            let Fetch::Next(files, reviews) = fetch else {
                replay_first_page(data, key, FIRST_PAGE, FIRST_REVIEWS);
                return;
            };
            sent.borrow_mut().push((key.to_string(), files, reviews));
        }));
        tx.focus(crate::holder::pane_key(PLACE_LIST), false);
    });
    rt.frame(0.);
    let press = |rt: &mut Runtime<App>| {
        rt.key(KeyEvent {
            key: Key::Text("m".into()),
            mods: Mods::default(),
        });
        settle(rt, 2);
    };
    let Some(Fetch::Next(files, reviews)) = rt.state.data.artifacts.more_request(&scope) else {
        panic!("the fixtures have more");
    };
    assert!(files.is_some() && reviews.is_some());
    press(&mut rt);
    press(&mut rt);
    assert_eq!(*requests.borrow(), [(scope.clone(), files, reviews)]);
    assert!(
        spoken(&rt, "Show more artifacts").is_some(),
        "the continuing list keeps core's words during the read"
    );
    rt.update(move |s, _| {
        // This answer ends the read with no more pages, keeping the rows held.
        // A page from only one of the two watched lists cannot end the read.
        s.data
            .artifacts
            .apply_page(&scope, false, Ok(artifacts::Page::default()), &[]);
    });
    rt.frame(0.);
    assert!(spoken(&rt, "Show more artifacts").is_none());
    press(&mut rt);
    assert_eq!(requests.borrow().len(), 1);
}

const FIRST_PAGE: &str =
    include_str!("../../../fixtures/content-list-for-user-v1/artifact-first-page.json");
const WORKSPACE_PAGE: &str =
    include_str!("../../../fixtures/content-list-for-user-v1/artifact-workspace-filter.json");
const FIRST_REVIEWS: &str =
    include_str!("../../../fixtures/content-list-for-user-v1/review-first-page.json");
const EMPTY_REVIEWS: &str =
    include_str!("../../../fixtures/content-list-for-user-v1/review-empty.json");

fn replay_first_page(data: &mut crate::source::Data, key: &str, files: &str, reviews: &str) {
    let bytes = |fixture| serde_json::to_vec(&crate::pinned_reply(fixture)).unwrap();
    let (files, _) = artifacts::decode_artifact_list(&bytes(files)).unwrap();
    let (reviews, _) = artifacts::decode_review_list(&bytes(reviews)).unwrap();
    // The fixtures record the two lists separately. End the combined read
    // before applying their rows and cursors to it.
    data.apply_artifact_page(key, true, Ok(artifacts::Page::default()), &[]);
    for page in [files, reviews] {
        data.apply_artifact_page(key, true, Ok(page), &[]);
    }
}

#[track_caller]
fn wait_for_artifact(rt: &mut Runtime<App>, title: &str) {
    for _ in 0..120 {
        if top_of(rt, title).is_some() {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(
        top_of(rt, title).is_some(),
        "the window never showed {title}"
    );
}

#[test]
fn two_artifacts_place_windows_read_their_own_keys_and_page_their_own_lists() {
    use alfonso_core::model::Workspace;

    let (mut rt, b) = two_windows();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let sent = calls.clone();
    rt.update(move |s, tx| {
        s.model.source = Source::Live;
        for (agent, (id, name)) in s.model.agents.iter_mut().zip([
            ("workspace-a", "Workspace A"),
            ("workspace-b", "Workspace B"),
        ]) {
            agent.workspace = Some(Workspace {
                id: id.into(),
                name: name.into(),
            });
        }
        s.windows.get_mut(tx.window_key()).rail_list.choices =
            vec![alfonso_core::panes::rail::Choice::Workspace(
                "workspace-a".into(),
            )];
        s.panes.artifacts.place_calls = Some(Box::new(move |data, key, fetch| match fetch {
            Fetch::Fresh(1) => {
                sent.borrow_mut().push((key.to_owned(), None));
                let scope = Scope::of_key(key).unwrap();
                let fixture = match scope.workspace.as_deref() {
                    Some("workspace-a") => WORKSPACE_PAGE,
                    None => FIRST_PAGE,
                    other => panic!("unexpected workspace: {other:?}"),
                };
                replay_first_page(data, key, fixture, EMPTY_REVIEWS);
            }
            Fetch::Next(files, reviews) => {
                assert!(reviews.is_none());
                sent.borrow_mut().push((key.to_owned(), files));
            }
            Fetch::Fresh(pages) => panic!("unexpected refresh of {pages} pages"),
        }));
        s.open_view_keyed("Artifacts", tx);
    });
    in_window(&mut rt, &b, |s, tx| {
        s.windows.get_mut(tx.window_key()).rail_list.choices = Vec::new();
        s.open_view_keyed("Artifacts", tx);
    });
    let a_key = place_key(&rt.state, crate::state::FIRST);
    let b_key = place_key(&rt.state, Some(b.as_str()));
    assert_ne!(a_key, b_key);
    wait_for_artifact(&mut rt, "Document 4");
    assert!(top_of(&rt, "Document 2").is_none());
    rt.with_window(&b, |rt| {
        wait_for_artifact(rt, "Document 2");
        assert!(top_of(rt, "Document 4").is_none());
        assert!(top_of(rt, "Reading artifacts…").is_none());
        rt.update(|_, tx| tx.focus(crate::holder::pane_key(PLACE_LIST), false));
        rt.frame(0.);
        rt.key(KeyEvent {
            key: Key::Text("m".into()),
            mods: Mods::default(),
        });
        for _ in 0..120 {
            if calls.borrow().len() >= 3 {
                break;
            }
            rt.frame(1. / 60.);
        }
    })
    .unwrap();
    let next: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/content-list-for-user-v1/artifact-next-page.json"
    ))
    .unwrap();
    let cursor = next["request"]["params"]["cursor"].as_str().unwrap();
    let calls = calls.borrow();
    assert_eq!(calls.len(), 3, "once per first page, then B's next page");
    assert!(calls[..2].contains(&(a_key, None)));
    assert!(calls[..2].contains(&(b_key.clone(), None)));
    assert_eq!(calls[2], (b_key, Some(cursor.into())));
}
