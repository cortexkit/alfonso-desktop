//! The line beside a change that a Fonso's move kept from going through.

pub use crate::wire::change_move::words;

pub fn cannot_read(record: &str) -> String {
    format!("This {record} may be on another computer now. It can’t be read right now.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::change_move::Refusal;

    #[test]
    fn move_words_name_the_fonso_and_only_a_known_computer() {
        assert_eq!(
            words("Ada", &Refusal::Moving, None),
            "Ada is moving to another computer. Try again in a moment."
        );
        let moved = Refusal::Moved {
            holder: Some("internal-id".into()),
        };
        assert_eq!(
            words("Ada", &moved, Some("Office")),
            "Ada has moved to Office."
        );
        assert_eq!(
            words("Ada", &moved, None),
            "Ada has moved to another computer."
        );
    }

    #[test]
    fn a_missing_question_or_review_is_not_gone_until_its_holder_is_asked() {
        use crate::wire::review_moves::{Home, Unlisted, unlisted};

        for code in ["not_found", "ask_not_found", "review_not_found"] {
            assert!(crate::wire::change_move::record_missing(code));
            let there = Some("workshop".to_owned());
            let home = Home::Computer(there.clone());
            assert_eq!(unlisted(None, &home), Unlisted::Moved(there));
            assert_eq!(unlisted(Some("workshop"), &home), Unlisted::Gone);
            assert_eq!(unlisted(None, &Home::Unknown), Unlisted::MaybeMoved);
        }
    }
}
