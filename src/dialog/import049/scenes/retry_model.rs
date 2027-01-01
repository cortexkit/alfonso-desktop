use alfonso_core::panes::import049::{Stage, setup::Listing};
use alfonso_core::wire::start_status::ImportRow;
use rune::Tx;
use serde_json::{Value, json};

use crate::dialog::{agent_scenes::billed_choices, choose_model};
use crate::state::App;

pub(crate) const IMPORT: &str = "import-04040404040404040404040404040404";
pub(crate) const ROW: &str = "row-02020202020202020202020202020202";

pub(crate) fn recorded() -> Value {
    let book: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/import-run-app-v1/status-model-not-usable.json"
    ))
    .expect("the stopped import sample");
    book["replies"][0]["import"].clone()
}

pub(crate) fn chat_status(words: &str) -> Value {
    let run = recorded();
    let stopped = &run["rows"][1]["stopped"];
    json!({
        "state": "failed", "code": stopped["code"], "retrying": false, "text": words,
        "causes": stopped["causes"],
        "import": {"importId": IMPORT, "rowId": ROW}
    })
}

const REASON: &str = "Pi can’t use GPT-5.4 mini with effort None.";

pub(super) fn row(s: &mut App) {
    let mut run = recorded();
    run["rows"][0]["brought"] = json!({"memories":0,"notes":0});
    let row = &mut run["rows"][1];
    row["name"] = json!("Reedbed");
    row["stopped"]["detail"]["model"] =
        json!({"provider":"openai-platform","model":"gpt-5.4-mini","variant":"none"});
    let chat = serde_json::from_value(row["chat"].clone()).expect("the sample chat");
    super::open(s, Stage::Import, Some(run));
    s.data.import049.memories_alone = true;
    let window = s.windows.first_id();
    if let Some(sheet) = super::opened_mut(s, window) {
        sheet.projects.insert("pj-ada".into(), "reedbed".into());
        if let Some(avatar) = super::super::art::random(Some(37)) {
            sheet.avatars.insert(chat, avatar);
            let wanted = super::super::wanted_art(sheet);
            sheet.art.draw_now(wanted, 2.);
        }
    }
    let mut list = billed_choices(&[
        ("openai-platform", "gpt-5.4-mini", "per_token"),
        ("openai-platform", "gpt-6-luna", "per_token"),
        ("openai-platform", "gpt-6.1-terra", "per_token"),
        ("openai-platform", "gpt-6.2-sol", "per_token"),
        ("openai-platform", "gpt-6.3-astra", "per_token"),
    ]);
    for model in &mut list.models {
        model.variants = ["none", "low", "medium", "high", "xhigh"]
            .map(str::to_owned)
            .into();
    }
    s.data
        .import049
        .models
        .insert("pi".into(), Listing::read(list, false));
}

pub(super) fn picker(s: &mut App) {
    row(s);
    choose_model::open(
        s,
        choose_model::Of::ImportRetry(ImportRow {
            import_id: IMPORT.into(),
            row_id: ROW.into(),
        }),
        super::super::retry_model::key(ROW),
        &mut Tx::default(),
    );
}

pub(super) fn chat(s: &mut App) {
    let Some(id) = crate::start_scenes::prepare(s, "Reedbed") else {
        return;
    };
    let mut row =
        serde_json::from_str::<Value>(crate::start_scenes::FLEET).unwrap()["agents"][0].clone();
    row["agentId"] = json!(id);
    row["status"] = chat_status(REASON);
    s.data
        .residences
        .rows
        .insert(id.clone(), serde_json::from_value(row).unwrap());
    s.model.asks.retain(|ask| ask.agent != id);
}
