use rune::Runtime;

use super::{CHROME, Frames, PAGES, Pictures, busy_fleet, inputs, pane_cells, parts, reads};
use crate::{poll_log, shown_fields, state::App};

mod allowed;
mod dialogs;

#[derive(Debug, PartialEq)]
struct Node {
    path: String,
    role: &'static str,
    label: Option<String>,
    text: Option<String>,
    rect: [f32; 4],
    visible: [f32; 4],
    focused: bool,
    selected: bool,
    expanded: Option<bool>,
}

fn tree(rt: &Runtime<App>) -> Vec<Node> {
    rt.elements()
        .into_iter()
        .map(|node| Node {
            path: node.path,
            role: node.role,
            label: node.label,
            text: node.text,
            rect: node.rect,
            visible: node.visible,
            focused: node.focused,
            selected: node.item_selected,
            expanded: node.expanded,
        })
        .collect()
}

/// The row of a chat's list that an element is in, by its path.
fn chat_row_of(path: &str) -> Option<&str> {
    let list = path.find("/rows-")? + 1;
    let row = list + path[list..].find('/')? + 1;
    let end = path[row..].find('/').map_or(path.len(), |at| row + at);
    Some(&path[..end])
}

/// Every row of a chat's list that is built, and whether any of it is in sight.
fn chat_rows(tree: &[Node]) -> BTreeMap<String, bool> {
    let mut rows = BTreeMap::new();
    for node in tree {
        if let Some(row) = chat_row_of(&node.path) {
            *rows.entry(row.to_owned()).or_default() |= node.visible[3] > 0.;
        }
    }
    rows
}

/// Whether an element is in a row that only its own tree has, out of sight. A
/// chat builds a few rows ahead of what shows, and how many depends on where the
/// list stood as it was drawn. A row in sight, or one both trees have, is never
/// set aside.
fn only_ahead(node: &Node, own: &BTreeMap<String, bool>, other: &BTreeMap<String, bool>) -> bool {
    chat_row_of(&node.path).is_some_and(|row| !own[row] && !other.contains_key(row))
}

pub(super) fn kept_equals_fresh(rt: &mut Runtime<App>, page: &str) -> Result<(), String> {
    let mut kept = tree(rt);
    // Rebuild the same state. Even a zero-dt frame normally polls, which
    // can take a new reply or reveal words that were not due in the first frame.
    rt.update(|s, _| {
        s.test_layout_only = true;
        shown_fields::touch_all(s);
    });
    rt.frame(0.);
    rt.state.test_layout_only = false;
    let mut fresh = tree(rt);
    let (of_kept, of_fresh) = (chat_rows(&kept), chat_rows(&fresh));
    kept.retain(|node| !only_ahead(node, &of_kept, &of_fresh));
    fresh.retain(|node| !only_ahead(node, &of_fresh, &of_kept));
    let mut extra_rows = 0;
    if page == "Settings" {
        // The kept virtual list can retain a fully clipped tail row absent
        // from a fresh mount. Never excuse a visible or shared node.
        let fresh_paths: BTreeSet<_> = fresh.iter().map(|node| node.path.as_str()).collect();
        let rows: Vec<_> = kept
            .iter()
            .filter(|node| {
                node.path.contains("/settings-form-")
                    && node
                        .path
                        .rsplit('/')
                        .next()
                        .unwrap()
                        .starts_with("settings-row-")
                    && !fresh_paths.contains(node.path.as_str())
            })
            .map(|node| node.path.clone())
            .collect();
        for row in rows {
            let descendants = format!("{row}/");
            let in_row = |node: &Node| node.path == row || node.path.starts_with(&descendants);
            if kept
                .iter()
                .filter(|node| in_row(node))
                .all(|node| node.visible[3] == 0. && !fresh_paths.contains(node.path.as_str()))
            {
                extra_rows += 1;
                kept.retain(|node| !in_row(node));
            }
        }
        // The kept list retains one clipped row on a forced frame. Allow a
        // second for viewport rounding, not an arbitrarily long tail.
        if extra_rows > 2 {
            return Err(format!(
                "set aside {extra_rows} clipped settings rows (limit 2)"
            ));
        }
    }
    if let Some((index, (kept_node, fresh_node))) = kept
        .iter()
        .zip(&fresh)
        .enumerate()
        .find(|(_, (a, b))| a != b)
    {
        return Err(format!(
            "element {index} ({} kept, {} fresh; {extra_rows} clipped settings rows set aside):\nkept: {kept_node:?}\nfresh: {fresh_node:?}",
            kept.len(),
            fresh.len()
        ));
    }
    if kept.len() != fresh.len() {
        return Err(format!(
            "{} kept elements, {} fresh; {extra_rows} clipped settings rows set aside",
            kept.len(),
            fresh.len()
        ));
    }
    Ok(())
}

const ARRIVAL_CLOCK: &str = "App::arrival_clock";
/// The window's own alarm for its next unprompted frame. `App::wake_for`
/// clears it once real time has passed the deadline, so on a slow run that
/// write can land in any frame, an arrival's included. No part of the window
/// reads it (`connected_idle_frames_do_not_build` asserts that), so the write
/// builds nothing.
const WAKE_ALARM: &str = "WindowState::wake_at";

struct Changes {
    cells: BTreeSet<&'static str>,
    built: BTreeSet<String>,
}

fn measure(rt: &mut Runtime<App>, run: impl FnOnce(&mut Runtime<App>)) -> Changes {
    let parts = parts(rt);
    let panes: Vec<_> = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .map(|(id, _)| (id, pane_cells::builds_of(id)))
        .collect();
    let chrome = CHROME.map(pane_cells::chrome_builds);
    let before = shown_fields::versions(&rt.state);
    run(rt);
    let cells = before
        .into_iter()
        .zip(shown_fields::versions(&rt.state))
        .filter_map(|(was, now)| {
            assert_eq!((was.name, was.id), (now.name, now.id));
            (was.version != now.version).then_some(now.name)
        })
        .collect();
    let built = panes
        .into_iter()
        .filter(|(id, n)| pane_cells::builds_of(*id) != *n)
        .map(|(id, _)| parts[&crate::holder::pane_key(id)].clone())
        .chain(
            CHROME
                .into_iter()
                .zip(chrome)
                .filter(|(name, n)| pane_cells::chrome_builds(name) != *n)
                .map(|(name, _)| name.into()),
        )
        .collect();
    Changes { cells, built }
}

#[test]
fn an_empty_wake_keeps_panes_with_visible_kit_choices() {
    let (mut rt, _link) = inputs::live_page("Focus");
    assert!(tree(&rt).iter().any(|node| {
        node.role == "radiogroup"
            && node.label.as_deref() == Some("Which asks to show")
            && node.visible[3] > 0.
    }));
    let changed = measure(&mut rt, |rt| inputs::queue(rt, |_| {}));
    assert!(
        changed.built.is_empty(),
        "empty wake built {:?}",
        changed.built
    );
    assert!(changed.cells.iter().all(|cell| *cell == ARRIVAL_CLOCK));
}

#[test]
fn connected_idle_frames_do_not_build() {
    for &page in PAGES {
        let (mut rt, _link) = inputs::live_page(page);
        for (label, queued) in [("forced frame", false), ("empty wake", true)] {
            let changed = measure(&mut rt, |rt| {
                if queued {
                    inputs::queue(rt, |_| {});
                } else {
                    rt.invalidate();
                    rt.frame(0.);
                }
            });
            assert!(
                changed
                    .cells
                    .iter()
                    .all(|cell| queued && *cell == ARRIVAL_CLOCK),
                "{page}/{label}: unexpected cells written: {:?}",
                changed.cells
            );
            assert!(
                changed.built.is_empty(),
                "{page}/{label}: built {:?}",
                changed.built
            );
            let part_reads = reads();
            for name in [ARRIVAL_CLOCK, WAKE_ALARM] {
                let cell = shown_fields::versions(&rt.state)
                    .into_iter()
                    .find(|cell| cell.name == name)
                    .unwrap();
                for part in parts(&rt).keys() {
                    assert!(
                        !part_reads[part].contains(&cell.id),
                        "{page}/{part} reads {name}"
                    );
                }
            }
            kept_equals_fresh(&mut rt, page)
                .unwrap_or_else(|error| panic!("{page}/{label}: {error}"));
        }
    }
}

#[test]
fn two_caret_blinks_in_an_idle_chat_do_not_commit_or_build() {
    let mut rt = busy_fleet::window("Focus");
    rt.set_system_caret_blink(Some((0.5, 0.5)));
    rt.window_focus(true);
    rt.frame(2.);
    super::settle(&mut rt, 12);
    crate::screen_tests::focus_message_box(&mut rt);
    super::settle(&mut rt, 4);

    let caret = rt
        .elements()
        .into_iter()
        .find_map(|el| if el.focused { el.caret } else { None })
        .expect("the message box has the keyboard and a caret");
    // At scale 1 the caret is a narrow rectangle inside the caret's line box.
    // The line box stays available to the input method even while the blink
    // hides the drawn caret, so the test looks for the drawn rectangle.
    let drawn = |rt: &Runtime<App>| {
        rt.instances.iter().any(|quad| {
            let [x, y, w, h] = quad.rect;
            quad.params[1] == 0.
                && (x - caret[0]).abs() <= 1.
                && (y - (caret[1] + caret[3] * 0.1)).abs() <= 1.
                && (w - caret[2]).abs() <= 1.
                && (h - caret[3] * 0.8).abs() <= 1.
        })
    };
    assert!(drawn(&rt), "the caret starts shown");
    let commits = rt.stats.commits;
    let changed = measure(&mut rt, |rt| {
        for shown in [false, true, false, true] {
            rt.frame(0.5);
            assert_eq!(drawn(rt), shown, "the caret did not change phase");
        }
    });
    assert_eq!(rt.stats.commits, commits, "a blink committed the view");
    assert!(
        changed.built.is_empty(),
        "a blink built {:?}",
        changed.built
    );
}

#[test]
fn twenty_equal_health_arrivals_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build(
        "Focus",
        "module health read",
        "same module health read",
    );
}

#[test]
fn twenty_equal_quota_arrivals_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build("Usage", "quota read", "same quota read");
}

#[test]
fn twenty_equal_approval_arrivals_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build("Focus", "approval card", "same approval card");
}

#[test]
fn twenty_equal_fleet_identity_arrivals_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build(
        "Focus",
        "fleet identity read",
        "same fleet identity read",
    );
}

#[test]
fn twenty_equal_genome_arrivals_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build("Focus", "genome read", "same genome read");
}

#[test]
fn twenty_equal_ask_arrivals_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build("Focus", "ask opens", "same asks list");
}

#[test]
fn twenty_equal_notice_arrivals_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build("Focus", "notice", "same notices list");
}

#[test]
fn twenty_equal_link_answers_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build("Focus", "link answer", "same link answer");
}

#[test]
fn twenty_equal_trying_flags_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build(
        "Focus",
        "link try started",
        "same link try started",
    );
}

#[test]
fn twenty_equal_room_list_arrivals_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build("Rooms", "room list read", "same room list");
}

#[test]
fn twenty_equal_room_count_arrivals_do_not_commit_or_build() {
    twenty_equal_arrivals_do_not_commit_or_build("Rooms", "room counts read", "same room counts");
}

#[test]
fn twenty_equal_context_watch_arrivals_do_not_commit_or_build() {
    for (first, equal) in [
        ("context sessions read", "same context sessions read"),
        ("context runner read", "same context runner read"),
        ("Magic Context breakdown", "Magic Context breakdown"),
        ("Magic Context meta", "Magic Context meta"),
        ("context watch refresh", "context watch refresh"),
    ] {
        twenty_equal_arrivals_do_not_commit_or_build("Focus", first, equal);
    }
}

#[test]
fn twenty_equal_artifact_and_review_arrivals_do_not_commit_or_build() {
    for (first, equal) in [
        ("place artifact list read", "same artifact list read"),
        ("reader content", "same reader content"),
        ("review reading", "same review reading"),
        ("review file list", "same review file list"),
        ("artifact watch ended", "artifact watch ended"),
    ] {
        twenty_equal_arrivals_do_not_commit_or_build("Artifacts", first, equal);
    }
}

#[test]
fn twenty_equal_computer_and_permission_arrivals_do_not_commit_or_build() {
    for (first, equal) in [
        ("account computers read", "same account computers read"),
        ("computer inventory read", "same computer inventory read"),
        (
            "computer inventory watch ended",
            "computer inventory watch ended",
        ),
    ] {
        twenty_equal_arrivals_do_not_commit_or_build("Computers", first, equal);
        twenty_equal_arrivals_do_not_commit_or_build("Permissions", first, equal);
    }
    let (first, equal) = (
        "permission inventory read",
        "same permission inventory read",
    );
    twenty_equal_arrivals_do_not_commit_or_build("Permissions", first, equal);
}

fn twenty_equal_arrivals_do_not_commit_or_build(page: &'static str, first: &str, equal: &str) {
    twenty_equal_arrivals_after(page, first, equal, |_| {});
}

/// Equal fleet reads leave the rail grouped by project and narrowed to No
/// workspace as it was, and so with Filter and sort open over it: nothing
/// is committed or built.
#[test]
fn twenty_equal_fleet_identity_arrivals_leave_a_grouped_rail_and_its_panel_alone() {
    use alfonso_core::panes::rail::{Choice, RailList, Sort};

    use crate::rail::panel::{FILTER_BUTTON, toggle_filter};

    for open in [false, true] {
        twenty_equal_arrivals_after(
            "Focus",
            "fleet identity read",
            "same fleet identity read",
            |rt| {
                rt.update(|s, tx| {
                    *s.windows.first_mut().rail_list = RailList {
                        sort: Sort::Project,
                        choices: vec![Choice::NoWorkspace],
                    };
                    if open {
                        toggle_filter(s, FILTER_BUTTON, tx);
                    }
                });
                super::settle(rt, 4);
                assert_eq!(rt.state.windows.first().rail_panel.filtering(), open);
            },
        );
    }
}

/// Twenty arrivals equal to `first` on `page`, after `setup`, commit
/// nothing and build nothing.
fn twenty_equal_arrivals_after(
    page: &'static str,
    first: &str,
    equal: &str,
    setup: impl FnOnce(&mut Runtime<App>),
) {
    let (mut rt, _link) = inputs::live_page(page);
    inputs::one_case(&mut rt, first, false);
    super::settle(&mut rt, 4);
    setup(&mut rt);

    let commits = rt.stats.commits;
    let changes = measure(&mut rt, |rt| {
        let log = poll_log::capture(|| {
            for _ in 0..20 {
                inputs::one_case(rt, equal, false);
            }
        });
        assert_eq!(log.producers.values().map(|p| p.arrivals).sum::<u64>(), 20);
        assert_eq!(
            log.window.terms["changed = Live::take"], 0,
            "{page}/{equal}: equal arrivals wrote to the window"
        );
    });
    assert_eq!(
        rt.stats.commits, commits,
        "{page}/{equal}: committed the view"
    );
    assert!(
        changes.built.is_empty(),
        "{page}/{equal}: built {:?}",
        changes.built
    );
}

#[test]
fn a_new_transcript_changes_take_on_and_off_the_page() {
    let (mut rt, _link) = inputs::live_page("Focus");
    for other in [false, true] {
        let change = inputs::case_change(&rt, "stored transcript message", other);
        let s = &mut rt.state;
        let live = s.live.as_ref().unwrap();
        live.queue_for_test(change);
        assert!(
            live.take(&mut s.data, &mut s.chat_files),
            "new transcript for a chat off the page: {other}"
        );
    }
}

#[test]
fn editing_a_chat_writes_command_suggestions_only_when_they_change() {
    use crate::screen_tests::{focus_message_box, press_text, settle};

    let page = "Focus";
    let (mut rt, _link) = inputs::live_page(page);
    let chat = focus_message_box(&mut rt);
    settle(&mut rt, 4);
    let commands = shown_fields::versions(&rt.state)
        .into_iter()
        .find(|cell| cell.name == "WindowState::composer_commands")
        .unwrap();
    for (letter, max_writes) in [("x", 1), ("y", 0)] {
        let (_, writes) = pane_cells::record_frame(&mut rt, |rt| press_text(rt, letter));
        let count: usize = writes
            .get(&commands.id)
            .into_iter()
            .flat_map(|sites| sites.values())
            .sum();
        assert!(
            count <= max_writes,
            "writing {letter:?} wrote App::composer_commands {count} times"
        );
        assert!(
            rt.state
                .composer(&chat)
                .unwrap()
                .draft
                .text
                .ends_with(letter)
        );
        kept_equals_fresh(&mut rt, page).unwrap();
    }
}

struct Fresh(Pictures);

fn assert_allowed(rt: &Runtime<App>, page: &str, case: &str, other: bool, changes: &Changes) {
    let parts = parts(rt);
    let may = allowed::may_build(page, case, other, parts.values().map(String::as_str));
    let extra: Vec<_> = changes
        .built
        .iter()
        .filter(|part| !may.contains(part.as_str()))
        .collect();
    assert!(
        extra.is_empty(),
        "{page}/{case} (another Fonso: {other}): built outside the allowed set: {extra:?}; may build {may:?}; wrote {:?}",
        changes.cells
    );
}

fn assert_fresh(pictures: &mut Pictures, rt: &mut Runtime<App>, page: &str, case: &str) {
    let kept = pictures.capture(rt);
    kept_equals_fresh(rt, page)
        .unwrap_or_else(|error| panic!("{page}/{case}: kept differs from fresh:\n{error}"));
    assert!(
        kept == pictures.capture(rt),
        "{page}/{case}: the kept picture differs from fresh"
    );
}

fn check_take_is_the_only_commit_request(page: &'static str, case: &str) {
    let (mut rt, _link) = inputs::live_page(page);
    let log = poll_log::capture(|| inputs::one_case(&mut rt, case, false));
    assert_fresh(&mut Pictures::new(), &mut rt, page, case);
    for (polls, term) in [
        (&log.window, "changed = Live::take"),
        (&log.app, "poll_window"),
    ] {
        assert_eq!(polls.changed, 1, "{page}/{case}");
        assert_eq!(
            polls
                .terms
                .iter()
                .filter(|(_, count)| **count > 0)
                .collect::<Vec<_>>(),
            vec![(&term, &1)],
            "{page}/{case}: unexpected poll terms"
        );
    }
}

#[test]
fn take_only_reader_quotas_stay_fresh() {
    check_take_is_the_only_commit_request("Usage", "quota read");
}

#[test]
fn take_only_reader_notices_stay_fresh() {
    check_take_is_the_only_commit_request("Focus", "notice");
}

#[test]
fn take_only_reader_link_count_stays_fresh() {
    check_take_is_the_only_commit_request("Focus", "link answer");
}

#[test]
fn take_only_reader_status_bar_stays_fresh() {
    check_take_is_the_only_commit_request("Focus", "module health read");
}

/// Regions whose boxes or pixels changed after an arrival. These must still
/// rebuild, even when other readers of the same cells also rebuild.
fn needed(page: &str, case: &str) -> Vec<&'static str> {
    let focus = matches!(page, "Focus" | busy_fleet::REARRANGED_FOCUS);
    let chat = match page {
        "Focus" => "Chat #4",
        busy_fleet::REARRANGED_FOCUS => "Chat #5",
        _ => "Chat #2",
    };
    let mut needed = match case {
        "fleet activity" => vec!["rail"],
        "fleet identity read" | "genome read" => vec!["rail"],
        "fleet need count" | "approval card" => vec!["rail", "title-bar"],
        "notice" => vec!["title-bar"],
        "device approvals read" => vec!["title-bar"],
        "link answer" | "module health read" | "transport dropped" | "transport restored" => {
            vec!["status"]
        }
        "stored transcript message"
            if focus || matches!(page, "Transcripts" | busy_fleet::EIGHT_CHATS) =>
        {
            vec![chat]
        }
        "paced word reveal" => vec![chat],
        _ => Vec::new(),
    };
    if focus
        && matches!(
            case,
            "fleet activity" | "fleet need count" | "approval card"
        )
    {
        needed.push("Fonso #1");
    }
    needed.extend(match (page, case) {
        ("Focus", "ask opens" | "approval card") => &["Asks #7"][..],
        (busy_fleet::REARRANGED_FOCUS, "ask opens" | "approval card") => &["Asks #8"],
        (busy_fleet::FOUR_BOARDS, "ask opens" | "approval card") => &["Asks #2"],
        ("Asks", "ask opens") => &["Asks #1"],
        ("Fleet", "ask opens") => &["Asks #1", "Fonsos #2"],
        ("Fleet", "approval card") => &["Fonsos #2"],
        ("Fleet", "fleet activity" | "board read") => &["Fonsos #2"],
        ("Fleet", "model step") => &["Fonsos #2"],
        ("Focus" | busy_fleet::REARRANGED_FOCUS, "board read") => &["Board #2"],
        (busy_fleet::FOUR_BOARDS, "board read") => &["Board #1"],
        ("Focus", "delegated work and timeline") => &["Timeline #8"],
        (busy_fleet::REARRANGED_FOCUS, "delegated work and timeline") => {
            &["Delegated work #10", "Timeline #3"]
        }
        ("Focus", "model step") => &["Cache #3"],
        ("Transcripts" | busy_fleet::EIGHT_CHATS, "model step") => &["Cache #1"],
        (busy_fleet::REARRANGED_FOCUS, "model step") => &["Cache #4"],
        ("Focus", "Magic Context breakdown") => &["Context breakdown #6"],
        (busy_fleet::REARRANGED_FOCUS, "Magic Context breakdown") => {
            &["Cache #4", "Context breakdown #7"]
        }
        ("Focus", "Magic Context meta" | "minute clock") => &["Context #5"],
        (busy_fleet::REARRANGED_FOCUS, "Magic Context meta" | "minute clock") => &["Context #6"],
        (busy_fleet::REARRANGED_FOCUS, "stored transcript message") => &["Step log #9"],
        ("Rooms", "shown room feed read") => &["Room #2"],
        ("Rooms", "room list read" | "room counts read") => &["Rooms #1"],
        ("Rooms", "shown room list event") => &["Rooms #1", "rail"],
        ("Rooms", "unshown room list event") => &["Rooms #1"],
        (
            "Usage",
            "quota read" | "quota read refused" | "quota read recovered" | "quota list emptied",
        ) => &["Usage #1"],
        ("Flows", "flows overview read") => &["Automations #1", "Automation #2"],
        ("Computers", "account computers read" | "computer inventory read") => &["Computers #1"],
        ("Permissions", "permission inventory read") => &["Permissions #2"],
        ("Computers", "device approvals read") => &["Device approvals #2"],
        ("Artifacts", "place artifact list read") => &["Artifacts #1", "Reader #2"],
        ("Artifacts", "reader content") => &["Reader #2"],
        ("Focus", "placement read") => &["Fonso #1"],
        _ => &[],
    });
    needed
}

impl Frames for Fresh {
    fn one_frame(
        &mut self,
        rt: &mut Runtime<App>,
        case: &str,
        page: &str,
        run: impl FnOnce(&mut Runtime<App>),
    ) {
        let changes = measure(rt, run);
        let equal = case.starts_with("same ") || case == "context watch refresh";
        if equal {
            assert!(
                changes
                    .cells
                    .iter()
                    .all(|cell| [ARRIVAL_CLOCK, WAKE_ALARM].contains(cell)),
                "{page}/{case}: unexpected cells written: {:?}",
                changes.cells
            );
        }
        let no_build = equal
            || (case.starts_with("quota ") && page != "Usage")
            || (matches!(page, "Fleet" | busy_fleet::FOUR_BOARDS)
                && matches!(
                    case,
                    "Magic Context breakdown" | "Magic Context meta" | "stored transcript message"
                ));
        let only = if no_build {
            Some(&[][..])
        } else if case == "notice" {
            Some(&["title-bar"][..])
        } else {
            None
        };
        if let Some(only) = only {
            assert_eq!(
                changes.built.iter().map(String::as_str).collect::<Vec<_>>(),
                only,
                "{page}/{case}"
            );
        }
        if case == "room event off the Rooms page" {
            assert!(
                changes.built.iter().all(|part| part == "rail"),
                "{page}/{case}: built {:?}",
                changes.built
            );
        }
        // Check the laid-out tree before the build count so a missing write
        // is reported as stale content rather than just a missing build.
        assert_fresh(&mut self.0, rt, page, case);
        assert_allowed(rt, page, case, false, &changes);
        if case == "minute clock" {
            let panes = changes
                .built
                .iter()
                .filter(|part| !CHROME.contains(&part.as_str()))
                .count();
            println!("MINUTE|{page}|{panes}");
        }
        for part in needed(page, case) {
            assert!(
                changes.built.contains(part),
                "{page}/{case}: {part} did not build (built {:?})",
                changes.built
            );
        }
    }

    fn another_frame(
        &mut self,
        rt: &mut Runtime<App>,
        case: &str,
        page: &str,
        run: impl FnOnce(&mut Runtime<App>),
    ) {
        let changes = measure(rt, run);
        assert_fresh(&mut self.0, rt, page, case);
        assert_allowed(rt, page, case, true, &changes);
    }

    fn off_page_frame(
        &mut self,
        rt: &mut Runtime<App>,
        case: &str,
        page: &str,
        run: impl FnOnce(&mut Runtime<App>),
    ) {
        run(rt);
        assert_fresh(&mut self.0, rt, page, case);
    }
}

#[test]
fn approval_arrival_and_withdrawal_resize_the_transcript_in_the_first_frame() {
    let page = "Transcripts";
    let (mut rt, _link) = inputs::live_page(page);
    let mut pictures = Pictures::new();
    let count = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .filter(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("chat-approval-"))
            })
            .count()
    };
    assert_eq!(count(&rt), 0);
    inputs::one_case(&mut rt, "approval card", false);
    assert!(count(&rt) > 0);
    assert_fresh(&mut pictures, &mut rt, page, "approval arrival");
    inputs::queue(&mut rt, |data| {
        data.apply_approval(alfonso_core::wire::consent::Update::All(Vec::new()))
    });
    assert_eq!(count(&rt), 0);
    assert_fresh(&mut pictures, &mut rt, page, "approval withdrawal");
}

/// Every arrival on every page, a test for each page: all pages in one test
/// kept one processor busy for minutes after every other test had ended.
macro_rules! on_each_page {
    ($($name:ident: $page:expr,)*) => {
        const TESTED: &[&str] = &[$($page),*];

        mod arrivals_kept_equals_fresh {
            use super::*;
            $(
                #[test]
                fn $name() {
                    inputs::matrix(&mut Fresh(Pictures::new()), $page);
                }
            )*
        }

        mod other_subject_arrivals_kept_equals_fresh {
            use super::*;
            $(
                #[test]
                fn $name() {
                    inputs::other_matrix(&mut Fresh(Pictures::new()), $page);
                }
            )*
        }
    };
}

on_each_page! {
    focus: "Focus",
    transcripts: "Transcripts",
    fleet: "Fleet",
    eight_chats: busy_fleet::EIGHT_CHATS,
    four_boards: busy_fleet::FOUR_BOARDS,
    rearranged_focus: busy_fleet::REARRANGED_FOCUS,
    rooms: "Rooms",
    usage: "Usage",
    flows: "Flows",
    computers: "Computers",
    permissions: "Permissions",
    artifacts: "Artifacts",
    analytics: "Analytics",
    settings: "Settings",
    asks: "Asks",
}

#[test]
fn every_page_has_its_arrival_tests() {
    assert_eq!(TESTED, PAGES);
}

/// Analytics draws the faces of the Fonsos it names and nothing else of them:
/// one that starts to work gets the face for it, and the steps, the board and
/// the delegated work that follow leave the page as it is.
#[test]
fn analytics_builds_for_a_named_fonso_only_when_its_face_changes() {
    let page = "Analytics";
    let (mut rt, _link) = inputs::live_page(page);
    let named = inputs::faces_in_analytics(&rt);
    let agent = named.first().expect("the page names Fonsos of the fleet");
    for (case, face) in [
        ("fleet activity", true),
        ("model step", false),
        ("board read", false),
        ("delegated work and timeline", false),
    ] {
        let change = inputs::case_about(&rt, case, agent);
        let changes = measure(&mut rt, |rt| inputs::queue(rt, change));
        assert!(changes.cells.contains("App::model"), "{case} says nothing");
        assert_eq!(changes.built.contains("Analytics #1"), face, "{case}");
        kept_equals_fresh(&mut rt, page).unwrap_or_else(|error| panic!("{case}: {error}"));
    }
}

/// Overview and Runs aren't built again for a Fonso they don't name, however
/// often that one's part of the model changes. Budgets lists the whole fleet.
#[test]
fn overview_and_runs_do_not_build_for_a_fonso_they_do_not_name() {
    use crate::shown::{Change, ShownBy};

    let scenes = crate::scene_table::picture_scenes();
    for name in ["analytics-live", "pane-analytics-runs"] {
        let (_, open) = scenes.iter().find(|(scene, _)| *scene == name).unwrap();
        let mut rt = crate::screen_tests::window_of((1440., 900.));
        rt.update(|s, _| open(s));
        super::settle(&mut rt, 6);
        let changes = measure(&mut rt, |rt| {
            rt.update(|s, _| {
                ShownBy::apply(&mut s.model, |_| {
                    Change::Keys(vec![Some("a Fonso with no face here".into())])
                });
            });
            rt.frame(0.);
        });
        assert!(changes.cells.contains("App::model"));
        let built = changes
            .built
            .iter()
            .find(|part| part.starts_with("Analytics"));
        assert_eq!(built, None, "{name}");
    }
}

#[test]
fn board_arrival_builds_its_board_and_keeps_it_fresh() {
    let page = busy_fleet::FOUR_BOARDS;
    let (mut rt, _link) = inputs::live_page(page);
    let changes = measure(&mut rt, |rt| inputs::one_case(rt, "board read", false));
    let built = changes.built.contains("Board #1");
    let fresh = kept_equals_fresh(&mut rt, page);
    assert!(
        built && fresh.is_ok(),
        "{page}/board read: Board #1 built: {built}; kept versus fresh: {fresh:?}"
    );
    assert_allowed(&rt, page, "board read", false, &changes);
}

#[test]
fn breakdown_arrival_notifies_the_session_it_applied_to() {
    let page = "Focus";
    let (mut rt, _link) = inputs::live_page(page);
    Fresh(Pictures::new()).one_frame(&mut rt, "Magic Context breakdown", page, |rt| {
        inputs::one_case(rt, "Magic Context breakdown", false);
    });
}

#[test]
fn an_off_page_transcript_does_not_build_a_chat() {
    let page = busy_fleet::EIGHT_CHATS;
    let (mut rt, _link) = inputs::live_page(page);
    Fresh(Pictures::new()).another_frame(&mut rt, "stored transcript message", page, |rt| {
        inputs::one_case(rt, "stored transcript message", true);
    });
}
use std::collections::{BTreeMap, BTreeSet};
