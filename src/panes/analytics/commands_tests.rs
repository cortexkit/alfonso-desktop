//! Analytics' labelled commands wear the face of the Ask dialog's actions
//! (`crate::ui::action`): 28 points tall at the foot of a form or standing
//! alone, 24 beside a line; filled for the step a form is for, outlined
//! otherwise, and faint while off. Each is found in the sample pictures at
//! the three reference window sizes and checked for its height, colours,
//! words and spoken name, whole in sight with its words uncut. A pointer
//! over it and a press on it change its fill, and the keyboard still
//! reaches and presses the ones whose keys no other test here drives.

use alfonso_core::analytics::runs::filters::CLEAR_FILTERS;
use alfonso_core::analytics::runs::live::TRY_AGAIN;
use alfonso_core::analytics::{self as rules, Span};
use alfonso_core::panes::spending::{self as spending, Scope, review as words};
use alfonso_core::wire::analytics::Failure;
use rune::runtime::ElementInfo;
use rune::{Key, Runtime};

use super::budget_media_scenes::{self as media, SPEECH};
use super::budgets_scenes::tests::{SIZES, push, ringed, tab_to};
use super::budgets_scenes::{State, approved};
use super::{budget_draw, budget_edit, budget_media, runs, runs_filters, runs_scenes};
use crate::panes::settings::{SpendingPicture, spending_scene};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::{App, FIRST};
use crate::ui::scale::{CONTROL_REGULAR, CONTROL_SMALL, RADIUS_CONTROL};
use crate::views::Component;

/// The height of a command at the foot of a form, or standing alone.
const FORM: f32 = CONTROL_REGULAR;
/// The height of a command beside a line.
const ROW: f32 = CONTROL_SMALL;

/// One command a picture should show: how to find it, its words, its
/// height, and whether it is the filled main step.
struct Command {
    key: String,
    words: &'static str,
    height: f32,
    main: bool,
}

fn command(key: impl Into<String>, words: &'static str, height: f32, main: bool) -> Command {
    Command {
        key: key.into(),
        words,
        height,
        main,
    }
}

fn live(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn find(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    live(rt).into_iter().find(|e| e.key.as_deref() == Some(key))
}

/// The key of the button a screen reader names starting with `words`.
fn key_named(rt: &Runtime<App>, words: &str) -> Option<String> {
    live(rt)
        .into_iter()
        .find(|e| e.role == "button" && e.label.as_deref().is_some_and(|l| l.starts_with(words)))
        .and_then(|e| e.key)
}

fn analytics_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(FIRST)
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .expect("Analytics is shown")
        .0
}

/// `scene` in a window `size` points wide and high, at rest.
fn drawn(size: (f32, f32), scene: impl FnOnce(&mut App)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| scene(s));
    settle(&mut rt, 6);
    rt
}

/// Scrolls whatever holds the control `key` until the control is in sight.
fn into_view(rt: &mut Runtime<App>, key: &str) {
    let shown = key.to_owned();
    rt.update(move |_, tx| tx.scroll_into_view(shown));
    settle(rt, 3);
}

/// Brings the control `key` (or, with no key, the button named `words`)
/// into sight in Budgets' list, which builds only the lines near sight:
/// the list is stepped down until the control is built, then scrolled to
/// it. Returns its key.
fn reveal(rt: &mut Runtime<App>, key: Option<&str>, words: &str) -> Option<String> {
    let pane = analytics_pane(rt);
    let list = super::scroll_key(pane);
    let present = |rt: &Runtime<App>| match key {
        Some(key) => find(rt, key).map(|_| key.to_owned()),
        None => key_named(rt, words),
    };
    for step in 0..60 {
        if let Some(key) = present(rt) {
            let shown = key.clone();
            rt.update(move |_, tx| tx.scroll_into_view(shown));
            settle(rt, 3);
            return Some(key);
        }
        let list = list.clone();
        rt.update(move |_, tx| tx.scroll_to_instant(list, 0., 160. * (step + 1) as f32));
        settle(rt, 2);
    }
    None
}

/// What differs from the shared face in the command `key`: its role and
/// spoken name, height, corner, fill, outline, faintness and words, each
/// as the shared face draws it on or off, and whether anything cuts it.
fn face_faults(rt: &Runtime<App>, key: &str, words: &str, height: f32, main: bool) -> Vec<String> {
    let p = *rt.state.palette;
    let all = live(rt);
    let Some(e) = all.iter().find(|e| e.key.as_deref() == Some(key)) else {
        return vec![format!("{words}: not drawn")];
    };
    let on = !e.disabled;
    let mut faults = Vec::new();
    let mut fault = |what: String| faults.push(format!("{words} ({key}): {what}"));
    if e.role != "button" {
        fault(format!("its role is {}", e.role));
    }
    if !e.label.as_deref().is_some_and(|l| l.starts_with(words)) {
        fault(format!("it is spoken as {:?}", e.label));
    }
    if e.focusable != on {
        fault(format!("focusable {} while on is {on}", e.focusable));
    }
    if (e.rect[3] - height).abs() > 0.01 {
        fault(format!("{} tall, not {height}", e.rect[3]));
    }
    if (e.radius - RADIUS_CONTROL).abs() > 0.01 {
        fault(format!("corner {}", e.radius));
    }
    // The shared face: the main step filled (grey while off), anything else
    // outlined on the sheet and faint while off.
    let (fill, ink, border, opacity) = match (main, on) {
        (true, true) => (p.main_fill, p.main_ink, None, 1.),
        (true, false) => (p.rule_2, p.ink_3, None, 1.),
        (false, true) => (p.sheet, p.ink, Some(p.action_rule), 1.),
        (false, false) => (p.sheet, p.ink, Some(p.action_rule), 0.55),
    };
    if e.fill != fill {
        fault(format!("filled {:?}, not {fill:?}", e.fill));
    }
    if e.border_color != border {
        fault(format!("outlined {:?}, not {border:?}", e.border_color));
    }
    if (e.opacity - opacity).abs() > 0.01 {
        fault(format!("opacity {}, not {opacity}", e.opacity));
    }
    // Wholly in sight: no clip of a list, a dialog or the window cuts it,
    // across or down, and it lies inside the window. A command in a long
    // list is brought into sight before it is checked.
    if (0..4).any(|at| (e.visible[at] - e.rect[at]).abs() > 0.5) {
        fault(format!("clipped to {:?} of {:?}", e.visible, e.rect));
    }
    let size = rt.viewport();
    if e.rect[0] < -0.5 || e.rect[0] + e.rect[2] > size.0 + 0.5 {
        fault(format!("leaves the window across: {:?}", e.rect));
    }
    if e.rect[1] < -0.5 || e.rect[1] + e.rect[3] > size.1 + 0.5 {
        fault(format!("leaves the window down: {:?}", e.rect));
    }
    let within = format!("{}/", e.path);
    match all
        .iter()
        .find(|t| t.path.starts_with(&within) && t.text.is_some())
    {
        None => fault("draws no words".into()),
        Some(t) => {
            if t.text.as_deref() != Some(words) {
                fault(format!("shows {:?}", t.text));
            }
            if t.text_color != Some(ink) {
                fault(format!("words in {:?}, not {ink:?}", t.text_color));
            }
            if t.text_cut {
                fault("its words are cut short".into());
            }
            if t.rect[0] < e.rect[0] - 0.5 || t.rect[0] + t.rect[2] > e.rect[0] + e.rect[2] + 0.5 {
                fault(format!("its words stick out: {:?} in {:?}", t.rect, e.rect));
            }
        }
    }
    faults
}

/// The fill under a pointer resting on the command `key`, then pressing
/// it, then after it moves away and lets go there, which presses nothing.
/// The fill eases into and out of its pressed colour over a few frames,
/// so each is read once it is at rest, half a second on.
fn feedback_faults(rt: &mut Runtime<App>, key: &str, main: bool) -> Vec<String> {
    const AT_REST: usize = 30;
    let p = *rt.state.palette;
    let (rest, hover, pressed) = if main {
        (p.main_fill, p.action_hover, p.action_pressed)
    } else {
        (p.sheet, p.sheet_2, p.sheet_3)
    };
    let Some([x, y, w, h]) = rect_of(rt, key) else {
        return vec![format!("{key}: not drawn")];
    };
    let (x, y) = (x + w / 2., y + h / 2.);
    let fill = |rt: &Runtime<App>| find(rt, key).and_then(|e| e.effective_fill);
    let mut faults = Vec::new();
    rt.pointer_move(x, y);
    settle(rt, AT_REST);
    if fill(rt) != Some(hover) {
        faults.push(format!(
            "{key} under the pointer: {:?}, not {hover:?}",
            fill(rt)
        ));
    }
    rt.pointer_down(x, y);
    settle(rt, AT_REST);
    if fill(rt) != Some(pressed) {
        faults.push(format!("{key} pressed: {:?}, not {pressed:?}", fill(rt)));
    }
    rt.pointer_move(1., 1.);
    rt.pointer_up(1., 1.);
    settle(rt, AT_REST);
    if fill(rt) != Some(rest) {
        faults.push(format!("{key} let go: {:?}, not {rest:?}", fill(rt)));
    }
    faults
}

/// Every command in `commands`, brought into sight and checked.
fn commands_faults(rt: &mut Runtime<App>, commands: &[Command]) -> Vec<String> {
    let mut faults = Vec::new();
    for c in commands {
        let found = if c.key.is_empty() {
            reveal(rt, None, c.words)
        } else {
            reveal(rt, Some(&c.key), c.words)
        };
        match found {
            Some(key) => faults.extend(face_faults(rt, &key, c.words, c.height, c.main)),
            None => faults.push(format!("{}: never drawn", c.words)),
        }
    }
    faults
}

/// Open the card appears only when the reached limit names a pending
/// approval. Give the recorded card the id from the sample limit.
fn card_for_the_crossing(s: &mut App) {
    use alfonso_core::wire::consent;
    let mut reply: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/consent-requester-astrocyte-v1/overall-limit-desktop-get-reply.json"
    ))
    .expect("the recorded card");
    reply["result"]["createdAtMs"] = (s.model.now - 2 * 60_000).into();
    reply["result"]["expiresAtMs"] = (s.model.now + 26 * 60_000).into();
    let mut card = consent::card(&reply).expect("the card reads");
    card.id = "example-card".into();
    s.data.approvals.cards.insert(card.id.clone(), card);
    let mut read = crate::source::model(&s.data, s.model.now);
    s.model.asks = std::mem::take(&mut read.asks);
}

/// Budgets' commands at each reference size: Budget rules… beside the
/// tabs, a row's Edit budget and Use the default, an open row's Done, the
/// bar's Discard and Review…, Generated media's Check an Alfonso… and Add
/// a rule… and a rule's Edit, and a reached limit's Open the card beside
/// its line. Budget rules… and Review… then answer a pointer.
#[test]
fn budgets_commands_wear_the_shared_face_at_every_reference_size() {
    let mut faults = Vec::new();
    for size in SIZES {
        let at = format!("{}x{}", size.0, size.1);
        let mut rt = drawn(size, |s| approved(s, State::Draft));
        let pane = analytics_pane(&rt);
        let found = commands_faults(
            &mut rt,
            &[
                command(
                    budget_draw::rules_key(pane),
                    words::BUDGET_RULES,
                    ROW,
                    false,
                ),
                command(
                    budget_edit::edit_key(pane, &Scope::Overall),
                    words::EDIT_BUDGET,
                    ROW,
                    false,
                ),
                command(budget_draw::discard_key(pane), words::DISCARD, FORM, false),
                command(budget_draw::review_key(pane), words::REVIEW, FORM, true),
            ],
        );
        faults.extend(found.into_iter().map(|f| format!("draft at {at}: {f}")));
        for (key, main) in [
            (budget_draw::rules_key(pane), false),
            (budget_draw::review_key(pane), true),
        ] {
            reveal(&mut rt, Some(&key), "");
            let found = feedback_faults(&mut rt, &key, main);
            faults.extend(found.into_iter().map(|f| format!("draft at {at}: {f}")));
        }
        assert!(
            rt.state.windows.first().dialog.is_none(),
            "a press let go away from its command opened a dialog at {at}"
        );

        let mut rt = drawn(size, |s| approved(s, State::Edit));
        let pane = analytics_pane(&rt);
        let found = commands_faults(
            &mut rt,
            &[command(
                budget_edit::done_key(pane, &Scope::Overall),
                spending::DONE,
                FORM,
                false,
            )],
        );
        faults.extend(found.into_iter().map(|f| format!("edit at {at}: {f}")));

        let mut rt = drawn(size, |s| spending_scene(s, SpendingPicture::Inherited));
        let found = commands_faults(&mut rt, &[command("", spending::USE_DEFAULT, ROW, false)]);
        faults.extend(found.into_iter().map(|f| format!("inherited at {at}: {f}")));

        let mut rt = drawn(size, |s| media::media(s, media::State::Limits));
        let pane = analytics_pane(&rt);
        let found = commands_faults(
            &mut rt,
            &[
                command(
                    budget_media::check_key(pane),
                    spending::media::view::CHECK,
                    ROW,
                    false,
                ),
                command(
                    budget_media::add_key(pane),
                    spending::media::view::ADD_RULE,
                    ROW,
                    false,
                ),
                command(budget_media::slot_key(pane, SPEECH), "Edit", ROW, false),
            ],
        );
        faults.extend(found.into_iter().map(|f| format!("media at {at}: {f}")));

        let mut rt = drawn(size, |s| spending_scene(s, SpendingPicture::Card));
        rt.update(|s, _| card_for_the_crossing(s));
        settle(&mut rt, 4);
        let found = commands_faults(&mut rt, &[command("", spending::OPEN_CARD, ROW, false)]);
        faults.extend(found.into_iter().map(|f| format!("card at {at}: {f}")));
        // The crossing's words give way to the command beside them.
        if let Some(key) = key_named(&rt, spending::OPEN_CARD) {
            let button = find(&rt, &key).expect("Open the card");
            let line = live(&rt).into_iter().find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|t| t.starts_with("A request would have exceeded the daily limit"))
            });
            match line {
                Some(line) if line.rect[0] + line.rect[2] > button.rect[0] + 0.5 => faults.push(
                    format!("card at {at}: the crossing's words run under Open the card"),
                ),
                Some(_) => {}
                None => faults.push(format!("card at {at}: the crossing isn't drawn")),
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Runs' commands at each reference size: Clear filters under a blocked
/// entry and Try again under a failed read at the form's height, Try again
/// beside a failed update at the row's, and a filter picker's Cancel and
/// Apply at its foot, inside the picker and the window.
#[test]
fn runs_commands_wear_the_shared_face_at_every_reference_size() {
    let mut faults = Vec::new();
    for size in SIZES {
        let at = format!("{}x{}", size.0, size.1);
        let cases = [
            ("blocked", runs_scenes::blocked as fn(&mut App), FORM),
            ("failed", runs_scenes::failed, FORM),
            ("update failed", runs_scenes::update_failed, ROW),
        ];
        for (name, scene, height) in cases {
            let mut rt = drawn(size, scene);
            let pane = analytics_pane(&rt);
            let (key, words) = if name == "blocked" {
                (runs::clear_filters_key(pane), CLEAR_FILTERS)
            } else {
                (runs::try_again_key(pane), TRY_AGAIN)
            };
            into_view(&mut rt, &key);
            let found = face_faults(&rt, &key, words, height, false);
            faults.extend(found.into_iter().map(|f| format!("{name} at {at}: {f}")));
        }

        let mut rt = drawn(size, runs_scenes::status_picker);
        let panel = find(&rt, "analytics-runs-filter-panel").map(|e| e.rect);
        for (key, words, main) in [
            (
                runs_filters::CANCEL_KEY,
                alfonso_core::analytics::runs::filters::CANCEL,
                false,
            ),
            (
                runs_filters::APPLY_KEY,
                alfonso_core::analytics::runs::filters::APPLY,
                true,
            ),
        ] {
            let found = face_faults(&rt, key, words, FORM, main);
            faults.extend(found.into_iter().map(|f| format!("picker at {at}: {f}")));
            let inside = panel.zip(rect_of(&rt, key)).is_some_and(|(outer, inner)| {
                inner[0] >= outer[0] - 0.5
                    && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
                    && inner[1] >= outer[1] - 0.5
                    && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
            });
            if !inside {
                faults.push(format!("picker at {at}: {words} isn't inside the picker"));
            }
            faults.extend(
                feedback_faults(&mut rt, key, main)
                    .into_iter()
                    .map(|f| format!("picker at {at}: {f}")),
            );
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// In the compact window, the keyboard alone opens a filter picker (f,
/// the Runs tab's key for its first filter) and steps to its Cancel and
/// then Apply, each with its ring and the shared face; Return presses
/// Apply and Space presses Cancel, each closing the picker.
#[test]
fn the_filter_pickers_foot_works_from_the_keyboard_in_the_compact_window() {
    use alfonso_core::analytics::runs::filters::{APPLY, CANCEL};
    for (target, press) in [
        (runs_filters::APPLY_KEY, Key::Enter),
        (runs_filters::CANCEL_KEY, Key::Text(" ".into())),
    ] {
        let mut rt = drawn(SIZES[0], runs_scenes::day);
        let pane = analytics_pane(&rt);
        let opened =
            move |rt: &Runtime<App>| rt.state.windows.first().runs_filter.group(pane).is_some();
        rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), false));
        settle(&mut rt, 2);
        push(&mut rt, Key::Text("f".into()));
        assert!(opened(&rt), "f opens the first filter's picker");
        assert!(
            tab_to(&mut rt, runs_filters::CANCEL_KEY, 80),
            "Tab reaches Cancel"
        );
        assert_eq!(ringed(&rt).as_deref(), Some(CANCEL));
        let faults = face_faults(&rt, runs_filters::CANCEL_KEY, CANCEL, FORM, false);
        assert!(faults.is_empty(), "{}", faults.join("\n"));
        assert!(
            tab_to(&mut rt, runs_filters::APPLY_KEY, 2),
            "Tab goes on to Apply"
        );
        assert_eq!(ringed(&rt).as_deref(), Some(APPLY));
        let faults = face_faults(&rt, runs_filters::APPLY_KEY, APPLY, FORM, true);
        assert!(faults.is_empty(), "{}", faults.join("\n"));
        if target == runs_filters::CANCEL_KEY {
            assert!(
                super::budgets_scenes::tests::tab_back_to(&mut rt, target, 2),
                "Shift+Tab goes back to Cancel"
            );
        }
        push(&mut rt, press);
        assert!(!opened(&rt), "{target} closes the picker from the keyboard");
    }
}

/// Plans' Show the newest 30 days, after a span too long for one read,
/// and Show the whole span once it has narrowed: a command at the row's
/// height, which a press and then Space still work, in each window size.
#[test]
fn plans_range_commands_wear_the_shared_face_and_still_press() {
    for size in SIZES {
        let at = format!("{}x{}", size.0, size.1);
        let mut rt = drawn(size, crate::analytics_scenes::analytics_plans_scene);
        // A span longer than one plans read can answer, which the read
        // refuses as too large: Plans offers its newest 30 days.
        rt.update(|s, _| {
            let held = &mut s.data.analytics;
            held.set_span(Span::Quarter);
            let ask = held.begin_plans(rules::now()).expect("a plans read");
            held.apply_plan_response(
                ask,
                Err(Failure::Refused {
                    code: "reply_too_large".into(),
                    message: "oversized".into(),
                    detail: None,
                }),
            );
        });
        settle(&mut rt, 3);
        let key = format!("analytics-{}-plan-span", analytics_pane(&rt));
        into_view(&mut rt, &key);
        let faults = face_faults(&rt, &key, rules::PLAN_SHOW_NEWEST, ROW, false);
        assert!(faults.is_empty(), "newest at {at}: {}", faults.join("\n"));
        let rect = rect_of(&rt, &key).expect("Show the newest 30 days");
        click(&mut rt, rect);
        settle(&mut rt, 3);
        into_view(&mut rt, &key);
        let faults = face_faults(&rt, &key, rules::PLAN_SHOW_WHOLE, ROW, false);
        assert!(faults.is_empty(), "whole at {at}: {}", faults.join("\n"));
        let focus = key.clone();
        rt.update(move |_, tx| tx.focus(focus, true));
        settle(&mut rt, 2);
        push(&mut rt, Key::Text(" ".into()));
        into_view(&mut rt, &key);
        let faults = face_faults(&rt, &key, rules::PLAN_SHOW_NEWEST, ROW, false);
        assert!(faults.is_empty(), "Space at {at}: {}", faults.join("\n"));
    }
}

/// The shared checks, for a dialog's tests: a command at the form's
/// height, outlined, in the shared face.
#[cfg(test)]
pub(crate) fn form_plain_faults(rt: &Runtime<App>, key: &str, words: &str) -> Vec<String> {
    face_faults(rt, key, words, FORM, false)
}

/// The shared checks, for a list's tests: a command at the row's height,
/// outlined, in the shared face.
#[cfg(test)]
pub(crate) fn row_plain_faults(rt: &Runtime<App>, key: &str, words: &str) -> Vec<String> {
    face_faults(rt, key, words, ROW, false)
}
