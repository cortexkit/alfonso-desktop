//! What a Save sends after an earlier one was lost or refused.

use super::*;

/// A Save whose answer is lost goes again as the very same request, under its
/// key, though the same is read again in between. Once a read gives another
/// inventory, the choice for a skill has to be made again, and the same
/// choice is then another request, with nothing said of the lost one.
#[test]
fn a_lost_save_goes_again_as_itself_until_the_skills_are_another_inventory() {
    for on in BOTH {
        for changed in [false, true] {
            let case = format!("{on:?}, another inventory: {changed}");
            let mut page = Page::open(on);
            page.turn_tool_on();
            page.pick(FOLLOWS, SkillMode::Search);
            page.answer_saves(lost());
            let first = page.sends_once(&case);
            let changes = [tool_on(), choice(FOLLOWS, "search")];
            page.check_sent(&first, &changes, 7, Some("A"));
            page.until("the end of the wait for it", |page| {
                current(&page.rt.state, &page.agent).is_some()
            });
            let said = page.note().expect("that it may have been saved");
            assert_ne!(said, "2 changes", "{case}");

            if changed {
                page.make(|made| made["skillInventory"]["revision"] = json!("B"));
            }
            page.hint(1);
            page.settled();
            if changed {
                assert_eq!(page.draft().skill_changes(), [], "{case}");
                assert_eq!(page.note().as_deref(), Some(SKILLS_CHANGED), "{case}");
                page.pick(FOLLOWS, SkillMode::Search);
                assert_eq!(page.note().as_deref(), Some("2 changes"), "{case}");
            } else {
                assert_eq!(page.note(), Some(said), "{case}");
            }

            page.answer_saves(saved());
            let again = page.sends_once(&case);
            if changed {
                page.check_sent(&again, &changes, 7, Some("B"));
                assert_ne!(again["requestKey"], first["requestKey"], "{case}");
            } else {
                assert_eq!(again, first, "{case}: not the same request");
            }
            assert!(!page.page_open(), "{case}: it did what was asked");
            assert_eq!(page.sent().len(), 2, "{case}");
        }
    }
}

/// Both refusals that say the skills are not what the person chose from, each
/// as an error and in a reply's body, with no watch open to say so as well.
/// Save waits for one read, made without being asked for. The choice for the
/// skill is gone, though the read gives the very same revisions, and the tool
/// stays changed. The same choice made again is a new request, with nothing
/// said of the refusal before it goes.
#[test]
fn a_refusal_over_the_skills_waits_for_one_read_and_ends_the_request() {
    for on in BOTH {
        for code in ["skill_inventory_stale", "skill_source_unavailable"] {
            for in_body in [false, true] {
                let case = format!("{on:?}, {code}, in the body: {in_body}");
                let mut page = Page::details(on, false);
                page.open_made_of();
                page.settled();
                page.turn_tool_on();
                page.pick(FOLLOWS, SkillMode::Search);
                let changes = [tool_on(), choice(FOLLOWS, "search")];
                let drawn = page.kept_press();
                let reads = page.reads();

                page.answer_saves(if in_body {
                    let body = json!({"code": code, "message": "a synthetic refusal"});
                    Ok(body.to_string().into_bytes())
                } else {
                    Err(PairedError::Refused {
                        code: code.into(),
                        message: "a synthetic refusal".into(),
                        detail: None,
                    })
                });
                let answer = page.hold_read();
                let first = page.sends_once(&case);
                page.check_sent(&first, &changes, 7, Some("A"));
                page.until("the read the refusal asks for", |page| page.reads() > reads);
                assert_eq!(page.draft().skill_changes(), [], "{case}");
                assert_eq!(page.draft().change_count(), 1, "{case}: the tool");
                assert_eq!(page.note().as_deref(), Some(SKILLS_CHANGED), "{case}");
                page.sends_nothing(&drawn, &case);
                assert_eq!(page.reads(), reads + 1, "{case}: before the answer");

                answer.send(()).unwrap();
                page.settled();
                assert_eq!(page.reads(), reads + 1, "{case}: after it");
                assert_eq!(page.inventory(), "A", "{case}: as it was");
                assert_eq!(page.draft().skill_changes(), [], "{case}");
                assert_eq!(page.note().as_deref(), Some(SKILLS_CHANGED), "{case}");
                assert!(page.save_on(), "{case}: the tool can be saved");

                page.pick(FOLLOWS, SkillMode::Search);
                assert_eq!(page.note().as_deref(), Some("2 changes"), "{case}");
                page.answer_saves(saved());
                let again = page.sends_once(&case);
                page.check_sent(&again, &changes, 7, Some("A"));
                assert_ne!(again["requestKey"], first["requestKey"], "{case}");
                assert!(!page.page_open(), "{case}: it did what was asked");
            }
        }
    }
}
