use std::collections::HashSet;
use std::time::Instant;

use alfonso_core::panes::rail::{Choice as RailChoice, RailList, Sort};
use rune::{ElementInfo, Runtime};

use super::*;
use crate::screen_tests::{click, labelled, rect_of, settle, window_of};
use alfonso_core::model::AskKind;

fn window() -> Runtime<App> {
    window_of((1728., 1080.))
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn type_text(rt: &mut Runtime<App>, words: &str) {
    press(rt, Key::Text(words.into()));
}

fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn prompt(rt: &Runtime<App>) -> String {
    let (pane, _) = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| component.is_chat())
        .expect("a chat in the first view");
    crate::chat::pane::prompt_key(pane)
}

fn prompt_input(rt: &Runtime<App>) -> ElementInfo {
    let key = prompt(rt);
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("input") && e.path.contains(&key) && !e.exiting)
        .expect("the chat's message field")
}

fn rows(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "option" && e.path.contains(LIST) && !e.exiting && e.visible[3] > 0.)
        .collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows
}

fn words(rows: &[ElementInfo]) -> Vec<&str> {
    rows.iter()
        .map(|e| e.label.as_deref().expect("spoken command name"))
        .collect()
}

fn highlighted(rt: &Runtime<App>) -> Option<ElementInfo> {
    rows(rt)
        .into_iter()
        .find(|e| e.fill == rt.state.palette.sheet_2)
}

fn has_text(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().into_iter().any(|e| {
        e.path.contains(crate::dialog::SURFACE) && !e.exiting && e.text.as_deref() == Some(words)
    })
}

fn device_cards(s: &mut App) {
    let reply: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/device-approval-ops-v1/cases.json"
    ))
    .unwrap();
    let case = reply["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "read_each_answerable_kind")
        .unwrap();
    s.data
        .device_approvals
        .landed(alfonso_core::wire::device_approvals::cards(&case["reply"]));
}

#[test]
fn shortcut_and_title_button_focus_the_first_command_without_replacing_an_ask() {
    let mut rt = window();
    let assert_open = |rt: &Runtime<App>| {
        assert_eq!(keyboard_at(rt).as_deref(), Some(FIELD));
        assert_eq!(highlighted(rt).unwrap().key, rows(rt)[0].key);
        assert!(rect_of(rt, "dialog-close").is_none());
    };
    press(&mut rt, Key::Command('k'));
    assert_open(&rt);
    press(&mut rt, Key::Escape);

    let title = rect_of(&rt, "search").unwrap();
    click(&mut rt, title);
    assert_open(&rt);
    press(&mut rt, Key::Escape);

    let at = prompt_input(&rt).rect;
    click(&mut rt, at);
    assert!(prompt_input(&rt).focused);
    press(&mut rt, Key::Command('k'));
    assert_open(&rt);
    press(&mut rt, Key::Escape);
    assert!(prompt_input(&rt).focused);

    rt.update(|s, _| {
        let id = s
            .model
            .asks
            .iter()
            .find(|ask| ask.kind == AskKind::Ask)
            .unwrap()
            .id
            .clone();
        assert!(super::super::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
    });
    settle(&mut rt, 2);
    let before = keyboard_at(&rt);
    press(&mut rt, Key::Command('k'));
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Ask(_))
    ));
    assert_eq!(keyboard_at(&rt), before);
    assert!(rect_of(&rt, FIELD).is_none());
}

#[test]
fn commands_replace_a_standalone_model_list_and_return_to_the_page() {
    let mut rt = window();
    rt.update(|s, _| {
        crate::dialog::agent_scenes::model(s, crate::dialog::agent_scenes::Model::Rest);
    });
    let page = rt.state.view_of(crate::state::FIRST).id.clone();
    settle(&mut rt, 3);
    let search = crate::dialog::model::SEARCH;
    assert!(rect_of(&rt, search).is_some());
    rt.update(|_, tx| crate::ui::focus(tx, search));
    settle(&mut rt, 1);
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(crate::dialog::model::SEARCH)
    );

    press(&mut rt, Key::Command('k'));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    assert!(rect_of(&rt, crate::dialog::model::SEARCH).is_none());
    type_text(&mut rt, "zz-no-such-command");
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().edit.text,
        "zz-no-such-command"
    );
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, page);
}

#[test]
fn commands_take_the_keyboard_from_the_rail_filter_search() {
    let mut rt = window();
    let filter = crate::rail::panel::FILTER_BUTTON;
    let button = rect_of(&rt, filter).expect("the rail's Filter and sort button");
    click(&mut rt, button);
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().rail_panel.is_open());
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(crate::rail::panel::filter::SEARCH)
    );

    press(&mut rt, Key::Command('k'));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    assert!(!rt.state.windows.first().rail_panel.is_open());
    type_text(&mut rt, "zz-no-such-command");
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().edit.text,
        "zz-no-such-command"
    );
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(!rt.state.windows.first().rail_panel.is_open());
}

#[test]
fn brief_lists_five_asks_then_the_asks_page_but_typing_puts_alfonsos_first() {
    let mut rt = window();
    rt.update(|s, _| {
        device_cards(s);
        let base = s
            .model
            .asks
            .iter()
            .find(|ask| ask.kind == AskKind::Ask)
            .unwrap()
            .clone();
        for i in 0..2 {
            let mut ask = base.clone();
            ask.id = format!("more-ask-{i}");
            ask.q = format!("An additional question {i}");
            s.model.asks.push(ask);
        }
    });
    let s = &rt.state;
    let asks = s.model.asks_in_order(s.panes.needs.order());
    assert!(asks.len() > 5);
    let mut expected: Vec<_> = asks.iter().take(5).map(|ask| ask.q.clone()).collect();
    let all = format!("Asks ({})", asks.len());
    let name = s.model.agent(&asks[0].agent).unwrap().name.clone();
    expected.push(all);
    press(&mut rt, Key::Command('k'));
    assert_eq!(words(&rows(&rt))[..6], expected);
    type_text(&mut rt, &name);
    assert_eq!(words(&rows(&rt))[0], format!("Show {name}"));
    assert!(has_text(&rt, "FONSOS"));
    assert!(has_text(&rt, "ASKS"));
}

#[test]
fn search_ranks_word_starts_inside_words_and_quieter_words_and_hides_empty_headings() {
    let mut rt = window();
    rt.update(|s, _| {
        s.model.agents[0].name = "August".into();
        s.model.agents[0].status = "Waiting in Elm Grove. ".repeat(20);
        s.model.agents[1].name = "Upperelm".into();
        s.model.agents[2].name = "Elm".into();
    });
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "ELM");
    assert_eq!(
        words(&rows(&rt))[..3],
        ["Show Elm", "Show Upperelm", "Show August"]
    );
    assert!(!has_text(&rt, "VIEWS"));
    assert!(!has_text(&rt, "PLACES"));
    press(&mut rt, Key::Escape);
    type_text(&mut rt, "in elm grove");
    assert_eq!(words(&rows(&rt)), ["Show August"]);
    let title = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Show August"))
        .unwrap();
    let detail = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("command-detail"))
        .unwrap();
    assert!(
        !title.text_cut && detail.text_cut,
        "the status gives way to the Fonso's name"
    );
    assert!(has_text(&rt, "FONSOS"));
    assert!(!has_text(&rt, "ASKS"));
    press(&mut rt, Key::Escape);
    type_text(&mut rt, "mauve-zebra-42");
    assert!(rows(&rt).is_empty());
    assert!(!has_text(&rt, "FONSOS"));
    assert!(has_text(&rt, "No results found."));
}

#[test]
fn arrows_wrap_and_reveal_rows_but_hovering_a_clipped_row_does_not_scroll() {
    let mut rt = window_of((1000., 600.));
    press(&mut rt, Key::Command('k'));
    let first = highlighted(&rt).unwrap();
    let field = rect_of(&rt, FIELD);
    let footer = rect_of(&rt, "command-footer");
    let clipped = rows(&rt)
        .into_iter()
        .find(|e| e.visible[3] < e.rect[3] - 0.5)
        .expect("an option partly visible at the bottom of the rows viewport");
    let [x, y, w, h] = clipped.visible;
    rt.pointer_move(x + w / 2., y + h / 2.);
    settle(&mut rt, 2);
    let picked = highlighted(&rt).unwrap();
    assert_eq!(picked.key, clipped.key);
    assert_eq!(picked.rect, clipped.rect);
    assert_eq!(picked.scrolled, clipped.scrolled);

    press(&mut rt, Key::Down);
    let revealed = highlighted(&rt).expect("Down brings a new row into sight");
    assert_ne!(revealed.key, clipped.key);
    assert!((revealed.rect[3] - revealed.visible[3]).abs() < 0.5);
    assert_eq!(rect_of(&rt, FIELD), field);
    assert_eq!(rect_of(&rt, "command-footer"), footer);
    type_text(&mut rt, " ");
    press(&mut rt, Key::Up);
    let last = highlighted(&rt).expect("Up from the first shows the last row");
    assert_eq!(last.label.as_deref(), Some("Workers of Clio"));
    assert!((last.rect[3] - last.visible[3]).abs() < 0.5);
    press(&mut rt, Key::Down);
    let wrapped = highlighted(&rt).unwrap();
    assert!(wrapped.label.as_deref().unwrap().starts_with("Show "));
    assert_ne!(wrapped.key, last.key);
    press(&mut rt, Key::Escape);
    assert_eq!(highlighted(&rt).unwrap().label, first.label);
    assert_eq!(rect_of(&rt, FIELD), field);
    assert_eq!(rect_of(&rt, "command-footer"), footer);
}

#[test]
fn return_shows_an_alfonso_and_its_message_box_and_a_press_can_open_a_place_or_ask() {
    let mut rt = window();
    let alf = rt.state.model.by_need()[1].clone();
    let ask = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.kind == AskKind::Ask)
        .unwrap()
        .clone();
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, &format!("Show {}", alf.name));
    press(&mut rt, Key::Enter);
    assert_eq!(*rt.state.windows.first().focus, alf.id);
    assert!(rect_of(&rt, FIELD).is_none());
    assert!(prompt_input(&rt).focused);

    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "Go to Rooms");
    let place = labelled(&rt, "Go to Rooms").unwrap();
    click(&mut rt, place);
    settle(&mut rt, 3);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Rooms");
    assert!(rect_of(&rt, FIELD).is_none());

    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, &ask.q);
    let chosen = labelled(&rt, &ask.q).unwrap();
    click(&mut rt, chosen);
    settle(&mut rt, 3);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Ask(_))
    ));
    assert!(rect_of(&rt, FIELD).is_none());
    assert!(has_text(&rt, &ask.q));
}

#[test]
fn escape_clears_the_query_before_closing_and_restores_the_message_box() {
    let mut rt = window();
    let at = prompt_input(&rt).rect;
    click(&mut rt, at);
    assert!(prompt_input(&rt).focused);
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "blue-falcon");
    assert!(has_text(&rt, "No results found."));
    press(&mut rt, Key::Escape);
    let list = opened(&rt.state, crate::state::FIRST)
        .expect("first Escape clears the field without closing the list");
    assert!(list.edit.text.is_empty());
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    assert_eq!(highlighted(&rt).unwrap().key, rows(&rt)[0].key);
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(prompt_input(&rt).focused);
}

/// A new room can be made from the command list once the rooms were read, as
/// the Rooms list shows its button only then.
#[test]
fn a_new_room_is_found_once_the_rooms_were_read() {
    let found = |rt: &mut Runtime<App>, typed: &str| {
        press(rt, Key::Command('k'));
        type_text(rt, typed);
        let row = |row: &ElementInfo| row.label.as_deref() == Some("New room\u{2026}");
        rows(rt).iter().any(row)
    };
    let close = |rt: &mut Runtime<App>| {
        press(rt, Key::Escape);
        press(rt, Key::Escape);
    };
    let mut rt = window();
    rt.update(|s, _| s.data.rooms.read = false);
    assert!(!found(&mut rt, "new room"));
    close(&mut rt);
    rt.update(|s, _| s.data.rooms.read = true);
    assert!(found(&mut rt, "room"));
    close(&mut rt);
    assert!(found(&mut rt, "new room"));
    assert_eq!(
        highlighted(&rt).and_then(|row| row.label).as_deref(),
        Some("New room\u{2026}")
    );
    press(&mut rt, Key::Enter);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::NewRoom(_))
    ));
}

#[test]
fn the_speech_model_command_opens_the_same_dialog_by_keyboard() {
    let mut rt = window();
    for query in [
        "dictation",
        "voice",
        "microphone",
        "transcribe",
        "Parakeet",
        "Qwen",
    ] {
        press(&mut rt, Key::Command('k'));
        type_text(&mut rt, query);
        assert!(
            words(&rows(&rt)).contains(&alfonso_core::panes::speech_model::TITLE),
            "{query}"
        );
        press(&mut rt, Key::Escape);
        press(&mut rt, Key::Escape);
    }
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "speech model on this computer");
    press(&mut rt, Key::Enter);
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::SpeechModel(_))
    ));
}

#[test]
fn retire_and_archive_commands_open_reviews_for_the_fonso_in_focus_without_writing() {
    let mut rt = window();
    let agent = rt
        .state
        .model
        .agents
        .iter()
        .find(|agent| agent.id != *rt.state.windows.first().focus)
        .expect("a Fonso other than the one the window first shows")
        .id
        .clone();
    rt.update(|s, _| s.show_alone(agent.clone()));
    let name = rt.state.agent(&agent).unwrap().name.clone();
    for (query, verb, review) in [
        ("close down", "Retire", "details-retirement"),
        ("put away", "Archive", "details-archive-step"),
    ] {
        press(&mut rt, Key::Command('k'));
        let command = format!("{verb} {name}…");
        assert!(!words(&rows(&rt)).contains(&command.as_str()));
        type_text(&mut rt, query);
        assert_eq!(
            highlighted(&rt).and_then(|row| row.label).as_deref(),
            Some(command.as_str())
        );
        crate::gate::take_authorized();
        press(&mut rt, Key::Enter);
        assert_eq!(
            crate::dialog::details::shown_agent(&rt.state, crate::state::FIRST),
            Some(agent.as_str())
        );
        assert!(
            rect_of(&rt, review).is_some(),
            "{verb} opened About instead of its review"
        );
        assert!(
            crate::gate::take_authorized().is_empty(),
            "opening {verb} authorised a write"
        );
        rt.update(|s, _| s.close_dialog(crate::state::FIRST));
        settle(&mut rt, 3);
    }
}

/// The command list has the import before any scan of the old store and after a
/// scan that found nothing, and no longer once every chat found was imported.
#[test]
fn the_import_is_found_until_every_chat_has_come_over() {
    use alfonso_core::wire::mc_import;
    let row = "Import from Legacy Magic Context\u{2026}";
    let found = |rt: &mut Runtime<App>, query: &str| {
        press(rt, Key::Command('k'));
        type_text(rt, query);
        let found = words(&rows(rt)).contains(&row);
        // One Escape empties the field and the next closes the list.
        press(rt, Key::Escape);
        press(rt, Key::Escape);
        found
    };
    let mut rt = window();
    for query in ["import", "Legacy Magic Context", "Magic Context", "0.49"] {
        assert!(found(&mut rt, query), "{query}");
    }
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "import from legacy magic");
    press(&mut rt, Key::Enter);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Import049(_))
    ));
    press(&mut rt, Key::Escape);
    let mut scan = mc_import::page(include_bytes!(
        "../../../fixtures/mc-import-v1/scan.reply.json"
    ))
    .unwrap()
    .scan;
    scan.listings.model_runner = mc_import::Listing::Ok;
    scan.opencode1_chats = Some(0);
    for chat in &mut scan.chats {
        chat.reason = Some(mc_import::Reason::Imported);
    }
    let mut none = scan.clone();
    none.store.state = mc_import::StoreState::None;
    none.chats.clear();
    for (scan, there) in [(none, true), (scan, false)] {
        rt.update(move |s, _| s.data.import049.scan = Some(Ok(scan)));
        assert_eq!(found(&mut rt, "import from legacy magic"), there);
    }
}

#[test]
fn the_approvals_command_opens_the_panel_instead_of_listing_individual_cards() {
    let mut rt = window();
    let prompt = prompt_input(&rt).rect;
    click(&mut rt, prompt);
    press(&mut rt, Key::Command(','));
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Settings");

    let mut approval = rt.state.model.asks[0].clone();
    approval.id = "approval-preview".into();
    approval.q = "May the sample proceed?".into();
    approval.kind = AskKind::Approval;
    rt.update(move |s, _| {
        device_cards(s);
        s.model.asks.push(approval);
    });
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "May the sample proceed?");
    assert!(words(&rows(&rt)).is_empty());
    press(&mut rt, Key::Escape);
    type_text(&mut rt, "computer wants to join");
    assert!(words(&rows(&rt)).is_empty());
    press(&mut rt, Key::Escape);
    type_text(&mut rt, "Approvals");
    assert_eq!(words(&rows(&rt)), ["Approvals", "Go to Permissions"]);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Settings");
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rt.state.windows.first().approvals_panel.is_some());
}

/// The command list's Show [workspace] narrows the rail to that one
/// workspace, as the retired workspace picker did, keeping the order; the
/// rail's filter button then names it, and Show every workspace clears it.
#[test]
fn show_a_workspace_from_the_command_list_narrows_the_rail_and_marks_it() {
    let mut rt = window();
    rt.update(|s, _| {
        crate::workspace_scene(s);
        s.windows.first_mut().rail_list.sort = Sort::Name;
    });
    settle(&mut rt, 2);
    let other = rt
        .state
        .model
        .agents
        .iter()
        .find(|a| {
            a.workspace.as_ref().is_some_and(|w| w.id == "alder")
                && a.id != *rt.state.windows.first().focus
        })
        .unwrap()
        .id
        .clone();
    let key = format!("rail-{other}");
    assert!(rect_of(&rt, &key).is_some());
    assert!(
        rect_of(&rt, crate::rail::head::FILTER_DOT).is_none(),
        "no filter, no dot"
    );
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "Show Birch Lab");
    assert_eq!(words(&rows(&rt)), ["Show Birch Lab"]);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(
        *rt.state.windows.first().rail_list,
        RailList {
            sort: Sort::Name,
            choices: vec![RailChoice::Workspace("birch".into())],
        }
    );
    assert!(rect_of(&rt, &key).is_none());
    let filter = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(crate::rail::panel::FILTER_BUTTON) && !e.exiting)
        .expect("Filter and sort");
    assert!(
        filter
            .label
            .is_some_and(|label| label.starts_with("Filter and sort. Showing Birch Lab."))
    );
    assert!(rect_of(&rt, crate::rail::head::FILTER_DOT).is_some());
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "Show every workspace");
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().rail_list.is_all());
    assert_eq!(rt.state.windows.first().rail_list.sort, Sort::Name);
    assert!(rect_of(&rt, crate::rail::head::FILTER_DOT).is_none());
    assert!(rect_of(&rt, &key).is_some());
}

#[test]
fn a_search_with_hundreds_of_matches_mounts_only_rows_near_the_viewport() {
    let mut rt = window();
    rt.update(|s, _| {
        let base = s
            .model
            .asks
            .iter()
            .find(|ask| ask.kind == AskKind::Ask)
            .unwrap()
            .clone();
        for at in 0..360 {
            let mut ask = base.clone();
            ask.id = format!("audit-{at}");
            ask.q = format!("Ask about sample item {at}?");
            s.model.asks.push(ask);
        }
    });
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, " ");
    let list = opened(&rt.state, crate::state::FIRST).unwrap();
    let total = list.picks.len();
    assert!(total > 360);
    let mounted = rt
        .elements()
        .iter()
        .filter(|e| e.path.contains(LIST) && e.role == "option")
        .count();
    assert!(mounted < total / 3, "{mounted} commands mounted of {total}");

    let mut samples = Vec::new();
    for _ in 0..60 {
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        let start = Instant::now();
        rt.frame(1. / 60.);
        samples.push(start.elapsed().as_secs_f64() * 1000.);
    }
    samples.sort_by(f64::total_cmp);
    eprintln!(
        "command list: {total} matching rows, {mounted} initially mounted, headless frame median {:.2} ms, p95 {:.2} ms",
        samples[30], samples[56]
    );
}

#[test]
fn kept_rows_commands_with_a_caret() {
    use crate::screen_tests::kept_rows::List;

    let mut rt = window();
    rt.update(|s, _| {
        let base = s
            .model
            .asks
            .iter()
            .find(|ask| ask.kind == AskKind::Ask)
            .unwrap()
            .clone();
        for at in 0..120 {
            let mut ask = base.clone();
            ask.id = format!("kept-rows-{at}");
            ask.q = format!("Recorded question {at}?");
            s.model.asks.push(ask);
        }
    });
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "Recorded");
    settle(&mut rt, 12);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(FIELD) && e.focused && e.caret.is_some())
    );
    let total = opened(&rt.state, crate::state::FIRST).unwrap().picks.len();
    assert!(total >= 120);
    let mounted = rt
        .elements()
        .iter()
        .filter(|e| e.role == "option" && e.path.contains(LIST))
        .count();
    assert!((1..total).contains(&mounted));
    let _baseline = List::Commands.measure(&mut rt, "commands with caret", None);
    let before = List::Commands.count();
    type_text(&mut rt, " question 119");
    assert!(List::Commands.count() > before);
    assert!(opened(&rt.state, crate::state::FIRST).unwrap().picks.len() < total);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Recorded question 119?"))
    );
}

#[test]
fn the_approvals_command_leaves_an_open_search_with_the_last_approval() {
    let mut rt = window();
    let approvals: Vec<_> = rt
        .state
        .model
        .asks
        .iter()
        .filter(|ask| ask.kind == AskKind::Approval)
        .cloned()
        .collect();
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "Approvals");
    assert_eq!(words(&rows(&rt)), ["Approvals", "Go to Permissions"]);
    rt.update(|s, _| s.model.asks.retain(|ask| ask.kind == AskKind::Ask));
    rt.frame(0.);
    assert_eq!(
        words(&rows(&rt)),
        ["Go to Permissions"],
        "no approvals remain to open"
    );
    rt.update(|s, _| s.model.asks.extend(approvals));
    rt.frame(0.);
    assert_eq!(words(&rows(&rt)), ["Approvals", "Go to Permissions"]);
}

/// The sample split over two workspaces, with Birch Lab's two Alfonsos last
/// by name in one project, the last hired under the other, so that each
/// sort orders the rail its own way.
fn sorted_fleet(s: &mut App) {
    crate::workspace_scene(s);
    let mut birch: Vec<String> = s
        .model
        .agents
        .iter()
        .filter(|agent| agent.workspace.as_ref().is_some_and(|w| w.id == "birch"))
        .map(|agent| agent.name.clone())
        .collect();
    birch.sort_by_key(|name| name.to_lowercase());
    let (head, hire) = (
        birch[birch.len() - 2].clone(),
        birch[birch.len() - 1].clone(),
    );
    for agent in s.model.agents.iter_mut() {
        if agent.name == head || agent.name == hire {
            agent.project_id = Some("p-roots".into());
            agent.project = "Roots".into();
        }
        if agent.name == hire {
            agent.project_supervisor = Some(head.clone());
        }
    }
}

/// The ids of the Alfonsos a window's rail draws, top to bottom.
fn rail_cells(rt: &Runtime<App>) -> Vec<String> {
    let ids: HashSet<&str> = rt
        .state
        .model
        .agents
        .iter()
        .map(|agent| agent.id.as_str())
        .collect();
    let mut cells: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| {
            let id = element.key.as_deref()?.strip_prefix("rail-")?;
            ids.contains(id).then(|| (element.rect[1], id.to_owned()))
        })
        .collect();
    cells.sort_by(|a, b| a.0.total_cmp(&b.0));
    cells.into_iter().map(|(_, id)| id).collect()
}

/// The rows the command list of window `which` gives number keys, in
/// order, each with its keys, read from the list as it opens.
fn numbered(s: &mut App, which: Option<&str>) -> Vec<(String, Vec<String>)> {
    open(s, which);
    let Some(Dialog::Commands(list)) = &*s.windows.get(which).dialog else {
        panic!("the command list opened");
    };
    let keyed = list
        .full
        .iter()
        .find(|section| section.title == Some("Fonsos"))
        .expect("the Fonsos section")
        .entries
        .iter()
        .filter(|row| !row.keys.is_empty())
        .map(|row| (row.label.clone(), row.keys.clone()))
        .collect();
    *s.windows.get_mut(which).dialog = None;
    keyed
}

/// Presses `key` with `mods` in window `which` and lets it settle.
fn press_in(rt: &mut Runtime<App>, which: Option<&str>, key: Key, mods: Mods) {
    let event = KeyEvent { key, mods };
    match which {
        None => {
            rt.key(event);
            settle(rt, 2);
        }
        Some(window) => rt
            .with_window(window, |rt| {
                rt.key(event);
                settle(rt, 2);
            })
            .unwrap(),
    }
}

/// In window `which`: the rail draws the rows core lays out for the
/// window's list, its keyed Alfonsos first; the command list numbers those
/// same Alfonsos in that order; \u{2318}2 picks the second of them and
/// \u{2325}\u{2318}\u{2193} and \u{2191} step through them.
fn agree(rt: &mut Runtime<App>, which: Option<&str>) {
    let (rows, stops, names) = {
        let s = &rt.state;
        let shown = s.shown_agents(which);
        let rail =
            alfonso_core::panes::rail::lay_out(&s.model, &s.windows.get(which).rail_list, &shown);
        let rows: Vec<String> = rail
            .rows
            .iter()
            .filter_map(|row| match row {
                alfonso_core::panes::rail::Row::Alfonso(agent, _) => Some(agent.id.clone()),
                _ => None,
            })
            .collect();
        let stops: Vec<String> = rail.stops.iter().map(|(a, _)| a.id.clone()).collect();
        let names: Vec<String> = rail.stops.iter().map(|(a, _)| a.name.clone()).collect();
        (rows, stops, names)
    };
    let list = RailList::clone(&rt.state.windows.get(which).rail_list);
    assert!(stops.len() >= 3, "{list:?} keys at least three Fonsos");
    let drawn = match which {
        None => {
            settle(rt, 3);
            rail_cells(rt)
        }
        Some(window) => rt
            .with_window(window, |rt| {
                settle(rt, 3);
                rail_cells(rt)
            })
            .unwrap(),
    };
    assert_eq!(drawn, rows, "the rail draws core's rows for {list:?}");
    assert_eq!(drawn[..stops.len()], stops, "the keyed rows lead");

    let mut keyed = Vec::new();
    rt.update(|s, _| keyed = numbered(s, which));
    let expected: Vec<(String, Vec<String>)> = names
        .iter()
        .take(9)
        .enumerate()
        .map(|(at, name)| (format!("Show {name}"), vec![format!("{MOD}{}", at + 1)]))
        .collect();
    assert_eq!(
        keyed, expected,
        "the command list numbers the rail for {list:?}"
    );

    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    let focus = |rt: &Runtime<App>| String::clone(&rt.state.windows.get(which).focus);
    press_in(rt, which, Key::Command('2'), command);
    assert_eq!(focus(rt), stops[1], "\u{2318}2 for {list:?}");
    press_in(rt, which, Key::Down, crate::screen_tests::RAIL_STEP);
    assert_eq!(focus(rt), stops[2], "step down for {list:?}");
    press_in(rt, which, Key::Up, crate::screen_tests::RAIL_STEP);
    press_in(rt, which, Key::Up, crate::screen_tests::RAIL_STEP);
    assert_eq!(focus(rt), stops[0], "step up for {list:?}");
}

/// For each sort, in two windows with lists of their own: each window's
/// rail, command list numbers and rail keys follow that window's list, and
/// a change in one leaves the other's as it was.
#[test]
fn the_rail_the_command_list_and_the_rail_keys_agree_for_each_sort_in_two_windows() {
    let (mut rt, b) = crate::screen_tests::window_draws::two_windows();
    let b = Some(b.as_str());
    rt.update(|s, _| sorted_fleet(s));
    let sorts = [Sort::Asks, Sort::Name, Sort::Project];
    let orders: Vec<Vec<String>> = sorts
        .iter()
        .map(|sort| {
            let list = RailList {
                sort: *sort,
                choices: Vec::new(),
            };
            crate::rail::order(&rt.state.model, Some(&list))
                .iter()
                .map(|agent| agent.id.clone())
                .collect()
        })
        .collect();
    assert!(
        orders[0] != orders[1] && orders[1] != orders[2] && orders[0] != orders[2],
        "each sort orders the fleet its own way: {orders:?}"
    );
    for (at, sort) in sorts.iter().enumerate() {
        let a_list = RailList {
            sort: *sort,
            choices: Vec::new(),
        };
        let b_list = RailList {
            sort: sorts[(at + 1) % sorts.len()],
            choices: vec![RailChoice::Workspace("birch".into())],
        };
        let (a, b_set) = (a_list.clone(), b_list.clone());
        rt.update(move |s, _| *s.windows.get_mut(None::<&str>).rail_list = a);
        rt.update(move |s, _| *s.windows.get_mut(b).rail_list = b_set);
        agree(&mut rt, None);
        agree(&mut rt, b);
        assert_eq!(*rt.state.windows.get(None::<&str>).rail_list, a_list);
        assert_eq!(*rt.state.windows.get(b).rail_list, b_list);
    }
}

/// Activity changes the fleet's need order, but doesn't move a row in
/// Most asks or Name while badges and reporting lines stay the same.
#[test]
fn most_asks_and_name_hold_still_when_activity_changes() {
    use alfonso_core::model::AgentState;

    let mut rt = window();
    rt.update(|s, _| {
        crate::workspace_scene(s);
        // Badges that tie: two Alfonsos with one ask each, the rest none,
        // so only a name settles their places.
        s.model.asks.clear();
        for (at, agent) in s.model.agents.iter_mut().enumerate() {
            agent.pending = Some(u64::from(at < 2));
        }
    });
    for (round, sort) in [Sort::Asks, Sort::Name].into_iter().enumerate() {
        rt.update(|s, _| s.windows.first_mut().rail_list.sort = sort);
        settle(&mut rt, 3);
        let before = rail_cells(&rt);
        assert!(!before.is_empty());
        let need = |s: &App| -> Vec<String> {
            s.model
                .by_need()
                .iter()
                .map(|agent| agent.id.clone())
                .collect()
        };
        let need_before = need(&rt.state);
        rt.update(|s, _| {
            let count = s.model.agents.len();
            for (at, agent) in s.model.agents.iter_mut().enumerate() {
                // Each round sets the other half to work, the later ones
                // with the newer times.
                let working = (at + round) % 2 == 1;
                agent.state = if working {
                    AgentState::Working
                } else {
                    AgentState::Idle
                };
                let later = if round == 0 { count - at } else { at + 1 };
                agent.since += (later as i64) * 60_000;
            }
        });
        settle(&mut rt, 3);
        assert_ne!(need(&rt.state), need_before, "the activity changed");
        assert_eq!(rail_cells(&rt), before, "{sort:?}");
    }
}

/// A workspace kept from an earlier build's file, here one the fleet
/// doesn't list, stays chosen, keying no Alfonso, until the person picks
/// Show every workspace, which the command list offers though the fleet
/// names no such workspace and which keeps the order the person set.
#[test]
fn show_every_workspace_clears_a_kept_workspace_the_fleet_does_not_list() {
    let mut rt = window();
    let kept = RailList {
        sort: Sort::Name,
        choices: vec![RailChoice::Workspace("gone".into())],
    };
    let set = kept.clone();
    rt.update(move |s, _| *s.windows.first_mut().rail_list = set);
    settle(&mut rt, 3);
    assert!(
        crate::rail::order(&rt.state.model, Some(&kept)).is_empty(),
        "no Fonso is in that workspace"
    );
    // Only the Alfonsos the page shows are drawn, apart from the list.
    let shown = rt.state.shown_agents(crate::state::FIRST).len();
    assert!(rail_cells(&rt).len() <= shown, "{:?}", rail_cells(&rt));
    assert!(
        rect_of(&rt, crate::rail::head::FILTER_DOT).is_some(),
        "the kept filter still marks the button"
    );
    assert_eq!(*rt.state.windows.first().rail_list, kept);
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "Show every workspace");
    assert_eq!(words(&rows(&rt)), ["Show every workspace"]);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(
        *rt.state.windows.first().rail_list,
        RailList {
            sort: Sort::Name,
            choices: Vec::new()
        }
    );
    assert_eq!(
        rail_cells(&rt).len(),
        crate::rail::order(&rt.state.model, None).len()
    );
}

/// The control keyed from `base` that clears the window's filter, as drawn
/// now. Its key ends with a mark of the filter it was drawn for.
fn clear_control(rt: &Runtime<App>, base: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|element| {
        !element.exiting
            && element
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with(base))
    })
}

/// A filter no Alfonso matches counts the hidden Fonsos below those the
/// page shows from outside it. Those visible Fonsos stay out of the keys:
/// no number in the command list, nothing for \u{2318}1 or the step keys to
/// reach. Show all opens every workspace again and keeps the order.
#[test]
fn a_filter_no_alfonso_matches_says_so_keys_no_one_and_clears_keeping_the_order() {
    let mut rt = window();
    let kept = RailList {
        sort: Sort::Name,
        choices: vec![RailChoice::Workspace("gone".into())],
    };
    let set = kept.clone();
    rt.update(move |s, _| {
        crate::workspace_scene(s);
        *s.windows.first_mut().rail_open = true;
        *s.windows.first_mut().rail_list = set;
    });
    settle(&mut rt, 3);
    let outside = rail_cells(&rt);
    assert!(
        !outside.is_empty(),
        "the page shows Fonsos the filter leaves out"
    );
    let button = clear_control(&rt, crate::rail::SHOW_ALL).expect("Show all");
    let [_, y, _, h] = rect_of(&rt, &format!("rail-{}", outside.last().unwrap())).unwrap();
    assert!(
        y + h <= button.rect[1],
        "the line stands below the Fonsos the page shows"
    );
    assert_eq!(button.label.as_deref(), Some("Show all"));
    assert!(
        !button.focused,
        "the button doesn't take the keyboard by itself"
    );

    let mut keyed = vec![(String::new(), Vec::new())];
    rt.update(|s, _| keyed = numbered(s, None));
    assert!(keyed.is_empty(), "no Fonso takes a number: {keyed:?}");
    let focus = String::clone(&rt.state.windows.first().focus);
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    press_in(&mut rt, None, Key::Command('1'), command);
    press_in(&mut rt, None, Key::Down, crate::screen_tests::RAIL_STEP);
    press_in(&mut rt, None, Key::Up, crate::screen_tests::RAIL_STEP);
    assert_eq!(
        *rt.state.windows.first().focus,
        focus,
        "no key reached anyone"
    );
    assert_eq!(*rt.state.windows.first().rail_list, kept);

    click(&mut rt, button.rect);
    settle(&mut rt, 3);
    assert_eq!(
        *rt.state.windows.first().rail_list,
        RailList {
            sort: Sort::Name,
            choices: Vec::new()
        }
    );
    assert!(rect_of(&rt, crate::rail::FILTER_SUMMARY).is_none());
    let every: Vec<String> = crate::rail::order(&rt.state.model, None)
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    assert_eq!(rail_cells(&rt).len(), every.len());
}

/// With every Alfonso in one workspace, a filter of one of its projects is
/// still cleared from the command list: Show every workspace is offered and
/// keeps the order, while no single workspace is offered.
#[test]
fn show_every_workspace_is_offered_under_a_project_subset_with_one_workspace() {
    let mut rt = window();
    rt.update(|s, _| {
        sorted_fleet(s);
        for agent in s.model.agents.iter_mut() {
            agent.workspace = Some(alfonso_core::model::Workspace {
                id: "alder".into(),
                name: "Alder Studio".into(),
            });
        }
        *s.windows.first_mut().rail_list = RailList {
            sort: Sort::Project,
            choices: vec![RailChoice::Project("p-roots".into())],
        };
    });
    settle(&mut rt, 3);
    assert_eq!(rt.state.model.workspaces().len(), 1);
    press(&mut rt, Key::Command('k'));
    type_text(&mut rt, "Show Alder");
    assert!(rows(&rt).is_empty(), "one workspace is never offered alone");
    press(&mut rt, Key::Escape);
    type_text(&mut rt, "Show every workspace");
    assert_eq!(words(&rows(&rt)), ["Show every workspace"]);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(
        *rt.state.windows.first().rail_list,
        RailList {
            sort: Sort::Project,
            choices: Vec::new()
        }
    );
}

/// The collapsed rail and the rail Rune kit's frame draws list the same
/// Alfonsos in the same order as the open rail, the keys and the command
/// list, for each sort, reports under their supervisors included.
#[test]
fn the_collapsed_rail_and_the_kit_frames_rail_draw_the_same_order_for_each_sort() {
    use crate::state::Frame;

    let mut rt = window();
    rt.update(|s, _| sorted_fleet(s));
    for sort in [Sort::Asks, Sort::Name, Sort::Project] {
        for (frame, open) in [(Frame::Own, false), (Frame::Kit, true)] {
            let list = RailList {
                sort,
                choices: Vec::new(),
            };
            let set = list.clone();
            rt.update(move |s, _| {
                *s.frame = frame;
                *s.windows.first_mut().rail_open = open;
                *s.windows.first_mut().rail_list = set;
            });
            settle(&mut rt, 3);
            let shown = rt.state.shown_agents(crate::state::FIRST);
            let rows: Vec<String> =
                alfonso_core::panes::rail::lay_out(&rt.state.model, &list, &shown)
                    .rows
                    .iter()
                    .filter_map(|row| match row {
                        alfonso_core::panes::rail::Row::Alfonso(agent, _) => Some(agent.id.clone()),
                        _ => None,
                    })
                    .collect();
            let keyed: Vec<String> = crate::rail::order(&rt.state.model, Some(&list))
                .iter()
                .map(|agent| agent.id.clone())
                .collect();
            assert_eq!(rows[..keyed.len()], keyed, "{frame:?} {sort:?}");
            assert_eq!(rail_cells(&rt), rows, "{frame:?} {sort:?}");
        }
    }
}

/// The modules' Settings commands follow the Remote Builds answer: without
/// one there is none for Remote Builds, nor for Prefrontal, whose only
/// settings are the group the answer hides. A module with no settings at all
/// has no page in Settings, so it has no command whatever the answer. A list
/// already open gains and loses them with the answer, keeping its pick on the
/// row it was on, and an update that changes none of its rows leaves the list
/// as it was. A list opened afterwards follows the answer too.
#[test]
fn the_remote_builds_settings_command_follows_the_answer_while_the_list_is_open() {
    use crate::source::settings_reads::remote_builds_offline as offline;
    const START: i64 = 1_800_000_000_000;
    let mut rt = window();
    rt.update(|s, _| {
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.show_view_keyed(crate::views::SETTINGS_PLACE);
        let modules = serde_json::json!({"stamped": true, "modules": [
            {"module_id": "motor", "display_name": "Remote Builds", "status": "adopted", "gated": true},
            {"module_id": "aft", "display_name": "Abel", "status": "adopted", "gated": true},
            {"module_id": "prefrontal", "display_name": "Prefrontal", "status": "adopted", "gated": true},
            {"module_id": "quiet", "display_name": "Quiet", "status": "adopted", "gated": true}
        ]});
        s.data.settings.modules = Some(Ok(alfonso_core::wire::settings::decode_modules(
            &serde_json::to_vec(&modules).unwrap(),
        )
        .unwrap()));
        let schema = |module: &str, properties: serde_json::Value| {
            alfonso_core::wire::settings::decode_schema(
                &serde_json::to_vec(&serde_json::json!({
                    "module_id": module, "schema_digest": module,
                    "schema": {"type": "object", "properties": properties}
                }))
                .unwrap(),
            )
            .unwrap()
        };
        let remote = serde_json::json!({"remote_exec": {"type": "object", "properties": {
            "enabled": {"type": "boolean", "default": false}
        }}});
        for (module, properties) in [
            ("prefrontal", remote),
            ("quiet", serde_json::json!({})),
        ] {
            s.data
                .settings
                .schemas
                .insert(module.into(), Ok(schema(module, properties)));
        }
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(START)));
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    let pages = |rt: &Runtime<App>| -> Vec<Page> {
        opened(&rt.state, crate::state::FIRST).map_or_else(Vec::new, |list| {
            list.full
                .iter()
                .flat_map(|section| &section.entries)
                .filter_map(|row| match &row.action {
                    Pending::Settings(page, _) => Some(page.clone()),
                    _ => None,
                })
                .collect()
        })
    };
    let picked = |rt: &Runtime<App>| -> (Option<usize>, Option<String>) {
        let list = opened(&rt.state, crate::state::FIRST).expect("the list is open");
        let label = list.selected_line().and_then(|line| match &line.content {
            Content::Option { row, .. } => Some(row.label.clone()),
            Content::Heading(_) => None,
        });
        (list.selected, label)
    };
    let module = |id: &str| Page::Module(id.into());
    let hidden = [module("motor"), module("prefrontal")];
    let offered = [module("aft")];
    let follows = |rt: &Runtime<App>, shown: bool| {
        let pages = pages(rt);
        !pages.contains(&module("quiet"))
            && offered.iter().all(|page| pages.contains(page))
            && hidden.iter().all(|page| pages.contains(page) == shown)
    };
    rt.update(|s, _| open(s, crate::state::FIRST));
    settle(&mut rt, 3);
    assert!(follows(&rt, false), "{:?}", pages(&rt));
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    let pick = picked(&rt);
    assert!(pick.1.is_some());

    // An update that changes none of the rows leaves the list as it was.
    let version = opened(&rt.state, crate::state::FIRST).unwrap().version;
    rt.update(|s, _| crate::shown::Shown::apply(&mut s.data.settings, |_| true));
    settle(&mut rt, 3);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().version,
        version
    );
    assert_eq!(picked(&rt), pick);

    let mut watch = None;
    rt.update(|s, _| watch = Some(offline::Watch::observe(&mut s.data)));
    let watch = watch.unwrap();
    let positive = serde_json::to_vec(&serde_json::json!({
        "eligible": true, "account_ref": "00000000000000aa",
        "checked_at_ms": START, "valid_until_ms": START + 660_000
    }))
    .unwrap();
    let until = Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let mut answered = false;
        rt.update(|s, _| answered = offline::answer(&mut s.data, &positive));
        if answered {
            break;
        }
        assert!(Instant::now() < until, "no Remote Builds read started");
        rt.frame(0.);
    }
    settle(&mut rt, 3);
    assert!(follows(&rt, true), "the open list gains the commands");
    assert_eq!(picked(&rt).1, pick.1, "the pick stays on its row");

    rt.update(|s, _| watch.end(&mut s.data));
    settle(&mut rt, 3);
    assert!(
        follows(&rt, true),
        "closing the watch does not remove those commands"
    );
    assert_eq!(picked(&rt).1, pick.1, "the pick stays on its row");
    for _ in 0..3 {
        if rt.state.windows.first().dialog.is_none() {
            break;
        }
        press(&mut rt, Key::Escape);
    }
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    rt.update(|s, _| open(s, crate::state::FIRST));
    settle(&mut rt, 3);
    assert!(follows(&rt, true), "{:?}", pages(&rt));
}

/// Only a Settings page whose contents depend on the Remote Builds answer
/// waits for the app's poll to take what arrived before it is carried out;
/// every other picked row keeps its place before that poll.
#[test]
fn only_pages_depending_on_the_remote_builds_answer_wait_for_arrivals() {
    let module = |id: &str| Pending::Settings(Page::Module(id.into()), None);
    for id in ["motor", "aft", "prefrontal"] {
        assert!(waits_for_answer(&module(id)), "{id}");
    }
    for action in [
        module("quiet"),
        Pending::Settings(Page::Appearance, None),
        Pending::Command(Action::Settings),
        Pending::Command(Action::Computers),
        Pending::Modules,
    ] {
        assert!(!waits_for_answer(&action));
    }
}

/// The Updates page is found by its name while Settings lists it, and a row
/// picked before it went away opens nothing.
#[test]
fn updates_is_listed_while_settings_has_the_page() {
    let updates = |s: &App| {
        settings_choices(s)
            .into_iter()
            .filter(|row| matches!(row.action, Pending::Settings(Page::Updates, _)))
            .map(|row| row.label)
            .collect::<Vec<_>>()
    };
    let mut rt = window();
    assert!(updates(&rt.state).is_empty());
    let before = settings_inputs(&rt.state);
    rt.update(|s, _| {
        *s.data.updates = Some(crate::panes::settings::UpdatesSource {
            opening: None,
            facts: settings::updates::Updates {
                checked_at: None,
                own: Default::default(),
                computer: settings::updates::Section::Checking,
                catalog: settings::updates::Section::Checking,
            },
            record: None,
            installs: false,
        });
        assert!(settings_offered(s, &Page::Updates));
    });
    assert_eq!(updates(&rt.state), ["Updates"]);
    assert_ne!(settings_inputs(&rt.state), before, "an open list follows");
    rt.update(|s, _| {
        *s.data.updates = None;
        assert!(!settings_offered(s, &Page::Updates));
    });
}

/// Every page that Settings lists has a row under its own name. The first one is
/// also found by what stands on it, and the Safety level page by the name of a
/// level, which is what a person may remember.
#[test]
fn settings_own_pages_are_found_by_their_names_and_the_safety_level_by_its_levels() {
    let rt = window();
    let rows = settings_choices(&rt.state);
    let own: Vec<_> = (rows.iter())
        .filter(|row| !matches!(row.action, Pending::Settings(Page::Module(_), _)))
        .map(|row| row.label.as_str())
        .collect();
    let first = "Appearance & input";
    assert_eq!(own, [first, "Safety level", "Setup", "About"]);
    for (typed, found) in [
        ("safety", "Safety level"),
        ("careful", "Safety level"),
        ("locked", "Safety level"),
        ("licenses", "About"),
        ("open source", "About"),
        ("repair", "Setup"),
        ("appearance", first),
        ("theme", first),
        ("app icon", first),
    ] {
        let sections = vec![Section::new("App", settings_choices(&rt.state))];
        let mut list = Opened::with_choices(COMMANDS, "", sections, Vec::new());
        list.edit.text = typed.into();
        list.refresh();
        let labels: Vec<_> = (list.lines.iter())
            .filter_map(|line| match &line.content {
                Content::Option { row, .. } => Some(row.label.clone()),
                Content::Heading(_) => None,
            })
            .collect();
        assert!(
            labels.iter().any(|label| label == found),
            "{typed}: {labels:?}"
        );
    }
}

#[test]
fn about_is_found_in_the_command_list_by_everyday_words() {
    let rt = window();
    let finds = |s: &App, typed: &str| {
        let sections = vec![Section::new("App", settings_choices(s))];
        let mut list = Opened::with_choices(COMMANDS, "", sections, Vec::new());
        list.settings_inputs = Some(settings_inputs(s));
        list.edit.text = typed.into();
        list.refresh();
        list.lines.iter().find_map(|line| match &line.content {
            Content::Option { row, .. }
                if matches!(row.action, Pending::Settings(Page::Licenses, _)) =>
            {
                Some(row.label.clone())
            }
            _ => None,
        })
    };
    for word in [
        "about",
        "version",
        "support",
        "help",
        "contact",
        "bug",
        "problem",
        "privacy",
        "terms",
        "legal",
        "licenses",
        "open source",
    ] {
        assert_eq!(finds(&rt.state, word).as_deref(), Some("About"), "{word}");
    }
}
