//! A plugin's permissions and action changes in the review over a window,
//! from Service Connections' published examples set into a recorded plugin
//! review. Permission groups come first, then any change to Fonso access,
//! then the service and its sign-in. Unchecked changes show a warning and
//! send nothing. All 34 Slack permissions must be reachable by keyboard
//! and by scrolling. Only an existing sign-in whose update adds a permission
//! needs a reminder to allow the extra access.

use alfonso_core::panes::catalog::review::present;
use alfonso_core::wire::Op;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::super::review_scenes::permissions::{
    self as samples, ACTION_REMOVED, ACTION_ROWS, ACTION_ROWS_KEPT, CONNECTOR_ADDED,
    CONNECTOR_DROPPED, DROPPED, FIRST_INSTALL, NARROWED, SLACK, WIDENED,
};
use crate::screen_tests::{rect_of, settle, window_of};
use crate::state::App;

/// A window `size` points wide and high showing the review `scene` opens.
pub(super) fn showing_at(size: (f32, f32), scene: impl FnOnce(&mut App) + 'static) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| scene(s));
    settle(&mut rt, 3);
    rt
}

fn live(e: &ElementInfo) -> bool {
    !e.exiting && e.opacity > 0.05 && e.rect[2] > 0. && e.rect[3] > 0.
}

/// Every line of words the dialog draws now.
pub(super) fn words(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| live(e) && e.path.contains(crate::dialog::SURFACE))
        .filter_map(|e| e.text)
        .collect()
}

fn top(rt: &Runtime<App>, key: &str) -> f32 {
    rect_of(rt, key).unwrap_or_else(|| panic!("{key} isn't drawn"))[1]
}

#[test]
fn plugin_change_labels_share_the_baseline_of_their_titles() {
    for size in [(1280., 800.), (980., 640.)] {
        let rt = showing_at(size, |s| samples::show(s, WIDENED));
        let elements = rt.elements();
        let mut labels = Vec::new();
        for row in elements
            .iter()
            .filter(|e| live(e) && e.test_id.as_deref() == Some("review-row"))
        {
            let below = |e: &&ElementInfo| live(e) && e.path.starts_with(&row.path);
            let Some(label) = elements
                .iter()
                .filter(below)
                .find(|e| matches!(e.text.as_deref(), Some("New" | "Kept")))
            else {
                continue;
            };
            let value = elements
                .iter()
                .filter(below)
                .find(|e| e.test_id.as_deref() == Some("review-value"))
                .unwrap();
            let name = elements
                .iter()
                .find(|e| live(e) && e.path.starts_with(&value.path) && e.text.is_some())
                .unwrap();
            let baseline = crate::screen_tests::baseline;
            assert!(
                (baseline(label) - baseline(name)).abs() < 0.6,
                "{size:?}: {:?} at {:?}, {:?} at {:?}",
                label.text,
                label.rect,
                name.text,
                name.rect
            );
            labels.push(label.text.as_deref().unwrap());
        }
        assert_eq!(labels, ["New", "Kept", "Kept"]);
    }
}

/// What each reference state draws: its published example, the caption over
/// its first group, the caption over its card, and whether it shows a line
/// on Fonso access and rows to connect.
const STATES: [(&str, &str, &str, &str, bool, bool); 8] = [
    (
        "first-install",
        FIRST_INSTALL,
        present::REQUESTED_ACCESS,
        present::SERVICE_CONNECTION,
        false,
        true,
    ),
    (
        "widened",
        WIDENED,
        present::ACCESS_CHANGES,
        present::SERVICE_CONNECTION,
        true,
        true,
    ),
    (
        "narrowed",
        NARROWED,
        present::ACCESS_CHANGES,
        present::SERVICE_CONNECTION,
        true,
        true,
    ),
    (
        "dropped",
        DROPPED,
        present::ACCESS_CHANGES,
        present::SERVICE_CONNECTION,
        true,
        true,
    ),
    (
        "connector-dropped",
        CONNECTOR_DROPPED,
        present::ACCESS_CHANGES,
        present::REMOVED_CONNECTION,
        true,
        false,
    ),
    (
        "action-removed",
        ACTION_REMOVED,
        present::ACTION_CHANGES,
        present::SERVICE_CONNECTION,
        true,
        false,
    ),
    (
        "update-action-rows",
        ACTION_ROWS,
        present::ACTION_CHANGES,
        present::SERVICE_CONNECTION,
        true,
        false,
    ),
    (
        "update-action-rows-keeps-access",
        ACTION_ROWS_KEPT,
        present::ACTION_CHANGES,
        present::SERVICE_CONNECTION,
        true,
        false,
    ),
];

/// The plugin a published example is of, as the review's keys name it.
fn plugin_key(sample: &str) -> String {
    let fact = samples::fact(sample);
    format!(
        "{}@{}",
        fact["package"].as_str().unwrap(),
        fact["version"].as_str().unwrap()
    )
}

/// Each reference state draws its permissions or actions, then its line on
/// Fonso access, then its card under its own caption, then what it needs
/// connected; the module's caption isn't repeated over it, and a removed
/// connection isn't called no connection. Complete permissions and action
/// changes stand ready. An update's heading names both versions and the
/// publisher, and nothing under it says the version it moves from again,
/// the publisher again, or a summary that only names its service.
#[test]
fn each_complete_permission_state_draws_in_order_and_can_be_approved() {
    for (state, sample, first, caption, fonso, connect) in STATES {
        let rt = showing_at((1280., 800.), move |s| samples::show(s, sample));
        let (review, blockers, ready, point) = super::read(&rt);
        assert!(review, "{state}: no review: {point}");
        assert!(
            ready && blockers.is_empty(),
            "{state}: {blockers:?} {point}"
        );
        let shown = words(&rt);
        let fact = samples::fact(sample);
        let version = fact["version"].as_str().unwrap();
        let heading = match fact["update"]["from_version"].as_str() {
            Some(from) => format!("{from} \u{2192} {version}"),
            None => format!("Version {version}"),
        };
        for line in [first.to_uppercase(), caption.to_uppercase(), heading] {
            assert!(shown.contains(&line), "{state}: no {line:?} in {shown:?}");
        }
        let unchecked = alfonso_core::panes::catalog::review::ACCESS_UNCHECKED;
        assert_eq!(
            shown.iter().filter(|line| *line == unchecked).count(),
            0,
            "{state}: {shown:?}"
        );
        for absent in ["PLUGINS (SERVICE CONNECTIONS)", present::NO_CONNECTION] {
            assert!(
                !shown.iter().any(|line| line == absent),
                "{state}: {absent:?} drawn"
            );
        }
        assert!(
            !shown
                .iter()
                .any(|line| line.starts_with("Updates version")
                    || line.ends_with("service connection")),
            "{state}: {shown:?}"
        );
        let key = plugin_key(sample);
        let service = format!("catalog-review-plugin-{key}");
        let elements = rt.elements();
        let panel = elements
            .iter()
            .find(|e| live(e) && e.key.as_deref() == Some(&service))
            .unwrap();
        // The heading names the reviewed plugin's publisher; its own card
        // doesn't say it again.
        let publishers: Vec<_> = elements
            .iter()
            .filter(|e| {
                live(e)
                    && e.path.starts_with(&format!("{}/", panel.path))
                    && e.text
                        .as_deref()
                        .is_some_and(|text| text.starts_with("Publisher:"))
            })
            .collect();
        assert!(
            publishers.is_empty(),
            "{state}: the card names the publisher the heading names"
        );
        assert!(shown.iter().any(|line| line == "CortexKit"), "{state}");
        let mut order = vec![top(&rt, &format!("catalog-review-access-{key}-0"))];
        if fonso {
            order.push(top(&rt, &format!("catalog-review-fonso-access-{key}")));
        }
        order.push(top(&rt, &format!("catalog-review-plugin-{key}")));
        if connect {
            order.push(top(&rt, "connect-section"));
        }
        for (text, expected) in [
            ("Google Workspace", connect || sample == CONNECTOR_DROPPED),
            ("Connected", connect && sample != FIRST_INSTALL),
            ("Sign in\u{2026}", sample == FIRST_INSTALL),
            (STILL, sample == WIDENED),
        ] {
            assert_eq!(
                shown.iter().any(|line| line == text),
                expected,
                "{state}: {text:?} in {shown:?}"
            );
        }
        assert!(
            order.windows(2).all(|pair| pair[0] < pair[1]),
            "{state}: drawn out of order: {order:?}"
        );
    }
}

/// Long reviews of no plugin at the narrowest size: whichever recorded one
/// runs past the dialog's height brings its last control into sight both
/// by Tab and by scrolling, now that the review's body scrolls.
#[test]
fn a_long_review_reaches_its_last_control_by_keys_and_by_scrolling() {
    use super::Look;
    let looks = [
        Look::Persona,
        Look::Update,
        Look::InstallWithPicks,
        Look::UpdateWithPicks,
        Look::Ready,
    ];
    let mut long = Vec::new();
    for look in looks {
        let open = move || {
            showing_at((980., 640.), move |s| {
                super::super::review_scenes::recorded(s, look)
            })
        };
        let mut rt = open();
        let Some(last) = last_control(&rt) else {
            continue;
        };
        if in_sight(&rt, &last) {
            continue;
        }
        long.push(format!("{look:?}"));
        rt.update(|_, tx| crate::ui::focus(tx, crate::dialog::SURFACE));
        settle(&mut rt, 2);
        for _ in 0..40 {
            if focused_path(&rt).as_deref() == Some(last.as_str()) {
                break;
            }
            super::super::tests::key(&mut rt, Key::Tab);
            settle(&mut rt, 2);
        }
        assert_eq!(
            focused_path(&rt).as_deref(),
            Some(last.as_str()),
            "{look:?}: Tab never reached the last control"
        );
        assert!(in_sight(&rt, &last), "{look:?}: focused out of sight");

        let mut rt = open();
        let content = rect_of(&rt, "dialog-content").expect("the dialog's body");
        for _ in 0..80 {
            if in_sight(&rt, &last) {
                break;
            }
            rt.wheel(content[0] + 40., content[1] + 40., -120.);
            settle(&mut rt, 2);
        }
        assert!(
            in_sight(&rt, &last),
            "{look:?}: scrolling never reached the last control"
        );
    }
    println!("long reviews checked: {long:?}");
    assert!(!long.is_empty(), "no recorded review runs past the dialog");
}

/// Where the last control inside the review's body is, by its path: the
/// one Tab reaches last before the foot.
fn last_control(rt: &Runtime<App>) -> Option<String> {
    let elements = rt.elements();
    let body = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("dialog-content"))?;
    let inside = format!("{}/", body.path);
    elements
        .iter()
        .rfind(|e| live(e) && e.focusable && e.path.starts_with(&inside))
        .map(|e| e.path.clone())
}

/// Whether the element at `path` stands wholly inside the review's body.
fn in_sight(rt: &Runtime<App>, path: &str) -> bool {
    let Some(content) = rect_of(rt, "dialog-content") else {
        return false;
    };
    rt.elements().into_iter().any(|e| {
        live(&e)
            && e.path == path
            && e.rect[1] >= content[1] - 0.5
            && e.rect[1] + e.rect[3] <= content[1] + content[3] + 0.5
    })
}

fn focused_path(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .map(|e| e.path)
}

/// Every permission of Slack's long list reads in full at the narrowest
/// size: each is drawn by its label, with its scope in what a screen reader
/// says, and none is cut. The last comes
/// into sight by scrolling, and by keys from the list's one Tab stop, whose
/// Home brings back the first; Tab and Shift-Tab leave it for the dialog's
/// controls and back, Escape still closes the dialog, and nothing is sent.
#[test]
fn slack_shows_every_permission_whole_by_keys_and_by_scrolling() {
    let scopes: Vec<Value> = samples::fact(SLACK)["connector"]["scopes"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(scopes.len(), 34);
    let label = |at: usize| scopes[at]["label"].as_str().unwrap().to_owned();
    let (first, last) = (label(0), label(scopes.len() - 1));
    let open = || showing_at((980., 640.), |s| samples::show(s, SLACK));
    let mut rt = open();
    let shown = words(&rt);
    let spoken: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(live)
        .filter_map(|e| Some(e.label?.to_string()))
        .collect();
    for scope in &scopes {
        let [label, exact] = ["label", "scope"].map(|part| scope[part].as_str().unwrap());
        assert!(shown.iter().any(|one| one == label), "no {label:?}");
        let both = format!("{label}, {exact}");
        assert!(spoken.contains(&both), "nothing says {both:?}");
    }
    for e in rt
        .elements()
        .into_iter()
        .filter(|e| live(e) && e.text.is_some() && e.path.contains(crate::dialog::SURFACE))
    {
        if let Some([w, _]) = e.text_size {
            let room = e.rect[2] - e.inset[0] - e.inset[2];
            assert!(
                e.truncate || e.wrap || w <= room + 1.,
                "{:?} is {w} wide in {room}",
                e.text
            );
        }
    }
    let in_sight = |rt: &Runtime<App>, words: &str| {
        rt.elements().into_iter().any(|e| {
            live(&e) && e.text.as_deref() == Some(words) && e.visible[3] >= e.rect[3] - 0.5
        })
    };
    let focused = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| e.focused && !e.exiting)
            .and_then(|e| e.key)
    };
    let press = |rt: &mut Runtime<App>, key: Key, shift: bool| {
        rt.key(KeyEvent {
            key,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        });
        settle(rt, 2);
    };
    assert!(in_sight(&rt, &first) && !in_sight(&rt, &last));

    let sent = super::recording(&mut rt);
    // From the dialog itself, as it opens, Tab reaches the list.
    rt.update(|_, tx| crate::ui::focus(tx, crate::dialog::SURFACE));
    settle(&mut rt, 2);
    let list = format!("catalog-review-access-{}-0", plugin_key(SLACK));
    for _ in 0..8 {
        if focused(&rt).as_deref() == Some(list.as_str()) {
            break;
        }
        press(&mut rt, Key::Tab, false);
    }
    assert_eq!(focused(&rt).as_deref(), Some(list.as_str()));
    for _ in 0..40 {
        if in_sight(&rt, &last) {
            break;
        }
        press(&mut rt, Key::PageDown, false);
    }
    assert!(in_sight(&rt, &last), "Page Down never reached the last one");
    press(&mut rt, Key::Home, false);
    assert!(
        in_sight(&rt, &first),
        "Home didn't bring back the first one"
    );
    press(&mut rt, Key::End, false);
    assert!(in_sight(&rt, &last), "End didn't reach the last one");
    press(&mut rt, Key::Up, false);
    press(&mut rt, Key::Down, false);
    assert!(in_sight(&rt, &last));
    assert_eq!(focused(&rt).as_deref(), Some(list.as_str()));

    press(&mut rt, Key::Tab, false);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(super::super::review::CANCEL),
        "Tab left the list for another place"
    );
    press(&mut rt, Key::Tab, true);
    assert_eq!(focused(&rt).as_deref(), Some(list.as_str()));
    press(&mut rt, Key::Escape, false);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "Escape on the list didn't close the review"
    );
    let sent = sent.lock().unwrap();
    assert!(sent.is_empty(), "the keys asked for {sent:?}");

    let mut rt = open();
    let content = rect_of(&rt, "dialog-content").expect("the dialog's body");
    for _ in 0..80 {
        if in_sight(&rt, &last) {
            break;
        }
        rt.wheel(content[0] + 40., content[1] + 40., -120.);
        settle(&mut rt, 2);
    }
    assert!(
        in_sight(&rt, &last),
        "scrolling never reached the last permission"
    );
}

/// Even the smallest window must show the Google sign-in row before the
/// person scrolls, including its note on newly requested permissions.
#[test]
fn the_sign_in_row_and_its_status_are_visible_together() {
    for (state, sample, end) in [
        ("widened", WIDENED, STILL),
        ("narrowed", NARROWED, "Connected"),
        ("dropped", DROPPED, "Connected"),
        ("first install", FIRST_INSTALL, "Sign in…"),
    ] {
        let rt = showing_at((980., 640.), move |s| samples::show(s, sample));
        let elements = rt.elements();
        for label in ["Google Workspace", end] {
            let rows: Vec<_> = elements
                .iter()
                .filter(|e| {
                    live(e)
                        && e.path.contains(crate::dialog::SURFACE)
                        && e.text.as_deref() == Some(label)
                })
                .collect();
            let [row] = rows.as_slice() else {
                panic!("{state}: expected one {label}")
            };
            let [_, _, w, h] = row.visible;
            assert!(
                h >= row.rect[3] - 0.5 && w >= row.rect[2] - 0.5,
                "{state}: {label} visible {:?}, total {:?}",
                row.visible,
                row.rect
            );
            let [tw, _] = row.text_size.expect("measured text");
            assert!(tw <= w + 1., "{state}: {label} needs {tw}, has {w}");
        }
        let rows = elements
            .iter()
            .find(|e| live(e) && e.key.as_deref() == Some("connect-rows"))
            .unwrap();
        assert!(
            rows.visible[3] >= rows.rect[3] - 0.5,
            "{state}: connection row is clipped"
        );
    }
}

/// A claim that Fonsos keep access despite a wider grant contradicts the
/// permission rows. The lists still have to be readable in this state.
fn contradictory(s: &mut App) {
    let mut fact = samples::fact(WIDENED);
    fact["update"]["keeps_access"] = json!(true);
    samples::show_fact(s, fact);
    crate::panes::sign_ins::connect_samples::workspace_row(s, true);
}

#[test]
fn the_warning_moves_only_when_the_whole_line_fits_beside_the_buttons() {
    let caution = alfonso_core::panes::catalog::review::ACCESS_UNCHECKED;
    for (width, height, beside) in [
        (980., 640., true),
        (1280., 800., false),
        (1728., 1080., false),
    ] {
        let rt = showing_at((width, height), contradictory);
        let elements = rt.elements();
        let found: Vec<_> = elements
            .iter()
            .filter(|e| live(e) && e.text.as_deref() == Some(caution))
            .collect();
        let [warning] = found.as_slice() else {
            panic!("expected one access warning at {width}");
        };
        assert_eq!(
            warning.path.contains(crate::dialog::FOOT),
            beside,
            "{width}"
        );
        assert!(warning.visible[3] >= warning.rect[3] - 0.5);
        assert!(elements.iter().any(|e| live(e)
            && e.text.as_deref() == Some("Google Workspace")
            && e.visible[3] >= e.rect[3] - 0.5));
    }
    let mut foot = crate::dialog::Foot::new([]);
    assert!(foot.fits_note(680., caution));
    assert!(!foot.fits_note(680., &caution.repeat(6)));
    assert!(!foot.fits_note(100., caution));
    foot.note = Some("Waiting for a reply".into());
    assert!(!foot.fits_note(680., caution));
}

/// A checked server address, sign-in, connection or action change is
/// actionable, and its words are drawn. A review with unchecked access must not send an approval
/// from either the button or the keyboard.
#[test]
fn full_installer_replies_show_the_permission_list_without_enabling_unchecked_changes() {
    macro_rules! case {
        ($name:literal) => {
            (
                $name,
                include_str!(concat!(
                    "../../../../fixtures/catalog-review-v2/plugin-",
                    $name,
                    ".json"
                )),
            )
        };
    }
    for (name, file) in [
        case!("install-scopes-google"),
        case!("install-slack"),
        case!("update-connector-dropped"),
        case!("update-action-rows"),
        case!("update-action-rows-keeps-access"),
        case!("update-keeps-access"),
        case!("update-sign-in-added"),
        case!("update-sign-in-changed"),
        case!("update-tools-changed"),
        case!("update-url"),
    ] {
        let rows: Vec<Value> = serde_json::from_str(file).unwrap();
        let body: Value = serde_json::from_str(rows[0]["reply_bytes"].as_str().unwrap()).unwrap();
        let fact = &body["result"]["sections"][0]["facts"][0];
        for size in super::super::review_scenes::SIZES {
            let mut rt = showing_at(size, move |s| {
                super::super::review_scenes::reading(
                    s,
                    file,
                    &format!("phone-plugin-{name}-prepare"),
                );
                if name == "install-scopes-google" {
                    crate::panes::sign_ins::connect_samples::workspace_row(s, false);
                }
            });
            let (review, blockers, ready, point) = super::read(&rt);
            assert!(review, "{name}: {point}");
            let sent = super::recording(&mut rt);
            let lines = words(&rt);
            // What each update the review can approve draws of its change.
            let checked: Option<&[&str]> = match name {
                "update-url" => Some(&[]),
                "update-sign-in-added" => Some(&[present::NEW_SIGN_IN, "linear"]),
                "update-sign-in-changed" => {
                    Some(&[present::SIGN_IN_BEFORE, "linear", present::SIGN_IN_AFTER])
                }
                "update-action-rows" => Some(&[
                    "Removed",
                    "Read an issue",
                    "Changed",
                    "Send issue searches",
                    "New",
                    "Send mail",
                ]),
                "update-action-rows-keeps-access" => Some(&["Removed", "Read an issue"]),
                "update-keeps-access" => Some(&["Removed", "update_issue_status"]),
                _ => None,
            };
            if let Some(expected) = checked {
                assert!(ready && blockers.is_empty(), "{name}: {blockers:?} {point}");
                for line in expected {
                    assert!(
                        lines.iter().any(|text| text == line),
                        "{name} {size:?}: no {line:?} in {lines:?}"
                    );
                }
                continue;
            }
            if name.starts_with("install-") {
                let expected = fact["connector"]["scopes"].as_array().unwrap();
                assert_eq!(expected.len(), if name == "install-slack" { 34 } else { 2 });
                for permission in expected {
                    let named = permission["label"]
                        .as_str()
                        .or_else(|| permission["scope"].as_str())
                        .unwrap();
                    assert!(
                        lines.iter().any(|text| text == named),
                        "{name} {size:?} missing {named}"
                    );
                }
            }
            if name == "update-connector-dropped" {
                assert!(lines.iter().any(|line| line == present::FONSOS_LOSE_ACCESS));
                assert!(rect_of(&rt, "connect-section").is_none());
            }
            let control = rt
                .elements()
                .into_iter()
                .find(|e| live(e) && e.key.as_deref() == Some(super::super::review::INSTALL))
                .unwrap();
            let supported = name != "update-tools-changed";
            assert_eq!(ready, supported, "{name}: {blockers:?} {point}");
            assert_eq!(control.disabled, !supported, "{name}");
            assert_eq!(
                blockers.iter().any(|b| b.starts_with("AccessUnchecked")),
                !supported
            );
            rt.frame(1.);
            crate::gate::take_authorized();
            crate::screen_tests::click(&mut rt, control.rect);
            if !supported {
                super::super::tests::key(&mut rt, Key::Enter);
            }
            settle(&mut rt, 3);
            let requests = sent.lock().unwrap();
            if supported {
                let [(Op::CatalogReviewApply, params)] = requests.as_slice() else {
                    panic!("{name}: {requests:?}")
                };
                assert_eq!(params["review_digest"], body["result"]["review_digest"]);
                assert_eq!(params["review_id"], body["result"]["review_id"]);
            } else {
                assert!(
                    requests.is_empty(),
                    "{name}: dispatched despite a blocked review"
                );
            }
            assert_eq!(crate::gate::take_authorized().len(), usize::from(supported));
        }
    }
}

#[test]
fn a_change_outside_the_visible_tool_state_needs_a_known_reason_before_update() {
    let button = super::super::review::INSTALL;
    for reason in [None, Some("unfamiliar"), Some("inputs")] {
        let mut rt = showing_at((980., 640.), move |s| {
            let mut fact = samples::fact(ACTION_ROWS);
            let side =
                json!({"title":"Find messages", "risk":"read", "ask_first":false, "targets":[]});
            let mut row =
                json!({"label":"search_messages", "change":"changed", "before":side, "after":side});
            if let Some(reason) = reason {
                row["also_changed"] = json!([reason]);
            }
            fact["update"]["rows"] = json!([row]);
            samples::show_fact(s, fact);
        });
        let sent = super::recording(&mut rt);
        let control = rt
            .elements()
            .into_iter()
            .find(|e| live(e) && e.key.as_deref() == Some(button))
            .expect("Update is drawn");
        let ready = reason == Some("inputs");
        assert_eq!(!control.disabled, ready, "{reason:?}");
        if ready {
            let spoken = "Changed: Find messages, search_messages, Only reads · Doesn\u{2019}t ask first, Input requirements changed.";
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| live(e) && e.label.as_deref() == Some(spoken))
            );
            assert!(
                words(&rt)
                    .iter()
                    .any(|line| line == "Input requirements changed.")
            );
        }
        rt.frame(1.);
        crate::gate::take_authorized();
        crate::screen_tests::click(&mut rt, control.rect);
        if !ready {
            super::super::tests::key(&mut rt, Key::Enter);
        }
        settle(&mut rt, 3);
        let requests = sent.lock().unwrap();
        if ready {
            assert_eq!(
                requests
                    .iter()
                    .filter(|(op, _)| *op == Op::CatalogReviewApply)
                    .count(),
                1
            );
        } else {
            assert!(requests.is_empty(), "{reason:?}: {requests:?}");
        }
        assert_eq!(crate::gate::take_authorized().len(), usize::from(ready));
    }
}

#[test]
fn a_contradictory_permission_review_sends_nothing_and_its_install_takes_no_press() {
    let mut rt = showing_at((1280., 800.), |s| {
        let mut fact = samples::fact(WIDENED);
        fact["update"]["keeps_access"] = json!(true);
        samples::show_fact(s, fact)
    });
    let sent = super::recording(&mut rt);
    rt.update(|s, _| {
        let _ = crate::panes::sign_ins::connect_describes_for_test(s);
    });
    settle(&mut rt, 3);
    let install = rt
        .elements()
        .into_iter()
        .find(|e| live(e) && e.key.as_deref() == Some(super::super::review::INSTALL))
        .expect("Install is drawn");
    assert!(install.disabled, "Install takes presses");
    crate::screen_tests::click(&mut rt, install.rect);
    super::super::tests::key(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    let sent = sent.lock().unwrap();
    assert!(sent.is_empty(), "the review asked for {sent:?}");
    let mut described = Vec::new();
    rt.update(|s, _| described = crate::panes::sign_ins::connect_describes_for_test(s));
    assert_eq!(
        described.len(),
        1,
        "expected one read of the plugin's sign-in"
    );
    let body: Value = serde_json::from_slice(&described[0].request.2).unwrap();
    assert_eq!(
        body,
        json!({"method": "connect.describe", "params": {"providers": ["google-workspace"]}})
    );
}

/// An update that connects a plugin to a service for the first time draws
/// that service under its own caption with the sign-in it brings and the
/// line on Fonso access, and stands ready to approve.
#[test]
fn an_added_connection_draws_under_its_own_caption_and_can_be_approved() {
    let rt = showing_at((1280., 800.), |s| samples::show(s, CONNECTOR_ADDED));
    let (review, blockers, ready, point) = super::read(&rt);
    assert!(review, "{point}");
    assert!(ready && blockers.is_empty(), "{blockers:?} {point}");
    let shown = words(&rt);
    for line in [
        present::NEW_CONNECTION.to_uppercase(),
        present::SIGN_IN.to_owned(),
        present::FONSOS_NEED_ACCESS.to_owned(),
    ] {
        assert!(shown.contains(&line), "no {line:?} in {shown:?}");
    }
}

/// At the narrowest size the update's last action row, down to the target
/// on its last line, comes wholly into sight by keys from the list's one
/// Tab stop (Page Down and End, and Home brings back the first) and by
/// scrolling, and nothing is sent.
#[test]
fn the_last_action_row_reads_in_full_at_the_narrowest_size_by_keys_and_by_scrolling() {
    let key = plugin_key(ACTION_ROWS);
    let first = format!("catalog-review-access-{key}-0-row-0");
    let last = format!("catalog-review-access-{key}-0-row-2");
    let list = format!("catalog-review-access-{key}-0");
    let target = "Can delete or overwrite things \u{b7} Asks first \u{b7} Reaches an email address";
    let open = || showing_at((980., 640.), |s| samples::show(s, ACTION_ROWS));
    let whole = |rt: &Runtime<App>, key: &str| {
        rt.elements().into_iter().any(|e| {
            live(&e)
                && e.key.as_deref() == Some(key)
                && e.visible[3] >= e.rect[3] - 0.5
                && e.visible[2] >= e.rect[2] - 0.5
        })
    };
    let target_whole = |rt: &Runtime<App>| {
        rt.elements().into_iter().any(|e| {
            live(&e) && e.text.as_deref() == Some(target) && e.visible[3] >= e.rect[3] - 0.5
        })
    };
    let focused = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| e.focused && !e.exiting)
            .and_then(|e| e.key)
    };

    let mut rt = open();
    println!(
        "last action row wholly in sight as the review opens: {}",
        whole(&rt, &last) && target_whole(&rt)
    );
    let sent = super::recording(&mut rt);
    rt.update(|_, tx| crate::ui::focus(tx, crate::dialog::SURFACE));
    settle(&mut rt, 2);
    for _ in 0..8 {
        if focused(&rt).as_deref() == Some(list.as_str()) {
            break;
        }
        super::super::tests::key(&mut rt, Key::Tab);
        settle(&mut rt, 2);
    }
    assert_eq!(focused(&rt).as_deref(), Some(list.as_str()));
    for _ in 0..20 {
        if whole(&rt, &last) && target_whole(&rt) {
            break;
        }
        super::super::tests::key(&mut rt, Key::PageDown);
        settle(&mut rt, 2);
    }
    assert!(
        whole(&rt, &last) && target_whole(&rt),
        "Page Down never reached the last row"
    );
    super::super::tests::key(&mut rt, Key::Home);
    settle(&mut rt, 2);
    assert!(whole(&rt, &first), "Home didn't bring back the first row");
    super::super::tests::key(&mut rt, Key::End);
    settle(&mut rt, 2);
    assert!(
        whole(&rt, &last) && target_whole(&rt),
        "End didn't reach the last row"
    );
    assert_eq!(focused(&rt).as_deref(), Some(list.as_str()));
    assert!(sent.lock().unwrap().is_empty(), "the keys sent something");

    let mut rt = open();
    let content = rect_of(&rt, "dialog-content").expect("the dialog's body");
    for _ in 0..80 {
        if whole(&rt, &last) && target_whole(&rt) {
            break;
        }
        rt.wheel(content[0] + 40., content[1] + 40., -120.);
        settle(&mut rt, 2);
    }
    assert!(
        whole(&rt, &last) && target_whole(&rt),
        "scrolling never reached the last row"
    );
}

/// The published example `sample` with its one sign-in moved to
/// `provider`, which the sample vault answers for.
fn needing(sample: &str, provider: &str) -> Value {
    let mut fact = samples::fact(sample);
    fact["needs"] = json!([{ "provider": provider }]);
    fact
}

/// A review whose plugin is the fact `fact`, with the sample vault's
/// answer: Notion signed in, Google not.
fn connected(fact: Value) -> Runtime<App> {
    showing_at((1280., 800.), move |s| {
        samples::show_fact(s, fact);
        crate::panes::sign_ins::connect_samples::review_rows(s);
    })
}

const STILL: &str = "You may still need to allow the new permission.";

/// Only a sign-in the vault says is signed in, of a plugin whose update
/// adds a permission, says the account may still need to allow it; a
/// sign-in still to make, an update that adds nothing and a read not yet
/// answered say nothing of the kind, nor that anything is signed in.
#[test]
fn only_a_signed_in_need_of_a_widened_plugin_may_still_need_to_allow() {
    let rt = connected(needing(WIDENED, "notion"));
    let shown = words(&rt);
    assert!(shown.iter().any(|line| line == STILL), "{shown:?}");
    assert!(shown.iter().any(|line| line == "Connected"), "{shown:?}");

    let rt = connected(needing(NARROWED, "notion"));
    assert!(!words(&rt).iter().any(|line| line == STILL));

    let rt = connected(needing(WIDENED, "google"));
    let shown = words(&rt);
    assert!(!shown.iter().any(|line| line == STILL), "{shown:?}");

    let rt = showing_at((1280., 800.), |s| {
        samples::show_fact(s, samples::fact(WIDENED))
    });
    let shown = words(&rt);
    for absent in [STILL, "Connected"] {
        assert!(!shown.iter().any(|line| line == absent), "{shown:?}");
    }
    assert!(
        !shown.iter().any(|line| line.contains("Signed in")),
        "{shown:?}"
    );
}

thread_local! {
    /// The sign-in requests the Sign-ins & keys state sent in this test.
    static SIGN_INS: std::cell::RefCell<Vec<(alfonso_core::sign_ins::state::WriteKind, Value)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn record_sign_in(effect: alfonso_core::sign_ins::state::Effect) {
    use alfonso_core::sign_ins::state::{Effect, WriteBody};
    if let Effect::Write { kind, body, .. } = effect {
        let bytes = match body {
            WriteBody::Plain((_, _, body)) => body,
            WriteBody::Secret((_, _, body)) => body.as_ref().to_vec(),
            WriteBody::Key((_, _, body)) => body.as_ref().to_vec(),
        };
        SIGN_INS.with_borrow_mut(|sent| sent.push((kind, serde_json::from_slice(&bytes).unwrap())));
    }
}

fn sign_ins_sent() -> Vec<(alfonso_core::sign_ins::state::WriteKind, Value)> {
    SIGN_INS.with_borrow(Clone::clone)
}

/// The widened Google Mail update with its Google Workspace sign-in
/// connected and the saved accounts `look` names under its row, on a
/// window tall enough to show the whole row, with the input gate settled
/// and every sign-in request the window would send recorded instead.
fn accounts_window(look: crate::panes::sign_ins::connect_samples::Accounts) -> Runtime<App> {
    SIGN_INS.with_borrow_mut(Vec::clear);
    let mut rt = showing_at((1280., 1600.), move |s| samples::rescope(s, look));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record_sign_in(effect));
    });
    settle(&mut rt, 3);
    rt
}

/// The review's Google Workspace need, as its row is keyed.
fn workspace_need(rt: &Runtime<App>) -> alfonso_core::connect::Need {
    crate::panes::sign_ins::connect_samples::open_review_needs(&rt.state)
        .into_iter()
        .find(|need| need.provider == "google-workspace")
        .expect("the review needs Google Workspace")
}

fn press_key(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    assert!(rect[1] + rect[3] <= 1600., "{key} is in sight");
    crate::screen_tests::click(rt, rect);
    settle(rt, 3);
}

/// The connected row lists both saved accounts with the line that adding
/// permissions doesn't move the plugin, in place of saying the account may
/// still need to allow them. Continue sends nothing before a pick, and a
/// pick alone sends nothing; Continue after a pick sends one `login.start`
/// naming exactly the picked account and the update's new permission.
#[test]
fn continue_sends_exactly_the_picked_account_and_nothing_before_it() {
    use crate::panes::sign_ins::connect_rescope_keys::{account_key, continue_key};
    use crate::panes::sign_ins::connect_samples::Accounts;
    use alfonso_core::panes::catalog::review::rescope;
    use alfonso_core::sign_ins::state::WriteKind;

    let mut rt = accounts_window(Accounts::Two);
    let shown = words(&rt);
    for line in [
        rescope::LEAD,
        rescope::NOTE,
        "ada@example.com",
        "ada@work.example",
        "work",
    ] {
        assert!(shown.iter().any(|shown| shown == line), "{line}: {shown:?}");
    }
    assert!(!shown.iter().any(|line| line == STILL), "{shown:?}");
    let need = workspace_need(&rt);

    press_key(&mut rt, &continue_key(&need));
    assert!(sign_ins_sent().is_empty(), "Continue before a pick sent");
    press_key(&mut rt, &account_key(&need, "oauth:google-workspace:work"));
    assert!(sign_ins_sent().is_empty(), "a pick sent");
    press_key(&mut rt, &continue_key(&need));
    assert_eq!(
        sign_ins_sent(),
        [(
            WriteKind::Start,
            json!({"method": "login.start", "params": {
                "provider": "google-workspace",
                "id": "oauth:google-workspace:work",
                "replace": true,
                "scopes": ["https://www.googleapis.com/auth/gmail.compose"],
            }})
        )]
    );
    // The row now waits on the browser and offers no account to pick.
    assert!(rect_of(&rt, &continue_key(&need)).is_none());
}

/// Once the picked account took the new permissions, the row names it and
/// offers no account to pick.
#[test]
fn an_account_that_took_the_permissions_is_named_on_its_row() {
    use crate::panes::sign_ins::connect_rescope_keys::continue_key;
    use crate::panes::sign_ins::connect_samples::Accounts;

    let rt = accounts_window(Accounts::Added);
    let shown = words(&rt);
    assert!(
        shown
            .iter()
            .any(|line| line == "The new permissions were added to ada@work.example."),
        "{shown:?}"
    );
    assert!(!shown.iter().any(|line| line == STILL), "{shown:?}");
    assert!(rect_of(&rt, &continue_key(&workspace_need(&rt))).is_none());
}

/// One saved account is still listed and still waits for its pick. A pick
/// whose account the vault's list later renamed is dropped by the rows'
/// poll, so even once the old name comes back Continue sends nothing until
/// the account is picked again.
#[test]
fn one_account_still_waits_for_a_pick_and_a_renamed_pick_is_dropped() {
    use crate::panes::sign_ins::connect_rescope_keys::{account_key, continue_key};
    use crate::panes::sign_ins::connect_samples::{Accounts, relist_workspace};

    let mut rt = accounts_window(Accounts::One);
    assert!(words(&rt).iter().any(|line| line == "ada@example.com"));
    let need = workspace_need(&rt);
    press_key(&mut rt, &continue_key(&need));
    assert!(sign_ins_sent().is_empty(), "Continue before a pick sent");

    let mut rt = accounts_window(Accounts::Two);
    let need = workspace_need(&rt);
    let work = account_key(&need, "oauth:google-workspace:work");
    press_key(&mut rt, &work);
    rt.update(|s, _| relist_workspace(s, "ada@new-work.example"));
    settle(&mut rt, 3);
    assert!(words(&rt).iter().any(|line| line == "ada@new-work.example"));
    rt.update(|s, _| relist_workspace(s, "ada@work.example"));
    settle(&mut rt, 3);
    press_key(&mut rt, &continue_key(&need));
    assert!(sign_ins_sent().is_empty(), "a dropped pick sent");
    press_key(&mut rt, &work);
    press_key(&mut rt, &continue_key(&need));
    assert_eq!(sign_ins_sent().len(), 1, "a new pick sends");
}

/// A person who signs in with another account than the picked one is asked
/// under the row, in the review's own dialog. Escape keeps the saved account
/// and the dialog, whose row offers its accounts again; Replace and sign in
/// sends the same sign-in once more with the yes.
#[test]
fn a_picked_accounts_sign_in_with_another_account_is_asked_under_its_row() {
    use crate::panes::sign_ins::connect_rescope_keys::continue_key;
    use crate::panes::sign_ins::connect_samples::Accounts;
    use alfonso_core::sign_ins::state::WriteKind;

    const KEEP: &str = "sign-ins-keep-account";
    const REPLACE: &str = "sign-ins-replace-account";
    let line =
        "Alfonso keeps the sign-in of ada@work.example. Replace it with the account you just used?";

    let mut rt = accounts_window(Accounts::Other);
    let need = workspace_need(&rt);
    assert!(words(&rt).iter().any(|shown| shown == line));
    assert!(rect_of(&rt, &continue_key(&need)).is_none());
    rt.update(|_, tx| tx.focus(KEEP, true));
    settle(&mut rt, 3);
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    settle(&mut rt, 3);
    assert!(!words(&rt).iter().any(|shown| shown == line));
    assert!(
        rect_of(&rt, &continue_key(&need)).is_some(),
        "the dialog stays open and offers its accounts again"
    );
    assert!(sign_ins_sent().is_empty());

    let mut rt = accounts_window(Accounts::Other);
    press_key(&mut rt, REPLACE);
    assert_eq!(
        sign_ins_sent(),
        [(
            WriteKind::Start,
            json!({"method": "login.start", "params": {
                "provider": "google-workspace",
                "id": "oauth:google-workspace:work",
                "replace": true,
                "scopes": ["https://www.googleapis.com/auth/gmail.compose"],
                "replace_account": true,
            }})
        )]
    );
    assert!(rect_of(&rt, REPLACE).is_none());
}

/// Continue waits while another sign-in is open, and says so. Once that one
/// failed, the same pick goes out.
#[test]
fn continue_waits_for_another_sign_in() {
    use crate::panes::sign_ins::connect_rescope_keys::continue_key;
    use crate::panes::sign_ins::connect_samples::Accounts;
    use crate::panes::sign_ins::scenes::goes_on;
    use alfonso_core::sign_ins::words::ANOTHER_OPEN;

    let mut rt = accounts_window(Accounts::Picked);
    let go_on = continue_key(&workspace_need(&rt));
    let waits = |rt: &Runtime<App>| {
        words(rt)
            .iter()
            .filter(|line| *line == ANOTHER_OPEN)
            .count()
    };
    let mut watch = None;
    rt.update(|s, _| watch = Some(goes_on::another(s)));
    settle(&mut rt, 3);
    assert_eq!(waits(&rt), 1);
    press_key(&mut rt, &go_on);
    assert!(sign_ins_sent().is_empty());

    let watch = watch.unwrap();
    rt.update(move |s, _| goes_on::expires(s, &watch));
    settle(&mut rt, 3);
    assert_eq!(waits(&rt), 0);
    press_key(&mut rt, &go_on);
    assert_eq!(sign_ins_sent().len(), 1);
}
#[test]
fn the_plugin_review_follows_effective_approvals_without_a_press() {
    use super::{read, recording, scenes, showing};
    use crate::screen_tests::top_of;

    let mut rt = showing(|s| scenes::permissions::action_approvals(s, "ask_first"));
    let sent = recording(&mut rt);
    let note = "Your settings let most changes run without asking. Deleting and email still ask.";
    let action = "After: Changes things · Asks first · Reaches a website";
    let before = read(&rt);
    assert!(top_of(&rt, action).is_some());
    assert!(top_of(&rt, note).is_none());
    rt.update(|s, _| scenes::permissions::approval_setting(s, "allow"));
    scenes::approve_here::until(&mut rt, "the effective approvals note", |rt| {
        top_of(rt, note).is_some()
    });
    assert!(top_of(&rt, action).is_some());
    assert_eq!(read(&rt), before);
    rt.update(|s, _| scenes::permissions::approval_setting(s, "ask_first"));
    scenes::approve_here::until(&mut rt, "the note to go away", |rt| {
        top_of(rt, note).is_none()
    });
    assert!(top_of(&rt, action).is_some());
    assert_eq!(read(&rt), before);
    assert!(sent.lock().unwrap().is_empty());

    rt.update(|s, _| scenes::permissions::approval_setting(s, "allow"));
    scenes::approve_here::until(&mut rt, "the note on Changes", |rt| {
        top_of(rt, note).is_some()
    });
    super::super::tests::press(&mut rt, "catalog-update-details");
    scenes::approve_here::until(&mut rt, "Details to be selected", |rt| {
        matches!(&*rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::CatalogReview(opened)) if opened.details_tab.is_some())
    });
    assert!(top_of(&rt, action).is_some());
    assert!(top_of(&rt, note).is_some());
}

#[test]
fn a_review_for_a_paired_computer_does_not_use_local_approval_settings() {
    use crate::screen_tests::top_of;

    let note = "Your settings let most changes run without asking. Deleting and email still ask.";
    let local = super::showing(|s| samples::action_approvals(s, "allow"));
    assert!(top_of(&local, note).is_some());
    drop(local);

    // Live reviews for paired computers only approve a selected release;
    // they never list action changes. Draw a recorded update on a paired
    // route to check the note when the rows exist but its settings do not.
    let mut paired = super::showing(samples::paired_action_approvals);
    super::scenes::approve_here::until(&mut paired, "the paired review’s action rows", |rt| {
        top_of(rt, "After: Changes things · Asks first · Reaches a website").is_some()
    });
    assert!(top_of(&paired, note).is_none());
}
