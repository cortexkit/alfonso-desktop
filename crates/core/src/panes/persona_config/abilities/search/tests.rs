use super::super::PickOption;
use super::*;

/// One option: `label`, with `detail` under it when given.
fn option(id: &str, label: &str, detail: Option<&str>, picked: bool) -> PickOption {
    PickOption {
        id: id.to_owned(),
        label: label.to_owned(),
        detail: detail.map(str::to_owned),
        picked,
        alone: id == "all",
    }
}

/// A list of chats as Messages offers them: "All chats" first, then each
/// person, `picked` naming the ids picked.
fn chats(people: &[(&str, &str, Option<&str>)], picked: &[&str]) -> PickList {
    let ticked = |id: &str| picked.contains(&id);
    PickList {
        key: "conversation".into(),
        label: "Chats it may read".into(),
        hint: "Choose up to 4".into(),
        one: false,
        options: std::iter::once(option("all", "All chats", None, ticked("all")))
            .chain(
                people
                    .iter()
                    .map(|(id, label, detail)| option(id, label, *detail, ticked(id))),
            )
            .collect(),
        search: Some(Searchable {
            empty: Some("No chats yet.".into()),
        }),
        entry: None,
    }
}

const PEOPLE: &[(&str, &str, Option<&str>)] = &[
    ("phone", "+15550100007", None),
    (
        "ada",
        "Ada Abbott",
        Some("+1 (555) 010-0000, ada.abbott@example.com"),
    ),
    ("friend", "friend019@example.org", None),
];

#[test]
fn a_search_narrows_to_labels_and_details_that_hold_it_in_the_sources_order() {
    let list = chats(PEOPLE, &[]);
    let ids = |indices: &[usize]| {
        indices
            .iter()
            .map(|&i| list.options[i].id.clone())
            .collect::<Vec<_>>()
    };
    let everyone = found(&list, "");
    assert_eq!(ids(&everyone.shown), ["phone", "ada", "friend"]);
    assert_eq!(ids(&everyone.alone), ["all"]);
    assert!(everyone.searches);
    assert_eq!(everyone.none, None);
    // A detail is searched as a label is, and case doesn't count.
    assert_eq!(ids(&found(&list, "  ADA.abbott ").shown), ["ada"]);
    assert_eq!(ids(&found(&list, "example").shown), ["ada", "friend"]);
    assert_eq!(ids(&found(&list, "0100007").shown), ["phone"]);
    // "All chats" stays above the search whatever is typed, and is never
    // among what it finds.
    let nothing = found(&list, "all chats");
    assert_eq!(ids(&nothing.alone), ["all"]);
    assert!(nothing.shown.is_empty());
}

#[test]
fn the_count_counts_picks_out_of_sight_and_names_all_chats_while_it_is_picked() {
    let picked = chats(PEOPLE, &["phone", "ada", "friend"]);
    assert_eq!(found(&picked, "").count.as_deref(), Some("3 of 3 selected"));
    // Two picks are out of sight; the count still holds them.
    assert_eq!(
        found(&picked, "ada").count.as_deref(),
        Some("1 match \u{b7} 3 selected")
    );
    assert_eq!(
        found(&picked, "example").count.as_deref(),
        Some("2 matches \u{b7} 3 selected")
    );
    let all = chats(PEOPLE, &["all"]);
    assert_eq!(found(&all, "").count.as_deref(), Some("All chats"));
    assert_eq!(found(&all, "ada").count.as_deref(), Some("All chats"));
}

#[test]
fn a_list_of_all_chats_alone_says_its_own_words_and_a_search_that_finds_nothing_no_matches() {
    let empty = chats(&[], &["all"]);
    let shown = found(&empty, "");
    assert!(!shown.searches);
    assert_eq!(shown.none.as_deref(), Some("No chats yet."));
    assert_eq!(shown.count.as_deref(), Some("All chats"));
    assert_eq!(found(&chats(&[], &[]), "").count, None);

    let picked = chats(PEOPLE, &["ada"]);
    let missed = found(&picked, "zebra");
    assert!(missed.shown.is_empty());
    assert_eq!(missed.none.as_deref(), Some(NO_MATCHES));
    assert_eq!(missed.count.as_deref(), Some("0 matches \u{b7} 1 selected"));
}
