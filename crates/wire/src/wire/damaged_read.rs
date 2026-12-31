use subc_client_rs::CallError;

/// A part answered but cannot read its own data. No local diagnosis is
/// offered when the data belongs to a paired computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamagedRead {
    part: String,
    message: Option<String>,
    computer: Option<String>,
}

impl DamagedRead {
    pub fn from_call(part: &str, error: &CallError) -> Option<Self> {
        let CallError::Module(refusal) = error else {
            return None;
        };
        Self::from_refusal(part, &refusal.code, &refusal.message)
    }

    /// Also used when a decoder already holds the refusal separately.
    pub fn from_refusal(part: &str, code: &str, message: &str) -> Option<Self> {
        is_damaged(code).then(|| Self {
            part: crate::module_names::label(part).into(),
            message: paragraph(message).map(crate::visible_text::confirmation),
            computer: None,
        })
    }

    /// Some paired reads know that the host is remote before its name is known.
    pub fn on_other_computer(mut self, name: Option<&str>) -> Self {
        self.computer = Some(crate::visible_text::confirmation(
            name.filter(|name| !name.trim().is_empty())
                .unwrap_or("the other computer"),
        ));
        self
    }

    pub fn is_local(&self) -> bool {
        self.computer.is_none()
    }

    pub fn words(&self) -> String {
        match (&self.message, &self.computer) {
            (Some(message), Some(computer)) => format!("On {computer}: {message}"),
            (Some(message), None) => message.clone(),
            (None, computer) => fallback(&self.part, computer.as_deref()),
        }
    }
}

pub(super) fn is_damaged(code: &str) -> bool {
    code == "store_damaged"
}

pub(super) fn fallback(part: &str, computer: Option<&str>) -> String {
    match computer {
        Some(computer) => format!("The data of {part} on {computer} is damaged."),
        None => format!("The data of {part} is damaged."),
    }
}

fn paragraph(message: &str) -> Option<&str> {
    let message = message.trim();
    // Keep instructions that are part of another sentence or followed by
    // more explanation. Only the standalone final command is redundant.
    let body = ["Run `ck doctor`.", "Run ck doctor."]
        .into_iter()
        .find_map(|command| message.strip_suffix(command))
        .filter(|before| {
            before.is_empty()
                || (before.ends_with(char::is_whitespace)
                    && before.trim_end().ends_with(['.', '!', '?']))
        })
        .map_or(message, str::trim_end);
    body.chars()
        .any(|c| !c.is_whitespace() && crate::visible_text::shows(c))
        .then_some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_read_takes_the_recorded_message_without_the_doctor_instruction() {
        let body: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/plexus-0.1.23-pretag/damaged-store-v1/database.json"
        ))
        .unwrap();
        let call = CallError::Module(serde_json::from_value(body["refused_call"].clone()).unwrap());
        let damage = DamagedRead::from_call("plexus", &call).unwrap();
        assert_eq!(
            damage.words(),
            "Your connections and permissions can't be read, because Service Connections' database is damaged."
        );
        assert!(damage.is_local());

        let call = CallError::Module(
            serde_json::from_slice(include_bytes!(
                "../../../../fixtures/store-damaged-astrocyte-v1.1/request-refused.json"
            ))
            .unwrap(),
        );
        let damage = DamagedRead::from_call("astrocyte", &call).unwrap();
        assert_eq!(
            damage.words(),
            "The spending records can't be opened, because their database is damaged. New spending isn't recorded, and spending limits can't be checked."
        );
    }

    #[test]
    fn damaged_read_supplies_fallback_and_escapes_text_from_the_module_and_computer() {
        for message in ["", " \u{202e} ", "Run `ck doctor`."] {
            let damage = DamagedRead::from_refusal("astrocyte", "store_damaged", message).unwrap();
            assert_eq!(damage.words(), "The data of Spending Tracker is damaged.");
        }
        let reason = "Run `ck doctor` if the problem persists.\u{202e}";
        let damage = DamagedRead::from_refusal("astrocyte", "store_damaged", reason)
            .unwrap()
            .on_other_computer(Some("Studio\u{202e}"));
        assert_eq!(
            damage.words(),
            r"On Studio\u{202E}: Run `ck doctor` if the problem persists.\u{202E}"
        );
        assert!(!damage.is_local());
        assert!(DamagedRead::from_refusal("astrocyte", "busy", "Data is damaged.").is_none());
    }

    #[test]
    fn damaged_read_keeps_a_thousand_character_paragraph() {
        let words = "A record. ".repeat(100);
        let words = format!("{}.", words.trim_end_matches(". "));
        let words = format!("X{words}");
        assert_eq!(words.len(), 1000);
        let damage = DamagedRead::from_refusal(
            "astrocyte",
            "store_damaged",
            &format!("{words} Run ck doctor."),
        )
        .unwrap();
        assert_eq!(damage.words(), words);
    }
}
