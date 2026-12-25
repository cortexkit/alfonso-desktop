mod account_lookup {
    use std::sync::Arc;

    use alfonso_core::wire::bindings::LinkAnswer;
    use alfonso_fed::RuntimeState;

    use super::super::account::{Account, Joined, SameLink};
    use crate::source::reach::fake::Recorder;

    /// An account link, told apart by its number.
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Fake(u32);

    impl SameLink for Fake {
        fn same(&self, other: &Self) -> bool {
            self == other
        }
    }

    const WORKSHOP: &str = "workshop-fingerprint";

    fn joined() -> Account<Fake> {
        let mut account = Account::<Fake>::default();
        account.set_state(
            Joined::Yes,
            vec![alfonso_fed::PairedComputer {
                fingerprint: WORKSHOP.into(),
                box_id: Some("0123456789abcdef0123456789abcdef".into()),
            }],
        );
        account
    }

    fn ready(answer: LinkAnswer) -> Option<Arc<dyn alfonso_core::wire::conn::PairedLink>> {
        match answer {
            LinkAnswer::Ready(link) => Some(link),
            LinkAnswer::NoLink | LinkAnswer::NotYet => None,
        }
    }

    #[test]
    fn a_joined_account_waits_for_a_link_then_gives_the_same_one_until_it_changes() {
        let mut account = joined();
        assert!(matches!(account.link_for(WORKSHOP), LinkAnswer::NotYet));
        assert_eq!(account.wanted(), [WORKSHOP]);
        assert!(matches!(account.link_for("unpaired"), LinkAnswer::NoLink));

        account.take_link(WORKSHOP.into(), Fake(1), |_| Recorder::new().link());
        let first = ready(account.link_for(WORKSHOP)).expect("a link");
        assert!(account.wanted().is_empty());
        // The same live link given again keeps the connection made from it.
        account.take_link(WORKSHOP.into(), Fake(1), |_| Recorder::new().link());
        let again = ready(account.link_for(WORKSHOP)).expect("a link");
        assert!(Arc::ptr_eq(&first, &again));
        // A different link replaces it.
        account.take_link(WORKSHOP.into(), Fake(2), |_| Recorder::new().link());
        let next = ready(account.link_for(WORKSHOP)).expect("a link");
        assert!(!Arc::ptr_eq(&first, &next));
    }

    #[test]
    fn an_account_starting_waits_and_one_not_joined_gives_none() {
        let mut account = joined();
        account.take_link(WORKSHOP.into(), Fake(1), |_| Recorder::new().link());
        let paired = account.paired.clone();
        account.set_state(Joined::of(&RuntimeState::Starting), paired.clone());
        assert!(matches!(account.link_for(WORKSHOP), LinkAnswer::NotYet));
        account.set_state(
            Joined::of(&RuntimeState::NotJoined { reason: None }),
            paired.clone(),
        );
        assert!(matches!(account.link_for(WORKSHOP), LinkAnswer::NoLink));
        // Joined again: the old link is gone, and a new one is waited for.
        account.set_state(Joined::Yes, paired);
        assert!(matches!(account.link_for(WORKSHOP), LinkAnswer::NotYet));
    }
}

/// The paired inventory as the Projects place reads it: every entry, with
/// none merged or left out.
mod inventory {
    use alfonso_fed::PairedComputer;

    use super::super::Links;
    use super::super::account::Joined;

    const BOX: &str = "0123456789abcdef0123456789abcdef";
    const OTHER: &str = "fedcba9876543210fedcba9876543210";

    fn entry(fingerprint: &str, box_id: Option<&str>) -> PairedComputer {
        PairedComputer {
            fingerprint: fingerprint.into(),
            box_id: box_id.map(Into::into),
        }
    }

    fn entries(links: &Links) -> Vec<(&str, Option<&str>)> {
        links
            .paired_entries()
            .into_iter()
            .map(|computer| (computer.fingerprint, computer.box_id))
            .collect()
    }

    #[test]
    fn every_paired_entry_is_kept_with_its_box_id_before_any_filter() {
        let mut links = Links::default();
        // Not joined, so no entry has a link: each is listed all the same.
        links.account.set_state(
            Joined::No,
            vec![
                entry("workshop", Some(BOX)),
                entry("shed", Some(BOX)),
                entry("loft", None),
                entry("workshop", Some(OTHER)),
            ],
        );
        assert_eq!(
            entries(&links),
            [
                ("workshop", Some(BOX)),
                ("shed", Some(BOX)),
                ("loft", None),
                ("workshop", Some(OTHER)),
            ]
        );
        // The fingerprints alone, as their callers read them, are as before.
        let mut fingerprints: Vec<_> = links.paired_computers().into_iter().collect();
        fingerprints.sort();
        assert_eq!(fingerprints, ["loft", "shed", "workshop"]);

        // A test's stand-in answers from its own entries the same way.
        links.stand_in_entries(&[("shed", Some(OTHER)), ("loft", None)], []);
        assert_eq!(entries(&links), [("shed", Some(OTHER)), ("loft", None)]);
        links.stand_in(&[("workshop", BOX)], []);
        assert_eq!(entries(&links), [("workshop", Some(BOX))]);
    }
}
