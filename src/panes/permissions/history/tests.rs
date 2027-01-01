use alfonso_core::wire::answer_history::Failure;
use alfonso_core::wire::answer_history::held::{At, Standing};
use rune::Runtime;
use serde_json::json;

use super::*;
use crate::screen_tests::{click, labelled, rect_of, top_of, window_starting};
use scenes::{PANE, REACHED, offer, page, set_up, show};

#[test]
fn standalone_page_preview() {
    let Some(dir) = std::env::var_os("ALFONSO_PERMISSIONS_PREVIEW") else {
        return;
    };
    fn allowed(s: &mut App) {
        super::super::elsewhere_scenes::list(s);
        offer(s, true);
        s.show_view_keyed("Permissions");
        *s.windows.scene_mut().rail_open = true;
    }
    fn searched(s: &mut App) {
        allowed(s);
        let open = search(s, s.windows.first_id(), PANE);
        *s.windows.scene_mut().picker = picker::Window::scene(open, "ce");
    }
    fn history_page(s: &mut App) {
        let (_, set) = *scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "permission-history-you")
            .unwrap();
        set(s);
        s.model.agents[2].name = "Maple".into();
        s.show_view_keyed("Permissions");
        *s.windows.scene_mut().rail_open = true;
    }
    fn machines(s: &mut App) {
        let (_, set) = *crate::scene_table::picture_scenes()
            .iter()
            .find(|(name, _)| *name == "computers-live")
            .unwrap();
        set(s);
        s.show_view_keyed("Computers");
        *s.windows.scene_mut().rail_open = true;
    }
    for (name, width, set) in [
        ("allowed", 1440, allowed as fn(&mut App)),
        ("github", 1440, linked),
        ("history", 1440, history_page),
        ("find", 1440, searched),
        ("computers", 1440, machines),
        ("compact", 800, allowed),
    ] {
        let mut rt = window_starting((width as f32, 860.), set);
        for _ in 0..6 {
            rt.frame(0.);
        }
        let rgba = crate::screen_tests::gpu::Pictures::sized(width, 860).capture(&mut rt);
        let path = std::path::Path::new(&dir).join(format!("{name}.png"));
        rune::render::write_png(&path, width, 860, &rgba).unwrap();
        if name != "computers" {
            println!("{name}: {:?}", rect_of(&rt, &part(PANE, "tabs")));
        }
    }
}

fn linked(s: &mut App) {
    set_up(s);
    s.show_view_keyed("Permissions");
    *s.windows.scene_mut().rail_open = true;
    let cases: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/permissions-github-links-v1/cases.json"
    ))
    .unwrap();
    let mut grants = cases[0]["reply"]["result"]["grants"].clone();
    for row in grants.as_array_mut().unwrap() {
        row["agent_id"] = json!(s.model.agents[0].id);
        row["holder"]["agent_id"] = json!(s.model.agents[0].id);
    }
    grants[0]["fleet"]["computers"] = json!([{"machine_id":"0000000000000000000000000000000a","name":"Studio","name_source":"paired","state":"applied","this_computer":true}]);
    grants[0]["fleet"]["revoke_all"] = true.into();
    let reply =
        json!({"version":"links","modules":[{"module":"claustrum","status":"ok","grants":grants}]});
    super::super::scenes::land(s, &reply);
    let catalog=serde_json::from_value(json!({"op":"catalog.list","generation":2,"modules":[{"module_id":"cingulate","nonce_verified":true,"ready":true,"roles":[],"control_ops":[],"capabilities":{"provides":["permissions-revoke-all/v1",alfonso_core::wire::answer_history::CAPABILITY],"requires":[],"must_never_reach":[]}}]})).unwrap();
    s.data
        .apply_module_names(alfonso_core::wire::health::ModuleNames::from_catalog(
            &catalog,
        ));
}

#[test]
fn searching_for_one_action_keeps_all_four_targets_and_escape_clears_the_search() {
    let mut rt = window_starting((1440., 860.), linked);
    let field = format!("permission-search-{PANE}");
    click_key(&mut rt, &field);
    press(&mut rt, Key::Text("start test runs".into()));
    wait(&mut rt, "linked actions", |rt| {
        top_of(rt, "Set labels on other people's issues").is_some()
    });
    assert!(top_of(&rt, "Delete harmful comments from strangers").is_some());
    assert!(top_of(&rt, "Revoke all…").is_some());
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting
                && e.text.as_deref() == Some("example-one-alfonso in example-org/alpha"))
            .count(),
        1
    );
    press(&mut rt, Key::Text(" unmatched".into()));
    wait(&mut rt, "no matches", |rt| {
        top_of(rt, "No permissions match this search.").is_some()
    });
    assert!(top_of(&rt, "Revoke all…").is_none());
    press(&mut rt, Key::Escape);
    wait(&mut rt, "cleared search", |rt| {
        top_of(rt, "Revoke all…").is_some()
    });
    assert!(rt.state.windows.first().dialog.is_none());
}

fn wait(rt: &mut Runtime<App>, desc: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !ready(rt) {
        assert!(std::time::Instant::now() < deadline, "waiting for {desc}");
        rt.frame(0.);
    }
}

/// The window drawn as the scene `name` sets it up.
fn scene(size: (f32, f32), name: &str) -> Runtime<App> {
    let scenes = scenes::SCENES.iter();
    let (_, set) = *scenes.clone().find(|(scene, _)| *scene == name).unwrap();
    window_starting(size, set)
}

#[test]
fn program_input_history_reads_both_answers_and_their_recorded_rows() {
    for (open, arguments, answer) in [
        ("el_1", "backup", "Allowed"),
        ("el_2", "none", "Not allowed"),
    ] {
        let mut rt = window_starting((1280., 860.), move |s| scenes::program_input(s, open));
        wait(&mut rt, "the opened program history", |rt| {
            top_of(rt, "Used by restic on Studio").is_some()
        });
        for expected in [
            r#"Use "restic-repo" for restic"#,
            "/opt/homebrew/bin/restic",
            "/opt/homebrew/Cellar/restic/0.20.0/bin/restic",
            "Arguments",
            arguments,
            "/home/alice",
            answer,
        ] {
            assert!(
                top_of(&rt, expected).is_some(),
                "{open}: missing {expected:?}"
            );
        }
        assert!(top_of(&rt, "used_by_program_on").is_none());
    }
}

#[test]
fn reported_history_shows_the_place_without_an_empty_separator() {
    let mut rt = window_starting((1280., 800.), |s| {
        set_up(s);
        let rows: Vec<_> = [
            ("denial_given", "Set a “Don’t allow” · Mail to example.test", "Not allowed", Some("this_computer")),
            ("permission_given", "Allowed · Read calendars", "Always allowed", Some("paired_computer")),
            ("permission_given", "Allowed · Read reminders", "Always allowed", Some("phone")),
            ("permission_removed", "Revoked · Use Hugging Face", "Revoked", None),
        ].into_iter().enumerate().map(|(i,(kind,summary,answer,place))| {
            let mut by = json!({"kind":"person"});
            if let Some(place) = place {by["place"] = json!(place);}
            json!({"id":format!("item-{i}"),"kind":kind,"summary":summary,"answeredAtMs":1800028800000_i64-i as i64*120000,
                "subject":{"agentId":"agent-cedar","label":"Cedar"},"choice":{"answer":answer},"answeredBy":by})
        }).collect();
        let read = page(&json!({"names":{"agent-cedar":"Cedar"}, "entries":rows}));
        show(
            s,
            Answers::You,
            None,
            vec![(None, "Desk", REACHED, vec![read])],
        );
    });
    wait(&mut rt, "all four places", |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some("Revoked"))
    });
    let elements = rt.elements();
    for words in [
        "Not allowed",
        "This computer",
        "A paired computer",
        "A phone",
    ] {
        assert!(
            elements
                .iter()
                .any(|e| !e.exiting && !e.text_cut && e.text.as_deref() == Some(words)),
            "{words}"
        );
    }
    let label = elements
        .iter()
        .filter_map(|e| e.label.as_deref())
        .find(|s| s.starts_with("Revoked · Use Hugging Face,"))
        .unwrap();
    assert!(label.ends_with("Cedar · Revoked"), "{label}");
}

#[test]
fn tagged_denial_removal_shows_the_unverified_command() {
    let mut rt = window_starting((1280., 800.), |s| {
        set_up(s);
        let file: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/approvals-history-removals-v1.1/denial-removed.json"
        ))
        .unwrap();
        let read = page(&file["history"]["reply"]["result"]);
        show(
            s,
            Answers::You,
            None,
            vec![(None, "Desk", REACHED, vec![read])],
        );
    });
    wait(&mut rt, "the command", |rt| {
        top_of(rt, "A command").is_some()
    });
    assert!(top_of(&rt, "Removed").is_some());
    assert!(top_of(&rt, "A command").is_some());
}

#[test]
fn permissions_title_aligns_with_the_tabs_and_cards() {
    let (_, standing) = *crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == "pane-permissions-live")
        .unwrap();
    for size in [(1728., 900.), (640., 640.)] {
        let mut history = scene(size, "permission-history-always");
        wait(&mut history, "the history rows", |rt| {
            rect_of(rt, &part(PANE, "list")).is_some()
        });
        let heading = |rt: &Runtime<App>, words| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(words))
                .unwrap()
                .rect[0]
        };
        let title = heading(&history, "Permissions");
        let tabs = rect_of(&history, &part(PANE, "tabs")).unwrap()[0];
        let day = heading(&history, "Today");
        let card = rect_of(&history, &disclosure_key(PANE, &lasting())).unwrap()[0];
        // The disclosure is inside a one-point card border.
        for edge in [tabs, day, card] {
            assert!(
                (title - edge).abs() < 1.1,
                "{size:?}: title at {title}, edge at {edge}"
            );
        }

        let mut now = window_starting(size, standing);
        let standing_card = |rt: &Runtime<App>| {
            rt.elements()
                .into_iter()
                .filter(|e| !e.exiting)
                .find_map(|e| {
                    let key = e.key.as_deref()?.strip_suffix("-mark")?;
                    rect_of(rt, &format!("{key}-group"))
                })
        };
        wait(&mut now, "a standing permission", |rt| {
            standing_card(rt).is_some()
        });
        let x = standing_card(&now).unwrap()[0];
        assert!(
            (heading(&now, "Permissions") - x).abs() < 1.1,
            "{size:?}: standing card at {x}"
        );
    }
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn click_key(rt: &mut Runtime<App>, key: &str) {
    wait(rt, key, |rt| rect_of(rt, key).is_some());
    click(rt, rect_of(rt, key).unwrap());
}

fn focused(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|el| el.focused && !el.exiting && el.key.as_deref() == Some(key))
}

fn key_of(computer: At, entry: &str, at_ms: i64) -> rules::Key {
    rules::Key {
        computer,
        entry: entry.into(),
        at_ms,
    }
}

/// The answer to a change of the file `plan.md`, which left a permission
/// behind.
fn lasting() -> rules::Key {
    key_of(None, "acc_9", 1_800_003_600_000)
}

/// One made-up answer for each of `count` seconds.
fn many(count: i64) -> alfonso_core::wire::answer_history::Page {
    let entries: Vec<_> = (0..count)
        .map(|at| {
            json!({"id": at.to_string(), "answeredAtMs": 1_800_010_800_000_i64 - at * 1000,
                   "summary": "Do something", "choice": {"answer": "Allowed once"}})
        })
        .collect();
    page(&json!({"entries": entries, "names": {}}))
}

#[test]
fn history_stands_only_where_approvals_keeps_one() {
    let mut rt = window_starting((980., 640.), |s| {
        set_up(s);
        offer(s, false);
    });
    wait(&mut rt, "standing permissions empty state", |rt| {
        top_of(rt, "No standing permissions").is_some()
    });
    assert!(rect_of(&rt, &part(PANE, "tabs")).is_none());
    assert!(labelled(&rt, "History").is_none());
    assert!(rect_of(&rt, &part(PANE, "find-fonso")).is_some());
    rt.update(|s, _| offer(s, true));
    wait(&mut rt, "the tab", |rt| labelled(rt, "History").is_some());
}

#[test]
fn history_filters_keep_the_answered_list_until_the_chosen_one_lands() {
    use crate::source::answer_history;

    let mut rt = scene((980., 640.), "permission-history-you");
    let old = row_key(PANE, &lasting());
    let opacity = |rt: &Runtime<App>| {
        let scroll = part(PANE, "scroll");
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(&scroll))
            .unwrap()
            .opacity
    };
    wait(&mut rt, "a person's answer", |rt| {
        labelled(rt, "Answered by: You").is_some() && rect_of(rt, &old).is_some()
    });
    let before = rect_of(&rt, &old).unwrap();
    click_key(&mut rt, &part(PANE, ANSWERED_BY));
    wait(&mut rt, "Everybody in the filter menu", |rt| {
        labelled(rt, "Everybody").is_some()
    });
    let option = labelled(&rt, "Everybody").unwrap();
    click(&mut rt, option);
    wait(&mut rt, "the chosen filter", |rt| {
        labelled(rt, "Answered by: Everybody").is_some()
    });
    assert_eq!(rect_of(&rt, &old), Some(before));
    rt.frame(0.13);
    wait(&mut rt, "the old list, dimmed", |rt| opacity(rt) == 0.55);
    assert_eq!(rect_of(&rt, &old), Some(before));
    click_key(&mut rt, &disclosure_key(PANE, &lasting()));
    assert!(rect_of(&rt, &part(PANE, "allowed")).is_none());

    rt.update(|s, _| {
        let query = Query {
            answered_by: Answers::Everybody.by(),
            agent: None,
        };
        answer_history::scene(
            &mut s.data,
            &query,
            vec![(None, "Desk", REACHED, vec![many(1)])],
        );
    });
    wait(&mut rt, "the new history", |rt| {
        top_of(rt, "Do something").is_some()
    });
    assert_eq!(opacity(&rt), 1.);
    assert!(rect_of(&rt, &old).is_none());
}

#[test]
fn a_removed_server_opens_as_one_answer_including_the_last_permission_and_remainder() {
    let mut rt = window_starting((980., 700.), |s| {
        set_up(s);
        let file: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/approvals-history-removals-v1/server-removed.json"
        ))
        .unwrap();
        let read = page(&file["history"]["reply"]["result"]);
        show(
            s,
            Answers::You,
            None,
            vec![(None, "Desk", REACHED, vec![read])],
        );
    });
    let key = key_of(None, "rm_report_plexus:server-removed", 1_798_355_470_000);
    click_key(&mut rt, &disclosure_key(PANE, &key));
    wait(&mut rt, "the removed server’s permissions", |rt| {
        top_of(rt, "Removing the tool server").is_some()
    });
    let text: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text.clone())
        .collect();
    for line in [
        "Cedar may use Map tool 1",
        "Cedar may use Map tool 64",
        "and 6 more",
        "All computers",
    ] {
        assert!(text.iter().any(|t| t.as_str() == line), "missing {line}");
    }
    assert!(rect_of(&rt, &part(PANE, "allowed")).is_none());
}

#[test]
fn history_row_opens_by_keyboard_esc_closes_it_and_lasting_goes_to_allowed_now() {
    let mut rt = scene((980., 700.), "permission-history-you");
    let list = part(PANE, "list");
    wait(&mut rt, "the History tab", |rt| {
        labelled(rt, "History").is_some()
    });
    let tab = labelled(&rt, "History").unwrap();
    click(&mut rt, tab);
    for stop in [part(PANE, ANSWERED_BY), part(PANE, "more"), list] {
        press(&mut rt, Key::Tab);
        wait(&mut rt, &stop, |rt| focused(rt, &stop));
    }
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    let allowed = part(PANE, "allowed");
    wait(&mut rt, "the lasting answer's permissions button", |rt| {
        rect_of(rt, &allowed).is_some()
    });
    assert!(rt.elements().iter().any(|element| {
        let text = element.text.as_deref().unwrap_or_default();
        text.starts_with("A Fonso wants to write 1 path: ") && text.ends_with("/plan.md")
    }));
    press(&mut rt, Key::Escape);
    wait(&mut rt, "the answer closes", |rt| {
        rect_of(rt, &allowed).is_none()
    });
    press(&mut rt, Key::Enter);
    click_key(&mut rt, &allowed);
    wait(&mut rt, "Allowed now in place of the history", |rt| {
        rect_of(rt, &part(PANE, "list")).is_none()
    });
    let window = rt.state.windows.first_id();
    assert_eq!(
        allowed_fonso(&rt.state, window, PANE),
        Some(rt.state.model.agents[1].id.as_str())
    );
}

/// The list an answer led to says whose permissions it shows, and never that
/// nobody has any while others hold some. Both tabs use the same filter.
#[test]
fn one_fonsos_permissions_say_so_and_give_way_to_everybodys() {
    let shows = |rt: &Runtime<App>, words: &str| {
        rt.elements().iter().any(|element| {
            !element.exiting
                && [&element.text, &element.label]
                    .iter()
                    .any(|said| said.as_deref().is_some_and(|said| said.contains(words)))
        })
    };
    let none = "Marble has no standing permissions on this computer.";
    let mut rt = scene((980., 700.), "permission-history-only-none");
    wait(&mut rt, "that Marble has none", |rt| {
        top_of(rt, none).is_some()
    });
    assert!(shows(&rt, "Only Marble’s permissions"));
    assert!(!shows(&rt, "No standing permissions"));
    assert!(!shows(&rt, "Review bot"), "Mika's isn't Marble's");
    let find = part(PANE, "find-fonso");
    click_key(&mut rt, &find);
    click_key(&mut rt, "picker-row-0");
    wait(&mut rt, "everybody's permissions", |rt| {
        shows(rt, "Review bot") && !shows(rt, "Only Marble’s permissions")
    });
    assert!(top_of(&rt, none).is_none());

    click_key(&mut rt, &find);
    wait(&mut rt, "the shared Fonso search", |rt| {
        rect_of(rt, picker::PANEL).is_some()
    });
    press(&mut rt, Key::Text("cedar".into()));
    press(&mut rt, Key::Enter);
    wait(&mut rt, "Cedar's permissions", |rt| {
        shows(rt, "Orchard bot") && shows(rt, "Only Cedar’s permissions")
    });
    assert!(!shows(&rt, "Review bot"));
    let history = labelled(&rt, "History").unwrap();
    click(&mut rt, history);
    wait(&mut rt, "Cedar’s history", |rt| {
        let id = rt.state.windows.first_id();
        active(&rt.state, id, PANE)
            && query_of(&state(&rt.state, id).panes[&PANE], None)
                .agent
                .as_deref()
                == Some(rt.state.model.agents[0].id.as_str())
    });
    let tab = labelled(&rt, "Allowed now").expect("back to standing permissions");
    click(&mut rt, tab);
    wait(&mut rt, "the same Fonso after switching back", |rt| {
        shows(rt, "Orchard bot") && !shows(rt, "Review bot")
    });
    click_key(&mut rt, &find);
    click_key(&mut rt, "picker-row-0");
    wait(
        &mut rt,
        "everybody’s permissions after clearing the filter",
        |rt| shows(rt, "Review bot") && !shows(rt, "Only Cedar’s permissions"),
    );
}

#[test]
fn history_in_a_fonsos_group_asks_for_that_fonso_alone() {
    let mut rt = window_starting((980., 640.), |s| {
        set_up(s);
        show(
            s,
            Answers::You,
            None,
            vec![(None, "Desk", REACHED, vec![many(3)])],
        );
        let cedar = s.model.agents[0].id.clone();
        s.show_pane_alone(cedar, Component::Permissions);
    });
    wait(&mut rt, "the tab of the group's pane", |rt| {
        labelled(rt, "Answered by: You").is_some()
    });
    assert!(rect_of(&rt, &part(PANE, "find-fonso")).is_none());
    assert!(
        top_of(&rt, "Do something").is_none(),
        "everybody's list isn't this Fonso's"
    );
    let cedar = rt.state.model.agents[0].id.clone();
    let query = query_of(&Pick::default(), Some(&cedar));
    assert_eq!(query.agent.as_deref(), Some(cedar.as_str()));
}

#[test]
fn history_keeps_the_answer_visible_between_long_names_in_a_narrow_pane() {
    let mut rt = scene((360., 640.), "permission-history-narrow");
    let key = key_of(None, "el_11", 1_800_010_800_000);
    let key = entry_key(PANE, "answer", &key);
    wait(&mut rt, "the answer at narrow width", |rt| {
        rect_of(rt, &key).is_some()
    });
    let [_, _, width, _] = rect_of(&rt, &key).unwrap();
    let expected = rune::text::measure("Not allowed", &[], LABEL, None).0;
    assert!(
        width >= expected,
        "the answer needs {expected} points but gets {width}"
    );
}

#[test]
fn history_window_mounts_only_nearby_rows_and_end_reaches_the_last() {
    let mut rt = window_starting((980., 640.), |s| {
        set_up(s);
        show(
            s,
            Answers::You,
            None,
            vec![(None, "Desk", REACHED, vec![many(300)])],
        );
    });
    let row = |at: i64| {
        let key = key_of(None, &at.to_string(), 1_800_010_800_000 - at * 1000);
        row_key(PANE, &key)
    };
    wait(&mut rt, "the beginning of the history", |rt| {
        rect_of(rt, &row(0)).is_some()
    });
    assert!(rect_of(&rt, &row(299)).is_none());
    let count = rt
        .elements()
        .iter()
        .filter(|el| {
            el.key
                .as_deref()
                .is_some_and(|key| key.starts_with("permission-history-2-row-"))
        })
        .count();
    assert!(
        (1..25).contains(&count),
        "initially mounted {count} of 300 rows"
    );
    rt.update(|_, tx| ui::focus(tx, part(PANE, "list")));
    rt.frame(0.);
    press(&mut rt, Key::End);
    wait(&mut rt, "the oldest answer reached by End", |rt| {
        rect_of(rt, &row(299)).is_some()
    });
    assert!(rect_of(&rt, &row(0)).is_none());
}

#[test]
fn history_rows_stay_in_place_until_the_older_page_answers() {
    const PAGES: &str = include_str!("../../../../fixtures/answer-history-v1.1/pages.json");
    let mut rt = window_starting((980., 640.), |s| {
        set_up(s);
        let newest = page(&scenes::recorded(s, PAGES, "first page"));
        assert!(newest.next_before.is_some());
        show(
            s,
            Answers::You,
            None,
            vec![(None, "Desk", REACHED, vec![newest])],
        );
        // The picture prefetches all pages. Start only the first page so
        // the next request can follow the test's scroll instead.
        let query = query_of(&Pick::default(), None);
        let newest = page(&scenes::recorded(s, PAGES, "first page"));
        Shown::apply(&mut s.data.answer_history, |held| {
            let now = std::time::Instant::now();
            held.lists = Default::default();
            held.lists.demand([query].into(), &[(None, REACHED)].into());
            let first = held.lists.starts(&Default::default(), now).remove(0);
            held.lists.landed(&first, Ok(newest), now)
        });
    });
    let row = row_key(PANE, &lasting());
    wait(&mut rt, "the first history page", |rt| {
        rect_of(rt, &row).is_some()
    });
    rt.update(|_, tx| ui::focus(tx, part(PANE, "list")));
    rt.frame(0.);
    press(&mut rt, Key::End);
    rt.frame(0.);
    let displayed = |rt: &Runtime<App>| {
        let prefix = part(PANE, "row-");
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.visible[2] > 0. && e.visible[3] > 0.)
            .filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with(&prefix)))
            .map(|e| (e.path, e.rect))
            .collect::<Vec<_>>()
    };
    let before = displayed(&rt);
    assert!(!before.is_empty());
    let query = query_of(&Pick::default(), None);
    let mut wanted = None;
    rt.update(|s, _| {
        let now = std::time::Instant::now();
        wanted = s
            .data
            .answer_history
            .lists
            .starts(&[query.clone()].into(), now)
            .pop();
    });
    let request = wanted.expect("older page is due");
    assert!(request.before.is_some(), "not another first page");
    for _ in 0..66 {
        rt.frame(1. / 60.);
    }
    assert_eq!(displayed(&rt), before);
    rt.update(|s, _| {
        let answer = page(&scenes::recorded(s, PAGES, "next page"));
        Shown::apply(&mut s.data.answer_history, |held| {
            held.lists
                .landed(&request, Ok(answer), std::time::Instant::now())
        });
    });
    let page_len = page(&scenes::recorded(&rt.state, PAGES, "first page"))
        .entries
        .len();
    wait(&mut rt, "the older page appended", |rt| {
        rt.state
            .data
            .answer_history
            .lists
            .list(&query)
            .unwrap()
            .count()
            > page_len
    });
}

#[test]
fn history_try_again_reads_anew_what_failed() {
    let mut rt = window_starting((980., 640.), |s| {
        set_up(s);
        let waiting = vec![(None, "Desk", Standing::Unknown, Vec::new())];
        show(s, Answers::You, None, waiting);
        let query = query_of(&Pick::default(), None);
        Shown::apply(&mut s.data.answer_history, |held| {
            let now = std::time::Instant::now();
            let offered = [(None, REACHED)].into();
            held.lists.demand([query].into(), &offered);
            let start = held.lists.starts(&Default::default(), now).remove(0);
            let failed = Failure::Failed("Approvals isn't running right now.".into());
            held.lists.landed(&start, Err(failed), now)
        });
    });
    wait(&mut rt, "the reason", |rt| {
        top_of(rt, "Approvals isn't running right now.").is_some()
    });
    click_key(&mut rt, &part(PANE, "retry"));
    wait(&mut rt, "the rows to come", |rt| {
        top_of(rt, "Approvals isn't running right now.").is_none()
    });
    assert!(rect_of(&rt, &part(PANE, "retry")).is_none());
}

#[test]
fn history_delete_opens_one_question_and_a_window_without_a_connection_sends_nothing() {
    let mut rt = scene((980., 700.), "permission-history-computers");
    click_key(&mut rt, &part(PANE, "more"));
    wait(&mut rt, "the menu", |rt| {
        labelled(rt, rules::DELETE).is_some()
    });
    let item = labelled(&rt, rules::DELETE).unwrap();
    click(&mut rt, item);
    wait(&mut rt, "the question", |rt| {
        top_of(rt, &rules::delete_words("Desk")).is_some()
    });
    click_key(&mut rt, delete::COMPUTER);
    wait(&mut rt, "the other computer", |rt| {
        labelled(rt, "Studio").is_some()
    });
    let studio = labelled(&rt, "Studio").unwrap();
    click(&mut rt, studio);
    wait(&mut rt, "the question about Studio", |rt| {
        top_of(rt, &rules::delete_words("Studio")).is_some()
    });
    assert!(
        !rt.state
            .data
            .answer_history
            .deleting(&Some("studio".into()))
    );
    press(&mut rt, Key::Escape);
    wait(&mut rt, "the question closes", |rt| {
        top_of(rt, rules::DELETE_TITLE).is_none()
    });
}
