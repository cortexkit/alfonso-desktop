//! Pictures of the Add sheet, the dialog a new list item, map entry or
//! table row is filled in on before anything reaches the draft.
//!
//! Each kind of sheet is drawn empty as it opens, with input it refuses,
//! and with complete input its Add takes: Automations' own websites form, a
//! plain list, a map of one value per name, a table, a map whose entries
//! are groups of fields the person must fill (like a request limit), and
//! one whose entries start complete from their defaults. Beside those: the
//! row an Add revealed on the page, an Add that needs an editor the sheet
//! doesn't have, a refusal found only when Add is pressed, and long words
//! wherever a title or a name goes.
//!
//! The sheet is driven the way its own controls drive it: words put in a
//! box and the box's change handler, a menu's pick, the Add button's press.
//! The press stages into the sample's scratch draft only, which sends and
//! saves nothing. Automations' list is its pinned census schema; every
//! other setting here is the scene's own, written to show one shape.

use alfonso_core::appearance::Theme;
use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::editing::complete_add::Place;
use alfonso_core::panes::settings::editing::latch::SheetId;
use alfonso_core::wire::mcp_adapter::MODULE_ID;
use alfonso_core::wire::settings::{Schema, decode_schema};
use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use super::super::sheet::{self, Typing};
use super::super::{fields, sample, settings_pane};
use crate::dialog::Dialog;
use crate::state::{App, WindowId};

/// The module that holds the scene's own settings.
const MODULE: &str = "add-samples";
/// Its name in the list of modules.
const MODULE_NAME: &str = "Sample settings";

/// Automations' list of websites, from its pinned schema.
const BASAL: &str = "basal";
const HOSTS: &str = "/flow_install/net_hosts";

/// Which sheet a scene opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Automations' websites: the free-text form with words of its own.
    Website,
    /// A list of plain words, on the generic sheet.
    List,
    /// A map of one number per name.
    Keyed,
    /// A table: a name and one number for each column.
    Table,
    /// A map of groups whose fields have no defaults: a name, a menu left
    /// unpicked and an empty number, as in a request limit.
    Entry,
    /// A map of groups whose fields all have defaults: the sheet shows
    /// them, and Add confirms them once the entry has a name.
    Defaults,
}

/// How far the person got with the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    /// Just opened: nothing typed or picked, Add disabled.
    Empty,
    /// Input the sheet refuses, with its reason beside the field.
    Invalid,
    /// Complete, valid input: Add is ready.
    Success,
}

/// Something put into an open sheet, as its controls put it.
enum Put {
    /// Words typed in the name box.
    Name(&'static str),
    /// Words typed in the box of value `0`, `1`, …
    Text(usize, &'static str),
    /// A pick from the menu of value `0`, `1`, …
    Pick(usize, Value),
}

/// A sheet of `kind` in `state`, over the setting's page, in the warm
/// appearance when `warm`.
pub(super) fn show(s: &mut App, kind: Kind, state: State, warm: bool) {
    if warm {
        s.pick_theme(Theme::Warm);
    }
    let (control, place) = page(s, kind);
    let (window, id) = open(s, control, place.place());
    for put in input(kind, state) {
        fill(s, window, id, put);
    }
}

/// The setting's page, with the control the sheet opens from and where
/// its Add goes.
fn page(s: &mut App, kind: Kind) -> (&'static str, Owned) {
    match kind {
        Kind::Website => {
            super::open_story_module(s, BASAL, "Automations");
            let schema = super::census(
                BASAL,
                include_bytes!("../../../../fixtures/settings-census/basal.schema.json"),
            );
            sample::install(s, sample::with_defaults(schema));
            on_page(s, BASAL, Some(HOSTS));
            (HOSTS, Owned::List(HOSTS))
        }
        Kind::List => {
            own(
                s,
                branches(),
                json!({"release_branches": ["main"]}),
                Some(BRANCHES),
            );
            (BRANCHES, Owned::List(BRANCHES))
        }
        Kind::Keyed => {
            own(
                s,
                divisors(),
                json!({"divisors": {"anthropic": 2}}),
                Some(DIVISORS),
            );
            (DIVISORS, Owned::Map(DIVISORS))
        }
        Kind::Table => {
            own(
                s,
                caps_table(),
                json!({"rpm": {"batch": 60}, "tpm": {"batch": 90000}}),
                None,
            );
            (RPM, Owned::Table(vec![RPM.into(), TPM.into()]))
        }
        Kind::Entry => {
            own(s, request_caps(), json!({}), Some(CAPS));
            (CAPS, Owned::Map(CAPS))
        }
        Kind::Defaults => {
            let saved = json!({"schedules": {
                "nightly": {"every": "daily", "keep": 7, "compress": true}
            }});
            own(s, schedules(), saved, Some(SCHEDULES));
            (SCHEDULES, Owned::Map(SCHEDULES))
        }
    }
}

/// What the person put into a sheet of `kind` to reach `state`.
fn input(kind: Kind, state: State) -> Vec<Put> {
    match (kind, state) {
        (_, State::Empty) => Vec::new(),
        (Kind::Website, State::Invalid) => vec![Put::Text(0, "https://API.example.com/")],
        (Kind::Website, State::Success) => vec![Put::Text(0, "api.example.com")],
        (Kind::List, State::Invalid) => vec![Put::Text(
            0,
            "release/2026-winter-maintenance-and-security-fixes",
        )],
        (Kind::List, State::Success) => vec![Put::Text(0, "release/2026.1")],
        // A name already in the map, and a divisor that divides by nothing.
        (Kind::Keyed, State::Invalid) => vec![Put::Name("anthropic"), Put::Text(0, "0")],
        (Kind::Keyed, State::Success) => vec![Put::Name("openai"), Put::Text(0, "1.5")],
        (Kind::Table, State::Invalid) => {
            vec![Put::Name("batch"), Put::Text(0, "0"), Put::Text(1, "lots")]
        }
        (Kind::Table, State::Success) => vec![
            Put::Name("interactive"),
            Put::Text(0, "30"),
            Put::Text(1, "40000"),
        ],
        (Kind::Entry, State::Invalid) => vec![
            Put::Name("transcription"),
            Put::Pick(0, json!("openai")),
            Put::Text(1, "-5"),
        ],
        (Kind::Entry, State::Success) => vec![
            Put::Name("transcription"),
            Put::Pick(0, json!("openai")),
            Put::Text(1, "120"),
        ],
        // The defaults stay as shown; only the name is the person's.
        (Kind::Defaults, State::Invalid) => vec![Put::Name("nightly"), Put::Text(1, "0")],
        (Kind::Defaults, State::Success) => vec![Put::Name("documents")],
    }
}

/// Where a sheet's Add goes, owned: a table's place borrows its columns.
enum Owned {
    List(&'static str),
    Map(&'static str),
    /// Every column of the table, as its page draws them.
    Table(Vec<String>),
}

impl Owned {
    fn place(&self) -> Place<'_> {
        match self {
            Self::List(list) => Place::List(list),
            Self::Map(map) => Place::Map(map),
            Self::Table(columns) => Place::Table(columns),
        }
    }
}

/// The scene's own module, holding the settings `properties` with `saved`
/// in the person's own layer, shown at `setting`'s page or the module's.
fn own(s: &mut App, properties: Value, saved: Value, setting: Option<&str>) {
    super::open_story_module(s, MODULE, MODULE_NAME);
    let schema: Schema = decode_schema(
        json!({
            "module_id": MODULE, "schema_digest": "add-samples",
            "schema": {"type": "object", "properties": properties}
        })
        .to_string()
        .as_bytes(),
    )
    .expect("the scene's settings read as a schema");
    sample::install(s, sample::with_user(schema, saved));
    on_page(s, MODULE, setting);
}

/// The servers of the adapter that runs local MCP servers, as Settings lists
/// them, over the button that installs another.
pub(super) fn servers(s: &mut App) {
    const SERVERS: &str = "/servers";
    super::open_story_module(s, MODULE_ID, "MCP Servers");
    let schema = decode_schema(include_bytes!(
        "../../../../fixtures/config-settings-v1/schema-mcp-access.reply.json"
    ))
    .expect("the recorded schema");
    let saved = json!({"servers": {
        "notes-index": {"command": "notes-index", "args": ["--local"], "access": "full"}
    }});
    sample::install(s, sample::with_user(schema, saved));
    on_page(s, MODULE_ID, Some(SERVERS));
}

/// Shows `module`'s page, or `setting`'s own page in it.
fn on_page(s: &mut App, module: &str, setting: Option<&str>) {
    s.windows.scene_mut().panes.settings.page = match setting {
        Some(setting) => Page::Values(module.into(), setting.into()),
        None => Page::Module(module.into()),
    };
}

/// Opens the sheet from the control drawn for `control`, as its press
/// does, and says which window holds it and which opening it is.
fn open(s: &mut App, control: &str, place: Place<'_>) -> (WindowId, SheetId) {
    let window = s.windows.first_id();
    let pane = settings_pane(s, window).expect("the scene shows Settings");
    let opener = fields::control_key(pane, control);
    assert!(
        sheet::open(s, window, control, place, opener, &mut Tx::default()),
        "the Add sheet opens from {control}"
    );
    match &*s.windows.get(window).dialog {
        Some(Dialog::SettingsAdd(opened)) => (window, opened.opening()),
        _ => unreachable!("an opened sheet is the window's dialog"),
    }
}

/// Puts `put` into the sheet `id` through the handlers its controls call.
fn fill(s: &mut App, window: WindowId, id: SheetId, put: Put) {
    let (typing, words) = match put {
        Put::Name(words) => (Typing::Name, words),
        Put::Text(at, words) => (Typing::Slot(at), words),
        Put::Pick(at, value) => {
            sheet::pick(s, window, id, at, value);
            return;
        }
    };
    *sheet::edit_of(s, window, id, typing).expect("the sheet has that box") = TextEdit::new(words);
    sheet::typed(s, window, id, typing);
}

/// Presses the sheet's Add, as its button does.
fn press_add(s: &mut App, window: WindowId, id: SheetId) {
    sheet::press(s, window, id, None, &mut Tx::default());
}

/// The plain list's sheet with a new branch, and its Add pressed: the
/// sheet closes and the page shows the new row among the saved ones.
pub(super) fn revealed(s: &mut App) {
    let (control, place) = page(s, Kind::List);
    let (window, id) = open(s, control, place.place());
    for put in input(Kind::List, State::Success) {
        fill(s, window, id, put);
    }
    press_add(s, window, id);
    assert!(
        s.windows.get(window).dialog.is_none(),
        "the Add staged the new branch and closed its sheet"
    );
}

/// A map whose entries are lists: a new entry would start as an empty
/// list, so its Add is drawn disabled with the reason beside it, and the
/// saved entry stays on the page.
pub(super) fn separate_editor(s: &mut App) {
    own(
        s,
        json!({"reviewers": {"type": "object", "title": "Reviewer groups",
            "description": "The people asked to review each kind of change.",
            "additionalProperties": {"type": "array", "title": "Reviewers",
                "items": {"type": "string"}}}}),
        json!({"reviewers": {"core": ["Ana", "Ben"]}}),
        Some("/reviewers"),
    );
}

/// A map that needs its account named before its first limit: the input
/// is complete and valid, yet its Add would leave the map without its
/// account, which only Add finds. The sheet says so above its footer and
/// keeps the input.
pub(super) fn refused(s: &mut App) {
    own(
        s,
        json!({"limits": {"type": "object", "title": "Account limits",
            "description": "How many requests each task may send in a day.",
            "required": ["account"],
            "properties": {"account": {"type": "string", "title": "Account"}},
            "additionalProperties": {"type": "integer", "title": "Daily requests",
                "minimum": 0}}}),
        json!({}),
        Some("/limits"),
    );
    let (window, id) = open(s, "/limits", Place::Map("/limits"));
    fill(s, window, id, Put::Name("summaries"));
    fill(s, window, id, Put::Text(0, "500"));
    press_add(s, window, id);
    assert!(
        s.windows.get(window).dialog.is_some(),
        "a refused Add keeps its sheet open"
    );
}

/// Long words in every place a title, a name or a reason goes: the
/// setting's title under the heading, the value's label, a name already
/// taken, and text longer than the value takes.
pub(super) fn long(s: &mut App) {
    own(
        s,
        json!({"labels": {"type": "object",
            "title": "Labels shown beside conversations that scheduled automations start in a shared workspace",
            "description": "Each automation's conversations carry its label in every window's list, so the people who share the workspace can tell at a glance which automation started which conversation, even when several run at the same hour.",
            "additionalProperties": {"type": "string",
                "title": "Label shown beside each conversation this automation starts",
                "maxLength": 24}}}),
        json!({"labels": serde_json::Map::from_iter([(
            LONG_NAME.to_owned(),
            json!("Dependency updates")
        )])}),
        Some("/labels"),
    );
    let (window, id) = open(s, "/labels", Place::Map("/labels"));
    fill(s, window, id, Put::Name(LONG_NAME));
    fill(
        s,
        window,
        id,
        Put::Text(
            0,
            "Dependency updates for every repository in the workspace",
        ),
    );
}

/// An automation's name longer than any box it is typed in.
const LONG_NAME: &str = "nightly-dependency-updates-for-every-repository-in-the-shared-workspace";

const BRANCHES: &str = "/release_branches";

/// Branch names, each at most 40 characters.
fn branches() -> Value {
    json!({"release_branches": {"type": "array", "title": "Release branches",
        "description": "Local branches whose tips count as shipped when checking for unshipped work.",
        "items": {"type": "string", "title": "Branch name", "maxLength": 40}}})
}

const DIVISORS: &str = "/divisors";

/// A number for each provider, more than 0.
fn divisors() -> Value {
    json!({"divisors": {"type": "object", "title": "Subscription cost divisors",
        "description": "Divide a provider's estimated subscription cost by a number greater than 0.",
        "additionalProperties": {"type": "number", "title": "Divisor",
            "exclusiveMinimum": 0}}})
}

const RPM: &str = "/rpm";
const TPM: &str = "/tpm";

/// Two columns of one table: requests and tokens a minute, for each name.
fn caps_table() -> Value {
    let column = |title: &str, description: &str| {
        json!({"type": "object", "title": title, "description": description,
            "x-ck-table": "caps",
            "patternProperties": {"^.+$": {"type": "integer", "minimum": 1}}})
    };
    json!({
        "rpm": column("Requests per minute", "How many requests each kind of work may send a minute."),
        "tpm": column("Tokens per minute", "How many tokens each kind of work may send a minute.")
    })
}

const CAPS: &str = "/caps";

/// A request limit: a map whose entries each need a provider picked and a
/// number of requests a minute, neither with a default, so the sheet shows
/// a name, an unpicked menu and an empty number.
fn request_caps() -> Value {
    json!({"caps": {"type": "object", "title": "Provider request caps",
    "description": "Set how many batch requests a provider can receive each minute.",
    "additionalProperties": {"type": "object", "title": "Request limit",
        "required": ["provider", "requests_per_minute"],
        "properties": {
            "provider": {"type": "string", "title": "Provider", "oneOf": [
                {"const": "openai", "title": "OpenAI"},
                {"const": "anthropic", "title": "Anthropic"},
                {"const": "google", "title": "Google"}
            ]},
            "requests_per_minute": {"type": "integer", "title": "Requests per minute",
                "minimum": 0}
        }}}})
}

const SCHEDULES: &str = "/schedules";

/// A map whose entries start complete from their defaults: how often a
/// backup runs, how many copies it keeps, and whether they are compressed.
fn schedules() -> Value {
    json!({"schedules": {"type": "object", "title": "Backup schedules",
    "description": "When each backup runs and how many copies it keeps.",
    "additionalProperties": {"type": "object", "title": "Schedule", "properties": {
        "every": {"type": "string", "title": "How often", "default": "daily", "oneOf": [
            {"const": "hourly", "title": "Every hour"},
            {"const": "daily", "title": "Every day"},
            {"const": "weekly", "title": "Every week"}
        ]},
        "keep": {"type": "integer", "title": "Copies to keep", "default": 7,
            "minimum": 1, "maximum": 365},
        "compress": {"type": "boolean", "title": "Compress copies", "default": true}
    }}}})
}

#[cfg(test)]
mod tests {
    use alfonso_core::panes::settings::editing::complete_add;
    use alfonso_core::wire::settings::{DraftKey, EditAction, Level};
    use rune::{ElementInfo, Runtime};

    use super::*;
    use crate::screen_tests::{settle, window_of};
    use crate::state::FIRST;

    /// The keys of the sheet's Add and Cancel buttons.
    const ADD_KEY: &str = "settings-add-confirm";
    const CANCEL_KEY: &str = "settings-add-cancel";
    /// The three reference window sizes, and the narrowest window the app
    /// opens, where the Settings pane is at its narrowest.
    const SIZES: [(f32, f32); 4] = [(1280., 800.), (980., 640.), (1728., 1080.), (720., 480.)];

    /// The window drawn the way `script/try.sh` draws scene `name`, at
    /// `size`.
    fn drawn(name: &str, size: (f32, f32)) -> Runtime<App> {
        let mut rt = window_of(size);
        let show = crate::scene_table::picture_scenes()
            .iter()
            .find(|(scene, _)| *scene == name)
            .unwrap_or_else(|| panic!("no scene {name}"))
            .1;
        rt.update(|s, _| show(s));
        settle(&mut rt, 8);
        rt
    }

    fn shown(rt: &Runtime<App>) -> Vec<ElementInfo> {
        rt.elements().into_iter().filter(|e| !e.exiting).collect()
    }

    fn shows(rt: &Runtime<App>, words: &str) -> bool {
        shown(rt)
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|text| text.contains(words)))
    }

    /// The first element shown whose key starts with `start` and, where
    /// given, ends with `end`.
    fn keyed(elements: &[ElementInfo], start: &str, end: &str) -> Option<ElementInfo> {
        elements
            .iter()
            .find(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with(start) && key.ends_with(end))
            })
            .cloned()
    }

    fn right(rect: [f32; 4]) -> f32 {
        rect[0] + rect[2]
    }

    fn sheet_open(rt: &Runtime<App>) -> bool {
        matches!(
            &*rt.state.windows.get(FIRST).dialog,
            Some(Dialog::SettingsAdd(_))
        )
    }

    fn change_at(rt: &Runtime<App>, path: &str) -> Option<EditAction> {
        let key = DraftKey::new(MODULE, Level::User);
        let draft = rt.state.data.settings.drafts.get(&key)?;
        draft.change_at(path).cloned()
    }

    /// A request limit: a name, a provider menu left unpicked and an empty
    /// number. The menu ends at the name box's right edge; the short number box
    /// follows its label.
    #[test]
    fn the_request_limit_sheet_shows_a_name_an_unpicked_menu_and_an_empty_number() {
        let rt = drawn("settings-add-entry-empty", SIZES[0]);
        assert!(sheet_open(&rt), "the sheet is open");
        let all = shown(&rt);
        let name = keyed(&all, "settings-add-name-", "").expect("the name box");
        assert_eq!(name.label.as_deref(), Some("Name"));
        assert_eq!(name.text.as_deref().unwrap_or_default(), "");
        let menu = keyed(&all, "settings-add-value-", "-0").expect("the provider menu");
        assert_eq!(menu.label.as_deref(), Some("Provider"));
        assert!(shows(&rt, "Choose…"), "no provider is picked");
        let number = keyed(&all, "settings-add-value-", "-1").expect("the number box");
        assert_eq!(number.label.as_deref(), Some("Requests per minute"));
        assert_eq!(number.text.as_deref().unwrap_or_default(), "");
        assert!(
            (right(menu.rect) - right(name.rect)).abs() <= 1.,
            "the menu {:?} and the name {:?} end together",
            menu.rect,
            name.rect
        );
        let label = worded(&all, "Requests per minute");
        let after = number.rect[0] - right(label.rect);
        assert!(
            (after - 12.).abs() <= 1.,
            "the number {:?} follows its label {:?}: {after} apart",
            number.rect,
            label.rect
        );
        assert!(
            right(number.rect) < menu.rect[0],
            "the number {:?} stands clear of the row's end",
            number.rect
        );
        assert!(number.rect[2] < 140., "the number box is short");
        assert!(
            name.rect[2] > 3. * number.rect[2],
            "the name takes the width"
        );
        let add = keyed(&all, ADD_KEY, "").expect("Add");
        assert!(add.disabled, "nothing is complete yet");
    }

    /// The element whose words are exactly `words`.
    fn worded(elements: &[ElementInfo], words: &str) -> ElementInfo {
        elements
            .iter()
            .find(|e| e.text.as_deref() == Some(words))
            .cloned()
            .unwrap_or_else(|| panic!("{words} is shown"))
    }

    /// The website sheet's spacing, in points: the fields 20 in from the sides,
    /// the label 6 over a box 33 high, the helper 10 under the box, the effect
    /// 24 under the helper and the foot 38 under the effect; a grey head and
    /// foot around a light body.
    #[test]
    fn the_website_sheet_keeps_its_room_and_fills() {
        let rt = drawn("settings-add-website-empty", SIZES[1]);
        assert!(sheet_open(&rt), "the sheet is open");
        let all = shown(&rt);
        let p = &rt.state.palette;
        let fill = |key: &str| keyed(&all, key, "").unwrap_or_else(|| panic!("{key}")).fill;
        assert_eq!(fill(crate::dialog::SURFACE), p.sheet, "the body");
        assert_eq!(fill(crate::dialog::HEAD), p.sheet_2, "the head");
        assert_eq!(fill(crate::dialog::FOOT), p.sheet_2, "the foot");
        assert_ne!(p.sheet, p.sheet_2, "the head stands apart from the body");
        let body = keyed(&all, "settings-add-body-", "")
            .expect("the body")
            .rect;
        let field = keyed(&all, "settings-add-value-", "-0")
            .expect("the box")
            .rect;
        let label = worded(&all, "Website name").rect;
        let starts = |words: &str| {
            all.iter()
                .find(|e| {
                    e.text
                        .as_deref()
                        .is_some_and(|text| text.starts_with(words))
                })
                .unwrap_or_else(|| panic!("{words} is shown"))
                .rect
        };
        let helper = starts("Use the exact host name");
        let effect = starts("After you apply this change");
        let bottom = |rect: [f32; 4]| rect[1] + rect[3];
        let near = |found: f32, wanted: f32, what: &str| {
            assert!(
                (found - wanted).abs() < 0.1,
                "{what}: {found}, not {wanted}"
            );
        };
        near(label[0] - body[0], 20., "the label's inset");
        near(field[0] - body[0], 20., "the box's inset");
        near(right(body) - right(field), 20., "the box's right inset");
        near(field[1] - bottom(label), 6., "the label over its box");
        near(field[3], 33., "the box's height");
        near(helper[1] - bottom(field), 10., "the helper under the box");
        near(
            effect[1] - bottom(helper),
            24.,
            "the effect under the helper",
        );
        near(
            bottom(body) - bottom(effect),
            38.,
            "the foot under the effect",
        );
    }

    /// Every sheet's fields, reasons and foot stand inside its body and the
    /// window at each size it is drawn at: the website and table sheets at
    /// every size, the rest at 1280 by 800. A body taller than the room
    /// left scrolls to its last line, and a sheet still open has staged
    /// nothing.
    #[test]
    fn every_add_sheet_scene_fits_its_window() {
        let names: Vec<&str> = crate::scene_table::picture_scenes()
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| name.starts_with("settings-add-"))
            .collect();
        assert!(names.len() >= 40, "every sheet scene is listed: {names:?}");
        let mut drew = 0;
        for name in names {
            let sizes: &[(f32, f32)] = if name.contains("website") || name.contains("table") {
                &SIZES
            } else {
                &SIZES[..1]
            };
            for &size in sizes {
                let mut rt = drawn(name, size);
                if !sheet_open(&rt) {
                    continue;
                }
                drew += 1;
                let window = [0., 0., size.0, size.1];
                let all = shown(&rt);
                let body = keyed(&all, "settings-add-body-", "")
                    .unwrap_or_else(|| panic!("{name} at {size:?}: the body"))
                    .rect;
                assert!(
                    body[0] >= 0. && right(body) <= size.0,
                    "{name} at {size:?}: the body {body:?} is inside the window"
                );
                for button in [ADD_KEY, CANCEL_KEY] {
                    let rect = keyed(&all, button, "")
                        .unwrap_or_else(|| panic!("{name} at {size:?}: {button}"))
                        .rect;
                    assert!(
                        inside(window, rect),
                        "{name} at {size:?}: {button} {rect:?} is in sight"
                    );
                }
                // The sheet's reasons are spoken as status lines; the window
                // has status lines of its own outside the sheet.
                let in_body = |rect: [f32; 4]| rect[1] >= body[1] && rect[1] < body[1] + body[3];
                for part in all.iter().filter(|e| {
                    (e.role == "status" && in_body(e.rect))
                        || e.key.as_deref().is_some_and(|key| {
                            key.starts_with("settings-add-name-")
                                || key.starts_with("settings-add-value-")
                                || key.starts_with("settings-add-said-")
                        })
                }) {
                    assert!(
                        part.rect[0] >= body[0] - 0.5 && right(part.rect) <= right(body) + 0.5,
                        "{name} at {size:?}: {:?} {:?} stays inside the body {body:?}",
                        part.key,
                        part.rect
                    );
                    assert!(
                        part.rect[2] > 0.,
                        "{name} at {size:?}: {:?} is drawn",
                        part.key
                    );
                }
                assert!(
                    rt.state.data.settings.drafts.is_empty(),
                    "{name}: an open sheet stages nothing"
                );
                // A body taller than the window leaves scrolls under the
                // fixed head and foot: scrolled down, its last line comes
                // into sight.
                let reached = |rt: &Runtime<App>| {
                    let all = shown(rt);
                    let body = keyed(&all, "settings-add-body-", "").map(|e| e.rect);
                    let content = keyed(&all, "dialog-content", "").map(|e| e.rect);
                    match (body, content) {
                        (Some(body), Some(content)) => {
                            body[1] + body[3] <= content[1] + content[3] + 0.5
                        }
                        _ => false,
                    }
                };
                for _ in 0..12 {
                    if reached(&rt) {
                        break;
                    }
                    let [x, y, w, h] = keyed(&shown(&rt), "dialog-content", "")
                        .unwrap_or_else(|| panic!("{name} at {size:?}: the sheet's body scrolls"))
                        .rect;
                    rt.wheel(x + w / 2., y + h / 2., -200.);
                    settle(&mut rt, 3);
                }
                assert!(
                    reached(&rt),
                    "{name} at {size:?}: the end of the body comes into sight"
                );
            }
        }
        // Six kinds in three states and two appearances; the website's and
        // the table's twelve at three more sizes each.
        assert!(drew >= 36 + 36, "the sheets were drawn: {drew}");
    }

    fn inside(outer: [f32; 4], inner: [f32; 4]) -> bool {
        inner[0] >= outer[0] - 0.5
            && inner[1] >= outer[1] - 0.5
            && right(inner) <= right(outer) + 0.5
            && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
    }

    /// The Add staged the new branch whole and closed its sheet, and the
    /// page shows the new row.
    #[test]
    fn the_revealed_row_is_the_new_branch_on_the_page() {
        let rt = drawn("settings-add-revealed", SIZES[0]);
        assert!(!sheet_open(&rt));
        assert_eq!(
            change_at(&rt, BRANCHES),
            Some(EditAction::Set(json!(["main", "release/2026.1"])))
        );
        assert!(shows(&rt, "release/2026.1"));
    }

    /// A refusal only Add finds is said above the footer, the input stays,
    /// and nothing is staged.
    #[test]
    fn a_refusal_found_on_add_is_said_above_the_footer() {
        let rt = drawn("settings-add-refused", SIZES[0]);
        assert!(sheet_open(&rt), "the sheet stays open");
        let all = shown(&rt);
        let said = keyed(&all, "settings-add-said-", "").expect("the refusal");
        assert_eq!(
            said.text.as_deref(),
            Some(complete_add::complete_member("Account").as_str())
        );
        let add = keyed(&all, ADD_KEY, "").expect("Add");
        assert!(
            said.rect[1] + said.rect[3] <= add.rect[1],
            "above the footer"
        );
        assert!(add.disabled, "Add waits for the input to change");
        assert!(
            shows(&rt, "summaries") && shows(&rt, "500"),
            "the input stays"
        );
        assert!(
            rt.state.data.settings.drafts.is_empty(),
            "nothing is staged"
        );
    }

    /// An Add whose new entry would start as an empty list is drawn
    /// disabled with its reason beside it, and the saved entry stays.
    #[test]
    fn an_add_that_needs_its_own_editor_is_drawn_disabled_with_its_reason() {
        let rt = drawn("settings-add-separate-editor", SIZES[0]);
        let pane = settings_pane(&rt.state, FIRST).expect("Settings is shown");
        let all = shown(&rt);
        let control = fields::control_key(pane, "/reviewers");
        let opener = all
            .iter()
            .find(|e| e.key.as_deref() == Some(control.as_str()))
            .expect("the Add is drawn");
        assert!(opener.disabled);
        assert!(shows(&rt, complete_add::NEEDS_SEPARATE_EDITOR));
        assert!(shows(&rt, "core"), "the saved entry is still shown");
        assert!(rt.state.data.settings.drafts.is_empty());
    }
}
