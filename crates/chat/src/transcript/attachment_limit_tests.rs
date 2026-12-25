use super::*;

#[test]
fn attachments_read_the_tagged_combined_file_budget_only_when_served() {
    for (body, images, files_bytes) in [
        (
            fixture_bytes!("phone-attachments-v3/01-details-with-budget.json").as_slice(),
            4,
            Some(50_000_000),
        ),
        (
            fixture_bytes!("phone-attachments-v3/03-details-without-budget.json").as_slice(),
            600,
            None,
        ),
    ] {
        let limits = attachment_details(body).unwrap().unwrap();
        assert_eq!(limits.max_images, images);
        assert_eq!(limits.max_files, 4);
        assert_eq!(limits.files_bytes, files_bytes);
    }
}

#[test]
fn forgetting_attachment_details_drops_the_answer_and_request() {
    let [key, other] = ["s", "other"].map(|id| ("broca".into(), id.into()));
    let mut cache = AttachmentDetails::default();
    let answer = || {
        let mut answer =
            chat_details(fixture_bytes!("phone-attachments-v2/01-details.json")).unwrap();
        answer.message_tool = Some("say".into());
        answer
    };
    let good = answer().attachments;
    assert!(good.is_some());
    let old = cache.begin(&key, None);
    let other_request = cache.begin(&other, None);
    cache.apply(&key, &old, Ok(answer()));
    cache.apply(&other, &other_request, Ok(answer()));
    cache.forget(&key);

    assert!(cache.due(&key, &None));
    assert_eq!(cache.of(&key), None);
    assert!(!cache.says(&key));
    let fresh = cache.begin(&key, None);
    assert_ne!(fresh.generation, old.generation);
    cache.apply(&key, &old, Ok(answer()));
    assert_eq!(
        cache.of(&key),
        None,
        "a late answer must not refill the cache"
    );
    assert_eq!(cache.of(&other), good);
    assert!(cache.says(&other));
    assert!(!cache.due(&other, &None));
    assert_eq!(
        cache.by_session[&other].request.as_ref(),
        Some(&other_request)
    );
}
