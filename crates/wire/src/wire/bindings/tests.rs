use super::*;
use crate::wire::conn::fake::Fake;

fn link() -> Arc<dyn PairedLink> {
    Arc::new(Fake::default())
}

fn replace(old: Option<u64>, new: Option<u64>) -> Decision {
    Decision::Replaced { old, new }
}

#[test]
fn resolves_each_holder_answer_from_an_undecided_agent() {
    let mut bindings = Bindings::default();
    assert!(matches!(bindings.binding("here"), BindingState::Undecided));
    assert!(!bindings.is_current("here", 1));
    assert_eq!(
        bindings.resolve("here", None, |_| panic!("no holder to look up")),
        replace(None, Some(1)),
    );
    assert!(matches!(
        bindings.binding("here"),
        BindingState::Bound(Binding {
            computer: Computer::Here,
            number: 1
        })
    ));

    let ready = link();
    assert_eq!(
        bindings.resolve("paired", Some("paired-a"), |fingerprint| {
            assert_eq!(fingerprint, "paired-a");
            LinkAnswer::Ready(ready.clone())
        }),
        replace(None, Some(2)),
    );
    assert!(
        matches!(bindings.binding("paired"), BindingState::Bound(Binding {
        computer: Computer::Paired { fingerprint, link }, number: 2,
    }) if fingerprint == "paired-a" && Arc::ptr_eq(link, &ready))
    );

    assert_eq!(
        bindings.resolve("fallback", Some("paired-a"), |_| LinkAnswer::NoLink),
        replace(None, Some(3)),
    );
    assert!(matches!(
        bindings.binding("fallback"),
        BindingState::Bound(Binding {
            computer: Computer::Here,
            number: 3
        })
    ));

    assert_eq!(
        bindings.resolve("waiting", Some("paired-a"), |_| LinkAnswer::NotYet),
        replace(None, None),
    );
    assert!(
        matches!(bindings.binding("waiting"), BindingState::Waiting { fingerprint } if fingerprint == "paired-a")
    );
    assert!(!bindings.is_current("waiting", 3));
    assert!(!bindings.is_current("waiting", 0));
}

#[test]
fn identical_connections_keep_their_numbers() {
    let mut bindings = Bindings::default();
    let ready = link();
    let paired = |_: &str| LinkAnswer::Ready(ready.clone());
    assert_eq!(
        bindings.resolve("a", Some("paired-a"), paired),
        replace(None, Some(1))
    );
    assert_eq!(
        bindings.resolve("a", Some("paired-a"), paired),
        Decision::Unchanged
    );
    assert!(bindings.is_current("a", 1));
    assert_eq!(
        bindings.resolve("b", None, |_| unreachable!()),
        replace(None, Some(2))
    );
    assert_eq!(
        bindings.resolve("b", Some("paired-a"), |_| LinkAnswer::NoLink),
        Decision::Unchanged
    );
    assert!(bindings.is_current("b", 2));
    assert!(!bindings.is_current("b", 1));
    assert_eq!(
        bindings.resolve("c", None, |_| unreachable!()),
        replace(None, Some(3))
    );
}

#[test]
fn a_new_link_replaces_even_on_the_same_computer() {
    let mut bindings = Bindings::default();
    let first = link();
    let second = link();
    let first_answer = |_: &str| LinkAnswer::Ready(first.clone());
    let second_answer = |_: &str| LinkAnswer::Ready(second.clone());
    assert_eq!(
        bindings.resolve("a", Some("paired-a"), first_answer),
        replace(None, Some(1))
    );
    assert_eq!(
        bindings.resolve("a", Some("paired-a"), second_answer),
        replace(Some(1), Some(2))
    );
    assert_eq!(
        bindings.resolve("a", Some("paired-b"), second_answer),
        replace(Some(2), Some(3))
    );
    assert!(bindings.is_current("a", 3));
}

#[test]
fn waiting_is_unchanged_only_for_the_same_holder() {
    let mut bindings = Bindings::default();
    let ready = link();
    assert_eq!(
        bindings.resolve("a", Some("paired-a"), |_| LinkAnswer::Ready(ready.clone())),
        replace(None, Some(1))
    );
    assert_eq!(
        bindings.resolve("a", Some("paired-a"), |_| LinkAnswer::NotYet),
        replace(Some(1), None)
    );
    assert!(!bindings.is_current("a", 1));
    assert_eq!(
        bindings.resolve("a", Some("paired-a"), |_| LinkAnswer::NotYet),
        Decision::Unchanged
    );
    assert_eq!(
        bindings.resolve("a", Some("paired-b"), |_| LinkAnswer::NotYet),
        replace(None, None)
    );
    assert!(
        matches!(bindings.binding("a"), BindingState::Waiting { fingerprint } if fingerprint == "paired-b")
    );
    assert_eq!(
        bindings.resolve("a", Some("paired-b"), |_| LinkAnswer::Ready(ready)),
        replace(None, Some(2))
    );
    assert!(bindings.is_current("a", 2));
}

#[test]
fn is_current_rejects_a_number_from_an_earlier_stay() {
    let mut bindings = Bindings::default();
    let ready = link();
    let paired = |_: &str| LinkAnswer::Ready(ready.clone());
    assert_eq!(
        bindings.resolve("a", Some("paired-a"), paired),
        replace(None, Some(1))
    );
    assert!(bindings.is_current("a", 1));
    assert_eq!(
        bindings.resolve("a", None, |_| unreachable!()),
        replace(Some(1), Some(2))
    );
    assert!(
        !bindings.is_current("a", 1),
        "a reply carrying the previous binding's number is not current",
    );
    assert_eq!(
        bindings.resolve("a", Some("paired-a"), paired),
        replace(Some(2), Some(3))
    );
    assert!(!bindings.is_current("a", 1));
    assert!(!bindings.is_current("a", 2));
    assert!(bindings.is_current("a", 3));
}

#[test]
fn forgetting_drops_the_binding_without_reusing_its_number() {
    let mut bindings = Bindings::default();
    assert_eq!(
        bindings.resolve("a", None, |_| unreachable!()),
        replace(None, Some(1))
    );
    assert_eq!(
        bindings.resolve("b", None, |_| unreachable!()),
        replace(None, Some(2))
    );
    bindings.forget("a");
    assert!(matches!(bindings.binding("a"), BindingState::Undecided));
    assert!(!bindings.is_current("a", 1));
    assert!(bindings.is_current("b", 2));
    assert_eq!(
        bindings.resolve("a", None, |_| unreachable!()),
        replace(None, Some(3))
    );
    assert!(!bindings.is_current("a", 1));
    assert!(bindings.is_current("a", 3));
}

#[test]
fn the_line_under_the_message_box_names_the_alfonso_and_its_computer() {
    assert_eq!(
        super::read_elsewhere_line("Mira", Some("Workshop")),
        "Mira is on Workshop. This app reads it there and can’t act on it yet."
    );
    assert_eq!(
        super::read_elsewhere_line("Mira", None),
        "Mira is on another computer. This app reads it there and can’t act on it yet."
    );
}

/// A paired computer's own lists are read over its link: the same link
/// keeps its number, a new link to it gets a new one, never given before,
/// and a link that goes leaves no binding.
#[test]
fn each_paired_computer_is_read_over_one_numbered_link_at_a_time() {
    let mut computers = ComputerBindings::default();
    let (first, second) = (link(), link());
    let change = |fingerprint: &str, old, new| ComputerChange {
        fingerprint: fingerprint.into(),
        old,
        new,
    };
    assert_eq!(
        computers.resolve([("a".into(), first.clone()), ("b".into(), second.clone())]),
        [change("a", None, Some(1)), change("b", None, Some(2))]
    );
    assert!(computers.is_current("a", 1) && computers.is_current("b", 2));
    assert_eq!(
        computers.resolve([("a".into(), first.clone()), ("b".into(), second.clone())]),
        []
    );
    // A new link to `a`, and `b`'s link gone.
    let again = link();
    assert_eq!(
        computers.resolve([("a".into(), again.clone())]),
        [change("a", Some(1), Some(3)), change("b", Some(2), None)]
    );
    assert!(!computers.is_current("a", 1) && computers.is_current("a", 3));
    assert!(computers.get("b").is_none());
    assert!(matches!(
        &computers.get("a").unwrap().computer,
        Computer::Paired { link, .. } if Arc::ptr_eq(link, &again)
    ));
    assert_eq!(
        computers
            .iter()
            .map(|(fingerprint, _)| fingerprint)
            .collect::<Vec<_>>(),
        ["a"]
    );
}
