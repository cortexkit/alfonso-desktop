use super::*;
use crate::wire::projects::{CountUnavailable, PackChangePreview};

const SOFTWARE: DomainWords<'static> = Some(Some("Software engineering"));

fn house() -> Pack {
    Pack {
        name: "@acme/memory-house".into(),
        version: "2.0.1".into(),
    }
}

fn read(state: PackState, pack: Option<Pack>) -> PackRead {
    PackRead {
        project_id: "mc".into(),
        state,
        pack,
        local: None,
        status: None,
    }
}

fn swe(selected_by: SelectedBy) -> Fallback {
    Fallback::Chosen {
        name: "@cortexkit/memory-swe".into(),
        version: "1.0.0".into(),
        selected_by,
    }
}

fn preview(
    target: Option<Pack>,
    affected: Option<u64>,
    default: Option<Fallback>,
) -> Option<PackChangePreview> {
    Some(PackChangePreview {
        project_id: "mc".into(),
        current_pack: Some(house()),
        target_pack: target,
        count_unavailable: affected.is_none().then(|| CountUnavailable {
            reason: "timeout".into(),
        }),
        affected,
        default,
    })
}

#[test]
fn pack_offer_is_the_default_only_for_a_pack_of_its_own() {
    let own = read(PackState::Set, Some(house()));
    let on_default = read(PackState::Unset, None);
    assert_eq!(pack_offer(&own, None), Some(Offer::Default));
    assert_eq!(
        pack_offer(&own, Some(&house())),
        Some(Offer::Default),
        "a pack of its own is left for the default, never swapped for another"
    );
    assert_eq!(
        pack_offer(&on_default, None),
        None,
        "a project already on its domain's default has no button"
    );
    assert_eq!(
        pack_offer(&on_default, Some(&house())),
        Some(Offer::Back(house()))
    );
    assert_eq!(pack_offer(&read(PackState::Unknown, None), None), None);
    assert_eq!(pack_offer(&read(PackState::Set, None), None), None);
    assert_eq!(Offer::Default.button(), "Use the default…");
    assert_eq!(Offer::Back(house()).button(), "Back to @acme/memory-house…");
}

#[test]
fn pack_row_says_where_the_pack_comes_from() {
    let words = |read: &PackRead, default: Option<&Option<Fallback>>, domain| {
        pack_row(read, default, domain).map(|row| (row.title, row.sub))
    };
    let pair = |title: &str, sub: &str| Some((title.to_owned(), sub.to_owned()));
    assert_eq!(
        words(&read(PackState::Set, Some(house())), None, SOFTWARE),
        pair("@acme/memory-house", "Version 2.0.1")
    );
    let unset = read(PackState::Unset, None);
    assert_eq!(
        words(&unset, None, SOFTWARE),
        None,
        "the row waits for the read of the default"
    );
    let domain = Some(swe(SelectedBy::DomainDefault));
    assert_eq!(
        words(&unset, Some(&domain), SOFTWARE),
        pair(
            "@cortexkit/memory-swe",
            "Version 1.0.0 · the default for Software engineering"
        )
    );
    assert_eq!(
        words(&unset, Some(&domain), None),
        pair(
            "@cortexkit/memory-swe",
            "Version 1.0.0 · the default for its domain"
        )
    );
    assert_eq!(
        words(
            &unset,
            Some(&Some(swe(SelectedBy::BundledDefault))),
            Some(None)
        ),
        pair(
            "@cortexkit/memory-swe",
            "Version 1.0.0 · the default for projects with no domain"
        )
    );
    assert_eq!(
        words(&unset, Some(&None), SOFTWARE),
        pair(
            "The default for Software engineering",
            "Which pack that is can’t be read right now."
        )
    );
    assert_eq!(
        words(&unset, Some(&Some(Fallback::Unresolved)), SOFTWARE),
        pair("None", "Software engineering has no default pack to use.")
    );
    assert_eq!(
        words(
            &unset,
            Some(&Some(Fallback::Conflict { candidates: vec![] })),
            None
        ),
        pair(
            "None",
            "This project’s domain has more than one default pack."
        )
    );
}

#[test]
fn pack_question_has_its_title_and_words() {
    let ask = |offer: &Offer, answer: Option<&Option<PackChangePreview>>| {
        let q = question(offer, answer, SOFTWARE, Aim::Preview);
        (q.title, q.says, q.action, q.close)
    };
    let default = Some(swe(SelectedBy::DomainDefault));
    let title = "Use @cortexkit/memory-swe 1.0.0, the default for Software engineering?";
    assert_eq!(
        ask(&Offer::Default, Some(&preview(None, Some(214), default.clone()))),
        (
            title.into(),
            Some("214 of this project’s memories are in categories that pack doesn’t have. They are kept and Fonsos still see them. The nightly upkeep stops maintaining them.".into()),
            Some("Use the default".into()),
            "Cancel"
        )
    );
    assert_eq!(
        ask(
            &Offer::Default,
            Some(&preview(None, Some(0), default.clone()))
        )
        .1,
        Some(
            "Every memory of this project is in a category that pack has. Nothing is left behind."
                .into()
        )
    );
    assert_eq!(
        ask(&Offer::Default, Some(&preview(None, Some(1), default.clone()))).1,
        Some("1 of this project’s memories is in a category that pack doesn’t have. It is kept and Fonsos still see it. The nightly upkeep stops maintaining it.".into())
    );
    // Entorhinal leaves the fallback out whenever Magic Context didn't count,
    // so the clear isn't offered blind.
    assert_eq!(
        ask(&Offer::Default, Some(&preview(None, None, None))),
        (
            "The pack this project would use can’t be read right now.".into(),
            Some("Without knowing it, the app can’t tell whether the project would keep a usable pack, so the pack isn’t changed here.".into()),
            None,
            "Close"
        )
    );
    let no_pack = "Without a pack, this project’s memories stay stored and shown, none is maintained, and Fonsos can’t save a new project memory. So the pack isn’t changed here.";
    assert_eq!(
        ask(
            &Offer::Default,
            Some(&preview(None, Some(3), Some(Fallback::Unresolved)))
        ),
        (
            "Software engineering has no default pack to use.".into(),
            Some(no_pack.into()),
            None,
            "Close"
        )
    );
    assert_eq!(
        ask(
            &Offer::Default,
            Some(&preview(
                None,
                Some(3),
                Some(Fallback::Conflict {
                    candidates: vec!["@a/one".into(), "@b/two".into()]
                })
            ))
        ),
        (
            "Software engineering has more than one default pack.".into(),
            Some(no_pack.into()),
            None,
            "Close"
        )
    );
    assert_eq!(
        ask(&Offer::Default, None),
        (
            "Reading what this change would do…".into(),
            None,
            None,
            "Cancel"
        )
    );
    let unread = (
        "What this change would do can’t be read right now.".to_owned(),
        None,
        None,
        "Close",
    );
    assert_eq!(ask(&Offer::Default, Some(&None)), unread);
    let back = Offer::Back(house());
    assert_eq!(
        ask(&back, Some(&preview(Some(house()), None, None))),
        (
            "Use @acme/memory-house 2.0.1 again?".into(),
            Some("The number of memories this leaves behind can’t be read right now. Memories in categories that pack doesn’t have are kept, and the nightly upkeep stops maintaining them.".into()),
            Some("Use @acme/memory-house".into()),
            "Cancel"
        )
    );
    let other = Pack {
        version: "3.0.0".into(),
        ..house()
    };
    assert_eq!(
        ask(&back, Some(&preview(Some(other), Some(2), None))),
        unread,
        "a count for another pack answers a different question"
    );
}

/// A question about a pack picked in the picker offers its change only
/// while the pack still qualifies and the preview answers for that pack: a
/// default Entorhinal resolves to another pack, a count for another target
/// or a pick that no longer qualifies closes the question unanswered.
#[test]
fn a_picked_pack_is_asked_about_only_while_it_still_stands() {
    let unread = "What this change would do can’t be read right now.";
    let swe = Pack {
        name: "@cortexkit/memory-swe".into(),
        version: "1.0.0".into(),
    };
    let default = Some(self::swe(SelectedBy::DomainDefault));
    let counted = preview(None, Some(4), default.clone());
    let to_default = |aim| question(&Offer::Default, Some(&counted), SOFTWARE, aim);
    // The picked default, still the fleet's pin, matches the preview.
    let asked = to_default(Aim::Pack(&swe));
    assert_eq!(asked.action.as_deref(), Some("Use the default"));
    assert_eq!(
        asked.title,
        "Use @cortexkit/memory-swe 1.0.0, the default for Software engineering?"
    );
    // The preview names another pack as the default than the one picked.
    let to_house = to_default(Aim::Pack(&house()));
    assert_eq!((to_house.title.as_str(), to_house.action), (unread, None));
    // The pick no longer qualifies: nothing is offered, even with a count
    // or while the count is still out.
    for answer in [Some(&counted), None] {
        let gone = question(&Offer::Default, answer, SOFTWARE, Aim::Gone);
        assert_eq!((gone.title.as_str(), gone.action), (unread, None));
    }
    let pick = Offer::Pick(house());
    let for_house = preview(Some(house()), Some(2), None);
    assert_eq!(
        question(&pick, Some(&for_house), SOFTWARE, Aim::Pack(&house()))
            .action
            .as_deref(),
        Some("Use @acme/memory-house")
    );
    for aim in [Aim::Pack(&swe), Aim::Gone] {
        let q = question(&pick, Some(&for_house), SOFTWARE, aim);
        assert_eq!((q.title.as_str(), q.action), (unread, None), "{aim:?}");
    }
}
