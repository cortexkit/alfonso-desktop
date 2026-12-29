//! What has to agree on the pages that list things: rows of one height, one
//! kind of tick box and round mark, words that stand whole and level with what
//! is beside them, and no id or code name where a person reads.

use alfonso_core::analytics::runs::list as table;
use rune::{ElementInfo, Runtime};

use super::nothing_touches::scene;
use super::survey::{baseline, row_of, shows};
use super::{click, labelled, rect_of, settle};
use crate::state::App;
use crate::ui::tick::{MARK, ROUND_MARK_ID, TICK_BOX_ID};

/// The windows the pages are read in: the least a person makes, the usual one
/// and a large one.
const SIZES: [(f32, f32); 3] = [(1000., 700.), (1440., 900.), (1760., 1100.)];

#[test]
fn words_read_as_one_row_share_a_baseline() {
    let pairs = [
        ("hire-form-private", "Persona", "Desk notes"),
        (
            "hire-form-private",
            "Starts in",
            "~/Work/Projects/phrasebook",
        ),
        ("analytics-budgets-local", "$0.00", "Edit budget"),
        ("pane-context_map-conversation", "80 of 99k ·", "By kind"),
        ("analytics-live", "Models", "Deduced cost"),
        ("media-budgets-check", "Images", "Shared allowance"),
        ("media-budgets-blocked", "Charged", "$0.00"),
        ("pane-room-live", "Ordinary progress update.", "#6"),
        ("flows-story-fleet", "REMOVED · 12", "Show"),
        ("settings-safety-changed", "Balanced", "The default"),
        (
            "setup-window-long",
            "AVeryLongPartNameWithoutSpaces",
            "264 B",
        ),
        (
            "approval-lasting-ticks-reading",
            "Which Fonsos may use Gmail?",
            "Choose up to 3",
        ),
    ];
    let mut known = std::collections::HashMap::new();
    let mut failures = Vec::new();
    for (name, left, right) in pairs {
        let elements = scene(name, (1440., 900.), None).elements();
        let matching = |words| {
            elements.iter().enumerate().filter(move |(_, e)| {
                shows(e)
                    && e.text
                        .as_deref()
                        .is_some_and(|text| text.starts_with(words))
            })
        };
        let mut closest = None;
        for (a, first) in matching(left) {
            for (b, second) in matching(right) {
                let Some((row, _, _)) = row_of(&elements, a, b) else {
                    continue;
                };
                let distance = first.path.len() + second.path.len() - 2 * elements[row].path.len();
                if closest.is_none_or(|(best, _, _)| distance < best) {
                    closest = Some((distance, first, second));
                }
            }
        }
        let Some((_, first, second)) = closest else {
            failures.push(format!("{name}: no row with {left:?} and {right:?}"));
            continue;
        };
        let a = baseline(first, &mut known).expect("first text baseline");
        let b = baseline(second, &mut known).expect("second text baseline");
        if (a - b).abs() > 1. {
            failures.push(format!(
                "{name}: {left:?} and {right:?} differ by {} points",
                (a - b).abs()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

const NOTICE_SIZES: [(f32, f32); 2] = [(1440., 900.), (980., 640.)];

fn notice_is_whole(name: &str, words: &str) {
    for size in NOTICE_SIZES {
        let elements = scene(name, size, Some(words)).elements();
        let notice = elements
            .iter()
            .find(|e| shows(e) && e.text.as_deref() == Some(words));
        assert!(
            notice.is_some_and(|e| !e.text_cut),
            "{name} at {size:?}: {words}"
        );
    }
}

#[test]
fn an_unconfirmed_ability_says_what_may_still_finish() {
    notice_is_whole(
        "persona-config-abilities-unconfirmed",
        "Access is off. Apple Mail may still finish an email or draft that was already handed to it.",
    );
}

#[test]
fn an_embedded_reader_keeps_the_copy_notice_inside_the_menu() {
    for size in NOTICE_SIZES {
        let mut rt = scene("document-find-ask", size, None);
        let elements = rt.elements();
        assert!(!elements.iter().any(|e| {
            e.text
                .as_deref()
                .is_some_and(|words| words.contains("opens a copy"))
        }));
        // Find can occupy the button's place in a narrow reader. The
        // shortcut must still open the menu with its one explanation.
        rt.key(rune::KeyEvent {
            key: rune::Key::Command('o'),
            mods: rune::Mods {
                cmd: true,
                ctrl: !cfg!(target_os = "macos"),
                logo: cfg!(target_os = "macos"),
                shift: true,
                ..Default::default()
            },
        });
        settle(&mut rt, 3);
        let notices = rt
            .elements()
            .into_iter()
            .filter(|e| {
                shows(e)
                    && e.text
                        .as_deref()
                        .is_some_and(|words| words.contains("opens a copy"))
            })
            .collect::<Vec<_>>();
        assert_eq!(notices.len(), 1, "{size:?}: one explanation in the menu");
        assert!(!notices[0].text_cut);
    }
}

#[test]
fn the_room_list_shows_a_short_status_and_exposes_the_whole_reason() {
    use alfonso_core::panes::room::shared::{NOT_SYNCING, STOPPED_SYNCING};

    for size in NOTICE_SIZES {
        let elements = scene("shared-room-healthy", size, Some("Not syncing")).elements();
        assert!(
            elements
                .iter()
                .any(|e| shows(e) && e.text.as_deref() == Some("Not syncing") && !e.text_cut),
            "{size:?}: short status"
        );
        assert!(
            elements.iter().any(|e| shows(e)
                && e.help.as_deref() == Some(NOT_SYNCING)
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.contains(NOT_SYNCING))),
            "{size:?}: full tooltip and spoken status"
        );
        assert!(
            scene("shared-room-damaged", size, Some(STOPPED_SYNCING))
                .elements()
                .iter()
                .any(|e| shows(e) && e.text.as_deref() == Some(STOPPED_SYNCING) && !e.text_cut),
            "{size:?}: explanation in the room"
        );
    }
}

#[test]
fn the_stretches_control_shows_its_longest_choice_whole() {
    let words = "Newest open, older one line";
    for size in NOTICE_SIZES {
        let mut rt = scene("chat-detail-changed", size, None);
        rt.update(|_, tx| tx.scroll_to_instant("chat-detail-scroll", 0., 10_000.));
        let whole = |rt: &Runtime<App>| {
            rt.elements()
                .iter()
                .any(|e| shows(e) && e.text.as_deref() == Some(words) && !e.text_cut)
        };
        for _ in 0..60 {
            if whole(&rt) {
                break;
            }
            rt.frame(1. / 60.);
        }
        assert!(whole(&rt), "at {size:?}: {words}");
    }
}

#[test]
fn the_private_personas_full_description_stays_in_its_details() {
    let words = "A persona made on this computer, outside the catalog.";
    for size in NOTICE_SIZES {
        let elements = scene("details-persona-private", size, Some(words)).elements();
        // The narrow list is only a preview of the service's description.
        assert!(
            elements
                .iter()
                .any(|e| shows(e) && e.text.as_deref() == Some(words) && !e.text_cut),
            "at {size:?}: {words}"
        );
    }
}

#[test]
fn the_simulator_shows_the_limit_only_choice_whole() {
    notice_is_whole("mc-simulator-limit-only", "No Fonso, only a limit");
}

fn drawn(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let mut elements = rt.elements();
    elements.retain(|e| !e.exiting);
    elements
}

/// What the open dialog draws.
fn in_dialog(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let mut elements = drawn(rt);
    elements.retain(|e| e.path.contains(crate::dialog::SURFACE));
    assert!(!elements.is_empty(), "a dialog is open");
    elements
}

fn words(elements: &[ElementInfo]) -> Vec<&str> {
    elements.iter().filter_map(|e| e.text.as_deref()).collect()
}

fn inside(e: &ElementInfo, [x, y, w, h]: [f32; 4]) -> bool {
    let [ex, ey, ew, eh] = e.rect;
    ex >= x - 0.5 && ey >= y - 0.5 && ex + ew <= x + w + 0.5 && ey + eh <= y + h + 0.5
}

fn middle([_, y, _, h]: [f32; 4]) -> f32 {
    y + h / 2.
}

fn bottom([_, y, _, h]: [f32; 4]) -> f32 {
    y + h
}

/// Whether the words of `e` stand on one line with nothing of them cut.
fn whole_on_one_line(e: &ElementInfo) -> bool {
    let line = e.text_style.as_ref().map_or(0., |style| style.line_height);
    let height = e.text_size.map_or(0., |[_, height]| height);
    !e.text_cut && height <= line * 1.2
}

/// Whether `e` is the row of a run.
fn is_run(e: &ElementInfo) -> bool {
    let key = e.key.as_deref().unwrap_or_default();
    e.role == "row" && key.starts_with("analytics-") && key.contains("-run-")
}

/// Every column of the list of runs has its heading whole, and the first run's
/// lines stand level with each other in all of them.
fn assert_columns(rt: &Runtime<App>, size: (f32, f32)) {
    let elements = drawn(rt);
    let top_line = |words: &str| {
        let found = elements.iter().find(|e| e.text.as_deref() == Some(words));
        let found = found.unwrap_or_else(|| panic!("{words} at {size:?}"));
        assert!(whole_on_one_line(found), "{words} is cut at {size:?}");
        middle(found.rect)
    };
    for heading in [
        table::STARTED,
        table::ALFONSO,
        table::WORK,
        table::COST,
        table::DEDUCED,
    ] {
        assert!(top_line(heading) > 0.);
    }
    let row = elements
        .iter()
        .find(|e| is_run(e) && e.label.as_deref().is_some_and(|l| l.contains("Clio")))
        .expect("Clio's run");
    let line = |words: &str| {
        let found = elements
            .iter()
            .find(|e| e.text.as_deref() == Some(words) && inside(e, row.rect));
        middle(found.unwrap_or_else(|| panic!("{words} in the row")).rect)
    };
    for (first, second) in [
        ("16:48", "28 Nov"),
        ("Clio", "Running"),
        ("Mason", "settings-editor"),
    ] {
        assert!(
            (line(first) - line("16:48")).abs() <= 0.5,
            "{first} at {size:?}"
        );
        assert!(
            (line(second) - line("28 Nov")).abs() <= 0.5,
            "{second} at {size:?}"
        );
    }
}

#[test]
fn every_run_is_a_row_of_one_height_with_its_words_whole() {
    for name in ["runs-state-all", "runs-state-running"] {
        for size in SIZES {
            let rt = scene(name, size, None);
            let elements = drawn(&rt);
            let rows: Vec<_> = elements.iter().filter(|e| is_run(e)).collect();
            assert!(!rows.is_empty(), "{name} at {size:?} lists runs");
            let height = rows[0].rect[3];
            for row in &rows {
                assert!(
                    (row.rect[3] - height).abs() < 0.5,
                    "{name} at {size:?}: {:?} is {} high, the first {height}",
                    row.label,
                    row.rect[3]
                );
            }
            assert_columns(&rt, size);
            for e in &elements {
                let text = e.text.as_deref().unwrap_or_default();
                if text.starts_with("First call ") || text == "Partly covered" {
                    assert!(whole_on_one_line(e), "{name} at {size:?}: {text}");
                }
                assert!(
                    !text.contains("Thalamus") && !text.contains("claude-"),
                    "{name} at {size:?} says {text}"
                );
            }
        }
    }
    // The exact id of a model is on its name's tip.
    let rt = scene("runs-state-all", (1440., 900.), Some("Claude Opus 4.5"));
    assert!(
        drawn(&rt)
            .iter()
            .any(|e| e.help.as_deref() == Some("claude-opus-4-5"))
    );
}

#[test]
fn a_runs_details_say_its_kind_once_and_leave_out_what_nobody_knows() {
    use alfonso_core::analytics::runs::detail::{DURATION, FEE_SHARE, OUTPUT, READ_FROM_CACHE};

    let rt = scene("runs-state-detail", (1440., 900.), None);
    let elements = in_dialog(&rt);
    let said = words(&elements);
    assert!(said.contains(&"Mason"), "its title is its kind: {said:?}");
    assert!(
        !said.iter().any(|words| words.contains("\u{b7} Mason")),
        "{said:?}"
    );
    for e in &elements {
        let label = e.label.as_deref().unwrap_or_default();
        for name in [DURATION, FEE_SHARE, OUTPUT, READ_FROM_CACHE] {
            assert_ne!(label, format!("{name}: \u{2014}"));
        }
    }
}

/// Where the tab `which` of the side beside a transcript stands.
fn tab(rt: &Runtime<App>, which: &str) -> [f32; 4] {
    rect_of(rt, &format!("work-side-{which}")).expect("the side's tab")
}

#[test]
fn the_side_of_a_transcript_stands_clear_of_its_tabs() {
    for size in SIZES {
        let rt = scene("wdlg-details", size, Some("MODEL"));
        let elements = drawn(&rt);
        for label in ["Details", "Steps"] {
            let tab = tab(&rt, &label.to_lowercase());
            assert!(
                elements
                    .iter()
                    .any(|e| e.text.as_deref() == Some(label) && inside(e, tab)),
                "the tab reads {label} at {size:?}"
            );
        }
        let heading = elements
            .iter()
            .find(|e| e.text.as_deref() == Some("MODEL"))
            .expect("the first group's heading");
        let room = heading.rect[1] - bottom(tab(&rt, "details"));
        assert!((15. ..=18.).contains(&room), "{room} at {size:?}");
    }
}

#[test]
fn a_short_list_of_steps_starts_at_the_top_and_a_long_one_ends_at_its_newest() {
    let mut short = 0;
    let mut long = 0;
    for size in [(1440., 900.), (1440., 330.)] {
        let rt = scene("wdlg-steps", size, None);
        let side = rect_of(&rt, "work-side").expect("the side is open");
        let elements = drawn(&rt);
        let rows: Vec<_> = elements
            .iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("step-log-row-"))
            })
            .map(|e| e.rect)
            .collect();
        assert!(!rows.is_empty(), "steps are listed at {size:?}");
        let top = rows.iter().map(|rect| rect[1]).fold(f32::MAX, f32::min);
        let end = rows.iter().copied().map(bottom).fold(f32::MIN, f32::max);
        let tabs = bottom(tab(&rt, "steps"));
        // The day stands over the first step.
        const DAY: f32 = 60.;
        if end - top + DAY < bottom(side) - tabs {
            short += 1;
            assert!(top - tabs <= DAY, "{} under the tabs", top - tabs);
        } else {
            long += 1;
            assert!((bottom(side) - end).abs() <= 24., "{end} in {side:?}");
        }
    }
    assert_eq!((short, long), (1, 1), "a list of each kind was looked at");
}

/// Pages that let a person tick things, or pick one thing of several with a
/// round mark, each on a component of its own.
const TICKED: &[&str] = &[
    "room-new-filled",
    "setup-choose",
    "approve-tools-open",
    "catalog-mcp-install-picks",
    "catalog-package-install-with-picks",
    "catalog-plugin-rescope-two",
    "persona-config-changes-set",
    "persona-config-flows",
    "persona-config-flows-copies",
    "projects-pack-picker",
];

#[test]
fn every_tick_box_and_round_mark_is_the_shared_one() {
    for name in TICKED {
        let rt = scene(name, (1440., 900.), None);
        let elements = drawn(&rt);
        let mut marks = 0;
        for e in &elements {
            if e.test_id
                .as_deref()
                .is_some_and(|id| id == TICK_BOX_ID || id == ROUND_MARK_ID)
            {
                marks += 1;
                assert_eq!([e.rect[2], e.rect[3]], [MARK, MARK], "{name}: {}", e.path);
            }
        }
        assert!(marks > 0, "{name} shows none");
        let is_mark = |e: &ElementInfo, id: &str| e.test_id.as_deref() == Some(id);
        for (at, control) in elements.iter().enumerate() {
            if control.role != "checkbox" {
                continue;
            }
            let own = is_mark(control, TICK_BOX_ID)
                || elements.iter().any(|e| {
                    is_mark(e, TICK_BOX_ID)
                        && (e.path.starts_with(&elements[at].path) || inside(e, control.rect))
                });
            assert!(own, "{name}: {:?} has a box of its own", control.label);
        }
    }
}

#[test]
fn the_new_room_form_has_the_fields_of_other_forms_and_a_way_out() {
    let mut rt = scene("room-new-filled", (1440., 900.), None);
    let edge = rt.state.palette.control_rule;
    let elements = in_dialog(&rt);
    let edge_of = |key: &str| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} is drawn"))
            .border_color
    };
    // "Anyone" is picked in this picture, so the other choice shows the edge
    // at rest.
    for key in ["room-title", "join-invited", "room-invite-frame"] {
        assert_eq!(edge_of(key), Some(edge), "{key}");
    }
    let cancel = labelled(&rt, "Cancel").expect("a Cancel button");
    let create = rect_of(&rt, "create-room").expect("the button that creates");
    assert!(cancel[0] + cancel[2] < create[0] && cancel[1] == create[1]);
    click(&mut rt, cancel);
    settle(&mut rt, 3);
    // It holds a name and people, so it asks before they go.
    let leave = rect_of(&rt, crate::dialog::discard::DISCARD).expect("the question");
    // Later than a double click's second press could come.
    rt.frame(1.);
    click(&mut rt, leave);
    settle(&mut rt, 3);
    let first = rt.state.windows.first_id();
    assert!(rt.state.windows.get(first).dialog.is_none());
}

#[test]
fn a_modules_size_stands_level_with_its_name_and_an_unknown_one_is_left_out() {
    let mut known = std::collections::HashMap::new();
    for size in SIZES {
        let rt = scene("setup-choose", size, Some("Choose modules"));
        let elements = in_dialog(&rt);
        assert!(!words(&elements).contains(&"\u{2014}"), "{size:?}");
        let mut sizes = 0;
        for row in elements.iter().filter(|e| e.role == "checkbox") {
            let lines: Vec<_> = elements
                .iter()
                .filter(|e| e.text.is_some() && inside(e, row.rect))
                .collect();
            let name = lines.first().expect("the row's name");
            let own = name.text.as_deref().unwrap();
            assert!(!own.contains('('), "{own} has no id behind it");
            let size = lines.iter().find(|e| {
                let text = e.text.as_deref().unwrap();
                text.starts_with(|c: char| c.is_ascii_digit()) && text.ends_with('B')
            });
            if let Some(size) = size {
                sizes += 1;
                let off = baseline(size, &mut known).unwrap() - baseline(name, &mut known).unwrap();
                assert!(off.abs() <= 1., "{own}: {off}");
            }
        }
        assert!(sizes > 0, "a known size is shown at {size:?}");
    }
}

#[test]
fn a_key_for_a_service_has_the_logo_its_sign_in_has() {
    let rt = scene("sign-ins-github-connected", (1440., 900.), None);
    // The connection draws its logo itself, so this one is the key's.
    assert!(rect_of(&rt, "sign-ins-logo-github").is_some());
    assert!(!words(&drawn(&rt)).contains(&"G"), "no letter in its place");
}

#[test]
fn a_module_in_trouble_says_so_over_the_whole_width_with_its_buttons_beneath() {
    const COMMAND: &str =
        "ck auth login --provider anthropic --id oauth:anthropic:ada-home --replace";
    // In the narrow window a module's details cover the notice.
    for (name, size) in [
        ("status-page", SIZES[0]),
        ("status-page-details", SIZES[1]),
        ("status-page-details", SIZES[2]),
    ] {
        let rt = scene(name, size, None);
        let elements = drawn(&rt);
        let block = elements
            .iter()
            .find(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("status-words-"))
            })
            .expect("the notice over the brain")
            .rect;
        let texts: Vec<_> = elements
            .iter()
            .filter(|e| e.text.is_some() && inside(e, block))
            .collect();
        let said = texts[0];
        let words = said.text.as_deref().unwrap();
        assert!(!words.contains("oauth:"), "{words}");
        assert!((said.rect[2] - block[2]).abs() <= 1., "{said:?}");
        let command = texts
            .iter()
            .find(|e| e.text.as_deref() == Some(COMMAND))
            .expect("the command");
        assert!(!command.text_cut, "at {size:?}");
        let buttons: Vec<_> = elements
            .iter()
            .filter(|e| e.role == "button" && inside(e, block))
            .map(|e| e.rect)
            .collect();
        assert!(!buttons.is_empty());
        let left = buttons.iter().map(|rect| rect[0]).fold(f32::MAX, f32::min);
        assert!((left - said.rect[0]).abs() <= 0.5, "at the left edge");
        assert!(buttons.iter().all(|rect| rect[1] >= bottom(command.rect)));
    }
}

#[test]
fn a_login_the_vault_lists_is_called_what_sign_ins_and_keys_calls_it() {
    let rt = scene("status-page-sign-ins", (1440., 900.), None);
    let elements = drawn(&rt);
    let notice = words(&elements)
        .into_iter()
        .find(|words| words.starts_with("Credential Vault needs attention"))
        .expect("the notice over the brain");
    assert!(
        notice.contains("Claude (ada-home), Claude (work)"),
        "{notice}"
    );
}

#[test]
fn an_ability_says_what_it_is_for_and_which_calendar_it_reads() {
    let rt = scene("persona-config-abilities-rest", (1440., 900.), None);
    let elements = in_dialog(&rt);
    let said = words(&elements);
    for line in [
        "Only the calendar \u{201c}Work\u{201d}",
        "Reads your contacts.",
        "Reads your reminders.",
    ] {
        assert!(said.contains(&line), "{line}: {said:?}");
    }
    assert!(!said.iter().any(|words| words.starts_with("It can ")));
}

#[test]
fn a_computer_that_cant_take_a_fonso_can_still_be_read() {
    let rt = scene("computer-move-pick", (1440., 900.), Some("MacBook Air"));
    let p = &rt.state.palette;
    let name = in_dialog(&rt)
        .into_iter()
        .find(|e| e.text.as_deref() == Some("MacBook Air"))
        .expect("the computer's name");
    assert!(name.disabled, "the scene's computer can't be picked");
    assert_eq!(name.text_color, Some(p.ink_2));
    assert_eq!(name.opacity, 1.);
}
