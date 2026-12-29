//! What an approval card still has below the lower edge of its scrolled
//! part, and in which words the card says so. An answer that allows something
//! waits until the end of the card was in sight, so that nobody allows what
//! they weren't shown.

/// The tip of an answer that waits for the rest of the card, what a screen
/// reader says of it, and the button at the edge that leads there.
pub const READ_FIRST: &str = "Read to the end before approving";

/// Less than this below the edge, in points, is no part of the card: a
/// position rounded to the screen's pixels can stop short of the end by it.
pub const SLACK: f32 = 1.;

/// What follows below the edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Below {
    /// So many more lines of the command.
    Lines(usize),
    /// Anything else.
    More,
}

/// What follows when `left` points of the card are below the edge; none at
/// its end. `after` is how much of them stands after the last line of the
/// card's command, whose lines are `line` points high; none on a card without
/// a command, or before it is laid out. A line cut by the edge counts as one
/// that follows.
pub fn below(left: f32, after: Option<f32>, line: f32) -> Option<Below> {
    if left <= SLACK {
        return None;
    }
    let hidden = after.map_or(0., |after| left - after);
    if hidden <= SLACK || line <= 0. {
        return Some(Below::More);
    }
    Some(Below::Lines(((hidden - SLACK) / line).ceil() as usize))
}

impl Below {
    /// The words of the button at the edge. `waits` says that an answer that
    /// allows something still waits for the end of the card.
    pub fn words(self, waits: bool) -> String {
        match self {
            Self::Lines(1) => "1 more line".into(),
            Self::Lines(lines) => format!("{lines} more lines"),
            Self::More if waits => READ_FIRST.into(),
            Self::More => "More below".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_counts_the_lines_of_a_command_and_names_nothing_else() {
        let words = |left, after| below(left, after, 20.).map(|below| below.words(false));
        // 160 points of the command and 100 after it are out of sight.
        assert_eq!(words(260., Some(100.)).as_deref(), Some("8 more lines"));
        // A line cut in two still follows.
        assert_eq!(words(250., Some(100.)).as_deref(), Some("8 more lines"));
        assert_eq!(words(115., Some(100.)).as_deref(), Some("1 more line"));
        // The whole command was shown; the agent's reason still follows.
        assert_eq!(words(100., Some(100.)).as_deref(), Some("More below"));
        assert_eq!(words(100., None).as_deref(), Some("More below"));
        // While an answer waits, the button says for what.
        assert_eq!(Below::More.words(true), READ_FIRST);
        assert_eq!(Below::Lines(8).words(true), "8 more lines");
    }

    #[test]
    fn nothing_follows_at_the_end_of_the_card() {
        assert_eq!(below(0., Some(100.), 20.), None);
        assert_eq!(below(0.4, None, 20.), None);
        assert_eq!(below(1.5, None, 20.), Some(Below::More));
    }
}
