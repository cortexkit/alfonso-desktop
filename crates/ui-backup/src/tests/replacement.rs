//! Whole-computer previews cannot use the file restore controls underneath.

use super::*;
use crate::replacement::Page;
use alfonso_core::panes::backup::replacement::Review;

fn preview(name: &str) -> Runtime<App> {
    let mut rt = window_of((1140., 800.));
    let show = SCENES.iter().find(|(id, _)| *id == name).unwrap().1;
    rt.update(|s, _| show(s));
    until(&mut rt, |rt| boxed(rt, "replacement").is_some());
    rt
}

fn accepted(rt: &Runtime<App>) -> bool {
    let Some(Page::Review { review, .. }) = &own(&rt.state, FIRST).replacement else {
        panic!("the review is not open");
    };
    review.agreed_plan().is_some()
}

#[test]
fn replacement_lists_every_loss_and_never_reuses_a_tick_for_a_new_plan() {
    let mut rt = preview("replacement-review");
    assert!(!accepted(&rt));
    assert!(shows(&rt, "I lost Studio and agree to delete Juniper."));
    take_authorized();
    let rect = boxed(&rt, "replacement-agreement").unwrap();
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert!(accepted(&rt));
    rt.update(|s, _| {
        own_mut(s, FIRST).replacement = Some(Page::Review {
            review: Review::new(
                &"b".repeat(64),
                "Studio",
                2,
                vec!["Lime".into(), "Moss".into()],
            )
            .unwrap(),
            settings: None,
        });
    });
    settle(&mut rt, 4);
    assert!(!accepted(&rt));
    assert!(shows(
        &rt,
        "I lost Studio and agree to delete Lime and Moss."
    ));
    assert!(!rt.elements().iter().any(|e| !e.exiting
        && e.text.as_deref().is_some_and(|t| t.contains("settings"))
        && e.path.contains("replacement")));
    tab::enter(&mut rt);
    assert!(tab::press(&mut rt, Key::Tab).ends_with("-agreement"));
    tab::press(&mut rt, Key::Enter);
    assert!(accepted(&rt));
    assert!(take_authorized().is_empty());
}

#[test]
fn replacement_pages_never_route_keys_to_the_hidden_backup_list() {
    for (name, heading) in [
        ("replacement-review", "Bring back Studio on this computer?"),
        ("replacement-progress", "Bringing back Fern Study"),
        (
            "replacement-interrupted",
            "The restore stopped during the download",
        ),
        (
            "replacement-spending",
            "This computer already has spending records",
        ),
        ("replacement-finish", "Studio is back"),
    ] {
        let mut rt = preview(name);
        assert!(shows(&rt, heading), "{name}");
        tab::enter(&mut rt);
        take_attempted();
        for key in [Key::Text("p".into()), Key::Text("r".into()), Key::Down] {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            settle(&mut rt, 2);
        }
        assert!(take_attempted().is_empty(), "{name}");
        assert!(own(&rt.state, FIRST).pick.is_none(), "{name}");
        assert!(shows(&rt, heading));
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        settle(&mut rt, 3);
        assert!(own(&rt.state, FIRST).replacement.is_none(), "{name}");
    }
}

#[test]
fn replacement_watch_replaces_the_whole_page_without_reusing_a_status_or_an_action() {
    use alfonso_core::wire::restore_run::{Action::*, notice};
    let watch: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/restore-run-v1-preview/watch.json"
    ))
    .unwrap();
    let expected = [
        ("Bringing back Fern Study", vec![Stop]),
        ("The restore was interrupted", vec![Stop]),
        (
            "This computer already has spending records",
            vec![Dismiss, TryAgain],
        ),
        (
            "The restore stopped during the download",
            vec![Undo, TryAgain],
        ),
        (
            "Only part of the backup was restored",
            vec![Undo, Dismiss, TryAgain],
        ),
        ("The restore expired", vec![Undo, Dismiss]),
        ("Undoing the restore", vec![Stop]),
        ("Fern Study is back", vec![Dismiss]),
    ];
    let events = watch["events"].as_array().unwrap();
    assert_eq!(events.len(), expected.len());
    let mut rt = preview("replacement-review");
    take_attempted();
    for (event, (heading, actions)) in events.iter().zip(expected) {
        let snapshot = notice(&serde_json::to_vec(event).unwrap()).unwrap();
        let report = rules::replacement::Report::from_snapshot(&snapshot).unwrap();
        assert_eq!(report.actions, actions, "{heading}");
        let paired =
            alfonso_core::wire::restore_run::paired(&serde_json::to_vec(&event["status"]).unwrap())
                .unwrap();
        let other = rules::replacement::Report::from_snapshot(&paired).unwrap();
        assert!(other.actions.is_empty());
        assert_eq!(other.heading, report.heading);
        assert_eq!(other.rows.len(), report.rows.len());
        rt.update(move |s, _| own_mut(s, FIRST).replacement = Some(Page::Status(report)));
        until(&mut rt, |rt| shows(rt, heading));
        assert!(!shows(&rt, "Studio  ·  25 December at 18:40  ·  2.4 GB"));
        assert_eq!(
            shows(&rt, "Nothing changed."),
            heading.starts_with("This computer")
        );
        assert_eq!(
            shows(&rt, "What’s left to do"),
            heading == "Fern Study is back"
        );
    }
    assert!(take_attempted().is_empty());
}
