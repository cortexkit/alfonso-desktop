//! Four states of how much of a key's monthly allowance is left,
//! reached as a person's live window reaches them: the vault's list,
//! Spending Tracker's reporting period and its allowance report, each a
//! made-up reply played back through the place's own route, cost owner and
//! decoders, in a settled window that isn't look-only. Nothing goes
//! anywhere: every request is recorded and answered here.

use std::sync::Arc;

use alfonso_core::sign_ins::uses::{Listing, Section};
use alfonso_core::wire::Op;
use rune::Runtime;
use serde_json::json;

use super::super::route;
use super::super::scenes::outside::hold_overview;
use super::super::scenes::shared::{self, DEEPSEEK};
use super::cost_dialog::{change_cost, dialog};
use super::cost_transport::{
    allowance, answer_status, bytes, failed_call, install, list, transport,
};
use super::{wait, words};
use crate::screen_tests::{click, rect_of, window_of};
use crate::shown::Shown;
use crate::state::App;

/// How much is left, by its name here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Left {
    /// $3.80 of the $5.00 allowance left, every computer reporting.
    Balance,
    /// The same, with Studio's usage missing from the report.
    Partial,
    /// The allowance report couldn't be read.
    Missing,
    /// 1,000 free requests a month, which the provider doesn't price.
    Unit,
}

pub(super) const LEFTS: [Left; 4] = [Left::Balance, Left::Partial, Left::Missing, Left::Unit];

/// The computer whose usage the partial report misses, by the machine id
/// allowance reports use, and this computer's.
const STUDIO: &str = "00000000000000000000000000000002";
const HERE: &str = "00000000000000000000000000000001";

const SPENT: &str = "Pay per use  \u{b7}  Free this month: $3.80 of $5.00 left";

impl Left {
    /// The Cost line's words for this state, and the warning under them.
    pub(super) fn words(self) -> (&'static str, Option<&'static str>) {
        match self {
            Left::Balance => (SPENT, None),
            Left::Partial => (
                SPENT,
                Some("Usage from Studio is missing. The amount left may be lower."),
            ),
            Left::Missing => (
                "Pay per use  \u{b7}  Free each month: $5.00",
                Some("Spending Tracker couldn\u{2019}t check how much is left."),
            ),
            Left::Unit => (
                "Pay per use  \u{b7}  Free each month: 1,000 requests",
                Some(
                    "This provider has no price per request. Change the unit to count the allowance.",
                ),
            ),
        }
    }
}

/// Lists the made-up vault with DeepSeek's allowance for `left`, opens the
/// key under AI models, plays back the period and the allowance report for
/// it, and waits until the Cost line says what the report came to.
pub(super) fn reach(rt: &mut Runtime<App>, left: Left) {
    rt.update(move |s, tx| {
        install(s, tx);
        hold_overview(s, shared::overview);
        let mut rows = shared::rows(s.fleet_model().now);
        let allowance_set = if left == Left::Unit {
            json!({"amount": "1000", "unit": "request"})
        } else {
            json!({"amount": "5.00", "unit": "usd"})
        };
        for row in &mut rows {
            if row["id"] == DEEPSEEK {
                // A saving the vault names by a fingerprint, as it names every
                // saving an edit may name.
                row["incarnation"] = json!("00000000000000000000000000000001");
                row["charge_basis"] = json!("metered_api");
                row["charge_basis_source"] = json!("override");
                row["charge_allowance"] = allowance_set.clone();
            }
        }
        list(s, rows);
        route::poll(s, tx);
        assert!(s.panes.sign_ins.vault.open_row(DEEPSEEK));
        s.panes.sign_ins.opened_in = Some(Listing::new(Section::AiModels, DEEPSEEK));
        route::poll(s, tx);
        answer_status(s, tx);
        let read = transport(s).take_request("allowance.left", json!({"credentials": [DEEPSEEK]}));
        let missing = if left == Left::Partial {
            json!([STUDIO])
        } else {
            json!([])
        };
        let key = match left {
            Left::Balance | Left::Partial => json!({
                "credential": DEEPSEEK, "status": "active", "allowance": allowance_set,
                "used": "1.20", "left": "3.80", "computers_missing": missing,
            }),
            Left::Unit => json!({
                "credential": DEEPSEEK, "status": "unit_not_billed",
                "allowance": allowance_set, "computers_missing": [],
            }),
            Left::Missing => json!(null),
        };
        // The recorded report's month and zone, which match the recorded
        // period, around the made-up key.
        let mut report = allowance();
        report["result"]["keys"] = json!([key]);
        let reply = if left == Left::Missing {
            Err(failed_call())
        } else {
            Ok(bytes(report))
        };
        assert!(read.answer(reply));
        route::poll(s, tx);
        if left == Left::Partial {
            name_studio(s);
        }
    });
    let (value, warning) = left.words();
    wait(rt, "the Cost line shows the report", |rt| {
        words(rt, value) && warning.is_none_or(|warning| words(rt, warning))
    });
}

/// The Projects directory names the computer the partial report misses.
fn name_studio(s: &mut App) {
    s.data
        .links
        .stand_in_entries(&[("paired", Some(STUDIO))], vec![("paired".into(), None)]);
    let directory = bytes(json!({"result": {
        "generation": 1,
        "thisComputer": HERE,
        "projects": [],
        "workspaces": [{
            "workspaceId": "studio",
            "computers": [{"machine": STUDIO, "name": "Studio"}]
        }]
    }}));
    Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(move |request| {
        assert_eq!(request.op(), Op::ProjectComputers);
        Ok(directory.clone())
    }));
}

/// Where the element drawing exactly `words` is, after checking nothing of
/// it is cut off.
fn whole(rt: &Runtime<App>, words: &str, size: (f32, f32)) -> [f32; 4] {
    let element = rt
        .elements()
        .into_iter()
        .find(|element| !element.exiting && element.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("{words} is drawn at {size:?}"));
    assert!(element.rect[2] > 0. && element.rect[3] > 0.);
    assert!(
        (element.visible[2] - element.rect[2]).abs() < 1.
            && (element.visible[3] - element.rect[3]).abs() < 1.,
        "{words} is cut off at {size:?}: {:?} vs {:?}",
        element.rect,
        element.visible
    );
    element.rect
}

#[test]
fn cost_messages_are_readable_on_their_own_backgrounds() {
    use crate::palette::{Palette, Theme};
    use crate::screen_tests::settle;

    let mut faint = Vec::new();
    for theme in [Theme::DEFAULT_LIGHT, Theme::WARM_LIGHT] {
        let p = Palette::of(&theme);
        let cases = [
            (None, Left::Partial.words().1.unwrap(), p.sheet),
            (
                Some("key-cost-reset"),
                "Saving removes the $5.00 monthly allowance.",
                p.sheet,
            ),
            (
                Some("key-cost-invalid"),
                "Enter a positive amount with at most two decimal places.",
                p.sheet_2,
            ),
            (
                Some("key-cost-amount"),
                "One allowance across all computers, reset each calendar month.",
                p.sheet_2,
            ),
            (
                Some("key-cost-changed"),
                "This key changed. Close this window and review the current key.",
                p.ask_wash,
            ),
        ];
        for (scene, message, ground) in cases {
            let mut rt = window_of((980., 640.));
            rt.update(move |s, _| *s.palette = Palette::of(&theme));
            if let Some(name) = scene {
                let show = crate::scene_table::picture_scenes()
                    .iter()
                    .find(|(scene, _)| *scene == name)
                    .unwrap()
                    .1;
                rt.update(|s, _| show(s));
                settle(&mut rt, 3);
            } else {
                reach(&mut rt, Left::Partial);
            }
            let ink = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(message))
                .and_then(|e| e.text_color)
                .unwrap_or_else(|| panic!("missing {message}"))
                .luminance();
            let ground = ground.luminance();
            let ratio = (ink.max(ground) + 0.05) / (ink.min(ground) + 0.05);
            if ratio < 4.5 {
                faint.push(format!("{message} {ratio:.3}:1"));
            }
        }
    }
    assert!(faint.is_empty(), "below 4.5:1: {faint:?}");
}

#[test]
fn each_allowance_report_shows_its_exact_words_on_a_cost_line_that_fits() {
    for left in LEFTS {
        for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
            let mut rt = window_of(size);
            reach(&mut rt, left);
            let (value, warning) = left.words();
            let value = whole(&rt, value, size);
            if let Some(warning) = warning {
                let warning = whole(&rt, warning, size);
                assert!(
                    value[1] + value[3] <= warning[1] && value[0] == warning[0],
                    "{left:?} at {size:?}: the warning stands under the amount"
                );
            }
            let button = change_cost(&rt);
            let [x, y, w, h] = rect_of(&rt, &button)
                .unwrap_or_else(|| panic!("{left:?} at {size:?} offers Change cost\u{2026}"));
            let line = rect_of(&rt, &button.replace("-change-cost", "-cost")).unwrap();
            assert!(
                x >= line[0]
                    && x + w <= line[0] + line[2] + 0.5
                    && y >= line[1]
                    && y + h <= line[1] + line[3] + 0.5
                    && x + w <= size.0,
                "{left:?} at {size:?}: Change cost\u{2026} {:?} stands within its line {line:?}",
                [x, y, w, h]
            );
            assert!(
                value[0] + value[2] <= x,
                "{left:?} at {size:?}: the words leave room for the button"
            );
            if size.0 == 980. {
                click(&mut rt, [x, y, w, h]);
                rt.frame(0.);
                assert!(
                    dialog(&rt).is_some(),
                    "{left:?}: Change cost\u{2026} opens the dialog"
                );
            }
        }
    }
}
