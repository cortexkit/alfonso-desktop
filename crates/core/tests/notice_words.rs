use alfonso_core::{
    notify::notice_words,
    wire::user_notices::{page, watched_page},
};
use serde_json::{Value, json};

#[test]
fn the_list_and_watch_keep_all_notice_text_with_or_without_phrases() {
    let records: Vec<Value> =
        serde_json::from_str(include_str!("../../../fixtures/notice-words-v1.1/app.json")).unwrap();
    let rows: Vec<_> = records.iter().map(|one| one["row"].clone()).collect();
    assert_eq!(rows.len(), 52);
    assert_eq!(
        rows.iter().filter(|row| row["words"].is_object()).count(),
        51
    );
    let reply = json!({"notices":rows});
    let list = page(&serde_json::to_vec(&json!({"result":reply})).unwrap()).unwrap();
    let watch = watched_page(&json!({"changed":[{"row":reply}]})).unwrap();
    assert_eq!(list, watch);
    assert_eq!(list.notices.len(), rows.len());
    let mut legacy = rows.clone();
    for row in &mut legacy {
        row.as_object_mut().unwrap().remove("words");
    }
    let older = page(&serde_json::to_vec(&json!({"result":{"notices":legacy}})).unwrap()).unwrap();
    assert_eq!(list, older);
    for (row, n) in rows.iter().zip(&list.notices) {
        assert_eq!(n.id, row["id"].as_u64().unwrap());
        assert_eq!(n.title, row["title"].as_str().unwrap());
        assert_eq!(n.body.as_deref(), row["body"].as_str());
        let (heading, text) = notice_words(n);
        assert!(!heading.is_empty());
        assert_eq!(text.is_empty(), n.body.is_none());
    }
    // Desktop follows notice.watch. Only compare the text of the opened phone
    // payloads here, without pretending that Desktop handles phone pushes.
    let pushes: Vec<Value> = serde_json::from_str(include_str!(
        "../../../fixtures/notice-words-v1.1/push.json"
    ))
    .unwrap();
    assert_eq!(pushes.len(), 2);
    for (i, p) in pushes.iter().enumerate() {
        let opened = &p["plaintext"];
        assert_eq!(opened["kind"], "notice");
        assert_eq!(opened["words"].is_object(), i == 0);
        let mut row = records
            .iter()
            .find(|r| r["case"] == "records-set-back")
            .unwrap()["row"]
            .clone();
        assert_eq!(row["title"], opened["title"]);
        if i == 0 {
            assert_eq!(row["body"], opened["body"]);
        }
        for field in ["body", "words"] {
            row.as_object_mut().unwrap().remove(field);
            if let Some(value) = opened.get(field) {
                row[field] = value.clone();
            }
        }
        let body = serde_json::to_vec(&json!({"result":{"notices":[row]}})).unwrap();
        let parsed = page(&body).unwrap();
        let n = &parsed.notices[0];
        assert_eq!(n.body.as_deref().unwrap(), opened["body"].as_str().unwrap());
        let (_, preview) = notice_words(n);
        assert!(!preview.is_empty());
        assert!(
            n.body
                .as_deref()
                .unwrap()
                .starts_with(preview.trim_end_matches('…'))
        );
    }
}
