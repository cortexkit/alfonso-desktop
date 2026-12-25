use super::*;

fn row(id: &str) -> RowId {
    RowId {
        module: "plexus".into(),
        id: id.into(),
    }
}

fn sentence(words: &str) -> Sentence {
    Sentence {
        words: words.into(),
        who: Some(Who::Fonsos(vec!["cedar".into()])),
        service: None,
    }
}

/// The words of a dialog's first group.
fn words(view: &ReviewView) -> Vec<&str> {
    view.groups[0]
        .sentences
        .iter()
        .map(|sentence| sentence.words.as_str())
        .collect()
}

fn record(digest: &str, ids: &[&str]) -> Record {
    Record {
        digest: digest.into(),
        rows: ids
            .iter()
            .map(|id| (row(id), sentence(&format!("Cedar may use {id}"))))
            .collect(),
        computers: Computers {
            names: vec!["studio".into(), "laptop".into()],
            unknown: 0,
            asked: "studio".into(),
        },
    }
}

/// Four waiting rows, the last two in one record.
fn waiting() -> Everywhere {
    let pair = record("c", &["Notion", "Linear"]);
    Everywhere {
        computer: None,
        rows: [
            (row("Gmail"), Known::Waiting(record("a", &["Gmail"]))),
            (row("Slack"), Known::Waiting(record("b", &["Slack"]))),
            (row("Notion"), Known::Waiting(pair.clone())),
            (row("Linear"), Known::Waiting(pair)),
        ]
        .into(),
        services: BTreeMap::new(),
    }
}

#[test]
fn a_row_is_confirmed_with_the_whole_record_it_belongs_to() {
    let page = waiting();
    let one = page.review(Asks::Confirm, &[row("Gmail")]).unwrap().view();
    assert_eq!(one.title, "Confirm this permission?");
    assert_eq!(one.after, Some("It then counts on all of these computers."));
    assert_eq!(one.together, None);

    let more = page.review(Asks::Confirm, &[row("Notion")]).unwrap().view();
    assert_eq!(more.title, "Confirm 2 permissions?");
    assert_eq!(more.together, Some("These belong together."));
    assert_eq!(
        words(&more),
        ["Cedar may use Notion", "Cedar may use Linear"]
    );
    // Both rows of the record pressed: nothing stands there unasked, and
    // the record stands there once.
    let both = [row("Notion"), row("Linear")];
    let both = page.review(Asks::Confirm, &both).unwrap().view();
    assert_eq!(both.title, "Confirm 2 permissions?");
    assert_eq!(both.together, None);
}

#[test]
fn changed_records_leave_and_the_dialog_says_how_many() {
    let page = waiting();
    let all: Vec<RowId> = page.rows.keys().cloned().collect();
    let mut review = page.review(Asks::Confirm, &all).unwrap();
    assert_eq!(review.view().title, "Confirm 4 permissions?");
    review.leave_out(&[row("Linear")]);
    let view = review.view();
    assert_eq!(view.title, "Confirm 2 permissions?");
    assert_eq!(
        view.changed.as_deref(),
        Some("2 of them changed meanwhile and aren\u{2019}t in here any more.")
    );
    assert_eq!(view.button, Some("Confirm"));
    review.leave_out(&all);
    let view = review.view();
    assert_eq!(view.title, "Confirm 4 permissions?");
    assert_eq!(
        view.changed.as_deref(),
        Some("All of them changed meanwhile. Nothing was signed.")
    );
    assert!(view.groups.is_empty() && view.button.is_none() && view.after.is_none());
}

#[test]
fn permissions_on_other_computers_stand_apart() {
    let mut page = waiting();
    let mut elsewhere = record("b", &["Slack"]);
    elsewhere.computers.names.pop();
    page.rows.insert(row("Slack"), Known::Waiting(elsewhere));
    let all = [row("Gmail"), row("Slack"), row("Notion")];
    let groups = page.review(Asks::Confirm, &all).unwrap().view().groups;
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].computers, "studio and laptop");
    assert_eq!(groups[0].sentences.len(), 3);
    assert_eq!(groups[1].computers, "studio");
}

#[test]
fn a_dialog_opens_only_for_the_rows_it_is_for() {
    let mut page = waiting();
    page.rows
        .insert(row("Outlook"), no("n", &["Outlook"], Some("Juniper")));
    assert!(page.review(Asks::AllowAgain, &[row("Gmail")]).is_none());
    assert!(page.review(Asks::Confirm, &[row("Outlook")]).is_none());
    assert!(page.review(Asks::Confirm, &[row("gone")]).is_none());
    let lift = page.review(Asks::AllowAgain, &[row("Outlook")]).unwrap();
    let view = lift.view();
    assert_eq!(view.title, "Let Juniper ask again?");
    assert_eq!(
        view.groups[0].computers,
        "This \u{201c}no\u{201d} goes away on studio and laptop. Juniper will ask you the next \
         time."
    );
    assert_eq!(view.button, Some("Allow again"));
    assert_eq!(view.after, None);
    assert!(page.is_no(&row("Outlook")) && !page.is_no(&row("Gmail")));
}

fn no(digest: &str, ids: &[&str], fonso: Option<&str>) -> Known {
    Known::No {
        record: record(digest, ids),
        fonso: fonso.map(str::to_owned),
    }
}

#[test]
fn a_no_for_several_fonsos_lets_them_ask_again() {
    let mut page = waiting();
    page.rows.insert(row("all"), no("n", &["all"], None));
    let view = page.review(Asks::AllowAgain, &[row("all")]).unwrap().view();
    assert_eq!(view.title, "Let these Fonsos ask again?");
    assert_eq!(
        view.groups[0].computers,
        "This \u{201c}no\u{201d} goes away on studio and laptop. They will ask you the next time."
    );
}

fn listed(ids: &[String]) -> List {
    use crate::panes::permissions::Card;
    let rows = ids
        .iter()
        .enumerate()
        .map(|(index, id)| Row {
            index,
            reached: false,
            subject: id.clone(),
            danger: None,
            refusal: None,
            scope: String::new(),
            detail: String::new(),
            unchecked: None,
            status: None,
            revoke: None,
            standing: None,
            service: None,
            installed_module: None,
            shared: Some(SharedRow::Card(Box::new(Card {
                identity: Identity {
                    module: "plexus".into(),
                    id: id.clone(),
                    grant_id: id.clone(),
                    record_digest: id.clone(),
                    row_key: id.clone(),
                    occurrence: 0,
                },
                summary: "1 of 2 computers confirmed".into(),
                confirmed: Some((1, 2)),
                historical: false,
                note: None,
                computers: Vec::new(),
                notes: Vec::new(),
                incomplete: false,
                scopes: None,
                message: None,
                starts_unfolded: false,
            }))),
        })
        .collect();
    List {
        count: ids.len().to_string(),
        confirm: None,
        saved: Vec::new(),
        missing: Vec::new(),
        given: vec![HolderGroup {
            name: "Cedar".into(),
            agent: None,
            installed_module: false,
            everyone: false,
            rows,
            notices: Vec::new(),
        }],
        workers: None,
        empty: None,
        stale: None,
    }
}

#[test]
fn more_than_one_waiting_row_gets_one_line_for_at_most_thirty_two() {
    let ids: Vec<String> = (0..40).map(|n| format!("row {n}")).collect();
    let page = |count: usize| Everywhere {
        computer: Some("studio".into()),
        rows: ids[..count]
            .iter()
            .map(|id| (row(id), Known::Waiting(record(id, &[id]))))
            .collect(),
        services: BTreeMap::new(),
    };
    let mut list = listed(&ids);
    page(1).mark(&mut list);
    assert_eq!(list.confirm, None);
    assert_eq!(
        list.given[0].rows[0].standing,
        Some(Standing::Waiting {
            line: "Needs your confirmation on studio".into(),
            computers: "1 of 2 confirmed".into(),
        })
    );
    page(4).mark(&mut list);
    let confirm = list.confirm.take().unwrap();
    assert_eq!(
        confirm.line,
        "4 permissions need your confirmation on studio"
    );
    assert_eq!(confirm.button, "Confirm all\u{2026}");
    page(40).mark(&mut list);
    let confirm = list.confirm.take().unwrap();
    assert_eq!(
        confirm.line,
        "40 permissions need your confirmation on studio"
    );
    assert_eq!(confirm.button, "Confirm the first 32\u{2026}");
    assert_eq!(confirm.rows.len(), 32);
    assert_eq!(confirm.rows[0], row("row 0"));
}

#[test]
fn a_stopped_row_names_its_no_only_while_that_row_is_listed() {
    let no = Record {
        rows: vec![(
            row("no"),
            Sentence {
                who: Some(Who::Everyone),
                ..sentence("No Fonso may use Gmail.")
            },
        )],
        ..record("n", &[])
    };
    let page = Everywhere {
        computer: None,
        rows: [
            (
                row("no"),
                Known::No {
                    record: no,
                    fonso: None,
                },
            ),
            (row("Gmail"), Known::Stopped(row("no"))),
        ]
        .into(),
        services: [(row("Gmail"), "@cortexkit/plugin-google-gmail".to_owned())].into(),
    };
    let mut both = listed(&["Gmail".into(), "no".into()]);
    page.mark(&mut both);
    assert_eq!(
        both.given[0].rows[0].standing,
        Some(Standing::Stopped {
            line: "Stopped by \u{201c}No Fonso may use Gmail.\u{201d}".into(),
            by: row("no")
        })
    );
    assert_eq!(both.given[0].rows[1].standing, Some(Standing::No));
    assert!(both.given[0].everyone, "the no is for every Fonso");
    let service = |at: usize| both.given[0].rows[at].service.as_deref();
    assert_eq!(service(0), Some("@cortexkit/plugin-google-gmail"));
    assert_eq!(service(1), None);
    let mut alone = listed(&["Gmail".into()]);
    page.mark(&mut alone);
    assert_eq!(alone.given[0].rows[0].standing, None);
}

#[test]
fn a_waiting_rows_line_also_says_how_many_computers_have_it() {
    let mut list = listed(&["Gmail".into()]);
    let page = waiting();
    page.mark(&mut list);
    let standing = list.given[0].rows[0].standing.clone().unwrap();
    assert_eq!(
        standing.spoken(false).as_deref(),
        Some("Needs your confirmation on this computer, 1 of 2 confirmed, collapsed")
    );
    // While a removal is on its way the line says that instead of a count.
    if let Some(SharedRow::Card(card)) = &mut list.given[0].rows[0].shared {
        card.summary = "Removal pending".into();
        card.confirmed = None;
    }
    page.mark(&mut list);
    assert_eq!(
        list.given[0].rows[0].standing,
        Some(Standing::Waiting {
            line: "Needs your confirmation on this computer".into(),
            computers: "Removal pending".into(),
        })
    );
    assert_eq!(Standing::No.spoken(false), None);
}
