//! What the panes Memories and Dreamer in a Fonso's group say of whose they
//! are, and why they show nothing.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Memories,
    Dreamer,
}

impl Kind {
    pub fn placement_words(self) -> &'static str {
        match self {
            Self::Memories => "Place this pane in a Fonso’s group to see its project’s memories.",
            Self::Dreamer => "Place this pane in a Fonso’s group to see its project’s dreamer.",
        }
    }

    /// Whose memories, or whose upkeep by the dreamer, the pane shows, for
    /// the corner of its head: the project named as the person knows it,
    /// so a pane in a group says which project it follows.
    pub fn whose(self, project: &str) -> String {
        match self {
            Self::Memories => format!("{project}’s memories"),
            Self::Dreamer => format!("{project}’s upkeep"),
        }
    }
}

/// What a pane says of a Fonso on another computer, whose memories or
/// upkeep couldn't be read there: whose they are, the computer, and `why`.
/// Never that there are none.
pub fn elsewhere_words(kind: Kind, fonso: &str, computer: &str, why: &str) -> String {
    match kind {
        Kind::Memories => {
            format!("{fonso}’s memories are on {computer} and couldn’t be read. {why}")
        }
        Kind::Dreamer => {
            format!("Upkeep for {fonso} runs on {computer} and couldn’t be read. {why}")
        }
    }
}

/// A paired computer whose name the app doesn't know, in a sentence.
pub const OTHER_COMPUTER: &str = "the other computer";

/// Why nothing can be read from a computer the app has no link to.
pub fn not_connected(computer: &str) -> String {
    let computer = if computer == OTHER_COMPUTER {
        "The other computer"
    } else {
        computer
    };
    format!("{computer} isn’t connected right now.")
}

/// Why, when the computer's Magic Context answered with a refusal, or with
/// something the app can't read.
pub const REFUSED_THERE: &str = "Magic Context there didn’t answer it.";

/// Stands where a button would change something on another computer: the app
/// only reads there.
pub fn change_there(computer: &str) -> String {
    format!("Change this on {computer}.")
}

/// What a list of memories says for a project Magic Context answered
/// `project_unknown` for: it has no chat there, so it lists none, whether
/// the project has some or not. `computer` names a paired one.
pub fn unknown_memories_words(project: &str, computer: Option<&str>) -> String {
    format!(
        "Magic Context has no chat in {project} on {} yet, so it can’t list its memories.",
        computer.unwrap_or("this computer")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::magic_context::dreamer;

    #[test]
    fn a_fonso_on_another_computer_is_never_said_to_have_none() {
        let why = not_connected("Build box");
        assert_eq!(
            elsewhere_words(Kind::Memories, "Iris", "Build box", &why),
            "Iris’s memories are on Build box and couldn’t be read. Build box isn’t connected right now."
        );
        assert_eq!(
            elsewhere_words(Kind::Dreamer, "Iris", "Build box", REFUSED_THERE),
            "Upkeep for Iris runs on Build box and couldn’t be read. Magic Context there didn’t answer it."
        );
        assert_eq!(change_there("Build box"), "Change this on Build box.");
        assert_eq!(
            unknown_memories_words("orchard", None),
            "Magic Context has no chat in orchard on this computer yet, so it can’t list its memories."
        );
    }

    /// A pane in a group says in its head's corner whose memories or upkeep
    /// it shows, by the project's name, and says plainly when Magic Context
    /// has no dreamer for that project.
    #[test]
    fn a_pane_says_whose_memories_or_upkeep_it_shows() {
        assert_eq!(
            Kind::Memories.whose("bakery-orders"),
            "bakery-orders’s memories"
        );
        assert_eq!(
            Kind::Dreamer.whose("bakery-orders"),
            "bakery-orders’s upkeep"
        );
        assert_eq!(
            dreamer::unknown_project_words("bakery-orders"),
            "Magic Context has no chat in bakery-orders yet, so there’s no upkeep to show."
        );
    }
}
