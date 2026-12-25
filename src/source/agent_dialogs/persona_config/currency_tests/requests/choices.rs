//! What a Save sends for a skill that follows its default, for one whose
//! saved pin is over the limit and for one whose older saved choices
//! disagree. Every choice is made with the control the Skills tab has for it.

use super::*;

/// A synthetic skill saved as Pinned, over the limit of pinned skills, with
/// Search in effect in its place.
const LIMITED: &str = "synthetic:limited";
/// A synthetic skill whose older saved choices disagree, kept Off.
const DISPUTED: &str = "synthetic:disputed";

fn limited() -> Value {
    let mut skill = skill(LIMITED, Some("pinned"));
    skill["effective"] = json!("search");
    skill["default"] = json!("search");
    skill["allowed"] = json!(["off", "search"]);
    skill["reasonCode"] = json!("pin_limit");
    skill["reason"] = json!("A synthetic limit.");
    skill
}

fn disputed() -> Value {
    let mut skill = skill(DISPUTED, Some("off"));
    skill["default"] = json!("search");
    skill["reasonCode"] = json!("conflicting_choices");
    skill["reason"] = json!("Two synthetic choices disagree.");
    skill
}

/// Made of on a Fonso with the one skill `item`, and the tool.
fn open_with(on: On, item: Value) -> Page {
    let mut page = Page::details(on, true);
    page.make(|made| made["skillInventory"]["items"] = json!([item]));
    page.open_made_of();
    page.settled();
    page
}

/// Nothing is saved for a skill that has only its default, and the choice it
/// follows can't be saved by picking it: with nothing waiting, that changes
/// nothing, and after another pick it takes that pick back. Any other choice
/// goes, once, in place of the default.
#[test]
fn a_skill_that_follows_its_default_sends_only_another_choice() {
    for on in BOTH {
        for other in [false, true] {
            let case = format!("{on:?}, another choice: {other}");
            let mut page = Page::open(on);
            page.choose(FOLLOWS, "Off");
            assert_eq!(page.draft().change_count(), 0, "{case}");
            page.choose(FOLLOWS, "Search");
            assert_eq!(page.note().as_deref(), Some("1 change"), "{case}");
            let drawn = page.kept_press();
            page.choose(FOLLOWS, "Off");
            assert_eq!(page.draft().change_count(), 0, "{case}: taken back");
            page.sends_nothing(&drawn, &case);

            page.turn_tool_on();
            if other {
                page.choose(FOLLOWS, "Search");
                let sent = page.sends_once(&case);
                let changes = [tool_on(), choice(FOLLOWS, "search")];
                page.check_sent(&sent, &changes, 7, Some("A"));
            } else {
                let sent = page.sends_once(&case);
                page.check_sent(&sent, &[tool_on()], 7, None);
            }
        }
    }
}

/// While older saved choices disagree, the row has a control that keeps the
/// one in effect. Pressing it sends that choice, for the one skill, though
/// it is in effect already. Another pick goes the same way, and a Save of
/// something else says nothing of the skill.
#[test]
fn a_disputed_choice_is_sent_only_once_it_is_confirmed() {
    for on in BOTH {
        for confirmed in [Some("off"), Some("search"), None] {
            let case = format!("{on:?}, confirmed: {confirmed:?}");
            let mut page = open_with(on, disputed());
            page.show(Tab::Skills, &skill_part(DISPUTED, "action"));
            assert!(page.says("Keep Off"), "{case}");
            match confirmed {
                Some("off") => page.press_on(Tab::Skills, &skill_part(DISPUTED, "action")),
                Some(_) => page.choose(DISPUTED, "Search"),
                None => page.turn_tool_on(),
            }
            assert_eq!(page.note().as_deref(), Some("1 change"), "{case}");
            let sent = page.sends_once(&case);
            match confirmed {
                Some(mode) => {
                    page.check_sent(&sent, &[choice(DISPUTED, mode)], 7, Some("A"));
                }
                None => page.check_sent(&sent, &[tool_on()], 7, None),
            }
        }
    }
}

/// What a person does with a skill whose saved pin is over the limit.
#[derive(Clone, Copy, Debug)]
enum Limited {
    UseSearch,
    Reset,
    ResetThenUseSearch,
    /// Pinned takes no press, before Use Search or after it.
    PinnedAroundUseSearch,
    Nothing,
}

/// Search is in effect for a pin over the limit, but it isn't what the
/// person saved. Only Use Search sends it, as one change, also in place of a
/// Reset that waits, and though the default is Search too. Reset sends only
/// that the skill is to follow its default. A Save of something else sends
/// neither.
#[test]
fn a_pin_over_the_limit_sends_only_what_was_asked_of_it() {
    use Limited::*;
    for on in BOTH {
        for (does, sends) in [
            (UseSearch, Some("search")),
            (Reset, Some("default")),
            (ResetThenUseSearch, Some("search")),
            (PinnedAroundUseSearch, Some("search")),
            (Nothing, None),
        ] {
            let case = format!("{on:?}, {does:?}");
            let mut page = open_with(on, limited());
            let (action, reset) = (skill_part(LIMITED, "action"), skill_part(LIMITED, "reset"));
            match does {
                UseSearch => page.press_on(Tab::Skills, &action),
                Reset => page.press_on(Tab::Skills, &reset),
                ResetThenUseSearch => {
                    page.press_on(Tab::Skills, &reset);
                    page.press_on(Tab::Skills, &action);
                }
                PinnedAroundUseSearch => {
                    page.choose(LIMITED, "Pinned");
                    assert_eq!(page.draft().change_count(), 0, "{case}");
                    page.press_on(Tab::Skills, &action);
                    page.choose(LIMITED, "Pinned");
                }
                Nothing => {
                    page.show(Tab::Skills, &action);
                    page.turn_tool_on();
                }
            }
            assert_eq!(page.note().as_deref(), Some("1 change"), "{case}");
            let sent = page.sends_once(&case);
            match sends {
                Some(mode) => page.check_sent(&sent, &[choice(LIMITED, mode)], 7, Some("A")),
                None => page.check_sent(&sent, &[tool_on()], 7, None),
            }
        }
    }
}

/// Once a read says the skill no longer takes Search, neither a Use Search
/// that waits for Save nor a press on it that began over the read before
/// sends anything. Where a skill never took it, there is no such control and
/// its Search takes no press.
#[test]
fn use_search_sends_nothing_where_the_skill_does_not_take_search() {
    let without_search = |made: &mut Value| {
        made["skillInventory"]["items"][0]["allowed"] = json!(["off"]);
    };
    let action = skill_part(LIMITED, "action");
    for on in BOTH {
        let case = format!("{on:?}, waiting for Save");
        let mut page = open_with(on, limited());
        page.press_on(Tab::Skills, &action);
        let drawn = page.kept_press();
        page.make(without_search);
        page.hint(1);
        page.settled();
        assert_eq!(page.draft().skill_changes(), [], "{case}");
        assert_eq!(page.note().as_deref(), Some(SKILLS_CHANGED), "{case}");
        page.sends_nothing(&drawn, &case);

        let case = format!("{on:?}, a press under way");
        let mut page = open_with(on, limited());
        let [x, y, w, h] = page.show(Tab::Skills, &action);
        let (x, y) = (x + w / 2., y + h / 2.);
        page.with(|rt| {
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
        });
        page.make(without_search);
        page.hint(1);
        page.settled();
        page.with(|rt| rt.pointer_up(x, y));
        page.frame();
        assert_eq!(page.draft().change_count(), 0, "{case}");
        assert!(!page.save_on(), "{case}");

        // The page as it was before that read takes the same press.
        let case = format!("{on:?}, the same press in time");
        let mut page = open_with(on, limited());
        page.show(Tab::Skills, &action);
        page.with(|rt| {
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        });
        page.frame();
        assert_eq!(page.draft().change_count(), 1, "{case}");

        let case = format!("{on:?}, never taken");
        let mut item = limited();
        item["allowed"] = json!(["off"]);
        let mut page = open_with(on, item);
        page.show(Tab::Skills, &skill_part(LIMITED, "choices"));
        assert!(page.element(&action).is_none(), "{case}");
        assert!(page.choice(LIMITED, "Search").disabled, "{case}");
        page.choose(LIMITED, "Search");
        assert_eq!(page.draft().change_count(), 0, "{case}");
        assert!(page.sent().is_empty(), "{case}");
    }
}

/// A flow, one of the ways of working the Flows tab lists for the Fonso to
/// have checked, and a tool and a skill, each changed on its own tab, go in
/// one request that one press lets through. It names the revision of the
/// configuration and that of the skills the changes were made over. The
/// skill's change says how the skill is to be used, not that it is checked.
/// Once the request is answered, it no longer holds the next Save back.
#[test]
fn a_flow_a_tool_and_a_skill_go_in_one_request() {
    const FLOW: &str = "phone-template";
    for on in BOTH {
        for by_keys in [false, true] {
            let case = format!("{on:?}, by keys: {by_keys}");
            let mut page = Page::open(on);
            page.press_on(Tab::Flows, &page::control_key(&Item::flow(FLOW), "check"));
            page.press_on(
                Tab::Tools,
                &page::control_key(&Item::capability(TOOL), "check"),
            );
            page.choose(FOLLOWS, "Search");
            assert_eq!(page.note().as_deref(), Some("3 changes"), "{case}");
            let press = if by_keys {
                Page::key_save
            } else {
                Page::click_save
            };
            let sent = page.sends_once_by(press, &case);
            let changes = [
                tool_on(),
                json!({"kind": "flow", "id": FLOW, "checked": true}),
                choice(FOLLOWS, "search"),
            ];
            page.check_sent(&sent, &changes, 7, Some("A"));
            assert!(!page.saving(), "{case}: it still holds the next one back");
            assert!(!page.page_open(), "{case}: it did what was asked");
            assert_eq!(page.sent().len(), 1, "{case}");
        }
    }
}
