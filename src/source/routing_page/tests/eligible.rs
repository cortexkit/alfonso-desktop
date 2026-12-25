//! When the page is served, and which windows may ask for it.

use super::*;

/// A window that shows everything the page can ask for on its own.
fn everything() -> Sight {
    Sight {
        order: Some(SUMMARY.into()),
        job: Some(Job::Simulated {
            task: DELEGATED.into(),
            iq: Number::from(70),
            eq: Number::from(20),
            out_of_quota: Vec::new(),
        }),
        tab: None,
    }
}

#[test]
fn nothing_is_asked_until_routing_serves_the_page_here_and_settings_manages_it() {
    fn listed(s: &mut App, modules: Vec<Value>) {
        s.data.apply_module_names(names(modules));
    }
    type Case = (&'static str, fn(&mut App));
    let cases: [Case; 8] = [
        ("no capability", |s| {
            listed(s, vec![module("striatum", "running", &[ROUTING])])
        }),
        ("two providers of the page", |s| {
            listed(s, vec![both(), module("other", "running", &[CAPABILITY])])
        }),
        ("two providers of routing", |s| {
            listed(s, vec![both(), module("other", "running", &[ROUTING])])
        }),
        ("striatum stopped", |s| {
            listed(
                s,
                vec![module("striatum", "stopped", &[ROUTING, CAPABILITY])],
            )
        }),
        ("only paired computers can be reached", |s| {
            *s.data.link = Link::Unavailable("CortexKit is not running.".into())
        }),
        ("the connection dropped", |s| {
            connection_reported(&mut s.data, ConnectionState::Dropped)
        }),
        ("Settings doesn't manage the module", |s| {
            s.data.settings.modules = Some(Ok(rows(false)))
        }),
        ("Settings hasn't listed the module", |s| {
            s.data.settings.modules = None
        }),
    ];
    for (case, change) in cases {
        let mut s = served();
        change(&mut s);
        let window = s.windows.first_id();
        look(&mut s, window, Some(everything()));
        for _ in 0..3 {
            assert_eq!(sent(&mut s), [], "{case}");
            later(&mut s, 61);
        }
        assert!(!draft(&s).stands(), "{case}");
    }

    let mut s = served();
    let window = s.windows.first_id();
    look(&mut s, window, Some(everything()));
    assert_eq!(page_asked(sent(&mut s)).1, json!({}));
}

/// The page goes as soon as routing stops serving it, unless a change is
/// kept: then it stays, asks nothing, and asks for the draft again once
/// routing is back.
#[test]
fn losing_routing_closes_the_page_or_keeps_its_draft() {
    let (mut s, _) = opened();
    s.data.apply_module_names(names(Vec::new()));
    assert_eq!(sent(&mut s), []);
    assert!(!draft(&s).stands());
    assert!(draft(&s).page().is_none());

    let (mut s, window) = drafted();
    s.data.apply_module_names(names(Vec::new()));
    later(&mut s, 61);
    assert_eq!(sent(&mut s), []);
    assert_eq!(draft(&s).off(), Some(Off::NotEligible));
    assert!(!presses::press(&mut s, window, &best_effort(), By::Press));
    assert_eq!(calls(&mut s), []);

    s.data.apply_module_names(names(vec![both()]));
    let (id, query) = page_asked(sent(&mut s));
    let held = sample(PAGE_CHANGE);
    assert_eq!(query, draft_of(&held));
    assert_eq!(draft(&s).off(), Some(Off::AskingAgain));
    answer_page(&mut s, id, &held);
    assert_eq!(draft(&s).off(), None);
}

/// Each time a module starts or stops, the app lists them all again, and
/// for that moment knows no provider. The page and its draft stay as they
/// are, nothing is asked, and a press made meanwhile goes once it is known
/// that routing still serves the page.
#[test]
fn listing_the_modules_again_neither_closes_the_page_nor_asks() {
    let relist = |s: &mut App| {
        Shown::apply(&mut s.data.module_names, ModuleNames::forget_providers);
    };
    let (mut s, window) = opened();
    let page = draft(&s).page().cloned().unwrap();
    relist(&mut s);
    later(&mut s, 61);
    assert_eq!(sent(&mut s), []);
    assert!(Arc::ptr_eq(draft(&s).page().unwrap(), &page));
    assert_eq!(draft(&s).off(), None);

    assert!(presses::press(&mut s, window, &never(), By::Press));
    assert_eq!(calls(&mut s), []);
    s.data.apply_module_names(names(vec![both()]));
    let (id, query) = page_asked(sent(&mut s));
    assert!(query.get("change").is_some(), "the press goes now: {query}");
    answer_page(&mut s, id, &sample(PAGE_CHANGE));
    assert!(draft(&s).holds_change());

    // The new list has no routing: only now it is known to be gone.
    relist(&mut s);
    assert_eq!(sent(&mut s), []);
    assert_eq!(draft(&s).off(), None);
    s.data.apply_module_names(names(Vec::new()));
    assert_eq!(sent(&mut s), []);
    assert_eq!(draft(&s).off(), Some(Off::NotEligible));
}

/// A window drawn for a picture, or driven by a script, reads the page and
/// asks for nothing else. Its presses do nothing.
#[test]
fn a_run_without_a_person_only_reads_the_page() {
    let mut s = served_in(true);
    let window = s.windows.first_id();
    look(&mut s, window, Some(everything()));
    let (id, query) = page_asked(sent(&mut s));
    assert_eq!(query, json!({}));
    answer_page(&mut s, id, &sample(PAGE));
    assert_eq!(sent(&mut s), []);
    assert!(draft(&s).stands());
    assert!(!presses::press(&mut s, window, &never(), By::Press));
    assert_eq!(sent(&mut s), []);
    assert!(!draft(&s).holds_change());
}

/// Such a window in a run beside others shows the page they read. It asks
/// for no job and no choices, and its presses do nothing.
#[test]
fn a_window_that_only_looks_asks_for_nothing_of_its_own() {
    let (mut s, _) = opened();
    let looks = another_window(&mut s);
    s.windows.get_mut(looks).gate.look_only();
    look(&mut s, looks, Some(everything()));
    let requests = sent(&mut s);
    assert_eq!(page_asked(requests).1, json!({}));
    assert_eq!(s.data.routing_page.tried(looks), None);
    assert!(!presses::press(&mut s, looks, &never(), By::Press));
    assert_eq!(presses::hold(&mut s, looks, &never()), None);
    assert_eq!(calls(&mut s), []);
}
