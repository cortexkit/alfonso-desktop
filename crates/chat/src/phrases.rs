//! Two small rules for words in a sentence, for every page and app: how
//! several names read one after the other, and a capital first letter.

/// `names` as a sentence lists them: "A", "A and B", "A, B and C". Nothing
/// when there are none.
pub fn and_list<T: AsRef<str>>(names: &[T]) -> String {
    listed(names, "and")
}

/// The same as a choice: "A", "A or B", "A, B or C".
pub fn or_list<T: AsRef<str>>(names: &[T]) -> String {
    listed(names, "or")
}

fn listed<T: AsRef<str>>(names: &[T], last_joined_by: &str) -> String {
    let mut said = String::new();
    for (at, name) in names.iter().enumerate() {
        if at > 0 && at + 1 == names.len() {
            said.push(' ');
            said.push_str(last_joined_by);
            said.push(' ');
        } else if at > 0 {
            said.push_str(", ");
        }
        said.push_str(name.as_ref());
    }
    said
}

/// `words` with its first letter a capital, to start a sentence or a title.
/// The other letters stay as they are.
pub fn capitalized(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_as_a_sentence_lists_them() {
        assert_eq!(and_list::<&str>(&[]), "");
        assert_eq!(and_list(&["Alma"]), "Alma");
        assert_eq!(and_list(&["Alma", "Mae"]), "Alma and Mae");
        assert_eq!(and_list(&["Alma", "Mae", "Clio"]), "Alma, Mae and Clio");
        assert_eq!(
            or_list(&["macOS".to_owned(), "Windows".into(), "Linux".into()]),
            "macOS, Windows or Linux"
        );
    }

    #[test]
    fn only_the_first_letter_becomes_a_capital() {
        assert_eq!(capitalized(""), "");
        assert_eq!(capitalized("two hours"), "Two hours");
        assert_eq!(capitalized("élan of GPT"), "Élan of GPT");
        assert_eq!(capitalized("5 minutes"), "5 minutes");
    }
}
