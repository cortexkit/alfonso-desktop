use super::*;
use serde_json::json;

#[test]
fn the_media_approval_names_the_requesting_alfonso_without_a_limit_field() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = window_of(size);
        let mut name = String::new();
        rt.update(|s,_| {
            let mut reply:Value=serde_json::from_slice(include_bytes!("../../../../fixtures/consent-requester-astrocyte-media-v1.2/default-ask-desktop-get-reply.json")).unwrap();
            let result=&mut reply["result"];
            result["createdAtMs"]=json!(s.model.now - 1000);
            result["expiresAtMs"]=json!(s.model.now + 600_000);
            let agent=&s.model.agents[0];
            name=agent.name.clone();
            result["scope"]["agent_id"]=json!(agent.id);
            assert!(result["scope"].get("limit").is_none());
            let card=alfonso_core::wire::consent::card(&reply).unwrap();
            s.data.approvals.cards.clear();
            s.data.approvals.cards.insert(card.id.clone(),card);
            s.model.asks=crate::source::model(&s.data,s.model.now).asks;
            s.show_view_keyed(crate::views::NEEDS_PLACE);
        });
        open_in_dialog(&mut rt, "el_1");
        assert!(!name.is_empty());
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.label.as_deref() == Some(&format!("For {name}"))),
            "missing attribution for {name} at {size:?}"
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some(&name))
        );
    }
}

// The compact card for a generated media request: each of the four
// recorded cards, at the three reference window sizes, with its Alfonso,
// project, workspace and sign-in named by the ids this file installs.

use std::time::{Duration, Instant};

use crate::panes::ask_dialog::approval_view::media::{
    ALFONSO_KEY, BUTTONS_KEY, CROSSINGS_KEY, TERMS_KEY,
};
use crate::panes::ask_dialog::media_scenes::{self, Case, LONG};
use rune::ElementInfo;

const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
const PROJECT: &str = "Launch";
const WORKSPACE: &str = "Studio";
const FIXED: &str = "Approve once covers this request only.";
const VARIABLE: &str =
    "Approve once covers this request only. The provider may charge more than $1.68.";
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

/// What the card says asked for the person, as each sample files it.
fn reason(case: Case, agent: &str) -> String {
    match case {
        Case::DefaultAsk => "No allowance set · Ask every time (default)".into(),
        Case::RuleAsk => format!("{PROJECT} · Video · Ask every time"),
        Case::AllowanceExhausted => format!("{agent} · Video · One-off $2"),
        Case::OrdinaryLimitOnly => "Spending limit".into(),
    }
}

/// The warning's heading and lines each sample's request crosses.
fn crossed(case: Case, agent: &str) -> Option<(&'static str, Vec<String>)> {
    match case {
        Case::DefaultAsk | Case::RuleAsk => None,
        Case::AllowanceExhausted => Some((
            "This request exceeds these allowances and spending limits.",
            vec![
                format!("{agent} · Video: $0.32 left of $2."),
                format!("{PROJECT} · All generated media: $1.32 left of $3 this month."),
                "All paid usage · Spending limit: $0.32 left of $2 today.".into(),
            ],
        )),
        Case::OrdinaryLimitOnly => Some((
            "This request exceeds a spending limit.",
            vec!["All paid usage · Spending limit: $1.00 left of $1 today.".into()],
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

/// The card's two buttons: Deny, then Approve once at the foot's end.
fn assert_buttons(rt: &Runtime<App>, at: &str, window: (f32, f32)) {
    let approve = keyed(rt, "option-1");
    let deny = keyed(rt, "option-2");
    assert!(
        approve
            .label
            .as_deref()
            .unwrap()
            .starts_with("Approve once, 1")
    );
    assert!(deny.label.as_deref().unwrap().starts_with("Deny, 2"));
    let (a, d) = (approve.rect, deny.rect);
    assert!(drawn(rt, "Approve once").is_some_and(|words| inside(words, a)));
    assert!(drawn(rt, "Deny").is_some_and(|words| inside(words, d)));
    assert!(d[0] + d[2] <= a[0], "{at}: Deny {d:?} stands before {a:?}");
    assert!((d[1] - a[1]).abs() < 0.5, "{at}: one line of buttons");
    let dialog = keyed(rt, "approval-dialog").rect;
    let end = dialog[0] + dialog[2] - (a[0] + a[2]);
    assert!(
        (10. ..=30.).contains(&end),
        "{at}: Approve once ends {end} before the dialog's edge"
    );
    assert!(inside(a, keyed(rt, BUTTONS_KEY).rect));
    assert!(inside(
        keyed(rt, BUTTONS_KEY).rect,
        keyed(rt, "approval-foot").rect
    ));
    assert!(
        a[1] + a[3] <= window.1,
        "{at}: the buttons are below the window"
    );
}

#[test]
fn each_media_sample_is_one_compact_card_at_every_size() {
    for size in SIZES {
        for case in Case::ALL {
            let Shown { rt, agent, .. } = show(size, false, case, |_, _| {});
            let at = format!("{case:?} at {size:?}");
            let card = &rt.state.data.approvals.cards["el_1"];
            let [_, _, width, _] = keyed(&rt, "approval-dialog").rect;
            let [_, _, _, head] = keyed(&rt, "approval-head").rect;
            assert!((width - 544.).abs() <= 2., "{at}: width {width}");
            let expected = if size == SIZES[0] { 50. } else { 54. };
            assert!((head - expected).abs() <= 1., "{at}: head {head}");
            assert!(drawn(&rt, "Generated media").is_some(), "{at}: the head");
            assert!(rect_of(&rt, "approval-deadline").is_some(), "{at}");
            assert!(rect_of(&rt, crate::dialog::CLOSE_BUTTON).is_some(), "{at}");
            // Nothing of the generic sheet repeats what the card says.
            for gone in [
                card.prompt.as_str(),
                card.title.as_str(),
                "Spending Tracker asks",
                "YOUR ANSWER",
                "Allow once",
                "Don't allow",
            ] {
                assert!(drawn(&rt, gone).is_none(), "{at}: {gone:?} is drawn");
            }
            for gone in [
                "approval-no-answer",
                "approval-details",
                "approval-spend-for",
            ] {
                assert!(rect_of(&rt, gone).is_none(), "{at}: {gone} is drawn");
            }
            let name = keyed(&rt, ALFONSO_KEY);
            assert_eq!(name.text.as_deref(), Some(agent.as_str()), "{at}");
            assert_eq!(name.label, Some(format!("For {agent}")), "{at}");
            assert!(drawn(&rt, "wants to make one 10-second video").is_some());
            let fixed = case == Case::OrdinaryLimitOnly;
            for words in [
                "Project",
                PROJECT,
                "Model",
                "example-model · example-provider",
                if fixed { "Cost" } else { "Estimated cost" },
                "$1.12",
                "Asked by",
                &reason(case, &agent),
                if fixed { FIXED } else { VARIABLE },
            ] {
                assert!(drawn(&rt, words).is_some(), "{at}: {words:?} not drawn");
            }
            assert_eq!(
                drawn(&rt, "· $1.68 to reserve").is_some(),
                !fixed,
                "{at}: show a separate reservation only above the estimate"
            );
            assert!(drawn(&rt, "· at most $1.68").is_none());
            assert_eq!(
                in_card(&rt)
                    .iter()
                    .filter(|e| e.text.as_deref() == Some("$1.12"))
                    .count(),
                1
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
                assert!(inside(badge, keyed(&rt, BUTTONS_KEY).rect));
                assert!(inside(drawn(&rt, mark).unwrap(), badge));
                let deny = keyed(&rt, "option-2").rect;
                assert!(deny[0] + deny[2] <= badge[0]);
                assert!(badge[0] + badge[2] <= keyed(&rt, "option-1").rect[0]);
            }
            match crossed(case, &agent) {
                Some((heading, lines)) => assert_one_warning(&rt, &at, heading, &lines),
                None => assert!(rect_of(&rt, CROSSINGS_KEY).is_none(), "{at}"),
            }
            assert!(inside(
                keyed(&rt, TERMS_KEY).rect,
                keyed(&rt, "approval-dialog").rect
            ));
            assert_buttons(&rt, &at, size);
        }
    }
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
            "All paid usage · Spending limit: $0.32 left of $2 today.".into(),
            format!("{PROJECT} · Spending limit: $0.50 left of $10 this month."),
            format!("{WORKSPACE} · Spending limit: $0.10 left of $3 today."),
            format!("{sign_in} · Spending limit: $0.25 left of $1 today."),
            format!("{agent} · Spending limit: $0.40 left of $20 this month."),
            "Unknown sign-in · Spending limit: $1.00 left of $1 today.".into(),
        ];
        let at = format!("at {size:?}");
        assert_one_warning(
            &rt,
            &at,
            "This request exceeds these allowances and spending limits.",
            &lines,
        );
        assert_buttons(&rt, &at, size);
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
        assert_eq!(keyed(&rt, ALFONSO_KEY).text, Some(agent.clone()), "{at}");
        let project = format!("{LONG} Project");
        for words in [
            project.as_str(),
            &format!("{LONG} Model · {LONG} Provider"),
            "$1.123456",
            "· $1.680000001 to reserve",
            "Approve once covers this request only. The provider may charge more than $1.680000001.",
            &format!("{agent} · Video · One-off $2"),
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
            "This request exceeds these allowances and spending limits.",
            &[
                format!("{agent} · Video: $0.32 left of $2."),
                format!("{project} · All generated media: $1.32 left of $3 this month."),
                "All paid usage · Spending limit: $0.32 left of $2 today.".into(),
            ],
        );
        assert_buttons(&rt, &at, size);
    }
}

#[test]
fn approve_once_and_deny_ready_on_the_first_press_and_send_their_choice_on_the_second() {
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
            Some("Approve once, 1, Press again to allow")
        );
        hit(&mut rt, "option-1", 14.);
        assert_eq!(wire.borrow().len(), 1);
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
fn tab_reaches_approve_once_then_deny_as_it_reaches_the_shared_rows() {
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
    // Answered elsewhere: the buttons stay, unavailable.
    let Shown { mut rt, wire, .. } = show((1280., 800.), true, Case::DefaultAsk, |_, _| {});
    number(&mut rt, "1");
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
    let why = "This approval was already answered with another choice.";
    reply(&mut rt, &wire, Ok(Answered::Closed(why.into())));
    assert!(drawn(&rt, why).is_some());
    assert!(keyed(&rt, "option-1").disabled && keyed(&rt, "option-2").disabled);
    for key in ["option-1", "option-2"] {
        hit(&mut rt, key, 0.);
        hit(&mut rt, key, 14.);
    }
    number(&mut rt, "1");
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1, "a closed card answered again");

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

    // Covered by a reader: neither a press where Approve once stood nor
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
        assert!(rect_of(&rt, BUTTONS_KEY).is_none());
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
            assert!(drawn(&rt, FIXED).is_none());
            assert!(rect_of(&rt, TERMS_KEY).is_none());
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
        assert!(rect_of(&rt, "approval-media-facts").is_none());
        assert!(rect_of(&rt, BUTTONS_KEY).is_none());
    }
}

#[test]
fn a_different_grant_is_not_relabelled_approve_once() {
    let Shown { rt, wire, .. } = show((980., 640.), true, Case::DefaultAsk, |_, reply| {
        let grant = &mut reply["result"]["options"][0];
        assert_eq!(grant["id"], "allow_once");
        grant["id"] = "different_grant".into();
        grant["label"] = "Allow for this project".into();
    });
    assert!(wire.borrow().is_empty());
    assert!(drawn(&rt, "Approve once").is_none());
    assert!(rect_of(&rt, TERMS_KEY).is_none());
    assert!(drawn(&rt, "Allow for this project").is_some());
}

#[test]
fn a_choice_with_extra_terms_keeps_its_detail() {
    let Shown { rt, wire, .. } = show((980., 640.), true, Case::DefaultAsk, |_, reply| {
        reply["result"]["options"][0]["detail"] = "Includes the separate hosting fee.".into();
    });
    assert!(wire.borrow().is_empty());
    assert!(rect_of(&rt, TERMS_KEY).is_none());
    assert!(drawn(&rt, "Includes the separate hosting fee.").is_some());
}

#[test]
fn an_unfamiliar_silence_rule_keeps_the_shared_answers_under_the_compact_card() {
    let silences: [fn(&mut Value); 2] = [
        |reply| reply["result"]["noAnswer"] = "If you don't answer, the video is made.".into(),
        |reply| reply["result"]["default"] = "allow_once".into(),
    ];
    for silence in silences {
        let Shown { rt, .. } = show((1280., 800.), false, Case::DefaultAsk, move |_, reply| {
            silence(reply)
        });
        assert!(drawn(&rt, "Generated media").is_some());
        assert!(rect_of(&rt, "approval-media-facts").is_some());
        assert!(rect_of(&rt, BUTTONS_KEY).is_none());
        assert!(drawn(&rt, "YOUR ANSWER").is_some());
        assert!(rect_of(&rt, "ask-option-0-label").is_some());
        assert!(rect_of(&rt, "approval-no-answer").is_some());
    }
}

#[test]
fn the_cards_own_warning_and_explanation_still_show_on_the_compact_card() {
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
    assert!(drawn(&rt, "Generated media").is_some());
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
    assert!(rect_of(&rt, BUTTONS_KEY).is_some());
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
    assert!(
        drawn(&rt, &format!("Generated media on {name}")).is_some(),
        "the head doesn't name {name}"
    );
    assert!(rect_of(&rt, BUTTONS_KEY).is_some());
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

/// The two answers' flat faces, and how they hold under the pointer.
mod commands;
