use super::*;
use crate::screen_tests::{click, go_in_history, rect_of, settle};
use alfonso_core::wire::computers::{Candidate, Candidates};
use rune::{Key, KeyEvent, Mods};

const LINK: &str = "details-approval-setup";

#[test]
fn the_setup_link_opens_only_the_named_computer_and_back_rechecks_the_pair() {
    for keyboard in [true, false] {
        let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(not_set_up()));
        w.rt.update(|s, _| {
            // Same display name: the link has to select by fingerprint.
            let devices = ["another-computer", WORKSHOP]
                .into_iter()
                .map(|id| Candidate {
                    fingerprint: id.into(),
                    name: "Workshop".into(),
                    platform: "linux".into(),
                    state: "paired".into(),
                    online: None,
                    last_seen_ms: None,
                })
                .collect();
            s.data.computers.apply_read(Ok((
                Candidates {
                    registry: "synced".into(),
                    automatic_shares: None,
                    devices,
                },
                Vec::new(),
            )));
        });
        settle(&mut w.rt, 3);
        assert!(drawn(&w.rt, "Set up approvals for Workshop"));
        let rect = rect_of(&w.rt, LINK).expect("missing setup link");
        assert!(!enabled(&w, Action::OpenMove, &Subject::default()));
        crate::gate::take_authorized();
        if keyboard {
            w.rt.update(|_, tx| tx.focus(details::RENAME, true));
            settle(&mut w.rt, 2);
            for key in [Key::Up, Key::Enter] {
                w.rt.key(KeyEvent {
                    key,
                    mods: Mods::default(),
                });
                settle(&mut w.rt, 3);
            }
        } else {
            click(&mut w.rt, rect);
        }
        w.until("the holder's approval row", |rt| {
            rt.elements().iter().any(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|k| k.ends_with("-approvals-workshop-fingerprint"))
            })
        });
        assert!(w.rt.state.windows.first().dialog.is_none());
        assert!(crate::gate::take_authorized().is_empty());
        w.rt.update(|s, _| s.data.approval_keys.scene(WORKSHOP, ready()));
        go_in_history(&mut w.rt, false);
        let which = window(&w, None);
        w.until("the same Fonso's details", |rt| {
            remote::review(&rt.state, which).is_some()
        });
        assert_eq!(review(&w, which).agent, w.agent);
        assert!(rect_of(&w.rt, LINK).is_none());
        w.until("the current holder's offers", |rt| offered(rt, 1));
        assert!(enabled(&w, Action::OpenMove, &Subject::default()));
        assert!(workshop.asked().iter().all(|request| !request.write));
        assert!(w.here.asked().iter().all(|request| !request.write));
    }
}

#[test]
fn checking_approval_status_does_not_offer_setup() {
    let (w, _) = on_workshop(Some(DETAILS_OFFERS), None);
    assert!(drawn(&w.rt, "Workshop"));
    assert!(rect_of(&w.rt, LINK).is_none());
    assert!(!drawn(&w.rt, "Set up approvals"));
}
