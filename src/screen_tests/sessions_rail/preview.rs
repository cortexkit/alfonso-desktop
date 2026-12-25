//! Which windows offer the rail's Sessions list, by build. An ordinary
//! build offers it in none. A build made with the `sessions-preview`
//! feature, for trying Sessions on a real computer, offers it in every
//! window: one opened fresh with no saved record, each restored from the
//! window file, and one opened after them.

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
            ..WindowRecord::default()
        };
        crate::windows::open(s, tx, record, Opening::anywhere());
    });
}

/// Each open window's number and whether its list switch offers Sessions.
fn offers(s: &App) -> Vec<(u64, bool)> {
    s.windows
        .numbered()
        .map(|(number, window)| (number, window.quick_sessions.offered))
        .collect()
}

/// An ordinary build offers Sessions in no window, however it opened, and
/// its switch shows Sessions disabled.
#[test]
#[cfg_attr(
    feature = "sessions-preview",
    ignore = "a sessions-preview build offers Sessions in every window"
)]
fn an_ordinary_build_offers_sessions_in_no_window() {
    let fresh = crate::screen_tests::window_of((1280., 800.));
    assert_eq!(offers(&fresh.state), [(1, false)], "a fresh window");
    let mut rt = restored();
    open_new(&mut rt);
    assert_eq!(
        offers(&rt.state),
        [(1, false), (2, false), (3, false)],
        "two restored windows and a new one"
    );
    let sessions = element(&rt, SESSIONS).expect("the switch's Sessions choice");
    assert!(sessions.disabled);
    assert!(!sessions.focusable);
}

/// A `sessions-preview` build offers Sessions in a fresh window, in each
/// window restored from the window file and in a window opened after them,
/// and a press on Sessions there shows the list.
#[test]
#[cfg_attr(
    not(feature = "sessions-preview"),
    ignore = "needs a build with the sessions-preview feature"
)]
fn a_preview_build_offers_sessions_in_every_window_and_a_press_shows_them() {
    let mut fresh = Rig::sized((1280., 800.));
    assert_eq!(offers(&fresh.rt.state), [(1, true)], "a fresh window");
    let sessions = element(&fresh.rt, SESSIONS).expect("the switch's Sessions choice");
    assert!(!sessions.disabled);
    assert!(sessions.focusable);
    press_switch(&mut fresh, SESSIONS);
    assert!(fresh.rt.state.windows.first().quick_sessions.sessions);
    assert!(
        element(&fresh.rt, LIST).is_some(),
        "the fresh window lists sessions"
    );

    let mut rt = restored();
    open_new(&mut rt);
    assert_eq!(
        offers(&rt.state),
        [(1, true), (2, true), (3, true)],
        "two restored windows and a new one"
    );
    assert!(element(&rt, LIST).is_none(), "a window opens on its Fonsos");
    click_key(&mut rt, SESSIONS);
    assert!(rt.state.windows.first().quick_sessions.sessions);
    assert!(
        element(&rt, LIST).is_some(),
        "the restored window lists sessions"
    );
}

#[test]
fn quick_session_preview_leaves_an_unregistered_link_read_only() {
    use crate::rail::panel::{NEW_BUTTON, PANEL};
    use crate::source::quick_sessions::readiness::{entry_ready, ready_for};
    use crate::source::quick_sessions::tests::{HERE, key};
    use crate::state::FIRST;

    // The local client and rail run as usual, pointed at a stand-in socket
    // that does not register for interactions.
    let mut rig = Rig::with_service();
    let offered = cfg!(feature = "sessions-preview");
    assert_eq!(rig.rt.state.windows.first().quick_sessions.offered, offered);
    rig.service()
        .script
        .set_rows(vec![row(HERE, "This computer", "preview-row")]);
    if offered {
        press_switch(&mut rig, SESSIONS);
        rig.until("a Sessions rail row", |rig| {
            rig.rows(1, HERE) == ["preview-row"]
        });
        assert!(element(&rig.rt, LIST).is_some());
        assert_eq!(rig.service().script.watches(), 1);
    } else {
        assert!(element(&rig.rt, SESSIONS).unwrap().disabled);
        assert_eq!(rig.service().script.watches(), 0);
    }
    assert!(!entry_ready(&rig.rt.state, FIRST));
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
