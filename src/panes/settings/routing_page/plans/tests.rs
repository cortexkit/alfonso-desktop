//! The Sign-ins and quota tab in a real window: what its cards say, and what
//! each control asks routing for, compared as whole bodies. The replies are
//! the draft samples, some with a member changed.

use alfonso_core::panes::settings::Page as Shows;
use alfonso_core::panes::settings::navigation::RoutingPlace;
use alfonso_core::panes::settings::routing_page::draft::RequestId;
use alfonso_core::wire::routing_page::{Failure, InvalidReason};
use rune::accesskit::{Action, ActionData, Toggled};
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::super::tests::{
    answer, asked, click_on, draws, fail, focused, holds, pane, part, push, refresh, says, sent,
    show_tab, stage, unread, works,
};
use super::super::{Tab, go_to, tabs, views};
use super::*;
use crate::screen_tests::{rect_of, settle};
use crate::source::routing_page::tests::saves::{settings_read, settings_read_as};
use crate::source::routing_page::tests::{PAGE, PAGE_CHANGE, answer_page, page_asked, sample};
use crate::state::FIRST;

const WITHDRAWN: &str =
    include_str!("../../../../../fixtures/route-settings-draft-3/page-withdrawn.reply.json");
/// When the samples' full sign-ins are back.
const BACK: i64 = 1_798_200_000_000;
/// High enough for every card of the tab, so that a test can press each.
const WINDOW: (f32, f32) = (1280., 2000.);
const CLAUDE: &str = "anthropic";
const OPENAI: &str = "openai";
const KEY: &str = "openai-platform";
const WAY_KEYS: [&str; 4] = ["way-sticky", "way-hybrid", "way-round-robin", "way-ordered"];

fn plan<'a>(page: &'a mut Value, id: &str) -> &'a mut Value {
    let plans = page["plans"].as_array_mut().unwrap();
    plans.iter_mut().find(|plan| plan["id"] == id).unwrap()
}

fn built(change: impl FnOnce(&mut Value)) -> Value {
    let mut page = sample(PAGE);
    change(&mut page);
    page
}

/// The sample with `change` made to every plan.
fn each_plan(change: impl Fn(&str, &mut Value)) -> Value {
    built(|page| {
        for plan in page["plans"].as_array_mut().unwrap() {
            let id = plan["id"].as_str().unwrap().to_owned();
            change(&id, plan);
        }
    })
}

/// The first window on the tab, over `page`, with nothing asked for.
fn tab_over(page: &Value) -> Runtime<App> {
    let mut rt = unread();
    answer(&mut rt, page);
    rt.update(|s, _| settings_read(s));
    rt.set_viewport(WINDOW, 1.);
    settle(&mut rt, 3);
    let tab = tabs::tab_key(pane(&rt, FIRST), Tab::Plans);
    click_on(&mut rt, &tab);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    rt
}

fn tab() -> Runtime<App> {
    tab_over(&sample(PAGE))
}

/// The page after a change that leaves `percent` of `id` free.
fn kept(id: &str, percent: u32) -> Value {
    let mut page = sample(PAGE_CHANGE);
    plan(&mut page, id)["keep_free_percent"]["value"] = json!(percent);
    page
}

/// The one request there is, left for [`reply`] to answer.
#[track_caller]
fn next(rt: &mut Runtime<App>) -> (RequestId, Value) {
    let mut asked = None;
    rt.update(|s, _| asked = Some(page_asked(sent(s))));
    asked.unwrap()
}

fn reply(rt: &mut Runtime<App>, id: RequestId, page: &Value) {
    let page = page.clone();
    rt.update(move |s, _| answer_page(s, id, &page));
    settle(rt, 3);
}

/// The changes asked for since the last look.
fn changes(rt: &mut Runtime<App>) -> Vec<Value> {
    let queries = asked(rt).into_iter();
    queries
        .filter_map(|query| query.get("change").cloned())
        .collect()
}

fn keep_free(plan: &str, percent: u32) -> Value {
    json!({"kind": "keep_free", "plan": plan, "percent": percent})
}

fn strategy(way: &str) -> Value {
    json!({"kind": "strategy", "plan": null, "strategy": way})
}

/// The point of `plan`'s slider where its handle's middle stands at `at`
/// percent.
fn on_slider(rt: &Runtime<App>, plan: &str, at: f32) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, &slider_key(rt, plan)).expect("the slider is drawn");
    (x + 10. + at / 100. * (w - 20.), y + h / 2.)
}

fn slider_key(rt: &Runtime<App>, plan: &str) -> String {
    part(rt, &slider::part(plan))
}

/// What a screen reader finds at the control: its value, whether it is
/// picked, and whether it waits.
fn spoken(rt: &Runtime<App>, key: &str) -> (Option<String>, Option<bool>, bool) {
    let tree = rt.accessibility_tree();
    let mut nodes = tree.nodes.iter();
    let (_, node) = nodes
        .find(|(_, node)| node.author_id() == Some(key))
        .unwrap_or_else(|| panic!("{key} isn't there for a screen reader"));
    (
        node.value().map(str::to_owned),
        node.toggled().map(|on| on == Toggled::True),
        node.is_busy(),
    )
}

/// Whether the control takes a press, as a screen reader says it.
fn usable(rt: &Runtime<App>, key: &str) -> bool {
    let tree = rt.accessibility_tree();
    let mut nodes = tree.nodes.iter();
    let node = nodes.find(|(_, node)| node.author_id() == Some(key));
    !node.expect(key).1.is_disabled()
}

/// The tiles that stand as chosen.
fn chosen(rt: &Runtime<App>) -> Vec<&'static str> {
    WAY_KEYS
        .into_iter()
        .filter(|way| draws(rt, &part(rt, way)))
        .filter(|way| spoken(rt, &part(rt, way)).1 == Some(true))
        .collect()
}

/// Gives the keyboard to the control `name`.
fn focus(rt: &mut Runtime<App>, name: &str) {
    let key = part(rt, name);
    rt.update(move |_, tx| crate::ui::focus(tx, key));
    settle(rt, 3);
    assert_eq!(focused(rt), Some(part(rt, name)));
}

/* What stands on the tab. */

#[test]
fn more_info_words_cover_every_approved_place() {
    use crate::dialog::details::questions;
    use alfonso_core::panes::settings::approval;
    use alfonso_core::panes::{backup, catalog, persona_config};

    let tools = persona_config::tools_about("Mae");
    let sticky = words::strategy(&Strategy::Sticky).unwrap().1;
    let hybrid = words::strategy(&Strategy::Hybrid).unwrap().1;
    let spread = words::strategy(&Strategy::RoundRobin).unwrap().1;
    let ordered = words::strategy(&Strategy::Ordered).unwrap().1;
    let after_plans = words::paid_key(&PaidKey::AfterPlans).unwrap().1;
    let by_price = words::paid_key(&PaidKey::ByPrice).unwrap().1;
    /// The place, its line and its details as drawn, and both as approved.
    type Row<'a> = (&'a str, String, Vec<String>, &'a str, Vec<&'a str>);
    let rows: Vec<Row> = vec![
        (
            "backup intro",
            backup::setup::INTRO[0].into(),
            backup::setup::INTRO_DETAILS
                .iter()
                .map(|s| (*s).into())
                .collect(),
            "Your Fonsos, chats, memories, settings and saved keys, all encrypted.",
            vec![
                "Of a project’s files, only those you list in its .engram file.",
                "Everything is encrypted before it leaves this computer. Only your own computers and your recovery key can open it.",
            ],
        ),
        (
            "project files",
            backup::setup::INTRO[1].into(),
            vec![],
            "Project files come along only if you list them.",
            vec![],
        ),
        (
            "backup account",
            backup::setup::NEEDS_ACCOUNT.into(),
            vec![backup::setup::ENROLLMENT_DETAILS.into()],
            "Sign in to see whether your account is invited to cloud backup.",
            vec!["Cloud backup is by invitation for now."],
        ),
        (
            "old code",
            backup::recovery::READY.into(),
            vec![backup::recovery::READY_DETAILS.into()],
            "Move these backups to your recovery key. The old code then stops working.",
            vec![
                "They’re still protected by the old Backup and Restore code. After the move, you keep only the recovery key.",
            ],
        ),
        (
            "account without key",
            backup::recovery::NO_KEY.into(),
            vec![backup::recovery::NO_KEY_DETAILS.into()],
            "Create a recovery key in Sign-ins & keys first, then press Move here.",
            vec!["One recovery key then protects the vault and these backups."],
        ),
        (
            "local without key",
            backup::recovery::NO_KEY_LOCAL.into(),
            vec![],
            "Create a recovery key in Sign-ins & keys. It protects your vault.",
            vec![],
        ),
        (
            "key recovery",
            backup::recovery::sealed(),
            vec![],
            "Keep your recovery key safe. It brings these backups back if you lose all your computers, with a later version of CortexKit.",
            vec![],
        ),
        (
            "storage",
            backup::limit::SAYS.into(),
            vec![],
            "A lower limit asks you to verify it’s you.",
            vec![],
        ),
        (
            "directory",
            catalog::MORE_NOTE.into(),
            catalog::MORE_DETAILS.iter().map(|s| (*s).into()).collect(),
            "CortexKit hasn’t reviewed these. Some of their tools run without asking.",
            vec![
                "The server itself marks tools as read-only, and those run without asking.",
                "For the others, your settings decide whether you’re asked first.",
            ],
        ),
        (
            "unanswered",
            questions::DESCRIPTION.into(),
            vec![questions::DETAILS.into()],
            "0 means: always wait. Potentially damaging actions always wait for you.",
            vec![
                "Higher values let the Fonso use the default sooner, for decisions that are easy to undo.",
            ],
        ),
        (
            "tools",
            tools.words,
            tools.details,
            "How Mae finds each tool. This gives no permission.",
            vec![
                "Direct lists a tool in the prompt.",
                "Pinned adds a short note, so Mae can call it from code.",
                "Search lets Mae find it when it’s needed. What workers can use doesn’t change.",
            ],
        ),
        (
            "workers",
            persona_config::workers::WORKERS_ABOUT.into(),
            vec![],
            "The persona decides first, then this computer’s Catalog, then the built-in role.",
            vec![],
        ),
        (
            "quota",
            words::PLANS_ABOUT.into(),
            vec![words::PLANS_AUTOMATIC.into(), words::PLANS_SHORTER.into()],
            "Drag a handle to keep part of the week for your own chats. Shorter limits aren’t kept free.",
            vec![
                "Automatic work stops at the handle.",
                "Shorter limits, such as the five hours, can still run out before that.",
            ],
        ),
        (
            "sticky",
            sticky.into(),
            vec![tile_details("way-sticky", sticky).unwrap().1.into()],
            "Best for long chats.",
            vec!["New chats start where unused quota would expire first."],
        ),
        (
            "hybrid",
            hybrid.into(),
            vec![],
            "Running chats stay. New ones go to the least busy sign-in.",
            vec![],
        ),
        (
            "spread",
            spread.into(),
            vec![tile_details("way-round-robin", spread).unwrap().1.into()],
            "Long chats cost more quota this way.",
            vec!["Every run goes to the least busy sign-in."],
        ),
        (
            "order",
            ordered.into(),
            vec![],
            "Uses the first sign-in until it’s full, then the next.",
            vec![],
        ),
        (
            "order keeping account",
            words::FIXED_ORDER_KEEPS_ACCOUNT.into(),
            vec![
                tile_details("way-ordered", words::FIXED_ORDER_KEEPS_ACCOUNT)
                    .unwrap()
                    .1
                    .into(),
            ],
            "New chats follow the order.",
            vec!["A chat that’s already running keeps its sign-in while it’s available."],
        ),
        (
            "paid after plans",
            after_plans.into(),
            vec![],
            "Costs money only when none of your plans can do the job.",
            vec![],
        ),
        (
            "paid by price",
            by_price.into(),
            vec![
                tile_details("paid-key-by-price", by_price)
                    .unwrap()
                    .1
                    .into(),
            ],
            "Can cost money even when a plan could do the job.",
            vec!["A key you pay by use takes a job when it costs less than your plans."],
        ),
        (
            "protection",
            approval::ON_ABOUT.into(),
            vec![approval::ON_DETAILS.into()],
            "Changed settings and replaced programs wait for your approval.",
            vec!["That’s so whoever changes them: a program, a command or a Fonso."],
        ),
    ];
    for (place, actual_line, actual_details, expected_line, expected_details) in rows {
        assert_eq!(actual_line, expected_line, "{place}");
        assert_eq!(actual_details, expected_details, "{place}");
    }
    for (part, about) in [
        ("way-hybrid", hybrid),
        ("way-ordered", ordered),
        ("paid-key-after-plans", after_plans),
    ] {
        assert!(tile_details(part, about).is_none(), "{part}");
    }
}

#[test]
fn each_plan_has_one_card_with_its_sign_ins() {
    let rt = tab();
    for plan in [CLAUDE, OPENAI, "xai", KEY] {
        assert!(draws(&rt, &part(&rt, &plan_part(plan))), "{plan}");
    }
    let s = &rt.state;
    let full = words::full(Some(BACK), s.fleet_model().now, s.zone());
    assert!(full.starts_with("Full. Back "), "{full}");
    for words in [
        "Anthropic",
        "OpenAI Platform",
        "22% used",
        "70% used",
        full.as_str(),
        "Usage isn’t known",
        "30% of the week kept for your chats",
        "Stops when 70% of the week is used",
        words::COSTS_MONEY,
        words::USE_AUTOMATICALLY,
        words::SPENDING_LIMITS,
        words::SEVERAL_SIGN_INS,
    ] {
        assert!(says(&rt, words), "{words}");
    }
    // Only a plan that is paid for by the call has the switch, and it keeps
    // no part of a quota free.
    for (plan, paid) in [
        (CLAUDE, false),
        (OPENAI, false),
        ("xai", false),
        (KEY, true),
    ] {
        assert_eq!(draws(&rt, &part(&rt, &paid_part(plan))), paid, "{plan}");
        assert_eq!(draws(&rt, &slider_key(&rt, plan)), !paid, "{plan}");
    }
}

/// The tab stands and its controls work without a list of models that
/// routing may use.
#[test]
fn the_tab_stands_with_the_withdrawn_catalog() {
    let mut rt = tab_over(&sample(WITHDRAWN));
    assert!(says(&rt, "22% used"));
    let way = part(&rt, "way-hybrid");
    click_on(&mut rt, &way);
    assert_eq!(changes(&mut rt), [strategy("hybrid")]);
}

/* The slider. */

#[test]
fn a_drag_asks_for_the_part_that_stays_free_and_its_release_stays() {
    let mut rt = tab();
    let slider = slider_key(&rt, OPENAI);
    let says_at = |rt: &Runtime<App>| spoken(rt, &slider);
    assert_eq!(
        says_at(&rt),
        (
            Some("Automatic work stops when 100% of the week is used".into()),
            None,
            false
        )
    );
    let (x, y) = on_slider(&rt, OPENAI, 51.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 3);
    let (first, query) = next(&mut rt);
    assert_eq!(query["change"], keep_free(OPENAI, 50));
    // The handle follows while the first value has no answer, and only the
    // last value is asked for after it.
    for at in [60., 71., 84.] {
        rt.pointer_move(on_slider(&rt, OPENAI, at).0, y);
        settle(&mut rt, 1);
    }
    assert_eq!(
        says_at(&rt),
        (
            Some("Automatic work stops when 85% of the week is used".into()),
            None,
            true
        )
    );
    assert!(says(&rt, "15% of the week kept for your chats"));
    let x = on_slider(&rt, OPENAI, 79.).0;
    rt.pointer_move(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    reply(&mut rt, first, &kept(OPENAI, 50));
    let (last, query) = next(&mut rt);
    assert_eq!(query["change"], keep_free(OPENAI, 20));
    assert_eq!(query["edits"], sample(PAGE_CHANGE)["edits"]);
    reply(&mut rt, last, &kept(OPENAI, 20));
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    assert_eq!(
        says_at(&rt),
        (
            Some("Automatic work stops when 80% of the week is used".into()),
            None,
            false
        )
    );
}

/// Escape takes back a value that already went out: the next request is the
/// page as it was before the drag, with no change. So does a tab that is
/// left with the pointer still down, which would otherwise hold back every
/// press after it.
#[test]
fn a_drag_that_is_given_up_is_taken_back() {
    let escape: fn(&mut Runtime<App>) = |rt| push(rt, Key::Escape);
    let leave: fn(&mut Runtime<App>) = |rt| {
        let pane = pane(rt, FIRST);
        rt.update(move |s, tx| {
            let window = s.windows.first_id();
            go_to(s, window, pane, RoutingPlace::on(Tab::Models), tx);
        });
        settle(rt, 3);
    };
    for give_up in [escape, leave] {
        let mut rt = tab();
        let (x, y) = on_slider(&rt, OPENAI, 50.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        settle(&mut rt, 3);
        answer(&mut rt, &kept(OPENAI, 50));
        give_up(&mut rt);
        rt.pointer_up(x, y);
        settle(&mut rt, 3);
        let base = sample(PAGE)["base"].clone();
        let (undone, query) = next(&mut rt);
        assert_eq!(query, json!({"base": base, "edits": []}));
        reply(&mut rt, undone, &sample(PAGE));
        assert!(!holds(&rt));
        assert!(rt.state.data.routing_page.draft().off().is_none());
        assert_eq!(views(&rt.state, FIRST).routing_page.plans.drag, None);
    }
}

/// A saved value may stand between two of the slider's points. A click on
/// the handle that doesn't move it leaves such a value alone.
#[test]
fn a_click_on_the_handle_changes_nothing() {
    let mut rt = tab_over(&built(|page| {
        plan(page, OPENAI)["keep_free_percent"]["value"] = json!(28);
    }));
    let (x, y) = on_slider(&rt, OPENAI, 72.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x + 1., y);
    settle(&mut rt, 3);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert!(!holds(&rt));
    rt.pointer_down(x, y);
    rt.pointer_move(x + 4., y);
    settle(&mut rt, 1);
    assert_eq!(changes(&mut rt), [keep_free(OPENAI, 25)]);
}

#[test]
fn keys_and_a_screen_reader_move_the_handle_within_the_served_limits() {
    // The points between 100 less 81 and 100 less 3 are 20 to 95.
    let page = built(|page| {
        let kept = &mut plan(page, OPENAI)["keep_free_percent"];
        kept["value"] = json!(28);
        kept["min"] = json!(3);
        kept["max"] = json!(81);
    });
    for (key, percent) in [
        (Key::Right, 25),
        (Key::Up, 25),
        (Key::Left, 30),
        (Key::Down, 30),
        (Key::PageUp, 20),
        (Key::PageDown, 35),
        (Key::Home, 80),
        (Key::End, 5),
    ] {
        let mut rt = tab_over(&page);
        focus(&mut rt, &slider::part(OPENAI));
        push(&mut rt, key.clone());
        assert_eq!(changes(&mut rt), [keep_free(OPENAI, percent)], "{key:?}");
    }
    for (action, data, percent) in [
        (Action::Increment, None, 25),
        (Action::Decrement, None, 30),
        (Action::SetValue, Some(ActionData::NumericValue(61.)), 40),
        (Action::SetValue, Some(ActionData::NumericValue(100.)), 5),
    ] {
        let mut rt = tab_over(&page);
        let slider = slider_key(&rt, OPENAI);
        assert!(rt.accessibility_action(&slider, action, data));
        settle(&mut rt, 3);
        assert_eq!(changes(&mut rt), [keep_free(OPENAI, percent)], "{action:?}");
    }
}

/// A key goes on from the value asked for before it, and at the end of the
/// scale there is nothing left to ask.
#[test]
fn a_second_key_goes_on_from_the_first() {
    let mut rt = tab();
    focus(&mut rt, &slider::part(CLAUDE));
    push(&mut rt, Key::Right);
    push(&mut rt, Key::Right);
    let (first, query) = next(&mut rt);
    assert_eq!(query["change"], keep_free(CLAUDE, 25));
    reply(&mut rt, first, &kept(CLAUDE, 25));
    let (second, query) = next(&mut rt);
    assert_eq!(query["change"], keep_free(CLAUDE, 20));
    reply(&mut rt, second, &kept(CLAUDE, 0));
    push(&mut rt, Key::Right);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    assert_eq!(focused(&rt), Some(slider_key(&rt, CLAUDE)));
}

/* The switch and the link. */

#[test]
fn a_plan_paid_by_the_call_can_be_let_in_and_leads_to_spending() {
    let mut rt = tab();
    let switch = part(&rt, &paid_part(KEY));
    let on = json!({"kind": "paid_automatic", "plan": KEY, "on": true});
    assert_eq!(spoken(&rt, &switch).1, Some(false));
    click_on(&mut rt, &switch);
    let (first, query) = next(&mut rt);
    assert_eq!(query["change"], on);
    // It stands as asked, and takes no second press before the answer.
    assert_eq!(spoken(&rt, &switch), (None, Some(true), true));
    click_on(&mut rt, &switch);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    let mut answered = sample(PAGE_CHANGE);
    plan(&mut answered, KEY)["paid_automatic"]["value"] = json!(true);
    reply(&mut rt, first, &answered);
    assert_eq!(spoken(&rt, &switch), (None, Some(true), false));
    assert_eq!(focused(&rt), Some(switch.clone()));
    push(&mut rt, Key::Enter);
    assert_eq!(
        changes(&mut rt),
        [json!({"kind": "paid_automatic", "plan": KEY, "on": false})]
    );

    let mut rt = tab();
    let spending = part(&rt, &spending_part(KEY));
    click_on(&mut rt, &spending);
    assert_eq!(rt.state.view_of(FIRST).id, "Analytics");
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
}

/* Several sign-ins. */

#[test]
fn more_info_on_a_routing_tile_does_not_choose_it() {
    let mut rt = tab();
    let pane = pane(&rt, FIRST);
    let sign = format!("routing-{pane}-way-round-robin-about-sign");
    let panel =
        rune_kit::headless::hover_card_key(&format!("routing-{pane}-way-round-robin-about"));
    click_on(&mut rt, &sign);
    assert!(rect_of(&rt, &panel).is_some());
    assert_eq!(chosen(&rt), ["way-sticky"]);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    push(&mut rt, Key::Escape);
    let tile = part(&rt, "way-round-robin");
    click_on(&mut rt, &tile);
    assert_eq!(changes(&mut rt), [strategy("round_robin")]);

    let mut rt = tab();
    focus(&mut rt, "way-round-robin");
    push(&mut rt, Key::Tab);
    assert_eq!(focused(&rt), Some(sign.clone()));
    push(&mut rt, Key::Enter);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    push(&mut rt, Key::Escape);
    focus(&mut rt, "way-round-robin");
    push(&mut rt, Key::Enter);
    assert_eq!(changes(&mut rt), [strategy("round_robin")]);
}

#[test]
fn more_info_in_a_narrow_routing_column_stays_in_the_window() {
    let mut rt = tab();
    rt.set_viewport((820., 900.), 1.);
    settle(&mut rt, 3);
    let pane = pane(&rt, FIRST);
    let id = format!("routing-{pane}-quota-about");
    let sign = format!("{id}-sign");
    let panel = rune_kit::headless::hover_card_key(&id);
    let line = format!("{id}-line");
    let before = rect_of(&rt, &line).expect("quota explanation");
    click_on(&mut rt, &sign);
    assert_eq!(rect_of(&rt, &line), Some(before));
    let [x, y, w, h] = rect_of(&rt, &panel).expect("open explanation");
    assert!(x >= 0. && y >= 0. && x + w <= 820. && y + h <= 900.);
}

#[test]
fn a_picture_sends_the_general_way_once_and_for_no_plan() {
    for (key, way) in WAY_KEYS[1..]
        .iter()
        .zip(["hybrid", "round_robin", "ordered"])
    {
        let mut rt = tab();
        assert_eq!(chosen(&rt), ["way-sticky"]);
        let tile = part(&rt, key);
        click_on(&mut rt, &tile);
        let (id, query) = next(&mut rt);
        assert_eq!(query["change"], strategy(way));
        assert_eq!(chosen(&rt), [*key], "it stands as asked");
        assert!(spoken(&rt, &tile).2);
        let mut page = each_plan(|_, plan| plan["strategy"]["value"] = json!(way));
        page["edits"] = sample(PAGE_CHANGE)["edits"].clone();
        page["changes"] = sample(PAGE_CHANGE)["changes"].clone();
        reply(&mut rt, id, &page);
        assert_eq!(chosen(&rt), [*key]);
        assert_eq!(asked(&mut rt), Vec::<Value>::new(), "not one per plan");
    }
    // The chosen one has nothing to change.
    let mut rt = tab();
    let tile = part(&rt, "way-sticky");
    click_on(&mut rt, &tile);
    push(&mut rt, Key::Enter);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    // The arrows go from picture to picture without choosing one.
    push(&mut rt, Key::Right);
    assert_eq!(focused(&rt), Some(part(&rt, "way-hybrid")));
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    push(&mut rt, Key::Enter);
    assert_eq!(changes(&mut rt), [strategy("hybrid")]);
}

fn own(plan: &mut Value, way: &str) {
    plan["strategy"]["source"] = json!({"from": "own"});
    plan["strategy"]["value"] = json!(way);
}

#[test]
fn no_picture_is_chosen_where_the_plans_differ_or_none_follows_the_general_way() {
    let differ = each_plan(|id, plan| {
        if id == OPENAI {
            plan["strategy"]["value"] = json!("hybrid");
        }
    });
    let all_own = each_plan(|_, plan| own(plan, "ordered"));
    for page in [&differ, &all_own] {
        let mut rt = tab_over(page);
        assert_eq!(chosen(&rt), Vec::<&str>::new());
        let tile = part(&rt, "way-sticky");
        click_on(&mut rt, &tile);
        assert_eq!(changes(&mut rt), [strategy("sticky")]);
    }
    let rt = tab_over(&all_own);
    for plan in ["Anthropic", "OpenAI"] {
        let line = format!("{plan} has its own way: Fixed order. Change it in Advanced.");
        assert!(says(&rt, &line), "{line}");
    }
}

#[test]
fn a_plan_with_its_own_way_is_named_and_only_shared_ways_stand() {
    let rt = tab_over(&each_plan(|id, plan| match id {
        OPENAI => own(plan, "ordered"),
        CLAUDE => plan["strategy"]["options"] = json!(["hybrid", "sticky"]),
        _ => {}
    }));
    assert_eq!(chosen(&rt), ["way-sticky"]);
    assert!(says(
        &rt,
        "OpenAI has its own way: Fixed order. Change it in Advanced."
    ));
    let drawn = WAY_KEYS.map(|way| draws(&rt, &part(&rt, way)));
    assert_eq!(drawn, [true, true, false, false]);
}

#[test]
fn the_card_goes_when_no_plan_has_two_sign_ins() {
    let rt = tab_over(&each_plan(|_, plan| {
        plan["accounts"].as_array_mut().unwrap().truncate(1);
    }));
    assert!(draws(&rt, &part(&rt, &plan_part(CLAUDE))));
    assert!(!draws(&rt, &part(&rt, WAYS)));
    assert!(!says(&rt, words::SEVERAL_SIGN_INS));
}

#[test]
fn tiles_stand_in_rows_of_the_same_length() {
    for (tiles, room, side_by_side) in [
        (4, 900., 4),
        (4, 800., 2),
        (4, 420., 2),
        (4, 300., 1),
        (3, 800., 3),
        (2, 900., 2),
        (1, 900., 1),
        (0, 900., 1),
        (4, 0., 1),
    ] {
        assert_eq!(columns(tiles, room), side_by_side, "{tiles} in {room}");
    }
}

/* When to use a paid key. */

fn recorded_paid_keys(case: &str) -> Value {
    let pages: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/route-settings-page-v1.2/page.json"
    ))
    .unwrap();
    pages[case]["reply"]["result"].clone()
}

#[test]
fn a_press_on_the_second_paid_key_tile_sends_one_change_and_shows_as_chosen() {
    let mut rt = tab_over(&recorded_paid_keys("built-in"));
    assert!(says(&rt, words::PAID_KEYS));
    assert!(says(&rt, words::PAID_KEYS_ABOUT));
    let first = part(&rt, "paid-key-after-plans");
    let second = part(&rt, "paid-key-by-price");
    assert_eq!(
        (spoken(&rt, &first).1, spoken(&rt, &second).1),
        (Some(true), Some(false))
    );

    click_on(&mut rt, &second);
    let (id, query) = next(&mut rt);
    assert_eq!(
        query["change"],
        json!({"kind": "paid_keys", "value": "by_price"})
    );
    // It shows as chosen and busy while the answer is still out.
    assert_eq!(spoken(&rt, &second), (None, Some(true), true));
    assert_eq!(spoken(&rt, &first).1, Some(false));

    // Neither tile sends another change while that one waits.
    click_on(&mut rt, &first);
    click_on(&mut rt, &second);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());

    reply(&mut rt, id, &recorded_paid_keys("paid-keys-by-price"));
    assert_eq!(spoken(&rt, &second), (None, Some(true), false));
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert!(says(
        &rt,
        "Paid keys: “Whenever it’s cheaper”, was “Only when no plan can”."
    ));
}

/* Controls that take no press. */

/// Each locked setting says why and asks for nothing, and the ones beside
/// it still work.
#[test]
fn a_locked_setting_says_why_and_the_others_stay_live() {
    let everywhere = json!("set_for_all_computers");
    let mut rt = tab_over(&each_plan(|id, plan| match id {
        CLAUDE => plan["keep_free_percent"]["locked"] = json!("no_choice"),
        KEY => plan["paid_automatic"]["locked"] = json!("catalog_unavailable"),
        _ => {}
    }));
    assert!(says(&rt, "Only one value works here."));
    assert!(says(&rt, "The model list isn’t available."));
    let (slider, switch) = (slider_key(&rt, CLAUDE), part(&rt, &paid_part(KEY)));
    let (x, y) = on_slider(&rt, CLAUDE, 20.);
    for key in [&slider, &switch] {
        assert!(!works(&rt, key), "{key}");
        click_on(&mut rt, key);
    }
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(!rt.accessibility_action(&slider, Action::Increment, None));
    settle(&mut rt, 3);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert!(works(&rt, &slider_key(&rt, OPENAI)));
    assert!(works(&rt, &part(&rt, "way-hybrid")));

    let mut rt = tab_over(&each_plan(|_, plan| {
        plan["strategy"]["locked"] = everywhere.clone();
    }));
    assert!(says(&rt, "Set for all your computers."));
    for way in WAY_KEYS {
        let tile = part(&rt, way);
        assert!(!works(&rt, &tile), "{way}");
        click_on(&mut rt, &tile);
    }
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert_eq!(chosen(&rt), ["way-sticky"]);
    assert!(works(&rt, &slider_key(&rt, CLAUDE)));
}

/// A refused change goes back, with why under its own control, until the
/// next press on it.
#[test]
fn a_refused_change_says_why_under_its_control() {
    let mut rt = tab();
    for (name, back) in [("way-hybrid", "way-sticky"), ("way-ordered", "way-sticky")] {
        let tile = part(&rt, name);
        click_on(&mut rt, &tile);
        assert!(!says(&rt, "That isn’t possible here."));
        fail(
            &mut rt,
            Failure::InvalidChange(Some(InvalidReason::Unknown("new".into()))),
        );
        assert_eq!(chosen(&rt), [back]);
        assert!(says(&rt, "That isn’t possible here."));
    }
}

/// While Advanced's own draft holds a change, and while a change couldn't be
/// worked out, no control of the tab takes a press.
#[test]
fn every_control_is_off_while_the_page_takes_no_changes() {
    let all = |rt: &Runtime<App>| {
        [
            slider_key(rt, CLAUDE),
            part(rt, &paid_part(KEY)),
            part(rt, "way-sticky"),
            part(rt, "way-hybrid"),
        ]
        .map(|key| usable(rt, &key))
    };
    let mut rt = tab();
    assert_eq!(all(&rt), [true; 4]);
    let hybrid = part(&rt, "way-hybrid");
    click_on(&mut rt, &hybrid);
    fail(&mut rt, Failure::Unreachable);
    assert_eq!(all(&rt), [false; 4]);
    // The keyboard stays where it was, and a key there does nothing.
    assert_eq!(focused(&rt), Some(hybrid.clone()));
    push(&mut rt, Key::Enter);
    click_on(&mut rt, &hybrid);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());

    let mut rt = tab();
    show_tab(&mut rt, Tab::Advanced);
    assert!(stage(&mut rt, FIRST, "/accounts/strategy", json!("sticky")));
    show_tab(&mut rt, Tab::Plans);
    refresh(&mut rt);
    assert!(says(&rt, words::FINISH_IN_ADVANCED));
    assert_eq!(all(&rt), [false; 4]);
}

/// When a change fails while the handle is dragged, the handle stops
/// following, and letting it go afterwards takes nothing back: Try again
/// still asks for that change.
#[test]
fn a_drag_during_a_failure_ends_with_the_pointer() {
    let mut rt = tab();
    let (x, y) = on_slider(&rt, OPENAI, 50.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 3);
    fail(&mut rt, Failure::Unreachable);
    rt.pointer_move(on_slider(&rt, OPENAI, 20.).0, y);
    settle(&mut rt, 3);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    let again = part(&rt, "again");
    click_on(&mut rt, &again);
    let (first, query) = next(&mut rt);
    assert_eq!(query["change"], keep_free(OPENAI, 50));
    reply(&mut rt, first, &kept(OPENAI, 50));
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
}

/// Long names and words stay inside their card in a narrow window.
#[test]
fn long_names_stay_inside_the_card() {
    let long =
        "A sign-in with a name that goes on and on, and-one-word-without-an-end-to-it-at-all";
    let page = each_plan(|_, plan| {
        for account in plan["accounts"].as_array_mut().unwrap() {
            account["label"] = json!(long);
        }
    });
    for size in [(980., 640.), (640., 640.)] {
        let mut rt = tab_over(&page);
        rt.set_viewport(size, 1.);
        settle(&mut rt, 3);
        let [left, _, width, _] = rect_of(&rt, &part(&rt, &plan_part(CLAUDE))).unwrap();
        let named: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(long))
            .map(|e| e.rect)
            .collect();
        assert_eq!(named.len(), 6, "{size:?}");
        for [x, _, w, _] in named {
            assert!(x >= left && x + w <= left + width, "{size:?}: {x} {w}");
        }
    }
}

/* The order behind "Fixed order". */

/// What a screen reader says of the control after its name.
fn described(rt: &Runtime<App>, key: &str) -> String {
    let tree = rt.accessibility_tree();
    let mut nodes = tree.nodes.iter();
    let node = nodes.find(|(_, node)| node.author_id() == Some(key));
    node.expect(key).1.description().unwrap().to_owned()
}

#[test]
fn fixed_order_describes_only_the_account_rule_that_routing_serves() {
    for (from, which) in [("main-first", "first"), ("fallback-first", "last")] {
        let page = built(|page| {
            page["ordered_keeps_account"] = json!(true);
            for plan in page["plans"].as_array_mut().unwrap() {
                plan["strategy"]["value"] = json!("ordered");
            }
            plan(page, CLAUDE)["account_order"] = json!({
                "source": {"from": "own"}, "locked": null,
                "account_ids": ["acct-claude-2", "acct-claude-1"]
            });
            plan(page, OPENAI)["accounts"]
                .as_array_mut()
                .unwrap()
                .truncate(1);
        });
        let mut rt = unread();
        answer(&mut rt, &page);
        rt.set_viewport(WINDOW, 1.);
        let settings = json!({"accounts": {"strategy": "ordered", "ordered": from}});
        rt.update(move |s, _| settings_read_as(s, settings));
        settle(&mut rt, 3);
        let tab = tabs::tab_key(pane(&rt, FIRST), Tab::Plans);
        click_on(&mut rt, &tab);
        let way = part(&rt, "way-ordered");
        assert!(described(&rt, &way).starts_with("New chats follow the order."));
        let link = part(&rt, CHANGE_ORDER);
        click_on(&mut rt, &link);
        let words = format!(
            "New chats use the {which} available account in this list. Existing chats keep their account while it’s available, even if you change the order."
        );
        assert!(says(&rt, &words));
        assert!(changes(&mut rt).is_empty());
    }
}

/// The tile says nothing about the order until Settings has read from which
/// end routing takes it, and then nothing moves. Its link leads to the
/// setting in Advanced, by a key and by the pointer, and never chooses the
/// tile it stands on.
#[test]
fn the_fixed_order_waits_for_its_direction_and_links_to_its_setting() {
    const ORDER: &str = "/providers/anthropic/accounts/order";
    let page = built(|page| {
        plan(page, CLAUDE)["account_order"] = json!({
            "source": {"from": "own"}, "locked": null,
            "account_ids": ["acct-claude-2", "acct-claude-1"]
        });
        let openai = &mut plan(page, OPENAI)["accounts"];
        openai.as_array_mut().unwrap().truncate(1);
    });
    let by_key: fn(&mut Runtime<App>, &str) = |rt, link| {
        focus(rt, "way-ordered");
        push(rt, Key::Tab);
        assert_eq!(focused(rt).as_deref(), Some(link));
        push(rt, Key::Enter);
    };
    let by_pointer: fn(&mut Runtime<App>, &str) = |rt, link| click_on(rt, link);
    let about = "Uses the first sign-in until it’s full, then the next.";
    for (from, line, press) in [
        ("main-first", "1.\u{a0}Work · 2.\u{a0}Personal", by_key),
        (
            "fallback-first",
            "1.\u{a0}Personal · 2.\u{a0}Work",
            by_pointer,
        ),
    ] {
        let mut rt = unread();
        answer(&mut rt, &page);
        rt.set_viewport(WINDOW, 1.);
        settle(&mut rt, 3);
        let tab = tabs::tab_key(pane(&rt, FIRST), Tab::Plans);
        click_on(&mut rt, &tab);
        let (way, link) = (part(&rt, "way-ordered"), part(&rt, CHANGE_ORDER));
        let stood = rect_of(&rt, &way).unwrap();
        assert_eq!(described(&rt, &way), about);
        assert!(!draws(&rt, &link));

        let own = json!({"accounts": {"strategy": "ordered", "ordered": from}});
        rt.update(move |s, _| settings_read_as(s, own));
        settle(&mut rt, 3);
        assert_eq!(described(&rt, &way), format!("{about} {line}"));
        assert!(says(&rt, line));
        assert_eq!(rect_of(&rt, &way).unwrap(), stood);

        press(&mut rt, &link);
        let own = views(&rt.state, FIRST);
        let setting = Shows::Values(super::super::module().into(), ORDER.into());
        assert_eq!((&own.page, own.routing.tab), (&setting, Tab::Advanced));
        assert_eq!(changes(&mut rt), Vec::<Value>::new());
    }
}
