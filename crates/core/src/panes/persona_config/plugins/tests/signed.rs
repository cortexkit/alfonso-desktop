//! A plugin switched on with a permission the person signed: what stays for
//! Try again after each answer, and what ends it.

use super::*;

const SIGNED: &str = "a-signed-permission";

fn row(switches: &Switches, list: &[Access]) -> PluginRow {
    let catalog = Catalog {
        packages: None,
        directory: &Directory::default(),
        connected: &[],
    };
    let shown = section(&read(list), &catalog, switches);
    let Body::Rows(rows) = shown.body else {
        panic!("the plugins' rows")
    };
    rows.into_iter().find(|row| row.package == DRIVE).unwrap()
}

/// Drive switched on, saved, and its signed permission on its way.
fn sending(list: &[Access]) -> (Switches, Switch) {
    let mut switches = Switches::new();
    assert!(switches.toggle(list, DRIVE));
    let [switch] = switches
        .changes(Some(list), Servers::NONE)
        .try_into()
        .unwrap();
    switches.start(std::slice::from_ref(&switch));
    (switches, switch.signed_with(SIGNED.into()))
}

fn shared(state: State) -> Vec<Access> {
    vec![Access {
        shared: true,
        state,
        ..off(DRIVE)
    }]
}

#[test]
fn only_a_permission_that_may_still_count_can_go_again() {
    let list = [off(DRIVE)];
    for (refusal, again) in [
        (Refusal::NotYet, true),
        (Refusal::Busy, true),
        (Refusal::Unknown("No answer came.".into()), true),
        (Refusal::Unreached("No connection.".into()), true),
        (Refusal::GrantChanged, false),
        (Refusal::NotInstalled, false),
        (Refusal::Other, false),
    ] {
        let (mut switches, switch) = sending(&list);
        switches.finish_after(&switch, Err(refusal.clone()), 4);
        let shown = row(&switches, &list);
        assert_eq!(shown.check, Check::Off, "{refusal:?}");
        assert!(shown.refused.is_some());
        assert_eq!(shown.again, again, "{refusal:?}");
        let kept = switches.kept(DRIVE).cloned();
        assert_eq!(kept, again.then(|| switch.clone()), "the very same one");
        if let Some(kept) = kept {
            assert_eq!(
                kept.request(AGENT).params()["container_b64url"],
                SIGNED,
                "no other permission is sent"
            );
            // On its way again, a second press has nothing to send.
            switches.start(std::slice::from_ref(&kept));
            assert!(switches.kept(DRIVE).is_none());
            assert_eq!(row(&switches, &list).check, Check::Off);
            switches.finish_after(&kept, Ok(State::Granted), 5);
            let shown = row(&switches, &list);
            assert_eq!((shown.check, shown.refused), (Check::On, None));
            assert!(!shown.again && switches.kept(DRIVE).is_none());
        }
    }
    // This computer's own check was asked for anything else, which has none
    // to keep.
    let (mut switches, _) = sending(&list);
    let unsigned = Switch {
        package: DRIVE.into(),
        on: true,
        server: ServerDigest::None,
        signed: None,
    };
    switches.finish_after(&unsigned, Err(Refusal::Busy), 4);
    assert!(!row(&switches, &list).again);
}

#[test]
fn a_lost_answer_is_settled_by_a_later_list_that_shows_the_shared_permission() {
    let list = [off(DRIVE)];
    let (mut switches, switch) = sending(&list);
    let lost = Refusal::Unknown("No answer came.".into());
    switches.finish_after(&switch, Err(lost), 4);
    assert!(!switches.counted(4, &shared(State::Granted)), "read before");
    assert!(!switches.counted(5, &shared(State::None)));
    let here = [Access {
        state: State::Granted,
        ..off(DRIVE)
    }];
    assert!(!switches.counted(5, &here), "only on this computer");
    assert!(row(&switches, &list).again);
    let counts = shared(State::Granted);
    assert!(switches.counted(5, &counts));
    let shown = row(&switches, &counts);
    assert_eq!((shown.check, shown.refused), (Check::On, None));
    assert!(!shown.again);
}

#[test]
fn a_save_that_doesnt_go_leaves_the_draft_and_the_signed_permission() {
    let list = [off(DRIVE)];
    let (mut switches, switch) = sending(&list);
    let unsigned = Switch {
        signed: None,
        ..switch.clone()
    };
    assert!(switches.sending() && switches.wait_only_for(std::slice::from_ref(&unsigned)));
    switches.take_back(std::slice::from_ref(&unsigned));
    assert!(!switches.sending());
    assert_eq!(switches.changes(Some(&list), Servers::NONE), [unsigned]);

    // A permission that can go again stays behind what is switched after it.
    switches.start(std::slice::from_ref(&switch));
    switches.finish_after(&switch, Err(Refusal::NotYet), 4);
    assert!(switches.toggle(&list, DRIVE));
    let shown = row(&switches, &list);
    assert!(shown.changed && shown.refused.is_none() && !shown.again);
    switches.discard();
    let shown = row(&switches, &list);
    assert!(!shown.changed && shown.again);
}
