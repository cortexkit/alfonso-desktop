//! Spending Tracker's recorded media requests on the ordinary approval sheet.

use std::time::{Duration, Instant};

use crate::panes::ask_dialog::media_scenes::{self, Case, LONG};
use rune::ElementInfo;
use serde_json::json;

use super::*;

mod sign_in_reads;

const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
const PROJECT: &str = "Launch";
const WORKSPACE: &str = "Studio";
const CROSSINGS_KEY: &str = "approval-media-crossings";
const FACTS: &str = "approval-facts";
const RESERVE: &str = "$1.68 is reserved. The provider may charge more.";
const SEVERAL: &str = "This goes over several allowances and limits.";
const UNKNOWN_SIGN_IN: &str = "missing-sign-in";

struct Shown {
    rt: Runtime<App>,
    wire: Wire,
    /// The sample's first Alfonso's name, which the card's own id names.
    agent: String,
}

/// Waits, a few seconds at most, until `ready`.
fn wait(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let start = Instant::now();
    while !ready(rt) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "did not see {what}"
        );
        rt.frame(1. / 60.);
    }
}

/// The elements drawn in the approval dialog.
fn in_card(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.split('/').any(|part| part == "approval-dialog"))
        .collect()
}

/// Where the card draws `words` as one run of text.
fn drawn(rt: &Runtime<App>, words: &str) -> Option<[f32; 4]> {
    in_card(rt)
        .into_iter()
        .find(|e| e.text.as_deref() == Some(words))
        .map(|e| e.rect)
}

fn keyed(rt: &Runtime<App>, key: &str) -> ElementInfo {
    in_card(rt)
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} not drawn"))
}

/// Whether `inner` lies inside `outer`, to half a point.
fn inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

/// The projects, workspace and sign-ins the cards' ids are named from.
fn install_names(s: &mut App) {
    s.data.projects.registry = Some(
        serde_json::from_value(json!({
            "workspaces": [{"workspaceId": "ws-studio", "name": WORKSPACE}],
            "projects": [{"projectId": "pj-launch", "workspaceId": "ws-studio", "name": PROJECT}],
        }))
        .unwrap(),
    );
    let connectors = alfonso_core::wire::connectors::decode_list(include_bytes!(
        "../../../../fixtures/connectors-v1/inventory.json"
    ))
    .unwrap();
    s.data
        .settings
        .credential_keys
        .receive::<()>(Ok(connectors));
}

/// The first sign-in the vault lists, by id and name.
fn first_sign_in(s: &App) -> (String, String) {
    let list = s.data.settings.credential_keys.list().unwrap();
    let (_, every) = alfonso_core::panes::spending::sign_ins(list);
    let row = every.into_iter().next().expect("a sign-in in the sample");
    (row.id, row.name)
}

/// Window `size` with `case`'s card open, its made-up ids bound to the
/// sample's and then changed by `edit`, and a wire that records each
/// answer the window sends. `live` takes the design sample's own rule
/// that nothing is sent out of the way.
fn show(
    size: (f32, f32),
    live: bool,
    case: Case,
    edit: impl FnOnce(&mut App, &mut Value) + 'static,
) -> Shown {
    let mut rt = window_of(size);
    let wire = Wire::default();
    let read = wire.clone();
    rt.update(move |s, _| {
        if live {
            s.model.source = Source::Live;
        }
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            read.borrow_mut().push(request.clone());
            None
        }));
        install_names(s);
        let mut reply = case.reply();
        media_scenes::bind(s, &mut reply);
        edit(s, &mut reply);
        let card = media_scenes::card(s, reply);
        s.data.approvals.cards.clear();
        s.data.approvals.cards.insert(card.id.clone(), card);
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        s.show_view_keyed(crate::views::NEEDS_PLACE);
    });
    open_in_dialog(&mut rt, "el_1");
    wait(&mut rt, "the approval dialog", |rt| {
        rect_of(rt, "approval-dialog").is_some()
    });
    let agent = rt.state.model.agents[0].name.clone();
    Shown { rt, wire, agent }
}

/// The warning's heading and lines each sample's request crosses.
fn crossed(case: Case, agent: &str) -> Option<(&'static str, Vec<String>)> {
    match case {
        Case::DefaultAsk | Case::RuleAsk => None,
        Case::AllowanceExhausted => Some((
            SEVERAL,
            vec![
                format!("{agent} · Video: $0.32 left of $2."),
                format!("{PROJECT} · All generated media: $1.32 left of $3 this month."),
                "All paid usage: $0.32 left of $2 today.".into(),
            ],
        )),
        Case::OrdinaryLimitOnly => Some((
            "This goes over a spending limit.",
            vec!["All paid usage: $1.00 left of $1 today.".into()],
        )),
    }
}

/// The warning shows `heading` and every one of `lines`, whole, inside its
/// one box, and the box inside the dialog.
fn assert_one_warning(rt: &Runtime<App>, at: &str, heading: &str, lines: &[String]) {
    let boxes = in_card(rt)
        .into_iter()
        .filter(|e| e.key.as_deref() == Some(CROSSINGS_KEY))
        .count();
    assert_eq!(boxes, 1, "{at}: the crossings take one warning");
    let warning = keyed(rt, CROSSINGS_KEY).rect;
    assert!(inside(warning, keyed(rt, "approval-dialog").rect), "{at}");
    for line in std::iter::once(heading).chain(lines.iter().map(String::as_str)) {
        let rect = drawn(rt, line).unwrap_or_else(|| panic!("{at}: {line:?} not drawn"));
        assert!(
            inside(rect, warning),
            "{at}: {line:?} at {rect:?} leaves the warning {warning:?}"
        );
    }
}

fn assert_rows(rt: &Runtime<App>, at: &str) {
    let foot = keyed(rt, "approval-foot").rect;
    let (allow, decline) = (keyed(rt, "option-1"), keyed(rt, "option-2"));
    for (row, words, digit) in [(&allow, "Allow once", '1'), (&decline, "Don’t allow", '2')] {
        assert_eq!(row.role, "button", "{at}");
        let label = row.label.as_deref().unwrap();
        assert!(
            label.starts_with(words) && label.contains(digit),
            "{at}: {label}"
        );
        assert!(
            drawn(rt, words).is_some_and(|text| inside(text, row.rect)),
            "{at}"
        );
        assert!(inside(row.rect, foot), "{at}");
    }
    assert_eq!(allow.rect[0], decline.rect[0], "{at}");
    assert!(allow.rect[1] + allow.rect[3] <= decline.rect[1], "{at}");
}

#[test]
fn each_media_sample_uses_the_ordinary_approval_sheet() {
    for size in SIZES {
        for case in Case::ALL {
            let Shown { rt, agent, .. } = show(size, false, case, |_, _| {});
            let at = format!("{case:?} at {size:?}");
            let card = &rt.state.data.approvals.cards["el_1"];
            assert!(
                drawn(&rt, &format!("{agent} asks")).is_some(),
                "{at}: the head"
            );
            assert!(rect_of(&rt, "approval-deadline").is_some(), "{at}");
            assert!(rect_of(&rt, crate::dialog::CLOSE_BUTTON).is_some(), "{at}");
            // Nothing of the generic sheet repeats what the card says.
            for gone in [
                card.prompt.as_str(),
                card.title.as_str(),
                "Spending Tracker asks",
                "Generated media",
                "Asked by",
                "Approve once covers this request only.",
                "Approve once",
                "Deny",
            ] {
                assert!(drawn(&rt, gone).is_none(), "{at}: {gone:?} is drawn");
            }
            for gone in ["approval-details", "approval-spend-for"] {
                assert!(rect_of(&rt, gone).is_none(), "{at}: {gone} is drawn");
            }
            assert!(drawn(&rt, &format!("{agent} wants to make one 10-second video")).is_some());
            let fixed = case == Case::OrdinaryLimitOnly;
            let facts = keyed(&rt, FACTS).rect;
            for words in [
                "Project",
                PROJECT,
                "Model",
                "example-model · example-provider",
                "Cost",
                if fixed { "$1.12" } else { "About $1.12" },
            ] {
                assert!(
                    drawn(&rt, words).is_some_and(|text| inside(text, facts)),
                    "{at}: {words:?}"
                );
            }
            assert_eq!(
                drawn(&rt, RESERVE).is_some_and(|text| inside(text, facts)),
                !fixed,
                "{at}: show a separate reservation only above the estimate"
            );
            let checks = matches!(case, Case::OrdinaryLimitOnly | Case::AllowanceExhausted);
            assert_eq!(card.require_presence == Some(true), checks);
            assert_eq!(rect_of(&rt, "ask-option-0-check").is_some(), checks);
            assert!(rect_of(&rt, "ask-option-1-check").is_none());
            let mark = alfonso_core::panes::computer_check::badge();
            let spoken = alfonso_core::panes::computer_check::badge_spoken(mark);
            assert_eq!(
                keyed(&rt, "option-1").label.unwrap().contains(&spoken),
                checks
            );
            if checks {
                let badge = keyed(&rt, "ask-option-0-check").rect;
                assert!(inside(badge, keyed(&rt, "option-1").rect));
                assert!(inside(drawn(&rt, mark).unwrap(), badge));
            }
            match crossed(case, &agent) {
                Some((heading, lines)) => assert_one_warning(&rt, &at, heading, &lines),
                None => assert!(rect_of(&rt, CROSSINGS_KEY).is_none(), "{at}"),
            }
            assert!(drawn(&rt, "YOUR ANSWER").is_some(), "{at}");
            assert_rows(&rt, &at);
            let silence = drawn(&rt, "If you don’t answer: Don’t allow").unwrap();
            let decline = keyed(&rt, "option-2").rect;
            assert!(decline[1] + decline[3] <= silence[1], "{at}");
        }
    }
}

#[test]
fn one_exhausted_allowance_gets_one_line_on_the_media_sheet() {
    let Shown { rt, agent, .. } = show(
        (1280., 800.),
        false,
        Case::AllowanceExhausted,
        |_, reply| {
            let media = &mut reply["result"]["scope"]["media"];
            media["allowances"].as_array_mut().unwrap().truncate(1);
            media["limits"] = json!([]);
        },
    );
    assert_one_warning(
        &rt,
        "one allowance",
        "This goes over a media allowance.",
        &[format!("{agent} · Video: $0.32 left of $2.")],
    );
    assert!(drawn(&rt, "All paid usage: $0.32 left of $2 today.").is_none());
    assert_rows(&rt, "one allowance");
}

#[test]
fn an_approval_list_media_request_without_a_project_has_no_project_row() {
    let Shown { mut rt, agent, .. } = show((1280., 800.), false, Case::DefaultAsk, |_, reply| {
        let scope = reply["result"]["scope"].as_object_mut().unwrap();
        scope.remove("project_id");
        scope
            .get_mut("media")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("max_cost_nanos");
    });
    press(&mut rt, Key::Escape);
    hit(&mut rt, crate::approvals_panel::TRIGGER, 0.);
    hit(&mut rt, "approval-ask-el_1", 0.);
    wait(&mut rt, "the listed media approval", |rt| {
        rect_of(rt, FACTS).is_some()
    });
    assert!(drawn(&rt, &format!("{agent} asks")).is_some());
    assert!(drawn(&rt, "Project").is_none());
    assert!(drawn(&rt, "$1.12").is_some());
    assert!(drawn(&rt, RESERVE).is_none());
    assert_rows(&rt, "opened from Approvals");
}

#[test]
fn every_crossing_the_request_returns_shows_in_the_one_warning() {
    for size in SIZES {
        let Shown { rt, agent, .. } = show(size, false, Case::AllowanceExhausted, |s, reply| {
            let (sign_in, _) = first_sign_in(s);
            let agent = s.model.agents[0].id.clone();
            let media = &mut reply["result"]["scope"]["media"];
            media["allowances"].as_array_mut().unwrap().push(json!({
                "rule_id": "workspace-images", "covers": "image", "scope": "workspace",
                "id": "ws-studio", "period": "day",
                "limit_nanos": 5_000_000_000_u64, "remaining_nanos": 900_000_000_u64,
            }));
            let limit = |scope: &str, id: Option<&str>, period: &str, limit: u64, spent: u64| {
                json!({
                    "scope": scope, "id": id, "period": period, "limit_nanos": limit,
                    "spent_nanos": spent, "remaining_nanos": limit - spent,
                    "resets_at_ms": 1_767_398_400_000_i64,
                })
            };
            media["limits"] = json!([
                limit("overall", None, "day", 2_000_000_000, 1_680_000_000),
                limit(
                    "project",
                    Some("pj-launch"),
                    "month",
                    10_000_000_000,
                    9_500_000_000
                ),
                limit(
                    "workspace",
                    Some("ws-studio"),
                    "day",
                    3_000_000_000,
                    2_900_000_000
                ),
                limit(
                    "sign_in",
                    Some(sign_in.as_str()),
                    "day",
                    1_000_000_000,
                    750_000_000
                ),
                limit(
                    "alfonso",
                    Some(agent.as_str()),
                    "month",
                    20_000_000_000,
                    19_600_000_000
                ),
                limit("sign_in", Some(UNKNOWN_SIGN_IN), "day", 1_000_000_000, 0),
            ]);
        });
        let (_, sign_in) = first_sign_in(&rt.state);
        let lines = [
            format!("{agent} · Video: $0.32 left of $2."),
            format!("{PROJECT} · All generated media: $1.32 left of $3 this month."),
            format!("{WORKSPACE} · Images: $0.90 left of $5 today."),
            "All paid usage: $0.32 left of $2 today.".into(),
            format!("{PROJECT}: $0.50 left of $10 this month."),
            format!("{WORKSPACE}: $0.10 left of $3 today."),
            format!("{sign_in}: $0.25 left of $1 today."),
            format!("{agent}: $0.40 left of $20 this month."),
            "Unknown sign-in: $1.00 left of $1 today.".into(),
        ];
        let at = format!("at {size:?}");
        assert_one_warning(&rt, &at, SEVERAL, &lines);
    }
}

#[test]
fn long_names_and_fractions_of_a_cent_wrap_inside_the_card() {
    for size in SIZES {
        let Shown { rt, agent, .. } = show(size, false, Case::AllowanceExhausted, |s, reply| {
            s.model.agents[0].name = format!("{LONG} Fonso");
            if let Some(projects) = s
                .data
                .projects
                .registry
                .as_mut()
                .and_then(|listing| listing.projects.as_mut())
            {
                projects[0].name = format!("{LONG} Project");
            }
            let media = &mut reply["result"]["scope"]["media"];
            media["model"] = format!("{LONG} Model").into();
            media["provider"] = format!("{LONG} Provider").into();
            media["est_cost_nanos"] = 1_123_456_000_u64.into();
            media["max_cost_nanos"] = 1_680_000_001_u64.into();
        });
        let at = format!("at {size:?}");
        assert_eq!(agent, format!("{LONG} Fonso"));
        assert_eq!(
            keyed(&rt, "approval-prompt").text,
            Some(format!("{agent} wants to make one 10-second video")),
            "{at}"
        );
        let project = format!("{LONG} Project");
        for words in [
            project.as_str(),
            &format!("{LONG} Model · {LONG} Provider"),
            "About $1.123456",
            "$1.680000001 is reserved. The provider may charge more.",
        ] {
            assert!(drawn(&rt, words).is_some(), "{at}: {words:?} not drawn");
        }
        let dialog = keyed(&rt, "approval-dialog").rect;
        for e in in_card(&rt) {
            assert!(
                e.rect[0] >= dialog[0] - 0.5
                    && e.rect[0] + e.rect[2] <= dialog[0] + dialog[2] + 0.5,
                "{at}: {:?} {:?} runs past the dialog {dialog:?}",
                e.key,
                e.text
            );
        }
        assert_one_warning(
            &rt,
            &at,
            SEVERAL,
            &[
                format!("{agent} · Video: $0.32 left of $2."),
                format!("{project} · All generated media: $1.32 left of $3 this month."),
                "All paid usage: $0.32 left of $2 today.".into(),
            ],
        );
        assert_rows(&rt, &at);
    }
}

#[test]
fn media_screen_reader_declines_in_one_press_only_when_expiry_denies() {
    use crate::source::screen_reader::played;
    for equivalent in [true, false] {
        let Shown { mut rt, wire, .. } = show(SIZES[1], true, Case::DefaultAsk, move |_, reply| {
            if !equivalent {
                reply["result"].as_object_mut().unwrap().remove("onExpiry");
            }
        });
        played::begin(&mut rt);
        wait(&mut rt, "the decline button", |rt| {
            rect_of(rt, "option-2").is_some()
        });
        let says_check = rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label()
                .is_some_and(|label| label.starts_with("Don’t allow, 2"))
                && node
                    .description()
                    .is_some_and(|words| words.contains("verify it’s you"))
        });
        assert_eq!(says_check, !equivalent);
        played::activate(&mut rt, "option-2");
        if equivalent {
            wait(&mut rt, "the decline on the wire", |_| {
                wire.borrow().len() == 1
            });
            assert!(played::questions(&rt).is_empty());
            assert_eq!(sent(&wire)["params"]["choiceId"], "deny");
        } else {
            assert!(wire.borrow().is_empty());
            played::activate(&mut rt, "option-2");
            wait(&mut rt, "the computer’s check", |rt| {
                played::questions(rt).len() == 1
            });
            assert!(wire.borrow().is_empty());
        }
    }
}

#[test]
fn media_answers_ready_on_the_first_press_and_send_on_the_second() {
    for size in SIZES {
        let Shown { mut rt, wire, .. } = show(size, true, Case::DefaultAsk, |_, _| {});
        hit(&mut rt, "option-1", 0.);
        assert!(wire.borrow().is_empty(), "the first press sent an answer");
        assert_eq!(
            keyed(&rt, "option-1-tag").text.as_deref(),
            Some("Press again to allow")
        );
        assert_eq!(
            keyed(&rt, "option-1").label.as_deref(),
            Some("Allow once, 1, Press again to allow")
        );
        hit(&mut rt, "option-1", 14.);
        assert_eq!(wire.borrow().len(), 1);
        assert!(keyed(&rt, "option-1").disabled);
        assert_eq!(
            keyed(&rt, "ask-option-0-label").text.as_deref(),
            Some("Allow once")
        );
        assert_eq!(sent(&wire)["params"]["elicitationId"], "el_1");
        assert_eq!(sent(&wire)["params"]["choiceId"], "allow_once");

        let Shown { mut rt, wire, .. } = show(size, true, Case::AllowanceExhausted, |_, _| {});
        number(&mut rt, "2");
        assert!(wire.borrow().is_empty(), "the first key sent an answer");
        assert_eq!(
            keyed(&rt, "option-2-tag").text.as_deref(),
            Some("Press again to answer")
        );
        number(&mut rt, "2");
        assert_eq!(wire.borrow().len(), 1);
        assert_eq!(sent(&wire)["params"]["choiceId"], "deny");
    }
}

#[test]
fn media_allow_waits_for_the_end_of_the_card_in_a_small_window() {
    use super::return_keys::physical_number;
    use crate::screen_tests::read_card;

    let small = (780., 360.);
    let Shown { mut rt, wire, .. } = show(small, true, Case::AllowanceExhausted, |_, _| {});
    wait(&mut rt, "the read-on button", |rt| {
        rect_of(rt, sight::MORE).is_some()
    });
    assert!(keyed(&rt, "option-1").disabled);
    physical_number(&mut rt, '1');
    assert!(opened(&rt).armed.is_none(), "the unread press only scrolls");
    assert!(wire.borrow().is_empty());
    read_card(&mut rt);
    assert!(!keyed(&rt, "option-1").disabled);
    physical_number(&mut rt, '1');
    assert!(
        wire.borrow().is_empty(),
        "the first read press only readies"
    );
    physical_number(&mut rt, '1');
    assert_eq!(sent(&wire)["params"]["choiceId"], "allow_once");

    let Shown { mut rt, wire, .. } = show(small, true, Case::AllowanceExhausted, |_, _| {});
    wait(&mut rt, "the read-on button", |rt| {
        rect_of(rt, sight::MORE).is_some()
    });
    assert!(!keyed(&rt, "option-2").disabled);
    physical_number(&mut rt, '2');
    assert!(wire.borrow().is_empty());
    physical_number(&mut rt, '2');
    assert_eq!(sent(&wire)["params"]["choiceId"], "deny");
    assert_ne!(wire.borrow()[0].timeout().as_secs(), 300);
}

#[test]
fn tab_reaches_allow_once_then_dont_allow_on_the_media_sheet() {
    let Shown { mut rt, .. } = show((1280., 800.), true, Case::RuleAsk, |_, _| {});
    let focused = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| e.focused && !e.exiting)
            .and_then(|e| e.key)
    };
    let mut seen = Vec::new();
    for _ in 0..6 {
        press(&mut rt, Key::Tab);
        if let Some(key) = focused(&rt).filter(|key| key.starts_with("option-")) {
            seen.push(key);
        }
    }
    assert_eq!(
        seen.first().map(String::as_str),
        Some("option-1"),
        "{seen:?}"
    );
    assert_eq!(
        seen.get(1).map(String::as_str),
        Some("option-2"),
        "{seen:?}"
    );
}

#[test]
fn media_quote_and_warnings_are_in_the_dialogs_accessible_description() {
    use rune::accesskit::Role;

    let Shown { rt, agent, .. } = show((1280., 800.), false, Case::AllowanceExhausted, |_, _| {});
    let tree = rt.accessibility_tree();
    let description = tree
        .nodes
        .iter()
        .find_map(|(_, node)| {
            (node.role() == Role::Dialog)
                .then(|| node.description())
                .flatten()
        })
        .unwrap();
    let mut previous = 0;
    for words in [
        format!("{agent} asks."),
        format!("Project: {PROJECT}"),
        "Model: example-model · example-provider".into(),
        "Cost: About $1.12".into(),
        RESERVE.into(),
        SEVERAL.into(),
        format!("{agent} · Video: $0.32 left of $2."),
        format!("{PROJECT} · All generated media: $1.32 left of $3 this month."),
        "All paid usage: $0.32 left of $2 today.".into(),
        "If you don’t answer: Don’t allow".into(),
    ] {
        assert_eq!(
            description.matches(&words).count(),
            1,
            "{words:?} in {description}"
        );
        let at = description.find(&words).unwrap();
        assert!(
            at >= previous,
            "{words:?} was read too early in {description}"
        );
        previous = at;
    }
    assert_rows(&rt, "spoken media choices");
}

#[test]
fn a_window_that_only_looks_sends_neither_choice() {
    for size in SIZES {
        let Shown { mut rt, wire, .. } = show(size, true, Case::AllowanceExhausted, |_, _| {});
        rt.update(|s, _| s.windows.first_mut().gate.look_only());
        settle(&mut rt, 2);
        for key in ["option-1", "option-2"] {
            hit(&mut rt, key, 0.);
            hit(&mut rt, key, 14.);
        }
        for digit in ["1", "1", "2", "2"] {
            number(&mut rt, digit);
        }
        assert!(
            wire.borrow().is_empty(),
            "a look-only window sent a decision"
        );
        assert_eq!(opened(&rt).id, "el_1");
    }
}

#[test]
fn closed_changed_and_covered_cards_send_nothing_more() {
    for why in [
        "This approval was already answered with another choice.",
        "This approval expired before the answer.",
    ] {
        let Shown { mut rt, wire, .. } = show((1280., 800.), true, Case::DefaultAsk, |_, _| {});
        number(&mut rt, "1");
        number(&mut rt, "1");
        assert_eq!(wire.borrow().len(), 1);
        reply(&mut rt, &wire, Ok(Answered::Closed(why.into())));
        assert_eq!(keyed(&rt, "approval-status").text.as_deref(), Some(why));
        assert!(rect_of(&rt, FACTS).is_some(), "the quote remains readable");
        for key in ["option-1", "option-2"] {
            let row = keyed(&rt, key);
            assert!(row.disabled && !row.focusable);
            hit(&mut rt, key, 0.);
            hit(&mut rt, key, 14.);
        }
        number(&mut rt, "1");
        number(&mut rt, "1");
        assert_eq!(wire.borrow().len(), 1, "a closed card answered again");
    }

    // Changed between the two presses: the first press is taken back.
    let Shown { mut rt, wire, .. } = show((1280., 800.), true, Case::DefaultAsk, |_, _| {});
    number(&mut rt, "1");
    rt.update(|s, _| {
        s.data.approvals.cards.get_mut("el_1").unwrap().round += 1;
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut rt, 2);
    assert!(opened(&rt).armed.is_none());
    number(&mut rt, "1");
    assert!(
        wire.borrow().is_empty(),
        "a press from before the change answered"
    );

    // Covered by a reader: neither a press where Allow once stood nor
    // its key reaches it.
    let Shown { mut rt, wire, .. } = show((1280., 800.), true, Case::DefaultAsk, |_, _| {});
    let approve = keyed(&rt, "option-1").rect;
    number(&mut rt, "1");
    rt.update(|s, tx| {
        use alfonso_core::panes::words::{Body, Mark, Page, Words};
        let page = Page {
            mark: Mark::Notice,
            title: "Notice".into(),
            time: String::new(),
            woke: None,
            reason: None,
            body: Body::Text(Words::whole("Reader in front")),
            origin: Default::default(),
        };
        crate::dialog::words::open(s, page.into(), None, tx);
    });
    wait(&mut rt, "the covering reader", |rt| {
        rt.state.windows.first().covered_dialogs.len() == 1
    });
    click(&mut rt, approve);
    number(&mut rt, "1");
    assert!(wire.borrow().is_empty(), "a covered card answered");
}

#[test]
fn unreadable_media_keeps_the_whole_question_and_only_offers_decline() {
    // The recorded prompt fits in two headline lines in some system fonts
    // and three in others. Exercise the title and body on every system too.
    for split in [false, true] {
        let Shown { mut rt, wire, .. } =
            show((1280., 800.), true, Case::DefaultAsk, move |_, reply| {
                reply["result"]["scope"]["media"]["currency"] = "EUR".into();
                if split {
                    let prompt = reply["result"]["prompt"].as_str().unwrap();
                    reply["result"]["prompt"] = prompt.replacen("? ", "?\n", 1).into();
                }
            });
        assert!(drawn(&rt, "Generated media").is_none());
        assert!(rect_of(&rt, FACTS).is_none());
        let prompt = &rt.state.data.approvals.cards["el_1"].prompt;
        assert_eq!(prompt.contains('\n'), split);
        let question = drawn(&rt, prompt).expect("the complete spending question");
        let title = drawn(&rt, "Approve media spending");
        if split || crate::panes::ask_dialog::approval_view::headline_lines(prompt) > 2 {
            assert!(title.expect("the title above a long prompt")[1] < question[1]);
        } else {
            assert!(title.is_none(), "the short question is the headline");
        }
        assert!(
            drawn(
                &rt,
                "This app couldn’t read the spending request. You can still decline."
            )
            .is_some()
        );
        assert!(!keyed(&rt, "option-2").disabled);
        assert!(rect_of(&rt, "option-1").is_none(), "Allow is offered");
        number(&mut rt, "1");
        number(&mut rt, "1");
        assert!(
            wire.borrow().is_empty(),
            "an unreadable request was allowed"
        );
        number(&mut rt, "2");
        assert!(wire.borrow().is_empty(), "the first press sent an answer");
        number(&mut rt, "2");
        assert_eq!(wire.borrow().len(), 1, "decline must still work");
        assert_eq!(sent(&wire)["params"]["choiceId"], "deny");
    }
}

#[test]
fn a_budget_approval_preserves_the_amount_and_scope_of_the_recorded_offer() {
    use alfonso_core::wire::consent;
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/consent-requester-astrocyte-run-v1");
    for (case, expected) in [
        ("once", "allow_once"),
        ("over", "allow_run"),
        ("remaining", "allow_run"),
    ] {
        let reply: Value = serde_json::from_slice(
            &std::fs::read(folder.join(format!("{case}-phone-get-reply.json"))).unwrap(),
        )
        .unwrap();
        let record = &reply["result"];
        let choice = &record["options"][0];
        assert_eq!(choice["id"], expected);
        for size in [SIZES[0], SIZES[2]] {
            let mut rt = window_of(size);
            let mut card = consent::card(&reply).unwrap();
            assert_eq!(card.options[0].id, expected);
            let id = card.id.clone();
            rt.update(move |s, _| {
                card.created_at = s.model.now - 1000;
                card.expires_at = Some(s.model.now + 600_000);
                s.data.approvals.cards.clear();
                s.data.approvals.cards.insert(card.id.clone(), card);
                s.model.asks = crate::source::model(&s.data, s.model.now).asks;
                s.show_view_keyed(crate::views::NEEDS_PLACE);
            });
            open_in_dialog(&mut rt, &id);
            let title = record["title"].as_str().unwrap();
            wait(&mut rt, title, |rt| drawn(rt, title).is_some());
            for value in [&record["prompt"], &choice["label"]].into_iter().chain(
                record["facts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(|f| [&f["label"], &f["value"]]),
            ) {
                let words = value.as_str().unwrap();
                assert!(
                    drawn(&rt, words).is_some(),
                    "{case} {size:?} missing {words:?}"
                );
            }
            assert!(rect_of(&rt, CROSSINGS_KEY).is_none());
        }
    }
}

#[test]
fn a_limit_card_keeps_the_shared_sheet() {
    for size in SIZES {
        let mut rt = window_of(size);
        rt.update(|s, _| {
            let mut reply: Value = serde_json::from_slice(include_bytes!(
                "../../../../fixtures/consent-requester-astrocyte-media-v1.2/alfonso-limit-desktop-get-reply.json"
            ))
            .unwrap();
            media_scenes::bind(s, &mut reply);
            let card = media_scenes::card(s, reply);
            s.data.approvals.cards.clear();
            s.data.approvals.cards.insert(card.id.clone(), card);
            s.model.asks = crate::source::model(&s.data, s.model.now).asks;
            s.show_view_keyed(crate::views::NEEDS_PLACE);
        });
        open_in_dialog(&mut rt, "el_1");
        wait(&mut rt, "the approval dialog", |rt| {
            rect_of(rt, "approval-dialog").is_some()
        });
        assert!(drawn(&rt, "Generated media").is_none());
        assert!(drawn(&rt, "YOUR ANSWER").is_some());
        assert!(rect_of(&rt, "ask-option-0-label").is_some());
        assert!(rect_of(&rt, CROSSINGS_KEY).is_none());
    }
}

#[test]
fn a_different_media_grant_is_not_relabelled_allow_once() {
    let Shown { rt, wire, .. } = show((980., 640.), true, Case::DefaultAsk, |_, reply| {
        let grant = &mut reply["result"]["options"][0];
        assert_eq!(grant["id"], "allow_once");
        grant["id"] = "different_grant".into();
        grant["label"] = "Allow for this project".into();
    });
    assert!(wire.borrow().is_empty());
    assert!(drawn(&rt, "Allow once").is_none());
    assert!(drawn(&rt, "Allow for this project").is_some());
}

#[test]
fn a_choice_with_extra_terms_keeps_its_detail() {
    let Shown { rt, wire, .. } = show((980., 640.), true, Case::DefaultAsk, |_, reply| {
        reply["result"]["options"][0]["detail"] = "Includes the separate hosting fee.".into();
    });
    assert!(wire.borrow().is_empty());
    assert!(drawn(&rt, "Includes the separate hosting fee.").is_some());
}

#[test]
fn a_media_card_keeps_the_service_silence_rule() {
    type Silence = fn(&mut Value);
    let silences: [(Silence, &str); 2] = [
        (
            |reply| reply["result"]["noAnswer"] = "If you don’t answer, the video is made.".into(),
            "If you don’t answer, the video is made.",
        ),
        (
            |reply| reply["result"]["default"] = "allow_once".into(),
            "If you don’t answer: Allow once",
        ),
    ];
    for (silence, words) in silences {
        let Shown { rt, .. } = show((1280., 800.), false, Case::DefaultAsk, move |_, reply| {
            silence(reply)
        });
        assert!(rect_of(&rt, FACTS).is_some());
        assert!(drawn(&rt, "YOUR ANSWER").is_some());
        assert!(rect_of(&rt, "ask-option-0-label").is_some());
        assert_eq!(
            keyed(&rt, "approval-no-answer").text.as_deref(),
            Some(words)
        );
    }
}

#[test]
fn the_media_cards_own_warning_and_explanation_still_show() {
    let warning = "The provider is in preview.";
    let said = "Made for the launch page.";
    let Shown { rt, .. } = show(
        (1280., 800.),
        false,
        Case::AllowanceExhausted,
        move |_, reply| {
            reply["result"]["warnings"] = json!([warning]);
            reply["result"]["explanation"] = json!({"label": "Why", "text": said});
        },
    );
    let own = keyed(&rt, "approval-warning-0");
    assert_eq!(own.label, Some(format!("Warning: {warning}")));
    assert!(drawn(&rt, warning).is_some());
    assert!(
        in_card(&rt)
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|text| text.contains(said))),
        "the card's explanation is not drawn"
    );
    assert!(rect_of(&rt, CROSSINGS_KEY).is_some());
    assert_rows(&rt, "the media card with its own warning");
}

#[test]
fn a_paired_computers_card_names_that_computer_in_its_head() {
    let computer = crate::panes::analytics::budgets_scenes::WORKSHOP_DESK;
    let mut rt = window_of((1280., 800.));
    rt.update(move |s, _| {
        install_names(s);
        let mut reply = Case::DefaultAsk.reply();
        media_scenes::bind(s, &mut reply);
        let card = media_scenes::card(s, reply);
        s.data.approvals.cards.clear();
        s.data.approvals.apply_there(
            computer,
            alfonso_core::wire::consent::Update::All(vec![card]),
        );
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        s.show_view_keyed(crate::views::NEEDS_PLACE);
    });
    open_in_dialog(&mut rt, "el_1");
    wait(&mut rt, "the approval dialog", |rt| {
        rect_of(rt, "approval-dialog").is_some()
    });
    let name = rt.state.data.approval_computer_name(computer);
    let agent = &rt.state.model.agents[0].name;
    assert!(
        drawn(&rt, &format!("{agent} on {name} asks")).is_some(),
        "the head doesn't name {name}"
    );
    assert_rows(&rt, "its paired computer");
}

/// The media card's answer pressed twice by `press`: the choices sent and
/// the operations the window's gate passed.
fn answer_twice(press: impl Fn(&mut Runtime<App>)) -> (Vec<String>, Vec<Operation>) {
    let Shown { mut rt, wire, .. } = show((1280., 800.), true, Case::DefaultAsk, |_, _| {});
    let _ = crate::gate::take_authorized();
    press(&mut rt);
    press(&mut rt);
    let choices = wire
        .borrow()
        .iter()
        .map(|request| request.choice().to_owned())
        .collect();
    (choices, crate::gate::take_authorized())
}

#[test]
fn return_on_a_focused_media_answer_answers_as_its_number_key_does() {
    use super::return_keys::{physical_number, return_on};
    for (digit, row) in [('1', "option-1"), ('2', "option-2")] {
        let by_number = answer_twice(|rt| physical_number(rt, digit));
        assert_eq!(by_number.0.len(), 1, "two number keys answer once");
        let by_return = answer_twice(|rt| return_on(rt, row));
        assert_eq!(by_return, by_number, "Return on the focused {row}");
    }
}

#[test]
fn media_number_keys_keep_the_exact_legacy_answer_request() {
    use super::return_keys::physical_number;
    use crate::screen_tests::physical_return;

    for case in [Case::DefaultAsk, Case::OrdinaryLimitOnly] {
        for (digit, choice) in [('1', "allow_once"), ('2', "deny")] {
            let Shown { mut rt, wire, .. } = show((1280., 800.), true, case, |_, reply| {
                reply["result"]["round"] = 7.into();
            });
            assert_ne!(
                super::return_keys::focused(&rt).as_deref(),
                Some("option-1")
            );
            for _ in 0..2 {
                physical_return(&mut rt);
                settle(&mut rt, 2);
            }
            assert!(
                wire.borrow().is_empty() && opened(&rt).armed.is_none(),
                "no default answer"
            );
            physical_number(&mut rt, digit);
            assert!(wire.borrow().is_empty());
            physical_number(&mut rt, digit);
            let sent = wire.borrow();
            assert_eq!(sent.len(), 1, "{case:?}, {choice}");
            let expected = serde_json::to_vec(&json!({
                "method": "consent.answer",
                "params": {
                    "choiceId": choice,
                    "clientFeatures": ["option-group"],
                    "elicitationId": "el_1",
                    "expectedRound": 7,
                },
            }))
            .unwrap();
            assert_eq!(sent[0].body(), expected);
            assert_eq!(
                sent[0].timeout().as_secs() == 300,
                digit == '1' && case == Case::OrdinaryLimitOnly
            );
        }
    }
}
