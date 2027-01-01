use super::*;
use std::time::{Duration, Instant};

#[test]
fn standing_permissions_stay_in_place_until_a_new_inventory_answers() {
    standing_permissions_reread(false, 1.);
}

#[test]
fn standing_permissions_dim_until_the_requested_inventory_answers() {
    standing_permissions_reread(true, 0.55);
}

fn standing_permissions_reread(requested: bool, opacity: f32) {
    let mut rt = with_revoke();
    let geometry = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.visible[2] > 0. && e.visible[3] > 0.)
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("permission-"))
            })
            .map(|e| (e.path, e.rect))
            .collect::<Vec<_>>()
    };
    let row = "permission-2-0";
    let rect = rect_of(&rt, row).expect("first standing permission");
    let before = geometry(&rt);
    let mut wanted = None;
    rt.update(|s, _| {
        if requested {
            s.data.retry_permissions_here();
        }
        let shown = crate::source::permission_reads::in_sight(s);
        let now = Instant::now() + alfonso_core::wire::permissions::REREAD;
        wanted = Some(s.data.begin_permission_read_at(shown, now).unwrap().0);
    });
    for _ in 0..66 {
        rt.update(|s, _| crate::test_support::gate_later(s, 1. / 60.));
        rt.frame(1. / 60.);
    }
    assert_eq!(geometry(&rt), before);
    assert_eq!(rect_of(&rt, row), Some(rect));
    let drawn = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(row))
        .unwrap();
    assert_eq!(drawn.opacity, opacity);
    rt.update(|s, _| {
        s.data.permission_read_landed(
            wanted.unwrap(),
            inventory(&json!({"version":"empty","modules":[]})),
        );
    });
    until_text(&mut rt, "No standing permissions");
    assert!(rect_of(&rt, row).is_none());
}

#[test]
fn permissions_window_rereads_only_in_sight_and_stops_saying_starting_on_unchanged() {
    let mut rt = window_of((900., 700.));
    let start = Instant::now();
    let partial = json!({"version":"v", "modules":[], "catalog_incomplete":true});
    let shown = crate::source::permission_reads::in_sight;
    let line = "studio is still starting, so some of its permissions may be missing here.";
    rt.update(|s, _| {
        crate::pane_outside(s, Component::Permissions);
        s.model.source = Source::Live;
        *s.data.this_computer = Some("studio".into());
        let (ticket, _) = s.data.begin_permission_read_at(shown(s), start).unwrap();
        s.data
            .permission_read_landed_at(ticket, inventory(&partial), start);
    });
    until_text(&mut rt, line);
    assert!(top_of(&rt, "No standing permissions").is_none());
    assert!(top_of(&rt, "0").is_none(), "the catalog has no total yet");

    let at = |seconds| start + Duration::from_secs(seconds);
    rt.update(|s, tx| {
        let mut query = rune::TextEdit::default();
        query.text = "nothing like this".into();
        s.windows
            .get_mut(tx.window_key())
            .panes
            .permissions
            .queries
            .insert(2, query);
        // A list owed for another reason doesn't shift the five-second wake.
        s.data.force_permission_read(false);
        let (ticket, _) = s.data.begin_permission_read_at(shown(s), at(2)).unwrap();
        s.data
            .permission_read_landed_at(ticket, inventory(&partial), at(2));
    });
    until_text(&mut rt, line);
    assert!(top_of(&rt, rules::NOTHING_FOUND).is_none());

    for (before, due) in [(4, 5), (14, 15), (34, 35), (74, 75), (134, 135), (194, 195)] {
        rt.update(|s, _| {
            assert!(
                s.data
                    .begin_permission_read_at(shown(s), at(before))
                    .is_none()
            );
            crate::pane_outside(s, Component::FlowDetails);
        });
        rt.frame(0.);
        rt.update(|s, _| {
            assert!(!shown(s));
            assert!(s.data.begin_permission_read_at(shown(s), at(due)).is_none());
            crate::pane_outside(s, Component::Permissions);
        });
        rt.frame(0.);
        rt.update(|s, _| {
            let (ticket, call) = s.data.begin_permission_read_at(shown(s), at(due)).unwrap();
            assert_eq!(call.since.as_deref(), Some("v"));
            let mut same = json!({"version":"v", "unchanged":true});
            if due != 195 {
                same["catalog_incomplete"] = json!(true);
            }
            s.data
                .permission_read_landed_at(ticket, inventory(&same), at(due));
        });
    }
    until_text(&mut rt, rules::NOTHING_FOUND);
    assert!(top_of(&rt, line).is_none());
    assert!(top_of(&rt, "0").is_some(), "a complete list has a count");
}

fn until_text(rt: &mut Runtime<App>, text: &str) {
    for _ in 0..10 {
        rt.frame(0.);
        if top_of(rt, text).is_some() {
            return;
        }
    }
    panic!("the window did not draw {text:?}");
}
