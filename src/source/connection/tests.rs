use super::testing::LinkControl;
use super::*;
use crate::chat::files::Files;
use crate::source::Live;
use alfonso_core::wire::recognition::Recovery;

/// What every try here is answered with: Subconscious runs, but the
/// workspace can't open.
const PAGE: Link = Link::Recovery(Recovery::Installed);

/// A window and its tries, which the test answers and whose timers it
/// ends. The window learns of nothing until [`Window::take`].
struct Window {
    live: Live,
    control: LinkControl,
    data: Data,
    files: Shown<Files>,
}

impl Window {
    fn new() -> Self {
        let (live, control) = LinkControl::start();
        Self {
            live,
            control,
            data: Data::new(Link::Connecting),
            files: Shown::default(),
        }
    }

    fn take(&mut self) {
        self.live.take(&mut self.data, &mut self.files);
    }

    /// Answers the one try that is out, and gives what ends the pause of
    /// `seconds` that follows it.
    fn answer(&self, seconds: u64) -> impl FnOnce() + use<> {
        let attempt = self.control.attempt();
        self.control.assert_no_attempt();
        attempt.send(PAGE).unwrap();
        let timer = self.control.timer(seconds);
        self.control.assert_no_timer();
        timer
    }

    /// The number of the try shown, and whether a newer one is under way.
    fn shows(&mut self) -> (Option<u64>, bool) {
        self.take();
        (*self.data.link_try, *self.data.trying_link)
    }
}

#[test]
fn each_try_over_a_page_is_marked_and_equal_answers_show_their_own_numbers() {
    let mut window = Window::new();
    assert_eq!(window.shows(), (None, false), "nothing has answered");
    let timer = window.answer(1);
    assert_eq!(window.shows(), (Some(1), false));
    assert_eq!(*window.data.link, PAGE);
    let page = Shown::version(&window.data.link);

    timer();
    assert_eq!(window.shows(), (Some(1), true), "a try by the timer");
    let _ = window.answer(2);
    assert_eq!(window.shows(), (Some(2), false));

    assert!(window.live.connect_now());
    assert_eq!(window.shows(), (Some(2), true), "a try by a press");
    let _ = window.answer(3);
    assert_eq!(window.shows(), (Some(3), false));
    assert_eq!(*window.data.link, PAGE);
    assert_eq!(Shown::version(&window.data.link), page, "equal answers");
}

#[test]
fn only_the_newest_try_can_be_held_and_only_once_it_has_ended() {
    let mut window = Window::new();
    assert!(window.live.hold_tries(1).is_none(), "the first try is out");
    let timer = window.answer(1);
    assert_eq!(window.shows(), (Some(1), false));

    // The window hears of neither the next try nor its equal answer.
    timer();
    assert!(window.live.hold_tries(1).is_none(), "the next try is out");
    let timer = window.answer(2);
    assert!(window.live.hold_tries(1).is_none(), "the next try ended");
    assert_eq!(window.shows(), (Some(2), false));

    let hold = window.live.hold_tries(2);
    assert!(hold.is_some());
    assert!(window.live.hold_tries(2).is_none(), "held already");
    assert!(
        !window.live.connect_now(),
        "the refused hold ended the other"
    );
    window.control.assert_no_attempt();
    assert_eq!(window.shows(), (Some(2), false));

    drop(hold);
    assert!(window.live.connect_now());
    let _ = window.answer(3);
    timer();
    window.control.assert_no_attempt();
    assert!(window.live.hold_tries(3).is_some());
}

#[test]
fn a_timer_due_during_a_hold_starts_its_try_once_when_the_hold_ends() {
    let mut window = Window::new();
    let timer = window.answer(1);
    let hold = window.live.hold_tries(1).unwrap();
    timer();
    assert!(!window.live.connect_now());
    window.control.assert_no_attempt();
    assert_eq!(window.shows(), (Some(1), false), "no try is under way");

    drop(hold);
    assert_eq!(window.shows(), (Some(1), true));
    // It is the only try, and the pauses after it go on from the first.
    window.answer(2)();
    window.answer(3)();
    let _ = window.answer(5);
}

#[test]
fn a_timer_not_due_when_a_hold_ends_keeps_its_time() {
    let mut window = Window::new();
    let replaced = window.answer(1);
    assert!(window.live.connect_now());
    let timer = window.answer(2);
    assert_eq!(window.shows(), (Some(2), false));

    let hold = window.live.hold_tries(2).unwrap();
    // A newer try took this one's place, so the hold keeps no try for it.
    replaced();
    drop(hold);
    window.control.assert_no_attempt();
    window.control.assert_no_timer();
    assert_eq!(window.shows(), (Some(2), false));

    timer();
    let _ = window.answer(3);
    assert_eq!(window.shows(), (Some(3), false));
}

#[test]
fn local_grant_marker_changes_at_each_reported_connection_loss() {
    let mut data = Data::new(Link::Connecting);
    let marker = |data: &Data| data.approvals.grant_visit_marker(None, "waiting");
    let version = Shown::version(&data.approvals);
    let waiting = marker(&data);
    connection_changed(&mut data, ConnectionState::Restored { epoch: 1 });
    assert!(marker(&data) == waiting, "the first epoch is not a loss");

    // All reports arrive before the approval poll can verify any grant.
    for epoch in [2, 3] {
        let before = marker(&data);
        connection_changed(&mut data, ConnectionState::Dropped);
        let dropped = marker(&data);
        assert!(dropped != before, "a drop retires even a waiting opening");
        connection_changed(&mut data, ConnectionState::Dropped);
        assert!(marker(&data) == dropped, "a repeated drop is not a loss");
        connection_changed(&mut data, ConnectionState::Restored { epoch });
        assert!(marker(&data) == dropped, "the return is not another loss");
    }

    let before = marker(&data);
    connection_changed(&mut data, ConnectionState::Restored { epoch: 3 });
    assert!(marker(&data) == before, "the epoch stayed the same");
    connection_changed(&mut data, ConnectionState::Restored { epoch: 4 });
    assert!(
        marker(&data) != before,
        "a replacement retires without a drop"
    );
    assert_eq!(Shown::version(&data.approvals), version);
}

#[test]
fn losing_the_link_keeps_names_but_not_routing_identity() {
    let mut data = Data::new(Link::Connecting);
    let names = |id: &str| {
        let catalog = serde_json::from_value(serde_json::json!({
            "generation": 1,
            "modules": [{
                "module_id":id, "nonce_verified":true, "ready":true,
                "display_name":"AI Model Routing", "roles":[], "control_ops":[],
                "capabilities":{"provides":["routing/v1"],"requires":[],"must_never_reach":[]}
            }]
        }))
        .unwrap();
        ModuleNames::from_catalog(&catalog)
    };
    data.apply_module_names(names("one"));
    assert_eq!(data.module_names.routing(), Some("one"));
    connection_changed(&mut data, ConnectionState::Dropped);
    assert_eq!(data.module_names.name("one"), "AI Model Routing");
    assert_eq!(data.module_names.routing(), None);
    connection_changed(&mut data, ConnectionState::Restored { epoch: 2 });
    let before = Shown::version(&data.module_names);
    data.restored_catalog(1, names("one"), true);
    assert_eq!(Shown::version(&data.module_names), before);
    assert_eq!(data.module_names.routing(), None);
    assert_eq!(*data.app_confirm_advertised, None);
    data.restored_catalog(2, names("two"), false);
    assert_eq!(data.module_names.routing(), Some("two"));
    assert_eq!(*data.app_confirm_advertised, Some(false));
    let after = Shown::version(&data.module_names);
    assert_ne!(before, after);
    data.restored_catalog(2, names("two"), false);
    assert_eq!(Shown::version(&data.module_names), after);
}

#[test]
fn link_arrivals_write_only_the_link_or_trying_flag_that_changed() {
    let mut data = Data::new(Link::Connecting);
    let refused = || Link::Unavailable("CortexKit is not running.".into());
    let version = |data: &Data| {
        (
            Shown::version(&data.link),
            Shown::version(&data.trying_link),
        )
    };
    let before = version(&data);
    data.apply_link_answer(refused());
    let refused_version = version(&data);
    assert_ne!(before.0, refused_version.0);
    assert_eq!(before.1, refused_version.1);
    data.apply_link_answer(refused());
    assert_eq!(version(&data), refused_version);

    data.set_trying_link(true);
    let trying = version(&data);
    assert_eq!(trying.0, refused_version.0);
    assert_ne!(trying.1, refused_version.1);
    data.set_trying_link(true);
    assert_eq!(version(&data), trying);
    data.apply_link_answer(refused());
    assert_eq!(version(&data).0, trying.0, "same refusal");
    assert_ne!(version(&data).1, trying.1, "stop showing the pending retry");

    let ready = Link::Connected {
        modules: 5,
        ready: 4,
    };
    data.apply_link_answer(ready.clone());
    assert_ne!(version(&data).0, trying.0);
    let recovered = version(&data);
    data.apply_link_answer(ready);
    assert_eq!(version(&data), recovered);
}
