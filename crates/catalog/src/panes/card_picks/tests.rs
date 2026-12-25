use serde_json::{Value, json};

use super::*;
use crate::wire::card_picks::sections;

fn section(min: u32, max: u32, ids: &[&str]) -> Section {
    sections(&json!([{
        "key": "k", "label": "Calendars it may read", "min": min, "max": max,
        "options": ids.iter().map(|id| json!({"id": id, "label": id.to_uppercase()})).collect::<Vec<_>>(),
    }]))
    .unwrap()
    .remove(0)
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn the_hint_says_how_many_may_be_picked() {
    let turn_on: Value =
        serde_json::from_str(fixture!("ability-access-v8/ability-turn-on.json")).unwrap();
    let calendar = sections(&turn_on["params"]["card_picks"]["sections"]).unwrap();
    assert_eq!(hint(&calendar[0]), "Choose up to 1");
    assert_eq!(hint(&section(0, 2, &["a"])), "Choose up to 2");
    assert_eq!(hint(&section(1, 1, &["a"])), "Choose 1");
    assert_eq!(hint(&section(1, 2, &["a", "b"])), "Choose 1 or 2");
    assert_eq!(hint(&section(2, 2, &["a", "b"])), "Choose 2");
    assert_eq!(hint(&section(1, 3, &["a", "b", "c"])), "Choose 1 to 3");
}

#[test]
fn picking_keeps_to_each_lists_counts() {
    let radio = section(1, 1, &["a", "b"]);
    let mut picked = Vec::new();
    assert!(toggle(&radio, &mut picked, "a"));
    assert!(toggle(&radio, &mut picked, "b"), "a radio swaps");
    assert_eq!(picked, ids(&["b"]));
    assert!(!toggle(&radio, &mut picked, "b"), "and can't be left empty");
    let up_to_one = section(0, 1, &["a", "b"]);
    let mut picked = ids(&["a"]);
    assert!(toggle(&up_to_one, &mut picked, "b"));
    assert_eq!(picked, ids(&["b"]));
    assert!(toggle(&up_to_one, &mut picked, "b"));
    assert!(picked.is_empty(), "one of at most one can be unpicked");
    let two = section(0, 2, &["a", "b", "c"]);
    let mut picked = Vec::new();
    assert!(toggle(&two, &mut picked, "c") && toggle(&two, &mut picked, "a"));
    assert!(!toggle(&two, &mut picked, "b"), "a full list takes no more");
    assert_eq!(picked, ids(&["c", "a"]), "in the order picked");
    assert!(!toggle(&two, &mut picked, "zz"), "only what it offers");
}

/// "All chats" must be the list's only pick: picking it drops every
/// other pick, and picking anyone drops it.
#[test]
fn an_option_that_stands_alone_replaces_the_other_picks_and_gives_way_to_them() {
    let mut chats = section(0, 3, &["all", "ada", "bea"]);
    chats.exclusive = ids(&["all"]);
    let mut picked = ids(&["all"]);
    assert!(toggle(&chats, &mut picked, "ada"));
    assert_eq!(picked, ids(&["ada"]), "picking a person drops All chats");
    assert!(toggle(&chats, &mut picked, "bea"));
    assert!(toggle(&chats, &mut picked, "all"));
    assert_eq!(picked, ids(&["all"]), "All chats drops every person");
    assert!(toggle(&chats, &mut picked, "all"));
    assert!(picked.is_empty(), "and can itself be unpicked");
    // Dropping All chats makes room for the person who replaces it.
    let mut two = section(0, 2, &["all", "ada", "bea"]);
    two.exclusive = ids(&["all"]);
    let mut picked = ids(&["all"]);
    assert!(toggle(&two, &mut picked, "ada") && toggle(&two, &mut picked, "bea"));
    assert_eq!(picked, ids(&["ada", "bea"]));
}

#[test]
fn a_fresh_grant_starts_from_what_each_list_picks_at_first_that_it_offers() {
    let mut chats = section(0, 3, &["all", "ada"]);
    chats.default = ids(&["gone", "all"]);
    let calendars = section(1, 1, &["work"]);
    assert_eq!(
        defaults(&[chats, calendars]),
        Selections::from([("k".to_owned(), ids(&["all"]))])
    );
    assert!(defaults(&[section(0, 2, &["a"])]).is_empty());
}

/// The line under a greyed Allow, or in the foot while Save waits, names
/// the list that needs a pick; with a noun the list gives, it uses that.
#[test]
fn the_pick_first_line_names_the_list_or_its_noun() {
    let mut list = section(1, 2, &["a", "b"]);
    assert_eq!(
        pick_first(&list),
        "Choose in \u{201c}Calendars it may read\u{201d} first."
    );
    list.item_noun = Some("calendar".into());
    assert_eq!(pick_first(&list), "Choose at least one calendar first.");
    list.max = 1;
    assert_eq!(pick_first(&list), "Choose one calendar first.");
    let picked = Selections::from([("k".to_owned(), ids(&["a"]))]);
    assert!(short(std::slice::from_ref(&list), &picked).is_none());
    assert!(short(std::slice::from_ref(&list), &Selections::new()).is_some());
}

/// The served turn-on card's picks name what their list holds, so the
/// line shown while no calendar is picked uses that noun.
#[test]
fn the_served_turn_on_card_names_what_its_list_holds() {
    let turn_on: Value =
        serde_json::from_str(fixture!("ability-access-v8/ability-turn-on.json")).unwrap();
    let calendar = sections(&turn_on["params"]["card_picks"]["sections"]).unwrap();
    assert_eq!(calendar.len(), 1);
    assert_eq!(calendar[0].item_noun.as_deref(), Some("calendar"));
    assert_eq!(pick_first(&calendar[0]), "Choose one calendar first.");
}

#[test]
fn a_change_keeps_still_offered_picks_and_names_the_gone() {
    let old = section(1, 2, &["shifts", "family", "spain"]);
    let new = section(1, 2, &["shifts", "family"]);
    let picked = Selections::from([("k".to_owned(), ids(&["spain", "shifts"]))]);
    let (kept, gone) = carry(
        std::slice::from_ref(&old),
        std::slice::from_ref(&new),
        &picked,
    );
    assert_eq!(kept, Selections::from([("k".to_owned(), ids(&["shifts"]))]));
    assert_eq!(gone, ["SPAIN"]);
    assert_eq!(
        changed_band(&gone, true),
        "This request changed while you were choosing. \u{201c}SPAIN\u{201d} is gone; your other choices are kept."
    );
    assert_eq!(
        changed_band(&["A".into(), "B".into(), "C".into()], false),
        "This request changed while you were choosing. \u{201c}A\u{201d}, \u{201c}B\u{201d} and \u{201c}C\u{201d} are gone."
    );
    assert_eq!(
        changed_band(&[], true),
        "This request changed while you were choosing. Your choices are kept."
    );
    assert_eq!(
        picked_labels(std::slice::from_ref(&old), &picked),
        ["SPAIN", "SHIFTS"]
    );
}

/// Whoever was ticked when the list opened stands first, both groups in the
/// usual order.
#[test]
fn the_ones_ticked_at_opening_stand_first_in_the_usual_order() {
    let order =
        |ticked: &[&str]| ticked_first(["ada", "bo", "cy", "di"], |one| ticked.contains(one));
    assert_eq!(order(&["di", "bo"]), ["bo", "di", "ada", "cy"]);
    assert_eq!(order(&[]), ["ada", "bo", "cy", "di"]);
    assert_eq!(order(&["ada", "bo", "cy", "di"]), ["ada", "bo", "cy", "di"]);
}
