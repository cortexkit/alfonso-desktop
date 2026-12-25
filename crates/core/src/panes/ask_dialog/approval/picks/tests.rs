use serde_json::Value;

use super::*;
use crate::wire::consent::card;

fn cases() -> Value {
    serde_json::from_str(fixture!("consent-card-picks-v1.1/cases.json")).unwrap()
}

/// Garden Planner's picks as the desktop first saw them, and as the stale
/// answer's refusal carries them after they changed.
fn versions() -> (CardPicks, CardPicks) {
    let cases = cases();
    let picks = |record: &Value| card(record).unwrap().picks.unwrap().unwrap();
    (
        picks(&cases["desktop_pending"]["reply"]["body"]["result"]),
        picks(&cases["answer_refusals"]["stale-digest"]["reply"]["body"]["result"]["elicitation"]),
    )
}

#[test]
fn allow_waits_with_the_named_list_until_every_fewest_is_met() {
    let (first, _) = versions();
    let mut chosen = Chosen::default();
    assert_eq!(chosen.waits(), None, "no lists, nothing to wait for");
    assert!(chosen.take(Some(&first)));
    assert!(!chosen.take(Some(&first)), "the same lists change nothing");
    assert_eq!(
        chosen.waits().as_deref(),
        Some("Choose in \u{201c}Calendars for River Example\u{201d} first.")
    );
    assert!(chosen.toggle("chats", "garden-club"));
    assert!(chosen.waits().is_some(), "the calendars still need one");
    assert!(chosen.toggle("calendars", "volunteers"));
    assert_eq!(chosen.waits(), None);
    assert!(!chosen.toggle("calendars", "not-offered"));

    let shown = show(&first, &chosen);
    assert_eq!(shown.band, None);
    let calendars = &shown.sections[0];
    assert_eq!(calendars.hint, "Choose 1 or 2");
    assert!(!calendars.one);
    let ticks: Vec<(&str, bool)> = calendars
        .options
        .iter()
        .map(|option| (option.label, option.picked))
        .collect();
    assert_eq!(
        ticks,
        [("Orchard shifts", false), ("Volunteer calendar", true)]
    );
    assert_eq!(shown.sections[1].hint, "Choose up to 1");
}

/// A changed digest keeps the picks still offered and names those gone.
#[test]
fn a_changed_digest_shows_the_band_and_keeps_still_valid_picks() {
    let (first, second) = versions();
    let mut chosen = Chosen::default();
    chosen.take(Some(&first));
    chosen.toggle("calendars", "orchard");
    chosen.toggle("calendars", "volunteers");
    assert!(chosen.take(Some(&second)));
    assert_eq!(chosen.digest(), Some("garden-planner example v2"));
    assert_eq!(
        chosen.picked(),
        &Selections::from([("calendars".to_owned(), vec!["volunteers".to_owned()])])
    );
    assert_eq!(
        show(&second, &chosen).band.as_deref(),
        Some(
            "This request changed while you were choosing. \u{201c}Orchard shifts\u{201d} is gone; your other choices are kept."
        )
    );
    // A card that loses its picks forgets them.
    assert!(chosen.take(None));
    assert_eq!(chosen, Chosen::default());
}
