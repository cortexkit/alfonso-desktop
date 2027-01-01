//! Turning on backup for paired computers, in a window with no screen: every
//! computer is a recorder that keeps what it was asked, this one behind the
//! app's own connection and each paired one behind its link, so a call that
//! went to the wrong computer shows.

use alfonso_core::wire::Link;
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::conn::{PairedError, PairedFailure, PairedLink};

use super::*;
use alfonso_desktop::test_support::{LinkControl, Recorder};

const LAPTOP: &str = "laptop-fingerprint";
const MINI: &str = "mini-fingerprint";
const LAPTOP_MACHINE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const MINI_MACHINE: &str = "cccccccccccccccccccccccccccccccc";
const TURN_ON: &str = "button:setup-turn-on";
const CALLS: [Op; 3] = [Op::BackupEnable, Op::BackupJoin, Op::BackupEnableCancel];

fn to_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The overview of an account that is invited to cloud backup: any other is
/// offered no first backup.
fn overview(mut setup: Value) -> Vec<u8> {
    setup["invitation"] = json!("invited");
    to_bytes(&json!({"state": "off", "setup": setup}))
}

fn answer(setup: Value) -> Vec<u8> {
    to_bytes(&json!({"result": {"setup": setup}}))
}

/// A paired computer whose overview shows `setup`.
fn computer(setup: Value) -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.events(Op::BackupOverviewWatch.name(), vec![overview(setup)]);
    recorder
}

/// What `computer` was asked of `op`.
fn asks(computer: &Recorder, op: Op) -> Vec<Value> {
    computer
        .asked()
        .into_iter()
        .filter(|asked| asked.method == op.name())
        .map(|asked| asked.params)
        .collect()
}

/// How many calls that turn on backup or stop that `computer` got.
fn calls(computer: &Recorder) -> usize {
    CALLS.iter().map(|&op| asks(computer, op).len()).sum()
}

struct Window {
    rt: Runtime<App>,
    here: Arc<Recorder>,
    _link: LinkControl,
}

/// The place on a computer whose own backup is on, paired with `laptop` and
/// `mini`.
fn place(laptop: &Arc<Recorder>, mini: &Arc<Recorder>) -> Window {
    let here = Recorder::new();
    here.events(
        Op::BackupOverviewWatch.name(),
        vec![to_bytes(
            &json!({"state": "up_to_date", "setup": {"state": "on"}}),
        )],
    );
    let (live, link) = LinkControl::start();
    live.stand_in_here(here.conn("this-computer"));
    let device = |fingerprint: &str, name: &str| Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: None,
        class: "computer".into(),
        trust: None,
        tunnel: "established".into(),
        carrier: None,
        last_seen: None,
        shares: None,
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        proof: None,
        hub_conflict: None,
        ..Device::default()
    };
    let links: Vec<(String, Option<Arc<dyn PairedLink>>)> = vec![
        (LAPTOP.into(), Some(laptop.link())),
        (MINI.into(), Some(mini.link())),
    ];
    let rt = window_starting((1400., 900.), move |s| {
        settle_gate(s, FIRST);
        pair(s, &[(LAPTOP, LAPTOP_MACHINE), (MINI, MINI_MACHINE)], links);
        s.data.computers.inventory = Some(Inventory {
            fingerprint: None,
            name: Some("Desk".into()),
            devices: vec![device(LAPTOP, "Laptop"), device(MINI, "Mini")],
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        });
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
        connect(s, live);
    });
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    take_authorized();
    Window {
        rt,
        here,
        _link: link,
    }
}

/// Where the control `id` is drawn whose key has `key` in it, the topmost
/// one last.
fn at(rt: &Runtime<App>, id: &str, key: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .filter(|element| {
            element.test_id.as_deref() == Some(id)
                && !element.exiting
                && element.key.as_deref().is_some_and(|own| own.contains(key))
        })
        .map(|element| element.rect)
        .next_back()
}

impl Window {
    /// Draws frames until `ready` holds, for at most ten seconds: a paired
    /// computer's calls run on the connection's own threads.
    fn until(&mut self, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.rt.frame(0.);
            if ready(&self.rt) {
                return;
            }
            assert!(Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Draws frames for a while, so anything that would go out has gone.
    fn idle(&mut self) {
        for _ in 0..40 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn press(&mut self, id: &str, key: &str) {
        self.rt.update(|s, _| gate_later(s, 1.));
        self.rt.frame(1.);
        let at = at(&self.rt, id, key).unwrap_or_else(|| panic!("{id} {key} is drawn"));
        click(&mut self.rt, at);
        settle(&mut self.rt, 3);
    }

    /// Opens Laptop's dialog from its row.
    fn open_laptop(&mut self) {
        self.until("Laptop's row", |rt| {
            at(rt, "button:setup-other", LAPTOP).is_some()
                || at(rt, "row:setup-other", LAPTOP).is_some()
        });
        let id = if at(&self.rt, "button:setup-other", LAPTOP).is_some() {
            "button:setup-other"
        } else {
            "row:setup-other"
        };
        self.press(id, LAPTOP);
        self.until("Laptop's dialog", |rt| {
            boxed(rt, "setup-dialog-body").is_some()
        });
    }
}

#[test]
fn backup_distinguishes_same_named_computers_on_the_page_and_in_the_dialog() {
    let mut rt = window_of((1400., 900.));
    let (_, show) = scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "backup-same-name")
        .unwrap();
    rt.update(|s, _| show(s));
    until(&mut rt, |rt| boxed(rt, "setup-dialog-body").is_some());
    assert_shows(
        &rt,
        &[
            "Back up Studio · 28dd3344",
            "Verify it’s you on Studio · 28dd3344.",
        ],
    );
    let spoken = rt.accessibility_json().to_string();
    assert!(spoken.contains("Back up Studio · 28dd3344"), "{spoken}");
    assert!(
        spoken.contains("Verify it’s you on Studio · 28dd3344."),
        "{spoken}"
    );
    rt.update(|s, _| *s.windows.scene_mut().dialog = None);
    settle(&mut rt, 3);
    let spoken = rt.accessibility_json().to_string();
    for who in ["Studio · 14ee1122, this computer", "Studio · 28dd3344."] {
        assert!(spoken.contains(who), "{spoken}");
    }
}

#[test]
fn backup_explains_a_missing_app_pairing_only_once_computers_has_answered() {
    let mut rt = window_of((1440., 960.));
    rt.update(|s, _| {
        scenes::story(s, "rest");
        area::sample_app_pairing_missing(s);
        s.data
            .computers
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .registry = "waiting".into();
    });
    until(&mut rt, |rt| boxed(rt, "computers").is_some());
    let key = crate::draw::computers_link_key(pane(&rt));
    assert!(rect_of(&rt, &key).is_none());
    let pause = crate::draw::toggle_key(pane(&rt));
    let before = rect_of(&rt, &pause).unwrap();
    rt.update(|s, _| {
        s.data
            .computers
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .registry = "synced".into();
    });
    until(&mut rt, |rt| rect_of(rt, &key).is_some());
    assert_shows(
        &rt,
        &["This app isn’t paired with Garden shed yet, so its backup isn’t shown here."],
    );
    assert_eq!(rect_of(&rt, &pause), Some(before));
    let spoken = rt.accessibility_json().to_string();
    assert!(spoken.contains("Open Computers"), "{spoken}");

    rt.update(move |_, tx| tx.focus(key, false));
    settle(&mut rt, 3);
    tab::press(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        shows(
            rt,
            "This app isn’t paired with Garden shed, so it can’t show its chats and approvals.",
        )
    });
}

#[test]
fn waiting_controls_backup_and_restore() {
    let laptop = computer(json!({"state": "off"}));
    laptop.reply(
        Op::BackupEnable.name(),
        answer(json!({"state": "waiting_for_person"})),
    );
    let mini = computer(json!({"state": "off"}));
    let mut window = place(&laptop, &mini);
    window.open_laptop();
    let key = window
        .rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.visible[2] > 0.
                && e.visible[3] > 0.
                && e.test_id.as_deref() == Some(TURN_ON)
                && e.key.as_deref().is_some_and(|key| key.contains(TURN_ON))
        })
        .expect("the paired computer's Turn on button")
        .key
        .unwrap();
    let release = support::waiting::hold_reply(&laptop, Op::BackupEnable.name());
    window.rt.update(|s, tx| {
        gate_later(s, 1.);
        tx.focus(key.clone(), true);
    });
    window.rt.frame(1.);
    let seen = support::waiting::observe(
        &mut window.rt,
        &key,
        |_| calls(&laptop) == 1,
        |_| release(),
        |rt| shows(rt, "Verify it’s you"),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(
        (calls(&laptop), calls(&mini), calls(&window.here)),
        (1, 0, 0)
    );
}

/// Laptop and Mini both can be turned on, and this computer shows its own
/// card as well: the call goes to the computer the dialog is about.
#[test]
fn backup_other_computer_gets_its_own_call_and_no_other_does() {
    let laptop = computer(json!({"state": "off"}));
    laptop.reply(
        Op::BackupEnable.name(),
        answer(json!({"state": "waiting_for_person"})),
    );
    let mini = computer(json!({"state": "off"}));
    let mut window = place(&laptop, &mini);
    window.until("both rows", |rt| {
        shows(rt, "Laptop")
            && shows(rt, "Mini")
            && at(rt, "button:setup-other", MINI).is_some()
            && at(rt, "button:setup-other", LAPTOP).is_some()
    });
    window.open_laptop();
    assert_shows(&window.rt, &["Back up Laptop"]);
    window.rt.update(|s, _| {
        s.data.backup.points = Some(Vec::new());
        let off = json!({"state": "off", "setup": {"state": "off", "invitation": "invited"}});
        notice(s, off);
    });
    window.until("this computer's card under the dialog", |rt| {
        boxed(rt, "backup-setup").is_some()
    });
    window.press(TURN_ON, TURN_ON);
    let here = window.here.clone();
    window.until("a call to some computer", |_| {
        calls(&laptop) + calls(&mini) + calls(&here) > 0
    });
    window.idle();
    assert_eq!(
        (calls(&laptop), calls(&mini), calls(&window.here)),
        (1, 0, 0),
        "calls to Laptop, Mini and this computer"
    );
    window.until("the question", |rt| shows(rt, "Verify it’s you"));
    let sent = asks(&laptop, Op::BackupEnable);
    assert_eq!(sent[0]["quotaBytes"], json!(50_000_000_000u64));
    let passed = take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(
        (
            passed[0].kind,
            passed[0].target.as_str(),
            passed[0].choice.as_str()
        ),
        ("engram.backup_enable", LAPTOP, "50000000000")
    );
    // This computer's own card shows nothing of it.
    let held = &window.rt.state.data.backup;
    assert_eq!(
        held.setup.setup().unwrap().state,
        alfonso_core::panes::backup::setup::State::Off
    );
}

#[test]
fn backup_other_computer_a_lost_answer_reads_that_computers_overview() {
    let laptop = computer(json!({"state": "off"}));
    laptop.answer_when(
        Op::BackupEnable.name(),
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    laptop.reply(
        Op::BackupOverview.name(),
        to_bytes(&json!({"result": {
            "state": "off", "setup": {"state": "off", "invitation": "invited"}
        }})),
    );
    let mini = computer(json!({"state": "off"}));
    let mut window = place(&laptop, &mini);
    window.open_laptop();
    window.press(TURN_ON, TURN_ON);
    window.until("the overview read back", |rt| {
        rt.state.data.backup.peers[LAPTOP].standing.can_press()
    });
    window.idle();
    assert_eq!(asks(&laptop, Op::BackupOverview).len(), 1);
    assert_eq!(calls(&laptop), 1, "nothing goes again by itself");
    window.press(TURN_ON, TURN_ON);
    window.until("the second call", |_| calls(&laptop) == 2);
    let sent = asks(&laptop, Op::BackupEnable);
    assert_eq!(sent[0], sent[1], "the same key and the same limit");
    window.idle();
    assert_eq!((calls(&mini), calls(&window.here)), (0, 0));
    assert!(asks(&window.here, Op::BackupOverview).is_empty());
}

#[test]
fn backup_other_computer_closing_the_dialog_cancels_nothing_and_the_row_opens_it_again() {
    let laptop = computer(json!({"state": "waiting_for_person", "requestKey": "a"}));
    let mini = computer(json!({"state": "setting_up", "requestKey": "b"}));
    let mut window = place(&laptop, &mini);
    window.until("both rows", |rt| {
        shows(rt, "Waiting for you…") && shows(rt, "Setting up…")
    });
    for _ in 0..2 {
        window.open_laptop();
        assert_shows(&window.rt, &["Verify it’s you"]);
        window.rt.update(alfonso_desktop::dialog::close);
        window.until("the page without the dialog", |rt| {
            rt.state.windows.first().dialog.is_none() && boxed(rt, "setup-dialog-body").is_none()
        });
    }
    window.idle();
    assert_eq!((calls(&laptop), calls(&mini)), (0, 0));
}

#[test]
fn backup_other_computer_on_says_so_in_the_dialog_with_done() {
    let laptop = computer(json!({"state": "setting_up", "requestKey": "a"}));
    let changes = laptop.next_live_events(Op::BackupOverviewWatch.name());
    let mini = computer(json!({"state": "on"}));
    let mut window = place(&laptop, &mini);
    window.open_laptop();
    assert_shows(&window.rt, &["Setting up…"]);
    assert_eq!(
        at(&window.rt, "button:setup-other", MINI).or(at(&window.rt, "row:setup-other", MINI)),
        None,
        "Mini's backup is on"
    );
    changes
        .send(to_bytes(
            &json!({"state": "behind", "setup": {"state": "on"}}),
        ))
        .unwrap();
    window.until("the end", |rt| {
        shows(rt, "Backup is on. The first backup is running.")
    });
    window.press("button:setup-done", "button:setup-done");
    window.until("the dialog closed", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
}

#[test]
fn backup_other_computer_without_a_link_says_so_and_keeps_its_attempt() {
    let laptop = computer(json!({"state": "setting_up", "requestKey": "a"}));
    let mini = computer(json!({"state": "off"}));
    let mut window = place(&laptop, &mini);
    window.open_laptop();
    let mini_link: Vec<(String, Option<Arc<dyn PairedLink>>)> =
        vec![(MINI.into(), Some(mini.link()))];
    window.rt.update(move |s, _| {
        pair(
            s,
            &[(LAPTOP, LAPTOP_MACHINE), (MINI, MINI_MACHINE)],
            mini_link,
        );
        s.wake_for_poll();
    });
    window.until("that Laptop can't be reached", |rt| {
        shows(rt, "Laptop can’t be reached right now.") && shows(rt, "Can’t be reached right now")
    });
    assert!(
        window.rt.state.data.backup.peers[LAPTOP]
            .standing
            .setup()
            .is_some()
    );
    assert!(shows_the_setup_dialog(&window.rt));
}

#[test]
fn backup_other_computer_that_turns_the_watch_down_is_asked_once_per_link() {
    let laptop = Recorder::new();
    laptop.refuse_subscribe(
        Op::BackupOverviewWatch.name(),
        PairedError::Refused {
            code: "method_not_found".into(),
            message: String::new(),
            detail: None,
        },
    );
    // Were it asked again, it would answer.
    laptop.events(
        Op::BackupOverviewWatch.name(),
        vec![overview(json!({"state": "off"}))],
    );
    let mini = computer(json!({"state": "off"}));
    let mut window = place(&laptop, &mini);
    window.until("Mini's row", |rt| {
        at(rt, "button:setup-other", MINI).is_some()
    });
    window.idle();
    window.rt.update(|s, _| s.show_view_keyed("Flows"));
    window.idle();
    window
        .rt
        .update(|s, _| s.show_view_keyed(alfonso_core::panes::backup::TITLE));
    window.idle();
    assert_eq!(asks(&laptop, Op::BackupOverviewWatch).len(), 1);
    assert_eq!(asks(&mini, Op::BackupOverviewWatch).len(), 2);
    assert!(!shows(&window.rt, "Laptop"));
}

#[test]
fn backup_other_computer_dialog_in_a_scripted_window_sends_nothing() {
    let laptop = computer(json!({"state": "off"}));
    let mini = computer(json!({"state": "off"}));
    let mut window = place(&laptop, &mini);
    window.rt.update(|s, _| gate_of(s, FIRST).look_only());
    window.open_laptop();
    window.press(TURN_ON, TURN_ON);
    window.idle();
    assert_eq!(
        (calls(&laptop), calls(&mini), calls(&window.here)),
        (0, 0, 0)
    );
}
