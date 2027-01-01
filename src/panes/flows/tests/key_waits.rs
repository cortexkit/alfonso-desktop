//! The Flows list and details of a flow whose version waits for its keys,
//! was refused them, or can't be made out, before its first install and
//! beside a version that runs. Every reply is one of Basal's recordings,
//! taken as the app takes it, or one with the change its test names.

use alfonso_core::pane_keys;
use alfonso_core::wire::SnapshotEvent;
use rune::ElementInfo;

use super::*;
use crate::panes::flow_details;
use crate::screen_tests::pane_cells::{assert_kept, builds_of};
use crate::screen_tests::quiet_motion;
use crate::state::FIRST;

/// The recordings' Alfonso, whom the window calls Juniper, and its flow.
const AGENT: &str = "agent_0123456789abcdef";
const FLOW: &str = "example--flow-watch_fa0c99df808d3088";
/// What the recorded first installs are called: Basal has no name for them
/// yet, so their purpose stands in for it.
const HEADING: &str = "Review or install a catalog flow";
/// The first moment the recorded keys can no longer be added. The
/// recordings are never rewritten; the app's clock moves to it.
const DEADLINE: i64 = 120_000;
const EARLIER: i64 = DEADLINE - 5_000;

/// Basal's recorded reply in `fixtures/{name}.json`. The newer recordings
/// keep the request beside it.
fn recorded(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(format!("{name}.json"));
    let value: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    value
        .pointer("/response/result")
        .cloned()
        .unwrap_or_else(|| value.clone())
}

fn waits(name: &str) -> Value {
    recorded(&format!("flows-phone-v1-key-wait/{name}"))
}

fn asks(name: &str) -> Value {
    recorded(&format!("flows-phone-v1-connect-needed/{name}"))
}

fn scope() -> Scope {
    Some(AGENT.to_owned())
}

/// Takes `reply` as the watch's newest overview of the recorded Alfonso.
fn take(data: &mut Data, reply: &Value) {
    let (overview, unreadable) = flows::overview(reply).unwrap();
    let notice = SnapshotEvent::Notice(overview, unreadable);
    assert_eq!(data.flows.apply_event(scope(), notice), None);
}

/// The Flows place at the recorded Alfonso, with `reply` taken and its flow
/// picked, five seconds before the recorded keys' time is up.
fn place(reply: &Value) -> (Runtime<App>, Rc<Cell<i64>>) {
    let clock = Rc::new(Cell::new(EARLIER));
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        s.model.source = Source::Live;
        s.model.now = clock.get();
        s.model.agents[0].id = AGENT.into();
        s.model.agents[0].name = "Juniper".into();
        s.test_clock = Some(clock.clone());
        s.show_view_keyed("Flows");
        rules::change_scope(&mut s.data.flows, scope());
        take(&mut s.data, reply);
        rules::pick(&mut s.data.flows, FLOW.into());
    });
    quiet_motion(&mut rt);
    settle(&mut rt, 3);
    (rt, clock)
}

/// Takes `reply` in a window already open, and draws it.
fn now_reads(rt: &mut Runtime<App>, reply: &Value) {
    rt.update(|s, _| take(&mut s.data, reply));
    settle(rt, 3);
}

/// The elements drawn wholly inside `area`, from the top down.
fn inside(rt: &Runtime<App>, area: [f32; 4]) -> Vec<ElementInfo> {
    let [x, y, w, h] = area;
    let mut found: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            let [a, b, c, d] = e.rect;
            !e.exiting
                && a >= x - 0.5
                && b >= y - 0.5
                && a + c <= x + w + 0.5
                && b + d <= y + h + 0.5
        })
        .collect();
    found.sort_by(|a, b| {
        a.rect[1]
            .total_cmp(&b.rect[1])
            .then(a.rect[0].total_cmp(&b.rect[0]))
    });
    found
}

fn words(rt: &Runtime<App>, area: [f32; 4]) -> Vec<String> {
    inside(rt, area)
        .into_iter()
        .filter_map(|e| e.text)
        .collect()
}

/// The whole of the details under the pane's own title.
fn details(rt: &Runtime<App>) -> [f32; 4] {
    let pane = pane_id(rt, Component::FlowDetails);
    rect_of(rt, &format!("flow-details-{pane}")).expect("the details are drawn")
}

/// The details' facts in the order drawn, each checked to say aloud what it
/// shows. A Fonso's avatar isn't spoken; here it is the initial of its name.
fn facts(rt: &Runtime<App>) -> Vec<String> {
    let pane = pane_id(rt, Component::FlowDetails);
    let area = rect_of(rt, &format!("flow-{pane}-facts")).expect("the facts are drawn");
    inside(rt, area)
        .into_iter()
        .filter(|e| e.role == "label")
        .map(|row| {
            let said = row.label.expect("a fact is spoken");
            let mut shown = words(rt, row.rect);
            shown.retain(|word| *word != crate::rail::initials("Juniper"));
            assert_eq!(shown.join(": "), said);
            said
        })
        .collect()
}

/// The flow's row in the list: its rectangle, and what it says aloud.
fn listed(rt: &Runtime<App>) -> ([f32; 4], String) {
    let key = format!("flow-{}-{FLOW}", pane_id(rt, Component::Flows));
    let row = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&key) && !e.exiting)
        .expect("the flow is listed");
    (row.rect, row.label.expect("the row is spoken"))
}

/// The colour of the dot in the flow's row.
fn dot_fill(rt: &Runtime<App>) -> Color {
    let small = |e: &ElementInfo| e.rect[2] == 5. && e.rect[3] == 5.;
    inside(rt, listed(rt).0)
        .into_iter()
        .find(small)
        .expect("the row has a dot")
        .fill
}

/// What each button in the details says.
fn buttons(rt: &Runtime<App>) -> Vec<String> {
    inside(rt, details(rt))
        .into_iter()
        .filter(|e| e.role == "button")
        .map(|e| e.label.or(e.text).unwrap_or_default())
        .collect()
}

/// The keys the details say are needed.
fn keys(rt: &Runtime<App>) -> Vec<String> {
    let mut keys = facts(rt);
    keys.retain(|fact| fact.starts_with("Key needed"));
    keys
}

/// Presses every shortcut that uninstalls a flow or turns it off or on,
/// with the keyboard in the details, and checks that none does anything.
fn shortcuts_do_nothing(rt: &mut Runtime<App>, what: &str) {
    assert_eq!(
        flow_details::hints(&rt.state, FIRST),
        pane_keys::FLOW_DETAILS,
        "{what}: no shortcut is offered"
    );
    keys_to_details(rt);
    settle(rt, 2);
    crate::gate::take_attempted();
    let before = rt.state.data.flows.picked.clone();
    for key in [
        Key::Text("x".into()),
        Key::Delete,
        Key::Backspace,
        Key::Text("t".into()),
    ] {
        press(rt, key);
    }
    assert!(
        rt.state.data.flows.armed.is_none(),
        "{what}: nothing readied"
    );
    assert!(crate::gate::take_attempted().is_empty(), "{what}");
    assert_eq!(rt.state.data.flows.picked, before, "{what}");
}

/// A first install that waits or was refused shows only what the overview
/// says of it, drawn and spoken alike, though the window held the details
/// and a failed uninstall of an earlier copy stored under the same id.
#[test]
fn every_recorded_first_install_shows_only_its_request() {
    const ENDED: &str = "Not installed. Access to a required key ended or was refused.";
    const RAN_OUT: &str = "Not installed. The time to get key access ran out.";
    const WAITING: &str = "Waiting for key access";
    let cases: [(Value, &str, u64, &[&str]); 7] = [
        (waits("overview-first-waiting"), WAITING, 1, &[]),
        (waits("overview-first-ended"), ENDED, 1, &[]),
        (waits("overview-first-deadline"), RAN_OUT, 1, &[]),
        (asks("overview-first-waiting"), WAITING, 1, &["OpenAI"]),
        (
            asks("overview-two-connections-one-granted"),
            WAITING,
            1,
            &["OpenAI · openai-second"],
        ),
        (asks("overview-bound-unavailable"), WAITING, 1, &[]),
        (
            asks("overview-replacement-attempt"),
            WAITING,
            2,
            &["OpenAI"],
        ),
    ];
    let (mut rt, _) = place(&waits("overview-update-ended"));
    for (reply, state, version, needed) in cases {
        let what = format!("{state} {needed:?}");
        now_reads(&mut rt, &waits("overview-update-ended"));
        rt.update(|s, _| {
            let full = flows::details(&waits("details-update-ended"));
            s.data.flows.apply_details(FLOW.into(), full);
            s.data.flows.failed = Some((FLOW.into(), "The earlier copy stayed.".into()));
        });
        settle(&mut rt, 2);
        for earlier in ["WHAT IT DOES", "INSTALLS", "The earlier copy stayed."] {
            assert!(top_of(&rt, earlier).is_some(), "{what}: {earlier}");
        }

        now_reads(&mut rt, &reply);
        let mut expected = vec![
            format!("State: {state}"),
            "Reaches: Juniper".into(),
            "Schedule: Every minute".into(),
            "Owner: Juniper".into(),
            format!("Requested: Version {version}"),
        ];
        expected.extend(needed.iter().map(|key| format!("Key needed: {key}")));
        assert_eq!(facts(&rt), expected, "{what}");
        // Its heading and those facts are the whole of the details.
        let whole: Vec<String> = std::iter::once(HEADING.to_owned())
            .chain(expected.iter().flat_map(|fact| {
                let (label, value) = fact.split_once(": ").unwrap();
                // A Fonso's avatar stands beside its name; for one the app
                // doesn't know, it is two letters.
                let mark = (value == "Juniper").then(|| "JU".to_owned());
                [Some(label.to_owned()), Some(value.to_owned()), mark]
                    .into_iter()
                    .flatten()
            }))
            .collect();
        assert_eq!(words(&rt, details(&rt)), whole, "{what}");
        assert_eq!(buttons(&rt), [""; 0], "{what}");
        shortcuts_do_nothing(&mut rt, &what);

        let line = if state == WAITING {
            WAITING
        } else {
            "Not installed"
        };
        let shown = [HEADING.to_owned(), format!("{line} · Reaches Juniper")];
        let (row, said) = listed(&rt);
        assert_eq!(words(&rt, row), shown, "{what}: no chip, no update");
        assert_eq!(said, shown.join(". "), "{what}");
        let palette = &rt.state.palette;
        let dot = if state == WAITING {
            palette.ink_4
        } else {
            palette.warn
        };
        assert_eq!(dot_fill(&rt), dot, "{what}");
        // The workspaces Basal couldn't read are said apart from all this.
        assert!(
            words(&rt, details(&rt))
                .iter()
                .all(|w| !w.contains("workspace"))
        );
        assert!(
            rt.elements().iter().any(|e| e
                .text
                .as_deref()
                .is_some_and(|words| words.contains("couldn’t read which workspaces"))),
            "{what}"
        );
    }
}

/// `reply` as Basal sends it for a flow with no update to speak of, and
/// paused by the person when `paused`.
fn serving(reply: &Value, paused: bool) -> Value {
    let mut reply = with_state(reply, paused);
    let row = reply["flows"][0].as_object_mut().unwrap();
    row.remove("update_pending");
    row.remove("install_decline_reason");
    reply
}

/// A closed approval is not proof that the vault delivered the key. It is
/// the next overview, not the lack of an open card, that ends the wait.
#[test]
fn the_key_check_without_an_open_card_ends_only_on_the_serving_overview() {
    let pending = asks("overview-first-waiting");
    let (mut rt, _) = place(&pending);
    assert!(rt.state.windows.first().dialog.is_none());
    for _ in 0..2 {
        assert_eq!(facts(&rt)[0], "State: Waiting for key access");
        assert!(facts(&rt).iter().any(|s| s == "Key needed: OpenAI"));
        now_reads(&mut rt, &pending);
    }
    let running = serving(&asks("overview-granted-mid-wait"), false);
    assert_eq!(
        running["flows"][0]["version"],
        pending["flows"][0]["version"]
    );
    assert_eq!(
        running["flows"][0]["flow_id"],
        pending["flows"][0]["flow_id"]
    );
    assert_eq!(running["flows"][0]["state"], "enabled");
    now_reads(&mut rt, &running);
    let shown = facts(&rt);
    assert_eq!(shown[0], "State: Running");
    assert!(
        !shown
            .iter()
            .any(|line| line.starts_with("Key needed:") || line.contains("Waiting for key access"))
    );
}

/// `reply`, with its flow paused by the person when `paused`.
fn with_state(reply: &Value, paused: bool) -> Value {
    let mut reply = reply.clone();
    if paused {
        let row = &mut reply["flows"][0];
        row["state"] = "disabled".into();
        row["disabled"] = json!({"by": "operator", "reason": "disabled by request"});
    }
    reply
}

/// An update beside a version that runs, or is paused, adds its own fact and
/// a line under the row. All else on both panes is as it is with no update.
#[test]
fn every_recorded_update_leaves_the_serving_version_as_it_was() {
    let approval = "Version 4 is waiting for approval.";
    let vault = "Version 5 needs a key from the vault.";
    let keys_wait = "Version 2 is waiting for key access.";
    let ended = "Update not installed. Access to a required key ended or was refused.";
    let ran_out = "Update not installed. The time to get key access ran out.";
    let (waiting, refused) = ("Update waiting for key access", "Update not installed");
    let old = |name: &str| recorded(&format!("flows-phone-v1/{name}"));
    let cases: [(Value, &str, &str, &[&str]); 8] = [
        (old("overview-catalog-update-open"), approval, approval, &[]),
        (
            old("overview-catalog-update-vault-failed"),
            vault,
            vault,
            &[],
        ),
        (waits("overview-update-waiting"), keys_wait, waiting, &[]),
        (waits("overview-update-ended"), ended, refused, &[]),
        (waits("overview-update-deadline"), ran_out, refused, &[]),
        (
            asks("overview-update-waiting"),
            keys_wait,
            waiting,
            &["Key needed: OpenAI"],
        ),
        (asks("overview-granted-mid-wait"), keys_wait, waiting, &[]),
        (asks("overview-deadline"), ran_out, refused, &[]),
    ];
    let (mut rt, _) = place(&serving(&cases[0].0, false));
    let list = pane_id(&rt, Component::Flows);
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(list), false));
    for (reply, fact, line, needed) in cases {
        for paused in [false, true] {
            let what = format!("{fact} paused: {paused}");
            now_reads(&mut rt, &serving(&reply, paused));
            let look = |rt: &mut Runtime<App>| {
                let filters = [
                    StateFilter::Running,
                    StateFilter::Paused,
                    StateFilter::Failed,
                    StateFilter::All,
                ];
                let under = filters.map(|filter| {
                    rt.update(|s, _| s.data.flows.filter = filter);
                    settle(rt, 2);
                    top_of(rt, "No matching automations.").is_none()
                });
                (
                    under,
                    dot_fill(rt),
                    buttons(rt),
                    *rt.state.windows.first().focused_pane,
                )
            };
            let before = look(&mut rt);
            assert_eq!(before.0, [!paused, paused, false, true], "{what}");
            assert_eq!(before.3, Some(list), "{what}: the keyboard's pane");
            assert_eq!(before.2, ["Uninstall"], "{what}");
            let (served, (_, said)) = (facts(&rt), listed(&rt));
            let state = if paused { "Paused" } else { "Running" };
            assert_eq!(served[0], format!("State: {state}"));

            now_reads(&mut rt, &with_state(&reply, paused));
            assert_eq!(look(&mut rt), before, "{what}");
            let mut expected = served;
            expected.insert(1, format!("Update: {fact}"));
            expected.extend(needed.iter().map(|&key| key.to_owned()));
            assert_eq!(facts(&rt), expected, "{what}");
            let (row, now_said) = listed(&rt);
            assert_eq!(now_said, format!("{said}. {line}"), "{what}");
            assert_eq!(words(&rt, row).last().unwrap(), line, "{what}");
            assert!(now_said.contains("Installed by "), "{what}: its chip stays");
        }
    }
}

/// A version refused for its keys reads so in the flow's own history, and no
/// other entry does.
#[test]
fn an_update_refused_its_keys_reads_not_installed_in_the_history() {
    for name in ["ended", "deadline"] {
        let (mut rt, _) = place(&waits(&format!("overview-update-{name}")));
        rt.update(|s, _| {
            let full = flows::details(&waits(&format!("details-update-{name}")));
            s.data.flows.apply_details(FLOW.into(), full);
        });
        settle(&mut rt, 3);
        let history: Vec<String> = words(&rt, details(&rt))
            .into_iter()
            .filter(|words| words.starts_with("Version ") && words.contains(" · "))
            .collect();
        assert!(
            matches!(&history[..], [new, old]
                if new.starts_with("Version 2 · not installed · ")
                    && old.starts_with("Version 1 · approved · ")),
            "{name}: {history:?}"
        );
    }
}

/// The recorded first install with its `projected` left out, or sent as
/// something else than yes or no.
#[test]
fn only_a_row_basal_marks_as_an_attempt_loses_its_details_and_controls() {
    let change = |projected: Option<Value>| {
        let mut reply = asks("overview-first-waiting");
        let row = reply["flows"][0].as_object_mut().unwrap();
        row.remove("projected");
        row.extend(projected.map(|value| ("projected".to_owned(), value)));
        // Named, so the row has a heading of its own whatever it is.
        row.insert("title".into(), "Named by its author".into());
        reply
    };
    let (mut rt, _) = place(&change(None));
    // A stored flow: it waits in the same words, is read in full, and its
    // keeper's note stands where Uninstall would. No key can be added.
    assert_eq!(facts(&rt)[0], "State: Waiting for key access");
    assert_eq!(keys(&rt), [""; 0]);
    let drawn = words(&rt, details(&rt));
    assert!(drawn.contains(&"Reading…".to_owned()), "{drawn:?}");
    assert!(
        drawn
            .iter()
            .any(|words| words.contains("keeps this automation in place")),
        "{drawn:?}"
    );

    now_reads(&mut rt, &change(Some("yes".into())));
    assert_eq!(
        facts(&rt),
        [
            "State: Needs attention",
            "Reaches: Juniper",
            "Runs: Every minute",
            "Owner: Juniper",
            "Version: 1",
        ]
    );
    let drawn = words(&rt, details(&rt));
    assert_eq!(drawn[0], "Named by its author");
    assert!(!drawn.contains(&"Reading…".to_owned()), "{drawn:?}");
    assert_eq!(buttons(&rt), [""; 0]);
    shortcuts_do_nothing(&mut rt, "an unreadable mark");
    assert!(listed(&rt).1.ends_with("Needs attention · Reaches Juniper"));
}

/// `reply`, its one flow asking for the keys `names` in that order, each a
/// connection of its own whose time ends at its own moment.
fn asking_for(names: &[(&str, i64)]) -> Value {
    let mut reply = asks("overview-first-waiting");
    let row = &mut reply["flows"][0];
    let asked = row["connect_needed"][0].clone();
    let asked = names.iter().enumerate().map(|(at, (name, ends))| {
        let mut asked = asked.clone();
        asked["connect_ref"] = format!("{at:032}").into();
        asked["name"] = (*name).into();
        asked["expires_at_ms"] = (*ends).into();
        asked
    });
    row["connect_needed"] = asked.collect();
    reply
}

#[test]
fn each_key_needed_has_its_own_row_in_basals_order() {
    let reply = asking_for(&[
        ("zeta", DEADLINE),
        ("alpha", DEADLINE),
        ("", DEADLINE),
        ("openai", DEADLINE),
    ]);
    let (rt, _) = place(&reply);
    assert_eq!(
        keys(&rt),
        [
            "Key needed: OpenAI · zeta",
            "Key needed: OpenAI · alpha",
            "Key needed: OpenAI",
            "Key needed: OpenAI",
        ],
        "two that read alike stay two"
    );
}

#[test]
fn a_flow_listed_twice_waits_but_asks_for_no_key() {
    let recorded = asks("overview-first-waiting");
    let row = recorded["flows"][0].clone();
    let unreadable = json!({"flow_id": FLOW, "title": "No state"});
    for (what, rows) in [
        ("twice", [row.clone(), row.clone()]),
        ("then unreadable", [row.clone(), unreadable.clone()]),
        ("unreadable first", [unreadable, row]),
    ] {
        let mut reply = recorded.clone();
        reply["flows"] = rows.to_vec().into();
        let (rt, _) = place(&reply);
        assert_eq!(facts(&rt)[0], "State: Waiting for key access", "{what}");
        assert_eq!(keys(&rt), [""; 0], "{what}");
    }
}

/// At the very moment a key can no longer be added its row goes, with
/// nothing else to wake the window, and the next key's row goes at its own.
/// Until then the window rests, and nothing but the details is built again.
#[test]
fn a_key_row_goes_at_its_deadline_and_the_wait_stays() {
    let (mut rt, clock) = place(&asking_for(&[("", DEADLINE), ("second", DEADLINE + 7_000)]));
    let [list, shown] = [Component::Flows, Component::FlowDetails].map(|kind| pane_id(&rt, kind));
    let both = facts(&rt);
    assert_eq!(both.len(), 7);
    let said = listed(&rt).1;
    assert_kept(&mut rt);
    let wake = |rt: &Runtime<App>| rt.next_wake().expect("a wake is set").as_secs_f64();
    let left = wake(&rt);
    assert!((4. ..=5.001).contains(&left), "the first deadline: {left}");

    // The wake comes a moment before the app's clock gets there: the clock
    // is read again, and the window waits for the rest.
    clock.set(DEADLINE - 1);
    rt.frame(left);
    assert_eq!(facts(&rt), both);
    assert!(wake(&rt) <= 0.002, "{}", wake(&rt));
    let built = [list, shown].map(builds_of);
    clock.set(DEADLINE);
    let left = wake(&rt);
    rt.frame(left);
    assert_eq!(facts(&rt)[..], [&both[..5], &both[6..]].concat());
    assert_eq!(
        [list, shown].map(builds_of),
        [built[0], built[1] + 1],
        "only the details are built again, once"
    );
    let left = wake(&rt);
    assert!((6.9..=7.001).contains(&left), "the second deadline: {left}");

    clock.set(DEADLINE + 7_000);
    rt.frame(left);
    assert_eq!(facts(&rt)[..], both[..5], "the request still waits");
    assert_eq!(listed(&rt).1, said);
    let left = wake(&rt);
    assert!(left > 40., "only the clock's minute is left: {left}");
    assert_kept(&mut rt);
}

/// An update's key ends without touching the version that runs.
#[test]
fn an_updates_key_row_goes_and_the_serving_version_keeps_its_controls() {
    let (mut rt, clock) = place(&asks("overview-update-waiting"));
    let mut left = facts(&rt);
    assert_eq!(left.pop().as_deref(), Some("Key needed: OpenAI"));
    clock.set(DEADLINE);
    let wake = rt.next_wake().unwrap().as_secs_f64();
    rt.frame(wake);
    assert_eq!(facts(&rt), left);
    assert_eq!(left[0], "State: Running");
    assert_eq!(left[1], "Update: Version 2 is waiting for key access.");
    assert_eq!(buttons(&rt), ["Uninstall"]);
}

/// The one poll that takes an overview off the connection sets the wake for
/// the key it asks for: no other poll need come before the deadline.
#[test]
fn the_poll_that_takes_an_overview_sets_the_wake_for_its_key() {
    let (mut rt, clock) = place(&waits("overview-first-waiting"));
    let (live, link) = LinkControl::start();
    rt.update(move |s, _| *s.live = Some(live));
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    rt.frame(0.);
    // A live window builds its model from what it reads.
    queue(&rt, |data| name_in_fleet(data, AGENT, "Juniper"));
    settle(&mut rt, 4);
    assert_eq!(keys(&rt), [""; 0]);
    let resting = rt.next_wake().map(|wait| wait.as_secs_f64());
    assert!(resting.is_none_or(|wait| wait > 6.), "{resting:?}");
    queue(&rt, |data| take(data, &asks("overview-first-waiting")));
    rt.frame(0.);
    assert_eq!(keys(&rt), ["Key needed: OpenAI"]);
    let left = rt.next_wake().expect("a wake is set").as_secs_f64();
    assert!((4. ..=5.001).contains(&left), "{left}");
    clock.set(DEADLINE);
    rt.frame(left);
    assert_eq!(keys(&rt), [""; 0]);
}

/// Each window that shows the key wakes for it, and one that shows none
/// doesn't.
#[test]
fn each_window_wakes_for_the_key_it_shows() {
    const B: &str = "b";
    let (mut rt, clock) = place(&asks("overview-first-waiting"));
    rt.update(|s, _| s.open_test_window(B));
    let asked = |rt: &mut Runtime<App>, window: Option<&str>| {
        rt.set_window_key(window);
        let mut ended = false;
        rt.update(|s, tx| ended = flow_details::wake_for_keys(s, tx));
        rt.set_window_key(None);
        ended
    };
    for window in [None, Some(B)] {
        assert!(!asked(&mut rt, window), "{window:?}: still time");
    }
    clock.set(DEADLINE);
    for window in [None, Some(B)] {
        assert!(asked(&mut rt, window), "{window:?}: its own details end it");
        assert!(!asked(&mut rt, window), "{window:?}: once");
    }

    clock.set(EARLIER);
    rt.update(|s, _| {
        let b = s.windows.ids()[1];
        s.show_view_in(b, "Rooms");
    });
    assert!(!asked(&mut rt, Some(B)));
    clock.set(DEADLINE);
    assert!(!asked(&mut rt, Some(B)), "it shows no flow");
}

/// A stored flow replaced by an attempt alone and stored again, both within
/// one frame, is another copy though every word of it reads the same: a
/// press held down through it, and an uninstall readied before it, do
/// nothing to it. The same overview taken again leaves both as they are.
#[test]
fn a_copy_stored_again_takes_neither_a_held_press_nor_a_readied_uninstall() {
    for replaced in [false, true] {
        for readied in [false, true] {
            let what = format!("replaced: {replaced}, readied: {readied}");
            let sent = Rc::new(RefCell::new(Vec::new()));
            let (mut rt, _) = place(&waits("overview-update-ended"));
            let calls = sent.clone();
            rt.update(|s, _| {
                *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
                s.place_write_calls = Some(Box::new(move |op, params| {
                    calls.borrow_mut().push((op, params));
                    None
                }));
            });
            settle(&mut rt, 2);
            let key = format!("flow-{}-uninstall", pane_id(&rt, Component::FlowDetails));
            let later = |rt: &mut Runtime<App>| {
                rt.update(|s, _| s.gate_clock += 1.);
                rt.frame(1.);
            };
            if readied {
                let button = rect_of(&rt, &key).unwrap();
                rt.pointer_move(button[0] + 9., button[1] + 9.);
                rt.pointer_down(button[0] + 9., button[1] + 9.);
                rt.pointer_up(button[0] + 9., button[1] + 9.);
                rt.frame(0.);
                assert_eq!(buttons(&rt), ["Press again to uninstall"], "{what}");
                later(&mut rt);
            }
            let button = rect_of(&rt, &key).unwrap();
            let at = (button[0] + 9., button[1] + 9.);
            rt.pointer_move(at.0, at.1);
            rt.pointer_down(at.0, at.1);
            rt.frame(0.);
            crate::gate::take_attempted();

            rt.update(|s, _| {
                if replaced {
                    take(&mut s.data, &asks("overview-first-waiting"));
                }
                take(&mut s.data, &waits("overview-update-ended"));
            });
            settle(&mut rt, 3);
            let again = rect_of(&rt, &key).expect("the copy may be uninstalled");
            assert!(
                (again[0]..again[0] + again[2]).contains(&at.0)
                    && (again[1]..again[1] + again[3]).contains(&at.1),
                "{what}: the pointer is still on the button"
            );
            rt.pointer_up(at.0, at.1);
            rt.frame(0.);
            let uninstalled = !replaced && readied;
            assert_eq!(sent.borrow().len(), usize::from(uninstalled), "{what}");
            assert_eq!(
                rt.state.data.flows.armed.is_some(),
                !replaced && !readied,
                "{what}"
            );
            if replaced {
                assert_eq!(buttons(&rt), ["Uninstall"], "{what}: at rest");
                assert!(crate::gate::take_attempted().is_empty(), "{what}");
            }
        }
    }
}

#[test]
fn a_new_automation_filter_keeps_the_list_and_settles_the_pick_once() {
    for keep in [true, false] {
        let reply = waits("overview-update-ended");
        let sent = Rc::new(RefCell::new(Vec::new()));
        let log = sent.clone();
        let (mut rt, _) = place(&reply);
        rt.update(|s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            s.place_write_calls = Some(Box::new(move |op, params| {
                log.borrow_mut().push((op, params));
                None
            }));
        });
        let pane = pane_id(&rt, Component::Flows);
        let list = list_key(pane);
        let row_layout = |rt: &Runtime<App>| {
            rt.elements()
                .into_iter()
                .filter(|e| {
                    !e.exiting
                        && e.path.contains("flows-slot-")
                        && (e.key.is_some() || e.text.is_some())
                })
                .map(|e| (e.path, e.rect, e.text))
                .collect::<Vec<_>>()
        };
        let opacity = |rt: &Runtime<App>| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(&list))
                .unwrap()
                .opacity
        };
        let before = row_layout(&rt);
        assert!(!before.is_empty());

        press_control(&mut rt, &controls::scope_key(pane));
        until(&mut rt, |rt| {
            picker_option(rt, rules::EVERY_ALFONSO).is_some()
        });
        let every = picker_option(&rt, rules::EVERY_ALFONSO).unwrap();
        press_control(&mut rt, &every);
        until(&mut rt, |rt| pending_scope(&rt.state) == Some(&None));
        assert!(!rt.state.data.flows.lists.contains_key(&None));
        assert_eq!(row_layout(&rt), before);
        assert_eq!(opacity(&rt), 1.);
        rt.frame(0.13);
        settle(&mut rt, 3);
        assert_eq!(row_layout(&rt), before);
        assert_eq!(opacity(&rt), 0.55);

        let button = format!("flow-{}-uninstall", pane_id(&rt, Component::FlowDetails));
        let rect =
            rect_of(&rt, &button).expect("the same automation’s detail controls stay in place");
        click(&mut rt, rect);
        assert_eq!(buttons(&rt), ["Press again to uninstall"]);
        rt.update(|s, _| s.gate_clock += 1.);
        rt.frame(1.);
        let [x, y, ..] = rect_of(&rt, &button).unwrap();
        rt.pointer_move(x + 9., y + 9.);
        rt.pointer_down(x + 9., y + 9.);
        rt.frame(0.);

        let new = if keep { reply } else { json!({"flows": []}) };
        rt.update(|s, _| {
            s.data.flows.apply_list(None, flows::overview(&new));
        });
        rt.frame(0.);
        assert_eq!(rt.state.data.flows.scope, None);
        assert!(pending_scope(&rt.state).is_none());
        assert_eq!(rt.state.data.flows.picked.as_deref(), keep.then_some(FLOW));
        assert_eq!(opacity(&rt), 1.);
        if !keep {
            rt.pointer_up(x + 9., y + 9.);
            rt.frame(0.);
            assert!(rect_of(&rt, &button).is_none());
            assert!(
                sent.borrow().is_empty(),
                "the released press must not send against the vanished pick"
            );
        }
    }
}

/// The same for a persona flow's Turn off, which the attempt alone doesn't
/// offer at all.
#[test]
fn a_persona_copy_stored_again_does_not_take_a_held_turn_off() {
    let attempt = |flow: &mut Value| {
        flow["projected"] = true.into();
        flow["state"] = "pending_approval".into();
        flow["waiting_on"] = "keys".into();
    };
    let prefrontal = Prefrontal::default();
    let mut rt = checked_persona_window(&prefrontal, |_| {});
    let key = switch_key(&rt);
    let [x, y, w, h] = rect_of(&rt, &key).unwrap();
    let (x, y) = (x + w * 0.4, y + h * 0.5);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| {
        land_calendar(&mut s.data, attempt);
        land_calendar(&mut s.data, |_| {});
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &key).is_some());
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_eq!(prefrontal.sent(), [], "the release turned the new copy off");
    assert!(crate::gate::take_attempted().is_empty());

    rt.update(|s, _| land_calendar(&mut s.data, attempt));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &key).is_none());
    shortcuts_do_nothing(&mut rt, "a persona's flow yet to be installed");
    physical_t(&mut rt);
    assert_eq!(prefrontal.sent(), []);
}
