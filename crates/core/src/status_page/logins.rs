//! How the status page says which logins a module's health report means. The
//! Credential Vault writes them by their ids ("oauth:anthropic:ada-home"), for
//! a person who works in a terminal. The page calls each what Sign-ins & keys
//! calls it, and leaves the ids in the command the report ends with.

use crate::sign_ins::names::of_id;
use crate::sign_ins::state::State as Vault;

/// `words` with the logins they name called as Sign-ins & keys calls them:
/// by the row's name with what tells it from another of the same service, or,
/// while the vault's list isn't here, by the words its id makes. What stands
/// between backticks is a command, and stays as it is.
pub fn named(words: &str, vault: &Vault) -> String {
    words
        .split('`')
        .enumerate()
        .map(|(at, part)| match at % 2 {
            0 => part
                .split_inclusive(char::is_whitespace)
                .map(|word| word_named(word, vault))
                .collect(),
            _ => part.to_owned(),
        })
        .collect::<Vec<String>>()
        .join("`")
}

/// One word of a sentence with the marks and the space after it, and before
/// it the bracket it may open with.
fn word_named(word: &str, vault: &Vault) -> String {
    let id = word
        .trim_start_matches('(')
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | ';' | ':' | ')'));
    match name(id, vault) {
        Some(name) => word.replacen(id, &name, 1),
        None => word.to_owned(),
    }
}

/// What to call the login `id`; none for a word that is no login's id.
fn name(id: &str, vault: &Vault) -> Option<String> {
    let made_of_id = of_id(id)?;
    let Some(row) = vault.rows().into_iter().flatten().find(|row| row.id == id) else {
        return Some(made_of_id);
    };
    let names = vault.names();
    let name = names.name(row);
    Some(match names.label(row).or_else(|| names.account(row)) {
        Some(which) => format!("{name} ({which})"),
        None => name.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_login_is_called_by_the_words_of_its_id_and_the_command_keeps_it() {
        let vault = Vault::default();
        let report = "2 logins need signing in again: oauth:anthropic:ada-home, \
                      apikey:openai. Signing in again usually fixes it: run `ck auth login \
                      --id oauth:anthropic:ada-home --replace`";
        assert_eq!(
            named(report, &vault),
            "2 logins need signing in again: Anthropic (ada-home), \
             OpenAI. Signing in again usually fixes it: run `ck auth login \
             --id oauth:anthropic:ada-home --replace`"
        );
        for plain in [
            "It stopped and isn\u{2019}t running.",
            "note: 14:05, see https://example.com/a:b",
            "",
        ] {
            assert_eq!(named(plain, &vault), plain);
        }
    }
}
