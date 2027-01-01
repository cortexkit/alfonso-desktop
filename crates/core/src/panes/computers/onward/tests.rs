use super::*;
use crate::panes::approval_key::{
    CHECK_AGAIN, CHECK_FAILED, CONFIRM, FINISH_SETUP, READING, READY, Refusal, SET_UP, SETTING_UP,
    TURN_OFF,
};
use crate::panes::computers::desktop::Unpaired;
use crate::wire::computers::Share;

const SERVER: &str = "9d4177b0e2c51a0844f6b3d9c07e5a12";
const HERE: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";

fn names() -> Names<'static> {
    Names {
        name: "server",
        here: "laptop",
        here_id: Some(HERE),
        listed: &[],
        again: false,
    }
}

fn paired() -> Pairing {
    let mut pairing = Pairing::default();
    let generation = pairing.begin(SERVER, "server");
    pairing.change(generation, |session| {
        session.step = PairingStep::Paired {
            name: "server".into(),
            typed: false,
            took_place_of: None,
        };
    });
    pairing
}

fn listed(state: &str) -> Vec<Candidate> {
    vec![Candidate {
        fingerprint: SERVER.into(),
        name: "server".into(),
        platform: "linux".into(),
        state: state.into(),
        online: None,
        last_seen_ms: None,
    }]
}

fn device() -> Device {
    Device {
        fingerprint: SERVER.into(),
        name: Some("server".into()),
        platform: Some("linux".into()),
        class: "computer".into(),
        trust: None,
        tunnel: "established".into(),
        carrier: None,
        last_seen: None,
        shares: Some(vec![Share {
            module: "ckbus".into(),
            share: "hub".into(),
            label: "Join this message hub".into(),
            enabled: true,
            needs_review: false,
        }]),
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        proof: None,
        hub_conflict: None,
        ..Device::default()
    }
}

const TURNED_ON: &str = "server can now do this on laptop: \u{201c}Join this message hub\u{201d}. \
                         Turn it off, or anything else on, in this row.";

fn row(status: &str, tone: KeyTone, button: &str, action: RowAction) -> Row {
    Row {
        status: status.into(),
        tone,
        button: button.into(),
        action,
        cancel: action == RowAction::Confirm,
        turn_off: false,
        refusal: None,
        note: None,
        scope: None,
    }
}

fn off() -> Row {
    row(
        "Off. Set up this desktop to answer approvals on server.",
        KeyTone::Off,
        SET_UP,
        RowAction::SetUp,
    )
}

fn on() -> Row {
    row(READY, KeyTone::On, TURN_OFF, RowAction::TurnOff)
}

/// The strip for `way`, with what the pairing turned on known.
fn shown(way: &Way, app: App<'_>, approvals: Option<Row>) -> Strip {
    let device = device();
    strip(Facts {
        names: names(),
        way,
        took_place_of: None,
        device: Some(&device),
        app,
        joined_again: false,
        main: None,
        shows_all: false,
        approvals,
    })
}

fn words(strip: &Strip) -> Vec<String> {
    strip
        .parts
        .iter()
        .map(|part| match part {
            Part::Title(words) => format!("# {words}"),
            Part::Line(words) => words.clone(),
            Part::Quiet(words) => format!("~ {words}"),
            Part::Warning(words) => format!("? {words}"),
            Part::Refusal(words) => format!("! {words}"),
            Part::Command(words) => format!("$ {words}"),
            Part::Summary(words) => format!("sum {words}"),
            Part::Pairing(PairPart::Line(line)) => format!("app {}", line.words),
            Part::Pairing(_) => "app codes".into(),
            Part::Main(card) => format!("card {}", card.title),
            Part::Fold { words, button } => format!("{words} {}", pressed(button)),
            Part::Buttons(buttons) => buttons.iter().map(pressed).collect::<Vec<_>>().join(" "),
        })
        .collect()
}

fn pressed(button: &Button) -> String {
    format!(
        "[{}{}{}{}]",
        button.label,
        button
            .key
            .map(|key| format!(" ({key})"))
            .unwrap_or_default(),
        if button.strong { " strong" } else { "" },
        if button.enabled { "" } else { " off" },
    )
}

fn failed(state: PairState<'_>, not_allowed: bool) -> Way {
    let Some(End::Failed(failed)) = end("server", state, not_allowed) else {
        panic!("the app's pairing hasn't failed");
    };
    let mut ways = Ways::default();
    ways.fail(SERVER, failed);
    ways.of(&Pairing::default(), SERVER).unwrap().clone()
}

/// The first step after "They match": what the pairing turned on stays as a
/// line, and the app comes next.
#[test]
fn once_paired_the_strip_offers_the_app_and_says_what_was_turned_on() {
    let strip = shown(&Way::default(), App::Ready, None);
    assert_eq!(strip.step, Step::ComputersPaired);
    assert_eq!(
        words(&strip),
        [
            "# server and laptop are paired.",
            "Next, add Alfonso to server. Then its Fonsos and chats show here.",
            TURNED_ON,
            "[Not now (Esc)] [Pair this app (o) strong]",
        ]
    );
}

/// The app that went along with the pairing is added with nothing to press
/// but "Not now". Where that didn't work, the row is back at its own button
/// with the reason above, until the app is paired by a press.
#[test]
fn an_app_taken_along_needs_no_press_and_a_refusal_brings_its_button_back() {
    let strip = shown(&Way::default(), App::Together, None);
    assert_eq!(strip.step, Step::ComputersPaired);
    assert_eq!(
        words(&strip),
        [
            "# server and laptop are paired.",
            "~ Adding Alfonso to server\u{2026}",
            TURNED_ON,
            "[Not now (Esc)]",
        ]
    );
    let mut ways = Ways::default();
    ways.refuse(SERVER, "Another pairing is under way on laptop.".into());
    let way = ways.of(&Pairing::default(), SERVER).unwrap();
    let refused = words(&shown(way, App::Ready, None));
    assert_eq!(
        refused,
        [
            "# server and laptop are paired.",
            "! Another pairing is under way on laptop.",
            "Next, add Alfonso to server. Then its Fonsos and chats show here.",
            TURNED_ON,
            "[Not now (Esc)] [Pair this app (o) strong]",
        ]
    );
    ways.trying(SERVER);
    let way = ways.of(&Pairing::default(), SERVER).unwrap();
    assert!(!words(&shown(way, App::Ready, None)).contains(&refused[1]));
    assert!(!ways.is_added(SERVER));
    ways.added(SERVER);
    assert!(ways.is_added(SERVER));
}

/// While the app still reads what it needs, the button shows and can't be
/// pressed, and the line says why.
#[test]
fn a_button_that_waits_for_a_read_says_so_and_takes_no_press() {
    for (app, why) in [
        (App::Reading, "~ Reading what server allows\u{2026}"),
        (
            App::Busy("Studio PC"),
            "~ This app is still being paired with Studio PC.",
        ),
    ] {
        let strip = shown(&Way::default(), app, None);
        assert_eq!(words(&strip)[1], why);
        assert_eq!(
            words(&strip).last().unwrap(),
            "[Not now (Esc)] [Pair this app (o) strong off]"
        );
        assert!(strip.offers().1.contains(&(Action::PairApp, false)));
    }
}

/// An app that isn't in the account joins it first, in the same place, and
/// is offered that again when it left or the join failed.
#[test]
fn an_app_outside_the_account_joins_it_first() {
    for joining in [
        Joining::NotJoined { ended: None },
        Joining::Failed("no".into()),
    ] {
        let app = App::before_joining(Some(&joining)).unwrap();
        assert_eq!(
            words(&shown(&Way::default(), app, None)),
            [
                "# server and laptop are paired.",
                "Next, add Alfonso to your account. Then its Fonsos and chats can show here.",
                TURNED_ON,
                "[Not now (Esc)] [Join your account (i) strong]",
            ]
        );
    }
    let app = App::before_joining(Some(&Joining::Asking)).unwrap();
    let joining = words(&shown(&Way::default(), app, None));
    assert_eq!(
        joining[1],
        "Finish joining your account first, then this goes on."
    );
    // The sign-in's own steps take Esc, so "Not now" shows none.
    assert_eq!(joining.last().unwrap(), "[Not now]");
    assert!(matches!(App::before_joining(None), Some(App::Reading)));
    assert!(App::before_joining(Some(&Joining::Joined { computers: None })).is_none());
}

/// While the app's own pairing goes on, the strip says what it says anywhere,
/// with its buttons.
#[test]
fn the_apps_own_pairing_keeps_its_words_and_buttons() {
    let connecting = shown(&Way::default(), App::Pairing(PairState::Connecting), None);
    assert_eq!(connecting.step, Step::AppUnderWay);
    assert_eq!(
        words(&connecting),
        ["app Connecting this app to server\u{2026}", "[Cancel (c)]"]
    );
    let compare = PairState::Compare {
        code: "604118",
        here: Some(Some("604 118")),
        armed: false,
    };
    let compare = words(&shown(&Way::default(), App::Pairing(compare), None));
    assert_eq!(compare[1], "app codes");
    assert_eq!(
        compare[2],
        "[They match (m) strong] [They don\u{2019}t match (n)] [Cancel (c)]"
    );
    // The first press on "They match" only readies it: the buttons stay the
    // same ones, so the second press needs no new wait.
    let offers = |armed| {
        let state = PairState::Compare {
            code: "604118",
            here: Some(Some("604 118")),
            armed,
        };
        shown(&Way::default(), App::Pairing(state), None).offers()
    };
    assert_eq!(offers(false), offers(true));
}

/// An end that isn't known asks the computer again, and doesn't count as a
/// failure to try again.
#[test]
fn an_unknown_end_offers_to_check_again() {
    assert!(end("server", PairState::Unknown, false).is_none());
    let strip = words(&shown(
        &Way::default(),
        App::Pairing(PairState::Unknown),
        None,
    ));
    assert_eq!(
        strip.last().unwrap(),
        "[Not now (Esc)] [Check again (r) strong]"
    );
}

/// A failed pairing of the app keeps its place with its reason and Try again,
/// and never goes back to the first step.
#[test]
fn a_failed_step_keeps_its_place_with_its_reason() {
    let way = failed(PairState::NotGranted(Unpaired::Expired), false);
    let strip = shown(&way, App::Ready, None);
    assert_eq!(strip.step, Step::AppFailed);
    assert_eq!(
        words(&strip),
        [
            "The pairing wasn\u{2019}t confirmed in time. Nothing was paired.",
            "[Not now (Esc)] [Try again (o) strong]",
        ]
    );
    let refused = PairState::Refused {
        words: "No.",
        check: false,
    };
    assert_eq!(
        words(&shown(&failed(refused, false), App::Ready, None))[..2],
        ["# Pairing this app with server", "! No."]
    );
    let reading = words(&shown(&way, App::Reading, None));
    assert_eq!(
        reading[1..],
        [
            "~ Reading what server allows\u{2026}",
            "[Not now (Esc)] [Try again (o) strong off]",
        ]
    );
}

/// Only the refusal that means "it wasn't allowed there" gives the command
/// that allows it. It names both kinds, since it replaces what was allowed.
#[test]
fn a_computer_that_doesnt_allow_it_gives_the_command() {
    let refused = || PairState::Refused {
        words: "server has no access list for desktop apps yet.",
        check: false,
    };
    let strip = shown(&failed(refused(), true), App::Ready, None);
    assert_eq!(
        words(&strip),
        [
            "# Pairing this app with server",
            "server doesn\u{2019}t let laptop add apps yet. Run this on server, then press Try \
             again:",
            "$ ck callosum remote-pair allow 51c309aa7e42d1b86f03c4d72a90e6f5 --add-classes phone,app",
            "[Not now (Esc)] [Try again (o) strong]",
        ]
    );
    assert_eq!(strip.command(), Some(allow_command(HERE).as_str()));
    let other = shown(&failed(refused(), false), App::Ready, None);
    assert_eq!(other.command(), None);
    assert_eq!(
        words(&other)[1],
        "! server has no access list for desktop apps yet."
    );
}

/// The app is paired: "Set up" is what is left, once the approvals row has
/// been read.
#[test]
fn a_paired_app_offers_set_up_once_the_row_was_read() {
    let mut way = Way {
        went_on: true,
        ..Way::default()
    };
    let strip = shown(&way, App::Paired, Some(off()));
    assert_eq!(strip.step, Step::AppPaired);
    assert_eq!(
        words(&strip),
        [
            "# Alfonso can use server now.",
            "Last, let Alfonso answer server\u{2019}s questions, so that you don\u{2019}t need \
             the terminal there.",
            "[Not now (Esc)] [Set up (s) strong]",
        ]
    );
    let reading = row(READING, KeyTone::Off, "", RowAction::Busy);
    for row in [None, Some(reading)] {
        assert_eq!(
            words(&shown(&way, App::Paired, row)),
            [
                "# Alfonso can use server now.",
                "~ Reading what server allows\u{2026}",
                "[Not now (Esc)] [Set up (s) strong off]",
            ]
        );
    }
    // An app that was paired before: the first step is left out, and what the
    // pairing turned on stands under the step that comes first instead.
    way.went_on = false;
    let first = shown(&way, App::Paired, Some(off()));
    assert_eq!(first.step, Step::AppPaired);
    assert!(words(&first).contains(&TURNED_ON.to_owned()));
}

/// Set-up under way, its typed confirmation, a failure and a check that
/// failed each stay at this step.
#[test]
fn set_up_shows_each_state_of_the_approvals_row_in_its_place() {
    let way = Way {
        went_on: true,
        ..Way::default()
    };
    let shown = |row| {
        let strip = shown(&way, App::Paired, Some(row));
        assert_eq!(strip.step, Step::AppPaired);
        words(&strip)[1..].to_vec()
    };
    assert_eq!(
        shown(row(FINISH_SETUP, KeyTone::Off, SETTING_UP, RowAction::Busy)),
        [
            format!("~ {FINISH_SETUP}"),
            format!("[Not now (Esc)] [{SETTING_UP} (s) strong off]"),
        ]
    );
    assert_eq!(
        shown(row("Sure?", KeyTone::Off, CONFIRM, RowAction::Confirm)),
        ["sum Sure?", "[Cancel (c)] [Confirm (s) strong]"]
    );
    let refused = Row {
        refusal: Some(Refusal {
            words: "server can\u{2019}t be reached right now. Nothing changed.".into(),
            code: None,
            waits: false,
        }),
        ..off()
    };
    assert_eq!(
        shown(refused)[1..],
        [
            "! server can\u{2019}t be reached right now. Nothing changed.",
            "[Not now (Esc)] [Try again (s) strong]",
        ]
    );
    assert_eq!(
        shown(row(
            CHECK_FAILED,
            KeyTone::Warn,
            CHECK_AGAIN,
            RowAction::CheckAgain
        )),
        [
            format!("? {CHECK_FAILED}"),
            "[Not now (Esc)] [Check again (r) strong]".into(),
        ]
    );
    let elsewhere = "Finish setup in the other window.";
    assert_eq!(
        shown(row(elsewhere, KeyTone::Off, "", RowAction::Busy))[0],
        format!("~ {elsewhere}")
    );
}

/// With the key set up too, nothing is left: the last step only says so.
#[test]
fn a_key_that_is_set_up_leaves_only_done() {
    let way = Way {
        went_on: true,
        ..Way::default()
    };
    let strip = shown(&way, App::Paired, Some(on()));
    assert_eq!(strip.step, Step::Ready);
    assert_eq!(
        words(&strip),
        [
            "# server is ready.",
            "You see its Fonsos here, and can answer for it.",
            "[Done (Enter) strong]",
        ]
    );
}

/// A pairing that ends paired begins the way, which outlasts the pairing
/// itself and another computer's. A new pairing, or an unpairing seen in the
/// account's list, ends it; a list that is only late doesn't.
#[test]
fn a_way_lasts_until_it_is_ended_or_the_computers_are_unpaired() {
    let mut pairing = paired();
    let ways = Ways::default();
    assert!(ways.of(&pairing, SERVER).is_some(), "before the next look");
    let ways = ways.follow(&pairing, Some(&listed("available"))).unwrap();
    pairing.put_away();
    assert!(ways.of(&pairing, SERVER).is_some());
    assert!(ways.follow(&pairing, Some(&listed("available"))).is_none());
    assert!(ways.follow(&pairing, None).is_none());
    let ways = ways.follow(&pairing, Some(&listed("paired"))).unwrap();
    pairing.begin("ffffffffffffffffffffffffffffffff", "Studio PC");
    assert!(ways.follow(&pairing, Some(&listed("paired"))).is_none());

    let unpaired = ways.follow(&pairing, Some(&listed("available"))).unwrap();
    assert!(unpaired.of(&pairing, SERVER).is_none());
    pairing.begin(SERVER, "server");
    let anew = ways.follow(&pairing, Some(&listed("paired"))).unwrap();
    assert!(anew.of(&pairing, SERVER).is_none());

    let mut ended = ways.clone();
    ended.end(SERVER);
    assert!(ended.of(&Pairing::default(), SERVER).is_none());
}

/// A pairing that ended without pairing begins no way.
#[test]
fn a_pairing_that_failed_begins_no_way() {
    let mut pairing = Pairing::default();
    let generation = pairing.begin(SERVER, "server");
    pairing.change(generation, |session| {
        session.step = PairingStep::Declined { here: false }
    });
    assert!(Ways::default().of(&pairing, SERVER).is_none());
    assert!(Ways::default().follow(&pairing, None).is_none());
}

/// Trying again forgets the last failure, and each failure is told from the
/// one before it, so "Copied" of the first isn't shown on the second.
#[test]
fn a_new_try_forgets_the_last_failure() {
    let mut ways = Ways::default();
    let fail = |ways: &mut Ways| {
        let Some(End::Failed(failed)) = end("server", PairState::Cancelled, false) else {
            panic!("a cancelled pairing hasn't failed");
        };
        ways.fail(SERVER, failed);
        let way = ways.of(&Pairing::default(), SERVER).unwrap();
        shown(way, App::Ready, None).failure
    };
    let first = fail(&mut ways);
    ways.trying(SERVER);
    let way = ways.of(&Pairing::default(), SERVER).unwrap();
    let again = shown(way, App::Ready, None);
    assert_eq!(again.failure, None);
    assert!(!words(&again).contains(&TURNED_ON.to_owned()));
    assert_ne!(fail(&mut ways), first);
}

/// A computer that may do more than two things here folds them to their
/// count, so the buttons stay near their sentence. "Show all" names them.
#[test]
fn a_long_list_of_what_the_computer_may_do_folds() {
    let mut device = device();
    let share = device.shares.as_ref().unwrap()[0].clone();
    let labels = [
        "Join this message hub",
        "Use saved sign-ins",
        "Check a move",
    ];
    device.shares = Some(
        labels
            .into_iter()
            .map(|label| Share {
                label: label.into(),
                ..share.clone()
            })
            .collect(),
    );
    let shown = |shows_all| {
        words(&strip(Facts {
            names: names(),
            way: &Way::default(),
            took_place_of: None,
            device: Some(&device),
            app: App::NotJoined,
            joined_again: false,
            main: None,
            shows_all,
            approvals: None,
        }))
    };
    let folded = shown(false);
    assert_eq!(
        folded[2],
        "server can now do 3 things on laptop. [Show all (v)]"
    );
    assert!(folded[3].starts_with("[Not now (Esc)] [Join your account"));
    let open = shown(true);
    assert!(open[2].contains("\u{201c}Use saved sign-ins\u{201d}"));
    assert!(open[2].ends_with("[Show less (v)]"));
}

/// Settling the main computer comes before adding the app, and gives way to
/// a pairing of the app that shows its codes.
#[test]
fn the_main_computer_is_settled_before_the_app_is_added() {
    let with = |app, main| {
        strip(Facts {
            names: names(),
            way: &Way::default(),
            took_place_of: None,
            device: Some(&device()),
            app,
            joined_again: false,
            main: Some(main),
            shows_all: false,
            approvals: None,
        })
    };
    let finding = with(App::Ready, Stage::Line("Finding out".into()));
    assert_eq!(finding.step, Step::MainComputer);
    assert_eq!(
        words(&finding),
        ["# server and laptop are paired.", "~ Finding out"]
    );
    let settled = with(
        App::Paired,
        Stage::Settled {
            words: "server is your main computer.".into(),
            renamed: vec!["Robin is called Robin-2 now.".into()],
        },
    );
    assert_eq!(
        words(&settled),
        [
            "# server and laptop are paired.",
            "server is your main computer.",
            "~ Robin is called Robin-2 now.",
            "[Done (Enter) strong]"
        ]
    );
    assert_eq!(settled.main().unwrap().action, Action::LeaveMain);
    let codes = with(
        App::Pairing(PairState::Connecting),
        Stage::Line("Finding out".into()),
    );
    assert_eq!(codes.step, Step::AppUnderWay);
}
