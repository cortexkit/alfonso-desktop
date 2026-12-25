use super::*;
use crate::wire::request;

#[test]
fn attachment_limits_details_match_the_tagged_requests_and_both_catalog_cases() {
    let key = ("broca".into(), "s".into());
    let (_, _, body) = request(
        Op::OccipitalSessionDetails,
        &attachment_details_params(&key),
    );
    // The tagged request, with the message tool asked for beside it.
    let mut expected: Value =
        serde_json::from_str(fixture!("phone-attachments-v2/01-details.request.json")).unwrap();
    expected["params"]["messageTool"] = true.into();
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);
    // Any other runner's chat names its own harness, or Occipital looks
    // for it on Broca and refuses it.
    let other = attachment_details_params(&("opencode2".into(), "s".into()));
    assert_eq!(other["harness"], "opencode2");
    for (body, images, edge) in [
        (fixture!("phone-attachments-v2/01-details.json"), 600, 3000),
        (
            fixture!("phone-attachments-v2/03-details-without-catalog-limits.json"),
            4,
            8000,
        ),
    ] {
        let limits = attachment_details(body.as_bytes()).unwrap().unwrap();
        assert_eq!(
            limits,
            AttachmentLimits {
                max_images: images,
                max_files: 4,
                image_bytes: Some(5_242_880),
                image_long_edge_px: Some(edge),
                files_bytes: None,
            }
        );
    }
    assert_eq!(
        attachment_details(br#"{"result":{"model":null}}"#).unwrap(),
        None
    );
    assert!(
        attachment_details(br#"{"result":{"attachments":{"maxImages":600}}}"#).is_err(),
        "a present answer must state both counts"
    );
}

#[test]
fn attachment_limits_read_on_open_and_model_change_and_keep_last_good_answer() {
    let key = ("thalamus-harness".into(), "s".into());
    let model = Some(super::super::catalog::key(
        "anthropic",
        "claude-opus-5-5:high",
    ));
    let mut cache = AttachmentDetails::default();
    assert!(cache.due(&key, &model));
    let first = cache.begin(&key, model.clone());
    assert!(
        !cache.due(&key, &model),
        "pages and notices must not repeat the read"
    );
    assert_eq!(cache.of(&key), None);
    cache.apply(&key, &first, Err("offline".into()));
    assert_eq!(cache.of(&key), None);
    let good =
        attachment_details(fixture!("phone-attachments-v2/01-details.json").as_bytes()).unwrap();
    let details = |attachments| ChatDetails {
        attachments,
        message_tool: None,
        fallback: None,
    };
    cache.apply(&key, &first, Ok(details(good)));
    assert_eq!(cache.of(&key), good);
    let next_model = Some(super::super::catalog::key(
        "anyapi",
        "anthropic/claude-opus-4-6",
    ));
    assert!(cache.due(&key, &next_model));
    let next = cache.begin(&key, next_model.clone());
    cache.apply(&key, &next, Err("offline again".into()));
    assert_eq!(
        cache.of(&key),
        good,
        "a later failure must keep the good answer"
    );
    let fallback = attachment_details(
        fixture!("phone-attachments-v2/03-details-without-catalog-limits.json").as_bytes(),
    )
    .unwrap();
    cache.apply(&key, &next, Ok(details(fallback)));
    cache.apply(&key, &first, Ok(details(good)));
    assert_eq!(
        cache.of(&key),
        fallback,
        "the old model's late answer must be ignored"
    );
    assert!(!cache.due(&key, &next_model));
    cache.released(&key);
    assert!(cache.due(&key, &next_model), "reopening reads again");
    let reopened = cache.begin(&key, next_model);
    cache.apply(&key, &reopened, Ok(details(None)));
    assert_eq!(cache.of(&key), None, "an older server uses the defaults");
}
