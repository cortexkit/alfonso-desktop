//! The thirteen states of Budgets, drawn at the
//! three reference sizes (980×640 compact, 1280×800 and 1728×1080
//! regular). Each is checked for what makes it that state and for the
//! page's frame: the title and tabs pinned over the list, the rows'
//! amounts under their periods, the dialogs at their width, the bar
//! pinned under the list, and no words clipped. Then the page by keyboard
//! alone and by pointer, the names a screen reader says, long names, and
//! a pane narrower than the narrowest reference pane.

use alfonso_core::panes::spending::settings as limits;
use alfonso_core::panes::spending::{self as rules, Scope, computers, review as words, sync};
use rune::runtime::ElementInfo;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::super::{budget_draw, budget_edit, budgets};
use super::{LONG, State, WORKSHOP_DESK, approved, long_names};
use crate::dialog::{Dialog, budget as dialogs};
use crate::holder::pane_key;
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::source::settings_reads::Request;
use crate::state::{App, FIRST};
use crate::ui::scale::{BUDGETS_COMPACT_MIN, BUDGETS_DIALOG};

/// The reference window sizes: the first is compact, the others regular.
pub(in crate::panes::analytics) const SIZES: [(f32, f32); 3] =
    [(980., 640.), (1280., 800.), (1728., 1080.)];

fn drawn(state: State, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| approved(s, state));
    settle(&mut rt, 6);
    rt
}

fn pane_of(rt: &Runtime<App>) -> u64 {
    budget_edit::pane_of(&rt.state, rt.state.windows.first_id()).expect("Analytics is shown")
}

pub(in crate::panes::analytics) fn live(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

pub(in crate::panes::analytics) fn find(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    live(rt).into_iter().find(|e| e.key.as_deref() == Some(key))
}

pub(in crate::panes::analytics) fn shows(rt: &Runtime<App>, words: &str) -> bool {
    live(rt)
        .iter()
        .any(|e| e.text.as_deref().is_some_and(|text| text.contains(words)))
}

pub(in crate::panes::analytics) fn focused(rt: &Runtime<App>) -> Option<ElementInfo> {
    live(rt).into_iter().find(|e| e.focused)
}

pub(in crate::panes::analytics) fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 3);
}

pub(in crate::panes::analytics) fn push(rt: &mut Runtime<App>, key: Key) {
    press(rt, key, Mods::default());
}

pub(in crate::panes::analytics) fn same(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.
}

pub(in crate::panes::analytics) fn right(rect: [f32; 4]) -> f32 {
    rect[0] + rect[2]
}

/// Whether `inner` lies across inside `outer`, to within half a point.
pub(in crate::panes::analytics) fn across_inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5 && right(inner) <= right(outer) + 0.5
}

/// Whether `inner` lies inside `outer`, to within half a point.
pub(in crate::panes::analytics) fn inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    across_inside(inner, outer)
        && inner[1] >= outer[1] - 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

/// Whether the whole of `e`'s height is in sight: a list scrolled past it
/// cuts it by height, which isn't clipping.
pub(in crate::panes::analytics) fn whole_height(e: &ElementInfo) -> bool {
    e.rect[3] > 0. && e.visible[3] >= e.rect[3] - 0.5
}

#[test]
fn analytics_shortcuts_and_missing_amounts_have_readable_contrast() {
    use crate::palette::{Palette, Theme};

    let mut faint = Vec::new();
    for (name, theme) in [("light", Theme::DEFAULT_LIGHT), ("warm", Theme::WARM_LIGHT)] {
        let mut rt = window_of((1280., 800.));
        rt.update(move |s, _| {
            *s.palette = Palette::of(&theme);
            super::stage(s, super::Sample::Gaps);
        });
        settle(&mut rt, 6);
        let p = &rt.state.palette;
        let elements = live(&rt);
        let pane = pane_of(&rt);
        let check =
            |text: &str, background: rune::Color, area: [f32; 4], faint: &mut Vec<String>| {
                let mut found = false;
                for e in elements
                    .iter()
                    .filter(|e| e.text.as_deref() == Some(text) && inside(e.rect, area))
                {
                    found = true;
                    let a = e.text_color.expect("drawn text has a colour").luminance();
                    let b = background.luminance();
                    let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    if ratio < 4.5 {
                        faint.push(format!("{name} {text}: {ratio:.2}:1"));
                    }
                }
                assert!(found, "{name}: {text} was not drawn");
            };
        for (index, label) in [
            "Overview",
            "Explore",
            "Runs",
            "Plans and quota",
            "Scores",
            "Budgets",
        ]
        .into_iter()
        .enumerate()
        {
            let rect = rect_of(&rt, &format!("analytics-{pane}-tab-{index}")).unwrap();
            let ground = if label == "Budgets" {
                p.sheet
            } else {
                p.sheet_2
            };
            check(label, ground, rect, &mut faint);
            check(&(index + 1).to_string(), ground, rect, &mut faint);
        }
        let panel = rect_of(&rt, &pane_key(pane)).unwrap();
        check(
            "Today · This total couldn’t be read.",
            p.sheet_2,
            panel,
            &mut faint,
        );
        check(computers::AMOUNT_UNREAD, p.raised, panel, &mut faint);
        check("—", p.raised, panel, &mut faint);
    }
    assert!(faint.is_empty(), "{}", faint.join(", "));
}

/// The Budgets dialog on top of the first window, if any.
fn dialog(rt: &Runtime<App>) -> Option<&dialogs::Opened> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Budget(opened)) => Some(opened),
        _ => None,
    }
}

/// What makes `state` that state, as it is drawn.
fn state_faults(rt: &Runtime<App>, state: State) -> Vec<String> {
    let mut faults = Vec::new();
    let mut need = |words: &str| {
        if !shows(rt, words) {
            faults.push(format!("{words:?} is not drawn"));
        }
    };
    let raise = format!(
        "All paid usage \u{b7} {}: $12.00 \u{2192} $20.00",
        rules::DAILY_LIMIT
    );
    match state {
        State::Home => {
            for words in [
                "All paid usage",
                computers::ACROSS_COMPUTERS,
                computers::BY_COMPUTER,
                computers::THIS_COMPUTER,
                "Workshop Desk",
            ] {
                need(words);
            }
        }
        State::One => need("All paid usage"),
        State::Details => {
            for words in [
                computers::CHARGED,
                computers::HELD,
                computers::ESTIMATED,
                computers::DETAILS_NOTE,
            ] {
                need(words);
            }
        }
        State::Edit | State::Agent => {
            need(words::DAILY_FIELD);
            need(words::MONTHLY_FIELD);
            need(&words::unsaved(1));
        }
        State::Draft => {
            need(&words::unsaved(1));
            need(&raise);
        }
        State::Review => {
            for words in [
                &words::title(1),
                words::THIS_COMPUTER_ONLY,
                words::CURRENT,
                words::NEW,
                "$12.00",
                "$20.00",
            ] {
                need(words);
            }
        }
        State::Rules => {
            for words in [
                words::RULES_TITLE,
                words::AT_A_LIMIT,
                words::REFUSE,
                words::ASK_FIRST,
                words::WHEN_UNREACHABLE,
                words::KEEP_GOING,
                words::STOP_PAID_WORK,
            ] {
                need(words);
            }
        }
        State::Rollover => {
            need("still counts this month, but not today.");
            need("Not all computers are included today");
        }
        State::Waiting => {
            need(computers::NO_REPORT_YET);
            need("The total does not include Portable.");
            need("Not all computers are included");
        }
        State::Stop => {
            need(sync::NOT_SYNCED);
            need(sync::STOPPED_UNTIL_SYNC);
        }
        State::Settings => need("Analytics \u{2197}"),
        State::Lower => {}
    }
    if state == State::Settings {
        if rt.state.view_of(FIRST).id != crate::views::SETTINGS_PLACE {
            faults.push("Settings is not shown".into());
        }
        return faults;
    }
    let pane = pane_of(rt);
    // Scrolling to Alfonsos can unmount the summary above the list.
    let across = !matches!(state, State::One | State::Rollover | State::Waiting);
    if !matches!(state, State::Agent | State::Lower)
        && across != shows(rt, computers::ACROSS_COMPUTERS)
    {
        faults.push(format!("Across computers should show: {across}"));
    }
    let field = |scope: &Scope, at| budget_edit::field_key(pane, scope, at);
    let keyboard = focused(rt).and_then(|e| e.key);
    match state {
        State::Edit => {
            if keyboard != Some(field(&Scope::Overall, budget_edit::DAY)) {
                faults.push(format!("the day field hasn't the keyboard: {keyboard:?}"));
            }
        }
        State::Agent => {
            let agent = crate::rail::order(&rt.state.model, None)[1].id.clone();
            if keyboard != Some(field(&Scope::Alfonso(agent), budget_edit::MONTH)) {
                faults.push(format!("the month field hasn't the keyboard: {keyboard:?}"));
            }
        }
        _ => {}
    }
    if matches!(state, State::Agent | State::Lower) {
        let scroller = rect_of(rt, &super::super::scroll_key(pane)).expect("the list");
        match rect_of(rt, &budgets::heading_key(pane, "alfonsos")) {
            Some(head) if same(head[1], scroller[1]) => {}
            other => faults.push(format!("the Fonsos aren't at the list's top: {other:?}")),
        }
    }
    if state == State::Details {
        let details = find(rt, &budgets::details_key(pane, WORKSHOP_DESK));
        if details.and_then(|e| e.expanded) != Some(true) {
            faults.push("Workshop Desk's Details aren't open".into());
        }
    }
    let bar = matches!(
        state,
        State::Edit | State::Agent | State::Draft | State::Review
    );
    if bar != rect_of(rt, &budget_draw::review_key(pane)).is_some() {
        faults.push(format!("the bar under the list should show: {bar}"));
    }
    let open = match dialog(rt) {
        Some(dialogs::Opened::Review { .. }) => Some(State::Review),
        Some(dialogs::Opened::Rules { .. }) => Some(State::Rules),
        // The media dialogs are none of the states these scenes draw.
        Some(_) | None => None,
    };
    if open != Some(state).filter(|state| matches!(state, State::Review | State::Rules)) {
        faults.push(format!("the dialog open is {open:?}"));
    }
    faults
}

/// The title over the six tabs on one line, and Budget rules… at that
/// line's end, all inside the pane and above the scrolling list.
pub(in crate::panes::analytics) fn frame_faults(rt: &Runtime<App>, pane: u64) -> Vec<String> {
    let mut faults = Vec::new();
    let holder = rect_of(rt, &pane_key(pane)).expect("the pane");
    let scroller = rect_of(rt, &super::super::scroll_key(pane)).expect("the list");
    let tabs: Vec<[f32; 4]> = (0..6)
        .filter_map(|at| rect_of(rt, &format!("analytics-{pane}-tab-{at}")))
        .collect();
    if tabs.len() != 6 {
        return vec![format!("{} of the six tabs are drawn", tabs.len())];
    }
    let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.;
    if !tabs.iter().all(|tab| same(middle(*tab), middle(tabs[0]))) {
        faults.push(format!("the tabs are not on one line: {tabs:?}"));
    }
    if !tabs.windows(2).all(|two| two[1][0] >= right(two[0]) - 0.5) {
        faults.push(format!("the tabs overlap: {tabs:?}"));
    }
    let label = find(rt, &format!("analytics-{pane}-tab-5")).and_then(|e| e.label);
    if label.as_deref() != Some("Budgets") {
        faults.push(format!("the sixth tab says {label:?}"));
    }
    let title = live(rt)
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Analytics") && inside(e.rect, holder));
    match title {
        Some(title) if title.rect[1] + title.rect[3] <= tabs[0][1] + 0.5 => {}
        other => faults.push(format!(
            "the title isn't over the tabs: {:?}",
            other.map(|e| e.rect)
        )),
    }
    match rect_of(rt, &budget_draw::rules_key(pane)) {
        Some(button)
            if (middle(button) - middle(tabs[0])).abs() < tabs[0][3] / 2.
                && button[0] >= right(*tabs.last().unwrap()) - 0.5
                && inside(button, holder) => {}
        other => faults.push(format!("Budget rules… isn't at the tabs' end: {other:?}")),
    }
    for (at, tab) in tabs.iter().enumerate() {
        if !inside(*tab, holder) || tab[1] + tab[3] > scroller[1] + 0.5 {
            faults.push(format!("tab {at} is not inside the pane over the list"));
        }
    }
    faults
}

/// Each bar as wide as its amount column, with its right edge under its
/// period's name over the section (none over a wrapped row), and every
/// Edit budget at one right edge.
fn column_faults(rt: &Runtime<App>, pane: u64, width: f32) -> Vec<String> {
    let lay = budgets::layout(width);
    let list = &budgets::list_key(pane);
    let elements = live(rt);
    let keyed = |suffix: &'static str| {
        elements.iter().filter(move |e| {
            whole_height(e)
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with(list.as_str()) && key.ends_with(suffix))
        })
    };
    let mut faults = Vec::new();
    let mut bars = 0;
    for (suffix, period) in [
        ("-day-bar", rules::TODAY),
        ("-month-bar", rules::THIS_MONTH),
    ] {
        for bar in keyed(suffix) {
            bars += 1;
            let key = bar.key.as_deref().unwrap_or_default();
            if !same(bar.rect[2], lay.amount) {
                faults.push(format!("{key} is {} wide, not {}", bar.rect[2], lay.amount));
            }
            if lay.wrapped {
                continue;
            }
            let over = elements
                .iter()
                .filter(|e| e.text.as_deref() == Some(period) && e.rect[1] < bar.rect[1])
                .max_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
            match over {
                Some(name) if same(right(name.rect), right(bar.rect)) => {}
                other => faults.push(format!(
                    "{key} ends at {}, under {period:?} ending at {:?}",
                    right(bar.rect),
                    other.map(|e| right(e.rect))
                )),
            }
        }
    }
    if bars == 0 {
        faults.push("no row's bar is in sight".into());
    }
    let ends: Vec<f32> = keyed("-edit").map(|e| right(e.rect)).collect();
    if !lay.wrapped && !ends.iter().all(|end| same(*end, ends[0])) {
        faults.push(format!("the Edit budget buttons end at {ends:?}"));
    }
    faults
}

/// Words cut off inside `area` (a pane or a dialog): each text in sight
/// must be whole, inside the area across and not shortened.
pub(in crate::panes::analytics) fn clipping_faults(
    rt: &Runtime<App>,
    area: &ElementInfo,
) -> Vec<String> {
    let within = format!("{}/", area.path);
    let mut faults = Vec::new();
    let mut checked = 0;
    for e in live(rt).iter().filter(|e| {
        e.path.starts_with(&within)
            && whole_height(e)
            && e.text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
    }) {
        checked += 1;
        let text = e.text.as_deref().unwrap_or_default();
        if !same(e.visible[0], e.rect[0]) || !same(e.visible[2], e.rect[2]) {
            faults.push(format!(
                "{text:?} is clipped: {:?} of {:?}",
                e.visible, e.rect
            ));
        }
        if e.text_cut {
            faults.push(format!("{text:?} is cut short"));
        }
        if !across_inside(e.rect, area.rect) {
            faults.push(format!(
                "{text:?} sticks out: {:?} in {:?}",
                e.rect, area.rect
            ));
        }
        if let Some([wide, _]) = e.text_size
            && wide > e.rect[2] + 0.5
        {
            faults.push(format!("{text:?} is {wide} wide in {}", e.rect[2]));
        }
    }
    if checked < 5 {
        faults.push(format!("only {checked} words were in sight to check"));
    }
    faults
}

/// A dialog at the width it is given, inside the window, with nothing in it
/// clipped.
fn dialog_faults(rt: &Runtime<App>, size: (f32, f32)) -> Vec<String> {
    let Some(surface) = find(rt, crate::dialog::SURFACE) else {
        return vec!["no dialog is drawn".into()];
    };
    let mut faults = clipping_faults(rt, &surface);
    if !same(surface.rect[2], BUDGETS_DIALOG) {
        faults.push(format!("the dialog is {} wide", surface.rect[2]));
    }
    if !inside(surface.rect, [0., 0., size.0, size.1]) {
        faults.push(format!("the dialog leaves the window: {:?}", surface.rect));
    }
    faults
}

/// The bar under the list: below the list, inside the pane, and where it
/// is while the list scrolls to its end.
fn foot_faults(rt: &mut Runtime<App>, pane: u64) -> Vec<String> {
    let review = budget_draw::review_key(pane);
    let Some(at) = rect_of(rt, &review) else {
        return vec!["no bar under the list".into()];
    };
    let mut faults = Vec::new();
    let holder = rect_of(rt, &pane_key(pane)).expect("the pane");
    let scroller_key = super::super::scroll_key(pane);
    let scroller = rect_of(rt, &scroller_key).expect("the list");
    // Measure against the page itself: in a narrow pane the Budget rules
    // button can wrap to the start of the next line.
    let inset = crate::panes::GUTTER + crate::ui::scale::S12 + 1.;
    if !same(right(at) + inset, right(scroller)) {
        faults.push(format!(
            "the bar misses the page edge: {at:?} vs {scroller:?}"
        ));
    }
    if at[1] < scroller[1] + scroller[3] - 0.5 {
        faults.push(format!("the bar is over the list: {at:?} and {scroller:?}"));
    }
    for key in [review.clone(), budget_draw::discard_key(pane)] {
        if !rect_of(rt, &key).is_some_and(|rect| inside(rect, holder)) {
            faults.push(format!("{key} isn't inside the pane"));
        }
    }
    rt.update(move |_, tx| tx.scroll_to_instant(scroller_key, 0., 1e6));
    settle(rt, 3);
    if rect_of(rt, &review) != Some(at) {
        faults.push("the bar moved with the list".into());
    }
    faults
}

/// Every state at every reference size: what makes it that state,
/// and the frame, the columns, the dialogs and the bar, with no words cut.
#[test]
fn every_state_draws_at_the_three_reference_sizes() {
    let mut faults = Vec::new();
    for (state, name) in State::ALL {
        for size in SIZES {
            let mut rt = drawn(state, size);
            if state == State::Settings && size.0 == 980. {
                let button = live(&rt)
                    .into_iter()
                    .find(|e| {
                        e.key
                            .as_deref()
                            .is_some_and(|k| k.starts_with("settings-pages-"))
                    })
                    .expect("the folded Settings button");
                click(&mut rt, button.rect);
                settle(&mut rt, 3);
            }
            let mut found = state_faults(&rt, state);
            if state == State::Settings {
                let pane = rt
                    .state
                    .shown_panes(FIRST)
                    .into_iter()
                    .find_map(|(id, part)| {
                        (part == crate::views::Component::Settings).then_some(id)
                    })
                    .expect("Settings' pane");
                let holder = find(&rt, &pane_key(pane)).expect("the pane");
                found.extend(clipping_faults(&rt, &holder));
            } else {
                let pane = pane_of(&rt);
                let holder = find(&rt, &pane_key(pane)).expect("the pane");
                found.extend(frame_faults(&rt, pane));
                found.extend(column_faults(&rt, pane, holder.rect[2]));
                found.extend(clipping_faults(&rt, &holder));
                if matches!(state, State::Review | State::Rules) {
                    found.extend(dialog_faults(&rt, size));
                }
                if matches!(state, State::Edit | State::Agent | State::Draft) {
                    found.extend(foot_faults(&mut rt, pane));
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

/// A computer whose spending can't be read says so under its name in place of
/// an old report's time, and the total over all computers says that it is
/// missing there: once, whole at every size, and to a screen reader.
#[test]
fn an_unreadable_computer_is_said_on_its_row_and_once_beside_the_total() {
    const WITHOUT: &str = "Without 1 computer whose spending can\u{2019}t be read.";
    for size in SIZES.into_iter().chain([(800., 600.)]) {
        let mut rt = window_of(size);
        rt.update(|s, _| super::stage(s, super::Sample::UnreadComputer));
        settle(&mut rt, 6);
        let pane = pane_of(&rt);
        let holder = find(&rt, &pane_key(pane)).expect("the pane");
        let faults = clipping_faults(&rt, &holder);
        assert!(faults.is_empty(), "{size:?}: {}", faults.join("\n"));
        let elements = live(&rt);
        let count = |words: &str| {
            let said = elements.iter().filter(|e| e.text.as_deref() == Some(words));
            said.count()
        };
        assert_eq!(count(WITHOUT), 1, "{size:?}");
        assert_eq!(count(computers::SPENDING_UNREAD), 1, "{size:?}");
        assert!(!shows(&rt, computers::OUT_OF_DATE), "{size:?}");
        for words in [WITHOUT, computers::SPENDING_UNREAD] {
            let spoken = elements
                .iter()
                .filter_map(|e| e.label.as_deref().filter(|_| e.role == "text"))
                .filter(|label| label.contains(words));
            assert_eq!(spoken.count(), 1, "{size:?}: {words}");
        }
    }
}

/// The first window's settings calls are recorded, not sent, it is linked
/// to the daemon, and its gate lets a real press through. Linking reads
/// the settings again, so `state`'s sample is installed again to answer
/// those reads, and the calls so far are forgotten.
fn recorded(rt: &mut Runtime<App>, state: State) {
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(std::time::Instant::now());
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 5,
            ready: 5,
        };
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    settle(rt, 4);
    rt.update(move |s, _| {
        approved(s, state);
        s.settings_reads.calls.as_mut().expect("recorded").clear();
    });
    settle(rt, 4);
}

/// Why the first window's Review… waits, for a failure's message.
fn why_not(rt: &Runtime<App>) -> Option<String> {
    budget_edit::review_blocked(&rt.state, rt.state.windows.first_id())
}

fn calls(rt: &Runtime<App>) -> &[Request] {
    rt.state.settings_reads.calls.as_deref().unwrap_or_default()
}

fn applies(rt: &Runtime<App>) -> usize {
    calls(rt)
        .iter()
        .filter(|call| matches!(call, Request::LevelApply { .. }))
        .count()
}

fn plans(rt: &Runtime<App>) -> usize {
    calls(rt)
        .iter()
        .filter(|call| matches!(call, Request::LevelPlan { .. }))
        .count()
}

/// Presses Tab until the keyboard is in `key`, a control at most `limit`
/// presses on: the keyboard alone, with no pointer or focus request.
pub(in crate::panes::analytics) fn tab_to(rt: &mut Runtime<App>, key: &str, limit: usize) -> bool {
    step_to(rt, key, limit, Mods::default())
}

/// As [`tab_to`], with Shift+Tab, to a control before the keyboard's.
pub(in crate::panes::analytics) fn tab_back_to(
    rt: &mut Runtime<App>,
    key: &str,
    limit: usize,
) -> bool {
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    step_to(rt, key, limit, shift)
}

fn step_to(rt: &mut Runtime<App>, key: &str, limit: usize, mods: Mods) -> bool {
    for _ in 0..limit {
        if focused(rt).and_then(|e| e.key).as_deref() == Some(key) {
            return true;
        }
        press(rt, Key::Tab, mods);
    }
    focused(rt).and_then(|e| e.key).as_deref() == Some(key)
}

/// The control the keyboard is in shows its ring and has a name.
pub(in crate::panes::analytics) fn ringed(rt: &Runtime<App>) -> Option<String> {
    focused(rt)
        .filter(|e| e.focus_visible)
        .and_then(|e| e.label)
        .filter(|label| !label.is_empty())
}

/// Everything Budgets does by pointer it does by keyboard alone, at each
/// reference size: Tab reaches each control with its ring and its name;
/// Budget rules… opens and Escape closes it, holding nothing; Edit budget
/// opens a row with the keyboard in its day field; Return holds what was
/// typed; Review… opens the review, which asks for a plan and applies
/// nothing; Escape goes back; Shift+Tab goes back up to a computer's
/// Details, which Space opens, and on past Budget rules… to the pane,
/// where the tabs' number keys act; Tab reaches the last row's Edit
/// budget, out of sight at first in the compact window, and brings it into
/// sight; and after the page's last control Tab leaves the page and comes
/// round to its first control again.
#[test]
fn budgets_works_from_the_keyboard_alone() {
    for size in SIZES {
        let mut rt = drawn(State::Home, size);
        recorded(&mut rt, State::Home);
        let pane = pane_of(&rt);
        let at = format!("{}x{}", size.0, size.1);

        let rules_button = budget_draw::rules_key(pane);
        assert!(
            tab_to(&mut rt, &rules_button, 40),
            "{at}: Tab never reaches Budget rules…"
        );
        assert_eq!(ringed(&rt).as_deref(), Some(words::BUDGET_RULES), "{at}");
        push(&mut rt, Key::Enter);
        assert!(
            matches!(dialog(&rt), Some(dialogs::Opened::Rules { .. })),
            "{at}: Return didn't open Budget rules"
        );
        let ask = dialogs::choice_key(limits::AT_LIMIT, "card");
        assert!(
            tab_to(&mut rt, &ask, 20),
            "{at}: Tab never reaches Ask me first"
        );
        assert!(
            ringed(&rt).is_some(),
            "{at}: Ask me first has no ring or name"
        );
        push(&mut rt, Key::Text(" ".into()));
        push(&mut rt, Key::Escape);
        crate::dialog::discard::let_go(&mut rt);
        assert!(dialog(&rt).is_none(), "{at}: Escape left Budget rules open");
        assert!(
            rt.state
                .data
                .settings
                .drafts
                .get(&limits::key())
                .is_none_or(|d| d.held().is_empty()),
            "{at}: a choice left by Escape was held"
        );

        let edit = budget_edit::edit_key(pane, &Scope::Overall);
        assert!(
            tab_to(&mut rt, &edit, 40),
            "{at}: Tab never reaches Edit budget"
        );
        assert_eq!(
            ringed(&rt).as_deref(),
            Some("Edit budget All paid usage"),
            "{at}"
        );
        push(&mut rt, Key::Enter);
        let day = budget_edit::field_key(pane, &Scope::Overall, budget_edit::DAY);
        assert_eq!(focused(&rt).and_then(|e| e.key), Some(day.clone()), "{at}");
        let all = Mods {
            cmd: true,
            ..Mods::default()
        };
        press(&mut rt, Key::Command('a'), all);
        push(&mut rt, Key::Text("20".into()));
        push(&mut rt, Key::Enter);
        assert!(
            rect_of(&rt, &day).is_none(),
            "{at}: Return left the row open"
        );
        assert!(shows(&rt, &words::unsaved(1)), "{at}");

        let review = budget_draw::review_key(pane);
        assert!(
            tab_to(&mut rt, &review, 60),
            "{at}: Tab never reaches Review…, which waits for {:?}",
            why_not(&rt)
        );
        assert_eq!(
            ringed(&rt).as_deref().map(|l| l.starts_with(words::REVIEW)),
            Some(true)
        );
        push(&mut rt, Key::Enter);
        assert!(
            matches!(dialog(&rt), Some(dialogs::Opened::Review { .. })),
            "{at}: Return didn't open the review"
        );
        assert!(plans(&rt) >= 1, "{at}: the review asked for no plan");
        push(&mut rt, Key::Escape);
        assert!(dialog(&rt).is_none(), "{at}: Escape left the review open");
        assert_eq!(applies(&rt), 0, "{at}: the keyboard applied");
        assert!(
            shows(&rt, &words::unsaved(1)),
            "{at}: going back lost the draft"
        );

        let details = budgets::details_key(pane, WORKSHOP_DESK);
        assert!(
            tab_back_to(&mut rt, &details, 60),
            "{at}: Shift+Tab never reaches Details"
        );
        assert_eq!(
            ringed(&rt).as_deref(),
            Some("Details Workshop Desk"),
            "{at}"
        );
        push(&mut rt, Key::Text(" ".into()));
        assert!(
            shows(&rt, computers::CHARGED),
            "{at}: Space didn't open the Details"
        );

        // Shift+Tab goes on back up past Budget rules… to the pane itself,
        // where the tabs' number keys act: its tabs are picked by number,
        // not stepped through.
        assert!(
            tab_back_to(&mut rt, &rules_button, 40),
            "{at}: Shift+Tab never goes back to Budget rules…"
        );
        assert!(
            tab_back_to(&mut rt, &pane_key(pane), 3),
            "{at}: Shift+Tab never goes back to the pane"
        );
        push(&mut rt, Key::Text("1".into()));
        assert_eq!(
            rt.state.data.analytics.tab,
            alfonso_core::analytics::Tab::Overview
        );
        push(&mut rt, Key::Text("6".into()));
        assert_eq!(
            rt.state.data.analytics.tab,
            alfonso_core::analytics::Tab::Budgets
        );

        let rows = match budgets::page(&rt.state) {
            rules::Page::Shown(shown) => shown.rows().map(|row| row.scope.clone()).collect(),
            _ => Vec::new(),
        };
        let last = rows.last().expect("the page's rows");
        let far = budget_edit::edit_key(pane, last);
        let scroller = rect_of(&rt, &super::super::scroll_key(pane)).expect("the list");
        let hidden = rect_of(&rt, &far).is_none_or(|rect| !inside(rect, scroller));
        assert!(
            tab_to(&mut rt, &far, 80),
            "{at}: Tab never reaches the last row's Edit budget"
        );
        let rect = rect_of(&rt, &far).expect("the last row's Edit budget");
        assert!(inside(rect, scroller), "{at}: it is out of sight: {rect:?}");
        assert!(ringed(&rt).is_some(), "{at}");
        if size == SIZES[0] {
            assert!(hidden, "{at}: the last row was in sight from the start");
        }

        let holder = format!("{}/", find(&rt, &pane_key(pane)).expect("the pane").path);
        let mut left = false;
        for _ in 0..80 {
            push(&mut rt, Key::Tab);
            let now = focused(&rt);
            left |= now.as_ref().is_none_or(|e| !e.path.starts_with(&holder));
            if left && now.and_then(|e| e.key).as_deref() == Some(rules_button.as_str()) {
                break;
            }
        }
        assert!(left, "{at}: Tab never left the page");
        assert_eq!(
            focused(&rt).and_then(|e| e.key),
            Some(rules_button.clone()),
            "{at}: Tab never came round to the page's first control"
        );
    }
}

/// On a list longer than any window, Tab still reaches every row's Edit
/// budget in turn down to the last one, which the list builds as the
/// keyboard comes near it.
#[test]
fn tab_reaches_the_last_row_of_a_long_list() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        approved(s, State::Home);
        crate::shown::Shown::apply(&mut s.data.spending, |held| {
            let Some(Ok(read)) = held.read.as_mut() else {
                panic!("the sample's report")
            };
            let status = &mut read.status;
            for rows in [
                &mut status.alfonso,
                &mut status.project,
                &mut status.sign_in,
            ] {
                let rows = rows.as_mut().expect("a readable section");
                let sample = rows.values().next().expect("a named limit").clone();
                for n in 0..100 {
                    rows.insert(format!("extra-{n}"), sample.clone());
                }
            }
            true
        });
    });
    settle(&mut rt, 4);
    let pane = pane_of(&rt);
    let rows: Vec<Scope> = match budgets::page(&rt.state) {
        rules::Page::Shown(shown) => shown.rows().map(|row| row.scope.clone()).collect(),
        _ => Vec::new(),
    };
    assert!(rows.len() > 300, "{} rows", rows.len());
    let edits: Vec<String> = rows
        .iter()
        .map(|scope| budget_edit::edit_key(pane, scope))
        .collect();
    assert!(tab_to(&mut rt, &budget_draw::rules_key(pane), 40));
    let mut reached = Vec::new();
    for _ in 0..rows.len() + 40 {
        push(&mut rt, Key::Tab);
        let Some(key) = focused(&rt).and_then(|e| e.key) else {
            break;
        };
        if let Some(at) = edits.iter().position(|edit| *edit == key) {
            reached.push(at);
        }
        if key == edits[edits.len() - 1] {
            break;
        }
    }
    let expected: Vec<usize> = (0..edits.len()).collect();
    assert_eq!(
        reached,
        expected,
        "Tab reached {} of {} rows' Edit budget, the last at {:?}",
        reached.len(),
        edits.len(),
        reached.last()
    );
}

/// Only the selected computer is a Tab stop. Explore also visits Swap
/// before returning to the single pane, in both computer scopes.
#[test]
fn tab_visits_only_the_selected_computer_choice_between_report_panes() {
    use alfonso_core::analytics::Tab;
    use alfonso_core::wire::analytics::computers::Computers;

    for tab in [Tab::Overview, Tab::Explore, Tab::Plans] {
        let mut rt = window_of((1280., 800.));
        rt.update(move |s, _| {
            crate::analytics_scenes::live_analytics_scene(s);
            s.data.analytics.tab = tab;
            s.data.analytics.set_computers(Computers::This);
        });
        settle(&mut rt, 4);
        let pane = pane_of(&rt);
        let body = pane_key(pane);
        assert!(tab_to(&mut rt, &body, 1), "{tab:?}: first pane");
        let check = |rt: &Runtime<App>, key: &str| {
            assert_eq!(
                focused(rt).and_then(|e| e.key).as_deref(),
                Some(key),
                "{tab:?}"
            );
        };
        for (choice, arrow, next) in [
            (Computers::This, Key::Left, Computers::All),
            (Computers::All, Key::Right, Computers::This),
        ] {
            let selected = format!("analytics-{pane}-computers-{choice:?}");
            push(&mut rt, Key::Tab);
            check(&rt, &selected);
            push(&mut rt, Key::Tab);
            if tab == Tab::Explore {
                let swap = super::super::explore::swap_key(pane);
                check(&rt, &swap);
                assert!(tab_back_to(&mut rt, &selected, 1));
                push(&mut rt, Key::Tab);
                check(&rt, &swap);
                push(&mut rt, Key::Tab);
            }
            check(&rt, &body);
            push(&mut rt, Key::Tab);
            check(&rt, &selected);
            push(&mut rt, arrow);
            check(&rt, &format!("analytics-{pane}-computers-{next:?}"));
            assert!(tab_back_to(&mut rt, &body, 1), "{tab:?}: Shift+Tab");
            assert_eq!(rt.state.data.analytics.computers(), next);
        }
    }
}

/// The same by pointer: each control opens what it says, and the review
/// applies nothing on its own.
#[test]
fn budgets_works_by_pointer() {
    for size in SIZES {
        let mut rt = drawn(State::Home, size);
        recorded(&mut rt, State::Home);
        let pane = pane_of(&rt);
        let at = format!("{}x{}", size.0, size.1);
        let press_on = |rt: &mut Runtime<App>, key: &str| {
            let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{at}: {key} isn't drawn"));
            click(rt, rect);
            settle(rt, 3);
        };
        press_on(&mut rt, &budget_draw::rules_key(pane));
        assert!(
            matches!(dialog(&rt), Some(dialogs::Opened::Rules { .. })),
            "{at}"
        );
        press_on(&mut rt, dialogs::RULES_CANCEL);
        assert!(dialog(&rt).is_none(), "{at}: Cancel left Budget rules open");

        press_on(&mut rt, &budget_edit::edit_key(pane, &Scope::Overall));
        let day = budget_edit::field_key(pane, &Scope::Overall, budget_edit::DAY);
        assert!(
            rect_of(&rt, &day).is_some(),
            "{at}: Edit budget opened no field"
        );
        let all = Mods {
            cmd: true,
            ..Mods::default()
        };
        press(&mut rt, Key::Command('a'), all);
        push(&mut rt, Key::Text("20".into()));
        press_on(&mut rt, &budget_edit::done_key(pane, &Scope::Overall));
        assert!(rect_of(&rt, &day).is_none(), "{at}: Done left the row open");
        press_on(&mut rt, &budget_draw::review_key(pane));
        assert!(
            matches!(dialog(&rt), Some(dialogs::Opened::Review { .. })),
            "{at}: Review… waits for {:?}",
            why_not(&rt)
        );
        press_on(&mut rt, dialogs::BACK);
        assert!(dialog(&rt).is_none(), "{at}: Back left the review open");
        assert_eq!(applies(&rt), 0, "{at}");

        // The allowance note can wrap above the computer list. A mounted
        // Details button just below the viewport isn't a pointer target yet.
        let details = budgets::details_key(pane, WORKSHOP_DESK);
        let [x, y, w, h] = rect_of(&rt, &super::super::scroll_key(pane)).unwrap();
        for _ in 0..4 {
            if find(&rt, &details).as_ref().is_some_and(whole_height) {
                break;
            }
            rt.wheel(x + w / 2., y + h / 2., -120.);
            settle(&mut rt, 3);
        }
        assert!(
            find(&rt, &details).as_ref().is_some_and(whole_height),
            "{at}: Details is out of sight"
        );
        press_on(&mut rt, &details);
        assert!(shows(&rt, computers::CHARGED), "{at}: Details didn't open");
    }
}

/// Every control a screen reader can reach on the page and in its dialogs
/// has a name, and the page's own say what they act on.
#[test]
fn every_control_has_a_spoken_name() {
    let mut faults = Vec::new();
    for state in [
        State::Home,
        State::Edit,
        State::Draft,
        State::Review,
        State::Rules,
    ] {
        let rt = drawn(state, (1280., 800.));
        let pane = pane_of(&rt);
        let holder = find(&rt, &pane_key(pane)).expect("the pane");
        let surface = find(&rt, crate::dialog::SURFACE);
        let areas: Vec<String> = [Some(holder), surface]
            .into_iter()
            .flatten()
            .map(|e| format!("{}/", e.path))
            .collect();
        for e in live(&rt).iter().filter(|e| {
            e.focusable && whole_height(e) && areas.iter().any(|area| e.path.starts_with(area))
        }) {
            if e.label
                .as_deref()
                .is_none_or(|label| label.trim().is_empty())
            {
                faults.push(format!("{state:?}: {:?} ({}) has no name", e.key, e.role));
            }
        }
    }
    let rt = drawn(State::Home, (1280., 800.));
    let pane = pane_of(&rt);
    for (key, name) in [
        (
            budget_edit::edit_key(pane, &Scope::Overall),
            "Edit budget All paid usage",
        ),
        (
            budgets::details_key(pane, WORKSHOP_DESK),
            "Details Workshop Desk",
        ),
        (budget_draw::rules_key(pane), words::BUDGET_RULES),
    ] {
        let said = find(&rt, &key).and_then(|e| e.label);
        if said.as_deref() != Some(name) {
            faults.push(format!("{key} says {said:?}, not {name:?}"));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Long names give way in their rows at every reference size and in a
/// pane narrower than the narrowest reference pane: the amounts and Edit budget
/// stay whole, inside the pane, and the row still says the whole name.
#[test]
fn long_names_give_way_and_leave_the_amounts_and_actions_whole() {
    let mut faults = Vec::new();
    for size in SIZES.into_iter().chain([(900., 640.), (800., 600.)]) {
        let mut rt = window_of(size);
        rt.update(|s, _| long_names(s));
        settle(&mut rt, 6);
        let pane = pane_of(&rt);
        let holder = find(&rt, &pane_key(pane)).expect("the pane");
        let at = format!("{}x{}", size.0, size.1);
        let list = budgets::list_key(pane);
        let mut rows = 0;
        for e in live(&rt).iter().filter(|e| whole_height(e)) {
            let Some(key) = e.key.as_deref().filter(|key| key.starts_with(&list)) else {
                continue;
            };
            if key.ends_with("-edit") || key.ends_with("-bar") {
                rows += 1;
                if !same(e.visible[0], e.rect[0]) || !same(e.visible[2], e.rect[2]) {
                    faults.push(format!("{at}: {key} is clipped"));
                }
                if !across_inside(e.rect, holder.rect) {
                    faults.push(format!("{at}: {key} leaves the pane"));
                }
            }
            if key.ends_with("-summary")
                && key.contains("-row-alfonso-")
                && !e.label.as_deref().is_some_and(|label| label.contains(LONG))
            {
                faults.push(format!("{at}: {key} doesn't say the whole name"));
            }
        }
        if rows == 0 {
            faults.push(format!("{at}: no row's amounts or actions are in sight"));
        }
        // A long name never pushes its row's words out of the pane.
        for e in live(&rt).iter().filter(|e| {
            whole_height(e)
                && e.path.starts_with(&format!("{}/", holder.path))
                && e.text.as_deref().is_some_and(|text| text.contains(LONG))
        }) {
            if !across_inside(e.visible, holder.rect) || (e.text_cut && !e.truncate) {
                faults.push(format!("{at}: {:?} leaves the pane", e.text));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Below a pane width of 728 points a row's amounts and actions go under
/// its name, whole and inside the pane, with no words clipped; at the
/// reference sizes they never do.
#[test]
fn below_the_narrowest_pane_the_amounts_and_actions_wrap_without_clipping() {
    for size in [(900., 640.), (800., 600.)] {
        for state in [State::Home, State::Edit, State::Draft] {
            let mut rt = drawn(state, size);
            let pane = pane_of(&rt);
            let holder = find(&rt, &pane_key(pane)).expect("the pane");
            assert!(
                holder.rect[2] < BUDGETS_COMPACT_MIN,
                "{size:?}: {:?}",
                holder.rect
            );
            assert!(budgets::layout(holder.rect[2]).wrapped);
            let mut faults = clipping_faults(&rt, &holder);
            faults.extend(column_faults(&rt, pane, holder.rect[2]));
            // The overall row's amounts sit under its name.
            let row = budgets::row_key(pane, &Scope::Overall);
            let name = live(&rt)
                .into_iter()
                .find(|e| e.text.as_deref() == Some("All paid usage"))
                .expect("the overall row's name");
            for key in [format!("{row}-day-bar"), format!("{row}-month-bar")] {
                match rect_of(&rt, &key) {
                    Some(bar) if bar[1] > name.rect[1] + name.rect[3] => {}
                    other => faults.push(format!("{key} isn't under the name: {other:?}")),
                }
            }
            if matches!(state, State::Edit | State::Draft) {
                faults.extend(foot_faults(&mut rt, pane));
            }
            assert!(
                faults.is_empty(),
                "{state:?} at {size:?}:\n{}",
                faults.join("\n")
            );
        }
    }
    for size in SIZES {
        let rt = drawn(State::Home, size);
        let width = rect_of(&rt, &pane_key(pane_of(&rt))).expect("the pane")[2];
        assert!(!budgets::layout(width).wrapped, "{size:?}: {width}");
    }
}
