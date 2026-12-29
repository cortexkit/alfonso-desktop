//! The rows of a review with much to say: a name keeps its room beside long
//! words, the Fonsos who already have access stand first, a service shows
//! its logo, and the note about connecting stands only while something
//! waits to be connected.

use rune::ElementInfo;

use super::*;
use crate::panes::catalog::tests::{press, until};
use crate::screen_tests::rect_of;
use crate::ui::scale::TITLE;

const SIZES: [(f32, f32); 3] = [(980., 640.), (1100., 760.), (1440., 900.)];
/// A line far longer than any row, with no word that fits one.
const LONG: &str = "When Service Connections sends github ci job failed, or When Service \
                    Connections sends github ci run completed, or \
                    WhenTheNightlyBuildOfEveryRepositoryAndEveryBranchEndsWithSomethingToReport";
const LONG_VERSION: &str =
    "1.0.0-nightly.20261224.build.of.every.branch.and.repository.with.all.its.parts.0123456789";

fn at(size: (f32, f32), scene: impl FnOnce(&mut App) + 'static) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| scene(s));
    settle(&mut rt, 4);
    rt
}

fn contents(size: (f32, f32), scene: impl FnOnce(&mut App) + 'static) -> Runtime<App> {
    let mut rt = at(size, scene);
    press(&mut rt, "catalog-update-details");
    settle(&mut rt, 3);
    rt
}

fn with_test_id(rt: &Runtime<App>, id: &str) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.test_id.as_deref() == Some(id))
        .collect()
}

/// Every title with the test id `id` is at least as wide as its longest
/// word, so it breaks between words only.
fn holds_its_words(rt: &Runtime<App>, id: &str, count: usize, case: &str) {
    let titles = with_test_id(rt, id);
    assert_eq!(titles.len(), count, "{case}: {id}");
    for title in titles {
        let words = title.text.clone().expect("a title is text");
        let longest = words
            .split_whitespace()
            .map(|word| rune::text::measure(word, &[], TITLE, None).0)
            .fold(0., f32::max);
        assert!(
            title.rect[2] + 0.5 >= longest,
            "{case}: “{words}” is {} wide, its longest word {longest}",
            title.rect[2]
        );
    }
}

#[test]
fn a_long_start_stands_under_an_automations_title_as_a_short_one_does() {
    use crate::panes::catalog::review::{FLOW_RUNS_TEST, FLOW_TITLE_TEST};
    for size in SIZES {
        let rt = contents(size, |s| {
            scenes::many::persona_with(s, |review| {
                review["result"]["sections"][0]["facts"][2]["flow"]["runs"] = json!(LONG);
            })
        });
        holds_its_words(&rt, FLOW_TITLE_TEST, 4, &format!("{size:?}"));
        let titles = with_test_id(&rt, FLOW_TITLE_TEST);
        for (title, runs) in titles.iter().zip(with_test_id(&rt, FLOW_RUNS_TEST)) {
            assert_eq!(title.rect[0], runs.rect[0], "{size:?}: one left edge");
            assert!(
                runs.rect[1] >= title.rect[1] + title.rect[3],
                "{size:?}: the start stands under the title"
            );
        }
    }
}

#[test]
fn a_parts_name_keeps_its_room_beside_long_versions() {
    use crate::panes::catalog::review::PART_NAME_TEST;
    for size in SIZES {
        let rt = contents(size, |s| {
            scenes::many::persona_with(s, |review| {
                for row in review["result"]["packages"].as_array_mut().unwrap() {
                    if row["kind"] == "skill" && row["status"] == "updated" {
                        row["from_version"] = json!(LONG_VERSION);
                    }
                }
                for row in review["result"]["update"]["rows"].as_array_mut().unwrap() {
                    if row["package"].as_str().unwrap().contains("skill-") {
                        row["from"]["version"] = json!(LONG_VERSION);
                    }
                }
            })
        });
        holds_its_words(&rt, PART_NAME_TEST, 6, &format!("{size:?}"));
    }
}

#[test]
fn a_services_title_keeps_its_room_beside_a_long_publisher() {
    use crate::panes::catalog::review::PLUGIN_TITLE_TEST;
    let scope = format!("@{}", "every-repository-of-the-whole-company-".repeat(3));
    for size in SIZES {
        let scope = scope.clone();
        let rt = at(size, move |s| {
            scenes::reading_edited(
                s,
                include_str!("../../../../fixtures/catalog-review-v2/sections.json"),
                "app-plugin-from-server",
                |review| {
                    let result = &mut review["result"];
                    let mut plugin = result["packages"][0].clone();
                    plugin["publisher"]["scope"] = json!(scope);
                    plugin["publisher"]
                        .as_object_mut()
                        .unwrap()
                        .remove("first_party");
                    plugin["name"] = json!("@example/plugin-beside");
                    plugin["parents"] = json!([result["packages"][0]["name"]]);
                    result["packages"].as_array_mut().unwrap().push(plugin);
                    let mut fact = result["sections"][0]["facts"][0].clone();
                    fact["package"] = json!("@example/plugin-beside");
                    fact["connector"]["name"] = json!("Issue tracker");
                    result["sections"][0]["facts"]
                        .as_array_mut()
                        .unwrap()
                        .push(fact);
                },
            )
        });
        let titled = with_test_id(&rt, PLUGIN_TITLE_TEST).len();
        assert!(titled >= 1, "the other plugin's card names itself");
        holds_its_words(&rt, PLUGIN_TITLE_TEST, titled, &format!("{size:?}"));
    }
}

const ROW: &str = "approval-pick-alfonsos-";

/// The names of the Fonsos to tick, in the order drawn, each with whether
/// the review holds it ticked.
fn fonsos(rt: &Runtime<App>) -> Vec<(String, bool)> {
    let Some(Dialog::CatalogReview(opened)) = &*rt.state.windows.first().dialog else {
        panic!("no review is open");
    };
    let picked = opened
        .dialog
        .reviewed()
        .and_then(|shown| shown.picked().get("alfonsos").cloned())
        .unwrap_or_default();
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let id = e.key?.strip_prefix(ROW)?.to_owned();
            Some((e.label.unwrap_or_default(), picked.contains(&id)))
        })
        .collect()
}

#[test]
fn who_already_has_access_stands_first_and_stays_there() {
    let mut rt = at((1440., 900.), scenes::many::plugin);
    let opened = fonsos(&rt);
    assert_eq!(opened.len(), scenes::many::OFFERED);
    let ticked = |list: &[(String, bool)]| -> Vec<bool> { list.iter().map(|one| one.1).collect() };
    assert_eq!(ticked(&opened)[..4], [true, true, true, false]);
    let names = |list: &[(String, bool)]| -> Vec<String> {
        list.iter().map(|one| one.0.to_lowercase()).collect()
    };
    // Each group keeps the order of the names.
    let usual = |list: &[String]| list.windows(2).all(|pair| pair[0] <= pair[1]);
    assert!(usual(&names(&opened)[..3]) && usual(&names(&opened)[3..]));
    // Unticking the first moves nothing.
    let first = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|key| key.starts_with(ROW))
        .expect("a Fonso to tick");
    // The list stands at the end of the review.
    rt.update(|_, tx| tx.scroll_page("dialog-content", 100_000));
    until(&mut rt, |rt| {
        let ([_, y, _, h], [_, top, _, height]) = (
            rect_of(rt, &first).unwrap(),
            rect_of(rt, "dialog-content").unwrap(),
        );
        y >= top && y + h <= top + height
    });
    press(&mut rt, &first);
    settle(&mut rt, 3);
    let after = fonsos(&rt);
    assert_eq!(names(&after), names(&opened));
    assert_eq!(ticked(&after)[..4], [false, true, true, false]);
}

#[test]
fn google_workspace_shows_its_logo_and_the_note_goes_once_it_is_connected() {
    use crate::panes::sign_ins::connect_tests::{LETTER_TEST, LOGO_TEST, NOTE};
    let mut rt = at((1440., 900.), scenes::many::plugin);
    assert_eq!(with_test_id(&rt, LOGO_TEST).len(), 1);
    assert!(with_test_id(&rt, LETTER_TEST).is_empty());
    assert!(rect_of(&rt, NOTE).is_some(), "it waits to be signed in to");
    rt.update(|s, _| crate::panes::sign_ins::connect_samples::workspace_row(s, true));
    settle(&mut rt, 3);
    assert_eq!(with_test_id(&rt, LOGO_TEST).len(), 1);
    assert!(rect_of(&rt, NOTE).is_none(), "nothing waits any more");
}

/// A part goes by the title of the Catalog's list. Its exact name stands
/// only where there is no title, but a screen reader hears it either way.
#[test]
fn a_part_shows_its_title_and_says_its_exact_name() {
    let rt = contents((1440., 900.), scenes::many::persona);
    let says = |text: &str| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(text))
    };
    assert!(says(scenes::many::SKILL_TITLE));
    assert!(!says(scenes::many::TITLED_SKILL));
    assert!(says(scenes::many::UNTITLED_SKILL));
    let spoken = format!(
        "{}, {}, 1.1.0",
        scenes::many::SKILL_TITLE,
        scenes::many::TITLED_SKILL
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.label.as_deref() == Some(spoken.as_str())),
        "no row says {spoken:?}"
    );
}

/// The smaller version stands on the name's baseline: lower than the middle
/// of the name's line, where the two were lined up by their middles.
#[test]
fn a_version_stands_on_its_names_baseline() {
    use crate::panes::catalog::review::{PART_NAME_TEST, PART_VERSION_TEST};
    let rt = contents((1440., 900.), scenes::many::persona);
    let names = with_test_id(&rt, PART_NAME_TEST);
    let versions = with_test_id(&rt, PART_VERSION_TEST);
    assert_eq!(names.len(), versions.len());
    let middle = |e: &ElementInfo| e.rect[1] + e.rect[3] / 2.;
    for (name, version) in names.iter().zip(&versions) {
        assert!(
            version.rect[1] + version.rect[3] <= name.rect[1] + name.rect[3] + 2.
                && middle(version) > middle(name),
            "{:?}: {:?} beside {:?}",
            name.text,
            version.rect,
            name.rect
        );
    }
}

/// One question for three plugins is one list, under the words the service
/// asks it in.
#[test]
fn one_question_for_several_plugins_is_one_list() {
    let rt = at((1440., 900.), scenes::many::shared_list);
    assert_eq!(fonsos(&rt).len(), scenes::many::OFFERED);
    let question = "Which Fonsos may use Alpha (@example), Beta (@example) and Gamma (@example)?";
    let asked = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(question))
        .count();
    assert_eq!(asked, 1);
}

/// The page an installation ends on names the package by its title, with the
/// package's own logo, and shows the logo of the service it signs in to.
#[test]
fn the_installations_last_page_shows_titles_and_logos() {
    use crate::panes::sign_ins::connect_samples::Installed;
    use crate::panes::sign_ins::connect_tests::{LETTER_TEST, LOGO_TEST};
    let rt = at((1440., 900.), |s| {
        scenes::permissions::after_install(s, Installed::One)
    });
    let in_dialog: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains("/dialog-surface/"))
        .collect();
    let says = |text: &str| in_dialog.iter().any(|e| e.text.as_deref() == Some(text));
    assert!(says("Gmail"));
    assert!(!says("@cortexkit/plugin-gmail"));
    assert_eq!(
        in_dialog
            .iter()
            .filter(|e| e.test_id.as_deref() == Some("catalog-package-logo"))
            .count(),
        1
    );
    assert_eq!(with_test_id(&rt, LOGO_TEST).len(), 1);
    assert!(with_test_id(&rt, LETTER_TEST).is_empty());
}
