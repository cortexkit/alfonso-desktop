//! A key the vault groups for two uses, listed under each section, in a
//! window: one listing per use, each with its own keys, only the open one
//! open, the searches only under Search, the link between the listings,
//! and every write going to the one vault row, once, from the listing it
//! was pressed on.

use std::cell::RefCell;
use std::sync::Arc;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::rows::RowAction;
use alfonso_core::sign_ins::state::{Effect, InventoryWatch, Read, WriteBody, WriteId, WriteKind};
use alfonso_core::sign_ins::uses::{Listing, Section};
use rune::{Key, KeyEvent, Runtime, TextEdit};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{App, TITLE, click, focused, key, pane_key, rect_of, row_key, wait, window_of};
use crate::panes::sign_ins::route::{self, Arrival};
use crate::panes::sign_ins::scenes::shared::{self, DEEPSEEK};
use crate::panes::sign_ins::{actions, detail, outside, scenes};
use crate::screen_tests::top_of;

const OVERVIEW: &[u8] = include_bytes!("../../../../fixtures/connections-app-v1.4/overview.json");

#[derive(Default)]
struct Recorded {
    /// The overview the stand-in for Service Connections answers with.
    overview: Value,
    /// Every write the place sent, with its body when it holds no secret.
    writes: Vec<(WriteKind, Option<Value>)>,
    last_write: Option<WriteId>,
    /// The vault's reads the place asked for, and its watch of the list.
    reads: Vec<Read>,
    watch: Option<InventoryWatch>,
}

thread_local! {
    static RECORDED: RefCell<Recorded> = RefCell::new(Recorded::default());
}

fn answer(request: &alfonso_core::wire::Request) -> Option<Result<Vec<u8>, CallError>> {
    let body: Value = serde_json::from_slice(&request.2).unwrap();
    match body["method"].as_str() {
        Some("connections.overview") => RECORDED.with_borrow(|recorded| {
            Some(Ok(serde_json::to_vec(
                &json!({ "result": recorded.overview }),
            )
            .unwrap()))
        }),
        other => panic!("an unexpected request to Service Connections: {other:?}"),
    }
}

fn record(effect: Effect) {
    RECORDED.with_borrow_mut(|recorded| match effect {
        Effect::Write { id, kind, body } => {
            recorded.last_write = Some(id);
            let body = match body {
                WriteBody::Plain((_, _, body)) => Some(serde_json::from_slice(&body).unwrap()),
                WriteBody::Secret(_) | WriteBody::Key(_) => None,
            };
            recorded.writes.push((kind, body));
        }
        Effect::Read(read) => recorded.reads.push(read),
        Effect::WatchInventory(watch) => recorded.watch = Some(watch),
        Effect::AtHome { .. }
        | Effect::WatchSession(_)
        | Effect::OpenPage(_)
        | Effect::CopyText(_) => {}
    });
}

fn writes() -> Vec<(WriteKind, Option<Value>)> {
    RECORDED.with_borrow(|recorded| recorded.writes.clone())
}

/// The vault's list read again after a change notice, answered with `rows`.
fn refresh(rt: &mut Runtime<App>, rows: Vec<Value>) {
    let watch = RECORDED.with_borrow(|recorded| recorded.watch.unwrap());
    rt.update(move |s, tx| {
        let body = br#"{"kind":"changed","epoch":"test","seq":1,"version":"1"}"#.to_vec();
        route::apply(s, Arrival::Inventory(watch, body), tx);
    });
    let read = RECORDED.with_borrow(|recorded| {
        recorded
            .reads
            .last()
            .cloned()
            .expect("the notice read the list")
    });
    rt.update(move |s, tx| {
        let reply = json!({ "result": { "rows": rows } });
        route::apply(
            s,
            Arrival::Read(read, Ok(serde_json::to_vec(&reply).unwrap())),
            tx,
        );
    });
}

/// The sample overview changed by `change`, as Service Connections answers.
fn overview(change: impl FnOnce(&mut Value)) -> Value {
    let mut body: Value = serde_json::from_slice(OVERVIEW).unwrap();
    shared::overview(&mut body);
    change(&mut body);
    body
}

/// The place in a settled window of `size` whose presses reach the vault,
/// listing the rows `rows` makes for the window's clock, with Service
/// Connections answering with `overview`.
fn window_with(
    size: (f32, f32),
    rows: impl FnOnce(i64) -> Vec<Value> + 'static,
    overview: Value,
) -> Runtime<App> {
    RECORDED.with_borrow_mut(|recorded| {
        *recorded = Recorded {
            overview,
            ..Recorded::default()
        };
    });
    let mut rt = window_of(size);
    rt.update(move |s, _| {
        s.data.connections.calls = Some(Arc::new(answer));
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let rows = rows(s.fleet_model().now);
        let (vault, watch) = scenes::inventory_and_watch(rows, false, Vec::new());
        s.panes.sign_ins.vault = vault;
        record(Effect::WatchInventory(watch));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt
}

fn window() -> Runtime<App> {
    let mut rt = window_with((1280., 800.), shared::rows, overview(|_| {}));
    wait(&mut rt, "Service Connections was read", |rt| {
        rt.state.data.connections.overview.is_some()
    });
    rt.frame(1. / 60.);
    rt
}

fn models() -> Listing {
    Listing::new(Section::AiModels, DEEPSEEK)
}

fn search() -> Listing {
    Listing::new(Section::Search, DEEPSEEK)
}

fn key_of(at: &Listing) -> String {
    row_key(1, at.section, &at.id)
}

fn disclose(at: &Listing) -> String {
    format!("{}-disclose", key_of(at))
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    count(rt, words) > 0
}

fn count(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

fn opened(rt: &Runtime<App>) -> Option<Listing> {
    actions::opened(&rt.state.panes.sign_ins)
}

fn picked(rt: &Runtime<App>) -> Option<Listing> {
    actions::picked(&rt.state.panes.sign_ins)
}

const MODELS_NOTE: &str =
    "This is the same key shown under Search. Replacing or removing it affects both uses.";
const SEARCH_NOTE: &str =
    "This is the same key shown under AI models. Replacing or removing it affects both uses.";

#[test]
fn a_key_with_two_uses_is_listed_under_each_and_only_search_counts_its_searches() {
    let mut rt = window();
    wait(&mut rt, "DeepSeek's models listing is drawn", |rt| {
        rect_of(rt, &disclose(&models())).is_some()
    });
    for at in [models(), search()] {
        assert!(rect_of(&rt, &disclose(&at)).is_some(), "{at:?}");
    }
    assert_eq!(count(&rt, "DeepSeek"), 2, "one listing under each use");
    wait(&mut rt, "the searches are drawn", |rt| {
        shows(rt, "17 searches this month")
    });
    assert_eq!(
        label_of(&rt, &disclose(&models())).as_deref(),
        Some("DeepSeek, API key, work, added 27 Jun, under AI models")
    );
    assert_eq!(
        label_of(&rt, &disclose(&search())).as_deref(),
        Some("DeepSeek, API key, work, added 27 Jun, 17 searches this month, under Search")
    );
    // The count, never a sum, at the end of the Search listing alone.
    assert_eq!(count(&rt, "17 searches this month"), 1);
    assert!(rect_of(&rt, &format!("{}-searches", key_of(&search()))).is_some());
    assert!(rect_of(&rt, &format!("{}-searches", key_of(&models()))).is_none());
    // A key for voice and media alone is listed there only, though the
    // vault files it under the AI models category.
    assert!(rect_of(&rt, &row_key(1, Section::VoiceMedia, "apikey:elevenlabs")).is_some());
    assert!(rect_of(&rt, &row_key(1, Section::AiModels, "apikey:elevenlabs")).is_none());
    // The plan stays on the sign-in's model listing.
    assert!(
        rect_of(
            &rt,
            &format!("{}-plan-summary", row_key(1, Section::AiModels, "claude"))
        )
        .is_some()
    );
    let [ai, searches, media] =
        ["AI MODELS", "SEARCH", "VOICE & MEDIA"].map(|heading| top_of(&rt, heading).unwrap());
    assert!(ai < searches && searches < media);
    assert!(writes().is_empty());
}

#[test]
fn opening_one_listing_opens_it_alone_and_its_link_opens_the_other() {
    let mut rt = window();
    press(&mut rt, &disclose(&models()));
    wait(&mut rt, "the models listing opened", |rt| {
        opened(rt) == Some(models())
    });
    let note = format!("{}-shared", key_of(&models()));
    wait(&mut rt, "the shared key's sentence", |rt| {
        rect_of(rt, &note).is_some()
    });
    assert_eq!(label_of(&rt, &note).as_deref(), Some(MODELS_NOTE));
    assert!(rect_of(&rt, &format!("{}-shared", key_of(&search()))).is_none());
    // The models listing offers the key's own buttons, but not the limit,
    // and its Search listing stays closed with its count.
    for action in [RowAction::ReplaceKey, RowAction::Remove] {
        assert!(rect_of(&rt, &detail::action_key(1, &models(), &action)).is_some());
        assert!(rect_of(&rt, &detail::action_key(1, &search(), &action)).is_none());
    }
    assert!(rect_of(&rt, &outside::limit_key(1, &models())).is_none());
    assert!(rect_of(&rt, &outside::limit_key(1, &search())).is_none());
    assert!(shows(&rt, "17 searches this month"));

    press(&mut rt, &format!("{}-to-search", key_of(&models())));
    wait(&mut rt, "the link opened the Search listing", |rt| {
        opened(rt) == Some(search()) && rect_of(rt, &outside::limit_key(1, &search())).is_some()
    });
    assert_eq!(picked(&rt), Some(search()));
    assert_eq!(focused(&rt), Some(pane_key(1)));
    assert!(rect_of(&rt, &note).is_none(), "the models listing closed");
    wait(&mut rt, "the Search listing is in sight", |rt| {
        super::in_sight(rt, &disclose(&search()))
    });
    assert!(shows(&rt, "17 this month \u{b7} no monthly limit"));
    assert!(!shows(
        &rt,
        "This count and limit cover all DeepSeek accounts."
    ));
    assert_eq!(
        label_of(&rt, &format!("{}-shared", key_of(&search()))).as_deref(),
        Some(SEARCH_NOTE)
    );

    // The link back, from the keyboard.
    let back = format!("{}-to-models", key_of(&search()));
    rt.update(|_, tx| crate::ui::focus(tx, back.clone()));
    wait(&mut rt, "the link has the keyboard", |rt| {
        focused(rt).as_deref() == Some(back.as_str())
    });
    key(&mut rt, Key::Enter);
    wait(
        &mut rt,
        "Return on the link opened the models listing",
        |rt| opened(rt) == Some(models()),
    );
    assert_eq!(picked(&rt), Some(models()));
    assert!(writes().is_empty(), "opening and linking write nothing");
}

#[test]
fn the_keys_stop_at_each_listing_and_open_only_the_picked_one() {
    let mut rt = window();
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(1)));
    rt.frame(0.);
    // Claude, then DeepSeek under AI models.
    key(&mut rt, Key::Home);
    key(&mut rt, Key::Down);
    assert_eq!(picked(&rt), Some(models()));
    for _ in 0..3 {
        key(&mut rt, Key::Down);
    }
    // OpenAI, Brave Search, then DeepSeek again, under Search.
    assert_eq!(picked(&rt), Some(search()));
    key(&mut rt, Key::Right);
    wait(&mut rt, "Right opened the Search listing", |rt| {
        opened(rt) == Some(search())
    });
    assert!(rect_of(&rt, &format!("{}-shared", key_of(&models()))).is_none());
    // `l` opens the limit there; on the models listing it isn't offered.
    key(&mut rt, Key::Text(outside::LIMIT_SHORTCUT.into()));
    wait(&mut rt, "the limit's field has the keyboard", |rt| {
        focused(rt) == Some(outside::field_key(1, &search()))
    });
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the form closed", |rt| {
        rt.state.panes.sign_ins.outside.limit.is_none() && focused(rt) == Some(pane_key(1))
    });
    for _ in 0..3 {
        key(&mut rt, Key::Up);
    }
    assert_eq!(picked(&rt), Some(models()));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return opened the models listing instead", |rt| {
        opened(rt) == Some(models())
    });
    key(&mut rt, Key::Text(outside::LIMIT_SHORTCUT.into()));
    rt.frame(0.);
    assert!(rt.state.panes.sign_ins.outside.limit.is_none());
    key(&mut rt, Key::Left);
    assert_eq!(opened(&rt), None);
    assert!(writes().is_empty());
}

#[test]
fn a_link_to_a_listing_the_search_hides_clears_it_and_one_it_shows_keeps_it() {
    let mut rt = window();
    rt.update(|s, _| s.panes.sign_ins.search = TextEdit::new("AI models"));
    wait(&mut rt, "the search left only AI models", |rt| {
        rect_of(rt, &disclose(&search())).is_none() && rect_of(rt, &disclose(&models())).is_some()
    });
    assert_eq!(picked(&rt).map(|at| at.section), Some(Section::AiModels));
    press(&mut rt, &disclose(&models()));
    press(&mut rt, &format!("{}-to-search", key_of(&models())));
    wait(
        &mut rt,
        "the link cleared the search and opened Search's",
        |rt| opened(rt) == Some(search()) && rect_of(rt, &disclose(&search())).is_some(),
    );
    assert_eq!(rt.state.panes.sign_ins.search.text, "");
    wait(&mut rt, "the listing is in sight", |rt| {
        super::in_sight(rt, &disclose(&search()))
    });

    rt.update(|s, _| s.panes.sign_ins.search = TextEdit::new("deep"));
    wait(
        &mut rt,
        "the search left both of DeepSeek's listings",
        |rt| {
            rect_of(rt, &disclose(&models())).is_some()
                && rect_of(rt, &row_key(1, Section::Search, "apikey:exa")).is_none()
        },
    );
    press(&mut rt, &format!("{}-to-models", key_of(&search())));
    wait(&mut rt, "the link opened the models listing", |rt| {
        opened(rt) == Some(models())
    });
    assert_eq!(rt.state.panes.sign_ins.search.text, "deep", "kept");
    // With the models listing hidden, the keyboard is on what is in sight.
    rt.update(|s, _| s.panes.sign_ins.search = TextEdit::new("Search"));
    wait(&mut rt, "the search left the Search section", |rt| {
        rect_of(rt, &disclose(&models())).is_none()
    });
    assert_eq!(
        picked(&rt).map(|at| at.section),
        Some(Section::Search),
        "a hidden listing is never the one the keys act on"
    );
}

#[test]
fn a_removal_readied_on_one_listing_ends_when_another_opens_and_sends_once_from_the_other() {
    let mut rt = window();
    rt.window_focus(true);
    rt.frame(0.);
    press(&mut rt, &disclose(&models()));
    press(
        &mut rt,
        &detail::action_key(1, &models(), &RowAction::Remove),
    );
    let models_hold = detail::hold_key(1, &models(), None);
    wait(&mut rt, "the review's hold took the keyboard", |rt| {
        focused(rt).as_deref() == Some(models_hold.as_str())
    });
    assert!(shows(&rt, "This removes it from AI models and Search."));
    // The hold starts on the models listing, then the person opens the
    // Search listing: the hold and the review there end, and nothing goes.
    key(&mut rt, Key::Enter);
    assert!(rt.state.panes.sign_ins.vault.hold_timer().is_some());
    press(&mut rt, &disclose(&search()));
    wait(&mut rt, "the Search listing opened", |rt| {
        opened(rt) == Some(search())
    });
    for _ in 0..80 {
        rt.frame(0.05);
    }
    rt.key_up(KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.);
    assert!(rt.state.panes.sign_ins.vault.hold_timer().is_none());
    assert!(rt.state.panes.sign_ins.remove.is_none());
    assert!(rect_of(&rt, &models_hold).is_none());
    assert!(!shows(&rt, "This removes it from AI models and Search."));
    assert!(writes().is_empty(), "nothing was sent: {:?}", writes());

    // Removing from the Search listing sends one removal of the one row.
    press(
        &mut rt,
        &detail::action_key(1, &search(), &RowAction::Remove),
    );
    let hold = detail::hold_key(1, &search(), None);
    wait(
        &mut rt,
        "the Search listing's hold took the keyboard",
        |rt| focused(rt).as_deref() == Some(hold.as_str()),
    );
    assert!(shows(&rt, "This removes it from AI models and Search."));
    key(&mut rt, Key::Enter);
    for _ in 0..100 {
        if !writes().is_empty() {
            break;
        }
        rt.frame(0.05);
    }
    rt.key_up(KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.);
    assert_eq!(
        writes(),
        [(
            WriteKind::Remove,
            Some(json!({"method":"operator.op",
                "params":{"op":"admin.remove", "v":1, "id": DEEPSEEK}}))
        )]
    );
}

#[test]
fn a_new_key_started_from_one_listing_shows_its_steps_there_and_holds_the_other_closed() {
    let mut rt = window();
    rt.window_focus(true);
    rt.frame(0.);
    press(&mut rt, &disclose(&search()));
    press(
        &mut rt,
        &detail::action_key(1, &search(), &RowAction::ReplaceKey),
    );
    wait(&mut rt, "one start was sent", |_| writes().len() == 1);
    assert_eq!(writes()[0].0, WriteKind::Start);
    assert_eq!(opened(&rt), Some(search()));
    // The row stays as it was pressed until the vault has answered.
    let id = RECORDED.with_borrow(|recorded| recorded.last_write.unwrap());
    rt.update(move |s, tx| {
        let session = br#"{"session":"one","mode":"key"}"#.to_vec();
        route::apply(s, Arrival::Write(id, WriteKind::Start, Ok(session)), tx);
    });
    wait(
        &mut rt,
        "the replacement says where the new key goes",
        |rt| shows(rt, "The new key replaces it under AI models and Search."),
    );
    assert!(shows(
        &rt,
        "Work that is running now can still use the old key until it ends."
    ));
    // The models listing doesn't open while the new key is under way, and
    // its press sends nothing.
    press(&mut rt, &disclose(&models()));
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert_eq!(opened(&rt), Some(search()));
    assert_eq!(writes().len(), 1, "one press, one start");
}

#[test]
fn keys_sharing_a_provider_show_its_count_once_and_say_it_covers_both() {
    // Synthetic: a second Brave key, both connected to the one provider,
    // which sends its total and limit on both.
    let rows = |now| {
        let mut rows = shared::rows(now);
        rows[1]["label"] = json!("work");
        let mut second = rows[1].clone();
        second["id"] = json!("apikey:brave:home");
        second["incarnation"] = json!("home");
        second["label"] = json!("home");
        rows.insert(2, second);
        rows
    };
    let overview = overview(|body| {
        body["search"][0]["monthly_limit"] = json!(500);
        let mut second = body["search"][0].clone();
        second["credential"] = json!("apikey:brave:home");
        body["search"].as_array_mut().unwrap().push(second);
    });
    let mut rt = window_with((1280., 800.), rows, overview);
    wait(&mut rt, "the shared count", |rt| {
        shows(rt, "214 of 500 this month")
    });
    assert_eq!(
        count(&rt, "214 of 500 this month"),
        1,
        "never twice, never summed"
    );
    let work = Listing::new(Section::Search, "apikey:brave");
    let home = Listing::new(Section::Search, "apikey:brave:home");
    // Two keys of one name go by their labels: the home key is the first.
    assert!(rect_of(&rt, &format!("{}-searches", key_of(&home))).is_some());
    assert!(rect_of(&rt, &format!("{}-searches", key_of(&work))).is_none());
    for at in [&work, &home] {
        press(&mut rt, &disclose(at));
        wait(&mut rt, "the provider's count and its control", |rt| {
            opened(rt).as_ref() == Some(at) && rect_of(rt, &outside::limit_key(1, at)).is_some()
        });
        assert!(shows(
            &rt,
            "This count and limit cover all Brave Search accounts."
        ));
        assert!(shows(
            &rt,
            "214 of 500 this month \u{b7} starts again on 1 Feb"
        ));
    }
    // A search hiding the first key leaves the count to the other.
    key(&mut rt, Key::Escape);
    rt.update(|s, _| s.panes.sign_ins.search = TextEdit::new("work"));
    wait(&mut rt, "the count moved to the key in sight", |rt| {
        rect_of(rt, &disclose(&home)).is_none()
            && rect_of(rt, &format!("{}-searches", key_of(&work))).is_some()
    });
    assert_eq!(count(&rt, "214 of 500 this month"), 1);
    assert!(writes().is_empty());
}

#[test]
fn two_keys_with_one_name_and_label_keep_their_own_listings() {
    // Synthetic: a second DeepSeek key with the same name, label and uses.
    let rows = |now| {
        let mut rows = shared::rows(now);
        let mut copy = rows[2].clone();
        copy["id"] = json!("apikey:deepseek:copy");
        copy["incarnation"] = json!("copy");
        rows.insert(3, copy);
        rows
    };
    let mut rt = window_with((1280., 800.), rows, overview(|_| {}));
    let copy = Listing::new(Section::Search, "apikey:deepseek:copy");
    wait(&mut rt, "four listings of the two keys", |rt| {
        count(rt, "DeepSeek") == 4
    });
    press(&mut rt, &disclose(&copy));
    wait(&mut rt, "the copy's Search listing opened", |rt| {
        opened(rt) == Some(copy.clone())
    });
    assert!(rect_of(&rt, &format!("{}-shared", key_of(&copy))).is_some());
    for other in [models(), search()] {
        assert!(rect_of(&rt, &format!("{}-shared", key_of(&other))).is_none());
    }
    // The copy has no searches of its own; the first key keeps its count.
    assert!(rect_of(&rt, &outside::limit_key(1, &copy)).is_none());
    assert!(rect_of(&rt, &format!("{}-searches", key_of(&search()))).is_some());
    assert!(writes().is_empty());
}

#[test]
fn a_genuine_zero_shows_and_a_count_not_given_or_not_connected_shows_none() {
    let overview = overview(|body| {
        body["search"][0]["used_this_month"] = json!(0);
        body["search"][2]["used_this_month"] = Value::Null;
        // DeepSeek's provider is no longer connected, though its limit stays.
        body["search"][1]["connected"] = json!(false);
        body["search"][1]["monthly_limit"] = json!(40);
    });
    let mut rt = window_with((1280., 800.), shared::rows, overview);
    wait(&mut rt, "Brave's genuine zero", |rt| {
        shows(rt, "0 searches this month")
    });
    assert!(
        rect_of(
            &rt,
            &format!("{}-searches", row_key(1, Section::Search, "apikey:exa"))
        )
        .is_none()
    );
    assert!(rect_of(&rt, &format!("{}-searches", key_of(&search()))).is_none());
    assert!(!shows(&rt, "17 of 40 this month"));
    press(
        &mut rt,
        &disclose(&Listing::new(Section::Search, "apikey:exa")),
    );
    wait(&mut rt, "Exa's count is a dash, not 0", |rt| {
        shows(rt, "\u{2014} this month \u{b7} no monthly limit")
    });
    press(&mut rt, &disclose(&search()));
    wait(&mut rt, "DeepSeek's Search listing opened", |rt| {
        opened(rt) == Some(search())
    });
    assert!(
        rect_of(&rt, &outside::limit_key(1, &search())).is_none(),
        "a provider that isn't connected offers no limit on this key"
    );
    assert!(writes().is_empty());
}

#[test]
fn a_use_the_vault_drops_takes_its_listing_away_and_the_keyboard_stays_on_the_row() {
    let mut rt = window();
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(1)));
    rt.frame(0.);
    press(&mut rt, &disclose(&search()));
    wait(&mut rt, "the Search listing opened", |rt| {
        opened(rt) == Some(search())
    });
    assert_eq!(picked(&rt), Some(search()));
    // The vault reads DeepSeek's key back for models alone; the other rows
    // stay as they were.
    let now = rt.state.fleet_model().now;
    let mut rows = shared::rows(now);
    rows[2]["groups"] = json!(["llm-provider"]);
    refresh(&mut rt, rows);
    wait(&mut rt, "the Search listing went", |rt| {
        rect_of(rt, &disclose(&search())).is_none()
    });
    // The name stands on the row and on the line of the service that uses
    // the key.
    assert_eq!(count(&rt, "DeepSeek"), 2);
    assert_eq!(picked(&rt), Some(models()), "the keyboard stays on the key");
    assert_eq!(
        opened(&rt),
        Some(models()),
        "the open key is open where it is still listed"
    );
    assert!(
        rect_of(&rt, &format!("{}-shared", key_of(&models()))).is_none(),
        "one use: no sentence about others"
    );
    key(&mut rt, Key::Down);
    assert_eq!(
        picked(&rt).map(|at| at.id),
        Some("apikey:openai".to_owned())
    );
    assert!(writes().is_empty());
}

/// The vault ends its watch when it starts again, on a connection that stays
/// as it is. The page follows the next watch, and a key removed in between
/// leaves the list once that one is open.
#[test]
fn the_list_goes_on_following_a_vault_that_started_again() {
    let mut rt = window();
    wait(&mut rt, "DeepSeek is listed", |rt| {
        rect_of(rt, &disclose(&models())).is_some()
    });
    let watch = || RECORDED.with_borrow(|recorded| recorded.watch.unwrap());
    let lists = || RECORDED.with_borrow(|recorded| recorded.reads.len());
    let first = watch();
    let before = lists();
    rt.update(move |s, tx| {
        route::apply(s, Arrival::InventoryEnded(first), tx);
    });
    let second = watch();
    assert_ne!(second, first, "another watch takes its place");
    assert!(!second.after().is_zero(), "after a pause");
    assert_eq!(lists(), before, "nothing is read before it is open");

    rt.update(move |s, tx| {
        route::apply(s, Arrival::InventoryOpened(second), tx);
    });
    assert_eq!(lists(), before + 1);
    let read = RECORDED.with_borrow(|recorded| recorded.reads.last().cloned().unwrap());
    rt.update(move |s, tx| {
        let reply = br#"{"result":{"rows":[]}}"#.to_vec();
        route::apply(s, Arrival::Read(read, Ok(reply)), tx);
    });
    wait(&mut rt, "the removed key has left the list", |rt| {
        rect_of(rt, &disclose(&models())).is_none()
    });
}
