use serde_json::{Value, json};

use super::{Preview, inventory_reply};
use crate::state::App;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// Logins that went with a removed computer.
    Lost,
    /// A login whose name another computer's login has too, its row open.
    Hidden,
    HiddenClosed,
    /// Both, under long names.
    Long,
}

pub(super) fn show(s: &mut App, look: Look) {
    super::show(s, Preview::Rest);
    let mut list: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/connectors-v2-other-computers-pretag/other-computers.json"
    ))
    .unwrap();
    let mut providers = super::providers();
    providers[0]["id"] = json!("oauth:anthropic");
    let result = &mut list["result"];
    for login in result["lost_logins"].as_array_mut().unwrap() {
        // Use the same computer names as the desktop's fleet scene.
        login["home_computer_name"] = json!("Workshop PC");
    }
    let left_out = match look {
        Look::Lost => Some("hidden_logins"),
        Look::Hidden | Look::HiddenClosed => Some("lost_logins"),
        Look::Long => None,
    };
    if let Some(list) = left_out {
        result.as_object_mut().unwrap().remove(list);
    }
    if look == Look::Long {
        let long = "LongUnbrokenNamesFromAnotherOfficeAcrossTheCompany".repeat(3);
        result["rows"][0]["name"] = json!(format!("Claude {long}"));
        result["hidden_logins"][0]["home_computer_name"] = json!(format!("Mac Studio {long}"));
        result["lost_logins"][0]["home_computer_name"] = json!(format!("Workshop PC {long}"));
        providers[1]["display_name"] = json!(format!("ChatGPT {long}"));
    }
    let mut vault = inventory_reply(list, json!({"providers": providers})).0;
    if matches!(look, Look::Hidden | Look::Long) {
        assert!(vault.open_row("oauth:anthropic"));
    }
    s.panes.sign_ins.vault = vault;
}
