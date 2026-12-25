use super::*;
use crate::panes::connections::tools::target::{Source, VaultIdentity};
use crate::panes::connections::tools::tests::{LATER, REVISION, tool};
use crate::panes::connections::tools::write::Write;
use crate::panes::connections::tools::{CHANGES_DATA, DESTRUCTIVE, NOT_CLASSIFIED, READ_ONLY};
use crate::wire::connections::tools::{ListError, Listing, Status};

fn target() -> Target {
    Target {
        package: "added__trackly".into(),
        source: Source::Added("Trackly".into()),
        connection_id: "plugin-added__trackly".into(),
        url: Some("https://mcp.trackly.example/mcp".into()),
        credential: None,
        account: None,
        identity: VaultIdentity::default(),
    }
}

fn held(name: &str, label: Label) -> Tool {
    Tool {
        label,
        ..tool(name, Status::Held, Some(HeldReason::NewTool))
    }
}

/// Two tools that only read, one that writes, one that destroys and one not
/// classified, listed out of the groups' order, beside a tool that is on.
fn sample() -> Vec<Tool> {
    vec![
        held("remove", Label::Destructive),
        held("read_b", Label::Read),
        held("odd", Label::Unclassified),
        tool("search", Status::Active, None),
        held("write", Label::Write),
        held("read_a", Label::Read),
    ]
}

fn sample_with(name: &str, change: impl FnOnce(&mut Tool)) -> Vec<Tool> {
    let mut tools = sample();
    change(tools.iter_mut().find(|tool| tool.name == name).unwrap());
    tools
}

/// Reads a fresh overview naming `digest`, then a list of `tools`.
fn relist(shared: &mut Shared, digest: &str, tools: Vec<Tool>) {
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some(digest));
    answer(shared, Ok(listed(tools)));
}

/// The server's whole list, every row readable.
fn listed(tools: Vec<Tool>) -> List {
    List {
        listing: Listing::Listed,
        tools,
        skipped: 0,
    }
}

/// Answers the one list read wanted now.
fn answer(shared: &mut Shared, list: Result<List, ListError>) {
    let reads = shared.reads();
    assert_eq!(reads.len(), 1, "one list read");
    assert!(shared.list_answered(&target(), reads[0].1, list));
}

fn listing(tools: Vec<Tool>) -> Shared {
    let mut shared = Shared::default();
    shared.demand(&[target()]);
    relist(&mut shared, "d1", tools);
    shared
}

fn opened(tools: Vec<Tool>) -> (Shared, Review) {
    let shared = listing(tools);
    let review = Review::open(&shared, &target()).expect("the dialog opens");
    (shared, review)
}

/// What the button pressed now would send, by name.
fn sends(review: &Review, shared: &Shared) -> Option<Vec<String>> {
    let batch = review.check(shared, review.revision())?;
    Some(batch.tools.into_iter().map(|(name, _)| name).collect())
}

fn ticked(review: &Review) -> Vec<&str> {
    let rows = review.rows().iter().filter(|row| row.ticked);
    rows.map(|row| row.tool.name.as_str()).collect()
}

fn row<'r>(review: &'r Review, name: &str) -> &'r Row {
    let mut rows = review.rows().iter();
    rows.find(|row| row.tool.name == name).unwrap()
}

/// The list's lines as words: a group's label, or a tool's name.
fn words(review: &Review) -> Vec<String> {
    let line = |line| match line {
        Line::Group(label) => label_words(label).to_owned(),
        Line::Tool(at) => review.rows()[at].tool.name.clone(),
    };
    review.lines().into_iter().map(line).collect()
}

#[test]
fn the_groups_stand_in_their_order_and_only_reading_and_changing_start_ticked() {
    let (shared, review) = opened(sample());
    assert_eq!(
        words(&review),
        [
            READ_ONLY,
            "read_b",
            "read_a",
            CHANGES_DATA,
            "write",
            DESTRUCTIVE,
            "remove",
            NOT_CLASSIFIED,
            "odd"
        ]
    );
    assert_eq!(ticked(&review), ["read_b", "write", "read_a"]);
    assert_eq!(
        GROUPS.map(|label| review.mark(label)),
        [Mark::On, Mark::On, Mark::Off, Mark::Off]
    );
    assert_eq!(GROUPS.map(|label| review.count(label)), [2, 1, 1, 1]);
    assert_eq!(
        selected(review.ticked(), review.rows().len()),
        "3 of 5 selected"
    );
    // The service's order, whatever group each tool stands in.
    assert_eq!(
        sends(&review, &shared).unwrap(),
        ["read_b", "write", "read_a"]
    );
}

#[test]
fn a_group_with_no_tool_is_left_out() {
    let (_, review) = opened(vec![
        held("a", Label::Destructive),
        held("b", Label::Destructive),
    ]);
    assert_eq!(words(&review), [DESTRUCTIVE, "a", "b"]);
    assert_eq!(review.ticked(), 0);
}

#[test]
fn one_held_tool_opens_no_dialog() {
    let one = vec![held("a", Label::Read), tool("b", Status::Active, None)];
    let shared = listing(one);
    assert_eq!(shared.view(&target()).unwrap().approvable().count(), 1);
    assert!(Review::open(&shared, &target()).is_none());
}

#[test]
fn a_group_ticks_whole_then_unticks_whole_and_shows_when_only_part_is_ticked() {
    let (_, mut review) = opened(sample());
    let read = Place::Group(Label::Read);
    assert!(review.toggle(&Place::Tool("read_a".into())));
    assert_eq!(review.mark(Label::Read), Mark::Part);
    assert!(review.toggle(&read));
    assert_eq!(review.mark(Label::Read), Mark::On);
    assert!(review.toggle(&read));
    assert_eq!(review.mark(Label::Read), Mark::Off);
    assert_eq!(ticked(&review), ["write"]);
    assert!(review.toggle(&Place::Group(Label::Destructive)));
    assert_eq!(ticked(&review), ["remove", "write"]);
}

#[test]
fn a_headings_button_says_what_a_press_on_its_box_does() {
    let (mut shared, mut review) = opened(sample());
    let read = Label::Read;
    let says = |review: &Review| {
        let counted = of(review.ticked_in(read), review.count(read));
        (review.mark(read), review.all_words(read), counted)
    };
    assert_eq!(says(&review), (Mark::On, "Clear all", "2 of 2".into()));
    assert_eq!(review.all_spoken(read), "Clear all Read only tools");
    review.toggle(&Place::Group(read));
    assert_eq!(says(&review), (Mark::Off, "Select all", "0 of 2".into()));
    assert_eq!(review.all_spoken(read), "Select all Read only tools");
    review.toggle(&Place::Tool("read_a".into()));
    assert_eq!(says(&review), (Mark::Part, "Select all", "1 of 2".into()));
    assert_eq!(review.group_spoken(read), "Read only, 1 of 2 selected");
    review.toggle(&Place::Group(read));
    assert_eq!(says(&review), (Mark::On, "Clear all", "2 of 2".into()));
    // A tool that changes loses its tick, and its group's button follows.
    relist(
        &mut shared,
        "d2",
        sample_with("read_a", |tool| tool.revision = LATER.into()),
    );
    review.follow(&shared);
    assert_eq!(says(&review), (Mark::Part, "Select all", "1 of 2".into()));
    // Only the groups that hold a tool, and the one the keyboard is in.
    assert_eq!(review.groups(), GROUPS);
    review.go_to(&Place::Tool("write".into()));
    assert_eq!(review.group_here(), Some(Label::Write));
    assert!(!review.on_heading());
}

#[test]
fn nothing_ticked_leaves_nothing_to_press() {
    let (shared, mut review) = opened(sample());
    assert!(review.ready(&shared));
    review.toggle(&Place::Group(Label::Read));
    review.toggle(&Place::Group(Label::Write));
    assert!(!review.ready(&shared));
    assert_eq!(sends(&review, &shared), None);
}

#[test]
fn tools_that_cannot_be_approved_are_only_counted() {
    let mut tools = sample();
    let credentials = Some(HeldReason::ReturnsCredentials);
    tools.push(tool("secret", Status::Held, credentials));
    // A state that contradicts its reason, two rows of one name, and a
    // label this app doesn't know.
    tools.push(tool("both", Status::Active, Some(HeldReason::NewTool)));
    for _ in 0..2 {
        let mut twin = held("twin", Label::Read);
        twin.view_only = true;
        tools.push(twin);
    }
    tools.push(held("later", Label::Unknown));
    // Switched off, however it is held underneath: it isn't waiting.
    tools.push(tool("off", Status::Off, credentials));
    let (_, review) = opened(tools);
    assert_eq!(review.rows().len(), 5);
    assert_eq!(review.cannot(), 5);
    assert_eq!(cannot(5).unwrap(), "5 tools can\u{2019}t be approved here.");
    assert_eq!(cannot(1).unwrap(), "1 tool can\u{2019}t be approved here.");
    assert_eq!(cannot(0), None);
}

#[test]
fn one_operation_names_the_connection_as_a_single_approval_does_and_every_tool() {
    let (shared, review) = opened(sample());
    let batch = review.check(&shared, review.revision()).unwrap();
    let single = |name: &str| Write {
        target: target(),
        tool: name.into(),
        revision: REVISION.into(),
        action: Action::Approve,
    };
    let operation = batch.operation();
    let one = single("read_b").operation();
    assert_eq!((operation.kind, &operation.choice), (one.kind, &one.choice));
    let rest = operation.target.strip_prefix(&one.target).unwrap();
    assert_eq!(
        rest,
        format!("5:write71:{REVISION}6:read_a71:{REVISION}"),
        "each text after its length, in the service's order"
    );
    // One tool of a batch is approved by the very same operation.
    let alone = Batch {
        tools: vec![("read_b".into(), REVISION.into())],
        ..batch.clone()
    };
    assert_eq!(alone.operation(), one);
    // Names and revisions run together never read alike.
    let named = |tools: [(&str, &str); 2]| {
        let tools = tools.map(|(name, revision)| (name.to_owned(), revision.to_owned()));
        let batch = Batch {
            tools: tools.into(),
            ..batch.clone()
        };
        batch.operation()
    };
    assert_ne!(
        named([("a", "bc"), ("d", "e")]),
        named([("ab", "c"), ("d", "e")])
    );
    assert_ne!(
        named([("a", "1"), ("b", "2")]),
        named([("b", "2"), ("a", "1")])
    );
    assert_eq!(
        batch.deadline(),
        super::super::write::Deadline::Confirmation
    );
}

#[test]
fn a_changed_row_loses_its_tick_says_so_and_ends_every_press_drawn_before() {
    type Change = (&'static str, fn(&mut Tool));
    let changes: [Change; 4] = [
        ("revision", |tool| tool.revision = LATER.into()),
        ("title", |tool| tool.title.push('!')),
        ("description", |tool| tool.description = None),
        ("label", |tool| tool.label = Label::Destructive),
    ];
    for (what, change) in changes {
        let (mut shared, mut review) = opened(sample());
        let drawn = review.revision();
        assert_eq!(row(&review, "read_a").why(), NEW);
        relist(&mut shared, "d2", sample_with("read_a", change));
        // Before the dialog has heard of the new list, its press is no good
        // either.
        assert_eq!(review.check(&shared, drawn), None, "{what}");
        assert_eq!(review.follow(&shared), Followed::Changed, "{what}");
        let changed = row(&review, "read_a");
        assert!(!changed.ticked && changed.changed, "{what}");
        assert_eq!(changed.why(), CHANGED_NOW);
        assert_eq!(
            ticked(&review),
            ["read_b", "write"],
            "{what}: the rest stay"
        );
        assert_eq!(review.check(&shared, drawn), None, "{what}: a held press");
        assert_eq!(sends(&review, &shared).unwrap(), ["read_b", "write"]);
        // Ticked again on purpose, it goes at the values shown now.
        review.toggle(&Place::Tool("read_a".into()));
        let batch = review.check(&shared, review.revision()).unwrap();
        let sent = batch.tools.iter().find(|(name, _)| name == "read_a");
        assert_eq!(sent.unwrap().1, row(&review, "read_a").tool.revision);
    }
}

#[test]
fn a_list_read_again_unchanged_keeps_the_ticks_and_the_press() {
    let (mut shared, mut review) = opened(sample());
    review.toggle(&Place::Tool("remove".into()));
    let drawn = review.revision();
    shared.frame("d2");
    assert!(!review.ready(&shared), "the list isn't known to be current");
    relist(&mut shared, "d2", sample());
    assert_eq!(review.follow(&shared), Followed::Same);
    assert!(review.check(&shared, drawn).is_some());
}

#[test]
fn a_tool_approved_elsewhere_leaves_and_a_new_one_comes_unticked() {
    let (mut shared, mut review) = opened(sample());
    let mut tools = sample_with("read_b", |tool| {
        tool.status = Status::Active;
        tool.held_reason = None;
    });
    tools.push(held("read_c", Label::Read));
    relist(&mut shared, "d2", tools);
    assert_eq!(review.follow(&shared), Followed::Changed);
    assert_eq!(ticked(&review), ["write", "read_a"]);
    assert!(!row(&review, "read_c").ticked);
    assert_eq!(row(&review, "read_c").why(), NEW);
    assert_eq!(review.mark(Label::Read), Mark::Part);
}

#[test]
fn the_dialog_is_over_with_its_list_its_connection_or_its_last_tool() {
    // The connection no window shows any longer.
    let (mut shared, mut review) = opened(sample());
    shared.demand(&[]);
    assert_eq!(review.follow(&shared), Followed::Gone);
    // A list that couldn't be read.
    let (mut shared, mut review) = opened(sample());
    shared.frame("d2");
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some("d2"));
    answer(&mut shared, Err(ListError::Unread));
    assert_eq!(review.follow(&shared), Followed::Gone);
    // Nothing left to approve.
    let (mut shared, mut review) = opened(sample());
    relist(
        &mut shared,
        "d2",
        vec![tool("search", Status::Active, None)],
    );
    assert_eq!(review.follow(&shared), Followed::Gone);
}

/// Sends the approval the button asks for now.
fn send(shared: &mut Shared, review: &mut Review) -> Stamp {
    let batch = review.check(shared, review.revision()).unwrap();
    let sent = shared.send_batch(&batch).unwrap();
    review.went(sent);
    sent
}

fn refused(refusal: Refusal, tool: Option<&str>) -> Refused {
    Refused {
        refusal,
        tool: tool.map(str::to_owned),
    }
}

#[test]
fn while_the_approval_is_out_nothing_else_goes_and_the_ticks_stand_still() {
    let (mut shared, mut review) = opened(sample());
    let sent = send(&mut shared, &mut review);
    assert!(review.waiting() && review.sent(sent));
    assert!(!review.ready(&shared));
    assert_eq!(review.check(&shared, review.revision()), None);
    assert!(!review.toggle(&Place::Group(Label::Destructive)));
    // The one tool's own review can't send either.
    assert!(!shared.view(&target()).unwrap().live("read_a"));
    assert!(shared.view(&target()).unwrap().live("search"));
    assert!(!shared.view(&target()).unwrap().all_live());
    // A list read meanwhile changes nothing until the answer.
    relist(
        &mut shared,
        "d2",
        sample_with("read_a", |t| t.revision = LATER.into()),
    );
    assert_eq!(review.follow(&shared), Followed::Same);
    assert_eq!(ticked(&review), ["read_b", "write", "read_a"]);
}

#[test]
fn cancelling_the_check_keeps_every_tick_and_says_nothing() {
    let (mut shared, mut review) = opened(sample());
    review.toggle(&Place::Tool("remove".into()));
    let before = ticked(&review).join(" ");
    let sent = send(&mut shared, &mut review);
    let declined = refused(Refusal::Declined, None);
    assert!(shared.batch_settled(sent, &Err(declined.clone())));
    review.refused(&declined);
    assert_eq!(ticked(&review).join(" "), before);
    assert_eq!(review.said(), None);
    assert!(!review.waiting());
    // The tools stay locked until the list read after the answer.
    assert!(!review.ready(&shared));
    answer(&mut shared, Ok(listed(sample())));
    assert_eq!(review.follow(&shared), Followed::Same);
    assert!(review.ready(&shared));
    assert_eq!(ticked(&review).join(" "), before);
}

#[test]
fn a_refusal_marks_the_tool_it_names_and_the_next_list_marks_the_others() {
    let (mut shared, mut review) = opened(sample());
    let sent = send(&mut shared, &mut review);
    let changed = refused(Refusal::RevisionChanged, Some("read_a"));
    shared.batch_settled(sent, &Err(changed.clone()));
    review.refused(&changed);
    assert_eq!(
        review.said(),
        Some("The tool changed during approval. Review the current version before approving it.")
    );
    assert_eq!(ticked(&review), ["read_b", "write"]);
    assert_eq!(row(&review, "read_a").why(), CHANGED_NOW);
    // The service names one tool, but another had changed too.
    let mut tools = sample_with("read_a", |tool| tool.revision = LATER.into());
    tools
        .iter_mut()
        .find(|t| t.name == "write")
        .unwrap()
        .revision = LATER.into();
    answer(&mut shared, Ok(listed(tools)));
    assert_eq!(review.follow(&shared), Followed::Changed);
    assert_eq!(ticked(&review), ["read_b"]);
    assert_eq!(row(&review, "write").why(), CHANGED_NOW);
    let notice = |tool| shared.view(&target()).unwrap().notice(tool);
    assert_eq!(notice("read_a"), review.said(), "its own row says why");
    assert_eq!(notice("write"), None);
}

#[test]
fn a_lost_answer_reads_the_list_again_and_sends_nothing_by_itself() {
    let (mut shared, mut review) = opened(sample());
    let sent = send(&mut shared, &mut review);
    let lost = refused(Refusal::Unconfirmed, None);
    shared.batch_settled(sent, &Err(lost.clone()));
    review.refused(&lost);
    assert_eq!(
        review.said(),
        Some("The change couldn\u{2019}t be confirmed.")
    );
    assert_eq!(review.check(&shared, review.revision()), None);
    // It had been approved after all: only the others are left to review.
    let on = |tool: Tool| match tool.label {
        Label::Read | Label::Write => Tool {
            status: Status::Active,
            held_reason: None,
            not_offered: None,
            ..tool
        },
        _ => tool,
    };
    let tools = sample().into_iter().map(on).collect();
    answer(&mut shared, Ok(listed(tools)));
    assert_eq!(review.follow(&shared), Followed::Changed);
    assert_eq!(
        words(&review),
        [DESTRUCTIVE, "remove", NOT_CLASSIFIED, "odd"]
    );
    assert_eq!(review.ticked(), 0);
}

#[test]
fn a_second_approval_waits_for_the_first_whichever_way_it_is_asked_for() {
    let (mut shared, mut review) = opened(sample());
    let single = Write {
        target: target(),
        tool: "write".into(),
        revision: REVISION.into(),
        action: Action::Approve,
    };
    let batch = review.check(&shared, review.revision()).unwrap();
    let sent = shared.send(&single).unwrap();
    assert!(!review.ready(&shared), "one of its tools is being changed");
    assert_eq!(shared.send_batch(&batch), None);
    shared.settled(sent, Err(Refusal::Declined));
    answer(&mut shared, Ok(listed(sample())));
    review.follow(&shared);
    send(&mut shared, &mut review);
    assert_eq!(shared.send(&single), None);
}

#[test]
fn the_keyboard_walks_groups_and_tools_opens_a_description_and_keeps_its_tool() {
    let (mut shared, mut review) = opened(sample());
    let at = |review: &Review| review.at(&review.lines());
    assert_eq!(at(&review), Some(0), "on the first group");
    assert_eq!(review.go(Step::Up), Some(0));
    assert!(!review.show_here(true), "a group has no description");
    assert_eq!(review.go(Step::Down), Some(1));
    assert!(review.show_here(true) && review.is_open("read_b"));
    assert!(!review.show_here(true));
    assert!(review.show_here(false) && !review.is_open("read_b"));
    assert!(review.toggle_here());
    assert_eq!(ticked(&review), ["write", "read_a"]);
    assert_eq!(review.go(Step::Last), Some(8));
    assert_eq!(review.go(Step::Down), Some(8));
    assert_eq!(review.go(Step::First), Some(0));
    // A tool whose label changes moves to another group with the keyboard.
    review.go_to(&Place::Tool("read_a".into()));
    relist(
        &mut shared,
        "d2",
        sample_with("read_a", |tool| tool.label = Label::Unclassified),
    );
    review.follow(&shared);
    assert_eq!(at(&review), Some(8));
    assert_eq!(words(&review)[8], "read_a");
}

#[test]
fn the_words_for_counts_and_holds() {
    assert_eq!(
        notice(135),
        "135 tools need your approval. Fonsos can\u{2019}t use them yet."
    );
    assert_eq!(approve_words(123), "Approve 123 tools");
    assert_eq!(approve_words(1), "Approve 1 tool");
    assert_eq!(approve_words(0), "Approve tools");
    let changed = Row {
        tool: tool("a", Status::Held, Some(HeldReason::Changed)),
        ticked: false,
        changed: false,
    };
    assert_eq!(changed.why(), "Changed");
    let mut long = changed.clone();
    long.tool.description = Some("\n  \n First line. \nSecond line.".into());
    assert_eq!(long.first_line(), Some("First line."));
    long.tool.description = Some(" \n ".into());
    assert_eq!(long.first_line(), None);
}
