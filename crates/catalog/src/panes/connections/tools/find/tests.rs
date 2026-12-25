use super::*;
use crate::panes::connections::tools::tests::tool;
use crate::panes::connections::tools::{
    CHANGES_DATA, DESTRUCTIVE, READ_ONLY, STATUS_UNAVAILABLE, StateControl, face,
};
use crate::wire::connections::tools::{HeldReason, Status};

/// A tool named `name`, titled `title`, in `status` for `reason`, labelled
/// `label`.
fn row(name: &str, title: &str, status: Status, reason: Option<HeldReason>, label: Label) -> Tool {
    Tool {
        title: title.into(),
        label,
        ..tool(name, status, reason)
    }
}

/// One tool in each state the filter menu names, one in a state this app
/// can't read, and one with a label it can't read.
fn every_kind() -> Vec<Tool> {
    vec![
        row(
            "list_issues",
            "List issues",
            Status::Active,
            None,
            Label::Read,
        ),
        row("save_issue", "Save issue", Status::Off, None, Label::Write),
        row(
            "delete_comment",
            "Delete comment",
            Status::Held,
            Some(HeldReason::NewTool),
            Label::Destructive,
        ),
        row(
            "get_token",
            "Get token",
            Status::Held,
            Some(HeldReason::ReturnsCredentials),
            Label::Unclassified,
        ),
        row("odd_state", "Odd state", Status::Unknown, None, Label::Read),
        row(
            "odd_label",
            "Odd label",
            Status::Active,
            None,
            Label::Unknown,
        ),
    ]
}

fn names(tools: &[Tool], shown: &[usize]) -> Vec<String> {
    shown.iter().map(|&at| tools[at].name.clone()).collect()
}

#[test]
fn a_search_finds_the_title_or_the_name_in_any_case_and_never_the_description() {
    let tools = every_kind();
    let found = |typed: &str| {
        names(
            &tools,
            &find(&tools, &Query::new(typed), Filters::default()),
        )
    };
    assert_eq!(found("DELETE"), ["delete_comment"]);
    assert_eq!(found("Comment"), ["delete_comment"]);
    // The name's own spelling, underscore and all.
    assert_eq!(found("save_ISSUE"), ["save_issue"]);
    // Spaces around the search don't count; a space inside it does.
    assert_eq!(found("  list issues "), ["list_issues"]);
    assert!(found("list  issues").is_empty());
    // Every test tool's description says "What <name> does".
    assert!(found("what").is_empty());
    assert_eq!(found("").len(), tools.len());
    assert_eq!(found("   ").len(), tools.len());
    assert!(Query::new(" \t").is_blank());
}

#[test]
fn a_search_compares_letters_beyond_ascii_in_any_case() {
    let tools = vec![row(
        "\u{00c9}TAT",
        "\u{00c9}tat du serveur",
        Status::Active,
        None,
        Label::Read,
    )];
    let found = find(&tools, &Query::new("\u{00e9}tat"), Filters::default());
    assert_eq!(found, [0]);
}

#[test]
fn the_mark_is_the_first_match_in_the_words_own_bytes() {
    let query = Query::new("DEL");
    assert_eq!(query.mark("Undelete deleted"), Some(2..5));
    assert_eq!(query.mark("Archive"), None);
    assert_eq!(Query::default().mark("Delete"), None);
    // A letter wider in bytes before the match keeps the range on the
    // words as written.
    let wide = "\u{00c9}t\u{00e9} delete";
    let range = query.mark(wide).unwrap();
    assert_eq!(&wide[range], "del");
    let accented = Query::new("\u{00e9}T");
    assert_eq!(accented.mark("\u{00c9}tat"), Some(0..3));
}

#[test]
fn each_state_filter_keeps_only_rows_in_that_state() {
    let tools = every_kind();
    let kept = |status| {
        names(
            &tools,
            &find(
                &tools,
                &Query::default(),
                Filters {
                    status,
                    ..Filters::default()
                },
            ),
        )
    };
    assert_eq!(kept(StatusFilter::All).len(), tools.len());
    assert_eq!(kept(StatusFilter::On), ["list_issues", "odd_label"]);
    assert_eq!(kept(StatusFilter::Off), ["save_issue"]);
    assert_eq!(kept(StatusFilter::NeedsApproval), ["delete_comment"]);
    assert_eq!(kept(StatusFilter::Blocked), ["get_token"]);
}

#[test]
fn each_label_filter_keeps_only_rows_with_that_label() {
    let tools = every_kind();
    let kept = |label| {
        names(
            &tools,
            &find(
                &tools,
                &Query::default(),
                Filters {
                    label,
                    ..Filters::default()
                },
            ),
        )
    };
    assert_eq!(kept(LabelFilter::All).len(), tools.len());
    assert_eq!(kept(LabelFilter::Read), ["list_issues", "odd_state"]);
    assert_eq!(kept(LabelFilter::Write), ["save_issue"]);
    assert_eq!(kept(LabelFilter::Destructive), ["delete_comment"]);
    assert_eq!(kept(LabelFilter::Unclassified), ["get_token"]);
}

#[test]
fn a_search_a_state_and_a_label_must_all_keep_a_row() {
    let mut tools = every_kind();
    tools.push(row(
        "delete_issue",
        "Delete issue",
        Status::Active,
        None,
        Label::Destructive,
    ));
    let filters = Filters {
        status: StatusFilter::On,
        label: LabelFilter::Destructive,
    };
    assert_eq!(
        names(&tools, &find(&tools, &Query::new("delete"), filters)),
        ["delete_issue"]
    );
    assert!(find(&tools, &Query::new("comment"), filters).is_empty());
    assert!(filters.on());
    assert!(!Filters::default().on());
}

#[test]
fn the_menu_says_this_apps_words_for_each_choice() {
    let status: Vec<&str> = StatusFilter::CHOICES.iter().map(|f| f.words()).collect();
    assert_eq!(
        status,
        ["All statuses", "On", "Off", "Needs approval", "Blocked"]
    );
    let label: Vec<&str> = LabelFilter::CHOICES.iter().map(|f| f.words()).collect();
    assert_eq!(
        label,
        [
            "All labels",
            READ_ONLY,
            CHANGES_DATA,
            DESTRUCTIVE,
            "Not classified"
        ]
    );
}

#[test]
fn the_filter_button_is_heard_with_the_filters_on() {
    assert_eq!(Filters::default().spoken(), "Filter");
    let status = Filters {
        status: StatusFilter::Off,
        ..Filters::default()
    };
    assert_eq!(status.spoken(), "Filter, showing Off");
    let both = Filters {
        status: StatusFilter::NeedsApproval,
        label: LabelFilter::Destructive,
    };
    assert_eq!(
        both.spoken(),
        "Filter, showing Needs approval and Destructive"
    );
}

#[test]
fn the_count_says_all_or_how_many_of_all_and_never_a_number_it_cannot_trust() {
    assert_eq!(count_words(81, Some(81), false).as_deref(), Some("81"));
    assert_eq!(count_words(6, Some(81), true).as_deref(), Some("6 of 81"));
    assert_eq!(count_words(0, Some(81), true).as_deref(), Some("0 of 81"));
    // A list that is out of date or left rows out has no count of its own.
    assert_eq!(count_words(81, None, false), None);
    assert_eq!(count_words(6, None, true).as_deref(), Some("6 matching"));
}

#[test]
fn a_search_that_finds_nothing_offers_to_clear_what_narrowed_it() {
    assert_eq!(no_matches(true, false), (TRY_ANOTHER_NAME, CLEAR_SEARCH));
    assert_eq!(no_matches(false, true), (TRY_ANOTHER_FILTER, CLEAR_FILTERS));
    assert_eq!(
        no_matches(true, true),
        (TRY_ANOTHER_FILTER, CLEAR_SEARCH_AND_FILTERS)
    );
}

#[test]
fn the_description_is_said_to_come_from_its_owner() {
    assert_eq!(description_from("Linear"), "Description from Linear");
}

#[test]
fn a_collapsed_row_shows_a_switch_review_or_its_states_words() {
    let control = |status, reason| face(&tool("t", status, reason)).state_control();
    assert_eq!(
        control(Status::Active, None),
        StateControl::Switch {
            on: true,
            pressable: true
        }
    );
    assert_eq!(
        control(Status::Off, None),
        StateControl::Switch {
            on: false,
            pressable: true
        }
    );
    assert_eq!(
        control(Status::Off, Some(HeldReason::Changed)),
        StateControl::Switch {
            on: false,
            pressable: true
        }
    );
    // Off for returning credentials offers nothing: the switch only shows.
    assert_eq!(
        control(Status::Off, Some(HeldReason::ReturnsCredentials)),
        StateControl::Switch {
            on: false,
            pressable: false
        }
    );
    assert_eq!(
        control(Status::Held, Some(HeldReason::NewTool)),
        StateControl::Review
    );
    assert_eq!(
        control(Status::Held, Some(HeldReason::ReturnsCredentials)),
        StateControl::Words(BLOCKED)
    );
    assert_eq!(
        control(Status::Unknown, None),
        StateControl::Words(STATUS_UNAVAILABLE)
    );
    // A row that offers nothing never shows a pressable control.
    let view_only = Tool {
        view_only: true,
        ..tool("t", Status::Held, Some(HeldReason::NewTool))
    };
    assert_eq!(
        face(&view_only).state_control(),
        StateControl::Words(NEEDS_APPROVAL)
    );
    let on = Tool {
        view_only: true,
        ..tool("t", Status::Active, None)
    };
    assert_eq!(
        face(&on).state_control(),
        StateControl::Switch {
            on: true,
            pressable: false
        }
    );
}

#[test]
fn turn_off_stands_in_the_details_only_where_no_switch_carries_it() {
    let details = |status, reason| face(&tool("t", status, reason)).turn_off_in_details();
    assert!(details(Status::Held, Some(HeldReason::NewTool)));
    assert!(details(Status::Held, Some(HeldReason::ReturnsCredentials)));
    assert!(!details(Status::Active, None));
    assert!(!details(Status::Off, None));
    assert!(!details(Status::Off, Some(HeldReason::ReturnsCredentials)));
    assert!(!details(Status::Unknown, None));
}
