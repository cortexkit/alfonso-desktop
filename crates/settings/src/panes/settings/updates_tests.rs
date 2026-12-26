use super::*;

fn pending(id: &str, name: &str, from: &str, to: &str, finish: Finish) -> Pending {
    Pending {
        id: id.into(),
        name: name.into(),
        from: Some(from.into()),
        to: to.into(),
        finish,
        notes: Some(
            Notes::from_url("https://github.com/cortexkit/example/releases/tag/example-1").unwrap(),
        ),
    }
}

/// What a check found: only updates to install.
fn only_pending(pending: Vec<Pending>) -> Computer {
    Computer {
        pending,
        ..Computer::default()
    }
}

/// What a check found: only an update waiting for a restart.
fn only_restart(ready: Ready) -> Computer {
    Computer {
        restart: Some(ready),
        ..Computer::default()
    }
}

fn skipped(name: &str, reason: &str) -> Skipped {
    Skipped {
        name: name.into(),
        reason: reason.into(),
    }
}

fn persona() -> PackageUpdate {
    PackageUpdate {
        name: "CTO persona".into(),
        package: "@cortexkit/persona-cto".into(),
        from: "1.0.0".into(),
        to: "1.0.1".into(),
    }
}

fn updates(computer: Section<Computer>, catalog: Section<Vec<PackageUpdate>>) -> Updates {
    Updates {
        checked_at: None,
        computer,
        catalog,
    }
}

#[test]
fn pending_updates_list_each_with_its_versions_and_one_update_button() {
    let facts = updates(
        Section::Known(only_pending(vec![
            pending(
                "alfonso-desktop",
                "Alfonso",
                "0.1.0",
                "0.1.1",
                Finish::RestartAlfonso,
            ),
            pending(
                "voice-media",
                "Voice & Media",
                "1.2.0",
                "1.2.1",
                Finish::ModuleRestarts,
            ),
        ])),
        Section::Known(vec![persona()]),
    );
    let computer = facts.computer();
    assert_eq!(computer.heading, "This computer");
    assert_eq!(computer.caption, None);
    let words: Vec<_> = computer
        .rows
        .iter()
        .map(|row| (row.title.as_deref().unwrap(), row.detail.as_str()))
        .collect();
    assert_eq!(
        words,
        [
            (
                "Alfonso",
                "0.1.0 \u{2192} 0.1.1  \u{b7}  Restart Alfonso to finish the update."
            ),
            (
                "Voice & Media",
                "1.2.0 \u{2192} 1.2.1  \u{b7}  This module will restart."
            ),
        ]
    );
    assert_eq!(
        computer.rows[1].action,
        Some((
            "Release notes",
            Action::ReleaseNotes {
                id: "voice-media".into(),
                from: Some("1.2.0".into()),
                to: "1.2.1".into(),
                notes: Notes::from_url(
                    "https://github.com/cortexkit/example/releases/tag/example-1"
                )
                .unwrap(),
            }
        ))
    );
    assert_eq!(
        computer.foot,
        Some(("Update this computer\u{2026}", Action::UpdateThisComputer))
    );
    let catalog = facts.catalog();
    assert_eq!(catalog.caption, Some(CATALOG_CAPTION));
    assert_eq!(
        catalog.rows,
        [Row {
            title: Some("CTO persona".into()),
            detail: "1.0.0 \u{2192} 1.0.1  \u{b7}  @cortexkit/persona-cto".into(),
            action: Some((
                "Review update\u{2026}",
                Action::ReviewUpdate {
                    package: "@cortexkit/persona-cto".into(),
                    from: "1.0.0".into(),
                    to: "1.0.1".into(),
                }
            )),
        }]
    );
    assert!(facts.title_entry());
}

#[test]
fn an_update_waiting_for_a_restart_offers_only_the_restart() {
    let facts = updates(
        Section::Known(only_restart(Ready {
            name: "Alfonso".into(),
            version: "0.1.1".into(),
        })),
        Section::Known(Vec::new()),
    );
    let computer = facts.computer();
    assert_eq!(
        computer.rows,
        [Row {
            title: Some("Alfonso 0.1.1 is ready".into()),
            detail: "Restart now or finish the update the next time you open Alfonso.".into(),
            action: Some(("Restart Alfonso\u{2026}", Action::RestartAlfonso)),
        }]
    );
    assert_eq!(computer.foot, None);
    assert!(facts.title_entry());
}

#[test]
fn up_to_date_sections_say_so_and_leave_the_title_bar_alone() {
    // Nothing waiting, nothing to install and nothing left out.
    let current = Computer::default();
    let facts = updates(Section::Known(current), Section::Known(Vec::new()));
    assert_eq!(
        facts.computer().rows,
        [Row {
            title: Some("Up to date".into()),
            detail: "Alfonso and the installed modules have no updates.".into(),
            action: None,
        }]
    );
    assert_eq!(facts.computer().foot, None);
    assert_eq!(facts.skipped(), None);
    let catalog = facts.catalog();
    assert_eq!(catalog.caption, None);
    assert_eq!(
        catalog.rows,
        [Row {
            title: Some("Up to date".into()),
            detail: "There are no updates for your installed packages.".into(),
            action: None,
        }]
    );
    assert!(!facts.title_entry());
}

/// A section that couldn't be read, or hasn't answered yet, never reads as
/// up to date, offers nothing to press, and leaves the other section as
/// its own facts say.
#[test]
fn an_unread_section_says_so_without_up_to_date_and_the_other_stands() {
    let facts = updates(Section::Unavailable, Section::Known(vec![persona()]));
    assert_eq!(
        facts.computer().rows,
        [Row {
            title: None,
            detail: "Update information is unavailable.".into(),
            action: None,
        }]
    );
    assert_eq!(facts.computer().foot, None);
    assert_eq!(facts.catalog().rows.len(), 1);
    assert_eq!(facts.catalog().caption, Some(CATALOG_CAPTION));
    // A catalog update alone still shows the title bar's entry.
    assert!(facts.title_entry());

    let facts = updates(Section::Checking, Section::Unavailable);
    assert_eq!(
        facts.computer().rows,
        [Row {
            title: None,
            detail: "Checking for updates\u{2026}".into(),
            action: None,
        }]
    );
    let catalog = facts.catalog();
    assert_eq!(catalog.caption, None);
    assert_eq!(catalog.rows[0].title, None);
    assert_eq!(catalog.rows[0].detail, UNAVAILABLE);
    assert!(!facts.title_entry());
    for shown in [facts.computer(), catalog] {
        assert!(
            shown
                .rows
                .iter()
                .all(|row| row.title.as_deref() != Some(UP_TO_DATE))
        );
    }
}

#[test]
fn the_checked_line_shows_only_a_known_time() {
    let now = 1_800_000_000_000;
    let mut facts = updates(
        Section::Known(Computer::default()),
        Section::Known(Vec::new()),
    );
    assert_eq!(facts.checked_line(now, Zone::Utc), None);
    facts.checked_at = Some(now - 20_000);
    assert_eq!(
        facts.checked_line(now, Zone::Utc).as_deref(),
        Some("Last checked just now")
    );
    facts.checked_at = Some(now - 3 * 60_000);
    assert_eq!(
        facts.checked_line(now, Zone::Utc).as_deref(),
        Some("Last checked 3 min ago")
    );
}

/// The rows of a section as (title, detail, the words on its button).
fn rows(shown: &Shown) -> Vec<(&str, &str, Option<&str>)> {
    shown
        .rows
        .iter()
        .map(|row| {
            (
                row.title.as_deref().unwrap_or_default(),
                row.detail.as_str(),
                row.action.as_ref().map(|(words, _)| *words),
            )
        })
        .collect()
}

/// An update waiting for a restart and updates to install show together:
/// the restart first, then the updates in the order given, with both the
/// restart button and Update this computer…; only an update with notes
/// offers Release notes, and each way of finishing has its own words.
#[test]
fn a_restart_and_updates_show_together_with_notes_only_where_there_are_notes() {
    let mut vault = pending(
        "vault",
        "Credential Vault",
        "1.0.0",
        "2.0.0",
        Finish::ServiceRestarts,
    );
    vault.notes = None;
    let facts = updates(
        Section::Known(Computer {
            failed: None,
            by_hand: false,
            restart: Some(Ready {
                name: "Alfonso".into(),
                version: "0.1.1".into(),
            }),
            pending: vec![
                pending(
                    "voice-media",
                    "Voice and Media",
                    "1.2.0",
                    "1.2.1",
                    Finish::ModuleRestarts,
                ),
                vault,
                pending(
                    "aft",
                    "Agent Foundational Toolkit",
                    "1.0.0",
                    "2.0.0",
                    Finish::Unknown,
                ),
            ],
            skipped: Vec::new(),
        }),
        Section::Known(Vec::new()),
    );
    let computer = facts.computer();
    assert_eq!(
        rows(&computer),
        [
            ("Alfonso 0.1.1 is ready", RESTART_LATER, Some(RESTART)),
            (
                "Voice and Media",
                "1.2.0 \u{2192} 1.2.1  \u{b7}  This module will restart.",
                Some(RELEASE_NOTES)
            ),
            (
                "Credential Vault",
                "1.0.0 \u{2192} 2.0.0  \u{b7}  The service will restart.",
                None
            ),
            // Nothing is said about restarting, and nothing trails the
            // versions; its release notes are offered all the same.
            (
                "Agent Foundational Toolkit",
                "1.0.0 \u{2192} 2.0.0",
                Some(RELEASE_NOTES)
            ),
        ]
    );
    assert_eq!(
        computer.rows[0].action.as_ref().unwrap().1,
        Action::RestartAlfonso
    );
    assert_eq!(
        computer.foot,
        Some((UPDATE_THIS_COMPUTER, Action::UpdateThisComputer))
    );
    assert_eq!(facts.skipped(), None);
    assert!(facts.title_entry());
}

/// Software the check left as it is has a section of its own under This
/// computer's updates, each with its reason and nothing to press. With
/// updates to install it reads as left out of them; with none, This
/// computer's card is empty rather than up to date, there is no Update this
/// computer…, and the title bar's entry stays away.
#[test]
fn skipped_software_shows_apart_without_actions_and_never_as_up_to_date() {
    let facts = updates(
        Section::Known(Computer {
            skipped: vec![
                skipped("Automations", "No release is available for this computer."),
                skipped(
                    "Model Catalog",
                    "CortexKit setup does not manage this copy.",
                ),
            ],
            ..Computer::default()
        }),
        Section::Known(Vec::new()),
    );
    let computer = facts.computer();
    assert_eq!(computer.heading, THIS_COMPUTER);
    assert!(computer.rows.is_empty(), "{:?}", computer.rows);
    assert_eq!(computer.foot, None);
    let skipped_only = facts.skipped().expect("a skipped section");
    assert_eq!(skipped_only.heading, "Skipped");
    assert_eq!(skipped_only.caption, None);
    assert_eq!(skipped_only.foot, None);
    assert_eq!(
        rows(&skipped_only),
        [
            (
                "Automations",
                "No release is available for this computer.",
                None
            ),
            (
                "Model Catalog",
                "CortexKit setup does not manage this copy.",
                None
            ),
        ]
    );
    assert!(!facts.title_entry(), "skipped software alone");
    // A catalog update still shows the entry, as it does on its own.
    let with_catalog = Updates {
        catalog: Section::Known(vec![persona()]),
        ..facts.clone()
    };
    assert!(with_catalog.title_entry());

    // With an update to install, the same program can be both installed
    // and partly left out, and shows in both places.
    let partial = updates(
        Section::Known(Computer {
            pending: vec![pending(
                "vault",
                "Credential Vault",
                "1.0.0",
                "2.0.0",
                Finish::ModuleRestarts,
            )],
            skipped: vec![
                skipped("Automations", "The installed version is unknown."),
                skipped(
                    "Credential Vault",
                    "Some parts will stay as they are because their versions are unknown.",
                ),
            ],
            ..Computer::default()
        }),
        Section::Known(Vec::new()),
    );
    let computer = partial.computer();
    assert_eq!(
        rows(&computer),
        [(
            "Credential Vault",
            "1.0.0 \u{2192} 2.0.0  \u{b7}  This module will restart.",
            Some(RELEASE_NOTES)
        )]
    );
    assert_eq!(
        computer.foot,
        Some((UPDATE_THIS_COMPUTER, Action::UpdateThisComputer))
    );
    let left_out = partial.skipped().unwrap();
    assert_eq!(left_out.heading, "Not included in this update");
    assert_eq!(
        rows(&left_out),
        [
            ("Automations", "The installed version is unknown.", None),
            (
                "Credential Vault",
                "Some parts will stay as they are because their versions are unknown.",
                None
            ),
        ]
    );
    assert!(partial.title_entry());

    // An update waiting for a restart is not one to install: the section
    // still reads as skipped, and offers only the restart.
    let staged = updates(
        Section::Known(Computer {
            restart: Some(Ready {
                name: "Alfonso".into(),
                version: "0.1.1".into(),
            }),
            skipped: vec![skipped("Automations", "The installed version is unknown.")],
            ..Computer::default()
        }),
        Section::Known(Vec::new()),
    );
    assert_eq!(staged.computer().rows.len(), 1);
    assert_eq!(staged.computer().foot, None);
    assert_eq!(staged.skipped().unwrap().heading, SKIPPED);
    assert!(staged.title_entry());
}

/// Nothing is listed as skipped while This computer's facts aren't known.
#[test]
fn unread_facts_list_nothing_as_skipped() {
    for section in [Section::Unavailable, Section::Checking] {
        let facts = updates(section, Section::Known(Vec::new()));
        assert_eq!(facts.skipped(), None);
        assert_eq!(facts.computer().rows.len(), 1);
        assert!(!facts.title_entry());
    }
}

/// A catalog check that couldn't reach every package lists the updates it
/// confirmed, each as a complete check would, and ends the card with one
/// line saying some packages couldn't be checked, with nothing to press.
/// It never reads as up to date. An update it confirmed shows the title
/// bar's entry like any other; with none, the line stands alone.
#[test]
fn an_incomplete_catalog_lists_what_it_confirmed_and_never_reads_as_up_to_date() {
    let facts = updates(
        Section::Known(Computer::default()),
        Section::Incomplete(vec![persona()]),
    );
    let catalog = facts.catalog();
    assert_eq!(catalog.heading, CATALOG);
    assert_eq!(catalog.caption, Some(CATALOG_CAPTION));
    assert_eq!(catalog.foot, None);
    assert_eq!(
        catalog.rows,
        [
            Row {
                title: Some("CTO persona".into()),
                detail: "1.0.0 \u{2192} 1.0.1  \u{b7}  @cortexkit/persona-cto".into(),
                action: Some((
                    REVIEW_UPDATE,
                    Action::ReviewUpdate {
                        package: "@cortexkit/persona-cto".into(),
                        from: "1.0.0".into(),
                        to: "1.0.1".into(),
                    }
                )),
            },
            Row {
                title: None,
                detail: "Some packages couldn\u{2019}t be checked.".into(),
                action: None,
            },
        ]
    );
    let complete = updates(
        Section::Known(Computer::default()),
        Section::Known(vec![persona()]),
    );
    assert_eq!(catalog.rows[0], complete.catalog().rows[0]);
    assert!(facts.title_entry());

    let facts = updates(
        Section::Known(Computer::default()),
        Section::Incomplete(Vec::new()),
    );
    let catalog = facts.catalog();
    assert_eq!(catalog.caption, None);
    assert_eq!(
        catalog.rows,
        [Row {
            title: None,
            detail: UNCHECKED.into(),
            action: None,
        }]
    );
    assert!(!facts.title_entry());
    // This computer still stands on its own facts.
    assert_eq!(facts.computer().rows[0].title.as_deref(), Some(UP_TO_DATE));
}

/// This computer's facts never come from an incomplete check. If they
/// did, the section would read as unavailable, never as up to date, with
/// nothing to press and no title bar entry.
#[test]
fn an_incomplete_computer_section_reads_as_unavailable() {
    let facts = updates(
        Section::Incomplete(only_pending(vec![pending(
            "voice-media",
            "Voice & Media",
            "1.2.0",
            "1.2.1",
            Finish::ModuleRestarts,
        )])),
        Section::Unavailable,
    );
    let computer = facts.computer();
    assert_eq!(
        computer.rows,
        [Row {
            title: None,
            detail: UNAVAILABLE.into(),
            action: None,
        }]
    );
    assert_eq!(computer.foot, None);
    assert_eq!(facts.skipped(), None);
    assert!(!facts.title_entry());
}

/// Two or more updates are offered together, in the page's order; one alone
/// is reviewed from its own row, and rows keep their own button.
#[test]
fn update_all_is_offered_for_two_or_more_packages() {
    let other = PackageUpdate {
        name: "Board tidy".into(),
        package: "@cortexkit/flow-board-tidy".into(),
        from: "9.0.2".into(),
        to: "9.0.3".into(),
    };
    let of = |section| updates(Section::Known(Computer::default()), section).catalog();
    for none in [
        Section::Unavailable,
        Section::Checking,
        Section::Known(Vec::new()),
        Section::Known(vec![persona()]),
        Section::Incomplete(vec![persona()]),
    ] {
        assert_eq!(of(none).all, None);
    }
    let both = vec![persona(), other];
    for section in [
        Section::Known(both.clone()),
        Section::Incomplete(both.clone()),
    ] {
        let shown = of(section);
        assert_eq!(
            shown.all,
            Some(("Update all\u{2026}", Action::UpdateAll(both.clone())))
        );
        assert!(shown.rows[..2].iter().all(|row| {
            row.action
                .as_ref()
                .is_some_and(|(words, _)| *words == REVIEW_UPDATE)
        }));
    }
}

/// A package without a title is named by its exact name, once.
#[test]
fn an_untitled_package_says_its_name_once() {
    let plain = PackageUpdate {
        name: "@cortexkit/flow-board-tidy".into(),
        package: "@cortexkit/flow-board-tidy".into(),
        from: "9.0.2".into(),
        to: "9.0.3".into(),
    };
    let shown = updates(
        Section::Known(Computer::default()),
        Section::Known(vec![plain]),
    )
    .catalog();
    assert_eq!(
        shown.rows[0].title.as_deref(),
        Some("@cortexkit/flow-board-tidy")
    );
    assert_eq!(shown.rows[0].detail, "9.0.2 \u{2192} 9.0.3");
}

/// A check that runs or fails leaves what the last one found, and the words
/// for a check stand only until the first answer.
#[test]
fn a_section_takes_only_what_is_new() {
    let known = Section::Known(1);
    let partial = Section::Incomplete(2);
    for mut held in [known.clone(), partial.clone()] {
        let before = held.clone();
        for now in [Section::Checking, Section::Unavailable, before.clone()] {
            assert!(!held.take(now));
            assert_eq!(held, before);
        }
    }
    let mut held = Section::Checking;
    assert!(held.take(Section::Unavailable));
    assert!(!held.take(Section::Checking), "words that come and go");
    assert_eq!(held, Section::Unavailable);
    assert!(held.take(known.clone()));
    assert!(held.take(partial.clone()));
    assert!(held.take(known.clone()));
    assert_eq!(held, known);
}
