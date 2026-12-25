use serde_json::{Value, json};

use super::super::comparison;
use super::*;

fn study_shared(website: u64) -> Value {
    json!({
        "billing": {"day_usd": 10, "month_usd": 20},
        "website": {"day_usd": website, "month_usd": 12},
        "design": {"day_usd": 7, "month_usd": 18}
    })
}

fn study_local() -> Value {
    json!({
        "billing": {"day_usd": 15, "month_usd": 20},
        "website": {"day_usd": 5, "month_usd": 12},
        "design": {"day_usd": 7, "month_usd": 18}
    })
}

fn named(id: &str, name: &str, about: Option<&str>) -> Named {
    Named {
        id: id.into(),
        name: name.into(),
        about: about.map(str::to_owned),
        provider: None,
    }
}

fn studio() -> Vec<Named> {
    vec![
        named("billing", "Billing", Some("Studio")),
        named("website", "Website", Some("Studio")),
        named("design", "Design", Some("Studio")),
    ]
}

fn labels(comparison: &Comparison) -> Labels {
    Labels::new(
        Category::Project,
        &studio(),
        comparison.rows.iter().map(|row| row.id.as_str()),
    )
}

fn sides(category: Category) -> [Side; 2] {
    [Side::new(category, None), Side::new(category, None)]
}

fn lines(table: &Table) -> Vec<(String, String, String, bool)> {
    table
        .lines
        .iter()
        .map(|line| {
            (
                line.label.clone(),
                line.cells[0].clone(),
                line.cells[1].clone(),
                line.strong,
            )
        })
        .collect()
}

fn line(label: &str, before: &str, after: &str, strong: bool) -> (String, String, String, bool) {
    (label.into(), before.into(), after.into(), strong)
}

#[test]
fn the_pictured_copy_says_the_study_words_and_lists_every_entry() {
    let shared = study_shared(5);
    let local = study_local();
    let compared = comparison(Some(&shared), Some(&local), None, true);
    let labels = labels(&compared);
    let said = copy(
        Category::Project,
        &labels,
        &compared,
        sides(Category::Project),
        None,
    );
    assert_eq!(said.title, "Use local project budgets?");
    assert_eq!(said.headline, "Billing goes from $10 to $15 a day.");
    assert_eq!(
        said.about,
        "This computer will copy all three shared project budgets, then change Billing\u{2019}s \
         daily limit. No other computer will change."
    );
    assert_eq!(
        said.table.head,
        ["Project \u{b7} Studio", "Shared now", "On this computer"]
    );
    assert_eq!(
        lines(&said.table),
        [
            line("Billing \u{b7} daily", "$10.00", "$15.00", true),
            line("Billing \u{b7} monthly", "$20.00", "$20.00", false),
            line(
                "Website \u{b7} daily / monthly",
                "$5 / $12",
                "$5 / $12",
                false
            ),
            line(
                "Design \u{b7} daily / monthly",
                "$7 / $18",
                "$7 / $18",
                false
            ),
        ]
    );
    let note = said.note.unwrap();
    assert_eq!(note.lead, "All projects will use local limits.");
    assert_eq!(
        note.rest,
        "This computer won\u{2019}t follow new or updated shared project budgets until you \
         switch back."
    );
    assert_eq!(controls(Kind::SharedCopy), ["Back", "Use local budgets"]);
    assert_eq!(
        foot_line(&labels, &compared, sides(Category::Project)).as_deref(),
        Some("Billing \u{b7} Daily limit: $10.00 \u{2192} $15.00")
    );
}

#[test]
fn a_fresh_copy_names_what_the_shared_list_changed_since() {
    let since = comparison(Some(&study_shared(5)), Some(&study_shared(6)), None, false);
    let mut local = study_local();
    local["website"]["day_usd"] = json!(6);
    let compared = comparison(Some(&study_shared(6)), Some(&local), None, true);
    let labels = labels(&compared);
    let said = copy(
        Category::Project,
        &labels,
        &compared,
        sides(Category::Project),
        Some(&since),
    );
    assert_eq!(said.headline, "Billing goes from $10 to $15 a day.");
    assert_eq!(
        said.about,
        "This copy includes the new $6 daily limit for Website. No other computer will change."
    );
    assert_eq!(
        lines(&said.table)[2],
        line(
            "Website \u{b7} daily / monthly",
            "$6 / $12",
            "$6 / $12",
            false
        )
    );
}

#[test]
fn the_pictured_restore_lists_only_changes_and_counts_the_rest() {
    let local = study_local();
    let shared = study_shared(6);
    let compared = comparison(Some(&local), Some(&shared), None, false);
    let whole = comparison(Some(&local), Some(&shared), None, true);
    let labels = labels(&whole);
    let said = restore(
        Category::Project,
        &labels,
        &compared,
        Some(&whole),
        sides(Category::Project),
        true,
    );
    assert_eq!(said.title, "Use shared project budgets?");
    assert_eq!(said.headline, "Two daily limits will change here.");
    assert_eq!(
        said.about,
        "This computer will discard its local project budgets and follow current and future \
         shared limits for every project."
    );
    assert_eq!(
        said.table.head,
        ["Project \u{b7} Studio", "On this computer", "Shared now"]
    );
    assert_eq!(
        lines(&said.table),
        [
            line("Billing \u{b7} daily", "$15.00", "$10.00", true),
            line("Website \u{b7} daily", "$5.00", "$6.00", true),
        ]
    );
    assert_eq!(
        said.footnote.as_deref(),
        Some(
            "Design and all monthly limits have the same amounts. Other budget categories \
             won\u{2019}t change."
        )
    );
    assert_eq!(controls(Kind::Restore), ["Cancel", "Use shared budgets"]);
    // Within a longer review, the other categories may change.
    let mixed = restore(
        Category::Project,
        &labels,
        &compared,
        Some(&whole),
        sides(Category::Project),
        false,
    );
    assert_eq!(
        mixed.footnote.as_deref(),
        Some("Design and all monthly limits have the same amounts.")
    );
}

#[test]
fn equal_amounts_never_say_a_limit_changes() {
    let shared = study_shared(5);
    let compared = comparison(Some(&shared), Some(&shared), None, true);
    let said = copy(
        Category::Project,
        &labels(&compared),
        &compared,
        sides(Category::Project),
        None,
    );
    assert_eq!(said.headline, AMOUNTS_MATCH);
    assert_eq!(
        said.about,
        "This computer will copy all three shared project budgets. No other computer will change."
    );
    assert!(lines(&said.table).iter().all(|line| !line.3));
    let back = restore(
        Category::Project,
        &labels(&compared),
        &comparison(Some(&shared), Some(&shared), None, false),
        Some(&compared),
        sides(Category::Project),
        true,
    );
    assert_eq!(back.headline, ALREADY_MATCH);
    assert!(back.table.lines.is_empty());
}

#[test]
fn several_changes_are_counted_by_value_not_by_field() {
    let shared = study_shared(5);
    let mut local = study_local();
    local["website"]["month_usd"] = json!(30);
    local["design"]["month_usd"] = json!(18.0);
    let compared = comparison(Some(&shared), Some(&local), None, true);
    let said = copy(
        Category::Project,
        &labels(&compared),
        &compared,
        sides(Category::Project),
        None,
    );
    // The month is the same amount spelled as a decimal.
    assert_eq!(said.headline, "Two limits will change here.");
    assert!(
        said.about
            .ends_with(", then change two limits. No other computer will change.")
    );
}

#[test]
fn amounts_keep_every_digit_and_missing_periods_are_never_zero() {
    assert_eq!(dollars(&json!(10), true), "$10");
    assert_eq!(dollars(&json!(10), false), "$10.00");
    assert_eq!(dollars(&json!(10.5), true), "$10.50");
    assert_eq!(dollars(&json!(5.125), false), "$5.125");
    assert_eq!(dollars(&json!(1234.5), false), "$1,234.50");
    let shared = json!({"ops": {"day_usd": 5.125}});
    let local = json!({"ops": {}});
    let compared = comparison(Some(&shared), Some(&local), None, true);
    let names = [named("ops", "Ops", None)];
    let labels = Labels::new(Category::SignIn, &names, ["ops"]);
    let said = copy(
        Category::SignIn,
        &labels,
        &compared,
        sides(Category::SignIn),
        None,
    );
    assert_eq!(said.headline, "Ops goes from $5.125 to no limit a day.");
    assert_eq!(
        lines(&said.table),
        [line("Ops \u{b7} daily", "$5.125", "No limit", true)]
    );
    assert_eq!(said.table.head[0], "Sign-in");
}

#[test]
fn an_alfonso_without_its_own_period_uses_the_default() {
    let shared = json!({"a1": {"day_usd": 8}});
    let local = json!({"a1": {}});
    let compared = comparison(Some(&shared), Some(&local), None, true);
    let names = [named("a1", "Clio", None)];
    let labels = Labels::new(Category::Alfonso, &names, ["a1"]);
    let known = [
        Side::new(Category::Alfonso, Some((Some(400), None))),
        Side::new(Category::Alfonso, Some((Some(400), None))),
    ];
    let said = copy(Category::Alfonso, &labels, &compared, known, None);
    assert_eq!(said.headline, "Clio goes from $8 to the default a day.");
    assert_eq!(
        lines(&said.table),
        [line(
            "Clio \u{b7} daily",
            "$8.00",
            "Use the default \u{b7} $4.00",
            true
        )]
    );
    let unknown = copy(
        Category::Alfonso,
        &labels,
        &compared,
        sides(Category::Alfonso),
        None,
    );
    assert_eq!(lines(&unknown.table)[0].2, "Use the default");
    assert!(!format!("{said:?}{unknown:?}").contains("No limit"));
    assert_eq!(said.title, "Use local Fonso budgets?");
    assert_eq!(said.note.unwrap().lead, "All Fonsos will use local limits.");
}

#[test]
fn empty_entries_and_added_entries_keep_their_lines() {
    let shared = json!({"billing": {}});
    let local = json!({"billing": {}, "website": {}});
    let compared = comparison(Some(&shared), Some(&local), None, true);
    let said = copy(
        Category::Project,
        &labels(&compared),
        &compared,
        sides(Category::Project),
        None,
    );
    assert_eq!(
        lines(&said.table),
        [
            line("Billing", "No limit", "No limit", false),
            line("Website", "No limit", "No limit", false),
        ]
    );
    assert_eq!(changed(&compared).len(), 1, "the added entry is a change");
    assert_eq!(
        said.about,
        "This computer will copy the one shared project budget, then change Website\u{2019}s \
         budget. No other computer will change."
    );
}

#[test]
fn labels_tell_duplicates_apart_and_number_unnamed_entries_by_id() {
    let names = [
        named("p1", "Billing", Some("Studio")),
        named("p2", "Billing", Some("Labs")),
        named("p3", "Billing", Some("Labs")),
        named("p4", "Website", Some("Studio")),
    ];
    let labels = Labels::new(
        Category::Project,
        &names,
        ["zz", "p3", "p1", "p2", "aa", "p4"],
    );
    assert_eq!(labels.name("p1"), "Billing (Studio)");
    assert_eq!(labels.name("p2"), "Billing (Labs)");
    assert_eq!(labels.name("p3"), "Billing (Labs) (2)");
    assert_eq!(labels.name("p4"), "Website");
    assert_eq!(labels.name("aa"), "Unnamed project 1");
    assert_eq!(labels.name("zz"), "Unnamed project 2");
    // The column names a workspace only when every entry shares it.
    assert_eq!(labels.head(), "Project");
    let one = Labels::new(Category::Project, &names, ["p1", "p4"]);
    assert_eq!(one.head(), "Project \u{b7} Studio");
}

#[test]
fn the_page_lines_say_the_study_words() {
    assert_eq!(
        explanation(Category::Project, false, false).words(),
        "Shared. This computer follows changes to project budgets."
    );
    assert_eq!(
        explanation(Category::Project, false, true).words(),
        "Shared. Editing one project here makes all project budgets local."
    );
    assert_eq!(
        explanation(Category::Project, true, false).words(),
        "Set here. Shared changes to project budgets don\u{2019}t apply on this computer."
    );
    assert_eq!(
        restore_control(Category::SignIn),
        "Use shared sign-in budgets\u{2026}"
    );
    assert_eq!(
        copy_lead(Category::Project),
        "Other project limits will be copied as they are."
    );
    let local = json!({"day_usd": 15, "month_usd": 20});
    let shared = json!({"day_usd": 10, "month_usd": 20});
    assert_eq!(
        shared_detail(Category::Project, Some(&local), Some(&shared)).as_deref(),
        Some("Shared: $10/day")
    );
    assert_eq!(
        shared_detail(Category::Project, Some(&local), Some(&local)),
        None
    );
    assert_eq!(
        shared_detail(Category::Project, Some(&local), None).as_deref(),
        Some("Shared: no daily limit, no monthly limit")
    );
    assert_eq!(
        shared_detail(
            Category::Alfonso,
            Some(&local),
            Some(&json!({"month_usd": 20}))
        )
        .as_deref(),
        Some("Shared: default daily limit")
    );
}
