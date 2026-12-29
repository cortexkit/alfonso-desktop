//! The thirteen states of Generated media in Budgets, drawn from
//! the Spending Tracker's published replies (`budget-media-v1.5`) at the
//! three reference sizes (980×640 compact, 1280×800 and 1728×1080 regular):
//! each is checked for what makes it that state, for words that read (big
//! enough, apart, and dark enough on their ground), and for nothing cut off
//! in the page or in a dialog, its edges and buttons included. Then the
//! section and its dialogs by keyboard alone, the names and reasons a
//! screen reader says, controls that are off, the smallest window and a
//! pane narrower than the narrowest reference pane, long names, and the earlier
//! published replies (`budget-media-v1.2`), which predate a one-off
//! amount's start and so never show what one has left.

use std::time::Instant;

use alfonso_core::gate::Gate;
use alfonso_core::panes::spending::media::list::{self, REMOVING, Slot};
use alfonso_core::panes::spending::media::{
    ASK_DEFAULT, EVERYONE, NO_RULE, Saved, check as check_view, review as media_words, view,
};
use alfonso_core::wire::Link;
use rune::runtime::ElementInfo;
use rune::{Key, Runtime};

use super::super::budgets_scenes::LONG;
use super::super::budgets_scenes::tests::{
    SIZES, across_inside, clipping_faults, find, focused, frame_faults, inside, live, push, ringed,
    same, shows, tab_back_to, tab_to, whole_height,
};
use super::super::{budget_edit, budget_media, budgets};
use super::*;
use crate::dialog::budget::{check as check_dialog, media as media_dialog};
use crate::holder::pane_key;
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::WindowId;
use crate::ui::scale::{BUDGETS_COMPACT_MIN, BUDGETS_DIALOG};

/// The smallest text the section and its dialogs may draw, in points.
const SMALLEST: f32 = 11.;
/// The contrast every word needs on its ground: 4.5 to 1, the Web Content
/// Accessibility Guidelines' level AA for text of ordinary size.
const CONTRAST: f32 = 4.5;

fn drawn(state: State, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| media(s, state));
    settle(&mut rt, 6);
    rt
}

#[test]
fn paid_usage_amounts_share_a_baseline_with_their_limits() {
    for size in [(1280., 800.), (980., 640.)] {
        let rt = drawn(State::Limits, size);
        let elements = rt.elements();
        let named = elements
            .iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some("All paid usage"))
            .unwrap();
        let row = elements
            .iter()
            .find(|e| {
                !e.exiting
                    && named.path.starts_with(&e.path)
                    && e.key
                        .as_deref()
                        .is_some_and(|key| key.ends_with("-row-overall"))
            })
            .unwrap();
        let words = |name| {
            elements.iter().filter(move |e| {
                !e.exiting && e.path.starts_with(&row.path) && e.text.as_deref() == Some(name)
            })
        };
        let amounts = words("$1.68").collect::<Vec<_>>();
        assert_eq!(amounts.len(), 2);
        for caption in ["no limit", "of $100.00"] {
            let end = words(caption).next().expect("limit caption");
            let amount = amounts
                .iter()
                .find(|amount| amount.parent == end.parent)
                .expect("amount in its period");
            let baseline = crate::screen_tests::baseline;
            assert!(
                (baseline(amount) - baseline(end)).abs() < 0.6,
                "{size:?}: {caption} at {:?}, amount at {:?}",
                end.rect,
                amount.rect
            );
        }
    }
}

fn pane_of(rt: &Runtime<App>) -> u64 {
    budget_edit::pane_of(&rt.state, rt.state.windows.first_id()).expect("Analytics is shown")
}

fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

/// The Budgets dialog on top of the first window, if any.
fn top(rt: &Runtime<App>) -> Option<&Opened> {
    match &*rt.state.windows.get(first(rt)).dialog {
        Some(Dialog::Budget(opened)) => Some(opened),
        _ => None,
    }
}

/// The section as the page draws it now.
fn section(rt: &Runtime<App>) -> list::Section {
    budget_media::shown(&rt.state).section
}

fn ids_in(rt: &Runtime<App>) -> Vec<String> {
    section(rt).rows.into_iter().map(|row| row.id).collect()
}

/// The text an element with key `key` shows, or holds as a field.
fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    let e = find(rt, key)?;
    e.text.or_else(|| {
        live(rt)
            .into_iter()
            .find(|inner| inner.path.starts_with(&format!("{}/", e.path)) && inner.text.is_some())
            .and_then(|inner| inner.text)
    })
}

/// Whether an element that a screen reader reads says `words`.
fn says(rt: &Runtime<App>, words: &str) -> bool {
    live(rt).iter().any(|e| {
        e.label
            .as_deref()
            .is_some_and(|label| label.contains(words))
    })
}

/// The settings' saved list and who the published replies name, as the
/// first window's Budgets reads them.
fn saved_and_people(rt: &Runtime<App>) -> (Option<Saved>, budget_media::People) {
    (
        budget_media::saved(&rt.state),
        budget_media::people(&rt.state),
    )
}

/// Notes a fault unless `words` are drawn.
fn need(rt: &Runtime<App>, faults: &mut Vec<String>, words: &str) {
    if !shows(rt, words) {
        faults.push(format!("{words:?} is not drawn"));
    }
}

/// What makes `state` that state, as it is drawn.
fn state_faults(rt: &Runtime<App>, state: State) -> Vec<String> {
    let mut faults = Vec::new();
    let section = section(rt);
    let pane = pane_of(rt);
    let published = [ONE_OFF, MONTHLY, DAILY, SPEECH, "transcription", "music"];
    let (saved, people) = saved_and_people(rt);
    let reviews = budget_media::reviews(&rt.state);
    match state {
        State::Home | State::New | State::Once | State::ReviewMedia => {
            need(rt, &mut faults, view::SECTION);
            need(
                rt,
                &mut faults,
                "Media made by Fonsos counts across computers with the same rule and period. \
                 Voice messages, dictation and calls don’t count.",
            );
            need(rt, &mut faults, ASK_DEFAULT);
            need(rt, &mut faults, list::WHEN_NO_RULE);
        }
        State::Exception => {
            need(rt, &mut faults, ASK_DEFAULT);
            need(rt, &mut faults, &format!("{EVERYONE} \u{b7} Video"));
        }
        _ => {}
    }
    let rows = ids_in(rt);
    let expected: Vec<&str> = match state {
        State::Home | State::New | State::Once => vec![],
        State::ReviewMedia => vec![ADDED],
        State::Exception => vec!["video-review"],
        _ => published.to_vec(),
    };
    if rows != expected {
        faults.push(format!("the rules listed are {rows:?}, not {expected:?}"));
    }
    if section.default_row.is_none() || section.notice.is_some() || section.incomplete {
        faults.push("the section isn't complete with its default".into());
    }
    if section.check.is_err() || section.add.is_err() {
        faults.push("Check a Fonso… and Add rule… should both be offered".into());
    }
    match state {
        State::Limits => {
            // Each allowance shows what it has left, the one-off amount's
            // included: the status reports the start the settings hold.
            for id in [ONE_OFF, MONTHLY, DAILY] {
                match section.rows.iter().find(|row| row.id == id) {
                    Some(row) => match &row.balance {
                        Some(balance) => need(rt, &mut faults, &balance.left),
                        None => faults.push(format!("{id} shows no balance")),
                    },
                    None => faults.push(format!("{id} isn't listed")),
                }
            }
        }
        State::New | State::Once | State::AskAll | State::TopUp => {
            let dialog = budget_edit::editors(&rt.state).media();
            let Some((dialog, Some(Opened::Media(_)))) = dialog.map(|dialog| (dialog, top(rt)))
            else {
                return vec!["the media rule dialog isn't on top".into()];
            };
            let editing = matches!(state, State::AskAll | State::TopUp);
            need(
                rt,
                &mut faults,
                if editing {
                    view::EDIT_TITLE
                } else {
                    view::ADD_TITLE
                },
            );
            if rect_of(rt, media_dialog::REMOVE).is_some() != editing {
                faults.push(format!("Remove… should show: {editing}"));
            }
            let amount = matches!(state, State::Once | State::TopUp);
            if rect_of(rt, media_dialog::AMOUNT).is_some() != amount {
                faults.push(format!("the amount field should show: {amount}"));
            }
            if let Some(typed) = text_of(rt, media_dialog::AMOUNT).filter(|_| amount) {
                let want = if state == State::Once {
                    "20.00"
                } else {
                    "30.00"
                };
                if typed != want {
                    faults.push(format!("the amount reads {typed:?}"));
                }
            }
            let note = view::note(
                &dialog.choices,
                dialog.rule.as_deref(),
                saved.as_ref(),
                budget_media::reported(&rt.state),
                &people.roster(),
            );
            match note {
                Some(note) => need(rt, &mut faults, &note),
                None => faults.push("the dialog has no note".into()),
            }
            let note = note_of(rt);
            let expect: &[&str] = match state {
                State::New | State::AskAll => &[media_words::ASKS],
                State::Once => &[media_words::STARTS_AT_APPLY],
                _ => &[
                    "$1.68 already counts",
                    "$28.32 left",
                    media_words::SAME_START,
                ],
            };
            for words in expect {
                if !note.contains(words) {
                    faults.push(format!("the note {note:?} doesn't say {words:?}"));
                }
            }
        }
        State::ReviewMedia | State::TopReview | State::Remove => {
            let opened = match top(rt) {
                Some(Opened::Review { media, .. }) => media.clone(),
                _ => return vec!["the review isn't on top".into()],
            };
            let rule = match state {
                State::ReviewMedia => Some(ADDED.to_owned()),
                State::TopReview => Some(ONE_OFF.to_owned()),
                _ => None,
            };
            if opened != rule {
                faults.push(format!("Back would open {opened:?}"));
            }
            let [review] = reviews.as_slice() else {
                return vec![format!("{} media changes are reviewed", reviews.len())];
            };
            for words in [&review.title, &review.current, &review.new] {
                need(rt, &mut faults, words);
            }
            let (current, new, said) = match state {
                State::ReviewMedia => (ASK_DEFAULT, "One-off $20", media_words::STARTS_AT_APPLY),
                State::TopReview => ("One-off $2", "One-off $30", "$1.68 already counts"),
                _ => ("One-off $2", NO_RULE, media_words::REMOVED),
            };
            if (review.current.as_str(), review.new.as_str()) != (current, new) {
                faults.push(format!(
                    "the review says {} → {}",
                    review.current, review.new
                ));
            }
            if !review.consequences.join(" ").contains(said) {
                faults.push(format!("the review doesn't say {said:?}"));
            }
            need(rt, &mut faults, &review.consequences.join(" "));
            if rect_of(rt, &super::super::budget_draw::review_key(pane)).is_none() {
                faults.push("the bar under the list doesn't count the change".into());
            }
            let mark = section
                .rows
                .iter()
                .find(|row| row.id == review.id)
                .and_then(|row| row.mark());
            let expect = match state {
                State::Remove => Some(REMOVING),
                State::ReviewMedia => Some(list::UNSAVED),
                _ => None,
            };
            if mark != expect && state != State::TopReview {
                faults.push(format!("the listed rule is marked {mark:?}"));
            }
        }
        State::Overlap | State::Blocked => {
            let (rule, left) = if state == State::Overlap {
                (DAILY, view::LEFT_TODAY)
            } else {
                (MONTHLY, view::LEFT_THIS_MONTH)
            };
            match top(rt) {
                Some(Opened::Facts { rule: shown, .. }) if shown == rule => {}
                _ => return vec![format!("{rule}'s facts aren't on top")],
            }
            for words in [
                left,
                view::CHARGED,
                view::HELD,
                view::ESTIMATED,
                view::RESETS,
                view::FACTS_NOTE,
            ] {
                need(rt, &mut faults, words);
            }
            if state == State::Blocked {
                need(rt, &mut faults, view::IN_PROGRESS);
            }
        }
        State::Check => {
            let Some(Opened::Check(form)) = top(rt) else {
                return vec!["Check a Fonso isn't on top".into()];
            };
            let check_dialog::State::Shown { check, .. } = &form.state else {
                return vec![format!("the check is {:?}", form.state)];
            };
            let shown = check_view::view(check, saved.as_ref(), &people.roster());
            if !shown.complete || shown.rows.len() != 5 {
                faults.push(format!("the check isn't whole: {shown:?}"));
            }
            for caption in &shown.captions {
                need(rt, &mut faults, caption);
            }
            for row in &shown.rows {
                need(rt, &mut faults, row.label);
                match &row.decision {
                    Some(decision) => need(rt, &mut faults, decision),
                    None => faults.push(format!("{} has no decision", row.label)),
                }
                for also in &row.also {
                    need(rt, &mut faults, also);
                }
            }
            if shown.ordinary.is_empty() {
                faults.push("no ordinary limit is shown".into());
            }
        }
        State::Home | State::Exception => {}
    }
    faults
}

/// The words of the grey box under a media dialog's choices.
fn note_of(rt: &Runtime<App>) -> String {
    let surface = find(rt, crate::dialog::SURFACE).map(|e| format!("{}/", e.path));
    live(rt)
        .into_iter()
        .filter(|e| {
            e.role == "status"
                && surface
                    .as_deref()
                    .is_some_and(|area| e.path.starts_with(area))
        })
        .filter_map(|e| e.label)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Generated media sits between the overall card and the Alfonsos.
fn order_faults(rt: &Runtime<App>) -> Vec<String> {
    let keys = budgets::line_keys(&rt.state);
    let at = |key: &str| keys.iter().position(|line| line == key);
    match (at("head-overall"), at("head-media"), at("head-alfonsos")) {
        (Some(overall), Some(media), Some(alfonsos)) if overall < media && media < alfonsos => {
            Vec::new()
        }
        found => vec![format!("the sections are in the order {found:?}: {keys:?}")],
    }
}

/// The relative luminance of a linear colour, as the Web Content
/// Accessibility Guidelines define it for their contrast ratio.
fn luminance(c: rune::Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

/// The opaque ground under element `at` of `elements`: the nearest box it
/// sits in that paints a solid fill.
fn ground(elements: &[ElementInfo], at: usize) -> Option<rune::Color> {
    let mut next = elements[at].parent;
    while let Some(up) = next {
        let e = &elements[up];
        let fill = e.effective_fill.unwrap_or(e.fill);
        if fill.a >= 0.99 {
            return Some(fill);
        }
        next = e.parent;
    }
    None
}

/// Words inside the elements at `areas` (their paths) that don't read:
/// smaller than [`SMALLEST`], lighter than [`CONTRAST`] on their ground (a
/// control that is off excepted), or drawn over other words.
fn legibility_faults(rt: &Runtime<App>, areas: &[String]) -> Vec<String> {
    let elements = rt.elements();
    let words: Vec<(usize, &ElementInfo)> = elements
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            !e.exiting
                && areas
                    .iter()
                    .any(|area| e.path.starts_with(&format!("{area}/")))
                && whole_height(e)
                && e.text
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty())
        })
        .collect();
    let mut faults = Vec::new();
    for (at, e) in &words {
        let text = e.text.as_deref().unwrap_or_default();
        if let Some(style) = &e.text_style
            && style.size < SMALLEST
        {
            faults.push(format!("{text:?} is {} points", style.size));
        }
        if let (Some(ink), Some(ground)) = (e.text_color, ground(&elements, *at))
            && !e.disabled
        {
            let (a, b) = (luminance(ink), luminance(ground));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            if ratio < CONTRAST {
                faults.push(format!("{text:?} has a contrast of {ratio:.2}"));
            }
        }
    }
    for (n, (_, a)) in words.iter().enumerate() {
        for (_, b) in &words[n + 1..] {
            let across = a.visible[0].max(b.visible[0])
                < (a.visible[0] + a.visible[2]).min(b.visible[0] + b.visible[2]) - 1.;
            let down = a.visible[1].max(b.visible[1])
                < (a.visible[1] + a.visible[3]).min(b.visible[1] + b.visible[3]) - 1.;
            if across && down && !a.path.starts_with(&b.path) && !b.path.starts_with(&a.path) {
                faults.push(format!("{:?} is drawn over {:?}", a.text, b.text));
            }
        }
    }
    faults
}

/// A dialog at the width it is given, wholly inside the window, its words
/// whole and readable and every one of its buttons whole and in sight.
fn dialog_faults(rt: &Runtime<App>, size: (f32, f32)) -> Vec<String> {
    let Some(surface) = find(rt, crate::dialog::SURFACE) else {
        return vec!["no dialog is drawn".into()];
    };
    let mut faults = clipping_faults(rt, &surface);
    faults.extend(legibility_faults(rt, std::slice::from_ref(&surface.path)));
    if !same(surface.rect[2], BUDGETS_DIALOG) {
        faults.push(format!("the dialog is {} wide", surface.rect[2]));
    }
    if !inside(surface.rect, [0., 0., size.0, size.1]) {
        faults.push(format!("the dialog leaves the window: {:?}", surface.rect));
    }
    let within = format!("{}/", surface.path);
    let mut buttons = 0;
    for e in live(rt)
        .iter()
        .filter(|e| e.path.starts_with(&within) && e.role == "button")
    {
        buttons += 1;
        let whole = e.visible == e.rect || {
            let [x, y, w, h] = e.visible;
            same(x, e.rect[0]) && same(y, e.rect[1]) && same(w, e.rect[2]) && same(h, e.rect[3])
        };
        // A button scrolled out of the dialog's body is reached by the
        // keyboard, which brings it into sight; the foot's are always in it.
        if e.visible[3] > 0. && !whole {
            faults.push(format!(
                "the button {:?} is cut: {:?} of {:?}",
                e.label, e.visible, e.rect
            ));
        }
        if e.visible[3] > 0. && !inside(e.rect, surface.rect) {
            faults.push(format!("the button {:?} leaves the dialog", e.label));
        }
    }
    if buttons < 2 {
        faults.push(format!("only {buttons} buttons are in the dialog"));
    }
    faults
}

/// The paths of the section's lines in sight in `pane`'s list.
fn media_lines(rt: &Runtime<App>, pane: u64) -> Vec<String> {
    let list = budgets::list_key(pane);
    let head = format!("{list}-head-media");
    let lines = format!("{list}-media-");
    live(rt)
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key == head || key.starts_with(&lines))
        })
        .map(|e| e.path)
        .collect()
}

/// The page's words whole in the pane, and the section's readable.
fn section_faults(rt: &Runtime<App>, holder: &ElementInfo, pane: u64) -> Vec<String> {
    let mut faults = clipping_faults(rt, holder);
    let lines = media_lines(rt, pane);
    if lines.len() < 3 {
        faults.push(format!(
            "only {} of the section's lines are in sight",
            lines.len()
        ));
    }
    faults.extend(legibility_faults(rt, &lines));
    faults
}

/// Every state at every reference size: what makes it that
/// state, the page's frame and order, and its words and dialog whole and
/// readable.
#[test]
fn every_media_state_draws_at_the_three_reference_sizes() {
    let mut faults = Vec::new();
    for (state, name) in State::ALL {
        for size in SIZES {
            let rt = drawn(state, size);
            let pane = pane_of(&rt);
            let holder = find(&rt, &pane_key(pane)).expect("the pane");
            let mut found = state_faults(&rt, state);
            found.extend(order_faults(&rt));
            found.extend(frame_faults(&rt, pane));
            if top(&rt).is_some() {
                found.extend(dialog_faults(&rt, size));
            } else {
                found.extend(section_faults(&rt, &holder, pane));
            }
            faults.extend(
                found
                    .into_iter()
                    .map(|fault| format!("{name} at {}x{}: {fault}", size.0, size.1)),
            );
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The first window's settings calls and media checks are recorded, not
/// sent, it is linked to the daemon, and its gate lets a real press
/// through. `state` is set up again over the link, and the calls so far
/// are forgotten.
fn recorded(rt: &mut Runtime<App>, state: State) {
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
        Shown::quiet(&mut s.data.media_check).calls = Some(Vec::new());
        *s.data.link = Link::Connected {
            modules: 5,
            ready: 5,
        };
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = Gate::settled(now);
    });
    settle(rt, 4);
    rt.update(move |s, _| {
        media(s, state);
        s.settings_reads.calls.as_mut().expect("recorded").clear();
    });
    settle(rt, 4);
}

fn checks(rt: &Runtime<App>) -> Vec<crate::source::spending_reads::media_check::Call> {
    rt.state.data.media_check.calls.clone().unwrap_or_default()
}

fn plans(rt: &Runtime<App>) -> usize {
    rt.state
        .settings_reads
        .calls
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|call| {
            matches!(
                call,
                crate::source::settings_reads::Request::LevelPlan { .. }
            )
        })
        .count()
}

fn applies(rt: &Runtime<App>) -> usize {
    rt.state
        .settings_reads
        .calls
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|call| {
            matches!(
                call,
                crate::source::settings_reads::Request::LevelApply { .. }
            )
        })
        .count()
}

/// Whether the control the keyboard is in is whole and in sight inside
/// `area`.
fn focus_in_sight(rt: &Runtime<App>, area: [f32; 4]) -> bool {
    focused(rt).is_some_and(|e| {
        e.rect[3] > 0.
            && same(e.visible[1], e.rect[1])
            && same(e.visible[3], e.rect[3])
            && same(e.visible[0], e.rect[0])
            && same(e.visible[2], e.rect[2])
            && inside(e.rect, area)
    })
}

fn focused_key(rt: &Runtime<App>) -> Option<String> {
    focused(rt).and_then(|e| e.key)
}

/// Everything the section does by pointer it does by keyboard alone, in
/// the smallest window and in a pane narrower than the narrowest
/// reference pane: Tab reaches Check an Alfonso…, with its ring and name, in
/// sight; Return opens it, Return on the Alfonso opens its menu and Return
/// picks the first, which reads the check once; Escape closes it and gives
/// the keyboard back. Add rule… opens the rule dialog and Escape leaves
/// the draft as it was. Space on an allowance's amount opens its facts. A
/// rule's Edit opens the dialog, Remove… stages the removal and opens
/// Review, which asks for one plan and applies nothing; Escape goes back
/// to the list, where the same place says Undo, and Undo brings the rule
/// back.
#[test]
fn the_section_and_its_dialogs_work_from_the_keyboard_alone() {
    for size in [(980., 640.), (800., 600.)] {
        let mut rt = drawn(State::Limits, size);
        recorded(&mut rt, State::Limits);
        let pane = pane_of(&rt);
        let holder = rect_of(&rt, &pane_key(pane)).expect("the pane");
        let window = [0., 0., size.0, size.1];
        let at = format!("{}x{}", size.0, size.1);
        let agent = ids(&rt.state).agent;

        let check = budget_media::check_key(pane);
        assert!(tab_to(&mut rt, &check, 80), "{at}: Tab never reaches Check");
        assert_eq!(ringed(&rt).as_deref(), Some(view::CHECK), "{at}");
        assert!(focus_in_sight(&rt, holder), "{at}: Check isn't in sight");
        push(&mut rt, Key::Enter);
        assert!(
            matches!(top(&rt), Some(Opened::Check(form)) if form.state == check_dialog::State::Choose),
            "{at}: Return didn't open Check a Fonso"
        );
        assert!(checks(&rt).is_empty(), "{at}: opening it read a check");
        assert!(
            tab_to(&mut rt, check_dialog::AGENT, 10),
            "{at}: Tab never reaches the Fonso"
        );
        assert!(focus_in_sight(&rt, window), "{at}");
        push(&mut rt, Key::Enter);
        settle(&mut rt, 3);
        assert!(
            rect_of(&rt, crate::ui::picker::PANEL).is_some(),
            "{at}: Return didn't open the Fonsos"
        );
        push(&mut rt, Key::Enter);
        let read = checks(&rt);
        assert_eq!(read.len(), 1, "{at}: picking a Fonso reads one check");
        assert_eq!(
            read[0].asked,
            CheckParams::new(&agent, None).expect("a choice"),
            "{at}"
        );
        push(&mut rt, Key::Escape);
        assert!(top(&rt).is_none(), "{at}: Escape left the check open");
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some(check.as_str()),
            "{at}: the keyboard isn't back on Check"
        );

        let add = budget_media::add_key(pane);
        assert!(
            tab_to(&mut rt, &add, 10),
            "{at}: Tab never reaches Add rule…"
        );
        assert_eq!(ringed(&rt).as_deref(), Some(view::ADD_RULE), "{at}");
        push(&mut rt, Key::Enter);
        assert!(
            matches!(top(&rt), Some(Opened::Media(_))),
            "{at}: Return didn't open the rule dialog"
        );
        push(&mut rt, Key::Escape);
        assert!(top(&rt).is_none(), "{at}: Escape left the rule dialog open");
        assert!(budget_media::record(&rt.state).is_none(), "{at}");
        assert_eq!(focused_key(&rt).as_deref(), Some(add.as_str()), "{at}");

        let usage = budget_media::usage_key(pane, ONE_OFF);
        assert!(
            tab_to(&mut rt, &usage, 10),
            "{at}: Tab never reaches the amount"
        );
        assert!(
            focus_in_sight(&rt, holder),
            "{at}: the amount isn't in sight"
        );
        assert!(
            ringed(&rt).is_some_and(|label| label.ends_with("$0.32 left")),
            "{at}: {:?}",
            ringed(&rt)
        );
        push(&mut rt, Key::Text(" ".into()));
        assert!(
            matches!(top(&rt), Some(Opened::Facts { rule, .. }) if rule == ONE_OFF),
            "{at}: Space didn't open the facts"
        );
        push(&mut rt, Key::Escape);
        assert!(top(&rt).is_none(), "{at}: Escape left the facts open");

        let slot = budget_media::slot_key(pane, SPEECH);
        assert!(tab_to(&mut rt, &slot, 20), "{at}: Tab never reaches Edit");
        assert!(focus_in_sight(&rt, holder), "{at}: Edit isn't in sight");
        assert_eq!(
            ringed(&rt).as_deref(),
            Some("Edit Everyone \u{b7} Speech"),
            "{at}"
        );
        push(&mut rt, Key::Enter);
        assert!(
            budget_edit::editors(&rt.state)
                .media()
                .is_some_and(|dialog| dialog.rule.as_deref() == Some(SPEECH)),
            "{at}: Return didn't open the rule"
        );
        assert!(
            tab_to(&mut rt, media_dialog::REMOVE, 12),
            "{at}: Tab never reaches Remove…"
        );
        assert!(focus_in_sight(&rt, window), "{at}");
        push(&mut rt, Key::Enter);
        assert!(
            matches!(top(&rt), Some(Opened::Review { .. })),
            "{at}: Remove… didn't open the review"
        );
        assert_eq!(plans(&rt), 1, "{at}: the review asks for one plan");
        push(&mut rt, Key::Escape);
        assert!(top(&rt).is_none(), "{at}: Escape left the review open");
        let speech = section(&rt)
            .rows
            .into_iter()
            .find(|row| row.id == SPEECH)
            .expect("the rule stays listed");
        assert!(matches!(speech.slot, Slot::Undo(Ok(()))), "{at}");
        assert!(
            tab_back_to(&mut rt, &slot, 40) || tab_to(&mut rt, &slot, 40),
            "{at}: the keyboard never reaches Undo"
        );
        assert_eq!(
            ringed(&rt).as_deref(),
            Some("Undo Everyone \u{b7} Speech"),
            "{at}"
        );
        push(&mut rt, Key::Enter);
        assert!(
            budget_media::record(&rt.state).is_none(),
            "{at}: Undo didn't bring the rule back"
        );
        assert_eq!(applies(&rt), 0, "{at}: the keyboard applied");
        assert_eq!(checks(&rt).len(), 1, "{at}: a check was read again");
    }
}

/// A control that can't act is drawn off, says why after its name, takes
/// no keyboard stop and does nothing when pressed: Check an Alfonso…
/// under an older Spending Tracker's status, which has no media list; and
/// Add rule… and every Edit before the accepted settings are read, while
/// Check an Alfonso… stays on.
#[test]
fn controls_that_are_off_say_why_and_do_nothing() {
    use alfonso_core::wire::spend_limits::Sent;

    let mut rt = drawn(State::Limits, (1280., 800.));
    recorded(&mut rt, State::Limits);
    let pane = pane_of(&rt);
    rt.update(|s, _| {
        Shown::apply(&mut s.data.spending, |held| {
            if let Some(Ok(read)) = held.read.as_mut() {
                read.status.media = Sent::Absent;
            }
            true
        });
    });
    settle(&mut rt, 4);
    let check = budget_media::check_key(pane);
    let off = find(&rt, &check).expect("Check a Fonso… is drawn");
    assert!(off.disabled, "Check a Fonso… is on with no media list");
    assert_eq!(
        off.label.as_deref(),
        Some(format!("{}, {}", view::CHECK, list::CHECK_NOT_OFFERED).as_str())
    );
    assert!(
        !tab_to(&mut rt, &check, 80),
        "the keyboard stops on a control that is off"
    );
    click(&mut rt, off.rect);
    settle(&mut rt, 3);
    assert!(top(&rt).is_none() && checks(&rt).is_empty());
    // The saved rules are still listed, with no amounts, and can be edited.
    let shown = section(&rt);
    assert_eq!(shown.rows.len(), 6);
    assert!(shown.rows.iter().all(|row| row.balance.is_none()));
    assert!(shown.default_row.is_none());
    assert!(
        find(&rt, &budget_media::add_key(pane)).is_some_and(|e| !e.disabled),
        "Add rule… is off"
    );

    // The status's list back, and the accepted settings gone.
    let mut rt = drawn(State::Limits, (1280., 800.));
    recorded(&mut rt, State::Limits);
    rt.update(|s, _| {
        Shown::apply(&mut s.data.settings, |state| {
            state
                .show_pairs
                .remove(&alfonso_core::panes::spending::settings::key())
                .is_some()
        });
    });
    settle(&mut rt, 4);
    let shown = section(&rt);
    let why = shown.add.expect_err("the list can't change unread");
    let add = find(&rt, &budget_media::add_key(pane)).expect("Add rule… is drawn");
    assert!(add.disabled);
    assert_eq!(
        add.label.as_deref(),
        Some(format!("{}, {why}", view::ADD_RULE).as_str())
    );
    let slot = find(&rt, &budget_media::slot_key(pane, SPEECH)).expect("the rule's Edit");
    assert!(slot.disabled);
    let said = slot.label.clone().unwrap_or_default();
    assert!(
        said.starts_with("Edit Everyone \u{b7} Speech, ") && said.len() > 30,
        "{said:?}"
    );
    for rect in [add.rect, slot.rect] {
        click(&mut rt, rect);
        settle(&mut rt, 3);
    }
    assert!(top(&rt).is_none(), "an off control opened a dialog");
    assert!(budget_media::record(&rt.state).is_none());
    assert_eq!(plans(&rt), 0);
    let check = find(&rt, &check).expect("Check a Fonso…");
    assert!(!check.disabled, "the status's list is the check's support");
    assert!(tab_to(&mut rt, &budget_media::check_key(pane), 80));
}

/// What a screen reader says of the section and its dialogs: every control
/// has a name, a rule's row says its name, terms and what is left, the
/// default row what applies, a review each side and what it means, a
/// rule's facts each figure, and a check each kind's decision.
#[test]
fn what_a_screen_reader_says_of_the_section_and_its_dialogs() {
    let mut faults = Vec::new();
    for (state, name) in State::ALL {
        let rt = drawn(state, (1280., 800.));
        let pane = pane_of(&rt);
        let mut areas = vec![find(&rt, &pane_key(pane)).expect("the pane").path];
        areas.extend(find(&rt, crate::dialog::SURFACE).map(|e| e.path));
        for e in live(&rt).iter().filter(|e| {
            e.focusable
                && whole_height(e)
                && areas
                    .iter()
                    .any(|area| e.path.starts_with(&format!("{area}/")))
        }) {
            if e.label
                .as_deref()
                .is_none_or(|label| label.trim().is_empty())
            {
                faults.push(format!("{name}: {:?} ({}) has no name", e.key, e.role));
            }
        }
        let mut say = |words: String| {
            if !says(&rt, &words) {
                faults.push(format!("{name}: nothing says {words:?}"));
            }
        };
        let shown = section(&rt);
        match state {
            State::Limits => {
                if let Some(default) = &shown.default_row {
                    say(format!(
                        "{}. {}. {}.",
                        default.title, default.terms, default.line
                    ));
                }
                for row in shown.rows.iter().take(3) {
                    say(format!("{}. {}.", row.title, row.terms));
                    say(format!("Edit {}", row.title));
                    if let Some(balance) = &row.balance {
                        say(format!("{}, {}", row.title, balance.left));
                    }
                }
            }
            State::ReviewMedia | State::TopReview | State::Remove => {
                for review in budget_media::reviews(&rt.state) {
                    say(format!(
                        "{}. Current: {}. New: {}.",
                        review.title, review.current, review.new
                    ));
                    say(review.consequences.join(" "));
                }
            }
            State::Overlap => say(format!("{}: $6.00", view::LEFT_TODAY)),
            State::Blocked => say(format!("{}: $1.32", view::LEFT_THIS_MONTH)),
            State::Check => {
                let (saved, people) = saved_and_people(&rt);
                if let Some(Opened::Check(form)) = top(&rt)
                    && let check_dialog::State::Shown { check, .. } = &form.state
                {
                    for row in check_view::view(check, saved.as_ref(), &people.roster()).rows {
                        say(format!(
                            "{}: {}",
                            row.label,
                            row.decision.unwrap_or_default()
                        ));
                    }
                }
            }
            State::New | State::AskAll => say(media_words::ASKS.to_owned()),
            _ => {}
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Tab stops inside the dialog on top: each, as the keyboard reaches it,
/// is whole and in sight in the dialog, and Tab comes round to the first.
fn dialog_tab_faults(rt: &mut Runtime<App>) -> Vec<String> {
    let Some(surface) = find(rt, crate::dialog::SURFACE) else {
        return vec!["no dialog is drawn".into()];
    };
    let mut faults = Vec::new();
    let mut stops: Vec<Option<String>> = Vec::new();
    for _ in 0..24 {
        push(rt, Key::Tab);
        let Some(e) = focused(rt) else {
            faults.push("Tab leaves the keyboard nowhere".into());
            break;
        };
        if !e.path.starts_with(&format!("{}/", surface.path)) {
            faults.push(format!("Tab leaves the dialog for {:?}", e.key));
            break;
        }
        if !focus_in_sight(rt, surface.rect) {
            faults.push(format!(
                "{:?} isn't whole in sight: {:?} of {:?}",
                e.label, e.visible, e.rect
            ));
        }
        let stop = e.key.clone().or(e.label.clone());
        if stops.first() == Some(&stop) {
            return faults;
        }
        stops.push(stop);
    }
    faults.push(format!("Tab never comes round: {stops:?}"));
    faults
}

/// The page's controls of the section, as the keyboard steps through them
/// from the top: each reached, whole and in sight in the pane.
fn section_tab_faults(rt: &mut Runtime<App>, pane: u64) -> Vec<String> {
    let holder = rect_of(rt, &pane_key(pane)).expect("the pane");
    let shown = section(rt);
    let mut wanted = vec![budget_media::check_key(pane), budget_media::add_key(pane)];
    for row in &shown.rows {
        wanted.push(budget_media::slot_key(pane, &row.id));
        if row.balance.is_some() {
            wanted.push(budget_media::usage_key(pane, &row.id));
        }
    }
    let mut faults = Vec::new();
    let mut reached = Vec::new();
    for _ in 0..120 {
        push(rt, Key::Tab);
        let Some(key) = focused_key(rt) else { continue };
        if wanted.contains(&key) && !reached.contains(&key) {
            if !focus_in_sight(rt, holder) {
                faults.push(format!("{key} isn't whole in sight when reached"));
            }
            reached.push(key);
        }
        if reached.len() == wanted.len() {
            return faults;
        }
    }
    let missed: Vec<&String> = wanted.iter().filter(|key| !reached.contains(key)).collect();
    faults.push(format!("Tab never reaches {missed:?}"));
    faults
}

/// In the smallest window and in a pane narrower than the narrowest
/// reference pane, every state is whole: no words cut in the page or in a
/// dialog, its edges and buttons included, and every control in reach of
/// the keyboard, whole and in sight when reached. Below 728 points of pane
/// width a rule's amounts and Edit go under its name.
#[test]
fn in_the_smallest_window_and_a_narrower_pane_nothing_is_cut_and_all_is_reached() {
    let mut faults = Vec::new();
    for size in [(980., 640.), (800., 600.)] {
        for (state, name) in State::ALL {
            let mut rt = drawn(state, size);
            let pane = pane_of(&rt);
            let holder = find(&rt, &pane_key(pane)).expect("the pane");
            let narrow = size.0 < 900.;
            let lay = budgets::layout(holder.rect[2]);
            if narrow != (holder.rect[2] < BUDGETS_COMPACT_MIN && lay.wrapped) {
                faults.push(format!(
                    "{name} at {size:?}: the pane is {} wide",
                    holder.rect[2]
                ));
            }
            let mut found = if top(&rt).is_some() {
                let mut found = dialog_faults(&rt, size);
                found.extend(dialog_tab_faults(&mut rt));
                found
            } else {
                let mut found = section_faults(&rt, &holder, pane);
                found.extend(section_tab_faults(&mut rt, pane));
                found
            };
            if narrow && state == State::Limits {
                // The first rule's amount and Edit sit under its name.
                let title = section(&rt).rows[0].title.clone();
                let name_at = live(&rt)
                    .into_iter()
                    .find(|e| e.text.as_deref() == Some(title.as_str()))
                    .map(|e| e.rect);
                let to = format!("analytics-scroll-{pane}");
                rt.update(move |_, tx| tx.scroll_to_instant(to, 0., 0.));
                settle(&mut rt, 3);
                for key in [
                    budget_media::usage_key(pane, ONE_OFF),
                    budget_media::slot_key(pane, ONE_OFF),
                ] {
                    match (name_at, rect_of(&rt, &key)) {
                        (Some(name), Some(at)) if at[1] >= name[1] + name[3] - 0.5 => {}
                        other => found.push(format!("{key} isn't under the name: {other:?}")),
                    }
                }
            }
            faults.extend(
                found
                    .into_iter()
                    .map(|fault| format!("{name} at {}x{}: {fault}", size.0, size.1)),
            );
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Long names give way in the section's rows and in the dialogs at every
/// reference size and in a narrower pane: the name shortens, the amounts
/// and Edit stay whole inside the pane, and the row still says the whole
/// name; a dialog's choices shorten inside it.
#[test]
fn long_names_give_way_in_the_section_and_its_dialogs() {
    let mut faults = Vec::new();
    for size in SIZES.into_iter().chain([(800., 600.)]) {
        for state in [State::Limits, State::TopUp, State::Check, State::Overlap] {
            let mut rt = window_of(size);
            rt.update(move |s, _| long_names(s, state));
            settle(&mut rt, 6);
            let at = format!("{state:?} at {}x{}", size.0, size.1);
            let pane = pane_of(&rt);
            // The sixth tab can push the first allowance below the fold.
            // Reach it as a keyboard user does before measuring the row.
            if state == State::Limits {
                let key = budget_media::usage_key(pane, ONE_OFF);
                assert!(
                    tab_to(&mut rt, &key, 80),
                    "{at}: Tab missed the first amount"
                );
                assert!(
                    find(&rt, &key).is_some_and(|e| whole_height(&e)),
                    "{at}: the focused amount is not visible"
                );
            }
            let area = match find(&rt, crate::dialog::SURFACE) {
                Some(surface) => surface,
                None => find(&rt, &pane_key(pane)).expect("the pane"),
            };
            let within = format!("{}/", area.path);
            let mut named = 0;
            for e in live(&rt).iter().filter(|e| {
                whole_height(e)
                    && e.path.starts_with(&within)
                    && e.text.as_deref().is_some_and(|text| text.contains(LONG))
            }) {
                named += 1;
                if !across_inside(e.visible, area.rect) || (e.text_cut && !e.truncate && !e.wrap) {
                    faults.push(format!("{at}: {:?} leaves its place", e.text));
                }
            }
            if named == 0 {
                faults.push(format!("{at}: no long name is in sight"));
            }
            if state == State::Limits {
                let rows = section(&rt).rows;
                assert!(rows.len() >= 3, "{at}: missing named rules");
                for row in rows.iter().take(3) {
                    let edit = budget_media::slot_key(pane, &row.id);
                    assert!(tab_to(&mut rt, &edit, 12), "{at}: Tab missed {edit}");
                    for key in [edit, budget_media::usage_key(pane, &row.id)] {
                        let Some(e) = find(&rt, &key).filter(whole_height) else {
                            faults.push(format!("{at}: {key} isn't in sight on its row"));
                            continue;
                        };
                        if !same(e.visible[0], e.rect[0])
                            || !same(e.visible[2], e.rect[2])
                            || !across_inside(e.rect, area.rect)
                        {
                            faults.push(format!("{at}: {key} is cut or leaves the pane"));
                        }
                    }
                    if row.title.contains(LONG) && !says(&rt, &row.title) {
                        faults.push(format!("{at}: nothing says {:?} whole", row.title));
                    }
                }
            } else {
                faults.extend(
                    dialog_faults(&rt, size)
                        .into_iter()
                        .filter(|fault| !fault.contains("is cut short"))
                        .map(|fault| format!("{at}: {fault}")),
                );
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The earlier published status (`budget-media-v1.2`), whose one-off row
/// carries no start, in place of the one the first window reads.
fn early_status(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let ids = ids(s);
        let reply = wrapped(&named(
            include_bytes!("../../../fixtures/budget-media-v1.2/status.reply.json"),
            &ids,
        ));
        let status = read_status(&serde_json::from_slice(&reply).expect("a status"));
        Shown::apply(&mut s.data.spending, |held| {
            if let Some(Ok(read)) = held.read.as_mut() {
                read.status = status;
            }
            true
        });
    });
    settle(rt, 4);
}

/// Before the Spending Tracker sent a one-off amount's start
/// (`budget-media-v1.2`), its balance can't be matched to the saved rule:
/// the list shows its terms with a dash and no bar, the rule dialog and
/// the review of a new total say the start stays but not what is counted
/// or left, and Check an Alfonso names the rule with no amount left. The
/// other allowances keep theirs.
#[test]
fn before_the_published_start_a_one_off_amount_never_says_what_is_left() {
    let size = (1280., 800.);
    let mut rt = drawn(State::Limits, size);
    early_status(&mut rt);
    let pane = pane_of(&rt);
    let rows = section(&rt).rows;
    let videos = rows.iter().find(|row| row.id == ONE_OFF).expect("listed");
    assert!(videos.balance.is_none() && videos.unavailable, "{videos:?}");
    assert!(
        rows.iter()
            .filter(|row| [MONTHLY, DAILY].contains(&row.id.as_str()))
            .all(|row| row.balance.is_some())
    );
    assert!(rect_of(&rt, &budget_media::usage_key(pane, ONE_OFF)).is_none());
    assert!(!shows(&rt, "$0.32"), "the one-off amount says what is left");
    assert!(
        says(&rt, &format!("{}. {}. ", videos.title, videos.terms)),
        "the row says its terms"
    );
    assert!(
        live(&rt).iter().all(|e| !e
            .label
            .as_deref()
            .is_some_and(|label| label.starts_with(&videos.title) && label.contains("left"))),
        "the row says what is left"
    );

    for state in [State::TopUp, State::TopReview] {
        let mut rt = drawn(state, size);
        early_status(&mut rt);
        let words = match state {
            State::TopUp => note_of(&rt),
            _ => budget_media::reviews(&rt.state)
                .into_iter()
                .flat_map(|review| review.consequences)
                .collect::<Vec<_>>()
                .join(" "),
        };
        assert_eq!(words, media_words::SAME_START, "{state:?}");
        let surface = find(&rt, crate::dialog::SURFACE).expect("the dialog");
        let within = format!("{}/", surface.path);
        for unsaid in ["already counts", "left"] {
            let said = live(&rt).into_iter().find(|e| {
                e.path.starts_with(&within)
                    && [&e.text, &e.label]
                        .into_iter()
                        .flatten()
                        .any(|words| words.contains(unsaid))
            });
            assert!(said.is_none(), "{state:?} says {unsaid:?}: {said:?}");
        }
    }

    let mut rt = drawn(State::Check, size);
    early_status(&mut rt);
    rt.update(|s, _| {
        let ids = ids(s);
        let asked = CheckParams::new(&ids.agent, Some(&ids.project)).expect("a choice");
        let reply = wrapped(&named(
            include_bytes!("../../../fixtures/budget-media-v1.2/media-check.reply.json"),
            &ids,
        ));
        let check = wire::media_check_reply(&reply, &asked)
            .expect("the earlier check reads")
            .0;
        let basis = Basis::now(s);
        let window = s.windows.first_id();
        if let Some(Dialog::Budget(opened)) = &mut *s.windows.get_mut(window).dialog
            && let Opened::Check(form) = &mut **opened
        {
            form.state = CheckState::Shown {
                check: Box::new(check),
                basis,
            };
        }
    });
    settle(&mut rt, 4);
    let (saved, people) = saved_and_people(&rt);
    let Some(Opened::Check(form)) = top(&rt) else {
        panic!("Check a Fonso is on top")
    };
    let CheckState::Shown { check, .. } = &form.state else {
        panic!("the earlier check is shown")
    };
    let shown = check_view::view(check, saved.as_ref(), &people.roster());
    let video = shown
        .rows
        .iter()
        .find(|row| row.label == "Video")
        .and_then(|row| row.decision.clone())
        .expect("Video names its rule");
    assert!(
        video.contains(&videos.terms) && !video.contains("left"),
        "{video:?}"
    );
    assert!(shows(&rt, &video));
    assert!(
        !shows(&rt, "$0.32"),
        "the check says what the one-off has left"
    );
    assert!(
        shown
            .captions
            .iter()
            .any(|caption| caption.contains("$1.32 left")),
        "the shared allowance keeps its amount: {:?}",
        shown.captions
    );
}
