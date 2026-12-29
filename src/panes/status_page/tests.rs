use std::f32::consts::PI;

use alfonso_core::status_page::brain_motion::Angle;
use alfonso_core::wire::Link;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::Value;
use subc_client_rs::ConnectionState;

use super::*;
use crate::holder::pane_key;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use alfonso_core::status_page::details as says;

const VAULT_ROW: &str = "Credential Vault, degraded: 1 login needs signing in again: \
                         Anthropic (ada-home). Signing in again usually fixes it: run. CPU \
                         0.2%, memory 48 MB. In the brain: a thin sheet deep under the side.";
const VAULT_COMMAND: &str =
    "ck auth login --provider anthropic --id oauth:anthropic:ada-home --replace";

/// A window showing the page from the sample reading, set up by `scene`, with
/// the page's pane.
fn page(size: (f32, f32), scene: fn(&mut App)) -> (Runtime<App>, u64) {
    let mut rt = window_of(size);
    rt.update(move |s, _| scene(s));
    settle(&mut rt, 4);
    let pane = shown_pane(&rt.state, rt.state.windows.first_id()).expect("the page is shown");
    (rt, pane)
}

fn own(rt: &Runtime<App>) -> &Views {
    Shown::peek(&rt.state.windows.first().panes.status_page)
}

fn element(rt: &Runtime<App>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn row_of(rt: &Runtime<App>, pane: u64, module: &str) -> rune::ElementInfo {
    element(rt, &list::button_key(pane, module)).unwrap_or_else(|| panic!("{module}'s row"))
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

/// Gives the page's pane the keyboard, as Tab does.
fn focus(rt: &mut Runtime<App>, pane: u64) {
    rt.update(move |_, tx| tx.focus(pane_key(pane), true));
    settle(rt, 3);
}

fn ringed(rt: &Runtime<App>, pane: u64, module: &str) -> bool {
    row_of(rt, pane, module).border_color == Some(rt.state.palette.item_ring)
}

#[test]
fn low_space_counts_once_alongside_module_warnings_and_clears_on_recovery() {
    use crate::source::settings_reads::take_news;
    use alfonso_core::wire::settings::lifecycle::News;
    let sample: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/server-describe-disk-v1/low.json"
    ))
    .unwrap();
    let low: alfonso_core::wire::disk::DiskStatus =
        serde_json::from_value(sample["disk"].clone()).unwrap();
    for (scene, with_disk, without_disk) in [
        (
            scenes::degraded as fn(&mut App),
            "2 need attention",
            Some("1 needs attention"),
        ),
        (scenes::healthy, "1 needs attention", None),
    ] {
        let (mut rt, pane) = page((980., 640.), scene);
        let totals = rt.state.data.health.summary().unwrap();
        let count = |rt: &Runtime<App>, words: &str| {
            rt.elements()
                .iter()
                .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
                .count()
        };
        for state in [
            Some(low.clone()),
            Some(low.clone()),
            None,
            Some(low.clone()),
            Some(alfonso_core::wire::disk::DiskStatus {
                low: false,
                ..low.clone()
            }),
        ] {
            let warn = state.as_ref().is_some_and(|disk| disk.low);
            rt.update(move |s, _| take_news(&mut s.data, News::Disk(state)));
            settle(&mut rt, 4);
            let strip = format!("status-strip-{pane}");
            assert_eq!(
                rect_of(&rt, &strip).is_some(),
                warn || without_disk.is_some()
            );
            let row = element(&rt, "status-disk");
            assert_eq!(row.is_some(), warn);
            if let Some(row) = row {
                assert_eq!(row.role, "status");
                assert!(row.visible[3] > 0.);
                assert_eq!(
                    row.label.as_deref(),
                    Some(
                        "Disk space is low · Only 1.6 GB free on the disk that holds /example/cortexkit/data. Chats, boards and memories may not save."
                    )
                );
                assert_eq!(
                    count(&rt, with_disk),
                    2,
                    "both the status bar and the page heading"
                );
            } else {
                assert_eq!(count(&rt, with_disk), 0);
                if let Some(normal) = without_disk {
                    assert_eq!(count(&rt, normal), 2);
                }
            }
            let held = rt.state.data.health.summary().unwrap();
            assert_eq!(
                (held.healthy, held.modules),
                (totals.healthy, totals.modules)
            );
            assert_eq!(
                element(&rt, "status-details-claustrum").is_some(),
                without_disk.is_some()
            );
        }
    }
}

/// What the page showed before the link went is no news of now: nothing on it
/// says healthy or is green any more, and all of it comes back with the link.
#[test]
fn without_a_link_nothing_on_the_page_is_healthy() {
    let (mut rt, pane) = page((1440., 900.), scenes::healthy);
    let green = |rt: &Runtime<App>| {
        let ok = rt.state.palette.ok;
        (rt.elements().iter())
            .filter(|one| !one.exiting && one.effective_fill == Some(ok))
            .count()
    };
    let healthy = |rt: &Runtime<App>| {
        (rt.elements().iter())
            .filter(|one| !one.exiting)
            .filter(|one| {
                let says = |words: &Option<String>| {
                    (words.as_deref()).is_some_and(|words| words.to_lowercase().contains("healthy"))
                };
                says(&one.text) || says(&one.label)
            })
            .count()
    };
    let version = |rt: &Runtime<App>, ran: &str| {
        top_of(rt, &format!("CortexKit 0.56.22 \u{b7} {ran}")).is_some()
    };
    let before = (green(&rt), healthy(&rt));
    assert!(before.0 > 10 && before.1 > 10, "{before:?}");
    assert!(version(&rt, "running 6h 54m"));

    rt.update(|s, _| s.data.health.connection_changed(ConnectionState::Dropped));
    settle(&mut rt, 4);
    assert_eq!((green(&rt), healthy(&rt)), (0, 0));
    let said = rt
        .elements()
        .into_iter()
        .filter(|one| !one.exiting && one.text.as_deref() == Some("No link to CortexKit"));
    assert_eq!(said.count(), 2, "the heading and the status bar");
    assert!(version(&rt, "last seen running"));
    let row = row_of(&rt, pane, "occipital").label.unwrap();
    assert!(row.starts_with("Chat Views, last seen running"), "{row}");

    rt.update(|s, _| {
        let back = ConnectionState::Restored { epoch: 2 };
        s.data.health.connection_changed(back);
    });
    settle(&mut rt, 4);
    assert_eq!((green(&rt), healthy(&rt)), before);
}

#[test]
fn the_strip_shows_a_command_and_its_copy_only_where_the_report_gives_one() {
    let (mut rt, pane) = page((1440., 900.), scenes::degraded);
    let strip = format!("status-strip-{pane}");
    assert!(rect_of(&rt, &strip).is_some(), "the strip is drawn");
    assert!(
        top_of(&rt, VAULT_COMMAND).is_some(),
        "the command has its line"
    );
    let copy = element(&rt, "status-copy-claustrum").expect("Copy is offered");
    assert_eq!(copy.role, "button");
    for key in ["status-copy-claustrum", "status-details-claustrum"] {
        assert_eq!(
            rect_of(&rt, key).unwrap()[3],
            crate::ui::scale::CONTROL_SMALL,
            "{key}"
        );
    }
    assert_eq!(
        copy.label.as_deref(),
        Some("Copy the command for Credential Vault")
    );

    rt.update(|s, _| scenes::vault_says(s, Some("1 login needs signing in again.")));
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, &strip).is_some(),
        "the vault still needs attention"
    );
    assert!(
        element(&rt, "status-copy-claustrum").is_none(),
        "a report with no command offers nothing to copy"
    );
    assert!(top_of(&rt, VAULT_COMMAND).is_none());
    assert!(
        element(&rt, "status-details-claustrum").is_some(),
        "its details are still offered"
    );

    rt.update(|s, _| scenes::vault_says(s, None));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &strip).is_none(), "nothing needs attention");
}

#[test]
fn each_module_is_a_button_that_says_its_health_figures_and_place_in_its_group() {
    let (rt, pane) = page((1440., 1200.), scenes::degraded);
    let vault = row_of(&rt, pane, "claustrum");
    assert_eq!(vault.role, "button");
    assert_eq!(vault.label.as_deref(), Some(VAULT_ROW));
    // The warning wash for a module in trouble, and none for a healthy one.
    let p = *rt.state.palette;
    assert_eq!(vault.fill, p.warn.alpha(0.1));
    assert_ne!(row_of(&rt, pane, "prefrontal").fill, vault.fill);

    let headings: Vec<f32> = [
        "OUTER BRAIN",
        "DEEP INSIDE",
        "CELLS",
        "NERVES",
        "SPINAL CORD",
    ]
    .iter()
    .map(|heading| top_of(&rt, heading).unwrap_or_else(|| panic!("{heading}")))
    .collect();
    assert!(
        headings.windows(2).all(|pair| pair[0] < pair[1]),
        "the groups stand in the design's order: {headings:?}"
    );
    let top = |module| row_of(&rt, pane, module).rect[1];
    assert!(headings[1] < top("claustrum") && top("claustrum") < headings[2]);
    assert!(headings[3] < top("aft") && top("aft") < headings[4]);
    assert!(headings[4] < top("nats-server"));
}

#[test]
fn the_keyboard_enters_on_the_module_needing_attention_and_moves_and_opens() {
    let (mut rt, pane) = page((1440., 1200.), scenes::degraded);
    focus(&mut rt, pane);
    assert!(
        ringed(&rt, pane, "claustrum"),
        "Tab lands on the module needing attention"
    );
    assert_eq!(own(&rt).told_focus.as_deref(), Some("claustrum"));

    press(&mut rt, Key::Down, Mods::default());
    assert!(ringed(&rt, pane, "cingulate"));
    assert!(!ringed(&rt, pane, "claustrum"));
    assert_eq!(
        own(&rt).told_focus.as_deref(),
        Some("cingulate"),
        "focus lights the module as pointing does"
    );
    press(&mut rt, Key::Home, Mods::default());
    assert!(ringed(&rt, pane, "prefrontal"));
    press(&mut rt, Key::Up, Mods::default());
    assert!(ringed(&rt, pane, "nats-server"), "the arrows go round");
    press(&mut rt, Key::Home, Mods::default());
    press(&mut rt, Key::End, Mods::default());
    assert!(ringed(&rt, pane, "nats-server"));

    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(own(&rt).details.as_deref(), Some("nats-server"));
    let sight = rt.state.windows.first().status_page_sight.clone();
    let details = sight
        .and_then(|sight| sight.details)
        .expect("the reads follow");
    assert_eq!(details.log.module_id, "nats-server");
    assert_eq!(
        row_of(&rt, pane, "nats-server").fill,
        rt.state.palette.picked_wash
    );

    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(own(&rt).details, None);
    assert!(
        ringed(&rt, pane, "nats-server"),
        "Esc leaves focus on the row"
    );
    assert!(
        rt.state
            .windows
            .first()
            .status_page_sight
            .as_ref()
            .unwrap()
            .details
            .is_none()
    );

    press(&mut rt, Key::Home, Mods::default());
    press(&mut rt, Key::Text(" ".into()), Mods::default());
    assert_eq!(
        own(&rt).details.as_deref(),
        Some("prefrontal"),
        "Space opens too"
    );
}

#[test]
fn shift_with_an_arrow_turns_the_brain_and_r_turns_it_back() {
    let (mut rt, pane) = page((1440., 900.), scenes::degraded);
    focus(&mut rt, pane);
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    press(&mut rt, Key::Right, shift);
    let turned = own(&rt).motion.rest_angle();
    assert!(
        (turned.yaw - (Angle::START.yaw + PI / 12.)).abs() < 1e-5,
        "a turn of 15 degrees becomes the rest: {turned:?}"
    );
    assert!(ringed(&rt, pane, "claustrum"), "the list keeps its place");
    press(&mut rt, Key::Text("r".into()), Mods::default());
    assert_eq!(own(&rt).motion.rest_angle(), Angle::START);
}

#[test]
fn the_status_bar_names_the_pages_keys() {
    let (mut rt, pane) = page((1440., 900.), scenes::degraded);
    focus(&mut rt, pane);
    for words in ["Module", "Details", "Turn the brain", "Turn it back"] {
        assert!(top_of(&rt, words).is_some(), "the status bar says {words}");
    }
}

#[test]
fn the_card_shows_the_short_form_and_the_pills_step_aside() {
    let (rt, _) = page((1440., 900.), scenes::degraded);
    assert!(
        element(&rt, "status-pill-claustrum").is_some(),
        "the module needing attention has its pill"
    );
    assert!(element(&rt, "status-card-claustrum").is_none());
    assert!(
        element(&rt, "status-tag-aft").is_some(),
        "a nerve's name stands at its end"
    );
    assert!(
        element(&rt, "status-tag-ckbus").is_none(),
        "the cord's segments go unlabelled"
    );

    let (rt, _) = page((1440., 900.), scenes::hover);
    assert!(element(&rt, "status-card-claustrum").is_some());
    assert!(element(&rt, "status-pill-claustrum").is_none());
    for words in [
        "Credential Vault",
        "CPU now",
        "48 MB",
        "Running for",
        "6h 54m",
        "A thin sheet deep under the side",
        card::CARD_HINT,
    ] {
        assert!(top_of(&rt, words).is_some(), "the card says {words}");
    }
}

#[test]
fn the_heading_counts_the_modules_and_totals_them_with_subconscious() {
    let (rt, _) = page((1440., 900.), scenes::degraded);
    for words in [
        "CortexKit on this computer",
        "1 needs attention",
        "26 of 27 healthy",
        "CortexKit 0.56.22 \u{b7} running 6h 54m",
        // The sample gives no reading of Subconscious's own use, so the
        // totals are at least the modules' sum.
        "Memory \u{2265}19.7 GB \u{b7} CPU now \u{2265}714% \u{b7} last hour \u{2265}5.09 cores",
    ] {
        assert!(top_of(&rt, words).is_some(), "the heading says {words}");
    }
    assert!(
        top_of(&rt, "CORTEXKIT ON THIS COMPUTER").is_none(),
        "the page's own heading stands in the pane's"
    );

    let (rt, _) = page((1440., 900.), scenes::healthy);
    assert!(top_of(&rt, "All 27 healthy").is_some());
    assert!(top_of(&rt, "27 of 27 healthy").is_none());
}

#[test]
fn the_page_shows_restart_progress_and_a_module_not_back_yet() {
    let (mut rt, pane) = page((1440., 900.), scenes::healthy);
    rt.update(|s, _| {
        let sample =
            include_str!("../../../fixtures/supervisor-health-v1/health-failing-unknown.jsonl");
        let sample: Value = serde_json::from_str(sample.lines().nth(1).unwrap()).unwrap();
        let mut unchecked = sample["modules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["status"] == "unknown")
            .expect("the sample module not yet checked")
            .clone();
        // Use the sample's unchecked report for a module already in the scene's roster.
        unchecked["module_id"] = "prefrontal".into();
        let mut reply = scenes::health_reply(s.fleet_model().now, None);
        let previous = reply["modules"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry["module_id"] == "prefrontal")
            .expect("the scene has a report for the module");
        *previous = unchecked;
        let connection_changed = crate::source::connection::connection_changed;
        connection_changed(&mut s.data, ConnectionState::Dropped);
        connection_changed(&mut s.data, ConnectionState::Restored { epoch: 2 });
        let modules = serde_json::from_value(reply["modules"].take()).expect("the health entries");
        s.data.apply_health(Ok(modules));
    });

    let head = format!("status-head-{pane}");
    let module = list::button_key(pane, "prefrontal");
    let has_words = |rt: &Runtime<App>, key: &str, words: &str| {
        let elements = rt.elements();
        elements.iter().any(|e| {
            !e.exiting
                && e.text.as_deref() == Some(words)
                && std::iter::successors(e.parent, |&at| elements[at].parent)
                    .any(|at| elements[at].key.as_deref() == Some(key))
        })
    };
    let progress = "Modules restarting · 26 of 27 back";
    let not_back = "Not back yet";
    for _ in 0..20 {
        if has_words(&rt, &head, progress) && has_words(&rt, &module, not_back) {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert!(
        has_words(&rt, &head, progress),
        "the page header says {progress}"
    );
    assert!(
        has_words(&rt, &module, not_back),
        "the unchecked row says {not_back}"
    );
}

#[test]
fn the_list_builds_only_the_rows_near_sight() {
    let (rt, _) = page((1440., 420.), scenes::degraded);
    let built = rt
        .elements()
        .iter()
        .filter(|element| {
            !element.exiting
                && element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("status-module-button-"))
        })
        .count();
    assert!(
        (1..scenes::MODULES.len()).contains(&built),
        "{built} of {} rows built",
        scenes::MODULES.len()
    );
}

#[test]
fn with_no_device_for_the_brain_the_list_stays_whole_and_works() {
    let (mut rt, pane) = page((1440., 1200.), scenes::degraded);
    let list = rect_of(&rt, &format!("status-rows-{pane}")).unwrap();
    rt.update(|s, _| s.brain_device.lose());
    settle(&mut rt, 3);
    assert!(element(&rt, "status-pill-claustrum").is_none(), "no brain");
    assert_eq!(rect_of(&rt, &format!("status-rows-{pane}")), Some(list));
    for (module, ..) in scenes::MODULES {
        assert!(
            row_of(&rt, pane, module).label.is_some(),
            "{module} is listed"
        );
    }
    focus(&mut rt, pane);
    press(&mut rt, Key::Down, Mods::default());
    assert!(ringed(&rt, pane, "cingulate"), "the keys still move");
}

/// The page's figures come less often there, which its reads learn from what
/// the window's last draw found.
#[test]
fn the_page_knows_when_the_processor_draws_its_window() {
    let (mut rt, _) = page((1280., 800.), scenes::healthy);
    let by_processor =
        |rt: &Runtime<App>| drawn_by_processor(&rt.state, rt.state.windows.first_id());
    assert!(!by_processor(&rt));
    for (tier, expected) in [(Some(rune::RenderTier::SoftwareGpu), true), (None, false)] {
        rt.set_render_tier(tier);
        rt.update(|s, _| *s.windows.first_mut().window_active = expected);
        settle(&mut rt, 4);
        assert_eq!(by_processor(&rt), expected, "{tier:?}");
    }
}

#[test]
fn the_page_for_no_link_stands_in_its_place() {
    let (mut rt, pane) = page((1440., 900.), scenes::degraded);
    rt.update(|s, _| {
        *s.connection_scene = true;
        *s.data.link = Link::Unavailable("CortexKit didn't answer.".into());
    });
    settle(&mut rt, 3);
    // A break keeps the window as it is for two seconds.
    assert!(rect_of(&rt, "no-link").is_none());
    rt.frame(2.);
    assert!(rect_of(&rt, "no-link").is_some());
    assert!(rect_of(&rt, &format!("status-rows-{pane}")).is_none());
    assert!(
        shown_pane(&rt.state, rt.state.windows.first_id()).is_none(),
        "the page's reads stop while it isn't in sight"
    );
}

/// The texts drawn inside the element keyed `key`, top to bottom.
fn texts_within(rt: &Runtime<App>, key: &str) -> Vec<String> {
    let Some([x, y, w, h]) = rect_of(rt, key) else {
        return Vec::new();
    };
    let mut found: Vec<([f32; 4], String)> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| Some((element.rect, element.text?)))
        .filter(|([ex, ey, ..], _)| *ex >= x && *ex < x + w && *ey >= y && *ey < y + h)
        .collect();
    found.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
    found.into_iter().map(|(_, said)| said).collect()
}

fn labelled_element(rt: &Runtime<App>, label: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| element.label.as_deref() == Some(label) && !element.exiting)
}

#[test]
fn the_details_show_each_read_in_order() {
    let (rt, pane) = page((1440., 900.), scenes::details);
    for words in [
        "\u{b7} Running normally \u{b7} health checked just now",
        "Memory \u{b7} footprint",
        "9.8 GB",
        "0.88 cores",
        "6h 54m",
        "6b178e0e",
        "48213",
        "Actor count 12",
        "Snapshot age 5.0 s",
        "Agent Foundational Toolkit \u{b7} its own process",
        "pid 48213",
        "5.2 GB",
        "biome \u{b7} a Fonso\u{2019}s command",
        "6h ago",
        "started",
        "index.refresh 52 files in 24 ms",
    ] {
        assert!(top_of(&rt, words).is_some(), "the details say {words}");
    }
    let tops: Vec<f32> = ["head", "figures", "facts", "processes", "starts", "log"]
        .iter()
        .map(|section| {
            rect_of(&rt, &details::section_key(section, pane))
                .unwrap_or_else(|| panic!("the {section} section"))[1]
        })
        .collect();
    assert!(
        tops.windows(2).all(|pair| pair[0] < pair[1]),
        "the sections stand in the design's order: {tops:?}"
    );
    assert!(
        element(&rt, &format!("status-details-back-{pane}")).is_none(),
        "beside the brain the list stays in sight"
    );
    assert!(rect_of(&rt, &format!("status-rows-{pane}")).is_some());
}

#[test]
fn status_details_show_their_processes_when_the_page_returns() {
    let (mut rt, _) = page((1440., 900.), scenes::details);
    let id = rt.state.windows.first_id();
    let view = rt.state.view_of(id).id.clone();
    let process = "biome · a Fonso’s command";
    assert!(top_of(&rt, process).is_some());
    rt.update(|s, _| {
        let sight = s.windows.get(id).status_page_sight.as_ref().cloned();
        assert!(sight.as_ref().is_some_and(|sight| sight.details.is_some()));
        s.data.status_page.hold_sight_for_test(id, sight);
        s.show_view_keyed("Flows");
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, process).is_none());
    rt.update(|s, _| s.show_view_in(id, &view));
    rt.frame(0.);
    assert!(
        top_of(&rt, process).is_some(),
        "Status lost its processes on return"
    );
}

#[test]
fn the_log_colours_each_level_and_marks_lines_cut_short() {
    let (rt, pane) = page((1440., 900.), scenes::details);
    let p = *rt.state.palette;
    // Sixteen lines, oldest first: the second newest is a warning.
    let line = |place: i64| {
        element(&rt, &format!("status-log-line-{pane}-{place}"))
            .unwrap_or_else(|| panic!("line {place} is built"))
    };
    assert_eq!(line(-2).fill, p.warn.alpha(0.1), "a warning is washed");
    assert_ne!(line(-1).fill, p.warn.alpha(0.1), "an ordinary line isn't");
    let log = texts_within(&rt, &details::section_key("log", pane));
    assert!(log.iter().any(|said| said == "WARN"));
    assert!(log.iter().any(|said| said == "DEBUG"));
    assert!(log.iter().any(|said| said == "INFO"));
    assert!(
        log.last()
            .is_some_and(|said| said.starts_with("scope.watch opened scope")),
        "the newest line is at the bottom: {log:?}"
    );
    for chip in ["All", "Warnings", "Errors"] {
        let chip = labelled_element(&rt, chip).unwrap_or_else(|| panic!("the {chip} chip"));
        assert_eq!(chip.role, "radio");
    }

    let (rt, _) = page((1440., 900.), scenes::details_busy);
    assert!(
        top_of(&rt, &format!("request 4999 handled in 199 ms{}", says::CUT)).is_some(),
        "a line cut short says so"
    );
}

/// An update of CortexKit ends every module for a moment. Its page then says
/// that the module isn't back yet, in no alarm, and leaves out what was
/// measured of the process that ended.
#[test]
fn a_module_that_starts_again_shows_no_alarm_and_nothing_of_its_old_process() {
    let (mut rt, _) = page((1440., 900.), scenes::details);
    let own = "Agent Foundational Toolkit \u{b7} its own process";
    assert!(top_of(&rt, own).is_some());
    assert!(labelled_element(&rt, "Process: 48213").is_some());
    let needed = rt.state.data.health.summary().unwrap().attention.len();
    let ended_ms = 1_798_110_335_000;
    let end = move |s: &mut App, after: i64| {
        let mut roster = s.data.health.held_roster().unwrap().to_vec();
        let row = roster
            .iter_mut()
            .find(|row| row.module_id == "aft")
            .unwrap();
        row.state = "failed".into();
        row.last_exit_code = Some(0);
        row.last_exit_ms = Some(ended_ms);
        s.data.health.apply_roster(Ok(roster));
        s.data.health.settle(ended_ms as i64 + after);
    };
    rt.update(move |s, _| end(s, 1_000));
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Not back yet").is_some());
    assert!(top_of(&rt, "It stopped and isn\u{2019}t running.").is_none());
    assert!(labelled_element(&rt, "Process: not reported").is_some());
    assert!(labelled_element(&rt, "Running for: not reported").is_some());
    assert!(labelled_element(&rt, "CPU now: not reported").is_some());
    assert!(top_of(&rt, own).is_none());
    assert_eq!(
        rt.state.data.health.summary().unwrap().attention.len(),
        needed
    );

    rt.update(move |s, _| end(s, 61_000));
    settle(&mut rt, 2);
    assert!(top_of(&rt, "It stopped and isn\u{2019}t running.").is_some());
    assert!(top_of(&rt, own).is_none());
}

#[test]
fn a_dash_stands_for_each_figure_the_daemon_didnt_give() {
    let (mut rt, _) = page((1440., 900.), scenes::details);
    assert!(
        labelled_element(
            &rt,
            "biome, a Fonso\u{2019}s command, pid 48310, CPU not reported, memory not reported"
        )
        .is_some(),
        "a process's CPU now needs two reads of its processes"
    );
    let window = rt.state.windows.first_id();
    rt.update(move |s, _| open_details(s, window, "basal"));
    settle(&mut rt, 3);
    assert!(labelled_element(&rt, "Build: not reported").is_some());
    assert!(labelled_element(&rt, "Process: 46026").is_some());
    assert!(
        top_of(&rt, "Agent Foundational Toolkit \u{b7} its own process").is_none(),
        "another module's reads are not shown as these"
    );
}

#[test]
fn a_long_process_list_says_only_the_first_256_are_shown_and_builds_rows_near_sight() {
    let (rt, _) = page((1440., 900.), scenes::details_busy);
    assert!(top_of(&rt, "Only the first 256 are shown.").is_some());
    let built = |prefix: &str| {
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with(prefix)))
            .count()
    };
    let processes = built("status-process-");
    let lines = built("status-log-line-");
    assert!(
        (1..256).contains(&processes),
        "{processes} process rows built"
    );
    assert!((1..5_000).contains(&lines), "{lines} log lines built");
    assert!(top_of(&rt, "3 older starts and exits weren\u{2019}t kept").is_some());
}

#[test]
fn an_older_subconscious_says_so_in_place_of_processes_and_log_only() {
    let (rt, pane) = page((1440., 900.), scenes::details_older);
    let notice = alfonso_core::status_page::log_watch::SectionNotice::NotOffered.line();
    let said = |key: &str| texts_within(&rt, &details::section_key(key, pane));
    assert!(said("processes").iter().any(|line| line == notice));
    assert!(said("log").iter().any(|line| line == notice));
    assert!(
        top_of(&rt, "pid 48213").is_none(),
        "no process rows, not even an empty list"
    );
    assert!(
        labelled_element(&rt, "Errors").is_none(),
        "a log that isn't read has nothing to filter"
    );
    for words in ["6b178e0e", "48213", "Actor count 12", "started", "6h 54m"] {
        assert!(
            top_of(&rt, words).is_some(),
            "the details still say {words}"
        );
    }
}

#[test]
fn the_chips_and_the_filter_go_to_the_daemon_with_the_log_read() {
    let (mut rt, pane) = page((1440., 900.), scenes::details);
    let sent = |rt: &Runtime<App>| {
        rt.state
            .windows
            .first()
            .status_page_sight
            .as_ref()
            .and_then(|sight| sight.details.as_ref())
            .map(|details| details.log.clone())
            .expect("the details' reads")
    };
    assert_eq!(sent(&rt).levels, None);
    let errors = labelled_element(&rt, "Errors").unwrap().rect;
    click(&mut rt, errors);
    settle(&mut rt, 2);
    assert_eq!(own(&rt).log_levels, Levels::Errors);
    assert_eq!(sent(&rt).levels, Some(vec!["error".to_owned()]));

    let field = format!("status-log-filter-{pane}");
    rt.update(move |_, tx| tx.focus(field, true));
    settle(&mut rt, 2);
    for letter in ["t", "i"] {
        rt.key(KeyEvent {
            key: Key::Text(letter.into()),
            mods: Mods::default(),
        });
        settle(&mut rt, 1);
    }
    assert_eq!(sent(&rt).text.as_deref(), Some("ti"));
    // Esc empties the filter first, then closes the details.
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(sent(&rt).text, None);
    assert_eq!(own(&rt).details.as_deref(), Some("aft"));
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(own(&rt).details, None);
}

#[test]
fn copying_the_command_is_the_only_write_the_details_offer() {
    let (mut rt, pane) = page((1440., 900.), scenes::degraded);
    let window = rt.state.windows.first_id();
    rt.update(move |s, _| open_details(s, window, "claustrum"));
    settle(&mut rt, 3);
    let [x, y, w, h] = rect_of(&rt, &details::panel_key(pane)).expect("the details");
    let mut buttons: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.role == "button"
                && e.rect[0] >= x
                && e.rect[0] < x + w
                && e.rect[1] >= y
                && e.rect[1] < y + h
        })
        .filter_map(|e| e.label)
        .collect();
    buttons.sort();
    assert_eq!(buttons, ["Close the details", "Copy the command"]);
    assert!(top_of(&rt, VAULT_COMMAND).is_some());
    assert!(top_of(&rt, says::RUN_THIS).is_some());
}

#[test]
fn esc_and_the_close_button_give_the_keyboard_back_to_the_row() {
    let (mut rt, pane) = page((1440., 900.), scenes::details);
    focus(&mut rt, pane);
    // From a control inside the details, Esc closes them too.
    let close = format!("status-details-close-{pane}");
    let to = close.clone();
    rt.update(move |_, tx| tx.focus(to, true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(own(&rt).details, None);
    assert_eq!(*rt.state.windows.first().focused_pane, Some(pane));
    assert!(ringed(&rt, pane, "aft"), "the keyboard is back on the row");

    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(own(&rt).details.as_deref(), Some("aft"));
    let button = rect_of(&rt, &close).expect("the close button");
    click(&mut rt, button);
    settle(&mut rt, 2);
    assert_eq!(own(&rt).details, None);
}

#[test]
fn the_opened_module_lights_its_part_until_the_pointer_or_keyboard_is_on_another() {
    let (mut rt, pane) = page((1440., 900.), scenes::details);
    let p = *rt.state.palette;
    let lit = |rt: &Runtime<App>| {
        own(rt)
            .motion
            .sample(Duration::MAX)
            .highlighted
            .map(str::to_owned)
    };
    let named =
        |rt: &Runtime<App>| element(rt, "status-tag-aft").expect("aft's nerve").fill == p.raised;
    assert_eq!(
        lit(&rt).as_deref(),
        Some("aft"),
        "the opened module's part is lit"
    );
    assert!(named(&rt), "and its nerve's name stands out");

    let window = rt.state.windows.first_id();
    let rest = move |inside: bool| {
        move |s: &mut App, tx: &mut Tx| {
            point(s, window, Over::List, "claustrum", inside, now(tx));
        }
    };
    rt.update(rest(true));
    settle(&mut rt, 2);
    assert_eq!(
        lit(&rt).as_deref(),
        Some("claustrum"),
        "the pointer on another row lights that row's part"
    );
    assert!(!named(&rt));
    rt.update(rest(false));
    settle(&mut rt, 2);
    assert_eq!(
        lit(&rt).as_deref(),
        Some("aft"),
        "leaving it lights the opened module again"
    );
    assert!(named(&rt));

    focus(&mut rt, pane);
    assert_eq!(
        lit(&rt).as_deref(),
        Some("aft"),
        "the keyboard is on its row"
    );
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(
        lit(&rt).as_deref(),
        Some("motor"),
        "the keyboard on another row lights that row's part"
    );
    assert_eq!(own(&rt).details.as_deref(), Some("aft"));
}

#[test]
fn in_a_narrow_page_the_details_cover_the_list_until_closed() {
    let (mut rt, pane) = page((900., 900.), scenes::details);
    assert!(rect_of(&rt, &format!("status-rows-{pane}")).is_none());
    let back = rect_of(&rt, &format!("status-details-back-{pane}")).expect("the way back");
    assert!(top_of(&rt, "All modules").is_some());
    let info = rect_of(&rt, &details::section_key("figures", pane)).unwrap();
    let log = rect_of(&rt, &details::section_key("log", pane)).unwrap();
    assert!(info[0] < log[0], "the facts stand left of the log");
    click(&mut rt, back);
    settle(&mut rt, 2);
    assert_eq!(own(&rt).details, None);
    assert!(rect_of(&rt, &format!("status-rows-{pane}")).is_some());
}

/// Nobody has said whether Fonsos may use the one paid key by themselves:
/// that counts once in the status bar and on the page, which offers to
/// decide it.
#[test]
fn a_paid_key_nobody_decided_about_counts_once_and_is_decided_from_the_page() {
    use alfonso_core::panes::settings::routing_page::paid_choice::words as said;

    let (rt, _) = page((1280., 800.), scenes::healthy);
    assert!(element(&rt, strip::DECIDE).is_none());

    let (mut rt, pane) = page((1280., 800.), scenes::paid_key);
    let says = |rt: &Runtime<App>, words: &str| {
        let drawn = rt.elements().into_iter().filter(|e| !e.exiting);
        drawn.filter(|e| e.text.as_deref() == Some(words)).count()
    };
    assert_eq!(says(&rt, "1 needs attention"), 2, "the bar and the page");
    let entry = "No job can run by itself. Fonsos may not use your OpenAI key by themselves yet.";
    assert_eq!(says(&rt, entry), 1);

    // By keyboard alone: the button is the stop before the first module and
    // after the last.
    focus(&mut rt, pane);
    let on_button = |rt: &Runtime<App>| element(rt, strip::DECIDE).unwrap().focused;
    press(&mut rt, Key::Home, Mods::default());
    assert!(!on_button(&rt));
    let first = own(&rt).reached.clone().expect("the first module");
    press(&mut rt, Key::Up, Mods::default());
    assert!(on_button(&rt));
    press(&mut rt, Key::Down, Mods::default());
    assert!(!on_button(&rt));
    assert_eq!(own(&rt).reached.as_ref(), Some(&first));
    press(&mut rt, Key::End, Mods::default());
    press(&mut rt, Key::Down, Mods::default());
    assert!(on_button(&rt));
    press(&mut rt, Key::Enter, Mods::default());
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(crate::dialog::Dialog::PaidChoice(_))
    ));
    assert_eq!(says(&rt, said::TITLE), 1);
}

/// Tab goes through the strip's buttons and those of the open details in the
/// order drawn, and only then on. The list is the arrows'.
#[test]
fn tab_reaches_every_button_of_the_strip_and_of_the_details() {
    use crate::screen_tests::keyboard_at;

    type Shown = (&'static str, fn(&mut App), (f32, f32));
    let shown: [Shown; 7] = [
        ("a command to copy", scenes::degraded, (1440., 900.)),
        ("a paid key", scenes::paid_key, (1440., 900.)),
        ("a sign-in", scenes::sign_in, (1440., 900.)),
        ("details", scenes::details, (1440., 900.)),
        ("busy details", scenes::details_busy, (1440., 900.)),
        ("details over the list", scenes::details, (900., 900.)),
        (
            "details with a command",
            |s| {
                scenes::degraded(s);
                let window = s.windows.first_id();
                open_details(s, window, "claustrum");
            },
            (1440., 900.),
        ),
    ];
    for (name, scene, size) in shown {
        let (mut rt, pane) = page(size, scene);
        let (strip, panel) = (format!("status-strip-{pane}"), details::panel_key(pane));
        let expected: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains(&strip) || e.path.contains(&panel))
            .filter(|e| e.focusable && !e.disabled && !e.exiting)
            .filter_map(|e| e.key)
            .collect();
        assert!(!expected.is_empty(), "{name}");
        focus(&mut rt, pane);
        assert!(
            top_of(&rt, "Reach the buttons").is_some() || size.0 < 1000.,
            "{name}: named in the bar"
        );
        let mut reached = Vec::new();
        loop {
            press(&mut rt, Key::Tab, Mods::default());
            let key = keyboard_at(&rt).expect("something holds the keyboard");
            if key == pane_key(pane) {
                break;
            }
            reached.push(key);
            assert!(reached.len() <= expected.len(), "{name}: {reached:?}");
        }
        assert_eq!(reached, expected, "{name}");
    }
}

/// From a button of the strip the arrows go back to the list, so Return then
/// opens the module they reached.
#[test]
fn the_arrows_go_back_to_the_list_from_a_button_of_the_strip() {
    let (mut rt, pane) = page((1440., 1200.), scenes::degraded);
    focus(&mut rt, pane);
    press(&mut rt, Key::Tab, Mods::default());
    assert!(element(&rt, "status-copy-claustrum").unwrap().focused);
    press(&mut rt, Key::Down, Mods::default());
    assert!(ringed(&rt, pane, "prefrontal"), "the first module");
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(own(&rt).details.as_deref(), Some("prefrontal"));
}
