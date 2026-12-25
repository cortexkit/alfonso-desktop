//! A paired computer's session belongs to that computer for good. Once its
//! link goes, its row stays its own, out of date: selecting it names that
//! computer's chat, and nothing of it is asked of this computer, even
//! where this computer has a session with the same id and the same chat.

use alfonso_core::panes::quick_sessions::ScopeStatus;

use super::*;
use crate::source::quick_sessions::Standing;
use crate::source::quick_sessions::tests::HERE;

/// How a paired computer's link can go missing while it stays paired.
#[derive(Clone, Copy, Debug)]
enum Missing {
    /// The account is still making it.
    NotYet,
    /// The account has none to give.
    None,
}

#[test]
fn a_paired_session_never_resolves_to_this_computer_once_its_link_is_gone() {
    for missing in [Missing::NotYet, Missing::None] {
        let mut rig = Rig::with_service_sized((1280., 800.));
        // This computer and B each have a session "same", naming the same
        // chat on each.
        let here = session(&rig, (HERE, "Here"), "same", Some("Same here"), "/w/h", 2);
        rig.service().script.set_rows(vec![here]);
        offer(&mut rig);
        press_switch(&mut rig, SESSIONS);
        let b = rig.pair("fb", B);
        b.script.set_rows(vec![session(
            &rig,
            (B, "Workshop"),
            "same",
            Some("Same on B"),
            "/w/b",
            1,
        )]);
        rig.until("both rows", |rig| {
            drawn(rig) == [key_of(B, "same"), key_of(HERE, "same")]
        });
        click_row(&mut rig.rt, B, "same");
        assert_eq!(selection(&rig), Some(row_key_of(B, "same")));
        let here_sequence = rig.sequence(HERE);
        let here_sent = rig.service().script.sent();
        let received = rig.service().received().len();

        match missing {
            Missing::NotYet => rig.link("fb", None),
            Missing::None => rig.rt.update(|s, _| {
                s.data.links.stand_in_entries(&[("fb", Some(B))], []);
            }),
        }
        rig.until("B out of date", |rig| {
            rig.status(1, B) == Some(ScopeStatus::Stale)
        });
        // An editor asks for B's persona choices too.
        rig.want_personas(&[B], &[]);
        rig.settle();
        let case = format!("{missing:?}");
        assert_eq!(rig.record(B).last(), Some(&Standing::Unavailable), "{case}");
        assert_eq!(rig.sequence(B), None, "{case}: no link for B");
        assert_eq!(rig.sequence(HERE), here_sequence, "{case}");

        // This computer was asked nothing more of the list's, and nothing
        // that names B.
        assert_eq!(rig.service().script.sent(), here_sent, "{case}");
        let asked_since = rig.service().received().split_off(received);
        assert!(
            asked_since.iter().all(|asked| {
                let body = asked.body.to_string();
                !body.contains(B) && !body.contains("Same on B")
            }),
            "{case}: {asked_since:?}"
        );

        // B's row is still B's, and its chat is on B.
        assert_eq!(selection(&rig), Some(row_key_of(B, "same")), "{case}");
        assert_eq!(item_selected(&rig.rt), [key_of(B, "same")], "{case}");
        let engine = rig.host().engine();
        let scope = engine.chat_scope(&row_key_of(B, "same")).unwrap();
        assert_eq!(scope.owner.as_str(), B, "{case}");
        let mine = engine.chat_scope(&row_key_of(HERE, "same")).unwrap();
        assert_eq!(mine.owner.as_str(), HERE, "{case}");
        assert_eq!(
            (scope.runner, scope.harness, scope.session),
            (mine.runner, mine.harness, mine.session),
            "{case}: one chat name on two computers"
        );

        // Pressing it again, out of date, selects B's row, never this
        // computer's.
        click_row(&mut rig.rt, HERE, "same");
        click_row(&mut rig.rt, B, "same");
        assert_eq!(selection(&rig), Some(row_key_of(B, "same")), "{case}");
        assert_eq!(item_selected(&rig.rt), [key_of(B, "same")], "{case}");
        rig.settle();
        assert_eq!(rig.service().script.sent(), here_sent, "{case}");
    }
}
