//! Which read of what a Fonso is made of a Save may go over.

use super::*;

/// A hint makes one read, though it names the revision already held, and so
/// do two that come before that read starts. Until it answers nothing can be
/// saved, not even by a press made in the moment before the window hears of
/// the hint. Once it has, a press made since goes once, and an old one still
/// does nothing.
#[test]
fn a_hint_at_the_revision_held_makes_one_read_and_holds_save_for_it() {
    for on in BOTH {
        for hints in [1, 2] {
            let case = format!("{on:?}, {hints} before the read");
            let mut page = Page::open(on);
            page.turn_tool_on();
            page.pick(FOLLOWS, SkillMode::Search);
            assert!(page.save_on(), "{case}");
            let drawn = page.kept_press();
            let reads = page.reads();

            let answer = page.hold_read();
            page.hint(hints);
            assert_eq!(page.reads(), reads, "{case}: the window has yet to hear");
            page.update(|s, tx| drawn(s, tx));
            page.until("the read a hint asks for", |page| page.reads() > reads);
            page.sends_nothing(&drawn, &case);
            assert_eq!(page.reads(), reads + 1, "{case}: before the answer");
            answer.send(()).unwrap();
            page.settled();
            assert_eq!(page.reads(), reads + 1, "{case}: after it");
            assert!(page.sent().is_empty(), "{case}");

            page.nothing_from(&drawn, &case);
            let sent = page.sends_once(&case);
            page.check_sent(&sent, &[tool_on(), choice(FOLLOWS, "search")], 7, Some("A"));
            assert!(!page.page_open(), "{case}: it did what was asked");
        }
    }
}

/// A hint that comes while a read is on its way asks for another, and only
/// that one counts: what the earlier read gives is neither shown nor saved
/// over, whether its answer comes before the later read starts or after.
#[test]
fn a_hint_during_a_read_keeps_that_reads_answer_from_backing_a_save() {
    for on in BOTH {
        for early_first in [true, false] {
            let case = format!("{on:?}, answered before the next starts: {early_first}");
            let mut page = Page::open(on);
            page.turn_tool_on();
            let drawn = page.kept_press();
            let (reads, answered) = (page.reads(), page.holder.answered(READ));

            // Each read gives another inventory, which tells the reads apart.
            page.make(|made| made["skillInventory"]["revision"] = json!("B"));
            let early = page.hold_read();
            page.hint(1);
            page.until("the first read", |page| page.reads() == reads + 1);
            page.make(|made| made["skillInventory"]["revision"] = json!("C"));
            let late = page.hold_read();
            page.hint(1);
            if early_first {
                early.send(()).unwrap();
                page.until("the read after it", |page| page.reads() == reads + 2);
            } else {
                page.until("the read after it", |page| page.reads() == reads + 2);
                early.send(()).unwrap();
            }
            page.until("the first answer", |page| {
                page.holder.answered(READ) == answered + 1
            });
            page.idle();
            assert_eq!(page.inventory(), "A", "{case}: the first answer shows");
            assert_eq!(fresh(&page.rt.state, &page.agent), None, "{case}");
            page.sends_nothing(&drawn, &case);

            late.send(()).unwrap();
            page.settled();
            assert_eq!(page.inventory(), "C", "{case}");
            assert_eq!(page.reads(), reads + 2, "{case}");
            let sent = page.sends_once_by(Page::key_save, &case);
            page.check_sent(&sent, &[tool_on()], 7, None);
        }
    }
}

/// Details already holds what the Fonso is made of, and no hint has come
/// since. Opening Made of reads it once more all the same. Until that
/// answers, the page shows what Details held, but there is no read for a
/// skill to be changed over, and Save is off. A choice for a skill made even
/// so is dropped, never sent, once the read gives another inventory.
#[test]
fn made_of_saves_nothing_over_what_details_read_before_it_opened() {
    for on in BOTH {
        let case = format!("{on:?}");
        let mut page = Page::details(on, true);
        let reads = page.reads();
        page.idle();
        assert_eq!(page.reads(), reads, "{case}: Details at rest reads nothing");

        page.make(|made| made["skillInventory"]["revision"] = json!("B"));
        let answer = page.hold_read();
        page.open_made_of();
        page.until("the read the opening asks for", |page| page.reads() > reads);
        assert_eq!(page.inventory(), "A", "{case}: shown meanwhile");
        assert_eq!(
            fresh(&page.rt.state, &page.agent),
            None,
            "{case}: a control that asks before it changes a skill is told no"
        );
        page.turn_tool_on();
        page.pick(FOLLOWS, SkillMode::Search);
        let drawn = page.kept_press();
        page.sends_nothing(&drawn, &case);
        assert_eq!(page.reads(), reads + 1, "{case}: one read for the opening");

        answer.send(()).unwrap();
        page.settled();
        assert_eq!(page.inventory(), "B", "{case}");
        assert_eq!(page.reads(), reads + 1, "{case}");
        assert_eq!(page.draft().skill_changes(), [], "{case}: chosen over A");
        assert_eq!(page.note().as_deref(), Some(SKILLS_CHANGED), "{case}");
        page.nothing_from(&drawn, &case);

        page.pick(FOLLOWS, SkillMode::Search);
        // A press on the drawing that shows now is taken like any other.
        let press = page.kept_press();
        let press = |page: &mut Page| page.update(|s, tx| press(s, tx));
        let sent = page.sends_once_by(press, &case);
        page.check_sent(&sent, &[tool_on(), choice(FOLLOWS, "search")], 7, Some("B"));
    }
}
