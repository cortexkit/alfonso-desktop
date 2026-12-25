use serde_json::{Value, json};

use super::*;
use crate::wire::persona_authoring::private::list_reply;
use crate::wire::persona_authoring::{ExactVersion, PackageName};

/// The pinned `persona.list` sample of Agent Coordination's
/// persona-authoring-v1.1 set: three kept versions of two personas.
fn sample() -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/persona-authoring-v1.1/save-ops.json"
    ))
    .unwrap();
    samples["samples"]["list"]["reply"].clone()
}

fn read(reply: &Value) -> PersonaList {
    list_reply(Ok(&serde_json::to_vec(reply).unwrap())).unwrap()
}

/// The sample with `change` made to each row.
fn rows_with(change: impl Fn(&mut Value)) -> PersonaList {
    let mut reply = sample();
    for row in reply["result"]["personas"].as_array_mut().unwrap() {
        change(row);
    }
    read(&reply)
}

fn release(name: &str, version: &str) -> ForkedFrom {
    ForkedFrom {
        name: PackageName::parse(name).unwrap(),
        version: ExactVersion::parse(version).unwrap(),
    }
}

#[test]
fn the_pinned_list_says_each_version_builds_on_nothing_and_was_copied_from_nothing() {
    let list = read(&sample());
    assert_eq!(list.rows().len(), 3);
    assert!(list.is_complete());
    for row in list.rows() {
        assert_eq!(row.extends(), Some(None));
        assert_eq!(row.forked_from(), Some(None));
        assert_eq!(
            private_facts(row, row.version().to_string(), None, None),
            [
                Fact {
                    label: VERSION,
                    value: row.version().to_string()
                },
                Fact {
                    label: BASED_ON,
                    value: NONE.into()
                },
                Fact {
                    label: AVAILABLE_FOR,
                    value: HIRING_AND_QUICK_SESSIONS.into()
                },
                Fact {
                    label: COPIED_FROM,
                    value: NONE.into()
                },
            ]
        );
        assert_eq!(private_notes(row, None, true), [PUBLISH_ONLY_TO_SHARE]);
        assert!(private_notes(row, None, false).is_empty());
    }
}

/// A row that leaves the members out keeps its place; what it builds on and
/// where it came from are then unknown, never "None".
#[test]
fn a_row_without_its_base_or_origin_is_kept_with_both_unknown() {
    let list = rows_with(|row| {
        let row = row.as_object_mut().unwrap();
        row.remove("extends");
        row.remove("forked_from");
    });
    assert_eq!(list.rows().len(), 3);
    assert!(list.is_complete());
    let row = &list.rows()[0];
    assert_eq!(row.extends(), None);
    assert_eq!(row.forked_from(), None);
    let facts = private_facts(row, row.version().to_string(), None, None);
    assert_eq!(facts[1].value, UNKNOWN);
    assert_eq!(facts[2].value, UNKNOWN);
    assert_eq!(facts[3].value, UNKNOWN);
}

#[test]
fn a_copy_of_a_catalog_release_names_it_by_title_and_says_it_follows_no_updates() {
    let list = rows_with(|row| {
        row["extends"] = json!(FONSO_BASE_PACKAGE);
        row["forked_from"] = json!({"name": "@cortexkit/persona-code", "version": "2.0.0"});
    });
    let row = &list.rows()[0];
    assert_eq!(
        row.forked_from(),
        Some(Some(&release("@cortexkit/persona-code", "2.0.0")))
    );
    let facts = private_facts(row, row.version().to_string(), None, Some("Code"));
    assert_eq!(facts[1].value, "Fonso base \u{b7} @cortexkit/persona-base");
    assert_eq!(facts[2].value, HIRING_ONLY);
    assert_eq!(facts[3].value, "Code 2.0.0");
    assert_eq!(
        private_notes(row, Some("Code"), true),
        [
            "A private copy does not follow updates to Code.",
            PUBLISH_ONLY_TO_SHARE
        ]
    );
    // Without the release's title, its package name stands in.
    assert_eq!(
        private_facts(row, row.version().to_string(), None, None)[3].value,
        "@cortexkit/persona-code 2.0.0"
    );
}

/// Only shown, so a value that names nothing is unknown rather than a
/// reason to leave the row out of the list.
#[test]
fn an_unreadable_base_or_origin_is_unknown_and_the_row_stays() {
    for (extends, forked) in [
        (json!(7), json!("@cortexkit/persona-code")),
        (
            json!("Not A Package"),
            json!({"name": "@cortexkit/persona-code"}),
        ),
        (
            json!({}),
            json!({"name": "@cortexkit/persona-code", "version": "^2.0.0"}),
        ),
        (
            json!([]),
            json!({"name": "x", "version": "2.0.0", "more": true}),
        ),
    ] {
        let list = rows_with(|row| {
            row["extends"] = extends.clone();
            row["forked_from"] = forked.clone();
        });
        assert_eq!(list.rows().len(), 3, "{extends} {forked}");
        assert!(list.is_complete());
        assert_eq!(list.rows()[0].extends(), None, "{extends}");
        assert_eq!(list.rows()[0].forked_from(), None, "{forked}");
    }
}

#[test]
fn available_for_follows_the_base_only_where_the_base_settles_it() {
    let base = Base::Catalog(PackageName::parse(FONSO_BASE_PACKAGE).unwrap());
    let other = Base::Catalog(PackageName::parse("@example/persona-parent").unwrap());
    assert_eq!(available_for(Some(None)), HIRING_AND_QUICK_SESSIONS);
    assert_eq!(available_for(Some(Some(&base))), HIRING_ONLY);
    assert_eq!(available_for(Some(Some(&other))), UNKNOWN);
    assert_eq!(available_for(Some(Some(&Base::Builtin))), UNKNOWN);
    assert_eq!(available_for(None), UNKNOWN);
    assert_eq!(
        based_on(Some(Some(&other)), None),
        "@example/persona-parent"
    );
    assert_eq!(
        based_on(Some(Some(&other)), Some("Parent")),
        "Parent \u{b7} @example/persona-parent"
    );
    assert_eq!(based_on(Some(Some(&Base::Builtin)), None), FONSO_BASE);
}

#[test]
fn the_list_shows_each_private_personas_latest_version_under_all_and_personas() {
    let list = read(&sample());
    let titles = |chip, query| {
        shown_private(&list, chip, query)
            .into_iter()
            .map(|row| (row.slot().slug.as_str().to_owned(), row.version()))
            .collect::<Vec<_>>()
    };
    let latest = vec![("forked".to_owned(), 1), ("triage".to_owned(), 3)];
    assert_eq!(titles(Chip::All, ""), latest);
    assert_eq!(titles(Chip::Personas, "  "), latest);
    for chip in [
        Chip::Plugins,
        Chip::Skills,
        Chip::Flows,
        Chip::MemoryPacks,
        Chip::Abilities,
    ] {
        assert!(titles(chip, "").is_empty(), "{chip:?}");
    }
    assert_eq!(titles(Chip::Personas, "TRIAGE REQ").len(), 2);
    assert_eq!(titles(Chip::Personas, "persona-forked"), latest[..1]);
    assert!(titles(Chip::Personas, "reviewer").is_empty());
}

#[test]
fn a_computer_is_named_where_its_name_is_known() {
    assert_eq!(private_line(Some("Studio")), "Private \u{b7} Studio");
    assert_eq!(private_line(Some("  ")), "Private \u{b7} This computer");
    assert_eq!(private_on(Some("Studio")), "Private on Studio");
    assert_eq!(private_on(None), "Private on this computer");
    assert_eq!(
        kept_on("Reviewer", Some("Studio")),
        "Reviewer  \u{b7}  Private on Studio"
    );
    assert_eq!(delete_title("Reviewer"), "Delete Reviewer?");
}

#[test]
fn the_editor_is_titled_and_acts_by_where_it_starts() {
    let list = read(&sample());
    let slot = list.rows()[0].slot().clone();
    let cases = [
        (Start::New, "New persona", CREATE),
        (
            Start::ForkCatalog {
                release: release("@cortexkit/persona-code", "2.0.0"),
                title: "Code".into(),
            },
            "Fork Code",
            SAVE_COPY,
        ),
        (
            Start::ForkPrivate {
                slot: slot.clone(),
                title: "Reviewer".into(),
            },
            "Fork Reviewer",
            SAVE_COPY,
        ),
        (
            Start::Edit {
                slot,
                title: "Reviewer".into(),
            },
            "Edit Reviewer",
            REVIEW_CHANGES,
        ),
    ];
    for (start, title, action) in cases {
        assert_eq!(start.title(), title);
        assert_eq!(start.action(), action);
    }
    assert_eq!(Tab::Overview.step(-1), Tab::Overview);
    assert_eq!(Tab::Overview.step(2), Tab::Tools);
    assert_eq!(Tab::Flows.step(5), Tab::Options);
}

fn private(list: &PersonaList, at: usize) -> Subject {
    Subject::Private {
        slot: list.rows()[at].slot().clone(),
        title: list.rows()[at].title().into(),
    }
}

fn drawn(subject: Option<Subject>, generation: u64) -> Drawn {
    Drawn {
        computer: ComputerId::new("here"),
        generation,
        subject,
    }
}

#[test]
fn each_card_offers_its_own_buttons_and_opens_what_they_name() {
    let list = read(&sample());
    let card = drawn(Some(private(&list, 0)), 1);
    let slot = list.rows()[0].slot().clone();
    let title = list.rows()[0].title().to_owned();
    assert_eq!(
        presses(card.subject.as_ref()),
        [Press::Edit, Press::Fork, Press::Publish, Press::Delete]
    );
    assert_eq!(
        pressed(&card, Some(&card), Press::Edit),
        Some(Opens::Editor(Start::Edit {
            slot: slot.clone(),
            title: title.clone()
        }))
    );
    assert_eq!(
        pressed(&card, Some(&card), Press::Fork),
        Some(Opens::Editor(Start::ForkPrivate {
            slot: slot.clone(),
            title: title.clone()
        }))
    );
    assert_eq!(
        pressed(&card, Some(&card), Press::Publish),
        Some(Opens::Publish {
            slot: slot.clone(),
            title: title.clone()
        })
    );
    assert_eq!(
        pressed(&card, Some(&card), Press::Delete),
        Some(Opens::Delete { slot, title })
    );
    assert_eq!(pressed(&card, Some(&card), Press::New), None);

    let code = release("@cortexkit/persona-code", "2.0.0");
    let installed = drawn(
        Some(Subject::Installed {
            release: code.clone(),
            title: "Code".into(),
        }),
        1,
    );
    assert_eq!(presses(installed.subject.as_ref()), [Press::Fork]);
    assert_eq!(
        pressed(&installed, Some(&installed), Press::Fork),
        Some(Opens::Editor(Start::ForkCatalog {
            release: code,
            title: "Code".into()
        }))
    );
    for press in [Press::Edit, Press::Publish, Press::Delete, Press::New] {
        assert_eq!(pressed(&installed, Some(&installed), press), None);
    }

    let new = drawn(None, 1);
    assert_eq!(presses(None), [Press::New]);
    assert_eq!(
        pressed(&new, Some(&new), Press::New),
        Some(Opens::Editor(Start::New))
    );
}

/// A press that reaches a card drawn before the list or the connection
/// changed opens nothing, for every button.
#[test]
fn a_press_on_a_card_drawn_before_a_change_opens_nothing() {
    let list = read(&sample());
    let card = drawn(Some(private(&list, 0)), 1);
    let stale = [
        None,
        // Another persona in the card's place.
        Some(drawn(Some(private(&list, 2)), 1)),
        // The same persona over a newer connection.
        Some(drawn(Some(private(&list, 0)), 2)),
        // The same persona on another computer.
        Some(Drawn {
            computer: ComputerId::new("workshop"),
            ..card.clone()
        }),
    ];
    for now in &stale {
        for press in [Press::Edit, Press::Fork, Press::Publish, Press::Delete] {
            assert_eq!(
                pressed(&card, now.as_ref(), press),
                None,
                "{press:?} {now:?}"
            );
        }
    }
    let new = drawn(None, 1);
    assert_eq!(pressed(&new, Some(&drawn(None, 2)), Press::New), None);
}

// --- The Overview's draft ---------------------------------------------------------

mod overview {
    use super::*;
    use crate::panes::persona_editor::draft::*;
    use crate::wire::persona_authoring::Base;
    use crate::wire::persona_authoring::private::{Content, read_original_reply};

    fn code() -> Start {
        Start::ForkCatalog {
            release: release("@cortexkit/persona-code", "2.0.0"),
            title: "Code".into(),
        }
    }

    fn edit() -> Start {
        let list = read(&sample());
        Start::Edit {
            slot: list.rows()[0].slot().clone(),
            title: "Reviewer".into(),
        }
    }

    /// A new persona starts empty, on no base, for hiring and quick
    /// sessions, and every field can change.
    #[test]
    fn a_new_persona_starts_on_nothing_and_changes_everything() {
        let draft = Draft::new(&Start::New, SourceFacts::default());
        for field in Field::ALL {
            assert!(draft.editable(field), "{field:?}");
        }
        assert_eq!(draft.text(Field::Title), Some(""));
        assert_eq!(draft.text(Field::Name), Some(""));
        assert_eq!(draft.text(Field::Summary), Some(""));
        assert_eq!(draft.builds_on(), Some(None));
        assert_eq!(builds_on_words(draft.builds_on()), NONE);
        assert_eq!(
            availability(draft.builds_on()),
            Some(FOR_HIRING_AND_QUICK_SESSIONS)
        );
        assert_eq!(draft.note(), Some(START_WITH_INSTRUCTIONS));
        assert_eq!(draft.copied(), None);
        assert_eq!(draft.revision(), 0);
    }

    /// Building on Fonso base makes it for hiring only, and the foot says
    /// the base's instructions and tools come along.
    #[test]
    fn a_new_persona_on_alfonso_base_is_for_hiring_only() {
        let mut draft = Draft::new(&Start::New, SourceFacts::default());
        assert_eq!(draft.base_choices(), base_choices());
        assert!(draft.set_builds_on(Some(alfonso_base())));
        assert_eq!(
            draft.builds_on(),
            Some(Some(&Base::Catalog(
                PackageName::parse(FONSO_BASE_PACKAGE).unwrap()
            )))
        );
        assert_eq!(
            builds_on_words(draft.builds_on()),
            "Fonso base  \u{b7}  @cortexkit/persona-base"
        );
        assert_eq!(availability(draft.builds_on()), Some(FOR_HIRING_ONLY));
        assert_eq!(draft.note(), Some(INHERITED_ALONGSIDE));
        assert_eq!(draft.revision(), 1);
        // Picking it again changes nothing; another base isn't offered.
        assert!(!draft.set_builds_on(Some(alfonso_base())));
        assert!(!draft.set_builds_on(Some(Base::Builtin)));
        assert_eq!(draft.revision(), 1);
        assert!(draft.set_builds_on(None));
        assert_eq!(draft.note(), Some(START_WITH_INSTRUCTIONS));
    }

    /// Typing changes the draft and its revision once per real change.
    #[test]
    fn typing_moves_the_revision_only_when_the_text_changes() {
        let mut draft = Draft::new(&Start::New, SourceFacts::default());
        assert!(draft.set_text(Field::Title, "Reviewer"));
        assert!(!draft.set_text(Field::Title, "Reviewer"));
        assert!(draft.set_text(Field::Name, "reviewer"));
        assert!(draft.set_text(Field::Summary, "Checks changes."));
        assert!(!draft.set_text(Field::BuildsOn, "anything"));
        assert_eq!(draft.revision(), 3);
        assert_eq!(draft.text(Field::Title), Some("Reviewer"));
        assert_eq!(draft.text(Field::Summary), Some("Checks changes."));
        assert_eq!(
            draft.slug().map(|slug| slug.local_name()),
            Some("local:persona-reviewer".into())
        );
        assert!(draft.set_text(Field::Name, "Not a name"));
        assert_eq!(draft.slug(), None);
    }

    /// What the Catalog persona Code is made of, as a read gives it.
    fn code_content() -> Content {
        let reply = serde_json::to_vec(&json!({"result": {
            "body": {
                "capabilities": [], "extends": "@cortexkit/session-base", "flows": [],
                "options": [], "prompt": "PROMPT.md", "skills": [],
            },
            "extends": "@cortexkit/session-base",
            "message_tool_snapshot": {},
            "name": "@cortexkit/persona-code",
            "prompt": "Work with the files.",
            "requires": {"packages": {"@cortexkit/session-base": "1.0.0"}},
            "summary": "Works with files.",
            "title": "Code",
            "version": "2.0.0",
        }}))
        .unwrap();
        read_original_reply(
            &PackageName::parse("@cortexkit/persona-code").unwrap(),
            &ExactVersion::parse("2.0.0").unwrap(),
            Ok(&reply),
        )
        .unwrap()
    }

    /// Once its source was read, everything of a copy can change, and it
    /// says when its title and base are no longer the source's. A title typed
    /// before the read stays.
    #[test]
    fn a_copy_takes_its_source_once_and_then_every_field_can_change() {
        let mut draft = Draft::new(&code(), SourceFacts::default());
        assert!(draft.load_source(&code_content()));
        assert!(!draft.load_source(&code_content()), "taken once");
        assert_eq!(draft.revision(), 0, "loading isn't a change");
        assert_eq!(draft.text(Field::Summary), Some("Works with files."));
        assert_eq!(draft.retitled(), None);
        assert!(!draft.rebased());
        for field in Field::ALL {
            assert!(draft.editable(field), "{field:?}");
        }
        let own = Base::Catalog(PackageName::parse("@cortexkit/session-base").unwrap());
        assert_eq!(
            draft.base_choices(),
            [Some(own.clone()), None, Some(alfonso_base())]
        );
        assert!(draft.set_builds_on(None) && draft.rebased());
        assert!(draft.set_builds_on(Some(own)) && !draft.rebased());
        assert!(draft.set_text(Field::Summary, "Mine."));
        assert!(draft.set_text(Field::Title, "My code"));
        assert_eq!(draft.retitled(), Some("My code"));

        let mut typed = Draft::new(&code(), SourceFacts::default());
        typed.set_text(Field::Title, "My code");
        assert!(typed.load_source(&code_content()));
        assert_eq!(typed.text(Field::Title), Some("My code"));
    }

    /// A copy names its source and that it won't follow it, starts with the
    /// source's title, and changes only its title and name until its source
    /// was read.
    #[test]
    fn a_copy_records_its_source_and_changes_only_title_and_name_before_its_read() {
        let source = SourceFacts {
            summary: Some("Works with files in the project folder.".into()),
            builds_on: Some(None),
        };
        let mut draft = Draft::new(&code(), source);
        let copied = draft.copied().unwrap();
        assert_eq!(copied.words(), "@cortexkit/persona-code  \u{b7}  2.0.0");
        assert_eq!(
            copied.note(),
            "This is an independent copy. Updates to Code will not change it."
        );
        assert_eq!(draft.text(Field::Title), Some("Code"));
        assert_eq!(draft.text(Field::Name), Some(""));
        assert_eq!(
            draft.text(Field::Summary),
            Some("Works with files in the project folder.")
        );
        assert_eq!(draft.builds_on(), Some(None));
        assert_eq!(draft.note(), None);
        assert!(draft.editable(Field::Title) && draft.editable(Field::Name));
        assert!(!draft.editable(Field::Summary) && !draft.editable(Field::BuildsOn));
        assert!(draft.base_choices().is_empty());
        assert!(!draft.set_text(Field::Summary, "Something else"));
        assert!(!draft.set_builds_on(Some(alfonso_base())));
        assert!(draft.set_text(Field::Title, "Reviewer"));
        assert!(draft.set_text(Field::Name, "persona-reviewer"));
        assert_eq!(draft.revision(), 2);
    }

    /// What the app doesn't know of a copy's source is shown as not known,
    /// never as "None" or as an empty summary.
    #[test]
    fn a_copy_whose_source_is_not_known_shows_dashes() {
        let draft = Draft::new(&code(), SourceFacts::default());
        assert_eq!(draft.text(Field::Summary), None);
        assert_eq!(draft.builds_on(), None);
        assert_eq!(builds_on_words(draft.builds_on()), UNKNOWN);
        assert_eq!(availability(draft.builds_on()), None);

        let list = read(&sample());
        let private = Start::ForkPrivate {
            slot: list.rows()[0].slot().clone(),
            title: "Reviewer".into(),
        };
        let draft = Draft::new(&private, SourceFacts::default());
        assert_eq!(draft.copied().unwrap().words(), "Reviewer");
        assert_eq!(draft.text(Field::Title), Some("Reviewer"));
    }

    /// An edit shows nothing and changes nothing until the version it edits
    /// is read.
    #[test]
    fn an_edit_changes_nothing_before_its_read() {
        let mut draft = Draft::new(
            &edit(),
            SourceFacts {
                summary: Some("ignored".into()),
                builds_on: Some(None),
            },
        );
        for field in Field::ALL {
            assert!(!draft.editable(field), "{field:?}");
            assert!(!draft.set_text(field, "x"));
        }
        assert_eq!(draft.text(Field::Title), None);
        assert_eq!(draft.builds_on(), None);
        assert!(!draft.set_builds_on(None));
        assert_eq!(draft.note(), None);
        assert_eq!(draft.copied(), None);
        assert_eq!(draft.revision(), 0);
        assert_eq!(edit().action(), REVIEW_CHANGES);
    }

    #[test]
    fn other_bases_are_named_by_their_package() {
        let other = Base::Catalog(PackageName::parse("@cortexkit/persona-code").unwrap());
        assert_eq!(
            builds_on_words(Some(Some(&other))),
            "@cortexkit/persona-code"
        );
        assert_eq!(availability(Some(Some(&other))), None);
        assert_eq!(builds_on_words(Some(Some(&Base::Builtin))), FONSO_BASE);
        assert_eq!(availability(Some(Some(&Base::Builtin))), None);
    }
}

/// The tool groups, skills and flows of a draft: what each opening starts
/// with, and what adding, removing and changing a requirement or a
/// delivery do.
mod lists {
    use serde_json::Value;

    use super::super::lists::*;
    use super::super::{Start, Tab};
    use super::release;
    use crate::wire::persona_authoring::{Body, Delivery, Digest, Need, SlotReference, Slug};

    /// The body Agent Coordination's editor contract reads back after
    /// creating a persona (persona-authoring-v1.1 `editor-contract.json`):
    /// four tool groups, three skills and three flows, one of each
    /// requirement and delivery.
    fn contract_body() -> Body {
        let samples: Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/persona-authoring-v1.1/editor-contract.json"
        ))
        .unwrap();
        serde_json::from_value(samples["samples"]["create-read"]["reply"]["result"]["body"].clone())
            .unwrap()
    }

    fn edit() -> Start {
        Start::Edit {
            slot: SlotReference {
                slug: Slug::parse("editor-contract").unwrap(),
                digest: Digest::parse(&"a".repeat(64)).unwrap(),
            },
            title: "Triage".into(),
        }
    }

    fn loaded() -> Lists {
        let mut lists = Lists::new(&edit());
        assert!(lists.load(&contract_body()));
        lists
    }

    fn served(id: &str, title: &str) -> Served {
        Served {
            id: id.into(),
            title: title.into(),
            summary: Some(format!("What {title} does.")),
            github: None,
        }
    }

    fn offer() -> ServedLists {
        ServedLists {
            capabilities: vec![
                served("editor.direct/v1", "Held already"),
                served("review.files/v1", "Review files"),
                served("board/v1", "Board"),
            ],
            skills: vec![
                served("@example/skill-review", "Review changes"),
                served("github:owner/repo#skill", "From GitHub"),
            ],
            flows: vec![served("@example/flow-tidy", "Tidy the board")],
        }
    }

    fn needs(lists: &Lists, kind: Kind) -> Vec<(String, Need, Option<Delivery>)> {
        lists
            .rows(kind, &ServedLists::default())
            .unwrap()
            .into_iter()
            .map(|row| (row.id, row.need, row.delivery))
            .collect()
    }

    #[test]
    fn each_tab_of_lists_names_its_list() {
        assert_eq!(Kind::of(Tab::Tools), Some(Kind::Tools));
        assert_eq!(Kind::of(Tab::Skills), Some(Kind::Skills));
        assert_eq!(Kind::of(Tab::Flows), Some(Kind::Flows));
        assert_eq!(Kind::of(Tab::Overview), None);
        assert_eq!(Kind::Tools.add(), "Add tools\u{2026}");
        assert_eq!(Kind::Tools.notes(), &[TOOLS_NOTE, TOOLS_SEARCH_NOTE]);
        assert_eq!(Kind::Flows.notes(), &[FLOWS_NOTE]);
    }

    #[test]
    fn a_new_persona_starts_with_no_tools_skills_or_flows_and_may_add_them() {
        let lists = Lists::new(&Start::New);
        assert!(lists.known() && lists.editable());
        for kind in Kind::ALL {
            assert_eq!(lists.rows(kind, &ServedLists::default()), Some(Vec::new()));
        }
        assert_eq!(lists.capabilities(), Some(&[][..]));
    }

    #[test]
    fn a_copys_lists_can_change_once_its_source_is_read() {
        let start = Start::ForkCatalog {
            release: release("@cortexkit/persona-code", "2.0.0"),
            title: "Code".into(),
        };
        let mut lists = Lists::new(&start);
        assert!(!lists.known() && !lists.editable());
        assert_eq!(lists.rows(Kind::Tools, &offer()), None);
        assert!(lists.offered(Kind::Tools, &offer()).is_empty());
        assert!(!lists.add(Kind::Tools, &["board/v1".into()], &offer()));
        assert!(lists.load(&contract_body()));
        assert!(lists.editable());
        assert!(lists.remove(Kind::Tools, "editor.direct/v1"));
        assert_eq!(lists.revision(), 1);
    }

    #[test]
    fn an_edit_shows_its_lists_once_its_version_is_read_and_only_then() {
        let mut lists = Lists::new(&edit());
        assert!(!lists.known() && !lists.editable());
        assert_eq!(lists.rows(Kind::Skills, &ServedLists::default()), None);
        assert!(!lists.remove(Kind::Tools, "editor.direct/v1"));
        assert!(lists.load(&contract_body()));
        assert!(lists.editable());
        // The read is taken once: a later one would undo the person's changes.
        assert!(!lists.load(&Body {
            capabilities: Vec::new(),
            ..contract_body()
        }));
        assert_eq!(
            needs(&lists, Kind::Tools),
            [
                (
                    "editor.mandatory/v1".into(),
                    Need::Mandatory,
                    Some(Delivery::Direct)
                ),
                (
                    "editor.direct/v1".into(),
                    Need::Recommended,
                    Some(Delivery::Direct)
                ),
                (
                    "editor.pinned/v1".into(),
                    Need::Recommended,
                    Some(Delivery::Pinned)
                ),
                (
                    "editor.search/v1".into(),
                    Need::Optional,
                    Some(Delivery::Search)
                ),
            ]
        );
        assert_eq!(
            needs(&lists, Kind::Skills),
            [
                (
                    "@example/skill-mandatory".into(),
                    Need::Mandatory,
                    Some(Delivery::Pinned)
                ),
                (
                    "@example/skill-pinned".into(),
                    Need::Recommended,
                    Some(Delivery::Pinned)
                ),
                (
                    "@example/skill-search".into(),
                    Need::Optional,
                    Some(Delivery::Search)
                ),
            ]
        );
        assert_eq!(
            needs(&lists, Kind::Flows),
            [
                ("@example/flow-mandatory".into(), Need::Mandatory, None),
                ("@example/flow-recommended".into(), Need::Recommended, None),
                ("@example/flow-optional".into(), Need::Optional, None),
            ]
        );
        // Unchanged, the lists are the body's as it was read.
        let body = contract_body();
        assert_eq!(lists.capabilities(), Some(&body.capabilities[..]));
        assert_eq!(lists.skills(), Some(&body.skills[..]));
        assert_eq!(lists.flows(), Some(&body.flows[..]));
        assert_eq!(lists.revision(), 0);
    }

    #[test]
    fn a_row_takes_the_services_name_or_shows_what_the_persona_declares() {
        let lists = loaded();
        let names = ServedLists {
            capabilities: vec![served("editor.direct/v1", "Read files")],
            ..ServedLists::default()
        };
        let rows = lists.rows(Kind::Tools, &names).unwrap();
        assert_eq!(rows[1].title, "Read files");
        assert_eq!(rows[1].summary.as_deref(), Some("What Read files does."));
        assert_eq!(rows[0].title, "editor.mandatory/v1");
        assert_eq!(rows[0].summary, None);
    }

    #[test]
    fn a_mandatory_tool_group_is_in_the_tool_list_and_its_delivery_is_fixed() {
        let mut lists = loaded();
        let rows = lists.rows(Kind::Tools, &ServedLists::default()).unwrap();
        assert!(rows[0].delivery_fixed);
        assert!(!rows[1].delivery_fixed);
        assert!(!lists.set_delivery(Kind::Tools, "editor.mandatory/v1", Delivery::Pinned));

        // A mandatory entry names no delivery, so a pinned tool group made
        // mandatory and then optional again comes back in the tool list.
        assert!(lists.set_need(Kind::Tools, "editor.pinned/v1", Need::Mandatory));
        assert_eq!(
            needs(&lists, Kind::Tools)[2],
            (
                "editor.pinned/v1".into(),
                Need::Mandatory,
                Some(Delivery::Direct)
            )
        );
        assert!(lists.set_need(Kind::Tools, "editor.pinned/v1", Need::Optional));
        assert_eq!(
            needs(&lists, Kind::Tools)[2],
            (
                "editor.pinned/v1".into(),
                Need::Optional,
                Some(Delivery::Direct)
            )
        );
        assert!(lists.set_delivery(Kind::Tools, "editor.pinned/v1", Delivery::Search));
        assert_eq!(
            needs(&lists, Kind::Tools)[2],
            (
                "editor.pinned/v1".into(),
                Need::Optional,
                Some(Delivery::Search)
            )
        );
        assert_eq!(lists.revision(), 3);
        // The same choice again changes nothing.
        assert!(!lists.set_need(Kind::Tools, "editor.pinned/v1", Need::Optional));
        assert!(!lists.set_delivery(Kind::Tools, "editor.pinned/v1", Delivery::Search));
        assert!(!lists.set_need(Kind::Tools, "not.listed/v1", Need::Mandatory));
        assert_eq!(lists.revision(), 3);
    }

    #[test]
    fn a_skill_is_pinned_or_found_by_search_never_in_the_tool_list() {
        let mut lists = loaded();
        assert_eq!(
            Kind::Skills.deliveries(),
            &[Delivery::Pinned, Delivery::Search]
        );
        assert!(!lists.set_delivery(Kind::Skills, "@example/skill-pinned", Delivery::Direct));
        assert!(!lists.set_delivery(Kind::Skills, "@example/skill-mandatory", Delivery::Search));
        assert!(lists.set_delivery(Kind::Skills, "@example/skill-pinned", Delivery::Search));
        assert_eq!(
            needs(&lists, Kind::Skills)[1],
            (
                "@example/skill-pinned".into(),
                Need::Recommended,
                Some(Delivery::Search)
            )
        );
        assert!(lists.set_need(Kind::Skills, "@example/skill-search", Need::Mandatory));
        let rows = lists.rows(Kind::Skills, &ServedLists::default()).unwrap();
        assert_eq!(rows[2].delivery, Some(Delivery::Pinned));
        assert!(rows[2].delivery_fixed);
    }

    #[test]
    fn a_flow_names_no_delivery_and_a_mandatory_one_cant_be_turned_off() {
        let mut lists = loaded();
        assert!(Kind::Flows.deliveries().is_empty());
        assert!(!lists.set_delivery(Kind::Flows, "@example/flow-optional", Delivery::Direct));
        assert!(!can_turn_off(Need::Mandatory));
        assert!(can_turn_off(Need::Recommended) && can_turn_off(Need::Optional));
        assert!(starts_on(Need::Mandatory) && starts_on(Need::Recommended));
        assert!(!starts_on(Need::Optional));
        assert_eq!(
            need_spoken(Kind::Flows, Need::Mandatory),
            "Mandatory, a Fonso can\u{2019}t turn it off"
        );
        assert_eq!(
            need_spoken(Kind::Flows, Need::Optional),
            "Optional, starts off for a Fonso"
        );
        assert_eq!(need_spoken(Kind::Tools, Need::Optional), "Optional");
        assert!(lists.set_need(Kind::Flows, "@example/flow-optional", Need::Mandatory));
        assert_eq!(lists.flows().unwrap()[2].need, Need::Mandatory);
    }

    #[test]
    fn add_offers_only_what_the_draft_doesnt_list_and_could_declare() {
        let lists = loaded();
        let ids = |kind| -> Vec<String> {
            lists
                .offered(kind, &offer())
                .into_iter()
                .map(|served| served.id.clone())
                .collect()
        };
        assert_eq!(ids(Kind::Tools), ["review.files/v1", "board/v1"]);
        // A GitHub skill needs its commit and digest, which a name doesn't give.
        assert_eq!(ids(Kind::Skills), ["@example/skill-review"]);
        assert_eq!(ids(Kind::Flows), ["@example/flow-tidy"]);
    }

    #[test]
    fn what_is_added_starts_optional_so_a_fonso_has_it_off() {
        let mut lists = Lists::new(&Start::New);
        let chosen = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        assert!(lists.add(
            Kind::Tools,
            &chosen(&["board/v1", "review.files/v1"]),
            &offer()
        ));
        assert!(lists.add(Kind::Skills, &chosen(&["@example/skill-review"]), &offer()));
        assert!(lists.add(Kind::Flows, &chosen(&["@example/flow-tidy"]), &offer()));
        // In the offer's order, whatever order they were ticked in.
        assert_eq!(
            needs(&lists, Kind::Tools),
            [
                (
                    "review.files/v1".into(),
                    Need::Optional,
                    Some(Delivery::Direct)
                ),
                ("board/v1".into(), Need::Optional, Some(Delivery::Direct)),
            ]
        );
        assert_eq!(
            needs(&lists, Kind::Skills),
            [(
                "@example/skill-review".into(),
                Need::Optional,
                Some(Delivery::Pinned)
            )]
        );
        let flow = &lists.flows().unwrap()[0];
        assert_eq!(flow.need, Need::Optional);
        assert!(!starts_on(flow.need));
        assert_eq!(lists.revision(), 3);
    }

    /// Add selected re-checks the offer at the press: a tick drawn before
    /// the same entry was added another way, or one the service no longer
    /// offers, adds nothing.
    #[test]
    fn add_selected_with_a_stale_tick_adds_nothing() {
        let mut lists = Lists::new(&Start::New);
        let board = vec!["board/v1".to_owned()];
        assert!(lists.add(Kind::Tools, &board, &offer()));
        assert!(!lists.add(Kind::Tools, &board, &offer()));
        assert!(!lists.add(Kind::Tools, &["gone/v1".to_owned()], &offer()));
        assert!(!lists.add(
            Kind::Skills,
            &["github:owner/repo#skill".to_owned()],
            &offer()
        ));
        assert_eq!(lists.ids(Kind::Tools), ["board/v1"]);
        assert_eq!(lists.revision(), 1);
    }

    #[test]
    fn remove_takes_one_entry_out_of_the_draft() {
        let mut lists = loaded();
        assert!(lists.remove(Kind::Tools, "editor.direct/v1"));
        assert!(!lists.remove(Kind::Tools, "editor.direct/v1"));
        assert_eq!(
            lists.ids(Kind::Tools),
            [
                "editor.mandatory/v1",
                "editor.pinned/v1",
                "editor.search/v1"
            ]
        );
        assert!(lists.remove(Kind::Flows, "@example/flow-mandatory"));
        assert!(lists.remove(Kind::Skills, "@example/skill-search"));
        assert_eq!(lists.revision(), 3);
        // A persona can have no tools at all.
        for id in lists.ids(Kind::Tools) {
            assert!(lists.remove(Kind::Tools, &id));
        }
        assert_eq!(lists.rows(Kind::Tools, &offer()), Some(Vec::new()));
    }

    #[test]
    fn the_pickers_search_matches_every_word_in_any_case() {
        let offer = offer();
        let all: Vec<&Served> = offer.capabilities.iter().collect();
        let titles = |query| -> Vec<&str> {
            matching(&all, query)
                .into_iter()
                .map(|served| served.title.as_str())
                .collect()
        };
        assert_eq!(titles(""), ["Held already", "Review files", "Board"]);
        assert_eq!(titles("  board "), ["Board"]);
        assert_eq!(titles("REVIEW does"), ["Review files"]);
        assert_eq!(titles("files/v1"), ["Review files"]);
        assert!(titles("nothing").is_empty());

        let mut picking = Picking::default();
        picking.toggle("board/v1");
        picking.toggle("review.files/v1");
        picking.toggle("review.files/v1");
        assert!(picking.is_chosen("board/v1") && !picking.is_chosen("review.files/v1"));
        assert_eq!(picking.chosen(), ["board/v1"]);
    }
}

/// The review of a save, the confirmation of a deletion, what a refusal
/// because the copy is in use names, the gate's operation and where a
/// pressed write stands.
mod save {
    use serde_json::{Value, json};
    use subc_client_rs::CallError;

    use crate::gate::Operation;
    use crate::panes::persona_authoring::{
        Answered, Checked, ComputerId, NotEligible, NotReserved, Opening, OpeningToken, WriteOwner,
    };
    use crate::panes::persona_editor::lists::{Served, ServedLists};
    use crate::panes::persona_editor::save::*;
    use crate::wire::persona_authoring::private::{
        EditDraft, FlatDraft, KeptVersion, PersonaList, RequestKey, UsedBy, list_reply, read_reply,
    };
    use crate::wire::persona_authoring::{
        Capability, Delivery, Digest, Refusal, SlotReference, Slug, Want,
    };

    const REVIEWER: &str = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1";
    const PROMPT: &str = "Review the proposed changes. Read the files you need.\n\
         \n\
         Start with the most important finding.";

    fn capability(tag: &str, want: Want<Delivery>) -> Value {
        serde_json::to_value(Capability::new(tag, want).unwrap()).unwrap()
    }

    /// A made-up `persona.read` of Reviewer's version 1, shaped as the
    /// pinned persona-authoring-v1.1 read sample, used by `used_by`.
    fn reviewer_read(used_by: Option<Value>) -> KeptVersion {
        let mut result = json!({
            "body": {
                "capabilities": [capability("files.read/v1", Want::Mandatory)],
                "flows": [], "options": [], "prompt": "prompt.md", "skills": [],
            },
            "created_at_ms": 0, "digest": REVIEWER, "edited_from": null, "extends": null,
            "forked_from": null, "latest": true, "lineage": "<lineage>",
            "message_tool_snapshot": {}, "name": "local:persona-reviewer", "prompt": PROMPT,
            "requires": {"packages": {}}, "summary": "Checks changes.", "title": "Reviewer",
            "updated_at_ms": 0, "version": 1,
        });
        if let Some(used_by) = used_by {
            result["used_by"] = used_by;
        }
        let body = serde_json::to_vec(&json!({ "result": result })).unwrap();
        read_reply(&Digest::parse(REVIEWER).unwrap(), Ok(&body)).unwrap()
    }

    fn mira_and_a_slot() -> Value {
        json!({
            "agents": [{"agent_id": "mira", "name": "Mira", "version": 1}],
            "slots": [{"slot": 0, "version": 1}],
        })
    }

    fn used_by(value: Value) -> UsedBy {
        serde_json::from_value(value).unwrap()
    }

    fn all_names() -> ServedLists {
        ServedLists {
            capabilities: names(),
            ..ServedLists::default()
        }
    }

    fn names() -> Vec<Served> {
        [
            ("files.read/v1", "Read files"),
            ("chat.ask/v1", "Ask questions"),
        ]
        .into_iter()
        .map(|(id, title)| Served {
            id: id.into(),
            title: title.into(),
            summary: None,
            github: None,
        })
        .collect()
    }

    fn tool(tag: &str, want: Want<Delivery>) -> Capability {
        Capability::new(tag, want).unwrap()
    }

    #[test]
    fn the_review_names_the_added_sentence_the_added_tool_and_who_takes_the_new_version() {
        let read = reviewer_read(Some(mira_and_a_slot()));
        let mut after = EditDraft::of(read.base());
        after.prompt = format!("{PROMPT}\nSuggest a test for each finding.");
        after
            .capabilities
            .push(tool("chat.ask/v1", Want::Optional(Delivery::Direct)));
        let review = review(read.base(), &after, &all_names(), read.used_by(), 1, None);
        assert_eq!(
            review.sections,
            [
                Section {
                    heading: ADDED_TO_INSTRUCTIONS,
                    words: "\u{201c}Suggest a test for each finding.\u{201d}".into(),
                },
                Section {
                    heading: TOOLS_CHANGED,
                    words: "Added Ask questions as optional. No tools were removed.".into(),
                },
            ]
        );
        assert_eq!(
            review.who,
            "Mira will use this version with the next plan. New sessions that use Reviewer \
             will start with it. Open sessions keep their version."
        );
        assert_eq!(review_title("Reviewer"), "Save a new version of Reviewer?");
    }

    /// Whatever else a new version changes is said as well, and nothing is
    /// said of what stays.
    #[test]
    fn the_review_names_a_new_title_summary_delivery_flow_and_option() {
        let read = reviewer_read(None);
        let unchanged = EditDraft::of(read.base());
        assert_eq!(
            review(read.base(), &unchanged, &all_names(), None, 1, None).sections,
            []
        );
        let mut after = unchanged;
        after.title = "Careful reviewer".into();
        after.summary = "Reviews one change at a time.".into();
        after.capabilities = after
            .capabilities
            .iter()
            .map(|entry| tool(entry.capability(), Want::Optional(Delivery::Search)))
            .collect();
        after.flows.push(
            serde_json::from_value(json!({
                "flow": "@example/flow-daily", "need": "recommended",
            }))
            .unwrap(),
        );
        after.options.push(
            serde_json::from_value(json!({
                "default": "short", "id": "length", "title": "Answer length",
                "values": [{"id": "short", "title": "Short"}, {"id": "long", "title": "Long"}],
            }))
            .unwrap(),
        );
        let said = review(read.base(), &after, &all_names(), None, 1, None).sections;
        let words = |heading: &str| {
            said.iter()
                .find(|section| section.heading == heading)
                .map(|section| section.words.as_str())
        };
        assert_eq!(words(TITLE_CHANGED), Some("Careful reviewer"));
        assert_eq!(
            words(SUMMARY_CHANGED),
            Some("Reviews one change at a time.")
        );
        assert!(words(TOOLS_CHANGED).is_some());
        assert_eq!(words(SKILLS_CHANGED), None);
        assert_eq!(
            words(FLOWS_CHANGED),
            Some("Added @example/flow-daily as recommended. No flows were removed.")
        );
        assert_eq!(words(OPTIONS_CHANGED), Some("Added Answer length."));
        assert_eq!(
            tools_changed(
                &[tool("chat.ask/v1", Want::Optional(Delivery::Direct))],
                &[tool("chat.ask/v1", Want::Optional(Delivery::Search))],
                &names(),
            )
            .as_deref(),
            Some("Moved Ask questions to Search. No tools were removed.")
        );
    }

    #[test]
    fn sentences_taken_out_and_tools_removed_or_changed_are_named_too() {
        let changes = instruction_changes(PROMPT, "Review the proposed changes.\n\nStart here.");
        assert_eq!(
            changes.added,
            ["Start here."],
            "a changed sentence is a new one"
        );
        assert_eq!(
            changes.removed,
            [
                "Read the files you need.",
                "Start with the most important finding."
            ]
        );
        let before = [
            tool("files.read/v1", Want::Mandatory),
            tool("chat.ask/v1", Want::Optional(Delivery::Direct)),
        ];
        let after = [tool("files.read/v1", Want::Recommended(Delivery::Direct))];
        assert_eq!(
            tools_changed(&before, &after, &names()).as_deref(),
            Some("Made Read files recommended. Removed Ask questions. No tools were added.")
        );
        assert_eq!(tools_changed(&before, &before, &names()), None);
        // A tool group the service doesn't name is named by its tag.
        let unnamed = [tool("board/v1", Want::Mandatory)];
        assert_eq!(
            tools_changed(&[], &unnamed, &[]).as_deref(),
            Some("Added board/v1 as mandatory. No tools were removed.")
        );
        let many: Vec<String> = ["One.", "Two.", "Three.", "Four.", "Five."]
            .map(String::from)
            .to_vec();
        assert_eq!(
            quoted(&many),
            "\u{201c}One.\u{201d} \u{201c}Two.\u{201d} \u{201c}Three.\u{201d} and 2 more sentences"
        );
    }

    #[test]
    fn who_a_new_version_reaches_follows_the_service_and_says_when_it_isnt_known() {
        assert_eq!(
            who_changes(None, 1, "Reviewer"),
            "Which Fonsos use Reviewer isn\u{2019}t known."
        );
        let nobody = used_by(json!({"agents": [], "slots": []}));
        assert_eq!(
            who_changes(Some(&nobody), 1, "Reviewer"),
            "No Fonso or quick session uses this version of Reviewer."
        );
        // Users of an earlier version keep it; a Fonso with no name is named
        // by its id, as the card names it.
        let mixed = used_by(json!({
            "agents": [
                {"agent_id": "mira", "name": "Mira", "version": 1},
                {"agent_id": "pax-7", "name": null, "version": 2},
                {"agent_id": "juno", "name": "Juno", "version": 2},
            ],
            "slots": [{"slot": 1, "version": 1}],
        }));
        assert_eq!(
            who_changes(Some(&mixed), 2, "Reviewer"),
            "pax-7 and Juno will use this version with the next plan."
        );
    }

    #[test]
    fn the_delete_confirmation_names_the_computer_and_what_stays() {
        let earlier = "b2".repeat(32);
        let second = reviewer_list(&[(REVIEWER, 2, true), (&earlier, 1, false)]);
        let reviewed = Deletion::reviewed(&second, &reviewer_slot()).unwrap();
        assert_eq!(reviewed.title("Reviewer"), "Delete version 2 of Reviewer?");
        assert_eq!(
            reviewed.note(Some("Studio"), Some("Code")),
            "Version 1 will become current again. The original persona (Code) and published versions in Catalog won’t change."
        );
        let only = reviewer_list(&[(REVIEWER, 7, true)]);
        assert_eq!(
            Deletion::reviewed(&only, &reviewer_slot())
                .unwrap()
                .note(None, None),
            "This is the last private version on this computer. Published versions in Catalog won’t change."
        );
        assert_eq!(
            subject("Reviewer", Some("Studio")),
            "Reviewer  \u{b7}  Private on Studio"
        );
    }

    #[test]
    fn the_highest_remaining_version_can_be_unavailable() {
        let mut reply = super::sample();
        let rows = reply["result"]["personas"].as_array_mut().unwrap();
        let mut row = rows[0].clone();
        row["lineage"] = json!("same");
        rows.clear();
        for (byte, version, selectable) in [("b2", 3, false), ("a1", 6, true), ("c3", 1, true)] {
            let digest = byte.repeat(32);
            row["digest"] = json!(digest);
            row["source"]["digest"] = json!(digest);
            row["selector"]["version"] = json!(digest);
            row["slot"] = json!(format!("{}@{digest}", row["name"].as_str().unwrap()));
            row["version"] = json!(version);
            row["latest"] = json!(version == 6);
            row["selectable"] = json!(selectable);
            rows.push(row.clone());
        }
        let list = super::read(&reply);
        let target = list.rows()[1].slot();
        assert!(Deletion::reviewed(&list, list.rows()[0].slot()).is_none());
        assert_eq!(
            Deletion::reviewed(&list, target)
                .unwrap()
                .note(Some("Studio"), None),
            "Version 3 will become current again, but it can’t be selected on Studio right now. Published versions in Catalog won’t change."
        );
        for (field, invalid) in [
            ("latest", json!(true)),
            ("version", json!(7)),
            ("version", json!(1)),
            ("lineage", json!("different")),
            ("lineage", json!(null)),
            ("id", json!("bad")),
        ] {
            let mut changed = reply.clone();
            changed["result"]["personas"][0][field] = invalid;
            assert!(
                Deletion::reviewed(&super::read(&changed), target).is_none(),
                "{field}"
            );
        }
    }

    #[test]
    fn a_refusal_because_the_copy_is_in_use_names_who_still_uses_it() {
        let held = used_by(mira_and_a_slot());
        let fonsos = fonso_names(&["mira".into()], Some(&held));
        assert_eq!(fonsos, [Some("Mira".to_owned())]);
        assert_eq!(
            in_use(&fonsos, 1, "Reviewer"),
            InUse {
                headline: "Mira and a quick-session slot still use Reviewer.".into(),
                advice: "Change Mira\u{2019}s persona and replace Reviewer in the session list \
                         before deleting this private copy."
                    .into(),
            }
        );
        assert_eq!(in_use_title("Reviewer"), "Reviewer is in use");
        // The pinned in-use refusal: one Fonso the list doesn't name, and
        // two slots. The id never stands in for a name.
        let unnamed = fonso_names(&["authoring-alpha".into()], None);
        assert_eq!(unnamed, [None]);
        assert_eq!(
            in_use(&unnamed, 2, "Triage"),
            InUse {
                headline: "A Fonso and 2 quick-session slots still use Triage.".into(),
                advice: "Change the persona of each Fonso that uses it and replace Triage in \
                         the session list before deleting this private copy."
                    .into(),
            }
        );
        assert_eq!(
            in_use(&[Some("Mira".into())], 0, "Reviewer").headline,
            "Mira still uses Reviewer."
        );
    }

    fn reviewer_list(rows: &[(&str, u64, bool)]) -> PersonaList {
        let rows: Vec<Value> = rows
            .iter()
            .map(|(digest, version, latest)| {
                let name = "local:persona-reviewer";
                json!({
                    "created_at_ms": 0, "updated_at_ms": 0, "description": "Checks changes.",
                    "digest": digest, "id": name, "name": name, "latest": latest,
                    "lineage": "<lineage>", "extends": null, "forked_from": null,
                    "selectable": true, "selector": {"package": name, "version": digest},
                    "slot": format!("{name}@{digest}"),
                    "source": {"digest": digest, "kind": "local"},
                    "title": "Reviewer", "version": version,
                })
            })
            .collect();
        let body = serde_json::to_vec(&json!({"result": {"personas": rows}})).unwrap();
        list_reply(Ok(&body)).unwrap()
    }

    fn key(key: &str) -> RequestKey {
        RequestKey::new(key).unwrap()
    }

    fn reviewer_slot() -> SlotReference {
        SlotReference {
            slug: Slug::parse("reviewer").unwrap(),
            digest: Digest::parse(REVIEWER).unwrap(),
        }
    }

    #[test]
    fn each_write_passes_the_gate_as_its_own_call_on_its_own_persona() {
        let here = ComputerId::new("this-computer");
        let mut owner = WriteOwner::new();
        let mut opening = Opening::new(OpeningToken(1), here.clone(), 1);
        let ticket = opening.issue_list(&owner);
        opening.list_landed(&ticket, Ok(reviewer_list(&[(REVIEWER, 1, true)])));
        let press = opening
            .reserve_delete(&owner, reviewer_slot(), key("first"))
            .unwrap();
        let delete = opening.reserved(&press).unwrap().clone();
        assert_eq!(
            operation(&here, &delete),
            Operation {
                kind: "persona.delete",
                target: format!("this-computer:{REVIEWER}"),
                choice: "delete".into(),
            }
        );
        opening.cancel(&press);
        let draft = FlatDraft {
            capabilities: vec![],
            extends: None,
            flows: vec![],
            options: vec![],
            prompt: PROMPT.into(),
            skills: vec![],
            slug: Slug::parse("reviewer").unwrap(),
            summary: "Checks changes.".into(),
            title: "Reviewer".into(),
        };
        let press = opening
            .reserve_create(&owner, draft, key("second"))
            .unwrap();
        let create = opening.release(&mut owner, &press).unwrap();
        assert_eq!(
            operation(&here, create.write()),
            Operation {
                kind: "persona.save",
                target: "this-computer:reviewer".into(),
                choice: "create".into(),
            }
        );
    }

    /// A create of Reviewer sent from a new opening, and where it stands.
    fn sent() -> (
        WriteOwner,
        Stage,
        crate::panes::persona_authoring::WriteTicket,
    ) {
        sent_to("here")
    }

    /// A create of Reviewer sent to `computer` from a new opening.
    fn sent_to(
        computer: &str,
    ) -> (
        WriteOwner,
        Stage,
        crate::panes::persona_authoring::WriteTicket,
    ) {
        let mut owner = WriteOwner::new();
        let mut opening = Opening::new(OpeningToken(1), ComputerId::new(computer), 1);
        let draft = FlatDraft {
            capabilities: vec![],
            extends: None,
            flows: vec![],
            options: vec![],
            prompt: PROMPT.into(),
            skills: vec![],
            slug: Slug::parse("reviewer").unwrap(),
            summary: "Checks changes.".into(),
            title: "Reviewer".into(),
        };
        let press = opening.reserve_create(&owner, draft, key("first")).unwrap();
        let dispatch = opening.release(&mut owner, &press).unwrap();
        let ticket = dispatch.ticket().clone();
        (owner, Stage::Sent(ticket.clone()), ticket)
    }

    #[test]
    fn a_lost_answer_gets_one_check_read_and_then_check_again_which_only_reads() {
        let (mut owner, stage, ticket) = sent();
        let lost = CallError::OutcomeUnknown("no answer came".into());
        let answered = owner.write_answered(&ticket, Err(&lost));
        let stage = stage.answered(&ticket, answered).unwrap();
        assert_eq!(stage, Stage::Unknown(ticket.clone()));
        assert!(stage.may_check_again());

        let here = ComputerId::new("here");
        let (check, _) = owner.issue_check(&here, 1).unwrap();
        let checking = stage.checking(check.clone()).unwrap();
        assert!(checking.waiting());
        assert!(!checking.may_check_again());
        assert_eq!(checking.checking(check.clone()), None, "one read at a time");
        assert_eq!(
            checking.words(Asked::Create, "Reviewer", Some("Studio")),
            Some(
                "The answer from Studio was lost. Checking whether Reviewer was created\u{2026}"
                    .into()
            )
        );

        // The read can't tell: Check again is offered, and the computer
        // stays busy with the write, which is never sent again.
        let checked = owner.check_landed(&check, None);
        let stage = checking.checked(&check, checked).unwrap();
        assert_eq!(stage, Stage::Unknown(ticket));
        assert!(!owner.is_free(&here));

        // Check again reads again and finds the receipt of the original save.
        let (again, _) = owner.issue_check(&here, 1).unwrap();
        let checking = stage.checking(again.clone()).unwrap();
        let made = serde_json::to_vec(&json!({"result": {"state": "done", "reply": {
            "digest": REVIEWER, "name": "local:persona-reviewer", "version": 1,
        }}}))
        .unwrap();
        let checked = owner.check_landed(&again, Some(Ok(&made)));
        assert_eq!(checked, Checked::Made);
        assert_eq!(checking.checked(&again, checked), Some(Stage::Made));
        assert!(owner.is_free(&here));
    }

    /// The step waits for the lookup over the newest connection, and says in
    /// the words of what was pressed that nothing was made.
    #[test]
    fn a_write_that_never_arrived_says_so_once_connected_again() {
        let (mut owner, stage, ticket) = sent();
        let here = ComputerId::new("here");
        let lost = CallError::OutcomeUnknown("no answer came".into());
        let answered = owner.write_answered(&ticket, Err(&lost));
        let (early, _) = owner.issue_check(&here, 1).unwrap();
        let checking = stage
            .answered(&ticket, answered)
            .and_then(|stage| stage.checking(early))
            .unwrap();
        let (check, _) = owner.issue_check(&here, 2).unwrap();
        let checking = checking.checking(check.clone()).unwrap();
        let absent = br#"{"result":{"state":"not_recorded"}}"#;
        let checked = owner.check_landed(&check, Some(Ok(absent)));
        let stage = checking.checked(&check, checked).unwrap();
        assert_eq!(stage, Stage::NotMade);
        assert!(!stage.waiting() && !stage.may_check_again());
        assert!(owner.is_free(&here));
        for (asked, words) in [
            (
                Asked::NewVersion,
                "The changes didn\u{2019}t arrive, so nothing was saved. You can save them again.",
            ),
            (
                Asked::Create,
                "The persona didn\u{2019}t arrive, so nothing was created. You can try again.",
            ),
            (
                Asked::Copy,
                "The persona didn\u{2019}t arrive, so nothing was created. You can try again.",
            ),
            (
                Asked::Delete,
                "The request didn\u{2019}t arrive, so nothing was deleted. You can try again.",
            ),
        ] {
            assert_eq!(
                stage.words(asked, "Reviewer", Some("Studio")).as_deref(),
                Some(words)
            );
        }
    }

    #[test]
    fn an_answer_for_another_ticket_or_stage_changes_nothing() {
        let (mut owner, stage, ticket) = sent();
        let (_, _, other) = sent_to("elsewhere");
        assert_eq!(stage.answered(&other, Answered::NotSent), None);
        assert_eq!(
            Stage::Unknown(ticket.clone()).answered(&ticket, Answered::NotSent),
            None
        );
        let refused = CallError::Module(
            serde_json::from_value(json!({
                "code": "persona_name_taken", "detail": {"name": "reviewer"}, "message": "taken",
            }))
            .unwrap(),
        );
        let stage = stage
            .answered(&ticket, owner.write_answered(&ticket, Err(&refused)))
            .unwrap();
        assert_eq!(
            stage.words(Asked::Create, "Reviewer", None).as_deref(),
            Some("Another private persona already has that name. Choose another in Overview.")
        );
        assert!(!stage.may_check_again());
        assert_eq!(
            Stage::NotSent.words(Asked::Delete, "Reviewer", Some("Studio")),
            Some("The deletion didn\u{2019}t reach Studio. Nothing changed.".into())
        );
    }

    #[test]
    fn why_nothing_was_sent_is_said_plainly() {
        assert_eq!(
            not_sent(&NotReserved::Busy, "Reviewer", Some("Studio")),
            "Another change to the private personas on Studio hasn\u{2019}t finished yet."
        );
        assert_eq!(
            not_sent(
                &NotReserved::NotEligible(NotEligible::NoList),
                "Reviewer",
                None
            ),
            "Reviewer is still being read from this computer."
        );
        assert_eq!(
            refused(
                &Refusal::DependencyMissing {
                    package: "@acme/writer".into(),
                    version: None
                },
                Asked::Copy,
                "Reviewer",
                Some("Studio"),
            ),
            "@acme/writer isn\u{2019}t installed on Studio."
        );
    }
}
