//! The services on the Sign-ins & keys page: under an opened sign-in or key
//! the ones that use it, and below the list the ones that need no sign-in.
//! The window reads a recorded overview from a stand-in for Service
//! Connections, as the app reads the live one, its rows renamed for the
//! pictures. The vault's rows are made up.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::uses::{Listing, Section};
use rune::render::write_png;
use rune::{ElementInfo, Key, Runtime, TextEdit};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::{focused, in_sight, key, row_key, scenes, wait, washed, words};
use crate::dialog::Dialog;
use crate::holder::pane_key;
use crate::panes::sign_ins::outside::Below;
use crate::panes::sign_ins::scenes::Preview;
use crate::panes::sign_ins::services::{free_key, services_key};
use crate::panes::sign_ins::{State, TITLE, actions, search, viewport_key};
use crate::screen_tests::gpu::Pictures;
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};
use crate::state::App;

const OVERVIEW: &[u8] = include_bytes!("../../../../fixtures/connections-app-v1.17/overview.json");
/// The recorded overview's two connections that need no sign-in, which the
/// tests name Weather and Public holidays.
const WEATHER: &str = "plugin-ck__linear";
const HOLIDAYS: &str = "plugin-ck__mcp";
const HEADING: &str = "SERVICES WITHOUT A SIGN-IN";

/// What the stand-in for Service Connections does with a read of its
/// overview.
enum Answer {
    /// Leaves it unanswered.
    Hold,
    Refuse,
    Overview(Value),
}

thread_local! {
    static ANSWER: RefCell<Answer> = const { RefCell::new(Answer::Hold) };
    /// How many times the overview changed.
    static CHANGES: Cell<u32> = const { Cell::new(0) };
}

/// A Google sign-in that two services use.
const PERSONAL: &str = "google:personal";
/// A second Google sign-in, on another account, that a service of the
/// same name as one of the first's uses.
const WORK: &str = "google:work";
/// An OpenAI key, labelled, whose services include one with a long name.
const RESEARCH: &str = "apikey:openai:research";
const LONG_NAME: &str = "Weekly research digest for the Acme applied science group, gathering every shared notebook, experiment log, dataset change and model evaluation summary from the past seven days into one message for the whole team, with links back to each source";
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
/// A service with a long name on a long account of its own, which crowd the
/// line's button together.
const CROWDED_NAME: &str = "Shared drive activity digest for the applied science group’s quarterly planning and review folders";
const CROWDED_ACCOUNT: &str =
    "applied-science-quarterly-planning-shared-mailbox@research.example.com";
/// The narrow pane the crowded line is drawn in, in points.
const NARROW_PANE: f32 = 540.;
const EMPTY_LIST: &str = alfonso_core::sign_ins::words::EMPTY_LIST;

fn rows() -> Vec<Value> {
    let mut claude = scenes::connector(
        "claude",
        "Claude",
        "ai_models",
        "ok",
        Some("anthropic"),
        false,
    );
    claude["plan"] = json!({"tier":"max_20x","name":"Max 20x","source":"detected"});
    let mut research =
        scenes::connector(RESEARCH, "OpenAI", "ai_models", "ok", Some("openai"), true);
    research["label"] = json!("research");
    let mut work = scenes::connector(WORK, "Google", "communication", "ok", None, false);
    work["identity"] = json!("work@example.com");
    vec![
        claude,
        research,
        scenes::connector("apikey:brave", "Brave Search", "search", "ok", None, true),
        scenes::connector(PERSONAL, "Google", "communication", "ok", None, false),
        work,
    ]
}

/// The connection `id`, used through the sign-in or key `credential`, in
/// the shape of the recorded overview's row that names one.
fn linked(credential: &str, id: &str, name: &str, account: &str) -> Value {
    let mut row = recorded()["connections"][0].clone();
    assert!(row["credential"].is_string(), "{row}");
    row["credential"] = json!(credential);
    row["connection_id"] = json!(id);
    row["name"] = json!(name);
    row["account"] = json!(account);
    row
}

fn recorded() -> Value {
    serde_json::from_slice(OVERVIEW).expect("the recorded overview")
}

/// The recorded overview with `linked` as its connections that name a
/// credential. The page has no bots here. The rows that wait for a sign-in,
/// are switched off or aren't checked yet stay, and so does Exa's, whose
/// key only its search provider names: the page lists none of them.
fn with_linked(linked: Vec<Value>) -> Value {
    let mut body = recorded();
    body["bots"] = json!([]);
    let rows = body["connections"].as_array_mut().unwrap();
    rows.retain(|row| row["credential"].is_null());
    for row in rows.iter_mut() {
        match row["connection_id"].as_str() {
            Some(WEATHER) => row["name"] = json!("Weather"),
            Some(HOLIDAYS) => row["name"] = json!("Public holidays"),
            _ => {}
        }
    }
    rows.splice(0..0, linked);
    body
}

/// `body` without the connections that need no sign-in.
fn none_free(mut body: Value) -> Value {
    body["connections"]
        .as_array_mut()
        .unwrap()
        .retain(|row| !matches!(row["connection_id"].as_str(), Some(WEATHER | HOLIDAYS)));
    body
}

/// The research key's two services.
fn research() -> Vec<Value> {
    vec![
        linked(RESEARCH, "digest", LONG_NAME, "research"),
        linked(
            RESEARCH,
            "usage",
            "Model usage report",
            "Acme research workspace",
        ),
    ]
}

/// Every service the pictures draw. Each line's account is given; the ones
/// that only repeat the account their row shows are left off the line.
fn services() -> Value {
    let mut all = vec![
        linked(PERSONAL, "gmail", "Gmail", "person@example.com"),
        linked(
            PERSONAL,
            "calendar",
            "Google Calendar",
            "person@example.com",
        ),
        linked(WORK, "work-gmail", "Gmail", "work@example.com"),
    ];
    all.extend(research());
    with_linked(all)
}

/// The same overview with services for other entries only, and none without
/// a sign-in: what an entry with no services shows.
fn services_elsewhere() -> Value {
    none_free(with_linked(research()))
}

/// Every service, and under the work sign-in a second one whose long name
/// and long account crowd its button.
fn services_crowded() -> Value {
    let mut all = services();
    all["connections"]
        .as_array_mut()
        .unwrap()
        .insert(3, linked(WORK, "drive", CROWDED_NAME, CROWDED_ACCOUNT));
    all
}

/// Every service, the last one without a sign-in under a long name and on
/// a long account, which crowd its button.
fn services_free_crowded() -> Value {
    let mut all = services();
    let rows = all["connections"].as_array_mut().unwrap();
    let holidays = rows
        .iter_mut()
        .find(|row| row["connection_id"] == HOLIDAYS)
        .unwrap();
    holidays["name"] = json!(CROWDED_NAME);
    holidays["account"] = json!(CROWDED_ACCOUNT);
    all
}

/// Only the services that need no sign-in.
fn services_without_sign_in() -> Value {
    with_linked(Vec::new())
}

/// An overview that lists no service at all.
fn no_services() -> Value {
    let mut body = recorded();
    for list in ["connections", "bots", "search"] {
        body[list] = json!([]);
    }
    body
}

/// Shows the page with the made-up rows, the row `opened` open, and Service
/// Connections answering with `overview`.
fn show(s: &mut App, opened: Option<&str>, overview: Value) {
    show_rows(s, rows(), opened, Answer::Overview(overview));
}

/// Shows the page with a vault that lists no sign-in or key at all.
fn show_empty(s: &mut App, overview: Value) {
    show_rows(s, Vec::new(), None, Answer::Overview(overview));
}

fn show_rows(s: &mut App, rows: Vec<Value>, opened: Option<&str>, overview: Answer) {
    s.windows.scene_mut().gate.look_only();
    ANSWER.set(overview);
    s.data.connections.calls = Some(Arc::new(answer));
    let place = s
        .views()
        .iter()
        .find(|view| view.template_name() == TITLE)
        .expect("Sign-ins & keys is a place")
        .id
        .clone();
    s.show_view(&place);
    let mut vault = scenes::inventory(rows, false);
    if let Some(id) = opened {
        assert!(vault.open_row(id));
    }
    *s.panes.sign_ins = State {
        vault,
        preview: Some(Preview::Rest),
        ..State::default()
    };
}

/// Service Connections' answer to a read of its overview, wrapped as its
/// management surface wraps it.
fn answer(request: &alfonso_core::wire::Request) -> Option<Result<Vec<u8>, CallError>> {
    let body: Value = serde_json::from_slice(&request.2).unwrap();
    assert_eq!(body["method"], "connections.overview", "{body}");
    ANSWER.with_borrow(|answer| match answer {
        Answer::Hold => None,
        Answer::Refuse => Some(Err(CallError::Module(ErrorBody::new(
            "unavailable",
            "not running",
        )))),
        Answer::Overview(overview) => Some(Ok(
            serde_json::to_vec(&json!({ "result": overview })).unwrap()
        )),
    })
}

/// Waits until the stand-in's answer has reached the page: its overview is
/// the one held, or its refusal is noted.
fn wait_read(rt: &mut Runtime<App>) {
    let digest = ANSWER.with_borrow(|answer| match answer {
        Answer::Overview(overview) => Some(overview["digest"].as_str().unwrap().to_owned()),
        _ => None,
    });
    wait(rt, "Service Connections was read", |rt| {
        let held = &rt.state.data.connections;
        match &digest {
            Some(digest) => held
                .overview
                .as_ref()
                .is_some_and(|overview| overview.digest == *digest),
            None => held.failed,
        }
    });
    rt.frame(0.);
}

/// Service Connections says its overview changed, and gives `answer` to the
/// read that follows.
fn now_answers(rt: &mut Runtime<App>, mut answer: Answer) {
    // A digest names one overview, so each change has its own.
    let digest = format!("sha256:changed-{}", CHANGES.replace(CHANGES.get() + 1));
    if let Answer::Overview(overview) = &mut answer {
        overview["digest"] = json!(digest);
    }
    ANSWER.set(answer);
    rt.update(|s, _| crate::source::connections::frame_for_test(s, &digest));
    wait_read(rt);
}

fn section_of(id: &str) -> Section {
    if id == RESEARCH {
        Section::AiModels
    } else {
        Section::Communication
    }
}

/// The page at `size` as `setup` shows it, the list scrolled until `target`
/// is in sight.
fn page(size: (f32, f32), setup: impl FnOnce(&mut App), target: &str) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| setup(s));
    wait_read(&mut rt);
    bring(&mut rt, target);
    rt
}

/// The window, `height` points tall, whose Sign-ins pane is `width` points
/// wide beside the rail the window opens with.
fn window_for_pane(width: f32, height: f32) -> (f32, f32) {
    let mut window = 980.;
    for _ in 0..4 {
        let mut rt = window_of((window, height));
        rt.update(|s, _| show(s, None, no_services()));
        settle(&mut rt, 10);
        let pane = rect_of(&rt, &pane_key(1)).expect("the pane is drawn")[2];
        if (pane - width).abs() < 0.5 {
            return (window, height);
        }
        window -= pane - width;
    }
    panic!("no window gives a pane {width} points wide");
}

fn bring(rt: &mut Runtime<App>, target: &str) {
    let key = target.to_owned();
    rt.update(move |_, tx| tx.scroll_into_view_in(viewport_key(1), key));
    wait(rt, &format!("{target} came into sight"), |rt| {
        in_sight(rt, target)
    });
    settle(rt, 3);
}

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn bottom([_, y, _, h]: [f32; 4]) -> f32 {
    y + h
}

fn right([x, _, w, _]: [f32; 4]) -> f32 {
    x + w
}

/// Whether `inner` lies inside `outer`, give or take half a point.
fn inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && right(inner) <= right(outer) + 0.5
        && bottom(inner) <= bottom(outer) + 0.5
}

/// Text drawn whole: nothing cut, its laid-out words inside its box, and
/// its box wholly in sight.
fn assert_whole(rt: &Runtime<App>, key: &str) -> ElementInfo {
    let words = element(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    assert!(!words.text_cut, "{key} is cut short");
    let [w, h] = words.text_size.expect("words have a laid-out size");
    assert!(
        w <= words.rect[2] + 0.5 && h <= words.rect[3] + 0.5,
        "{key}'s words ({w}×{h}) overflow their box {:?}",
        words.rect
    );
    assert!(
        inside(words.rect, words.visible) && inside(words.visible, words.rect),
        "{key} is clipped: drawn {:?}, in sight {:?}",
        words.rect,
        words.visible
    );
    words
}

/// Whether `a` and `b` share more than half a point each way.
fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < right(b) - 0.5
        && b[0] < right(a) - 0.5
        && a[1] < bottom(b) - 0.5
        && b[1] < bottom(a) - 0.5
}

/// Where a service's line put its parts.
struct Placed {
    /// The account sits under the name, not beside it.
    account_below: bool,
    /// Rules and history… sits under the words, not at the end of the line.
    stacked: bool,
}

/// Checks one service's line, keyed `line`, inside the card or section
/// `within`: its name and any account drawn whole and in sight, the account
/// only when `account` names it, beside the name or under it; and its Rules
/// and history… whole, in sight and clear of the words, either at the end
/// of the line or under the words at the line's start.
fn assert_line(rt: &Runtime<App>, line: &str, within: [f32; 4], account: Option<&str>) -> Placed {
    let drawn_line = element(rt, line).unwrap_or_else(|| panic!("{line} is drawn"));
    let row = drawn_line.rect;
    assert!(inside(row, within), "{line} {row:?} leaves {within:?}");
    let name = assert_whole(rt, &format!("{line}-name")).rect;
    let rules = element(rt, &format!("{line}-rules")).expect("the line has Rules and history…");
    assert!(
        inside(rules.rect, row) && inside(rules.rect, rules.visible),
        "{line}'s Rules and history… is cut off: {:?} in sight of {:?}",
        rules.visible,
        rules.rect
    );
    let rules = rules.rect;
    // The words' extent: the name, and the account where it is drawn.
    let mut words = name;
    let mut account_below = false;
    match account {
        Some(account) => {
            let drawn = assert_whole(rt, &format!("{line}-account"));
            assert_eq!(drawn.text.as_deref(), Some(account));
            assert!(
                !overlap(drawn.rect, name),
                "{line}'s account overlaps its name"
            );
            account_below = drawn.rect[1] >= bottom(name) - 0.5;
            assert!(
                account_below || drawn.rect[0] >= right(name),
                "{line}'s account is neither beside its name nor under it"
            );
            words = [
                words[0].min(drawn.rect[0]),
                words[1].min(drawn.rect[1]),
                right(words).max(right(drawn.rect)) - words[0].min(drawn.rect[0]),
                bottom(words).max(bottom(drawn.rect)) - words[1].min(drawn.rect[1]),
            ];
        }
        None => assert!(
            element(rt, &format!("{line}-account")).is_none(),
            "{line} repeats an account"
        ),
    }
    // A line in a card of its own carries the card's padding.
    let [start, _, end, _] = drawn_line.inset;
    let stacked = rules[1] >= bottom(words) - 0.5;
    if stacked {
        assert!(
            (rules[0] - (row[0] + start)).abs() <= 0.5,
            "{line}'s Rules and history… under the words doesn't start the line"
        );
    } else {
        assert!(
            (right(rules) - (right(row) - end)).abs() <= 0.5,
            "{line}'s Rules and history… doesn't end the line"
        );
        assert!(
            right(words) <= rules[0],
            "{line}'s words run under its Rules and history…"
        );
    }
    Placed {
        account_below,
        stacked,
    }
}

/// [`assert_line`] for a line whose words fit on one line beside its Rules
/// and history…, which ends the line.
fn assert_one_line(rt: &Runtime<App>, line: &str, within: [f32; 4], account: Option<&str>) {
    let placed = assert_line(rt, line, within, account);
    assert!(
        !placed.stacked,
        "{line}'s Rules and history… doesn't end the line"
    );
    assert!(
        !placed.account_below,
        "{line}'s account left its name's line"
    );
}

/// The lines keyed `lines` stand one under another without touching.
fn assert_stacked(rt: &Runtime<App>, lines: &[String]) {
    for pair in lines.windows(2) {
        let (above, below) = (
            rect_of(rt, &pair[0]).unwrap(),
            rect_of(rt, &pair[1]).unwrap(),
        );
        assert!(
            bottom(above) <= below[1] + 0.5,
            "{} overlaps {}",
            pair[0],
            pair[1]
        );
    }
}

fn card_key(id: &str) -> String {
    row_key(1, section_of(id), id)
}

fn services_of(id: &str) -> String {
    services_key(1, &Listing::new(section_of(id), id))
}

#[test]
fn lists_a_shared_sign_ins_services_under_it() {
    for size in SIZES {
        let rt = page(
            size,
            |s| show(s, Some(PERSONAL), services()),
            &card_key(PERSONAL),
        );
        let card = rect_of(&rt, &card_key(PERSONAL)).unwrap();
        let section = rect_of(&rt, &services_of(PERSONAL)).expect("the services are drawn");
        assert!(
            inside(section, card),
            "the services leave their card at {size:?}"
        );
        let heading = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some("Services") && e.role == "heading")
            .expect("the services have their heading");
        let fact = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some("Signed in as"))
            .expect("the sign-in's account is drawn");
        assert_eq!(
            heading.rect[0], fact.rect[0],
            "the services start where the row's facts do"
        );
        let lines = ["gmail", "calendar"].map(|id| format!("{}-{id}", services_of(PERSONAL)));
        for line in &lines {
            // Both use the sign-in's own account, which the row shows.
            assert_one_line(&rt, line, section, None);
        }
        assert_stacked(&rt, &lines);
        assert!(heading.rect[1] < rect_of(&rt, &lines[0]).unwrap()[1]);
        for label in [
            "Rules and history for Gmail, person@example.com",
            "Rules and history for Google Calendar, person@example.com",
        ] {
            assert!(
                labelled(&rt, label).is_some(),
                "no control is called {label}"
            );
        }
    }
}

#[test]
fn tells_same_named_services_apart_by_their_accounts() {
    let rt = page(
        (1280., 800.),
        |s| show(s, Some(WORK), services()),
        &card_key(WORK),
    );
    let section = rect_of(&rt, &services_of(WORK)).expect("the services are drawn");
    assert_one_line(
        &rt,
        &format!("{}-work-gmail", services_of(WORK)),
        section,
        None,
    );
    assert!(labelled(&rt, "Rules and history for Gmail, work@example.com").is_some());
    // The other sign-in's Gmail isn't drawn: only the open row shows its
    // services.
    assert!(rect_of(&rt, &services_of(PERSONAL)).is_none());
}

#[test]
fn shows_an_account_only_where_it_differs_and_wraps_a_long_name() {
    for size in SIZES {
        let rt = page(
            size,
            |s| show(s, Some(RESEARCH), services()),
            &card_key(RESEARCH),
        );
        let section = rect_of(&rt, &services_of(RESEARCH)).expect("the services are drawn");
        assert!(inside(section, rect_of(&rt, &card_key(RESEARCH)).unwrap()));
        let digest = format!("{}-digest", services_of(RESEARCH));
        let usage = format!("{}-usage", services_of(RESEARCH));
        // The digest's account is the key's own label, which the row shows.
        assert!(!assert_line(&rt, &digest, section, None).stacked);
        assert_one_line(&rt, &usage, section, Some("Acme research workspace"));
        assert_stacked(&rt, &[digest.clone(), usage]);
        let name = element(&rt, &format!("{digest}-name")).unwrap();
        assert_eq!(name.text.as_deref(), Some(LONG_NAME));
        assert!(
            name.rect[3] > 30.,
            "the long name wraps onto more lines at {size:?}"
        );
        assert!(labelled(&rt, &format!("Rules and history for {LONG_NAME}, research")).is_some());
    }
}

#[test]
fn lists_services_without_a_sign_in_below_the_entries() {
    for size in SIZES {
        let last = free_key(1, HOLIDAYS);
        let rt = page(size, |s| show(s, None, services()), &last);
        let heading = top_of(&rt, HEADING).expect("the group has its heading");
        assert!(
            heading >= bottom(rect_of(&rt, &card_key(WORK)).unwrap()) - 0.5,
            "the group comes below the saved entries"
        );
        let cards = [WEATHER, HOLIDAYS].map(|id| free_key(1, id));
        for card in &cards {
            let rect = rect_of(&rt, card).unwrap();
            assert!(rect[1] > heading);
            let line = format!("{card}-line");
            assert_one_line(&rt, &line, rect, None);
            // Nothing in a card acts on a key: its one control is Rules and
            // history….
            let controls: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.focusable && inside(e.rect, rect))
                .filter_map(|e| e.key)
                .collect();
            assert_eq!(controls, [format!("{line}-rules")]);
        }
        assert_stacked(&rt, &cards);
        assert!(labelled(&rt, "Rules and history for Weather").is_some());
        assert!(labelled(&rt, "Rules and history for Public holidays").is_some());
    }
}

/// Each element's key, place, words, spoken label and role.
type Drawn = Vec<(
    Option<String>,
    [f32; 4],
    Option<String>,
    Option<String>,
    &'static str,
)>;

fn drawn(rt: &Runtime<App>) -> Drawn {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .map(|e| (e.key, e.rect, e.text, e.label, e.role))
        .collect()
}

#[test]
fn with_nothing_for_an_entry_leaves_the_page_as_it_was() {
    for opened in [None, Some("claude"), Some(PERSONAL)] {
        let target = opened.map_or_else(|| card_key(WORK), card_key_any);
        let before = page((1280., 800.), |s| show(s, opened, no_services()), &target);
        let after = page(
            (1280., 800.),
            |s| show(s, opened, services_elsewhere()),
            &target,
        );
        let before = drawn(&before);
        assert!(
            before
                .iter()
                .any(|(_, _, text, _, _)| text.as_deref() == Some("Google"))
        );
        assert_eq!(
            before,
            drawn(&after),
            "the page changed with {opened:?} open"
        );
    }
}

/// The card key of any made-up row.
fn card_key_any(id: &str) -> String {
    if id == "claude" {
        row_key(1, Section::AiModels, id)
    } else {
        card_key(id)
    }
}

// ---- A crowded line, and a vault with nothing in it

fn crowded_line() -> String {
    format!("{}-drive", services_of(WORK))
}

/// Checks the crowded line and its neighbour on an opened work sign-in:
/// both whole and in sight, the crowded line's account under its name, and
/// its Rules and history… under the words when `stacked`. Gmail's short
/// line keeps its button at its end either way.
fn assert_crowded(rt: &Runtime<App>, stacked: bool) {
    let section = rect_of(rt, &services_of(WORK)).expect("the services are drawn");
    assert!(inside(section, rect_of(rt, &card_key(WORK)).unwrap()));
    let line = crowded_line();
    let placed = assert_line(rt, &line, section, Some(CROWDED_ACCOUNT));
    assert!(
        placed.account_below,
        "the crowded account stays beside its name"
    );
    assert_eq!(
        placed.stacked, stacked,
        "Rules and history… is in the wrong place"
    );
    let name = element(rt, &format!("{line}-name")).unwrap();
    assert_eq!(name.text.as_deref(), Some(CROWDED_NAME));
    let gmail = format!("{}-work-gmail", services_of(WORK));
    assert_one_line(rt, &gmail, section, None);
    assert_stacked(rt, &[gmail, line]);
    assert!(
        labelled(
            rt,
            &format!("Rules and history for {CROWDED_NAME}, {CROWDED_ACCOUNT}")
        )
        .is_some()
    );
}

#[test]
fn puts_a_crowding_account_under_its_name() {
    let rt = page(
        (980., 640.),
        |s| show(s, Some(WORK), services_crowded()),
        &card_key(WORK),
    );
    assert_crowded(&rt, false);
}

#[test]
fn puts_the_button_under_crowded_words_in_a_narrow_pane() {
    let size = window_for_pane(NARROW_PANE, 640.);
    let rt = page(
        size,
        |s| show(s, Some(WORK), services_crowded()),
        &card_key(WORK),
    );
    let pane = rect_of(&rt, &pane_key(1)).unwrap()[2];
    assert!((pane - NARROW_PANE).abs() < 0.5, "the pane is {pane} wide");
    assert_crowded(&rt, true);
}

#[test]
fn a_crowded_service_without_a_sign_in_is_drawn_whole_in_a_wide_and_a_narrow_pane() {
    for (size, stacked) in [
        ((980., 640.), false),
        (window_for_pane(NARROW_PANE, 640.), true),
    ] {
        let card = free_key(1, HOLIDAYS);
        let rt = page(size, |s| show(s, None, services_free_crowded()), &card);
        let rect = rect_of(&rt, &card).unwrap();
        let placed = assert_line(&rt, &format!("{card}-line"), rect, Some(CROWDED_ACCOUNT));
        assert!(placed.account_below, "at {size:?}");
        assert_eq!(placed.stacked, stacked, "at {size:?}");
        let above = free_key(1, WEATHER);
        assert_one_line(
            &rt,
            &format!("{above}-line"),
            rect_of(&rt, &above).unwrap(),
            None,
        );
        assert_stacked(&rt, &[above, card]);
    }
}

#[test]
fn lists_services_without_a_sign_in_in_place_of_an_empty_list() {
    for size in SIZES {
        let last = free_key(1, HOLIDAYS);
        let rt = page(size, |s| show_empty(s, services_without_sign_in()), &last);
        assert!(!words(&rt, EMPTY_LIST), "the list still says it is empty");
        let heading = top_of(&rt, HEADING).expect("the group has its heading");
        let cards = [WEATHER, HOLIDAYS].map(|id| free_key(1, id));
        for card in &cards {
            let rect = rect_of(&rt, card).unwrap();
            assert!(rect[1] > heading);
            assert_one_line(&rt, &format!("{card}-line"), rect, None);
        }
        assert_stacked(&rt, &cards);
        assert!(labelled(&rt, "Rules and history for Weather").is_some());
        assert!(labelled(&rt, "Rules and history for Public holidays").is_some());
    }
    // With no service either, the empty list says so.
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| show_empty(s, no_services()));
    wait(&mut rt, "the empty list says so", |rt| {
        words(rt, EMPTY_LIST)
    });
    assert!(top_of(&rt, HEADING).is_none());
}

// ---- Opening the rules, and the keys

/// The page at `size` for presses and keys, with the keyboard on its list.
fn live(size: (f32, f32), rows: Vec<Value>, opened: Option<&str>, overview: Value) -> Runtime<App> {
    let mut rt = window_of(size);
    let opened = opened.map(str::to_owned);
    rt.update(move |s, tx| {
        show_rows(s, rows, opened.as_deref(), Answer::Overview(overview));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        crate::ui::focus(tx, pane_key(1));
    });
    wait_read(&mut rt);
    wait(&mut rt, "the list has the keyboard", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt
}

/// The rules dialog the window shows: whose connection's rules, and its
/// title.
fn rules_open(rt: &Runtime<App>) -> Option<(String, String)> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::ConnectionRules(opened)) => {
            Some((opened.state.connection.clone(), opened.name.clone()))
        }
        _ => None,
    }
}

/// Checks that the rules open are `connection`'s, under `title`, and closes
/// them.
fn assert_rules(rt: &mut Runtime<App>, connection: &str, title: &str) {
    wait(rt, &format!("{title}'s rules opened"), |rt| {
        rules_open(rt).is_some()
    });
    assert_eq!(
        rules_open(rt),
        Some((connection.to_owned(), title.to_owned())),
        "the rules open are another connection's"
    );
    key(rt, Key::Escape);
    wait(rt, "the rules closed", |rt| {
        rules_open(rt).is_none() && element(rt, crate::dialog::SURFACE).is_none()
    });
}

fn picked(rt: &Runtime<App>) -> Option<Below> {
    rt.state.panes.sign_ins.outside.picked.clone()
}

fn service(id: &str) -> Option<Below> {
    Some(Below::Service(id.to_owned()))
}

/// Whether the one row drawn with the keyboard's wash is keyed `key`.
fn washed_row(rt: &Runtime<App>, key: &str) -> bool {
    matches!(washed(rt)[..], [row] if rect_of(rt, key) == Some(row))
}

#[test]
fn each_service_opens_its_own_rules_by_pointer_and_by_keyboard() {
    // Two services on one sign-in, then two that need none.
    let services = [
        (
            "Rules and history for Gmail, person@example.com",
            "gmail",
            "Gmail · person@example.com",
        ),
        (
            "Rules and history for Google Calendar, person@example.com",
            "calendar",
            "Google Calendar · person@example.com",
        ),
        ("Rules and history for Weather", WEATHER, "Weather"),
        (
            "Rules and history for Public holidays",
            HOLIDAYS,
            "Public holidays",
        ),
    ];
    // Tall enough to show every line at once.
    let mut rt = live((1280., 1400.), rows(), Some(PERSONAL), self::services());
    for (label, connection, title) in services {
        wait(&mut rt, label, |rt| labelled(rt, label).is_some());
        let button = labelled(&rt, label).unwrap();
        click(&mut rt, button);
        assert_rules(&mut rt, connection, title);
        // The keyboard went back to the button, and Return opens them again.
        let on_button = |rt: &Runtime<App>| {
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.focused && e.label.as_deref() == Some(label))
        };
        wait(&mut rt, "the button has the keyboard again", on_button);
        key(&mut rt, Key::Enter);
        assert_rules(&mut rt, connection, title);
        wait(&mut rt, "and once more", on_button);
    }
}

#[test]
fn the_arrow_keys_reach_the_services_and_return_opens_the_picked_ones_rules() {
    let mut rt = live((1280., 800.), rows(), None, services());
    let last_row = Listing::new(section_of(WORK), WORK);
    key(&mut rt, Key::End);
    assert_eq!(picked(&rt), service(HOLIDAYS), "End goes to the last row");
    let card = free_key(1, HOLIDAYS);
    wait(&mut rt, "End brought it into sight, marked", |rt| {
        in_sight(rt, &card) && washed_row(rt, &card)
    });
    key(&mut rt, Key::Down);
    assert_eq!(picked(&rt), service(HOLIDAYS), "nothing is below it");
    key(&mut rt, Key::Up);
    assert_eq!(picked(&rt), service(WEATHER));
    key(&mut rt, Key::Up);
    assert_eq!(picked(&rt), None, "Up goes back to the vault's rows");
    assert_eq!(
        actions::picked(&rt.state.panes.sign_ins),
        Some(last_row.clone())
    );
    key(&mut rt, Key::Home);
    // One key a row, from the first of the vault's to the first service.
    for _ in 1..rows().len() {
        key(&mut rt, Key::Down);
        assert_eq!(picked(&rt), None);
    }
    assert_eq!(actions::picked(&rt.state.panes.sign_ins), Some(last_row));
    key(&mut rt, Key::Down);
    assert_eq!(picked(&rt), service(WEATHER));
    // A service has nothing to open or close in place.
    for arrow in [Key::Right, Key::Left] {
        key(&mut rt, arrow);
        assert_eq!(picked(&rt), service(WEATHER));
        assert!(rules_open(&rt).is_none());
        assert!(rt.state.panes.sign_ins.vault.opened_row().is_none());
    }
    key(&mut rt, Key::Enter);
    assert_rules(&mut rt, WEATHER, "Weather");
    wait(&mut rt, "the list has the keyboard again", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    key(&mut rt, Key::Down);
    assert_eq!(picked(&rt), service(HOLIDAYS), "the keys go on from there");
    key(&mut rt, Key::Home);
    assert_eq!(picked(&rt), None);

    // With nothing in the vault, the services are the whole list.
    let mut rt = live((1280., 800.), Vec::new(), None, services_without_sign_in());
    for (press, at) in [
        (Key::Down, WEATHER),
        (Key::Up, WEATHER),
        (Key::Down, HOLIDAYS),
        (Key::Home, WEATHER),
    ] {
        key(&mut rt, press);
        assert_eq!(picked(&rt), service(at));
    }
    key(&mut rt, Key::Enter);
    assert_rules(&mut rt, WEATHER, "Weather");
}

fn type_search(rt: &mut Runtime<App>, typed: &str) {
    let typed = typed.to_owned();
    rt.update(|s, _| s.panes.sign_ins.search = TextEdit::new(typed));
    settle(rt, 2);
}

#[test]
fn the_search_keeps_the_services_it_finds() {
    let mut rt = live((1280., 1400.), rows(), None, services());
    let shown = |rt: &Runtime<App>| {
        (
            rect_of(rt, &card_key(WORK)).is_some(),
            rect_of(rt, &free_key(1, WEATHER)).is_some(),
            rect_of(rt, &free_key(1, HOLIDAYS)).is_some(),
        )
    };
    assert_eq!(shown(&rt), (true, true, true));
    key(&mut rt, Key::End);
    assert_eq!(picked(&rt), service(HOLIDAYS));
    for (typed, found) in [
        ("weather", (false, true, false)),
        ("HOLI", (false, false, true)),
        ("services without", (false, true, true)),
        ("work@", (true, false, false)),
    ] {
        type_search(&mut rt, typed);
        assert_eq!(shown(&rt), found, "{typed}");
        assert_eq!(
            top_of(&rt, HEADING).is_some(),
            found.1 || found.2,
            "{typed}"
        );
    }
    // The picked service is out of sight now: a key acts on a row in sight.
    key(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert!(rules_open(&rt).is_none(), "a hidden service opened");
    type_search(&mut rt, "nothing like it");
    assert!(words(&rt, "Nothing matches “nothing like it”."));
    assert!(top_of(&rt, HEADING).is_none());

    // The services alone bring no search field, so words left in it from
    // before hide none of them.
    let mut rt = live((1280., 800.), Vec::new(), None, services_without_sign_in());
    type_search(&mut rt, "weather");
    assert!(rect_of(&rt, search::FIELD).is_none());
    assert_eq!(shown(&rt), (false, true, true));
}

// ---- What the overview says, and when

#[test]
fn the_services_follow_the_last_overview_that_answered() {
    let mut rt = window_of((1280., 1400.));
    rt.update(|s, _| show_rows(s, rows(), Some(PERSONAL), Answer::Hold));
    let gmail = format!("{}-gmail", services_of(PERSONAL));
    let shown = |rt: &Runtime<App>| {
        (
            rect_of(rt, &gmail).is_some(),
            rect_of(rt, &free_key(1, WEATHER)).is_some(),
            rect_of(rt, &free_key(1, HOLIDAYS)).is_some(),
        )
    };
    wait(&mut rt, "the vault's rows are drawn", |rt| {
        rect_of(rt, &card_key(WORK)).is_some()
    });
    settle(&mut rt, 5);
    assert!(rt.state.data.connections.overview.is_none());
    assert_eq!(shown(&rt), (false, false, false), "before an answer");
    assert!(top_of(&rt, HEADING).is_none());

    // The first read is refused: still nothing to list.
    let mut refused = window_of((1280., 1400.));
    refused.update(|s, _| show_rows(s, rows(), Some(PERSONAL), Answer::Refuse));
    wait_read(&mut refused);
    settle(&mut refused, 5);
    assert_eq!(shown(&refused), (false, false, false), "a refused read");
    assert!(top_of(&refused, HEADING).is_none());

    let answer = serde_json::to_vec(&json!({ "result": services() })).unwrap();
    rt.update(|s, _| {
        assert!(crate::source::connections::answer_held_for_test(
            s,
            "connections.overview",
            Ok(answer),
        ));
    });
    wait(&mut rt, "the first answer is drawn", |rt| {
        shown(rt) == (true, true, true)
    });

    // A later read that fails keeps the last answer, for the lines under
    // the open sign-in and for the group alike.
    now_answers(&mut rt, Answer::Refuse);
    settle(&mut rt, 5);
    assert_eq!(shown(&rt), (true, true, true), "after a later refusal");

    // Weather's service starts asking for a sign-in: it needs one after all.
    let mut asks = services();
    let rows = asks["connections"].as_array_mut().unwrap();
    let weather = rows
        .iter_mut()
        .find(|row| row["connection_id"] == WEATHER)
        .unwrap();
    weather["state"] = json!("auth_required");
    now_answers(&mut rt, Answer::Overview(asks));
    assert_eq!(shown(&rt), (true, false, true));
    now_answers(&mut rt, Answer::Overview(none_free(services())));
    assert_eq!(shown(&rt), (true, false, false));
    assert!(
        top_of(&rt, HEADING).is_none(),
        "an empty group has no heading"
    );
}

#[test]
fn a_press_held_while_the_service_changes_opens_nothing() {
    let mut rt = live((1280., 1400.), rows(), None, services());
    let button = format!("{}-line-rules", free_key(1, WEATHER));
    let [x, y, w, h] = rect_of(&rt, &button).expect("Weather's button is drawn");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    let mut changed = services();
    let rows = changed["connections"].as_array_mut().unwrap();
    let weather = rows
        .iter_mut()
        .find(|row| row["connection_id"] == WEATHER)
        .unwrap();
    weather["account"] = json!("Second workspace");
    now_answers(&mut rt, Answer::Overview(changed));
    wait(&mut rt, "the new account is drawn", |rt| {
        words(rt, "Second workspace")
    });
    let [left, top, w, h] = rect_of(&rt, &button).unwrap();
    assert!((left..left + w).contains(&x) && (top..top + h).contains(&y));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(rules_open(&rt).is_none(), "the old press opened new rules");
    let fresh = rect_of(&rt, &button).unwrap();
    click(&mut rt, fresh);
    assert_rules(&mut rt, WEATHER, "Weather · Second workspace");
}

#[test]
fn a_service_with_no_name_takes_its_plugins_title_or_is_left_out_and_logged_once() {
    const TITLE_READ: &str = "Weather reports";
    let mut overview = services();
    let rows = overview["connections"].as_array_mut().unwrap();
    for row in rows.iter_mut() {
        match row["connection_id"].as_str() {
            Some(WEATHER) => row["name"] = json!(null),
            Some(HOLIDAYS) => row["name"] = json!("  "),
            _ => {}
        }
    }
    // A search provider that needs no key names this one as its connection,
    // so its name is an adapter's own.
    let mut adapter = rows
        .iter()
        .find(|row| row["connection_id"] == WEATHER)
        .unwrap()
        .clone();
    adapter["connection_id"] = json!("searx");
    adapter["name"] = json!("searx_rest");
    adapter.as_object_mut().unwrap().remove("plugin");
    rows.push(adapter);
    let mut provider = overview["search"][0].clone();
    provider["connection_id"] = json!("searx");
    provider["credential"] = json!(null);
    overview["search"].as_array_mut().unwrap().push(provider);

    let left_out = |lines: &[String]| {
        lines
            .iter()
            .filter(|line| line.contains("is not listed"))
            .count()
    };
    let mut rt = window_of((1280., 1400.));
    let first = overview.clone();
    let lines = alfonso_core::log::capture(|| {
        rt.update(|s, _| show(s, None, first));
        wait_read(&mut rt);
        settle(&mut rt, 10);
    });
    assert_eq!(left_out(&lines), 3, "{lines:?}");
    for line in &lines {
        for private in [WEATHER, HOLIDAYS, "linear", "mcp", "searx"] {
            assert!(!line.contains(private), "the log names it: {line}");
        }
    }
    assert!(top_of(&rt, HEADING).is_none());
    assert!(!words(&rt, "searx_rest"));

    // The app reads the Catalog's list, which has one plugin's title.
    let lines = alfonso_core::log::capture(|| {
        rt.update(|s, _| {
            let page = json!({"schema": "ck-catalog-browse/v1", "packages": [
                {"name": "@cortexkit/plugin-linear", "title": TITLE_READ, "kind": "plugin",
                 "latest_version": "1.0.0", "summary": "Weather.", "first_party": true,
                 "published_at": "2026-10-01T09:00:00Z"}
            ]});
            let page = alfonso_core::wire::cloud_catalog::browse::decode(
                &serde_json::to_vec(&page).unwrap(),
            )
            .unwrap();
            s.data.cloud_catalog.packages = Some(page.packages);
        });
        settle(&mut rt, 3);
        now_answers(&mut rt, Answer::Overview(overview));
        settle(&mut rt, 10);
    });
    assert_eq!(left_out(&lines), 0, "each is logged once: {lines:?}");
    let card = free_key(1, WEATHER);
    let name = element(&rt, &format!("{card}-line-name")).expect("it has its title now");
    assert_eq!(name.text.as_deref(), Some(TITLE_READ));
    assert!(rect_of(&rt, &free_key(1, HOLIDAYS)).is_none());
    assert!(rect_of(&rt, &free_key(1, "searx")).is_none());
}

// ---- Pictures

/// Two pixels to a point.
const SCALE: f32 = 2.;

/// The window at `size` as `setup` shows it, settled at scale 2 with
/// `target` in sight.
fn ready(size: (f32, f32), setup: impl FnOnce(&mut App), target: &str) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| setup(s));
    wait_read(&mut rt);
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    rt.set_viewport(size, SCALE);
    settle(&mut rt, 3);
    bring(&mut rt, target);
    rt
}

/// That window, and its picture as RGBA rows.
fn picture(
    size: (f32, f32),
    setup: impl FnOnce(&mut App),
    target: &str,
) -> (Runtime<App>, Vec<u8>) {
    let mut rt = ready(size, setup, target);
    let picture = capture(&mut rt, size);
    (rt, picture)
}

/// The window as it stands, once it stops changing. Only a window no other
/// call has drawn: its letters go to the renderer that first draws them, and
/// each call has its own.
fn capture(rt: &mut Runtime<App>, size: (f32, f32)) -> Vec<u8> {
    let pixels = |points: f32| (points * SCALE).round() as u32;
    let mut pictures = Pictures::sized(pixels(size.0), pixels(size.1));
    let mut picture = pictures.capture(rt);
    for _ in 0..4 {
        rt.frame(0.);
        let again = pictures.capture(rt);
        if again == picture {
            return again;
        }
        picture = again;
    }
    panic!("the window at {size:?} keeps changing");
}

fn write(folder: &Path, name: &str, size: (f32, f32), rgba: &[u8]) {
    std::fs::create_dir_all(folder).expect("the pictures' folder");
    let pixels = |points: f32| (points * SCALE).round() as u32;
    write_png(
        &folder.join(format!("{name}.png")),
        pixels(size.0),
        pixels(size.1),
        rgba,
    )
    .expect("a picture");
}

/// Draws the page into the folder `ALFONSO_SERVICES_PREVIEW` names. At
/// each size: a shared sign-in opened, the other account's sign-in opened,
/// the key with the long-named service opened, the services without a
/// sign-in, an opened sign-in with no services (which must match the page
/// where no service is listed at all), and a vault with nothing in it
/// beside services without a sign-in. Then the crowded line at a 980-point
/// window and in a 540-point pane, and the empty vault's own sentence with
/// no service, for comparison. Last, a service without a sign-in whose long
/// words crowd its button in the 540-point pane, and one the arrow keys are
/// on.
#[test]
#[ignore = "draws the services into the folder ALFONSO_SERVICES_PREVIEW names"]
fn services_pictures() {
    let folder = PathBuf::from(
        std::env::var_os("ALFONSO_SERVICES_PREVIEW")
            .expect("ALFONSO_SERVICES_PREVIEW names the folder for the pictures"),
    );
    for size in SIZES {
        let width = size.0;
        let views: [(&str, Option<&str>, String); 4] = [
            ("shared-sign-in", Some(PERSONAL), card_key(PERSONAL)),
            ("other-account", Some(WORK), card_key(WORK)),
            ("key-long-name", Some(RESEARCH), card_key(RESEARCH)),
            ("without-sign-in", None, free_key(1, HOLIDAYS)),
        ];
        for (name, opened, target) in views {
            let (rt, rgba) = picture(size, |s| show(s, opened, services()), &target);
            assert!(words(&rt, "Services") || opened.is_none());
            write(&folder, &format!("{name}-{width}"), size, &rgba);
        }
        let (_, plain) = picture(
            size,
            |s| show(s, Some(PERSONAL), no_services()),
            &card_key(PERSONAL),
        );
        let (_, none) = picture(
            size,
            |s| show(s, Some(PERSONAL), services_elsewhere()),
            &card_key(PERSONAL),
        );
        assert!(
            plain == none,
            "with no services of its own, the entry differs from a page with none at {size:?}"
        );
        write(&folder, &format!("no-services-{width}"), size, &none);
        let (rt, rgba) = picture(
            size,
            |s| show_empty(s, services_without_sign_in()),
            &free_key(1, HOLIDAYS),
        );
        assert!(!words(&rt, EMPTY_LIST));
        write(&folder, &format!("empty-list-{width}"), size, &rgba);
    }
    let (_, rgba) = picture(
        (980., 640.),
        |s| show_empty(s, no_services()),
        "sign-ins-1-title",
    );
    write(&folder, "empty-list-no-services-980", (980., 640.), &rgba);
    let crowded = |s: &mut App| show(s, Some(WORK), services_crowded());
    let (rt, rgba) = picture((980., 640.), crowded, &card_key(WORK));
    assert_crowded(&rt, false);
    write(&folder, "crowded-980", (980., 640.), &rgba);
    let size = window_for_pane(NARROW_PANE, 640.);
    let (rt, rgba) = picture(size, crowded, &card_key(WORK));
    assert_crowded(&rt, true);
    write(&folder, "crowded-pane-540", size, &rgba);
    let crowded = |s: &mut App| show(s, None, services_free_crowded());
    let (_, rgba) = picture(size, crowded, &free_key(1, HOLIDAYS));
    write(&folder, "without-sign-in-long-pane-540", size, &rgba);
    let size = (980., 640.);
    let weather = free_key(1, WEATHER);
    let mut rt = ready(size, |s| show(s, None, services()), &weather);
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(1)));
    wait(&mut rt, "the list has the keyboard", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    key(&mut rt, Key::End);
    key(&mut rt, Key::Up);
    assert_eq!(picked(&rt), service(WEATHER));
    wait(&mut rt, "the picked service is marked", |rt| {
        washed_row(rt, &weather)
    });
    settle(&mut rt, 3);
    let rgba = capture(&mut rt, size);
    write(&folder, "without-sign-in-picked-980", size, &rgba);
}
