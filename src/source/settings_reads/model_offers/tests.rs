use std::time::Instant;

use alfonso_core::panes::settings::models::{Failure, Settled};
use alfonso_core::panes::settings::review;
use alfonso_core::wire::Link;
use alfonso_core::wire::model_names::{ModelName, Names, RETRY_AFTER};
use alfonso_core::wire::settings::{DraftKey, Level};
use subc_client_rs::ConnectionState;

use super::super::{Data, Demand, Driver, Request, WindowDemand, connection_changed};
use super::*;

fn driver() -> (Driver, Data) {
    (
        Driver {
            calls: Some(Vec::new()),
            now: Some(Instant::now()),
            ..Driver::default()
        },
        Data::new(Link::Connected {
            modules: 1,
            ready: 1,
        }),
    )
}

/// Window `number` showing a module's page, its model choice waiting for
/// `attempt` and offering the models `names`.
fn window(number: u64, looks_only: bool, attempt: Option<u64>, names: &[String]) -> WindowDemand {
    WindowDemand {
        window: review::Owner(number),
        looks_only,
        shown: true,
        key: Some(DraftKey::new("magic-context", Level::User)),
        opened_from: None,
        key_row: None,
        level_menu: false,
        model_offers: attempt.map(|id| (id, Source::Runners)),
        model_names: names.to_vec(),
        unnamed_projects: false,
        searched: Vec::new(),
        searching: false,
        checking: false,
        budgets: false,
        budgets_key: None,
        level_key: None,
        account_order: None,
    }
}

fn poll(driver: &mut Driver, data: &mut Data, windows: Vec<WindowDemand>) -> Vec<Request> {
    driver.poll(None, data, Demand::of(windows));
    std::mem::take(driver.calls.as_mut().unwrap())
}

fn routing(calls: &[Request]) -> Vec<(u64, &'static str)> {
    calls
        .iter()
        .filter_map(|call| match call {
            Request::ModelOffers { attempt, runner } => Some((*attempt, *runner)),
            _ => None,
        })
        .collect()
}

fn names(calls: &[Request]) -> Vec<Vec<String>> {
    calls
        .iter()
        .filter_map(|call| match call {
            Request::ModelNames(ids) => Some(ids.clone()),
            _ => None,
        })
        .collect()
}

/// Each attempt asks Routing about both runners exactly once, whatever
/// else happens: polling again, an answer for one runner, Try again (a new
/// attempt), closing the choice and a late demand for a closed attempt, two
/// windows each with a choice of its own, and a window that only looks.
/// The model catalog is never asked for by a choice.
#[test]
fn settings_reads_a_model_choice_asks_each_runner_once_per_attempt() {
    let (mut driver, mut data) = driver();
    let open = |attempt| vec![window(1, false, Some(attempt), &[])];
    let calls = poll(&mut driver, &mut data, open(10));
    assert_eq!(
        routing(&calls),
        [(10, "broca"), (10, "thalamus-harness")],
        "a cold open asks both runners"
    );
    assert!(names(&calls).is_empty());
    assert!(!Demand::of(open(10)).model_catalog());
    assert!(routing(&poll(&mut driver, &mut data, open(10))).is_empty());
    take_model_offers(&mut data, 10, "broca", Settled::Listed(Vec::new()));
    assert!(
        routing(&poll(&mut driver, &mut data, open(10))).is_empty(),
        "an answer for one runner asks nothing more"
    );
    assert_eq!(
        Driver::take_model_answers(&mut data).len(),
        1,
        "the answer waits for its window"
    );
    // Try again starts attempt 11.
    assert_eq!(
        routing(&poll(&mut driver, &mut data, open(11))),
        [(11, "broca"), (11, "thalamus-harness")]
    );
    // The choice closes, then a window shows the closed attempt again.
    assert!(
        routing(&poll(
            &mut driver,
            &mut data,
            vec![window(1, false, None, &[])]
        ))
        .is_empty()
    );
    assert!(
        routing(&poll(&mut driver, &mut data, open(11))).is_empty(),
        "a cancelled attempt is never asked about again"
    );
    assert!(routing(&poll(&mut driver, &mut data, open(10))).is_empty());
    let two = vec![
        window(1, false, Some(12), &[]),
        window(2, false, Some(13), &[]),
    ];
    assert_eq!(
        routing(&poll(&mut driver, &mut data, two)),
        [
            (12, "broca"),
            (12, "thalamus-harness"),
            (13, "broca"),
            (13, "thalamus-harness")
        ],
        "each window's choice asks for itself"
    );
    assert!(
        routing(&poll(
            &mut driver,
            &mut data,
            vec![window(3, true, Some(14), &[])]
        ))
        .is_empty(),
        "a window that only looks asks nothing"
    );
}

/// No request goes out over a dropped connection, and the answers that
/// came over it are dropped with it.
#[test]
fn settings_reads_a_model_choice_asks_nothing_while_the_connection_is_down() {
    let (mut driver, mut data) = driver();
    take_model_offers(&mut data, 20, "broca", Settled::Failed(Failure::Refused));
    connection_changed(&mut data, &ConnectionState::Dropped);
    assert!(Driver::take_model_answers(&mut data).is_empty());
    assert!(
        routing(&poll(
            &mut driver,
            &mut data,
            vec![window(1, false, Some(21), &[])]
        ))
        .is_empty()
    );
}

fn ids(count: usize) -> Vec<String> {
    (0..count)
        .map(|at| format!("vendor/model-{at:03}"))
        .collect()
}

/// The names of the models offered are read in batches of at most 64
/// through the app's names cache. While a batch is out, or after one
/// failed and until the cache's pause has passed, nothing more is asked,
/// however many polls go by; then the rest are asked for until every
/// model has an answer, a name or none.
#[test]
fn settings_reads_model_names_come_in_batches_and_wait_after_a_failure() {
    let (mut driver, mut data) = driver();
    let wanted = ids(70);
    let open = |wanted: &[String]| vec![window(1, false, None, wanted)];
    let first = names(&poll(&mut driver, &mut data, open(&wanted)));
    assert_eq!(first.len(), 1);
    assert_eq!(first[0], wanted[..64], "one bounded batch, in order");
    for _ in 0..3 {
        assert!(names(&poll(&mut driver, &mut data, open(&wanted))).is_empty());
    }
    take_model_names(&mut data, Err("Model names couldn't be read.".into()));
    for _ in 0..3 {
        assert!(
            names(&poll(&mut driver, &mut data, open(&wanted))).is_empty(),
            "a failed batch waits before asking again"
        );
    }
    *driver.now.as_mut().unwrap() += RETRY_AFTER;
    let again = names(&poll(&mut driver, &mut data, open(&wanted)));
    assert_eq!(again, [wanted[..64].to_vec()], "one batch after the pause");
    let answered: Names = again[0]
        .iter()
        .map(|id| {
            let name = ModelName {
                name: format!("Named {id}"),
                provider: None,
                variant: None,
            };
            (id.clone(), Some(name))
        })
        .collect();
    take_model_names(&mut data, Ok(answered));
    let rest = names(&poll(&mut driver, &mut data, open(&wanted)));
    assert_eq!(rest, [wanted[64..].to_vec()], "then the later batch");
    assert_eq!(
        data.model_names
            .get(&wanted[3])
            .cloned()
            .flatten()
            .map(|name| name.name),
        Some(format!("Named {}", wanted[3]))
    );
    let unnamed: Names = rest[0].iter().map(|id| (id.clone(), None)).collect();
    take_model_names(&mut data, Ok(unnamed));
    assert!(
        names(&poll(&mut driver, &mut data, open(&wanted))).is_empty(),
        "every model answered, none asked again"
    );
    assert!(
        names(&poll(
            &mut driver,
            &mut data,
            vec![window(2, true, None, &ids(80))]
        ))
        .is_empty(),
        "a window that only looks asks for no names"
    );
}
