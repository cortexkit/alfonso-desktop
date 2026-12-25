//! What becomes of a choice waiting for Save when a read gives its skill
//! otherwise, with the inventory's revision the same.

use super::*;

fn capability<'a>(made: &'a mut Value, tag: &str) -> &'a mut Value {
    let rows = made["capabilities"].as_array_mut();
    rows.expect("the persona's tools")
        .iter_mut()
        .find(|row| row["tag"] == tag)
        .expect("a tool of the persona's")
}

/// Two windows hold Made of on one Fonso, and the first has a Reset waiting.
/// Once the second saves Off, the very default, in place of the saved choice,
/// the first page drops its Reset and says so: following the default is
/// another thing than Off. Once the second takes the saved choice away, what
/// the Reset was for is done, and it goes without a word. The other changes
/// waiting there stay, and its next Save sends those alone.
#[test]
fn a_reset_waiting_in_one_window_goes_once_another_window_settles_the_skill() {
    for on in BOTH {
        for cleared in [false, true] {
            let case = format!("{on:?}, cleared: {cleared}");
            let mut page = Page::open(on);
            page.turn_tool_on();
            page.pick(FOLLOWS, SkillMode::Search);
            page.edit(|draft| draft.reset_skill(SAVED));
            assert_eq!(page.draft().change_count(), 3, "{case}");
            assert_eq!(page.note().as_deref(), Some("3 changes"), "{case}");
            let drawn = page.kept_press();

            page.open_beside();
            let sent = if cleared {
                page.edit(|draft| draft.reset_skill(SAVED));
                "default"
            } else {
                page.pick(SAVED, SkillMode::Off);
                "off"
            };
            // What the holder says from the read after this Save on.
            page.make(|made| {
                made["revision"] = json!(8);
                made["skillInventory"]["items"][0] = skill(SAVED, (!cleared).then_some("off"));
            });
            let theirs = page.sends_once(&case);
            page.check_sent(&theirs, &[choice(SAVED, sent)], 7, Some("A"));
            page.settled();
            assert!(!page.page_open(), "{case}: the second window's page");

            page.window = None;
            let draft = page.draft();
            assert_eq!(draft.read().revision, Some(8), "{case}");
            assert_eq!(draft.change_count(), 2, "{case}: the other two stay");
            assert_eq!(draft.skills_changed(), !cleared, "{case}");
            let note = if cleared { "2 changes" } else { SKILLS_CHANGED };
            assert_eq!(page.note().as_deref(), Some(note), "{case}");
            page.nothing_from(&drawn, &case);
            let ours = page.sends_once(&case);
            page.check_sent(&ours, &[tool_on(), choice(FOLLOWS, "search")], 8, Some("A"));
        }
    }
}

/// A skill that is gone from one read and back in the next, with the
/// inventory's revision the same, comes back with nothing waiting: the page
/// said that its choice was dropped, and Save sends only the other one.
#[test]
fn a_choice_for_a_skill_that_went_does_not_come_back_with_it() {
    for on in BOTH {
        let case = format!("{on:?}");
        let mut page = Page::open(on);
        page.pick(SAVED, SkillMode::Pinned);
        page.pick(FOLLOWS, SkillMode::Search);
        let drawn = page.kept_press();

        page.make(|made| {
            let items = made["skillInventory"]["items"].as_array_mut().unwrap();
            items.retain(|item| item["id"] != FOLLOWS);
        });
        page.hint(1);
        page.settled();
        assert_eq!(page.draft().skill_rows().count(), 1, "{case}: it went");
        assert_eq!(page.draft().change_count(), 1, "{case}");
        assert_eq!(page.note().as_deref(), Some(SKILLS_CHANGED), "{case}");

        page.make(|made| {
            let items = made["skillInventory"]["items"].as_array_mut().unwrap();
            items.push(skill(FOLLOWS, None));
        });
        page.hint(1);
        page.settled();
        assert_eq!(page.inventory(), "A", "{case}");
        assert_eq!(page.draft().skill_rows().count(), 2, "{case}: it came back");
        assert_eq!(page.draft().change_count(), 1, "{case}: its choice too");
        page.nothing_from(&drawn, &case);
        let sent = page.sends_once(&case);
        page.check_sent(&sent, &[choice(SAVED, "pinned")], 7, Some("A"));
    }
}

/// A tool turned off under one module waits while the person looks at
/// another. A read in which a pinned skill only reached the prompt leaves
/// it, and the choices for skills, as they were: going back to the module
/// shows the tool off, and Save sends it so. A read in which a tool changed
/// too drops it, as before: the tool shows as it is saved.
#[test]
fn a_skill_reaching_the_prompt_leaves_a_tool_turned_off_under_another_module() {
    const READER: &str = "code.read/v1";
    for on in BOTH {
        for tools_too in [false, true] {
            let case = format!("{on:?}, a tool changed too: {tools_too}");
            let mut page = Page::open(on);
            page.pick(FOLLOWS, SkillMode::Search);
            page.update(|s, tx| {
                page::pick_tab(s, Tab::Tools, tx);
                page::toggle_tool(s, &Item::capability(READER), "outline", tx);
            });
            page.edit(|draft| draft.pick_served_by(READER, "fixture-conflict"));
            assert_eq!(page.draft().change_count(), 2, "{case}");
            let drawn = page.kept_press();

            page.make(|made| {
                for item in made["skillInventory"]["items"].as_array_mut().unwrap() {
                    item["pinState"] = json!("pending_add");
                }
                if tools_too {
                    capability(made, "web.search/v1")["checked"] = json!(true);
                }
            });
            page.hint(1);
            page.settled();
            let waiting = SkillPinState::PendingAdd;
            let draft = page.draft();
            let landed = draft.skill_rows().all(|row| row.skill.pin_state == waiting);
            assert!(landed, "{case}");
            assert_eq!(draft.change_count(), 2, "{case}");
            assert!(!draft.skills_changed(), "{case}");
            page.nothing_from(&drawn, &case);

            page.edit(|draft| draft.pick_served_by(READER, "fixture-read"));
            let sent = page.sends_once(&case);
            let mut changes = vec![choice(FOLLOWS, "search")];
            if !tools_too {
                let off =
                    json!({"kind": "capability", "id": READER, "unticked_tools": ["outline"]});
                changes.insert(0, off);
            }
            page.check_sent(&sent, &changes, 7, Some("A"));
        }
    }
}
