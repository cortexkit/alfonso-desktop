use crate::screen_tests::{settle, top_of, window_of};
use crate::{source::Data, state::App};
use alfonso_core::{
    analytics::Tab,
    wire::{self, Op, analytics as ledger},
};

#[test]
fn worker_folders_scene_keeps_counts_on_the_folder_line_and_spoken_in_columns() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| crate::analytics_scenes::analytics_worker_folders_scene(s));
    let count = "· 12 worker checkouts";
    let one = "· 1 worker checkout";
    let unknown = "Worker checkouts of an unknown repository";
    let repository = "~/Work/Experimental-Recipes-and-Baking-Notes/Weekend-Projects/Bakehouse";
    for _ in 0..8 {
        if top_of(&rt, count).is_some() {
            break;
        }
        settle(&mut rt, 1);
    }
    let path = rt
        .elements()
        .into_iter()
        .find(|el| {
            el.text
                .as_deref()
                .is_some_and(|text| text.starts_with('…') && text.ends_with("/Bakehouse"))
        })
        .expect("the shortened row still shows the repository name");
    assert_eq!(top_of(&rt, count).unwrap(), path.rect[1].round());
    assert!(top_of(&rt, one).is_some());
    assert!(top_of(&rt, unknown).is_some());
    assert!(top_of(&rt, "No folder").is_some());

    rt.update(|s, _| s.data.analytics.swap_dimensions());
    let spoken = format!("{repository} with 12 worker checkouts");
    let labelled = |rt: &rune::Runtime<App>| {
        rt.elements()
            .iter()
            .any(|el| el.label.as_deref() == Some(spoken.as_str()))
    };
    for _ in 0..8 {
        if labelled(&rt) && top_of(&rt, count).is_none() {
            break;
        }
        settle(&mut rt, 1);
    }
    assert!(labelled(&rt));
    assert!(top_of(&rt, count).is_none());
    assert!(top_of(&rt, one).is_none());
}

#[test]
fn worker_folders_capability_must_come_from_the_ready_tracker() {
    use alfonso_core::wire::health::ModuleNames;
    use ledger::report::{Grouping, WORKER_FOLDERS_CAPABILITY};
    use serde_json::json;

    let tracker = Op::SpendReport.module();
    let names = |module: &str, ready: bool, offered: bool| {
        ModuleNames::from_catalog(&serde_json::from_value(json!({
            "generation":1, "modules":[{
                "module_id":module, "spawn":1, "incarnation":"daemon",
                "nonce_verified":true, "state":"running", "ready":ready, "roles":[], "control_ops":[],
                "capabilities":{"provides":if offered { vec![WORKER_FOLDERS_CAPABILITY] } else { vec![] },
                    "requires":[], "must_never_reach":[]}
            }]
        })).unwrap())
    };
    let mut data = Data::new(wire::Link::Connecting);
    data.analytics.tab = Tab::Explore;
    data.analytics.set_dimension(true, Grouping::Project);
    for (module, ready, offered, expect_folding) in [
        ("other", true, true, false),
        (tracker, false, true, false),
        (tracker, true, true, true),
        (tracker, true, false, false),
    ] {
        data.apply_module_names(names(module, ready, offered));
        assert_eq!(data.analytics.wanted()[0].worker_folders, expect_folding);
    }
}
