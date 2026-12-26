//! The models a task's order can hold.

use super::*;

fn shows(s: &mut App, window: WindowId, task: Option<&str>) {
    let order = task.map(str::to_owned);
    look(
        s,
        window,
        Some(Sight {
            order,
            job: None,
            tab: None,
        }),
    );
}

/// The one order asked about, by its number.
#[track_caller]
fn asked(requests: Vec<Request>) -> u64 {
    let [Request::Choices { number, query }] = &requests[..] else {
        panic!("expected one order's choices, not {requests:?}");
    };
    assert_eq!(body(query), json!({"consumer": SUMMARY}));
    *number
}

fn listing(models: Value) -> ladder_choices::Choices {
    let reply = json!({"result": {"models": models}}).to_string();
    ladder_choices::Query::accept("striatum", "striatum", reply.as_bytes()).unwrap()
}

fn one_model() -> ladder_choices::Choices {
    listing(json!([{
        "provider": "openai", "model": "gpt-6.2-sol", "billing": "subscription",
        "choices": [{"value": "openai/gpt-6.2-sol:high", "variant": "high"}]
    }]))
}

fn answer(
    s: &mut App,
    number: u64,
    reply: Result<ladder_choices::Choices, ladder_choices::Failure>,
) {
    take(&mut s.data, Answer::Choices { number, reply });
}

fn choices(s: &App) -> &Choices {
    s.data.routing_page.choices(SUMMARY)
}

/// The order in sight with its models read.
fn read() -> (App, WindowId) {
    let (mut s, window) = opened();
    shows(&mut s, window, Some(SUMMARY));
    let number = asked(sent(&mut s));
    assert_eq!(*choices(&s), Choices::Reading);
    answer(&mut s, number, Ok(one_model()));
    assert_eq!(*choices(&s), Choices::Read(one_model()));
    assert_eq!(sent(&mut s), []);
    (s, window)
}

#[test]
fn an_orders_models_are_read_when_it_comes_into_sight() {
    let (mut s, window) = read();
    shows(&mut s, window, None);
    assert_eq!(sent(&mut s), []);
    shows(&mut s, window, Some(SUMMARY));
    let number = asked(sent(&mut s));
    // Not answered, failed and empty are three things.
    assert_eq!(*choices(&s), Choices::Reading);
    answer(&mut s, number, Err(ladder_choices::Failure::Unreachable));
    assert_eq!(*choices(&s), Choices::Failed);
    later(&mut s, 30);
    assert_eq!(sent(&mut s), [], "a failure is asked again only by a press");
    presses::read_choices_again(&mut s, window, SUMMARY);
    let number = asked(calls(&mut s));
    assert_eq!(*choices(&s), Choices::Reading);
    answer(&mut s, number, Ok(listing(json!([]))));
    assert_eq!(*choices(&s), Choices::Read(listing(json!([]))));
}

/// Another window opens the same order: both show the newer answer.
#[test]
fn an_order_in_sight_in_one_more_window_is_read_again() {
    let (mut s, _) = read();
    let other = another_window(&mut s);
    shows(&mut s, other, Some(SUMMARY));
    let mut requests = sent(&mut s);
    let (id, _) = page_asked(vec![requests.remove(0)]);
    answer_page(&mut s, id, &sample(PAGE));
    let number = asked(requests);
    assert_eq!(sent(&mut s), []);
    answer(&mut s, number, Ok(one_model()));
    assert_eq!(*choices(&s), Choices::Read(one_model()));
}

#[test]
fn an_orders_models_are_read_again_for_other_settings_or_another_list() {
    let (mut s, window) = read();
    let refreshed = |s: &mut App, page: &Value| {
        later(s, 60);
        let (id, _) = page_asked(sent(s));
        answer_page(s, id, page);
        sent(s)
    };
    let other_base = with(PAGE, "/base", newer_base());
    let mut other_models = other_base.clone();
    other_models["catalog"] = newer_models();
    assert_eq!(refreshed(&mut s, &sample(PAGE)), []);
    let old = asked(refreshed(&mut s, &other_base));
    assert_eq!(
        *choices(&s),
        Choices::Read(one_model()),
        "stands while read again"
    );
    // The answer to the older question comes after the list changed too.
    let number = asked(refreshed(&mut s, &other_models));
    answer(&mut s, old, Ok(listing(json!([]))));
    assert_eq!(*choices(&s), Choices::Read(one_model()));
    answer(&mut s, number, Err(ladder_choices::Failure::Unreachable));
    assert_eq!(*choices(&s), Choices::Read(one_model()));

    // A change of the draft alone is no reason.
    assert!(presses::press(&mut s, window, &never(), By::Press));
    let (id, _) = page_asked(calls(&mut s));
    let mut changed = with(PAGE_CHANGE, "/base", newer_base());
    changed["catalog"] = newer_models();
    answer_page(&mut s, id, &changed);
    assert_eq!(sent(&mut s), []);
    assert_eq!(*choices(&s), Choices::Read(one_model()));
}

#[test]
fn an_orders_models_are_read_again_over_the_next_connection() {
    let (mut s, window) = read();
    shows(&mut s, window, None);
    shows(&mut s, window, Some(SUMMARY));
    let old = asked(sent(&mut s));
    connection_reported(&mut s.data, ConnectionState::Dropped);
    connect(&mut s, 2);
    // The page that stands says which order to ask about.
    let mut requests = sent(&mut s);
    let (id, _) = page_asked(vec![requests.remove(0)]);
    let number = asked(requests);
    let none = || listing(json!([]));
    assert_eq!(*choices(&s), Choices::Read(one_model()));
    answer(&mut s, old, Ok(none()));
    assert_eq!(*choices(&s), Choices::Read(one_model()), "too late");
    answer_page(&mut s, id, &sample(PAGE));
    assert_eq!(sent(&mut s), []);
    answer(&mut s, number, Ok(none()));
    assert_eq!(*choices(&s), Choices::Read(none()));
}

/// Nothing is asked of routing while the draft can only be discarded.
#[test]
fn an_orders_models_wait_while_the_draft_is_stale() {
    let (mut s, window) = drafted();
    later(&mut s, 60);
    let (id, _) = page_asked(sent(&mut s));
    fail_page(&mut s, id, changed_settings());
    assert_eq!(draft(&s).off(), Some(Off::Stale));
    shows(&mut s, window, Some(SUMMARY));
    assert_eq!(sent(&mut s), []);
    assert_eq!(*choices(&s), Choices::Reading);
}
