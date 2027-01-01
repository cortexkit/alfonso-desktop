//! The Settings protection page, the notice that offers it and its review
//! pressed as a person presses them: the button opens a review of the
//! service's own plan, the review's press passes the input gate once for
//! exactly that plan, a refused, outdated or lost answer changes nothing by
//! itself, and what an update brought shows on the setting it is about.

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::panes::settings::approval::{
    self as rules, Answer, Planned, Read, Request as Call, Served, Waits,
};
use alfonso_core::wire::settings::approval::{Turn, decode_approval};
use alfonso_core::wire::settings::{Show, decode_plan, decode_show};

use super::edits::{action_at, enter, focus, wait_for};
use super::*;
use crate::dialog::Dialog;
use crate::panes::settings::approval_page::{
    CANT_ASK, INVITE_REVIEW, NOT_NOW, SWITCH, TRY_AGAIN, review_key,
};
use crate::panes::settings::approval_review as review;
use crate::panes::settings::fields::notes as row_notes;
use crate::shown::Shown;
use crate::source::settings_approval::{take_answer, take_planned, take_read};

const ON_KEY: Mods = Mods {
    cmd: true,
    ctrl: false,
    alt: false,
    shift: false,
    logo: false,
};

/// A linked window drawing the named scene, with a stand-in for the
/// connection that records what would be sent.
fn approval_window(scene: &str) -> Runtime<App> {
    let (_, draw) = crate::panes::settings::APPROVAL_SCENES
        .iter()
        .find(|(name, _)| *name == scene)
        .expect("a Settings protection scene");
    approval_window_with(draw)
}

fn approval_window_with(draw: impl FnOnce(&mut App)) -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        s.settings_approval.calls = Some(Vec::new());
        s.settings_waiting.calls = Some(Vec::new());
        linked(s);
        draw(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    let _ = crate::gate::take_authorized();
    rt
}

fn sent(rt: &Runtime<App>) -> Vec<Call> {
    rt.state.settings_approval.calls.clone().unwrap_or_default()
}

fn applies(rt: &Runtime<App>) -> Vec<String> {
    sent(rt)
        .into_iter()
        .filter_map(|call| match call {
            Call::Apply { digest } => Some(digest),
            _ => None,
        })
        .collect()
}

fn reads(rt: &Runtime<App>) -> Vec<u64> {
    sent(rt)
        .into_iter()
        .filter_map(|call| match call {
            Call::Read { serial } => Some(serial),
            _ => None,
        })
        .collect()
}

/// The last review the window asked the service to plan.
fn asked(rt: &Runtime<App>) -> Option<(u64, Turn)> {
    sent(rt).into_iter().rev().find_map(|call| match call {
        Call::Plan { review, turn } => Some((review, turn)),
        _ => None,
    })
}

macro_rules! stamp_sample {
    ($name:literal) => {
        include_bytes!(concat!("../../../fixtures/config-stamp-v1/", $name)).as_slice()
    };
}

fn reply(sample: &[u8]) -> Vec<u8> {
    serde_json::from_slice::<Value>(sample).unwrap()["reply"]
        .to_string()
        .into_bytes()
}

fn plan(sample: &[u8]) -> Planned {
    Planned::Plan(Box::new(decode_plan(&reply(sample)).unwrap()))
}

fn digest_of(planned: &Planned) -> String {
    match planned {
        Planned::Plan(plan) => plan.digest.clone(),
        _ => panic!("not a plan"),
    }
}

fn status(sample: &[u8]) -> Read {
    Read {
        served: Served::Yes,
        status: Ok(decode_approval(&reply(sample)).unwrap()),
        prompt: None,
        can_turn_on: true,
    }
}

fn answer_plan(rt: &mut Runtime<App>, planned: Planned) {
    let (id, _) = asked(rt).expect("the review asks for its plan");
    rt.update(|s, _| take_planned(&mut s.data, id, planned));
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn off(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key) && e.disabled)
}

fn open_here(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::SettingsApproval(_))
    )
}

/// The window with the review of turning approval on read and drawn, from
/// the keyboard alone.
fn reviewing() -> (Runtime<App>, String) {
    let mut rt = approval_window("settings-approval-off");
    tab_to(&mut rt, SWITCH);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| open_here(rt) && asked(rt).is_some());
    assert_eq!(asked(&rt).unwrap().1, Turn::On);
    let planned = plan(stamp_sample!("stamp.json"));
    let digest = digest_of(&planned);
    answer_plan(&mut rt, planned);
    wait_for(&mut rt, |rt| {
        shows(rt, review::PRESS) && !off(rt, review::PRESS)
    });
    (rt, digest)
}

fn operation(digest: &str, choice: &str) -> Operation {
    Operation {
        kind: "config.apply",
        target: digest.to_owned(),
        choice: choice.to_owned(),
    }
}

#[test]
fn settings_approval_is_turned_on_from_the_keyboard_by_one_press() {
    let (mut rt, digest) = reviewing();
    assert!(
        applies(&rt).is_empty(),
        "opening the review applies nothing"
    );
    assert!(has(&rt, "Turn on settings protection?") && has(&rt, rules::PROGRAMS_HEADING));
    // The window was just raised by a press: the gate refuses this one.
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    tab_to(&mut rt, review::PRESS);
    push(&mut rt, Key::Enter);
    assert!(applies(&rt).is_empty());
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let _ = crate::gate::take_authorized();
    push(&mut rt, Key::Enter);
    assert_eq!(applies(&rt), std::slice::from_ref(&digest));
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(&digest, "Turn on")]
    );
    wait_for(&mut rt, |rt| shows(rt, review::WAITING));
    // While the computer's check is open, no key sends it again.
    push(&mut rt, Key::Enter);
    press(&mut rt, Key::Enter, ON_KEY);
    assert_eq!(applies(&rt).len(), 1);
    rt.update(|s, _| take_answer(&mut s.data, &digest, Answer::Done));
    wait_for(&mut rt, |rt| !open_here(rt) && focused(rt, SWITCH));
    wait_for(&mut rt, |rt| {
        has(rt, "\u{b7} On") && has(rt, rules::ON_ABOUT)
    });
    assert_eq!(applies(&rt).len(), 1);
}

#[test]
fn settings_approval_a_standard_installation_needs_only_one_press_on_turn_on() {
    let mut rt = approval_window("settings-approval-off");
    tab_to(&mut rt, SWITCH);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| open_here(rt) && asked(rt).is_some());
    let planned = plan(stamp_sample!("stamp-plan.standard.json"));
    let digest = digest_of(&planned);
    answer_plan(&mut rt, planned);
    wait_for(&mut rt, |rt| {
        shows(rt, review::LIST) && has(rt, rules::NO_DIFFERENCES)
    });
    assert!(has(&rt, "Safety level: Balanced"));
    assert!(!has(&rt, rules::PROGRAMS_HEADING));
    assert!(applies(&rt).is_empty());
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    enter(&mut rt, review::PRESS);
    wait_for(&mut rt, |rt| shows(rt, review::WAITING));
    assert_eq!(applies(&rt), [digest]);
}

#[test]
fn settings_approval_shows_setup_differences_above_settings_at_420_points() {
    let mut rt = approval_window("settings-approval-off");
    rt.set_viewport((420. + 2. * crate::dialog::MARGIN, 820.), 1.);
    tab_to(&mut rt, SWITCH);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| open_here(rt) && asked(rt).is_some());

    let mut reply: Value =
        serde_json::from_slice(&reply(stamp_sample!("stamp-plan.not-standard.json"))).unwrap();
    let long_setting = "/local-network-options-and-settings-for-this-installation".repeat(3);
    let message = format!("CortexKit: {long_setting} differs from what Setup installs.");
    let tail = "local-settings-and-backups-".repeat(6) + "daemon.jsonc";
    let path = dirs::home_dir().unwrap().join(&tail);
    let shortened = format!("~{}{tail}", std::path::MAIN_SEPARATOR);
    reply["view"]["not_standard"][0]["setting"] = json!(long_setting);
    reply["view"]["not_standard"][0]["file"] = json!(path);
    let planned = Planned::Plan(Box::new(decode_plan(reply.to_string().as_bytes()).unwrap()));
    let digest = digest_of(&planned);
    answer_plan(&mut rt, planned);

    let heading = |label| format!("settings-approval-line-{label}");
    let differences = heading(rules::DIFFERENCES_HEADING);
    let settings = heading(rules::SETTINGS_HEADING);
    wait_for(&mut rt, |rt| {
        shows(rt, review::LIST) && shows(rt, &differences)
    });
    assert!(!shows(&rt, &settings));
    assert!(has(&rt, rules::SHOW_ALL));
    assert!(has(&rt, &rules::routine_count(2)));
    assert!(!has(&rt, &message));
    assert!(has(
        &rt,
        "CortexKit: Confirmation for settings changes gives less protection than Balanced."
    ));
    tab_to(&mut rt, review::LIST);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| {
        shows(rt, &settings) && !off(rt, review::PRESS)
    });
    assert!(has(&rt, rules::HIDE_ALL));
    assert_eq!(rect_of(&rt, crate::dialog::SURFACE).unwrap()[2], 420.);
    let [x, y, w, h] = rect_of(&rt, "settings-approval-difference-0").unwrap();
    assert!(rect_of(&rt, &differences).unwrap()[1] < y);
    assert!(y + h < rect_of(&rt, &settings).unwrap()[1]);
    let elements = rt.elements();
    for (key, text, line_height) in [
        (
            "setup-difference-message-0",
            message.as_str(),
            crate::ui::scale::BODY.line_height,
        ),
        (
            "setup-difference-path-0",
            shortened.as_str(),
            crate::ui::scale::TEXT.line_height,
        ),
    ] {
        let element = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap();
        assert_eq!(element.text.as_deref(), Some(text));
        let [left, top, _, _] = element.rect;
        let [width, height] = element.text_size.unwrap();
        assert!(
            height > line_height && !element.text_cut,
            "{key} wraps without cutting"
        );
        assert!(
            left > x + 8. && left + width < x + w - 8.,
            "{key} stays inside the sides"
        );
        assert!(
            top > y && top + height < y + h,
            "{key} stays inside the row"
        );
    }
    let tree = rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == rune::accesskit::Role::Heading
            && node.label() == Some(rules::DIFFERENCES_HEADING)
    }));
    let spoken = format!("{message} {shortened}");
    assert_eq!(
        tree.nodes
            .iter()
            .filter(|(_, node)| {
                node.role() == rune::accesskit::Role::ListItem
                    && node.label() == Some(spoken.as_str())
            })
            .count(),
        1
    );

    enter(&mut rt, review::LIST);
    wait_for(&mut rt, |rt| {
        !shows(rt, &settings) && shows(rt, &differences)
    });
    assert!(applies(&rt).is_empty());
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    press(&mut rt, Key::Enter, ON_KEY);
    wait_for(&mut rt, |rt| shows(rt, review::WAITING));
    press(&mut rt, Key::Enter, ON_KEY);
    assert_eq!(applies(&rt), std::slice::from_ref(&digest));
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(&digest, "Turn on")]
    );
}

#[test]
fn settings_approval_review_closes_by_escape_and_gives_the_plan_back() {
    let (mut rt, digest) = reviewing();
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| !open_here(rt));
    wait_for(&mut rt, |rt| focused(rt, SWITCH));
    assert_eq!(sent(&rt).last(), Some(&Call::Discard(digest)));
    assert!(applies(&rt).is_empty());
}

#[test]
fn settings_approval_declined_leaves_the_review_open() {
    let (mut rt, digest) = reviewing();
    press(&mut rt, Key::Enter, ON_KEY);
    assert_eq!(applies(&rt), std::slice::from_ref(&digest));
    rt.update(|s, _| take_answer(&mut s.data, &digest, Answer::Declined));
    wait_for(&mut rt, |rt| shows(rt, review::TROUBLE));
    assert!(open_here(&rt) && !off(&rt, review::PRESS));
    assert!(has(
        &rt,
        "Verifying it\u{2019}s you didn\u{2019}t complete. Nothing was changed."
    ));
    assert_eq!(applies(&rt).len(), 1, "nothing goes again by itself");
}

/// The button is pressed at the end of a long list. How the press went stands
/// over the list, so the list goes there (issue #51).
#[test]
fn settings_approval_refused_from_the_lists_end_shows_why() {
    let mut rt = approval_window("settings-approval-turn-on-long");
    let top = |rt: &Runtime<App>| rect_of(rt, "settings-approval-body").unwrap()[1];
    let start = top(&rt);
    rt.wheel(864., 540., -3_000.);
    settle(&mut rt, 30);
    assert!(top(&rt) < start - 1_000., "the list is at its end");
    rt.update(|s, _| {
        let page = &mut Shown::quiet(&mut s.data.settings_approval).page;
        let operation = page.operation().expect("the press");
        page.send(&operation).expect("the call");
        let refused = Answer::Failed("Only a person can do this.".into());
        take_answer(&mut s.data, &operation.target, refused);
    });
    wait_for(&mut rt, |rt| shows(rt, review::TROUBLE));
    settle(&mut rt, 90);
    assert!((top(&rt) - start).abs() < 24., "it is at its start again");
}

#[test]
fn settings_approval_stale_review_is_read_again_and_needs_a_new_press() {
    let (mut rt, old) = reviewing();
    press(&mut rt, Key::Enter, ON_KEY);
    let first = asked(&rt).unwrap().0;
    rt.update(|s, _| take_answer(&mut s.data, &old, Answer::Changed));
    wait_for(&mut rt, |rt| asked(rt).unwrap().0 != first);
    wait_for(&mut rt, |rt| shows(rt, review::NOTICE));
    // The press was for a list that is gone: it does nothing any more.
    press(&mut rt, Key::Enter, ON_KEY);
    assert_eq!(applies(&rt), std::slice::from_ref(&old));
    let Planned::Plan(mut newer) = plan(stamp_sample!("stamp.json")) else {
        unreachable!()
    };
    newer.digest = format!("sha256:{}", "c".repeat(64));
    let digest = newer.digest.clone();
    answer_plan(&mut rt, Planned::Plan(newer));
    wait_for(&mut rt, |rt| !off(rt, review::PRESS));
    assert!(shows(&rt, review::NOTICE) && has(&rt, rules::CHANGED));
    assert_eq!(applies(&rt).len(), 1);
    let _ = crate::gate::take_authorized();
    press(&mut rt, Key::Enter, ON_KEY);
    assert_eq!(applies(&rt), [old, digest.clone()]);
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(&digest, "Turn on")]
    );
}

#[test]
fn settings_approval_names_an_unreadable_file_and_offers_no_turn_on() {
    let mut rt = approval_window("settings-approval-turn-on-unreadable");
    wait_for(&mut rt, |rt| shows(rt, review::TRY_AGAIN));
    assert!(!shows(&rt, review::PRESS));
    assert!(has(
        &rt,
        "Context and Memory Manager, /Users/example/.config/cortexkit/magic-context.jsonc: \
         configuration input must be a regular non-symlink file"
    ));
    press(&mut rt, Key::Enter, ON_KEY);
    assert!(applies(&rt).is_empty());
    let before = asked(&rt);
    enter(&mut rt, review::TRY_AGAIN);
    wait_for(&mut rt, |rt| asked(rt) != before);
}

#[test]
fn settings_approval_lost_answer_reads_the_state_once_and_sends_nothing() {
    let (mut rt, digest) = reviewing();
    press(&mut rt, Key::Enter, ON_KEY);
    // The read the page began when it came into sight is answered first.
    let begun = *reads(&rt).last().unwrap();
    rt.update(|s, _| {
        take_read(
            &mut s.data,
            begun,
            status(stamp_sample!("status-unstamped.json")),
        )
    });
    settle(&mut rt, 3);
    let before = reads(&rt).len();
    rt.update(|s, _| take_answer(&mut s.data, &digest, Answer::Lost));
    wait_for(&mut rt, |rt| reads(rt).len() > before);
    settle(&mut rt, 6);
    assert_eq!(reads(&rt).len(), before + 1, "one read of the state");
    press(&mut rt, Key::Enter, ON_KEY);
    assert_eq!(applies(&rt), [digest], "nothing is sent again");
    // It was turned on after all.
    let serial = *reads(&rt).last().unwrap();
    rt.update(|s, _| {
        take_read(
            &mut s.data,
            serial,
            status(stamp_sample!("status-stamped.json")),
        )
    });
    wait_for(&mut rt, |rt| !open_here(rt) && has(rt, "\u{b7} On"));
    assert_eq!(applies(&rt).len(), 1);
}

#[test]
fn settings_approval_is_turned_off_by_one_press() {
    let mut rt = approval_window("settings-approval-on");
    tab_to(&mut rt, SWITCH);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| open_here(rt) && asked(rt).is_some());
    assert_eq!(asked(&rt).unwrap().1, Turn::Off);
    let planned = plan(stamp_sample!("unstamp.json"));
    let digest = digest_of(&planned);
    answer_plan(&mut rt, planned.clone());
    wait_for(&mut rt, |rt| has(rt, rules::CHANGES_HEADING));
    // The keyboard is on Cancel, so Return alone turns nothing off.
    assert!(focused(&rt, review::CANCEL));
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| !open_here(rt) && focused(rt, SWITCH));
    assert!(applies(&rt).is_empty());

    let first = asked(&rt);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| open_here(rt) && asked(rt) != first);
    answer_plan(&mut rt, planned);
    wait_for(&mut rt, |rt| {
        shows(rt, review::PRESS) && !off(rt, review::PRESS)
    });
    press(&mut rt, Key::Enter, ON_KEY);
    assert_eq!(applies(&rt), std::slice::from_ref(&digest));
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(&digest, "Turn off")]
    );
    rt.update(|s, _| take_answer(&mut s.data, &digest, Answer::Done));
    wait_for(&mut rt, |rt| !open_here(rt) && has(rt, rules::OFF_ABOUT));
}

#[test]
fn settings_approval_not_known_offers_only_to_read_again() {
    let mut rt = approval_window("settings-approval-not-known");
    assert!(has(&rt, rules::NOT_KNOWN));
    assert!(!shows(&rt, SWITCH));
    // The read that began with the page fails as well.
    let serial = *reads(&rt).last().unwrap();
    rt.update(|s, _| {
        take_read(
            &mut s.data,
            serial,
            Read {
                status: Err("no answer".into()),
                ..status(stamp_sample!("status-stamped.json"))
            },
        )
    });
    wait_for(&mut rt, |rt| !off(rt, TRY_AGAIN));
    let before = reads(&rt).len();
    tab_to(&mut rt, TRY_AGAIN);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| reads(rt).len() == before + 1);
}

#[test]
fn settings_approval_retry_keeps_its_place_while_checking() {
    let mut rt = approval_window("settings-approval-not-known");
    let serial = *reads(&rt).last().unwrap();
    rt.update(|s, _| {
        take_read(
            &mut s.data,
            serial,
            Read {
                status: Err("no answer".into()),
                ..status(stamp_sample!("status-stamped.json"))
            },
        )
    });
    wait_for(&mut rt, |rt| !off(rt, TRY_AGAIN));
    tab_to(&mut rt, TRY_AGAIN);
    let before = reads(&rt).len();
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        TRY_AGAIN,
        |rt| reads(rt).len() > before,
        |rt| {
            assert_eq!(reads(rt).len(), before + 1);
            let serial = reads(rt)[before];
            rt.update(|s, _| {
                take_read(
                    &mut s.data,
                    serial,
                    status(stamp_sample!("status-unstamped.json")),
                )
            });
        },
        |rt| has(rt, rules::OFF_ABOUT),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
}

#[test]
fn settings_approval_offers_only_the_identity_check_when_the_service_can_set_it_up() {
    use crate::dialog::setup::operator_prompt_scenes as cut;
    use crate::panes::settings::approval_page::SET_UP_CHECK;
    let mut rt = approval_window("settings-approval-cant-ask");
    assert!(!shows(&rt, SET_UP_CHECK));
    rt.update(|s, _| crate::ui::setup_offer::show_as_required(s));
    wait_for(&mut rt, |rt| shows(rt, SET_UP_CHECK));
    assert!(off(&rt, SWITCH));
    assert!(!has(&rt, "ck setup operator-prompt"));
    rt.update(|s, _| cut::service_ready(s));
    wait_for(&mut rt, |rt| !shows(rt, SET_UP_CHECK));
    rt.update(|s, _| {
        crate::ui::setup_offer::show_as_required(s);
        cut::complete_on_open(s);
    });
    wait_for(&mut rt, |rt| shows(rt, SET_UP_CHECK));
    tab_to(&mut rt, SET_UP_CHECK);
    let _ = crate::gate::take_authorized();
    push(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.data.setup.as_ref().map(|r| r.entry),
        Some(alfonso_core::setup::inputs::Entry::OperatorPrompt)
    );
    assert!(asked(&rt).is_none() && applies(&rt).is_empty());
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, "setup.start");
    assert_eq!(authorized[0].target, "operator_prompt");
}

#[test]
fn settings_approval_is_not_turned_on_where_nobody_can_be_asked() {
    let mut rt = approval_window("settings-approval-cant-ask");
    wait_for(&mut rt, |rt| shows(rt, CANT_ASK));
    assert!(off(&rt, SWITCH));
    assert!(has(
        &rt,
        "CortexKit can't ask whether it's you yet. Set it up with ck setup operator-prompt. It \
         needs your administrator password once."
    ));
    rt.update(|s, tx| super::approval_review::open_from(s, Turn::On, SWITCH, tx));
    settle(&mut rt, 3);
    assert!(!open_here(&rt) && asked(&rt).is_none());
}

/// Where the service keeps updates working with approval on, the lock leads
/// to the page; where it doesn't, the page isn't there and the lock keeps
/// its explanation.
#[test]
fn settings_approval_page_is_where_the_lock_leads_only_while_it_is_listed() {
    let nav = |rt: &Runtime<App>| {
        let pane = pane_id(&rt.state);
        shows(rt, &format!("settings-nav-{pane}-approval"))
    };
    let mut rt = approval_window("settings-approval-off");
    let lock = protection::key(pane_id(&rt.state));
    assert!(nav(&rt));
    assert!(
        !shows(&rt, &lock),
        "on the page itself the lock would lead nowhere"
    );
    rt.update(|s, tx| go(s, pane_id(s), Page::Safety, tx));
    wait_for(&mut rt, |rt| shows(rt, &lock));
    enter(&mut rt, &lock);
    wait_for(&mut rt, |rt| has(rt, rules::OFF_ABOUT));
    assert!(rt.state.windows.first().dialog.is_none());

    rt.update(|s, tx| go(s, pane_id(s), Page::Safety, tx));
    let serial = *reads(&rt).last().unwrap();
    rt.update(|s, _| {
        take_read(
            &mut s.data,
            serial,
            Read {
                served: Served::No,
                ..status(stamp_sample!("status-unstamped.json"))
            },
        )
    });
    wait_for(&mut rt, |rt| !nav(rt));
    rt.update(|s, tx| go(s, pane_id(s), Page::Approval, tx));
    settle(&mut rt, 3);
    assert!(!has(&rt, rules::OFF_ABOUT));
    enter(&mut rt, &lock);
    wait_for(&mut rt, |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::SettingsProtection(_))
        )
    });
}

#[test]
fn settings_approval_shows_the_wait_even_when_no_device_can_receive_the_card() {
    let mut rt = approval_window("settings-approval-no-card");
    wait_for(&mut rt, |rt| has(rt, rules::NO_CARD));
    assert!(has(&rt, "1 change to settings is waiting"));
    assert!(!shows(&rt, &review_key(&Waits::Settings)));
    assert!(applies(&rt).is_empty());
}

#[test]
fn settings_card_code_is_drawn_on_the_protection_row_and_in_its_review() {
    let samples: Vec<Value> = serde_json::from_slice(scenes::CARD_NOT_SENT_SAMPLE).unwrap();
    let cases = [
        (
            "no_approving_device",
            "No other device may approve this yet.",
        ),
        (
            "only_this_computer",
            "This can only be approved on this computer.",
        ),
        (
            "too_many_changes",
            "Too many changes for a phone. Review them here.",
        ),
    ];
    for (code, sentence) in cases {
        let details = samples
            .iter()
            .find(|row| row["pending_settings_card_code"] == code)
            .unwrap();
        let mut rt = approval_window_with(|s| scenes::card_not_sent(s, details));
        wait_for(&mut rt, |rt| has(rt, sentence));
        assert!(!has(
            &rt,
            details["pending_settings_card_reason"].as_str().unwrap()
        ));

        enter(&mut rt, &review_key(&Waits::Settings));
        wait_for(&mut rt, |rt| {
            matches!(
                rt.state.windows.first().dialog.as_ref(),
                Some(Dialog::SettingsChange)
            ) && rt.elements().iter().any(|e| {
                !e.exiting
                    && e.key.as_deref() == Some("settings-change-no-card")
                    && e.text.as_deref() == Some(sentence)
            })
        });
        assert!(applies(&rt).is_empty());
    }
}

#[test]
fn settings_approval_lists_what_waits_and_opens_its_review() {
    let mut rt = approval_window("settings-approval-on-waiting");
    for words in [
        rules::WAITING_FOR_YOU,
        "3 settings changed",
        "By Cedar \u{b7} Context and Memory Manager, Agent Foundational Toolkit",
        "Agent Foundational Toolkit was replaced",
    ] {
        wait_for(&mut rt, |rt| {
            has(rt, words) || has(rt, &words.to_uppercase())
        });
    }
    let key = review_key(&Waits::Settings);
    tab_to(&mut rt, &key);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::SettingsChange)
        )
    });
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    wait_for(&mut rt, |rt| focused(rt, &key));
    // The replaced program's button follows, and leads to its module's page.
    let program = review_key(&Waits::Program("aft".into()));
    push(&mut rt, Key::Tab);
    assert!(focused(&rt, &program));
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| {
        rt.state.windows.first().panes.settings.page == Page::Module("aft".into())
    });
    assert!(rt.state.windows.first().dialog.is_none());
}

fn offered(rt: &Runtime<App>) -> bool {
    crate::approvals_panel::ordered(&rt.state)
        .iter()
        .any(|approval| {
            approval.target() == alfonso_core::panes::approvals_panel::Target::ProtectSettings
        })
}

#[test]
fn settings_approval_on_a_development_computer_keeps_the_manual_page_only() {
    let mut rt = approval_window("settings-approval-offer");
    wait_for(&mut rt, offered);
    rt.update(|s,_| {
        let list = serde_json::from_value(json!({"generation":2,"modules":[
            {"module_id":"example", "roles":[], "control_ops":[], "origin":"development", "ready":true}
        ]})).unwrap();
        s.data.apply_module_names(alfonso_core::wire::health::ModuleNames::from_catalog(&list));
    });
    wait_for(&mut rt, |rt| !offered(rt) && !shows(rt, INVITE_REVIEW));
    assert!(asked(&rt).is_none());
    rt.update(|s, tx| go(s, pane_id(s), Page::Approval, tx));
    wait_for(&mut rt, |rt| shows(rt, SWITCH));
    assert!(applies(&rt).is_empty());
}

#[test]
fn settings_approval_is_offered_over_the_pages_until_the_person_says_not_now() {
    let mut rt = approval_window("settings-approval-offer");
    wait_for(&mut rt, |rt| has(rt, rules::INVITE_TITLE));
    assert!(offered(&rt));
    // The review opens from the notice, and closing it leads back there.
    focus(&mut rt, INVITE_REVIEW);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| open_here(rt) && asked(rt).is_some());
    assert_eq!(asked(&rt).unwrap().1, Turn::On);
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| !open_here(rt) && focused(rt, INVITE_REVIEW));

    // The page itself has the button, and no notice over it.
    let before = rt.state.windows.first().panes.settings.page.clone();
    rt.update(|s, tx| go(s, pane_id(s), Page::Approval, tx));
    wait_for(&mut rt, |rt| shows(rt, SWITCH) && !shows(rt, INVITE_REVIEW));
    rt.update(|s, tx| go(s, pane_id(s), before, tx));
    wait_for(&mut rt, |rt| shows(rt, NOT_NOW));

    let _ = crate::gate::take_attempted();
    focus(&mut rt, NOT_NOW);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| !has(rt, rules::INVITE_TITLE));
    assert!(!offered(&rt));
    assert!(applies(&rt).is_empty() && crate::gate::take_attempted().is_empty());
}

#[test]
fn settings_approval_offer_in_the_approvals_list_opens_the_review_over_settings() {
    let mut rt = approval_window("settings-approval-offer");
    rt.update(|s, tx| {
        s.model.asks.clear();
        s.data
            .device_approvals
            .landed(Ok((Vec::new().into(), Vec::new())));
        crate::approvals_panel::toggle(s, true, tx);
    });
    wait_for(&mut rt, |rt| shows(rt, "approval-protect-settings"));
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| open_here(rt) && asked(rt).is_some());
    assert!(applies(&rt).is_empty());
    // Turned on, the offer is gone everywhere, and the keyboard is in the
    // pane the notice stood in.
    let planned = plan(stamp_sample!("stamp.json"));
    let digest = digest_of(&planned);
    answer_plan(&mut rt, planned);
    wait_for(&mut rt, |rt| {
        shows(rt, review::PRESS) && !off(rt, review::PRESS)
    });
    press(&mut rt, Key::Enter, ON_KEY);
    assert_eq!(applies(&rt), std::slice::from_ref(&digest));
    rt.update(|s, _| take_answer(&mut s.data, &digest, Answer::Done));
    wait_for(&mut rt, |rt| !open_here(rt) && !shows(rt, INVITE_REVIEW));
    assert!(!offered(&rt));
    let pane = crate::holder::pane_key(pane_id(&rt.state));
    wait_for(&mut rt, |rt| focused(rt, &pane));
}

/// The recorded reply of `config.show` after an update of the module `a`,
/// over a schema with its four settings.
fn updated(sample: &[u8]) -> Runtime<App> {
    let show: Show = decode_show(sample).unwrap();
    let schema = decode_schema(
        json!({"module_id": "a", "schema_digest": format!("sha256:{}", "a".repeat(64)),
        "schema": {"type": "object", "x-ck-apply": "live", "x-ck-layers": ["user"], "properties": {
            "interval": {"type": "integer", "title": "Check interval", "default": 30},
            "language": {"type": "string", "title": "Language", "default": "en"},
            "proxy": {"type": "string", "title": "Proxy", "default": ""},
            "threads": {"type": "integer", "title": "Threads", "default": 4}}}})
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module("a".into()));
        s.data.settings.modules = Some(Ok(alfonso_core::wire::settings::decode_modules(
            json!({"stamped": true, "modules": [{"module_id": "a", "display_name": "Alpha",
                "gated": true, "status": "adopted", "approved_generation": 3}]})
            .to_string()
            .as_bytes(),
        )
        .unwrap()));
        sample::install(s, (schema, show));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    wait_for(&mut rt, |rt| has(rt, "Check interval"));
    rt
}

macro_rules! settings_sample {
    ($name:literal) => {
        include_bytes!(concat!("../../../fixtures/config-settings-v1/", $name)).as_slice()
    };
}

#[test]
fn settings_notes_of_an_update_show_the_services_sentences_on_their_rows() {
    const KEPT: &str = "Version 1.4.0 suggests 30 instead of 60.";
    const REPLACED: &str = "Version 1.4.0 doesn't accept 32 any more, so 4 applies.";
    const WAITS: &str = "Your settings file sets this, and the setting is new in version 1.4.0. \
                         The line isn't used until you approve it in Alfonso.";
    const NEW: &str = "New in 1.4.0";
    let cases: [(&[u8], [bool; 4]); 5] = [
        (
            settings_sample!("show-update.kept.reply.json"),
            [true, false, false, false],
        ),
        (
            settings_sample!("show-update.new.reply.json"),
            [false, false, false, true],
        ),
        (
            settings_sample!("show-update.replaced.reply.json"),
            [false, true, false, false],
        ),
        (
            settings_sample!("show-update.waiting.reply.json"),
            [false, false, true, false],
        ),
        (settings_sample!("show-update.reply.json"), [true; 4]),
    ];
    for (sample, expected) in cases {
        let rt = updated(sample);
        assert_eq!(
            [KEPT, REPLACED, WAITS, NEW].map(|words| has(&rt, words)),
            expected
        );
        assert!(!has(&rt, "New in version 1.4.0."), "the tag says it");
        let pane = pane_id(&rt.state);
        assert_eq!(
            shows(&rt, &row_notes::use_key(pane, "/interval")),
            expected[0]
        );
        // No change of the file was read, so there is nothing to review.
        assert!(!shows(&rt, &row_notes::review_key(pane, "/proxy")));
    }
}

#[test]
fn settings_note_puts_the_suggested_value_in_the_draft_and_saves_nothing() {
    let mut rt = updated(settings_sample!("show-update.reply.json"));
    let key = row_notes::use_key(pane_id(&rt.state), "/interval");
    assert!(has(&rt, "Use 30"));
    rt.update(|s, _| s.settings_reads.calls.as_mut().unwrap().clear());
    focus(&mut rt, &key);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| {
        action_at(rt, "/interval") == Some(EditAction::Set(json!(30)))
    });
    // It waits in the page's draft like any other change, and the button,
    // which would do nothing more, keeps its place.
    wait_for(&mut rt, |rt| off(rt, &key));
    settle(&mut rt, 3);
    assert!(
        calls(&rt)
            .iter()
            .all(|call| matches!(call, Request::Shows(_) | Request::Registry)),
        "nothing is planned or saved: {:?}",
        calls(&rt)
    );
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn settings_note_of_a_waiting_line_opens_the_files_review() {
    let mut rt = approval_window("settings-approval-notes");
    wait_for(&mut rt, |rt| has(rt, "Use 15m") && has(rt, "New in 0.50.0"));
    let key = row_notes::review_key(pane_id(&rt.state), "/language");
    wait_for(&mut rt, |rt| shows(rt, &key));
    enter(&mut rt, &key);
    wait_for(&mut rt, |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::SettingsChange)
        )
    });
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| focused(rt, &key));
}

#[test]
fn settings_approval_review_builds_only_the_rows_near_sight() {
    let rt = approval_window("settings-approval-turn-on-long");
    assert!(open_here(&rt));
    let rows = rt
        .elements()
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("settings-approval-setting-aft"))
        })
        .count();
    assert!(rows > 0 && rows < 100, "{rows} of 200 rows are built");
}

#[test]
fn settings_approval_page_shows_waiting_parts_and_offers_no_approval_when_none() {
    let sentence = "Chat Views is off, so its changed settings wait until it runs again.";

    // Two settings that run and one part off: the settings row with Review…,
    // the quiet sentence under it, and a review that approves only the two.
    let mut rt = approval_window("settings-approval-waiting-part");
    wait_for(&mut rt, |rt| {
        has(rt, sentence) && has(rt, "2 settings changed")
    });
    assert!(shows(&rt, &review_key(&Waits::Settings)));
    assert!(shows(&rt, SWITCH));
    if let (Some(row_top), Some(line_top)) =
        (top_of(&rt, "2 settings changed"), top_of(&rt, sentence))
    {
        assert!(
            line_top > row_top,
            "the waiting line stands under the changes"
        );
    } else {
        panic!("both the settings row and the waiting line are drawn");
    }

    enter(&mut rt, &review_key(&Waits::Settings));
    wait_for(&mut rt, |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::SettingsChange)
        ) && shows(rt, file_change::APPROVE)
    });
    assert!(shows(&rt, "settings-change-waiting-part-0"));
    assert!(has(&rt, sentence));
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| rt.state.windows.first().dialog.is_none());

    // Only the off part changed: the sentence and Turn off…, no Review… row,
    // no Approvals row that leads to approving, and no approve write from the
    // review even when it is open.
    let mut rt = approval_window("settings-approval-only-waiting-part");
    wait_for(&mut rt, |rt| has(rt, sentence));
    assert!(shows(&rt, SWITCH));
    assert!(!shows(&rt, &review_key(&Waits::Settings)));
    assert!(rt.state.data.settings_waiting.waiting.approval().is_none());
    assert!(
        crate::approvals_panel::ordered(&rt.state)
            .iter()
            .all(|approval| {
                !matches!(
                    approval.target(),
                    alfonso_core::panes::approvals_panel::Target::Settings(_)
                )
            })
    );

    rt.update(file_change::open);
    wait_for(&mut rt, |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::SettingsChange)
        ) && shows(rt, "settings-change-waiting-part-0")
    });
    assert!(has(&rt, sentence));
    assert!(!shows(&rt, file_change::APPROVE));
    assert!(!shows(&rt, file_change::UNDO));

    let _ = crate::gate::take_attempted();
    press(&mut rt, Key::Enter, ON_KEY);
    settle(&mut rt, 3);
    assert!(crate::gate::take_attempted().is_empty());
    assert!(
        rt.state
            .settings_waiting
            .calls
            .as_deref()
            .unwrap()
            .iter()
            .all(|call| !matches!(call, crate::source::settings_waiting::Request::Write(_)))
    );
}
