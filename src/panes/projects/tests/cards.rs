//! The place as cards under their workspaces' headings, with the picked project
//! beside them, drawn from the `cards` scene.

use super::*;

fn cards_window() -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| scenes::scene(s, "cards"));
    until(&mut rt, |rt| {
        rect_of(rt, "projects-project:bakery-kitchen").is_some()
    });
    rt
}

fn picked(rt: &Runtime<App>) -> Option<Pick> {
    rt.state.windows.first().panes.projects.cursor.clone()
}

/// Waits for `ready`, with a time limit, and fails with `why` if it never
/// holds.
fn reach(rt: &mut Runtime<App>, why: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready(rt) {
        assert!(Instant::now() < deadline, "{why}");
        rt.frame(1. / 60.);
    }
}

/// The words drawn inside the element with `key`.
fn words_in(rt: &Runtime<App>, key: &str) -> Vec<String> {
    let elements = rt.elements();
    let Some(outer) = elements
        .iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
    else {
        return Vec::new();
    };
    let inside = format!("{}/", outer.path);
    elements
        .iter()
        .filter(|element| !element.exiting && element.path.starts_with(&inside))
        .filter_map(|element| element.text.clone())
        .collect()
}

fn card(id: &str) -> String {
    format!("projects-project:{id}")
}

#[test]
fn a_new_project_keeps_the_kind_rows_place_until_its_own_answer() {
    const KIND: &str = "projects-fact:domain";
    let mut rt = cards_window();
    let from = "home-energy";
    let to = "phrasebook";
    rt.update(|s, _| {
        s.data
            .projects
            .facts
            .domains
            .insert(from.into(), Some("@example/energy-design".into()));
        s.data.projects.facts.domains.remove(to);
        s.data.projects.facts.packs.remove(to);
    });
    press(&mut rt, &card(from));
    reach(&mut rt, "the first Kind has answered", |rt| {
        !words_in(rt, KIND).is_empty()
    });

    key(&mut rt, Key::Right);
    reach(&mut rt, "the second project is named in the side", |rt| {
        words_in(rt, DETAIL).contains(&to.to_owned())
    });
    let shown = words_in(&rt, DETAIL);
    assert!(!shown.contains(&from.to_owned()));
    assert!(!rt.state.data.projects.facts.domains.contains_key(to));
    assert!(words_in(&rt, KIND).is_empty());
    let room =
        rect_of(&rt, KIND).expect("the chosen project’s Kind has a place even before it answers");

    rt.update(|s, _| {
        s.data
            .projects
            .facts
            .domains
            .insert(to.into(), Some("@example/recorded-language".into()));
    });
    reach(&mut rt, "the second project’s Kind has answered", |rt| {
        !words_in(rt, KIND).is_empty()
    });
    assert_eq!(rect_of(&rt, KIND), Some(room));
}

#[test]
fn projects_arrows_cross_a_row_end_and_stop_on_each_workspace_heading() {
    let mut rt = cards_window();
    let y = |rt: &Runtime<App>, id: &str| rect_of(rt, &card(id)).expect("the card is drawn")[1];
    assert!(
        y(&rt, "bakery-kitchen") == y(&rt, "home-energy")
            && y(&rt, "phrasebook") > y(&rt, "home-energy"),
        "home-energy ends the first row of three cards"
    );
    press(&mut rt, &card("home-energy"));
    key(&mut rt, Key::Right);
    reach(
        &mut rt,
        "Right at a row's end picks the next row's first card",
        |rt| picked(rt) == Some(Pick::Project("phrasebook".into())),
    );
    reach(&mut rt, "the side follows the pick at once", |rt| {
        words_in(rt, DETAIL).contains(&"phrasebook".to_owned())
    });

    // trail-photos stands in the last row of Bakehouse's cards.
    press(&mut rt, &card("trail-photos"));
    key(&mut rt, Key::Down);
    let side = Pick::Workspace("side".into());
    reach(
        &mut rt,
        "Down from a workspace's last row stops on the next workspace's heading",
        |rt| picked(rt) == Some(side.clone()),
    );
    reach(
        &mut rt,
        "a picked heading shows its workspace's page",
        |rt| rect_of(rt, "projects-fact:folder").is_some(),
    );
    assert!(
        top_of(&rt, "Close or open workspace").is_some(),
        "the status bar names the fold keys while a heading is picked"
    );
    key(&mut rt, Key::Left);
    reach(&mut rt, "Left on a heading closes its workspace", |rt| {
        rect_of(rt, &card("field-notes")).is_none()
    });
    key(&mut rt, Key::Right);
    reach(&mut rt, "Right on a heading opens it again", |rt| {
        rect_of(rt, &card("field-notes")).is_some()
    });
    key(&mut rt, Key::Down);
    reach(&mut rt, "Down from a heading picks its first card", |rt| {
        picked(rt) == Some(Pick::Project("field-notes".into()))
    });
    assert!(
        top_of(&rt, "Close or open workspace").is_none(),
        "on a card the arrows move, and the status bar says so"
    );
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Up);
    reach(
        &mut rt,
        "Up past a heading lands on the row above it",
        |rt| picked(rt) == Some(Pick::Project("trail-maps".into())),
    );
}

#[test]
fn projects_search_folds_away_the_workspaces_it_finds_nothing_in() {
    let mut rt = cards_window();
    press(&mut rt, &card("word-search"));
    key(&mut rt, Key::Text("/".into()));
    for letter in ["c", "o"] {
        key(&mut rt, Key::Text(letter.into()));
    }
    // "co" is in no project's name, folder or repository: it finds the
    // projects whose Fonsos are named Colin and Conrad.
    reach(&mut rt, "the search narrows the cards", |rt| {
        rect_of(rt, &card("word-search")).is_none()
    });
    for id in ["trail-app", "trail-maps"] {
        assert!(
            rect_of(&rt, &card(id)).is_some(),
            "{id} is found by its Fonso's name"
        );
    }
    assert!(rect_of(&rt, "projects-workspace:ck").is_some());
    assert!(
        rect_of(&rt, "projects-workspace:side").is_none()
            && rect_of(&rt, "projects-workspace:site").is_none()
            && rect_of(&rt, "projects-workspace:none").is_none(),
        "a workspace with no match folds away"
    );
    assert!(
        top_of(&rt, "2 projects").is_some(),
        "the search says what it found"
    );
}

#[test]
fn projects_card_with_no_alfonso_offers_to_hire_one() {
    let rt = cards_window();
    let words = words_in(&rt, &card("shop-signs"));
    assert!(
        words.contains(&"No Fonso".to_owned()),
        "shop-signs' card says no Fonso works in it: {words:?}"
    );
    let hire = rect_of(&rt, "projects-card-hire:shop-signs").expect("the card offers a hire");
    let card = rect_of(&rt, &card("shop-signs")).unwrap();
    assert!(hire[1] >= card[1] && hire[1] + hire[3] <= card[1] + card[3]);
    let label = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("projects-card-hire:shop-signs"))
        .and_then(|element| element.label);
    assert_eq!(label.as_deref(), Some("Hire a Fonso for shop-signs"));
    // With no Alfonso there is no fleet row to name a repository: the card
    // names its folder.
    assert!(words.contains(&"~/Work/Projects/shop-signs".to_owned()));
}

#[test]
fn projects_card_names_the_repository_its_fleet_row_gives_or_else_its_folder() {
    let rt = cards_window();
    let energy = words_in(&rt, &card("home-energy"));
    assert!(
        energy.contains(&"ada-example/home-energy".to_owned()),
        "home-energy's card names its repository: {energy:?}"
    );
    let phrases = words_in(&rt, &card("phrasebook"));
    assert!(
        phrases.contains(&"robin-example/phrasebook".to_owned()),
        "phrasebook's card names the repository of its fleet row: {phrases:?}"
    );
    assert!(phrases.contains(&"2 folders".to_owned()));
    assert!(phrases.contains(&"Mae".to_owned()) && phrases.contains(&"and 1 more".to_owned()));
    // Theodore's fleet row names no repository for trail-photos.
    let photos = words_in(&rt, &card("trail-photos"));
    assert!(
        photos.contains(&"~/Work/Projects/trail-photos".to_owned())
            && !photos
                .iter()
                .any(|words| words.contains("ada-example/trail-photos")),
        "trail-photos' card names its folder: {photos:?}"
    );
}
