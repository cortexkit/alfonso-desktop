//! A checklist keeps only vault inventory names and references. Checking a
//! box records the person's progress here, not a change to the vault.

use serde::{Deserialize, Serialize};

use crate::wire::device_removal::copies::{Domain, Item, List};

pub const FILE: &str = "device-removal-checklists.json";
pub const TITLE: &str = "Keys and passwords to change";
pub const WHY: &str = "Whoever has the computer may be able to use them. Change each one at the company that gave it to you, then save the new one in Sign-ins & keys.";
pub const INCOMPLETE: &str = "This list may be incomplete. Check your other computers, too.";
pub const MORE: &str = "There are more. Look through Sign-ins & keys, too.";
pub const UNKNOWN: &str = "CortexKit can’t tell which keys or passwords were on this computer. Change the ones that you used on it.";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Where {
    Credential,
    Secret,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Row {
    pub domain: Where,
    pub name: String,
    pub kind: String,
    pub id: Option<String>,
    pub provider: Option<String>,
    pub computer: Option<String>,
    pub done: bool,
}

impl From<Item> for Row {
    fn from(item: Item) -> Self {
        Self {
            domain: match item.domain {
                Domain::Credential => Where::Credential,
                Domain::Secret => Where::Secret,
            },
            name: item.name,
            kind: item.kind,
            id: item.id,
            provider: item.provider,
            computer: item.computer,
            done: false,
        }
    }
}

impl Row {
    pub fn kind_words(&self) -> &'static str {
        match self.kind.as_str() {
            "account" => "Sign-in",
            "api_key" | "agent_api_key" => "API key",
            "site_login" => "Website login",
            "local_program" => "Password for sudo",
            _ => "Saved key or password",
        }
    }

    pub fn instructions(&self, provider: Option<&str>) -> String {
        match (self.kind.as_str(), provider) {
            ("account", Some(provider)) => {
                format!("Sign out at {provider}, then sign in again here.")
            }
            (_, Some(provider)) => format!("Change it at {provider}."),
            (_, None) => "Change it where you got it from.".into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Checklist {
    pub removal: String,
    pub target: String,
    pub device: String,
    pub rows: Vec<Row>,
    pub more: bool,
}

impl Checklist {
    pub fn received(removal: String, target: String, device: String, list: List) -> Option<Self> {
        // An empty snapshot cannot prove that the device had no copies.
        if list.items.is_empty() {
            return None;
        }
        Some(Self {
            removal,
            target,
            device,
            rows: list.items.into_iter().map(Row::from).collect(),
            more: list.more,
        })
    }

    pub fn line(&self) -> Option<String> {
        let open = self.rows.iter().filter(|row| !row.done).count();
        (open > 0).then(|| {
            format!(
                "{open} keys and passwords to change · {} had them.",
                self.device
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_preserves_inventory_references_and_ticks_without_values() {
        let bytes = br#"{"result":{"items":[{"domain":"credential","id":"oauth:anthropic","kind":"account","name":"Claude","provider":"anthropic","token":"not-in-the-checklist"},{"domain":"secret","kind":"agent_api_key","name":"build-key","value":"not-in-the-checklist"}],"more":true}}"#;
        let list = crate::wire::device_removal::copies::decode_list(bytes).unwrap();
        let mut check =
            Checklist::received("op".into(), "target".into(), "Laptop".into(), list).unwrap();
        check.rows[0].done = true;
        let saved = serde_json::to_string(&check).unwrap();
        assert!(!saved.contains("not-in-the-checklist"));
        let restored: Checklist = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored, check);
        assert_eq!(
            restored.line().as_deref(),
            Some("1 keys and passwords to change · Laptop had them.")
        );
        assert!(restored.more);
        assert_eq!(
            restored.rows[0].instructions(Some("Anthropic")),
            "Sign out at Anthropic, then sign in again here."
        );
        assert_eq!(
            restored.rows[1].instructions(None),
            "Change it where you got it from."
        );
        assert!(
            Checklist::received(
                "op".into(),
                "target".into(),
                "Laptop".into(),
                List {
                    items: Vec::new(),
                    more: false
                }
            )
            .is_none()
        );
    }
}
