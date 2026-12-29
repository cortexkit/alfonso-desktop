//! Names and status lines for logins the vault doesn’t use on this computer.

use super::{key_name, names, short_day};
use crate::clock::Zone;
use crate::wire::connectors::{HiddenLogin, LostLogin};
use crate::wire::login::{Provider, server};

pub const LOST: &str = "Went with a removed computer";

/// A named account's entry is the longest match: a shorter entry can also
/// be a prefix of another catalog entry's id.
pub fn account_entry<'a>(id: &str, providers: &'a [Provider]) -> Option<&'a Provider> {
    providers
        .iter()
        .filter(|entry| key_name::under_entry(&entry.id, id))
        .max_by_key(|entry| entry.id.len())
}

pub fn lost_name(lost: &LostLogin, providers: Option<&[Provider]>) -> String {
    let sign_in = lost.sign_in.as_ref();
    if let Some(host) = sign_in
        .filter(|sign_in| sign_in.provider == server::PROVIDER)
        .and_then(|sign_in| sign_in.resource.as_deref())
        .filter(|address| server::displayable(address))
        .and_then(names::written_host)
    {
        return host.to_owned();
    }
    if let Some(entry) = providers.and_then(|providers| account_entry(&lost.id, providers)) {
        return lost
            .id
            .strip_prefix(&entry.id)
            .and_then(|tail| tail.strip_prefix(':'))
            .map_or_else(
                || entry.display_name.clone(),
                |label| format!("{} ({label})", entry.display_name),
            );
    }
    names::of_id(&lost.id).unwrap_or_else(|| {
        if key_name::under_entry("chatgpt:openai", &lost.id) {
            "ChatGPT".into()
        } else if let Some(sign_in) = sign_in {
            crate::analytics::provider_name(&sign_in.provider)
        } else {
            "Sign-in".into()
        }
    })
}

pub fn lost_provider(lost: &LostLogin) -> Option<&str> {
    lost.sign_in
        .as_ref()
        .map(|sign_in| sign_in.provider.as_str())
        .or_else(|| names::service_of_id(&lost.id))
}

pub fn lost_line(lost: &LostLogin, now_ms: i64, zone: Zone) -> String {
    let Some(computer) = computer_name(lost.home_computer_name.as_deref()) else {
        return "was on a removed computer".into();
    };
    match short_day(lost.lost_at_ms, now_ms, zone) {
        Some(day) => format!("was on {computer} · removed {day}"),
        None => format!("was on {computer}"),
    }
}

fn computer_name(name: Option<&str>) -> Option<&str> {
    name.map(str::trim).filter(|name| !name.is_empty())
}

pub struct HiddenWords {
    line: String,
    detail: String,
}

impl HiddenWords {
    /// What the row says under its name: one line while it is closed, and the
    /// whole of it, in that line's place, while it is open.
    pub fn shown(&self, opened: bool) -> &str {
        if opened { &self.detail } else { &self.line }
    }
}

pub fn hidden_words(id: &str, name: &str, logins: &[HiddenLogin]) -> Option<HiddenWords> {
    let mut seen = std::collections::HashSet::new();
    let mut computers: Vec<_> = logins
        .iter()
        .filter(|login| login.id == id && seen.insert(&login.home_computer))
        .map(|login| {
            computer_name(login.home_computer_name.as_deref()).unwrap_or("Another computer")
        })
        .collect();
    let last = computers.pop()?;
    let (computers, verb) = if computers.is_empty() {
        (last.to_owned(), "has another login")
    } else {
        (
            format!("{} and {last}", computers.join(", ")),
            "have other logins",
        )
    };
    Some(HiddenWords {
        line: format!("{computers} {verb} with this name"),
        detail: format!(
            "{computers} {verb} called {name}. This computer uses its own. To use both, add the other one here under another name."
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_computer_names_fall_back_without_exposing_machine_ids() {
        let body = fixture_bytes!("connectors-v2-other-computers-pretag/other-computers.json");
        let mut inventory = crate::wire::connectors::decode_inventory(body).unwrap();
        let lost = &mut inventory.lost_logins[0];
        assert_eq!(
            lost_line(lost, 1767744000000, Zone::Utc),
            "was on Old desk · removed 6 Jan"
        );
        lost.home_computer_name = None;
        assert_eq!(
            lost_line(lost, 1767744000000, Zone::Utc),
            "was on a removed computer"
        );
        assert_eq!(
            lost_name(&inventory.lost_logins[2], None),
            "tools.example.test"
        );

        let id = "oauth:anthropic";
        assert!(hidden_words("oauth:other", "Other", &inventory.hidden_logins).is_none());
        inventory.hidden_logins.push(HiddenLogin {
            id: id.into(),
            home_computer: "other-computer".into(),
            home_computer_name: None,
        });
        assert_eq!(
            hidden_words(id, "Claude", &inventory.hidden_logins)
                .unwrap()
                .line,
            "Mac Studio and Another computer have other logins with this name"
        );
        assert_eq!(
            hidden_words(id, "Claude", &inventory.hidden_logins[1..])
                .unwrap()
                .line,
            "Another computer has another login with this name"
        );
    }
}
