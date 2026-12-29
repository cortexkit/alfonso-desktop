//! Panels, chats, the parts of a task, and settings that are locked.

use super::super::control::segment_part;
use super::super::models::{FOLD, rule_part};
use super::super::panel::reviewers_part;
use super::*;

#[test]
fn a_panel_shows_its_seats_and_takes_a_number_within_its_limits() {
    let page = page_with(|page| {
        let panel = &mut row(page, "tasks", RESEARCH)["panels"][0];
        panel["wanted"]["max"] = json!(4);
    });
    let mut rt = opened(RESEARCH, &page);
    for said in [
        "Audit",
        "Reviewer 1",
        "Claude Opus 5.6",
        "Anthropic \u{b7} Extra high thinking",
        "Reviewer 3",
        "Empty",
        "No other maker has an allowed model that is good enough and has quota.",
    ] {
        assert!(says(&rt, said), "{said}");
    }
    assert!(!says(&rt, "Reviewer 4"));
    let number = reviewers_part(0);
    assert_eq!(spoken(&rt, &number), "Audit, Reviewers: 3");
    press(&mut rt, &number);
    assert!(labelled(&rt, "1").is_some() && labelled(&rt, "4").is_some());
    assert!(labelled(&rt, "5").is_none());
    choose(&mut rt, 2);
    assert_eq!(changes(&mut rt), Vec::<Value>::new(), "there are three");
    press(&mut rt, &number);
    choose(&mut rt, 1);
    assert_eq!(spoken(&rt, &number), "Audit, Reviewers: 2");
    assert_eq!(
        answered(&mut rt, &page),
        json!({"kind": "panel_seats", "task": RESEARCH, "class": "audit", "wanted": 2})
    );

    // The models with the same choices and the same fold.
    assert!(draws(&rt, &part(&rt, &rule_part(OPUS))));
    press(&mut rt, FOLD);
    press(&mut rt, &rule_part(SOL));
    choose(&mut rt, 0);
    assert_eq!(
        changes(&mut rt),
        [
            json!({"kind": "rule", "target": {"model": SOL}, "task": RESEARCH,
                "state": "automatic"})
        ]
    );
}

#[test]
fn a_panel_says_its_repeated_vacancy_reason_once_below_the_empty_seats() {
    let page = page_with(|page| {
        row(page, "tasks", RESEARCH)["panels"][0]["wanted"]["value"] = json!(4);
    });
    let rt = opened(RESEARCH, &page);
    let elements = rt.elements();
    let said = |words| {
        elements
            .iter()
            .filter(move |e| !e.exiting && e.text.as_deref() == Some(words))
    };
    let empty: Vec<_> = said("Empty").collect();
    assert_eq!(empty.len(), 2);
    let reasons: Vec<_> =
        said("No other maker has an allowed model that is good enough and has quota.").collect();
    let [reason] = reasons.as_slice() else {
        panic!("the panel should show the reason once")
    };
    for seat in empty {
        assert!(reason.rect[1] >= seat.rect[1] + seat.rect[3]);
    }
}

#[test]
fn chats_keep_their_models_and_lead_to_the_models_tab() {
    let mut rt = opened(CHATS, &sample(PAGE));
    assert!(says(&rt, words::CHAT) && says(&rt, words::CHAT_ABOUT));
    assert!(!draws(&rt, &part(&rt, MODE)));
    press(&mut rt, LISTED);
    assert_eq!(
        super::super::super::shown(&rt.state, FIRST),
        Some(Tab::Models)
    );
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
}

#[test]
fn a_part_opens_like_a_task_and_all_tasks_leads_back() {
    let mut rt = opened(RESEARCH, &page_with(with_child));
    let child = child_part(CHILD);
    assert_eq!(spoken(&rt, &child), "Summary writer, Automatic");
    focus(&mut rt, &child);
    push_with(&mut rt, Key::Enter, Mods::default());
    assert_eq!(at(&rt), Some(CHILD));
    assert!(!says(&rt, words::PARTS_OF_TASK));
    in_window(&mut rt, FIRST, |s, tx| {
        let pane = crate::panes::settings::settings_pane(s, FIRST).unwrap();
        go_to_tasks(s, pane, tx);
    });
    assert_eq!(at(&rt), None);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
}

/// Each locked setting says why and takes no press. The others beside it
/// stay live.
#[test]
fn locked_and_fixed_settings_say_why_and_send_nothing() {
    let page = page_with(|page| {
        let task = row(page, "tasks", DELEGATED);
        task["choice"]["locked"] = json!("set_for_all_computers");
        task["speed"]["locked"] = json!("no_choice");
        let cell = &mut row(page, "models", SOL)["tasks"][DELEGATED];
        cell["locked"] = json!("a_new_reason");
        cell["source"] = json!({"from": "own"});
    });
    let mut rt = opened(DELEGATED, &page);
    for why in [
        "Set for all your computers.",
        "Only one value works here.",
        words::CANT_CHANGE,
        "No quality score yet",
    ] {
        assert!(says(&rt, why), "{why}");
    }
    let shut = [
        segment_part(MODE, 1),
        segment_part("speed", 1),
        rule_part(SOL),
        rule_part(NEW),
    ];
    for name in shut {
        assert!(!on(&rt, &name), "{name}");
        press(&mut rt, &name);
        assert!(!menu_open(&rt, FIRST), "{name}");
    }
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    assert!(on(&rt, &rule_part(OPUS)));
    press(&mut rt, &segment_part("below-bar", 1));
    assert_eq!(changes(&mut rt).len(), 1);

    let page = page_with(|page| {
        let panel = &mut row(page, "tasks", RESEARCH)["panels"][0];
        panel["wanted"]["locked"] = json!("set_for_all_computers");
    });
    let mut rt = opened(RESEARCH, &page);
    assert!(says(&rt, "Set for all your computers."));
    assert!(!works(&rt, &part(&rt, &reviewers_part(0))));
    press(&mut rt, &reviewers_part(0));
    assert!(!menu_open(&rt, FIRST));
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
}

/// While the list of models is withdrawn, the page still opens and says
/// what is missing, on every kind of task.
#[test]
fn every_task_opens_with_the_withdrawn_list_too() {
    let page = sample(include_str!(
        "../../../../../../fixtures/route-settings-draft-3/page-withdrawn.reply.json"
    ));
    let mut rt = opened(DELEGATED, &page);
    assert!(says(&rt, words::WHO_GETS_WHICH));
    for task in [RESEARCH, SUMMARY, CHATS, "example.untitled"] {
        go(&mut rt, task);
        assert_eq!(at(&rt), Some(task));
        sent(&mut rt);
    }
    go(&mut rt, RESEARCH);
    assert!(says(&rt, words::CATALOG_WITHDRAWN));
}
