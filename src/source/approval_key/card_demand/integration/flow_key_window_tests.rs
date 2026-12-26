//! The approval dialog of an automation install as the person gets it: the
//! card's key uses checked against the real route that holds it, with no
//! picture's stand-ins. Every use is listed whole and in the card's order,
//! to the eye and to a screen reader, reachable by pointer and keys with the
//! head and the answers in sight. Nothing beyond the card's own answers is
//! offered: no Connect section, no Tab hint and no sentence about adding a
//! key elsewhere, since nothing the card or the route says
//! makes any of them true.
//!
//! The recordings use distinct values for the filing computer's fingerprint
//! and machine ID so that using one in place of the other fails the check.
//! Only `flow_key_pictures_tests` supplies example Connect rows and prompts
//! to add a key on a paired computer. Those pictures cannot grant access.

use alfonso_core::panes::ask_dialog::approval::flow_keys::{CheckedFlowKeys, FilingRoute};
use rune::accesskit::{Node, NodeId, Role};
use rune::{ElementInfo, Key, KeyEvent, Mods};

use super::flow_keys::{
    CARD, CONNECT, DECLARED, FILER, GET, MACHINE, MIXED, described, here, paired_with, reads_only,
    recorded, says_any, settles_listed, show_here, show_there,
};
use super::grant_answers::drawn;
use super::grant_answers::served::apply_list;
use super::*;
use crate::screen_tests::{rect_of, top_of};

/// A saved key whose statement names it.
pub(super) const BOUND: &str =
    include_str!("../../../../../fixtures/flow-install-grants-v1.6/fleet-bound-credential.json");
/// The name this computer's places give the recorded cards' filing computer.
pub(super) const STUDY: &str = "Study computer";
/// Keys for the parts of the dialog.
pub(super) const HEAD: &str = "approval-head";
pub(super) const BODY: &str = "approval-sections";
pub(super) const FOOT: &str = "approval-foot";
pub(super) const SCROLL: &str = "approval-card-scroll";
pub(super) const KEY_ACCESS: &str = "approval-key-access";
pub(super) const CONNECT_SECTION: &str = "connect-section";

/// Which computer's list holds the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Route {
    /// This computer, which filed it.
    Local,
    /// The filing computer, paired with this one.
    Paired,
}

impl Route {
    /// The route's name in the recordings.
    pub(super) fn recorded(self) -> &'static str {
        match self {
            Self::Local => "local-desktop",
            Self::Paired => "paired-desktop",
        }
    }

    pub(super) fn short(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Paired => "paired",
        }
    }
}

/// A window with a current route to the computer that filed the recorded
/// cards, and what carries that route.
pub(super) struct Held {
    pub(super) w: Window,
    pub(super) route: Route,
    daemon: Option<StatusService>,
    link: Option<Arc<Recorder>>,
    // The daemon's tasks run here; kept until the window goes.
    _runtime: Option<tokio::runtime::Runtime>,
}

impl Held {
    pub(super) fn new(route: Route, rt: Runtime<App>) -> Self {
        let mut w = Window::over(rt);
        match route {
            Route::Local => {
                let runtime = daemon_runtime();
                let daemon = local_daemon(&runtime, &w.approval);
                let epoch = here(&mut w, &daemon, FILER);
                described(&mut w, epoch, MACHINE);
                Self {
                    w,
                    route,
                    daemon: Some(daemon),
                    link: None,
                    _runtime: Some(runtime),
                }
            }
            Route::Paired => {
                let link = paired_with(&mut w, FILER, &[(FILER, MACHINE)]);
                w.rt.update(|s, _| name_filer(s));
                Self {
                    w,
                    route,
                    daemon: None,
                    link: Some(link),
                    _runtime: None,
                }
            }
        }
    }

    /// Opens `card` as the route lists it, and waits for its uses.
    #[track_caller]
    pub(super) fn show(&mut self, card: Value) {
        match self.route {
            Route::Local => show_here(&mut self.w, card),
            Route::Paired => show_there(&mut self.w, FILER, card),
        }
        assert!(
            settles_listed(&mut self.w),
            "{:?}: the uses are listed",
            self.route
        );
    }

    /// Nothing but the reads the window always makes went out.
    #[track_caller]
    pub(super) fn sent_nothing(&self) {
        if let Some(daemon) = &self.daemon {
            let operations = daemon.operations();
            assert!(
                operations.iter().all(|op| matches!(
                    op.as_str(),
                    LOCAL
                        | GET
                        | "route.open"
                        | "server.describe"
                        | DEVICES
                        | COMPUTERS
                        // What a connected window reads for its list of devices.
                        | "callosum.device_approvals_watch"
                        | "callosum.device_approvals_read"
                )),
                "{operations:?}"
            );
        }
        if let Some(link) = &self.link {
            reads_only(link);
        }
    }
}

/// The filing computer named in this computer's Connected Devices list, as
/// its cards are shown with it.
fn name_filer(s: &mut App) {
    s.data.computers.inventory = Some(Inventory {
        fingerprint: Some(HERE.into()),
        name: None,
        devices: vec![alfonso_core::wire::computers::Device {
            fingerprint: FILER.into(),
            name: Some(STUDY.into()),
            platform: None,
            class: "computer".into(),
            trust: None,
            tunnel: "established".into(),
            carrier: None,
            last_seen: None,
            shares: None,
            remote_pairing: None,
            vault_held: None,
            pairing_release_build: None,
            proof: None,
            hub_conflict: None,
            ..alfonso_core::wire::computers::Device::default()
        }],
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    });
}

/// What one use's block says, word for word, top to bottom and left to
/// right on a line.
pub(super) struct Expected {
    pub(super) heading: &'static str,
    pub(super) kind: &'static str,
    pub(super) row: Option<(&'static str, &'static str)>,
    pub(super) lines: [&'static str; 3],
}

impl Expected {
    pub(super) fn words(&self) -> Vec<String> {
        let mut words = vec![self.heading.to_owned(), self.kind.to_owned()];
        if let Some((title, value)) = self.row {
            words.push(format!("{title}:"));
            words.push(value.to_owned());
        }
        words.extend(self.lines.iter().map(|line| (*line).to_owned()));
        words
    }
}

const OPENAI_LINES: [&str; 3] = [
    "Used on api.openai.com, under /v1",
    "Only GET requests",
    "Key goes in the Authorization header, as a bearer token",
];
/// The saved key a grant names; the vault gives it no name, so it goes by
/// its id.
pub(super) const OPENAI_GRANT: Expected = Expected {
    heading: "apikey:openai",
    kind: "Saved key",
    row: None,
    lines: OPENAI_LINES,
};
/// The saved key a statement names.
pub(super) const OPENAI_NAMED: Expected = Expected {
    heading: "openai",
    kind: "Saved key",
    row: Some(("Key ID", "apikey:openai")),
    lines: OPENAI_LINES,
};
pub(super) const ANTHROPIC: Expected = Expected {
    heading: "anthropic",
    kind: "Connection",
    row: None,
    lines: [
        "Used on api.anthropic.com, under /v1",
        "Only GET requests",
        "Key goes in the x-api-key header",
    ],
};

/// One recorded card and its uses in the card's order.
pub(super) struct Case {
    pub(super) name: &'static str,
    pub(super) sample: &'static str,
    pub(super) uses: &'static [Expected],
}

pub(super) const CASES: [Case; 4] = [
    Case {
        name: "connect-only",
        sample: CONNECT,
        uses: &[ANTHROPIC],
    },
    Case {
        name: "bound-credential",
        sample: BOUND,
        uses: &[OPENAI_NAMED],
    },
    Case {
        name: "mixed",
        sample: MIXED,
        uses: &[OPENAI_GRANT, ANTHROPIC],
    },
    Case {
        name: "vault-declared",
        sample: DECLARED,
        uses: &[OPENAI_GRANT],
    },
];

pub(super) fn case(name: &str) -> &'static Case {
    CASES.iter().find(|case| case.name == name).unwrap()
}

/// The elements drawn inside the element `key` that show words, top to
/// bottom and then left to right on a line.
pub(super) fn words_in(rt: &Runtime<App>, key: &str) -> Vec<ElementInfo> {
    let elements = rt.elements();
    let Some(inside) = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .map(|e| format!("{}/", e.path))
    else {
        return Vec::new();
    };
    let mut words: Vec<ElementInfo> = elements
        .into_iter()
        .filter(|e| !e.exiting && e.text.is_some() && e.path.starts_with(&inside))
        .collect();
    words.sort_by_key(|e| (e.rect[1].round() as i32, e.rect[0].round() as i32));
    words
}

pub(super) fn texts(words: &[ElementInfo]) -> Vec<String> {
    words.iter().filter_map(|e| e.text.clone()).collect()
}

/// How many use blocks the dialog draws.
pub(super) fn uses_drawn(rt: &Runtime<App>) -> usize {
    (0..)
        .take_while(|at| rect_of(rt, &format!("vault-item-{at}")).is_some())
        .count()
}

/// Every spoken label and value in the window, in the order a screen reader
/// walks the tree: each node, then its children in order. The runs a
/// selectable text holds repeat its words for its caret, and are left out.
pub(super) fn spoken(rt: &Runtime<App>) -> Vec<String> {
    let tree = rt.accessibility_tree();
    let nodes: std::collections::HashMap<NodeId, &Node> =
        tree.nodes.iter().map(|(id, node)| (*id, node)).collect();
    let mut said = Vec::new();
    let mut stack = vec![tree.tree.as_ref().expect("a whole tree").root];
    while let Some(id) = stack.pop() {
        let Some(node) = nodes.get(&id) else { continue };
        if node.role() != Role::TextRun
            && let Some(words) = node.label().or_else(|| node.value())
        {
            said.push(words.to_owned());
        }
        stack.extend(node.children().iter().rev());
    }
    said
}

/// Where each of `wanted` is said, in order, each after the one before;
/// panics naming the first that isn't.
#[track_caller]
pub(super) fn said_in_order(said: &[String], wanted: &[String]) -> Vec<usize> {
    let mut from = 0;
    let mut at = Vec::new();
    for words in wanted {
        let Some(found) = said[from..].iter().position(|one| one == words) else {
            panic!("{words:?} isn't said after {:?}", said[..from].last());
        };
        at.push(from + found);
        from += found + 1;
    }
    at
}

/// Whatever the card lists, nothing offers to connect or to add a key
/// elsewhere, and its answers are its own Decline and, where it `allows`, its
/// own Approve.
#[track_caller]
pub(super) fn offers_its_answers(w: &mut Window, allows: bool) {
    w.until("the card's answers", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some() == allows && d.decline.is_some())
    });
    w.rt.frame(0.);
    assert!(rect_of(&w.rt, CONNECT_SECTION).is_none());
    assert!(rect_of(&w.rt, "connect-hint").is_none());
    assert!(top_of(&w.rt, alfonso_core::connect::ADD_KEY).is_none());
    assert!(!says_any(w, "Add the "));
    let buttons: Vec<String> =
        w.rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.role == "button")
            .filter(|e| path_in(&w.rt, e, FOOT))
            .filter_map(|e| e.label)
            .collect();
    let named = |word: &str| {
        buttons
            .iter()
            .filter(|label| label.starts_with(word))
            .count()
    };
    assert_eq!(
        (named("Approve"), named("Decline"), buttons.len()),
        (usize::from(allows), 1, 1 + usize::from(allows)),
        "{buttons:?}"
    );
    let said = spoken(&w.rt);
    assert_eq!(
        said.iter().any(|words| words.starts_with("Approve")),
        allows,
        "{said:?}"
    );
}

/// Whether `e` is drawn inside the element `key`.
pub(super) fn path_in(rt: &Runtime<App>, e: &ElementInfo, key: &str) -> bool {
    rt.elements()
        .iter()
        .find(|outer| !outer.exiting && outer.key.as_deref() == Some(key))
        .is_some_and(|outer| e.path.starts_with(&format!("{}/", outer.path)))
}

pub(super) fn press(w: &mut Window, key: Key) {
    w.rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    for _ in 0..3 {
        w.rt.frame(0.);
    }
}

/// How far the dialog's body is scrolled.
pub(super) fn scrolled(rt: &Runtime<App>) -> f32 {
    rt.scroll_offset_f64(SCROLL).map_or(0., |(_, y)| y as f32)
}

/// Whether `rect` is drawn whole inside the body's part in sight.
pub(super) fn whole_in_body(rt: &Runtime<App>, [_, top, _, high]: [f32; 4]) -> bool {
    let [_, body_top, _, body_high] = rect_of(rt, SCROLL).expect("the body is drawn");
    top >= body_top - 0.5 && top + high <= body_top + body_high + 0.5
}

/// Each recorded card on each route lists every use, word for word and in
/// the card's order, and offers its own answers: the use count is checked
/// first, so an absent section can't pass for an omitted control. The card
/// with a key and a connection was recorded before its computer could say
/// that it takes one signature for both, so it can only be declined. Nothing
/// but reads goes out.
#[test]
fn each_recorded_card_lists_every_use_and_offers_its_own_answers() {
    for route in [Route::Local, Route::Paired] {
        let mut held = Held::new(route, window_of((1200., 900.)));
        for case in &CASES {
            let what = format!("{} on {}", case.name, route.recorded());
            held.show(recorded(case.sample, route.recorded()));
            let w = &mut held.w;
            assert_eq!(uses_drawn(&w.rt), case.uses.len(), "{what}");
            assert!(uses_drawn(&w.rt) > 0, "{what}");
            for (at, expected) in case.uses.iter().enumerate() {
                assert_eq!(
                    texts(&words_in(&w.rt, &format!("vault-item-{at}"))),
                    expected.words(),
                    "{what}: use {at}"
                );
            }
            offers_its_answers(w, case.uses.len() == 1);
        }
        held.sent_nothing();
    }
}

/// A screen reader meets each use's words in the card's order, every word
/// of them, after the question and before what the install can do.
#[test]
fn a_screen_reader_meets_every_use_in_the_cards_order() {
    for route in [Route::Local, Route::Paired] {
        let mut held = Held::new(route, window_of((1200., 900.)));
        for case in &CASES {
            held.show(recorded(case.sample, route.recorded()));
            let mut wanted = vec![
                "Install daily fetch?".to_owned(),
                "Version 7 \u{b7} install-A".to_owned(),
                alfonso_core::panes::ask_dialog::approval::flow_keys::COVERS_ALL.to_owned(),
                alfonso_core::panes::ask_dialog::approval::flow_keys::KEY_ACCESS.to_owned(),
            ];
            for expected in case.uses {
                wanted.extend(expected.words());
            }
            wanted.push("What it can do".to_owned());
            said_in_order(&spoken(&held.w.rt), &wanted);
        }
    }
}

/// A connection's name, provider, host, path, header and methods long
/// enough to wrap in the narrowest dialog.
const LONG_NAME: &str =
    "StoryboardPreviewAccessibilityVerificationStoryboardPreviewAccessibilityVerification";
const LONG_PROVIDER: &str = "storyboard-preview-accessibility-verification-provider";
const LONG_HOST: &str = "api.storyboard-preview-accessibility-verification-service.example.com";
const LONG_PATH: &str = "/v1/storyboards/preview/accessibility/verification/reports/latest";

/// The connection-only recording made into a card with three connections:
/// its own, the same provider again under another reference, and one whose
/// every value is long and whose own deadline is an hour after the card's.
/// Each statement keeps the recording's flow, member and kind, and is
/// re-encoded in the vault's canonical form, so the check reads it as it
/// reads the recorded one.
pub(super) fn three_connections(route: Route) -> Value {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let book: Value = serde_json::from_str(CONNECT).unwrap();
    let mut reply = book["routes"][route.recorded()]["get"]["reply"].clone();
    let install = &mut reply["result"]["flowInstall"];
    let entry = install["secrets"][0].clone();
    let base: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(entry["statement_b64url"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    let entry_of = |request: &str, change: &dyn Fn(&mut Value)| {
        let mut statement = base.clone();
        statement["request_id"] = json!(request);
        change(&mut statement);
        let bytes = serde_json::to_vec(&canonical(&statement)).unwrap();
        json!({"request_id": request, "statement_b64url": URL_SAFE_NO_PAD.encode(bytes)})
    };
    install["secrets"] = json!([
        entry,
        entry_of("01MCC5RM000000000000000002", &|statement| {
            statement["connect"]["connect_ref"] = json!("second-key");
            statement["use"]["methods"] = json!(["GET", "POST"]);
            statement["use"]["path_prefix"] = json!("/v1/messages");
        }),
        entry_of("01MCC5RM000000000000000003", &|statement| {
            statement["connect"] = json!({
                "connect_ref": "long-key",
                "name": LONG_NAME,
                "provider": LONG_PROVIDER,
            });
            statement["use"] = json!({
                "host": LONG_HOST,
                "location": "header:x-storyboard-preview-key",
                "methods": ["DELETE", "GET", "PATCH", "POST", "PUT"],
                "path_prefix": LONG_PATH,
            });
            let deadline = statement["request_expires_at_ms"].as_i64().unwrap();
            statement["request_expires_at_ms"] = json!(deadline + 3_600_000);
        }),
    ]);
    reply["result"].take()
}

/// `value` with every object's members in the order of their names, as the
/// vault's canonical bytes have them.
fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(members) => {
            let mut names: Vec<&String> = members.keys().collect();
            names.sort();
            Value::Object(
                names
                    .into_iter()
                    .map(|name| (name.clone(), canonical(&members[name])))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

/// The three connections' blocks, word for word.
pub(super) fn three_words() -> Vec<Vec<String>> {
    vec![
        ANTHROPIC.words(),
        [
            "anthropic",
            "Connection",
            "Used on api.anthropic.com, under /v1/messages",
            "Only GET, POST requests",
            "Key goes in the x-api-key header",
        ]
        .map(str::to_owned)
        .to_vec(),
        vec![
            LONG_NAME.to_owned(),
            "Connection".to_owned(),
            "Provider:".to_owned(),
            LONG_PROVIDER.to_owned(),
            format!("Used on {LONG_HOST}, under {LONG_PATH}"),
            "Only DELETE, GET, PATCH, POST, PUT requests".to_owned(),
            "Key goes in the x-storyboard-preview-key header".to_owned(),
        ],
    ]
}

/// Every word in the dialog is drawn whole across, inside its part of the
/// dialog, and the dialog inside the window.
#[track_caller]
pub(super) fn drawn_whole(rt: &Runtime<App>, width: f32) {
    let [x, _, wide, _] = rect_of(rt, crate::dialog::SURFACE).expect("the dialog is drawn");
    assert!(
        x >= 0. && x + wide <= width,
        "the dialog is wider than the window"
    );
    for part in [HEAD, BODY, FOOT] {
        let [x, _, wide, _] = rect_of(rt, part).expect("the dialog's part is drawn");
        for e in words_in(rt, part) {
            let [left, _, width, _] = e.rect;
            let laid = e.text_size.map_or(0., |[laid, _]| laid);
            assert!(
                !e.text_cut
                    && laid <= width + 0.5
                    && left >= x - 0.5
                    && left + width <= x + wide + 0.5,
                "{:?} is cut across",
                e.text
            );
        }
    }
}

/// Repeated uses stay apart and long values wrap whole, to the eye and to
/// a screen reader, in the narrowest window the pictures are drawn in.
#[test]
fn long_values_wrap_whole_and_repeated_uses_stay_apart() {
    for route in [Route::Local, Route::Paired] {
        let mut held = Held::new(route, window_of((980., 640.)));
        held.show(three_connections(route));
        let w = &mut held.w;
        let blocks = three_words();
        assert_eq!(uses_drawn(&w.rt), blocks.len(), "{route:?}");
        for (at, wanted) in blocks.iter().enumerate() {
            assert_eq!(
                &texts(&words_in(&w.rt, &format!("vault-item-{at}"))),
                wanted,
                "{route:?}: use {at}"
            );
        }
        // The long block takes more than one line for its name.
        let name = words_in(&w.rt, "vault-item-2")
            .into_iter()
            .find(|e| e.text.as_deref() == Some(LONG_NAME))
            .unwrap();
        assert!(
            name.rect[3] > 30.,
            "{route:?}: the long name stays on one line"
        );
        drawn_whole(&w.rt, 980.);
        said_in_order(&spoken(&w.rt), &blocks.concat());
        offers_its_answers(w, true);
        held.sent_nothing();
    }
}

/// The colour `e`'s words are drawn on: the nearest fills around it, each
/// laid over the next, over the dialog's paper.
pub(super) fn ground(elements: &[ElementInfo], e: &ElementInfo, paper: rune::Color) -> rune::Color {
    let mut fills: Vec<&ElementInfo> = elements
        .iter()
        .filter(|outer| {
            !outer.exiting
                && outer.effective_fill.is_some_and(|fill| fill.a > 0.)
                && (e.path == outer.path || e.path.starts_with(&format!("{}/", outer.path)))
        })
        .collect();
    fills.sort_by_key(|outer| outer.path.len());
    let mut ground = paper;
    for outer in fills {
        let fill = outer.effective_fill.unwrap();
        ground = ground.mix(fill.alpha(1.), fill.a * outer.opacity);
    }
    ground
}

pub(super) fn ratio(a: rune::Color, b: rune::Color) -> f32 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Each word of the dialog's body and answers (the uses, the question, the
/// section captions and what follows them) reads at 4.5:1 or more on the
/// fill it is drawn on, in each of the app's themes.
#[test]
fn the_uses_words_read_at_four_and_a_half_to_one() {
    use crate::palette::{Palette, Theme};
    for (name, theme) in [("light", Theme::DEFAULT_LIGHT), ("warm", Theme::WARM_LIGHT)] {
        for route in [Route::Local, Route::Paired] {
            let mut held = Held::new(route, window_of((1280., 800.)));
            held.w
                .rt
                .update(move |s, _| *s.palette = Palette::of(&theme));
            held.show(recorded(MIXED, route.recorded()));
            let rt = &held.w.rt;
            let paper = rt.state.palette.paper;
            let elements = rt.elements();
            let mut faint = Vec::new();
            let mut read = 0;
            for part in [BODY, FOOT] {
                for e in words_in(rt, part) {
                    if e.disabled || e.opacity < 0.99 {
                        continue;
                    }
                    read += 1;
                    let ground = ground(&elements, &e, paper);
                    let ink = e.text_color.expect("drawn words have a colour");
                    let ink = ground.mix(ink.alpha(1.), ink.a);
                    let ratio = ratio(ink, ground);
                    if ratio < 4.5 {
                        faint.push(format!("{:?}: {ratio:.2}:1", e.text));
                    }
                }
            }
            assert!(read > 10, "{name}, {route:?}: {read} words read");
            assert!(faint.is_empty(), "{name}, {route:?}: {}", faint.join(", "));
        }
    }
}

/// The lowest words in the body, whole in sight once the body is at its end.
fn last_words(rt: &Runtime<App>) -> ElementInfo {
    words_in(rt, BODY)
        .into_iter()
        .max_by(|a, b| (a.rect[1] + a.rect[3]).total_cmp(&(b.rect[1] + b.rect[3])))
        .expect("the body has words")
}

/// The head and the answers, where they stand.
fn frame_of(rt: &Runtime<App>) -> ([f32; 4], [f32; 4]) {
    (
        rect_of(rt, HEAD).expect("the head is drawn"),
        rect_of(rt, FOOT).expect("the answers are drawn"),
    )
}

/// Moves the body by `step` until it stops; says how many steps moved it.
fn scroll_through(w: &mut Window, step: impl Fn(&mut Window)) -> usize {
    let mut moved = 0;
    for _ in 0..40 {
        let before = scrolled(&w.rt);
        step(w);
        for _ in 0..4 {
            w.rt.frame(0.);
        }
        if (scrolled(&w.rt) - before).abs() < 0.5 {
            break;
        }
        moved += 1;
    }
    moved
}

/// In the narrowest window, the wheel over the body and the keyboard each
/// bring every word below the fold into sight, one step at a time, while
/// the head and the answers stay where they are. Every control the dialog
/// draws has a role and a spoken label.
#[test]
fn pointer_and_keys_reach_every_word_with_the_head_and_answers_in_sight() {
    for route in [Route::Local, Route::Paired] {
        for by_keys in [false, true] {
            let what = format!("{route:?}, {}", if by_keys { "keys" } else { "wheel" });
            let mut held = Held::new(route, window_of((980., 640.)));
            held.show(recorded(MIXED, route.recorded()));
            let w = &mut held.w;
            assert!(scrolled(&w.rt).abs() < 0.5, "{what}");
            let last = last_words(&w.rt);
            assert!(
                !whole_in_body(&w.rt, last.rect),
                "{what}: nothing is below the fold"
            );
            let framed = frame_of(&w.rt);
            let moved = if by_keys {
                scroll_through(w, |w| press(w, Key::PageDown))
            } else {
                let [x, y, wide, high] = rect_of(&w.rt, SCROLL).unwrap();
                scroll_through(w, |w| w.rt.wheel(x + wide / 2., y + high / 2., -120.))
            };
            assert!(moved >= 1, "{what}: moved {moved} times");
            let last = last_words(&w.rt);
            assert!(
                whole_in_body(&w.rt, last.rect),
                "{what}: {:?} isn't reached",
                last.text
            );
            assert_eq!(frame_of(&w.rt), framed, "{what}: the head or answers moved");
            let [_, top, _, high] = rect_of(&w.rt, crate::dialog::SURFACE).unwrap();
            let (head, foot) = framed;
            assert!(
                head[1] >= top - 0.5 && foot[1] + foot[3] <= top + high + 0.5,
                "{what}"
            );
            if by_keys {
                press(w, Key::Home);
                assert!(scrolled(&w.rt).abs() < 0.5, "{what}: Home goes back up");
            }
            for e in w.rt.elements() {
                if e.exiting || !e.focusable || !path_in(&w.rt, &e, crate::dialog::SURFACE) {
                    continue;
                }
                assert!(
                    !e.role.is_empty() && e.label.as_deref().is_some_and(|l| !l.is_empty()),
                    "{what}: {:?} has no role or label",
                    e.key
                );
            }
        }
    }
}

/// When the model's clock passes the card's deadline, the earliest of its
/// uses', each use whose own deadline passed says it expired and the one
/// whose deadline is still ahead doesn't, with no new delivery of the card;
/// nothing is offered to connect or approve.
#[test]
fn the_deadline_passing_marks_each_use_by_its_own_deadline_without_a_new_delivery() {
    for (card, expired) in [
        (recorded(MIXED, "local-desktop"), &[true, true][..]),
        (three_connections(Route::Local), &[true, true, false][..]),
    ] {
        let mut held = Held::new(Route::Local, window_of((1200., 900.)));
        held.show(card);
        let w = &mut held.w;
        let deadline = w.state().data.approvals.cards[CARD].expires_at.unwrap();
        assert_eq!(uses_drawn(&w.rt), expired.len());
        assert!(!says_any(w, "Expired."));
        w.rt.update(|s, _| {
            s.test_clock.as_ref().unwrap().set(deadline + 1);
            Shown::touch(&s.data.approvals);
        });
        // No connection was said, so that only the card's own requests leave.
        // The page for that would cover the card within this minute.
        w.rt.update(|s, _| {
            *s.outage = crate::module_health::no_link::Absence::fixed(
                alfonso_core::wire::reconnect::outage::Stage::Kept,
            );
        });
        // The model's clock moves once a minute on the window's own clock.
        w.rt.frame(61.);
        w.until("the model's clock past the deadline", |s| {
            s.model.now > deadline
        });
        for _ in 0..4 {
            w.rt.frame(0.);
        }
        for (at, expired) in expired.iter().enumerate() {
            assert_eq!(
                texts(&words_in(&w.rt, &format!("vault-item-{at}")))
                    .contains(&"Expired.".to_owned()),
                *expired,
                "use {at}"
            );
        }
        assert!(rect_of(&w.rt, CONNECT_SECTION).is_none());
        assert!(!says_any(w, "Approve"));
        held.sent_nothing();
    }
}

const HOME_FILER: &str = "22222222222222222222222222222222";

/// A local card with one recorded home saved-key statement and no connection
/// to set up. The statement's bytes are used as recorded; the filing carries
/// its identity and deadline.
fn home_relist_target() -> Value {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/secret-flow-credential-v1/secret-flow-credential-v1.json"
    ))
    .unwrap();
    let hex = vectors["vectors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|vector| vector["case"] == "cred")
        .unwrap()["statement_jcs_hex"]
        .as_str()
        .unwrap();
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect::<Vec<_>>();
    let statement: Value = serde_json::from_slice(&bytes).unwrap();
    let reply: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
    ))
    .unwrap();
    let mut target = reply["result"].clone();
    target["createdAtMs"] = json!(1_700_000_000_000_i64);
    target["expiresAtMs"] = statement["request_expires_at_ms"].clone();
    target["flowInstall"]["flow_identity"] = statement["flow"].clone();
    target["flowInstall"]["secrets"] = json!([{
        "request_id": statement["request_id"],
        "statement_b64url": URL_SAFE_NO_PAD.encode(bytes),
    }]);
    target
}

/// Inserts the target's serialized record verbatim, so changing the sibling
/// cannot change any byte of that record.
fn relist_body(target: &str, sibling_round: u64) -> String {
    let sibling = json!({
        "elicitationId": SECOND,
        "state": "pending",
        "prompt": "Keep the other review?",
        "round": sibling_round,
        "options": [{"id": "decline", "label": "Decline", "effect": "decline"}],
    });
    format!(r#"{{"result":{{"records":[{target},{sibling}]}}}}"#)
}

/// Applies a freshly decoded list as its filing computer's full update.
fn deliver_relist(held: &mut Held, body: &str, prior: Option<&CheckedFlowKeys>) -> bool {
    let (cards, next, skipped) = consent::page(body.as_bytes()).expect("wrapped consent list");
    assert!(
        next.is_none() && skipped.is_empty(),
        "{next:?}, {skipped:?}"
    );
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].id, CARD);
    assert_eq!(cards[1].id, SECOND);
    assert!(cards[0].flow_key_review().is_some());
    if let Some(prior) = prior {
        assert!(!prior.binds(&cards[0]), "the decoder made a fresh review");
    }
    let origin = (held.route == Route::Paired).then_some(FILER);
    let mut changed = false;
    held.w
        .rt
        .update(|s, _| changed = apply_list(s, origin, body.as_bytes()));
    changed
}

/// The footer is keyed by the exact revision used to end presses begun on
/// an earlier approval, or its Decline by the press it was drawn for. Read
/// the number without invoking any answer control.
fn press_revision(rt: &Runtime<App>) -> u64 {
    if let Some(binding) = drawn(&rt.state).and_then(|drawn| drawn.decline) {
        return binding;
    }
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .find_map(|e| {
            e.key?
                .strip_prefix("approval-actions-")
                .map(|revision| revision.parse().unwrap())
        })
        .expect("the approval's press revision")
}

#[derive(Debug, PartialEq, Eq)]
struct RelistSnapshot {
    resident_retained: bool,
    press_revision: u64,
    uses: usize,
    key_access: Vec<String>,
    unreadable_notice: bool,
}

/// What the check of a card's uses goes by here, and what the window shows.
fn seen(w: &Window) -> String {
    let s = w.state();
    let keys = keys(s);
    let target = keys.here_target.as_ref();
    let mut words = texts(&words_in(&w.rt, crate::dialog::SURFACE));
    if words.is_empty() {
        words = (w.rt.elements().into_iter())
            .filter(|element| element.text.is_some() || element.key.is_some())
            .map(|element| {
                let going = if element.exiting { " (going)" } else { "" };
                format!("{:?}/{:?}{going}", element.key, element.text)
            })
            .collect();
    }
    let filing = FilingRoute {
        fingerprint: target.map(|target| target.computer.as_str()),
        machine_id: keys.shared_reviews.machine().map(|(_, id)| id),
    };
    let checked = (s.data.approvals.cards.get(CARD))
        .map(|card| CheckedFlowKeys::check(card, filing).map(|_| ()));
    format!(
        "opening {}, clock {}, uses {checked:?}, route {:?}, connection {:?}, machine {:?}, inventory {:?}, card {}, words {words:?}",
        opened_serial(s),
        s.model.now,
        target.map(|target| (target.epoch, target.computer.as_str())),
        s.data.sign_ins_transport_epoch,
        keys.shared_reviews.machine(),
        s.data
            .computers
            .inventory
            .as_ref()
            .map(|held| &held.fingerprint),
        s.data.approvals.cards.contains_key(CARD),
    )
}

fn check_relist(mut held: Held, target: Value, fingerprint: &str, headings: &[&str]) {
    let original_round = target["round"].as_u64().unwrap_or_default();
    let same_target = target.to_string();
    let mut revised = target;
    revised["round"] = json!(original_round + 1);
    let revised = revised.to_string();

    let first = relist_body(&same_target, 0);
    assert!(deliver_relist(&mut held, &first, None));
    held.w.open(CARD);
    let listed = settles_listed(&mut held.w);
    assert!(listed, "no key uses on the initial list: {}", seen(&held.w));
    let signed = held.route == Route::Paired;
    let answers = |held: &mut Held| {
        if signed {
            held.w.until("Decline", |s| {
                drawn(s).is_some_and(|drawn| drawn.decline.is_some())
            });
            held.w.rt.frame(0.);
        }
    };
    answers(&mut held);
    let serial = opened_serial(held.w.state());
    assert_ne!(serial, 0);
    let approvals = &held.w.state().data.approvals;
    assert_eq!(
        approvals.computer_of(CARD),
        (held.route == Route::Paired).then_some(FILER)
    );
    let filing = FilingRoute {
        fingerprint: Some(fingerprint),
        machine_id: Some(MACHINE),
    };
    let prior = CheckedFlowKeys::check(&approvals.cards[CARD], filing)
        .expect("the initial review belongs to the filing computer");
    let snapshot = |held: &Held, label: &str, [round, sibling_round]: [u64; 2]| {
        let w = &held.w;
        assert_eq!(opened_serial(w.state()), serial, "{label}: same opening");
        let approvals = &w.state().data.approvals;
        assert_eq!(approvals.cards[CARD].round, round, "{label}: target round");
        assert_eq!(
            approvals.cards[SECOND].round, sibling_round,
            "{label}: sibling round"
        );
        let shown = RelistSnapshot {
            resident_retained: prior.binds(&approvals.cards[CARD]),
            press_revision: press_revision(&w.rt),
            uses: uses_drawn(&w.rt),
            key_access: texts(&words_in(&w.rt, KEY_ACCESS)),
            unreadable_notice: rect_of(&w.rt, "approval-unreadable").is_some(),
        };
        println!("{label}: rounds={round}/{sibling_round}, opening={serial}, {shown:?}");
        shown
    };

    let before = snapshot(&held, "initial", [original_round, 0]);
    assert!(before.resident_retained);
    assert_eq!(before.uses, headings.len());
    for &heading in headings {
        assert!(
            before.key_access.iter().any(|text| text == heading),
            "initial key access: {:?}",
            before.key_access
        );
    }
    assert!(!deliver_relist(&mut held, &first, Some(&prior)));
    settles_listed(&mut held.w);
    assert_eq!(
        snapshot(&held, "identical list", [original_round, 0]),
        before,
        "a newly decoded list with no changes keeps the resident review and press"
    );

    let sibling_changed = relist_body(&same_target, 1);
    assert!(deliver_relist(&mut held, &sibling_changed, Some(&prior)));
    settles_listed(&mut held.w);
    let after_sibling = snapshot(&held, "only sibling changed", [original_round, 1]);
    let before_target = CheckedFlowKeys::check(&held.w.state().data.approvals.cards[CARD], filing)
        .expect("the resident card still names the filing computer");

    let target_changed = relist_body(&revised, 1);
    assert!(deliver_relist(
        &mut held,
        &target_changed,
        Some(&before_target)
    ));
    settles_listed(&mut held.w);
    answers(&mut held);
    let after_target = snapshot(&held, "target changed", [original_round + 1, 1]);
    assert!(
        !before_target.binds(&held.w.state().data.approvals.cards[CARD]),
        "the new round supersedes the previous review"
    );
    assert!(
        after_target.press_revision > after_sibling.press_revision,
        "a new round ends the old press"
    );
    assert_eq!(after_target.key_access, before.key_access);
    assert_eq!(after_target.uses, before.uses);
    held.sent_nothing();

    assert_eq!(
        after_sibling, before,
        "a byte-identical target must retain its resident review, press revision, and key access when only its sibling changes"
    );
}

#[test]
fn freshly_decoded_relist_keeps_the_paired_flow_review() {
    let route = Route::Paired;
    let held = Held::new(route, window_of((1200., 900.)));
    let book: Value = serde_json::from_str(MIXED).unwrap();
    let target =
        book["routes"][route.recorded()]["list_pending"]["reply"]["result"]["records"][0].clone();
    check_relist(held, target, FILER, &["apikey:openai", "anthropic"]);
}

#[test]
fn freshly_decoded_relist_keeps_the_local_home_flow_review() {
    let mut held = Held::new(Route::Local, window_of((1200., 900.)));
    let epoch = here(&mut held.w, held.daemon.as_ref().unwrap(), HOME_FILER);
    described(&mut held.w, epoch, MACHINE);
    let target = home_relist_target();
    let now = target["createdAtMs"].as_i64().unwrap();
    held.w.rt.update(|s, _| {
        s.test_clock.as_ref().unwrap().set(now);
        // The computer it reads from is there. After a minute without a
        // connection a page would take the window, and the card with it.
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 1,
            ready: 1,
        };
    });
    held.w.rt.frame(61.);
    held.w
        .until("the home recording's clock", |s| s.model.now == now);
    check_relist(held, target, HOME_FILER, &["crash-key"]);
}
