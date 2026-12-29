use alfonso_core::sign_ins::uses::{Listing, Section};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{TITLE, scenes};
use crate::holder::pane_key;
use crate::screen_tests::{click, labelled, offered, rect_of, window_of};
use crate::state::App;

tests_in! { sign_ins: mod add; }
tests_in! { sign_ins: mod add_key; }
tests_in! { sign_ins: mod add_personal; }
tests_in! { sign_ins: mod after_save; }
tests_in! { sign_ins: mod card_personal; }
tests_in! { sign_ins: mod commands; }
tests_in! { sign_ins: mod cost_calendar; }
tests_in! { sign_ins: mod cost_close; }
tests_in! { sign_ins: mod cost_demand; }
tests_in! { sign_ins: mod cost_dialog; }
tests_in! { sign_ins: mod cost_losses; }
tests_in! { sign_ins: mod cost_replies; }
tests_in! { sign_ins: mod cost_route; }
tests_in! { sign_ins: mod cost_save; }
tests_in! { sign_ins: mod cost_shared; }
tests_in! { sign_ins: mod cost_states; }
pub(super) mod cost_transport;
tests_in! { sign_ins: mod cost_withdrawn; }
tests_in! { sign_ins: mod gateway; }
tests_in! { sign_ins: mod github; }
tests_in! { sign_ins: mod losers; }
tests_in! { sign_ins: mod more_access; }
tests_in! { sign_ins: mod moving; }
tests_in! { sign_ins: mod names; }
tests_in! { sign_ins: mod note; }
tests_in! { sign_ins: mod other_computers; }
tests_in! { sign_ins: mod outside; }
tests_in! { sign_ins: mod rows; }
tests_in! { sign_ins: mod search; }
tests_in! { sign_ins: mod services; }
tests_in! { sign_ins: mod sessions; }
tests_in! { sign_ins: mod shared; }
tests_in! { sign_ins: mod shared_picker; }
tests_in! { sign_ins: mod suspended; }
tests_in! { sign_ins: mod this_computer_only; }
tests_in! { sign_ins: mod uncounted; }
tests_in! { sign_ins: mod versions; }
tests_in! { sign_ins: mod withdrawn; }

/// The key of the vault row `id`'s listing under `section` in pane `pane`.
fn row_key(pane: u64, section: Section, id: &str) -> String {
    super::row_key(pane, &Listing::new(section, id))
}

fn wait(rt: &mut Runtime<App>, reason: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "{reason}");
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn words(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn text(rt: &mut Runtime<App>, letter: &str) {
    key(rt, Key::Text(letter.into()));
}

/// Commits the view twenty times with nothing changed, a frame apart.
/// Rune builds a long list's rows beyond sight at most half a viewport more
/// on each side per commit, and a frame with nothing to commit builds none,
/// so a count taken where a list lands misses the rows that later changes of
/// state build. Twenty commits are more than Rune's largest reach, eight
/// viewports either side, takes to build.
pub(super) fn after_commits(rt: &mut Runtime<App>) {
    for _ in 0..20 {
        rt.update(|_, _| {});
        rt.frame(1. / 60.);
    }
}

/// Whether the element keyed `key` is drawn, at least in part, inside the
/// clips around it.
pub(super) fn in_sight(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key) && e.visible[3] > 0.)
}

fn mount_scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap()
        .1;
    rt.update(|s, _| show(s));
    rt
}

fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = mount_scene(name, size);
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt
}

#[test]
fn sign_ins_rail_and_command_open_the_same_place_after_computers() {
    let mut rt = window_of((1200., 900.));
    rt.update(|s, _| *s.windows.first_mut().rail_open = true);
    let entry = format!("place-{TITLE}");
    wait(&mut rt, "the rail entry mounted", |rt| {
        rect_of(rt, &entry).is_some()
    });
    let computers = rect_of(&rt, "place-Computers").unwrap();
    let sign_ins = rect_of(&rt, &entry).unwrap();
    let projects = rect_of(&rt, "place-Projects & Workspaces").unwrap();
    assert!(computers[1] < sign_ins[1] && sign_ins[1] < projects[1]);
    click(&mut rt, sign_ins);
    wait(&mut rt, "the rail opened the sign-ins place", |rt| {
        rt.state.view_of(crate::state::FIRST).template_name() == TITLE
    });
    assert!(
        !words(&rt, alfonso_core::sign_ins::words::EMPTY_LIST),
        "an unanswered read is not an empty vault"
    );
    click(&mut rt, computers);
    wait(&mut rt, "the Computers place opened", |rt| {
        rt.state.view_of(crate::state::FIRST).template_name() == "Computers"
    });
    key(&mut rt, Key::Command('k'));
    text(&mut rt, TITLE);
    wait(
        &mut rt,
        "the command list offered the sign-ins place",
        |rt| {
            rt.elements()
                .iter()
                .any(|e| e.role == "option" && e.label.as_deref() == Some("Go to Sign-ins & keys"))
        },
    );
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the command opened the sign-ins place", |rt| {
        rt.state.view_of(crate::state::FIRST).template_name() == TITLE
    });
}

#[test]
fn sign_ins_sample_scenes_show_their_rows_words_and_controls() {
    type Case<'a> = (&'a str, (f32, f32), &'a str, &'a [&'a str], &'a [&'a str]);
    let cases: &[Case<'_>] = &[
        (
            "01-rest",
            (1760., 1276.),
            "Max 20x",
            &["Turn back on", "Replace the key"],
            &["Sign out", "Remove…"],
        ),
        (
            "02-opened",
            (1760., 1436.),
            "Claude sign-in plugin for OpenCode",
            &["Change plan…", "Hold to take away", "Sign out", "Remove…"],
            &["Hold to remove"],
        ),
        (
            "03-needs",
            (1760., 1356.),
            "This sign-in stopped working. Nothing can use it until you sign in again.",
            &["Sign in again", "Remove…"],
            &["Hold to remove"],
        ),
        (
            "04-verify",
            (1760., 1356.),
            "Google wants you to confirm this account",
            &["Open Google’s page", "I’ve confirmed it"],
            &["Try it again"],
        ),
        (
            "05-ineligible",
            (1760., 1356.),
            "Google says this account can’t use Antigravity",
            &["Try it again"],
            &["Open Google’s page", "I’ve confirmed it"],
        ),
        (
            "06-copy",
            (1760., 1356.),
            "Not checked with that computer yet",
            &[],
            &["Remove…", "Set a plan…", "Sign out"],
        ),
        (
            "14-signout",
            (1760., 1404.),
            "Nothing can use it until you turn it back on.",
            &["Press again to sign out"],
            &["Sign out"],
        ),
        (
            "15-signedout",
            (1760., 1324.),
            "Signed out here. Nothing can use it until you turn it back on.",
            &["Turn back on"],
            &["Sign out"],
        ),
        (
            "16-remove",
            (1760., 1404.),
            "Nothing new can use it. Work that is running now can still use it until it ends.",
            &["Hold to remove", "Cancel"],
            &["Remove…"],
        ),
        (
            "17-plan",
            (1760., 1436.),
            "The vault found Max 20x. Set it yourself only if that is wrong.",
            &["Cancel"],
            &["Let the vault find it"],
        ),
        (
            "sign-ins-plan-withdrawn",
            (1760., 1436.),
            alfonso_core::sign_ins::plans::WITHDRAWN,
            &["Close"],
            &["Set this plan", "Pro", "Let the vault find it"],
        ),
        (
            "18-plan-none",
            (1760., 1324.),
            "No plans are listed for this provider",
            &["Close"],
            &["Set this plan"],
        ),
        (
            "19-unavailable",
            (1760., 1356.),
            "ck auth login",
            &[],
            &[
                "Add a sign-in or a key…",
                "Sign in again",
                "Replace the key",
                "Turn back on",
            ],
        ),
        (
            "20-empty",
            (1760., 612.),
            alfonso_core::sign_ins::words::EMPTY_LIST,
            &["Add a sign-in or a key…"],
            &["Sign in again"],
        ),
        (
            "21-narrow",
            (1120., 1644.),
            "Pro, set by you",
            &["Sign in again", "Remove…"],
            &["Hold to remove"],
        ),
    ];
    for &(name, size, line, present, absent) in cases {
        let mut rt = scene(name, size);
        wait(&mut rt, line, |rt| words(rt, line));
        for label in present {
            assert!(offered(&rt, label).is_some(), "{name}: {label} is missing");
        }
        for label in absent {
            assert!(
                offered(&rt, label).is_none(),
                "{name}: {label} should not be offered"
            );
        }
        assert_eq!(focused(&rt), Some(pane_key(1)), "{name} menu focus");
        // Inside a section the rows go by the names they show.
        let order = [
            (Section::AiModels, "chatgpt"),
            (Section::AiModels, "claude"),
            (Section::Search, "brave"),
            (Section::Communication, "gmail"),
        ];
        if name != "20-empty" {
            let positions = order.map(|(section, id)| {
                rect_of(&rt, &format!("{}-disclose", row_key(1, section, id))).expect(id)[1]
            });
            assert!(
                positions.windows(2).all(|pair| pair[0] < pair[1]),
                "{name}: row order changed"
            );
        }
        if name == "01-rest" {
            for logo in ["anthropic", "openai", "cloudflare-workers-ai"] {
                assert!(rect_of(&rt, &format!("sign-ins-logo-{logo}")).is_some());
            }
            assert!(words(&rt, "B"));
        }
        if matches!(name, "04-verify" | "05-ineligible") {
            assert!(
                words(&rt, "Today, 14:02"),
                "{name}: the condition's time is missing"
            );
        }
    }
}

#[test]
fn sign_ins_keys_open_rows_and_reach_controls_without_effects_in_a_look_only_window() {
    let mut rt = scene("02-opened", (900., 760.));
    rt.update(|s, _| {
        assert!(s.windows.first().gate.looks_only());
        s.panes.sign_ins.run_effect = Some(|_, _, _| panic!("a look-only window issued an effect"));
    });
    let row = || pane_key(1);
    let claude = Listing::new(Section::AiModels, "claude");
    let hold = super::detail::hold_key(1, &claude, None);
    let grant = super::detail::hold_key(1, &claude, Some("sample-grant"));
    for (id, letter) in [("sign-in-again", "s"), ("sign-out", "o")] {
        let control = format!("{}-{id}", row_key(1, Section::AiModels, "claude"));
        assert!(rect_of(&rt, &control).is_some());
        text(&mut rt, letter);
        assert!(rt.state.panes.sign_ins.vault.armed().is_none());
        assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    }
    for _ in 0..18 {
        if focused(&rt).as_deref() == Some(&grant) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert_eq!(
        focused(&rt).as_deref(),
        Some(grant.as_str()),
        "Tab reaches the take-away hold"
    );
    key(&mut rt, Key::Enter);
    assert!(rt.state.panes.sign_ins.vault.hold_timer().is_none());
    rt.update(|_, tx| tx.focus(row(), true));
    text(&mut rt, "p");
    wait(&mut rt, "the priced plans opened", |rt| {
        rect_of(rt, "sign-ins-plan-pro").is_some()
    });
    rt.update(|_, tx| tx.focus("sign-ins-plan-pro", true));
    wait(&mut rt, "the priced plan took keyboard focus", |rt| {
        focused(rt).as_deref() == Some("sign-ins-plan-pro")
    });
    key(&mut rt, Key::Enter);
    wait(&mut rt, "keyboard selection picked Pro", |rt| {
        rt.state.panes.sign_ins.tier.as_deref() == Some("pro")
    });
    rt.update(|_, tx| tx.focus("sign-ins-set-this-plan", true));
    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Escape);
    wait(
        &mut rt,
        "Escape closed the plan picker and returned focus",
        |rt| {
            rt.state.panes.sign_ins.vault.plan_picker_row().is_none() && focused(rt) == Some(row())
        },
    );
    text(&mut rt, "r");
    wait(&mut rt, "Remove moved focus to its hold button", |rt| {
        focused(rt).as_deref() == Some(&hold)
    });
    key(&mut rt, Key::Enter);
    assert!(rt.state.panes.sign_ins.vault.hold_timer().is_none());
    key(&mut rt, Key::Escape);
    wait(
        &mut rt,
        "Escape disarmed removal and returned to the inventory",
        |rt| !words(rt, "Hold to remove") && focused(rt) == Some(row()),
    );
    key(&mut rt, Key::Left);
    assert!(rt.state.panes.sign_ins.vault.opened_row().is_none());
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Up and Return opened ChatGPT", |rt| {
        rt.state.panes.sign_ins.vault.opened_row() == Some("chatgpt")
    });
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting
                && e.role == "button"
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Sign in again: ")))
            .count(),
        1
    );
}

#[test]
fn an_opened_row_reads_as_opened_without_the_wash_until_a_key_moves() {
    // A picture is drawn with no key pressed, the state after a click, so
    // the picked row's wash, which is the keyboard's cursor, isn't drawn.
    let mut rt = scene("02-opened", (1760., 1436.));
    let line = "Claude sign-in plugin for OpenCode";
    wait(&mut rt, line, |rt| words(rt, line));
    assert_eq!(
        washed(&rt),
        [] as [[f32; 4]; 0],
        "the opened row drew the wash"
    );

    key(&mut rt, Key::Down);
    let next = rect_of(
        &rt,
        &format!("{}-disclose", row_key(1, Section::AiModels, "copy")),
    )
    .unwrap();
    wait(&mut rt, "Down washed the row it picked", |rt| {
        washed(rt)
            .iter()
            .any(|[_, y, _, h]| *y <= next[1] && next[1] + next[3] <= y + h)
    });
    assert_eq!(washed(&rt).len(), 1, "one row carries the wash");
}

/// The rows drawn with the wash that marks the keyboard's cursor.
fn washed(rt: &Runtime<App>) -> Vec<[f32; 4]> {
    let wash = rt.state.palette.sheet_2;
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "listitem" && e.fill == wash)
        .map(|e| e.rect)
        .collect()
}

#[test]
fn sign_ins_builds_nearby_rows_and_reveals_the_last_without_mounting_the_rest() {
    let mut rt = scene("01-rest", (840., 620.));
    rt.update(|s, _| {
        s.panes.sign_ins.vault = scenes::inventory(
            (0..700)
                .map(|i| {
                    scenes::connector(
                        &format!("row-{i}"),
                        &format!("Sign-in {i:03}"),
                        "ai_models",
                        "ok",
                        None,
                        false,
                    )
                })
                .collect(),
            false,
        );
    });
    let rows = |rt: &Runtime<App>, sight: bool| {
        rt.elements()
            .into_iter()
            .filter(|element| {
                element.role == "listitem"
                    && element.path.contains("sign-ins-1-inventory")
                    && !element.exiting
                    && (!sight || element.visible[3] > 0.)
            })
            .count()
    };
    let mounted = |rt: &Runtime<App>| rows(rt, false);
    let first = format!("{}-disclose", row_key(1, Section::AiModels, "row-0"));
    let last = format!("{}-disclose", row_key(1, Section::AiModels, "row-699"));
    wait(&mut rt, "the top of the virtual inventory mounted", |rt| {
        words(rt, "Sign-in 000")
    });
    assert!(mounted(&rt) < 40);
    assert!(!words(&rt, "Sign-in 699"));
    after_commits(&mut rt);
    assert!(in_sight(&rt, &first), "the first row left sight at rest");
    assert!(
        mounted(&rt) < 40,
        "at rest at the top the inventory kept {} rows built",
        mounted(&rt)
    );
    let full = rows(&rt, true);
    assert!(
        full > 0,
        "the viewport must contain visible rows before scrolling"
    );
    key(&mut rt, Key::End);
    wait(
        &mut rt,
        "End revealed the formerly unmounted last row",
        |rt| in_sight(rt, &last),
    );
    assert!(mounted(&rt) < 40);
    after_commits(&mut rt);
    assert!(in_sight(&rt, &last), "the last row left sight at rest");
    assert!(
        mounted(&rt) < 40,
        "at rest at the end the inventory kept {} rows built",
        mounted(&rt)
    );
    key(&mut rt, Key::Home);
    wait(
        &mut rt,
        "Home brought the first row back into sight",
        |rt| in_sight(rt, &first),
    );
    after_commits(&mut rt);
    assert!(
        mounted(&rt) < 40,
        "at rest after Home the inventory kept {} rows built",
        mounted(&rt)
    );
    let [x, y, w, h] = rect_of(&rt, &first).unwrap();
    for _ in 0..20 {
        rt.wheel(x + w / 2., y + h / 2., -120.);
        rt.frame(1. / 60.);
    }
    wait(&mut rt, "the wheel took the first row out of sight", |rt| {
        !in_sight(rt, &first)
    });
    after_commits(&mut rt);
    assert!(
        rows(&rt, true) >= full,
        "the wheel left blank space: {} rows in sight, {full} at the top",
        rows(&rt, true)
    );
    assert!(
        mounted(&rt) < 40,
        "at rest after the wheel the inventory kept {} rows built",
        mounted(&rt)
    );
}

#[test]
fn sign_ins_long_plan_leaves_the_row_name_visible() {
    let mut rt = scene("sign-ins-long-labels", (640., 900.));
    let key = row_key(1, Section::AiModels, "claude");
    let name = format!("{key}-name");
    let plan = format!("{key}-plan-summary");
    wait(&mut rt, "the long labels mounted", |rt| {
        rect_of(rt, &name).is_some() && rect_of(rt, &plan).is_some()
    });
    let name = rect_of(&rt, &name).unwrap();
    let plan = rect_of(&rt, &plan).unwrap();
    assert!(
        name[2] >= 70. && plan[0] >= name[0] + name[2],
        "the long plan must not cover the sign-in name: name {name:?}, plan {plan:?}"
    );
}

/// The place keeps its route while any window shows it: the frames of a
/// window on another page, alternating with those of the window showing the
/// place, neither shut the route nor close the add picker.
#[test]
fn the_route_stays_open_while_any_window_shows_the_place() {
    let (mut rt, b) = crate::screen_tests::window_draws::two_windows();
    rt.update(|s, tx| s.open_view_keyed(TITLE, tx));
    crate::screen_tests::settle(&mut rt, 2);
    assert_ne!(
        rt.state.view_of(Some(b.as_str())).template_name(),
        TITLE,
        "B shows another page"
    );
    rt.update(|s, _| {
        super::route::open_for_test(s);
        s.panes.sign_ins.add = Some(super::add::Picker::default());
    });
    for _ in 0..3 {
        crate::screen_tests::settle(&mut rt, 1);
        rt.with_window(&b, |window| crate::screen_tests::settle(window, 1))
            .expect("the second window is open");
    }
    assert!(
        super::route::is_open(&rt.state),
        "B's frames shut the route"
    );
    assert!(
        rt.state.panes.sign_ins.add.is_some(),
        "B's frames closed the add picker"
    );
}

/// The list of sign-ins and keys ends with its last row: no note under it
/// claims where they are kept, which the vault's sync can make untrue.
#[test]
fn sign_ins_list_ends_without_a_closing_note() {
    let mut rt = scene("01-rest", (1760., 1276.));
    wait(&mut rt, "the rows are drawn", |rt| words(rt, "Max 20x"));
    assert!(
        !rt.elements().iter().any(|e| !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.contains("never holds a token"))),
        "no note closes the list"
    );
}

/// Remove…, by its key, on a row whose details end at the window's lower
/// edge: what it asks comes into sight as a whole.
#[test]
fn sign_ins_removal_question_comes_into_sight_as_a_whole() {
    let mut rt = scene("01-rest", (900., 560.));
    let at = Listing::new(Section::AiModels, "row-20");
    let opens = at.clone();
    rt.update(move |s, tx| {
        s.panes.sign_ins.vault = scenes::inventory(
            (0..40)
                .map(|i| {
                    let (id, name) = (format!("row-{i}"), format!("Sign-in {i:03}"));
                    scenes::connector(&id, &name, "ai_models", "ok", None, false)
                })
                .collect(),
            false,
        );
        super::actions::pick_row(s, 1, &opens, tx);
    });
    after_commits(&mut rt);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return opened the row", |rt| {
        rt.state.panes.sign_ins.vault.opened_row() == Some("row-20")
    });
    let row = super::row_key(1, &at);
    rt.update(move |_, tx| {
        tx.scroll_into_view_in(super::viewport_key(1), format!("{row}-disclose"))
    });
    after_commits(&mut rt);
    text(&mut rt, "r");
    let asks = super::detail::QUESTION_KEY;
    wait(&mut rt, "Remove asks its question", |rt| {
        rect_of(rt, asks).is_some()
    });
    after_commits(&mut rt);
    let page = rect_of(&rt, &super::viewport_key(1)).unwrap();
    let question = rect_of(&rt, asks).unwrap();
    assert!(
        question[1] >= page[1] && question[1] + question[3] <= page[1] + page[3],
        "{question:?} in {page:?}"
    );
}
