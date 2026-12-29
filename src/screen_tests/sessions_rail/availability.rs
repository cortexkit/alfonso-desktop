//! The Sessions list is available in fresh, restored and newly opened
//! windows. Starting a session still requires a ready computer.

use alfonso_core::placement::{WindowRecord, WindowRecords};
use rune::Env;

use super::*;
use crate::placement::{Opening, WindowFile};
use crate::state::{OPTIONS, Options};

/// Two windows as a window file saves them, both with the rail open.
const SAVED: &str = r#"{"windows": [
    {"page": "Transcripts", "rail_open": true},
    {"page": "Focus", "rail_open": true}
]}"#;

/// A run whose window file chose the two windows of [`SAVED`], started as
/// the real start starts one, with no folder to save to.
fn restored() -> Runtime<App> {
    // Every window test asks for the sample, and the first to run sets it.
    let _ = OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    let records = serde_json::from_str::<WindowRecords>(SAVED)
        .unwrap()
        .windows;
    let file = WindowFile::chosen(None, records);
    let app = crate::placement::start(crate::app(), file, &[], false);
    let mut rt = app.headless_runtime((1280., 800.), Env::new(false, 1.));
    rt.set_wheel_glide(false);
    rt.frame(0.);
    settle(&mut rt, 2);
    rt
}

/// Opens one more window from window 1, as the app opens a new window.
fn open_new(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        let record = WindowRecord {
            page: "Focus".into(),
            rail_open: Some(true),
            ..WindowRecord::default()
        };
        crate::windows::open(s, tx, record, Opening::anywhere());
    });
}

#[test]
fn every_window_can_switch_to_sessions() {
    let assert_switch_works = |rt: &mut Runtime<App>| {
        settle(rt, 2);
        assert!(element(rt, LIST).is_none(), "a window opens on its Fonsos");
        let sessions = element(rt, SESSIONS).expect("the switch's Sessions choice");
        assert!(!sessions.disabled);
        assert!(sessions.focusable);
        click_key(rt, SESSIONS);
        assert!(element(rt, LIST).is_some(), "the window lists sessions");
    };
    let mut fresh = Rig::sized((1280., 800.));
    assert_eq!(fresh.rt.state.windows.numbered().count(), 1);
    assert_switch_works(&mut fresh.rt);
    assert!(fresh.rt.state.windows.first().quick_sessions.sessions);

    let mut rt = restored();
    assert_eq!(rt.state.windows.numbered().count(), 2);
    open_new(&mut rt);
    assert_eq!(
        rt.state
            .windows
            .numbered()
            .map(|(number, _)| number)
            .collect::<Vec<_>>(),
        [1, 2, 3],
        "two restored windows and a new one"
    );
    assert_switch_works(&mut rt);
    let keys: Vec<String> = rt
        .shared_window_keys()
        .iter()
        .map(|key| (*key).to_owned())
        .collect();
    assert_eq!(keys.len(), 2);
    for key in keys {
        rt.with_window(&key, assert_switch_works)
            .expect("an open window");
    }
    assert!(
        rt.state
            .windows
            .numbered()
            .all(|(_, window)| window.quick_sessions.sessions),
        "every restored and newly opened window lists sessions"
    );
}

#[test]
fn quick_sessions_leave_an_unregistered_link_read_only() {
    use crate::rail::panel::{NEW_BUTTON, PANEL};
    use crate::source::quick_sessions::readiness::{entry_ready, ready_for};
    use crate::source::quick_sessions::tests::{HERE, key};

    // The local client and rail run as usual, pointed at a stand-in socket
    // that does not register for interactions.
    let mut rig = Rig::with_service();
    rig.service()
        .script
        .set_rows(vec![row(HERE, "This computer", "local-row")]);
    press_switch(&mut rig, SESSIONS);
    rig.until("a Sessions rail row", |rig| {
        rig.rows(1, HERE) == ["local-row"]
    });
    assert!(element(&rig.rt, LIST).is_some());
    assert_eq!(rig.service().script.watches(), 1);
    assert!(!entry_ready(&rig.rt.state));
    assert!(ready_for(&rig.rt.state, &key(HERE)).is_none());
    click_key(&mut rig.rt, NEW_BUTTON);
    let panel = element(&rig.rt, PANEL).unwrap();
    let items = rig
        .rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&panel.path) && e.role.starts_with("menuitem"))
        .count();
    assert_eq!(items, 3, "only the existing New menu entries are shown");
}
