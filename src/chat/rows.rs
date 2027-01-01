//! The rows of a chat's list, as `alfonso-chat` makes them, and how many
//! points of room stand above each.

pub use alfonso_chat::rows::Room;
pub use alfonso_chat::rows::steps::{
    Above, Change, ChangeSet, Held, List, Memory, Part, Parts, Row, Summary, Thing, Touched,
    View as Steps, ViewChange, What,
};

use super::fold::Now;

/// The room between any two things that stand in the chat: a message, a
/// block of work, a card, a stretch's line. It is one size everywhere, so
/// the chat keeps one rhythm whatever follows what.
pub const APART: f32 = 20.;

/// The room between a stretch's line and the stretch open under it.
const UNDER_LINE: f32 = 8.;

/// The room above the system's instructions and a module's prompt.
const ABOVE_PROMPT: f32 = 8.;

/// The room between such an entry and what follows it, the model's answer.
const UNDER_PROMPT: f32 = 12.;

/// The room under the chat's last row.
const END: f32 = 28.;

/// The height of the line at the chat's end that says the Alfonso works,
/// where the chat shows its work above the line.
pub const WORKING_LINE: f32 = 28.;

/// The height of that line where the chat hides the work and the line names
/// it, beside the Alfonso's picture.
pub const DOING_LINE: f32 = 36.;

/// How many points stand above a row: none where it goes on in the block of
/// the row before it.
pub fn above(above: Above) -> f32 {
    match above {
        Above::Room(room) => points(room),
        Above::SameBlock => 0.,
    }
}

/// Whether a row stands apart from the one before it, and doesn't go on in
/// its block.
pub fn begins_block(row: &Row) -> bool {
    row.above != Above::SameBlock
}

/// How many points `room` is.
fn points(room: Room) -> f32 {
    match room {
        Room::Apart => APART,
        Room::UnderLine => UNDER_LINE,
        Room::AbovePrompt => ABOVE_PROMPT,
        Room::UnderPrompt => UNDER_PROMPT,
        Room::End { kept: None } => END,
        Room::End {
            kept: Some(Now::Working),
        } => END + (APART + WORKING_LINE),
        Room::End {
            kept: Some(Now::Doing),
        } => END + (APART + DOING_LINE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use alfonso_chat::rows::{Row, What, rows};

    use crate::chat::levels::Level;
    use crate::chat::sample;

    fn keys(rows: &[Row]) -> Vec<(&str, f32)> {
        rows.iter()
            .map(|row| (row.key.as_str(), points(row.above)))
            .collect()
    }

    #[test]
    fn the_shared_standing_is_visible_once_and_spoken_with_each_message() {
        let mut rt = crate::screen_tests::window_of((1400., 1000.));
        rt.update(|s, _| crate::chat::scenes::waiting(s));
        crate::screen_tests::settle(&mut rt, 4);
        let standing = "Adding to this turn";
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|element| element.text.as_deref() == Some(standing) && !element.exiting)
                .count(),
            1
        );
        let tree = rt.accessibility_tree();
        for words in crate::chat::scenes::WAITING_MESSAGES {
            let expected = format!("{words} {standing}");
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(&expected)),
                "no spoken label {expected:?}"
            );
        }
    }

    // A chat follows its end, so the room of the line that says the Alfonso
    // works must not come and go with the line: the rows of a chat at rest
    // end on that much more room.
    #[test]
    fn the_working_lines_room_stays_under_a_chat_at_rest() {
        let whole = sample::named("whole").unwrap();
        for (level, line) in [
            (Level::Work, WORKING_LINE),
            (Level::Everything, WORKING_LINE),
            (Level::Conversation, DOING_LINE),
        ] {
            let view = level.view();
            let at_work = rows(
                &whole.items,
                &view,
                &HashMap::new(),
                true,
                sentences::Language::English,
            );
            let at_rest = rows(
                &whole.items,
                &view,
                &HashMap::new(),
                false,
                sentences::Language::English,
            );
            let now = &at_work[at_work.len() - 2];
            assert!(matches!(now.what, What::Now(_)), "{level:?}");
            assert!(
                at_rest.iter().all(|row| !matches!(row.what, What::Now(_))),
                "{level:?}: a chat at rest says it works"
            );
            let under = |rows: &[Row]| points(rows.last().unwrap().above);
            assert_eq!(under(&at_work), END, "{level:?}");
            assert_eq!(under(&at_rest), END + points(now.above) + line, "{level:?}");
        }
        // A chat with nothing in it has no line to keep room for.
        let empty = rows(
            &[],
            &Level::Work.view(),
            &HashMap::new(),
            false,
            sentences::Language::English,
        );
        assert_eq!(points(empty.last().unwrap().above), END);
    }

    // The built-in sample's whole chat at the Work level: older stretches are one
    // line, the newest is open under its line, and the Alfonso works.
    #[test]
    fn the_newest_stretch_stands_open_under_its_line() {
        let whole = sample::named("whole").unwrap();
        let rows = rows(
            &whole.items,
            &Level::Work.view(),
            &HashMap::new(),
            whole.live,
            sentences::Language::English,
        );
        let keys = keys(&rows);
        // The chat ends on the person's queued message, the line that says
        // the Alfonso works, and the room under it.
        assert_eq!(
            keys[keys.len() - 3..],
            [("u3", APART), ("now", APART), ("end", END)]
        );
        let line = rows
            .iter()
            .rposition(|row| matches!(row.what, What::Stretch { .. }))
            .expect("the chat has a stretch");
        assert!(matches!(rows[line].what, What::Stretch { open: true, .. }));
        // What is open under the line starts close to it.
        assert_eq!(points(rows[line + 1].above), UNDER_LINE);
        // Every older stretch is shut: one line, nothing under it.
        let shut = rows[..line]
            .iter()
            .filter(|row| matches!(row.what, What::Stretch { open: false, .. }))
            .count();
        let open = rows[..line]
            .iter()
            .filter(|row| matches!(row.what, What::Stretch { open: true, .. }))
            .count();
        assert!(shut >= 2, "{keys:?}");
        assert_eq!(open, 0);
        assert!(
            !rows[..line]
                .iter()
                .any(|row| matches!(row.what, What::Block(_)))
        );
    }

    #[test]
    fn at_conversation_the_chat_is_messages_and_one_line_of_what_goes_on() {
        let whole = sample::named("whole").unwrap();
        let rows = rows(
            &whole.items,
            &Level::Conversation.view(),
            &HashMap::new(),
            whole.live,
            sentences::Language::English,
        );
        assert!(
            rows.iter()
                .all(|row| !matches!(row.what, What::Block(_) | What::Stretch { .. }))
        );
        assert!(matches!(rows[rows.len() - 2].what, What::Now(Now::Doing)));
    }
}
