//! One table that is too wide for its words, wherever the app draws Markdown, for
//! pictures and window tests. Everything in it is made up.

use std::sync::Arc;

use alfonso_core::history::Document;
use serde_json::json;

use crate::chat::levels::Level;
use crate::chat::scenes::give_page;
use crate::state::App;
use crate::views::Component;

const ROWS: [&str; 5] = [
    "Provider,Plan,Price per month,Storage,Traffic,Support,Location,Backups,Contract,Notice,Rating",
    "Northwind,Business,49,500 GB,unlimited,phone,Germany,daily,24 months,3 months,good",
    "Contoso,Professional,79,1000 GB,limited,e-mail,Ireland,weekly,12 months,1 month,good",
    "Fabrikam,Starter,19,100 GB,limited,none,Finland,none,monthly,none,avoid",
    "Tailspin,Enterprise,240,8000 GB,unlimited,phone and e-mail,Netherlands,hourly,36 months,6 months,good",
];
/// So many columns are wider than any of the places below.
pub(crate) const WIDE: usize = 11;

/// The first `columns` of the table as Markdown.
pub(crate) fn table(columns: usize) -> String {
    let line = |row: &str| {
        let cells: Vec<&str> = row.split(',').take(columns).collect();
        format!("| {} |", cells.join(" | "))
    };
    let mut lines = ROWS.map(line).to_vec();
    lines.insert(1, format!("|{}", "---|".repeat(columns)));
    lines.join("\n")
}

/// The words of a message that holds the table.
pub(crate) fn words(columns: usize) -> String {
    format!(
        "Here is the comparison.\n\n{}\n\nThe last column is what I would go by.",
        table(columns)
    )
}

/// The chat of the first Fonso on the rail, alone on the page, whose reply is
/// `reply`.
pub(crate) fn chat(s: &mut App, reply: &str) -> String {
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    s.show_pane_alone(agent.clone(), Component::Chat);
    s.chats.remove(&agent);
    let text = |words: &str| json!([{"type": "text", "text": words}]);
    let page = json!({"activity": "idle", "messages": [
        {"messageId": "m1", "ordinal": 1, "role": "user", "createdAtMs": 1_796_748_000_000_i64,
            "parts": text("Which of these four would you take?")},
        {"messageId": "m2", "ordinal": 2, "role": "assistant", "replyMethod": "text",
            "createdAtMs": 1_796_748_060_000_i64, "parts": text(reply)},
    ]});
    give_page(s, &agent, &page, Level::Conversation);
    agent
}

/// The same chat on the page Focus, beside the other panes.
fn focus(s: &mut App) {
    let agent = chat(s, &words(WIDE));
    s.show_view_keyed("Focus");
    s.show_alone(agent);
}

/// A room whose newest post is `words`.
pub(crate) fn room(s: &mut App, words: &str) {
    use alfonso_core::wire::rooms::Happening;

    crate::room_scenes::room_newest_sample(s);
    let read = s.sample_picked_room_feed().read.as_mut();
    let Some(Ok(read)) = read else {
        return;
    };
    if let Some(last) = read.events.last_mut() {
        last.what = Happening::Post {
            text: words.to_owned(),
            reply_to: None,
            urgent: false,
            verified_words: Vec::new(),
        };
    }
    *s.data.room_rows_version += 1;
}

/// A question that explains itself with `words`.
pub(crate) fn question(s: &mut App, words: &str) {
    crate::panes::ask_dialog::scenes::explained_by(s, words);
}

/// A question whose Fonso was asked back, and answered with `words`.
pub(crate) fn answer(s: &mut App, words: &str) {
    crate::panes::ask_dialog::scenes::answered_by(s, words);
}

/// A document that says `words`.
pub(crate) fn document(s: &mut App, words: &str) {
    let held = Document::Held {
        known: None,
        name: "Comparison.md".into(),
        mime: "text/markdown".into(),
        bytes: Arc::from(words.as_bytes()),
    };
    crate::panes::document::open(s, held, None);
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("table-wide-chat", focus),
    ("table-wide-chat-alone", |s| {
        chat(s, &words(WIDE));
    }),
    ("table-fits-chat", |s| {
        chat(s, &words(3));
    }),
    ("table-wide-chat-narrow", |s| {
        chat(s, &words(WIDE));
        crate::chat::scenes::pane_at(s, 340.);
    }),
    ("table-wide-room", |s| room(s, &words(WIDE))),
    ("table-wide-question", |s| question(s, &words(WIDE))),
    ("table-wide-answer", |s| answer(s, &words(WIDE))),
    ("table-fits-answer", |s| answer(s, &words(3))),
    ("table-wide-document", |s| document(s, &words(WIDE))),
];
