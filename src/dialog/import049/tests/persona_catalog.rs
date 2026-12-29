//! The "Open the Catalog" button on a run row whose persona package couldn't
//! be installed: drawn left of Try again in the plain look, both in a line of
//! their own under what the row says, spoken with the row's name, reached by
//! Tab between the row and Try again, and opening the Catalog with the package
//! picked under Personas. Opening it only changes the page: it asks the
//! computer for nothing, so the input gate has nothing to let through.

use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::wire::cloud_catalog::browse::{Kind, Package};
use rune::{Key, Mods};

use super::*;

const PACKAGE: &str = "@cortexkit/persona-swe-head";
const MESSAGE: &str = "This computer doesn't trust the publisher of @cortexkit/persona-swe-head yet, so its persona couldn't be installed.";
const ROW: &str = "r-hook";

/// The recorded run with Hook stopped over its persona's package.
fn persona_run(reason: &str) -> Value {
    let mut run = name_conflict_run();
    assert_eq!(run["rows"][2]["rowId"], json!(ROW));
    run["rows"][2]["stopped"] = json!({
        "code": "persona_install_failed",
        "retryable": true,
        "message": MESSAGE,
        "detail": {"reason": reason, "package": PACKAGE},
    });
    run
}

/// Puts `PACKAGE` on the Catalog's list as an uninstalled persona package, so
/// the Catalog can draw its row and its side once it opens.
fn seed_catalog(s: &mut App) {
    crate::panes::catalog::scenes::fill(s);
    let packages = s
        .data
        .cloud_catalog
        .packages
        .as_mut()
        .expect("packages read");
    packages.retain(|package| package.name != PACKAGE);
    packages.insert(
        0,
        Package {
            name: PACKAGE.into(),
            title: Some("Software head".into()),
            icon: None,
            kind: Kind::Persona,
            version: "1.0.0".into(),
            summary: "Leads a project's work and reviews its hires.".into(),
            first_party: true,
            published_at: "2026-12-01T12:00:00Z".into(),
            memory: None,
            plugin: None,
            ability: None,
        },
    );
}

/// Lets `seconds` go by, on the gate's clock and in frames.
fn pass(rt: &mut Runtime<App>, seconds: f64) {
    rt.update(move |s, _| s.gate_clock += seconds);
    rt.frame(seconds);
    settle(rt, 4);
}

/// Draws frames until `ready` holds, up to a time limit.
fn until_rt(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..120 {
        if ready(rt) {
            return;
        }
        rt.frame(0.05);
    }
    panic!("never reached: {what}");
}

/// A sheet on the run page showing `run`, with `PACKAGE` on the Catalog's
/// list, the gate settled and nothing recorded as authorised or asked yet.
fn open_run(run: Value) -> (Runtime<App>, Sent) {
    let import_id = run["importId"].as_str().unwrap().to_owned();
    let (mut rt, sent) = window(Stage::Import, Some(run.clone()), Watch::Run(run));
    rt.update(move |s, _| {
        seed_catalog(s);
        if let Some(sheet) = opened_mut(s, crate::state::FIRST) {
            sheet.run = Some(import_id);
        }
    });
    pass(&mut rt, 1.);
    until_rt(&mut rt, "both buttons on the failed row", |rt| {
        rect_of(rt, &row_catalog_key(ROW)).is_some() && rect_of(rt, &row_button_key(ROW)).is_some()
    });
    crate::gate::take_authorized();
    crate::gate::take_attempted();
    (rt, sent)
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 4);
}

fn tab(rt: &mut Runtime<App>, back: bool) -> Option<String> {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: back,
            ..Mods::default()
        },
    });
    settle(rt, 4);
    focused(rt)
}

fn waiting_in_catalog(s: &App) -> bool {
    let window = s.windows.get(crate::state::FIRST);
    window.dialog.is_none()
        && window.panes.catalog.chip == Chip::Personas
        && window.panes.catalog.pick == Some(Pick::Package(PACKAGE.into()))
        && s.shown_panes(crate::state::FIRST)
            .iter()
            .any(|(_, component)| matches!(component, crate::views::Component::Catalog))
}

/// Once the Catalog has settled, its side shows the persona card for
/// `PACKAGE` (`Software head`, with `PACKAGE` under it) and its list shows
/// the package's row under the Personas chip.
fn assert_catalog_shows_package(rt: &mut Runtime<App>) {
    until_rt(rt, "the Catalog with the persona package picked", |rt| {
        waiting_in_catalog(&rt.state)
    });
    settle(rt, 6);
    assert!(
        rt.state
            .shown_panes(crate::state::FIRST)
            .iter()
            .any(|(_, component)| matches!(component, crate::views::Component::Package)),
        "the Catalog's side pane is shown"
    );
    let named = rt
        .elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some("catalog-side-name"))
        .expect("the side's persona card names its package");
    assert_eq!(named.text.as_deref(), Some(PACKAGE), "{named:?}");
    assert!(
        rt.elements().iter().any(|element| !element.exiting
            && element.text.as_deref() == Some("Software head")
            && element.rect[0] >= named.rect[0]),
        "the side card is headed with the persona's title"
    );
    let pane = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| matches!(component, crate::views::Component::Catalog))
        .map(|(pane, _)| pane)
        .expect("a Catalog list pane");
    let key = format!("catalog-{pane}-package-{PACKAGE}");
    let row = rt
        .elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(&key))
        .expect("the package's row is in the Personas list");
    assert!(
        row.label
            .as_deref()
            .is_some_and(|label| label.contains("Software head")),
        "the picked row is the persona package: {:?}",
        row.label
    );
}

/// Pressed with the pointer, "Open the Catalog" closes the sheet, opens the
/// Catalog with the package picked under Personas and asks the gate for
/// nothing. The window keeps the closed sheet and the import is still offered
/// from Settings and Projects; Try again beside it still sends the row's
/// retry once and keeps the sheet open.
#[test]
fn open_catalog_by_pointer_picks_the_package_and_leaves_try_again() {
    let run = persona_run("publisher_trust_required");
    let import_id = run["importId"].as_str().unwrap().to_owned();
    let (mut rt, sent) = open_run(run);

    let catalog_rect = rect_of(&rt, &row_catalog_key(ROW)).expect("Open the Catalog is drawn");
    let retry_rect = rect_of(&rt, &row_button_key(ROW)).expect("Try again is drawn");
    assert!(
        catalog_rect[0] + catalog_rect[2] <= retry_rect[0],
        "Open the Catalog stands left of Try again: {catalog_rect:?} vs {retry_rect:?}"
    );
    assert_eq!(
        label_of(&rt, &row_catalog_key(ROW)).as_deref(),
        Some("Open the Catalog, Hook")
    );
    assert_eq!(
        label_of(&rt, &row_button_key(ROW)).as_deref(),
        Some("Try again, Hook")
    );
    let elements = rt.elements();
    let catalog_button = elements
        .iter()
        .find(|element| {
            !element.exiting && element.key.as_deref() == Some(row_catalog_key(ROW).as_str())
        })
        .expect("Open the Catalog element");
    let retry_button = elements
        .iter()
        .find(|element| {
            !element.exiting && element.key.as_deref() == Some(row_button_key(ROW).as_str())
        })
        .expect("Try again element");
    assert_eq!(catalog_button.role, "button");
    assert!(!catalog_button.disabled);
    // Plain look, the same as Try again when no name or tag field is offered.
    assert_eq!(catalog_button.fill, rt.state.palette.sheet);
    assert_eq!(
        catalog_button.border_color,
        Some(rt.state.palette.control_rule)
    );
    assert_eq!(catalog_button.fill, retry_button.fill);
    assert_eq!(catalog_button.border_color, retry_button.border_color);
    // The app's own sentence, which names no package.
    assert_eq!(
        words_of(&rt, &format!("import049-why-{ROW}")).as_deref(),
        Some(alfonso_core::panes::import049::run::UNTRUSTED_PERSONA)
    );
    assert!(!rt.elements().iter().any(|element| {
        !element.exiting
            && [&element.text, &element.label]
                .into_iter()
                .flatten()
                .any(|words| words.contains(PACKAGE))
    }));
    // Another row of the run has no such button.
    assert!(rect_of(&rt, &row_catalog_key("r-ledger")).is_none());

    // Both buttons stay inside the row and in order at small and larger
    // window sizes.
    for size in [(980., 640.), (1280., 800.), (1440., 1000.)] {
        rt.set_viewport(size, 1.);
        settle(&mut rt, 4);
        let row_rect = rect_of(&rt, &row_key(ROW)).expect("the row");
        let catalog_rect = rect_of(&rt, &row_catalog_key(ROW)).expect("Open the Catalog");
        let retry_rect = rect_of(&rt, &row_button_key(ROW)).expect("Try again");
        assert!(
            catalog_rect[0] >= row_rect[0]
                && retry_rect[0] + retry_rect[2] <= row_rect[0] + row_rect[2] + 1.
                && catalog_rect[0] + catalog_rect[2] <= retry_rect[0],
            "{size:?}: both buttons in the row, Open the Catalog left: {catalog_rect:?}, {retry_rect:?}, {row_rect:?}"
        );
    }
    rt.set_viewport((1440., 1000.), 1.);
    pass(&mut rt, 1.);
    crate::gate::take_authorized();
    crate::gate::take_attempted();

    press(&mut rt, &row_catalog_key(ROW));
    assert_catalog_shows_package(&mut rt);

    assert!(
        crate::gate::take_authorized().is_empty(),
        "no gate operation"
    );
    assert!(crate::gate::take_attempted().is_empty(), "not even asked");
    assert!(
        sent_of(&sent, Op::CoreImportRetry).is_empty(),
        "nothing retried"
    );
    assert!(
        rt.state
            .windows
            .get(crate::state::FIRST)
            .import049
            .is_some(),
        "the window keeps the closed sheet for reopening"
    );
    assert!(
        crate::dialog::import049::offered(&rt.state),
        "the import is still offered from Settings and Projects"
    );

    // Reopen the sheet as Settings or Projects does, and Try again works.
    rt.update(crate::dialog::import049::open);
    pass(&mut rt, 1.);
    until_rt(&mut rt, "Try again drawn again and enabled", |rt| {
        rect_of(rt, &row_catalog_key(ROW)).is_some()
            && rt.elements().iter().any(|element| {
                !element.exiting
                    && element.key.as_deref() == Some(row_button_key(ROW).as_str())
                    && !element.disabled
            })
    });
    pass(&mut rt, 1.);
    press(&mut rt, &row_button_key(ROW));
    until_rt(&mut rt, "Try again sent", |_rt| {
        !sent_of(&sent, Op::CoreImportRetry).is_empty()
    });
    settle(&mut rt, 10);
    assert_eq!(
        sent_of(&sent, Op::CoreImportRetry),
        vec![json!({"importId": import_id, "rowId": ROW})]
    );
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "Try again passed once"
    );
    assert_eq!(
        stage(&rt.state),
        Some(Stage::Import),
        "the sheet stays open"
    );
}

/// Tab moves row -> "Open the Catalog" -> "Try again", Return on "Open the
/// Catalog" opens it in the Catalog with no gate and no retry, the arrows
/// still walk the rows alone, and Return on the row itself still means Try
/// again.
#[test]
fn open_catalog_by_keyboard_and_try_again_by_return_on_row() {
    let run = persona_run("review_too_large");
    let import_id = run["importId"].as_str().unwrap().to_owned();
    let (mut rt, sent) = open_run(run);

    let to_row = row_key(ROW);
    rt.update(move |_, tx| crate::ui::focus(tx, to_row));
    pass(&mut rt, 1.);
    assert_eq!(focused(&rt).as_deref(), Some(row_key(ROW).as_str()));

    assert_eq!(
        tab(&mut rt, false).as_deref(),
        Some(row_catalog_key(ROW).as_str()),
        "Tab from the row goes to Open the Catalog"
    );
    let focused_label = rt
        .elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.label);
    assert_eq!(focused_label.as_deref(), Some("Open the Catalog, Hook"));
    assert_eq!(
        tab(&mut rt, false).as_deref(),
        Some(row_button_key(ROW).as_str()),
        "Tab from Open the Catalog goes to Try again"
    );
    assert_eq!(
        tab(&mut rt, true).as_deref(),
        Some(row_catalog_key(ROW).as_str()),
        "Shift+Tab from Try again goes back to Open the Catalog"
    );

    key(&mut rt, Key::Enter);
    assert_catalog_shows_package(&mut rt);
    assert!(
        crate::gate::take_authorized().is_empty(),
        "no gate operation"
    );
    assert!(crate::gate::take_attempted().is_empty(), "not even asked");
    assert!(
        sent_of(&sent, Op::CoreImportRetry).is_empty(),
        "nothing retried"
    );

    // Reopen the sheet: arrows still step through rows and Return on a row
    // still means Try again.
    rt.update(crate::dialog::import049::open);
    pass(&mut rt, 1.);
    until_rt(&mut rt, "the failed row drawn again", |rt| {
        rect_of(rt, &row_key(ROW)).is_some() && rect_of(rt, &row_catalog_key(ROW)).is_some()
    });
    let to_row = row_key(ROW);
    rt.update(move |_, tx| crate::ui::focus(tx, to_row));
    pass(&mut rt, 1.);
    key(&mut rt, Key::Up);
    assert_eq!(focused(&rt).as_deref(), Some(row_key("r-ledger").as_str()));
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt).as_deref(), Some(row_key(ROW).as_str()));
    key(&mut rt, Key::Down);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(row_key("r-load").as_str()),
        "Down moves to the next row, not into the buttons"
    );
    key(&mut rt, Key::Up);
    assert_eq!(focused(&rt).as_deref(), Some(row_key(ROW).as_str()));
    pass(&mut rt, 1.);

    key(&mut rt, Key::Enter);
    until_rt(&mut rt, "Try again sent by Return on the row", |_rt| {
        !sent_of(&sent, Op::CoreImportRetry).is_empty()
    });
    settle(&mut rt, 10);
    assert_eq!(
        sent_of(&sent, Op::CoreImportRetry),
        vec![json!({"importId": import_id, "rowId": ROW})]
    );
    assert_eq!(
        stage(&rt.state),
        Some(Stage::Import),
        "the sheet stays open"
    );
    assert!(
        !waiting_in_catalog(&rt.state),
        "Return on the row never opens Catalog"
    );
}
