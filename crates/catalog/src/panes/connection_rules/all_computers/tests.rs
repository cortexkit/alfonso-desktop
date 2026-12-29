use serde_json::json;

use super::*;
use crate::panes::connection_rules::{AddForm, State, Who, add_line};
use crate::permission_sign::Fonso;
use crate::permission_sign::rules::read;
use crate::permission_sign::samples::rules::{CEDAR, CONNECTION, MAIL, TOOL, as_received, reply};
use crate::wire::connection_rules::{NewRule, RuleEffect};

const EPOCH: Option<u64> = Some(7);

fn wanted(tool: &str) -> Wanted {
    Wanted {
        connection: CONNECTION.into(),
        plugin: Some(MAIL.into()),
        fonso: Some(Fonso {
            id: CEDAR.into(),
            name: Some("Cedar".into()),
        }),
        rule: NewRule {
            action: tool.into(),
            agent: Some(CEDAR.into()),
            target: None,
            effect: RuleEffect::Allow,
        },
    }
}

fn answer(name: &str) -> Answer {
    read(&wanted(TOOL), 7, reply(name).as_deref())
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// The form with the recorded tool, asked about, and the answer `name`.
fn said(name: &str) -> (AllComputers, Instant) {
    let start = Instant::now();
    let mut all = AllComputers::default();
    all.settle(Some(wanted(TOOL)), EPOCH, start);
    all.ask(1, start + PAUSE).unwrap();
    all.answered(1, answer(name));
    (all, start + PAUSE)
}

#[test]
fn it_is_off() {
    assert!(!OFFERED && !offered());
    let on = offer_for_tests(true);
    assert!(offered());
    drop(on);
    assert!(!offered());
}

#[test]
fn the_form_is_asked_about_once_it_stood_unchanged_for_a_while() {
    let start = Instant::now();
    let mut all = AllComputers::default();
    assert_eq!(all.wait(start), None, "nothing to ask about");
    all.settle(Some(wanted("save")), EPOCH, start);
    assert_eq!(all.wait(start), Some(PAUSE));
    assert_eq!(all.ask(1, start + ms(399)), None);
    // Another change starts the wait again; the same form once more doesn't.
    all.settle(Some(wanted(TOOL)), EPOCH, start + ms(300));
    all.settle(Some(wanted(TOOL)), EPOCH, start + ms(500));
    assert_eq!(all.ask(1, start + ms(699)), None);
    assert_eq!(all.ask(1, start + ms(700)), Some(wanted(TOOL)));

    let mut unlinked = AllComputers::default();
    unlinked.settle(Some(wanted(TOOL)), None, start);
    assert_eq!(
        unlinked.wait(start + PAUSE),
        None,
        "no connection to ask over"
    );
    let mut incomplete = AllComputers::default();
    incomplete.settle(None, EPOCH, start);
    assert_eq!(incomplete.wait(start + PAUSE), None);
}

#[test]
fn one_question_is_out_at_a_time_and_an_older_answer_is_dropped() {
    let start = Instant::now();
    let mut all = AllComputers::default();
    all.settle(Some(wanted("save")), EPOCH, start);
    all.ask(1, start + PAUSE).unwrap();
    all.settle(Some(wanted(TOOL)), EPOCH, start + ms(500));
    assert_eq!(all.ask(2, start + ms(5_000)), None, "one is out");
    let landed = all.answered(1, answer("prepare-stays-here"));
    assert_eq!(landed, Landed::default());
    assert_eq!(all.block(Some(&wanted(TOOL)), Signs::Yes), Block::Empty);
    all.ask(2, start + ms(5_000)).unwrap();
    assert_eq!(
        all.answered(1, answer("prepare-stays-here")),
        Landed::default()
    );
    assert!(all.answered(2, answer("prepare-tool")).changed);
    assert!(all.prepared(&wanted(TOOL)).is_some());
    assert_eq!(all.ask(3, start + ms(9_000)), None, "answered");
}

/// The button is drawn anew for each revision, and a press held on it then
/// counts for nothing.
#[test]
fn an_answer_with_nothing_to_say_leaves_the_button_as_it_is() {
    for (says, renews) in [
        (Answer::Nothing, false),
        (Answer::StaysHere(None), true),
        (Answer::Refused(Refusal::StoppedByDeny), true),
    ] {
        let start = Instant::now();
        let mut all = AllComputers::default();
        all.settle(Some(wanted(TOOL)), EPOCH, start);
        all.ask(1, start + PAUSE).unwrap();
        let before = all.revision();
        all.answered(1, says);
        assert_eq!(all.revision() != before, renews);
        assert_eq!(all.wait(start + PAUSE), None, "it isn't asked again");
    }
}

/// Back on what it was before, the form is asked about again: its first
/// answer went with the change.
#[test]
fn a_change_drops_the_answer_at_once() {
    let (mut all, now) = said("prepare-tool");
    assert_eq!(all.block(Some(&wanted("save")), Signs::Yes), Block::Empty);
    assert!(
        all.prepared(&wanted("save")).is_none(),
        "before the next poll, too"
    );
    all.settle(Some(wanted("save")), EPOCH, now);
    all.settle(Some(wanted(TOOL)), EPOCH, now);
    assert_eq!(all.block(Some(&wanted(TOOL)), Signs::Yes), Block::Empty);
    assert!(all.ask(2, now + PAUSE).is_some());

    let (mut all, now) = said("prepare-tool");
    all.settle(Some(wanted(TOOL)), Some(8), now);
    assert!(all.prepared(&wanted(TOOL)).is_none(), "another connection");
    assert!(all.ask(2, now + PAUSE).is_some());
}

#[test]
fn the_block_says_where_the_rule_counts() {
    let says = |name: &str, signs| said(name).0.block(Some(&wanted(TOOL)), signs);
    let words = vec!["Cedar may always use save_note with Mail.".to_owned()];
    assert_eq!(says("prepare-tool", Signs::Yes), Block::Everywhere(words));
    assert_eq!(says("prepare-tool", Signs::No), Block::HereOnly(None));
    assert_eq!(says("prepare-tool", Signs::Reading), Block::Empty);
    assert_eq!(
        says("prepare-stays-here", Signs::Yes),
        Block::HereOnly(None)
    );
    let until = 1_800_000_060_001;
    assert_eq!(
        says("prepare-stays-here-until", Signs::Yes),
        Block::HereOnly(Some(until))
    );
    assert_eq!(says("prepare-only-this-computer", Signs::Yes), Block::Empty);
    assert_eq!(EVERYWHERE, "Counts on all your computers.");
    assert_eq!(HERE_ONLY, "Counts on this computer only.");
    let said = |from, now| here_only(from, now, Zone::Utc);
    let day = 24 * 60 * 60 * 1000;
    assert_eq!(
        said(Some(until), until - 60_001),
        "Counts on this computer only. From 08:02 you can allow it on all your computers."
    );
    assert_eq!(
        said(Some(until), until - day),
        "Counts on this computer only. From 15 Jan 08:02 you can allow it on all your computers."
    );
    for (from, now) in [(None, 0), (Some(until), until), (Some(until), until + day)] {
        assert_eq!(said(from, now), HERE_ONLY);
    }
}

/// A refusal of the question says what adding the rule would say.
#[test]
fn each_refusal_says_what_adding_says_today() {
    for (code, says) in [
        (
            "stopped_by_deny",
            "Not added. A \u{201c}Don\u{2019}t allow\u{201d} that covers this is in force. It has to go first.",
        ),
        (
            "action_unavailable",
            "Not added. This action is unavailable.",
        ),
        (
            "email_rule_required",
            "Not added. This tool sends email. You can allow that on the card of an email, or block the tool here.",
        ),
        ("email_scope_changed", "Not added. Try again."),
        ("invalid_request", "Not added. Try again."),
    ] {
        let start = Instant::now();
        let mut all = AllComputers::default();
        all.settle(Some(wanted(TOOL)), EPOCH, start);
        let wanted = all.ask(1, start + PAUSE).unwrap();
        let frame = as_received(&json!({"code": code, "message": "no"}));
        let landed = all.answered(1, read(&wanted, 7, frame.as_deref()));
        let line = add_line(&Err(landed.refusal.unwrap()), None, "");
        assert_eq!(line, Some(AddLine::Danger(says.into())), "{code}");
        assert_eq!(all.block(Some(&wanted), Signs::Yes), Block::Empty);
    }
    let fields = [
        ("invalid_target_value", "This isn\u{2019}t an address."),
        (
            "public_mail_domain",
            "Many people share example.com, so only an exact address can be allowed.",
        ),
    ];
    for (code, says) in fields {
        let frame = as_received(&json!({"code": code, "message": "no"}));
        let Answer::Refused(refusal) = read(&wanted(TOOL), 7, frame.as_deref()) else {
            panic!("{code}")
        };
        let line = add_line(&Err(refusal), Some("email"), "example.com");
        assert_eq!(line, Some(AddLine::Field(says.into())), "{code}");
    }
    let older = as_received(&json!({"code": "unknown_method", "message": "no"}));
    assert_eq!(read(&wanted(TOOL), 7, older.as_deref()), Answer::Nothing);
}

#[test]
fn a_change_while_the_person_is_asked_ends_the_check() {
    let (mut all, now) = said("prepare-tool");
    let opening = Arc::new(());
    let wants = Arc::downgrade(&opening);
    all.check_started(opening);
    assert!(all.checking().is_some());
    assert!(all.prepared(&wanted(TOOL)).is_none(), "no second press");
    assert!(all.settle(Some(wanted("save")), EPOCH, now), "it ends");
    assert!(all.checking().is_none());
    assert_eq!(wants.strong_count(), 0, "no signature is wanted");
}

#[test]
fn what_changed_is_asked_about_again_at_once() {
    let (mut all, now) = said("prepare-tool");
    all.adding();
    assert_eq!(all.wait(now), None);
    all.ask_again();
    assert!(all.prepared(&wanted(TOOL)).is_none());
    assert!(all.ask(2, now).is_some(), "without another wait");
}

/// The rule goes in by the form alone, and only an "Allow" with somebody
/// picked is one to ask about.
#[test]
fn a_press_that_ends_leaves_its_line_and_the_form_takes_the_next() {
    let mut state = State::new(CONNECTION);
    state.open_form();
    let form = state.form_mut().unwrap();
    form.who = Some(Who::Alfonso(CEDAR.into()));
    assert!(state.add_sending(3, ""));
    assert!(!state.add_ended(2, None), "another press");
    assert!(state.form().is_some_and(AddForm::sending));
    assert!(state.add_ended(3, Some(line(CHANGED))));
    let form = state.form().unwrap();
    assert!(!form.sending());
    assert_eq!(form.line, Some(AddLine::Danger(CHANGED.into())));
}
