//! What Permissions says about computers left out because this app is not paired.

#[derive(Clone, Copy)]
pub enum Entries {
    Answers,
    Permissions,
}

impl Entries {
    pub fn missing(self, names: &[&str]) -> Option<String> {
        let entries = match self {
            Self::Answers => "answers",
            Self::Permissions => "permissions",
        };
        let (whose, pronoun) = match names {
            [] => return None,
            [one] => (format!("{one}’s {entries}"), "it"),
            [one, two] => (format!("{one} and {two}’s {entries}"), "them"),
            many => (
                format!("The {entries} on {} of your computers", many.len()),
                "them",
            ),
        };
        Some(format!(
            "{whose} aren’t shown here, because this app isn’t paired with {pronoun}."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::Entries;

    #[test]
    fn permissions_and_answers_name_up_to_two_unpaired_computers() {
        for (names, answers, permissions) in [
            (
                &["Garden shed"][..],
                "Garden shed’s answers aren’t shown here, because this app isn’t paired with it.",
                "Garden shed’s permissions aren’t shown here, because this app isn’t paired with it.",
            ),
            (
                &["Garden shed", "Studio"][..],
                "Garden shed and Studio’s answers aren’t shown here, because this app isn’t paired with them.",
                "Garden shed and Studio’s permissions aren’t shown here, because this app isn’t paired with them.",
            ),
            (
                &["Garden shed", "Studio", "Workshop"][..],
                "The answers on 3 of your computers aren’t shown here, because this app isn’t paired with them.",
                "The permissions on 3 of your computers aren’t shown here, because this app isn’t paired with them.",
            ),
        ] {
            assert_eq!(Entries::Answers.missing(names).as_deref(), Some(answers));
            assert_eq!(
                Entries::Permissions.missing(names).as_deref(),
                Some(permissions)
            );
        }
        for tab in [Entries::Answers, Entries::Permissions] {
            assert_eq!(tab.missing(&[]), None);
        }
    }
}
