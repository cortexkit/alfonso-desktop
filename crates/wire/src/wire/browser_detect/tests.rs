use super::*;

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../../fixtures/cerebellum-browser-detect-v1/",
            $name
        ))
        .as_slice()
    };
}

#[test]
fn every_sample_decodes_to_its_status() {
    let cases = [
        (sample!("detected.json"), Status::Detected),
        (sample!("not_installed.json"), Status::NotInstalled),
        (sample!("off.json"), Status::Off),
        (sample!("unsupported.json"), Status::Unsupported),
        (sample!("unverified.json"), Status::Unverified),
    ];
    for (bytes, status) in cases {
        let detection = decode_detection(bytes).unwrap();
        assert_eq!(
            detection.status,
            status,
            "{}",
            String::from_utf8_lossy(bytes)
        );
        let product = (status == Status::Detected).then(|| "Google Chrome".to_owned());
        assert_eq!(detection.product, product);
    }
}

#[test]
fn the_request_is_the_pinned_one() {
    let (target, _, body) = detect();
    assert_eq!(body, sample!("request.json"));
    assert_eq!(
        target,
        subc_protocol::RouteTarget::ManagementSurface {
            module_id: MODULE_ID.into()
        }
    );
}

#[test]
fn a_missing_or_newer_status_reads_as_unknown() {
    for body in [
        br#"{"result":{}}"#.as_slice(),
        br#"{"result":{"status":"detecting"}}"#,
    ] {
        assert_eq!(decode_detection(body).unwrap().status, Status::Unknown);
    }
}

#[test]
fn a_bare_reply_is_not_the_live_shape() {
    // The management surface always wraps the answer; a body without the
    // wrapper isn't one this module sent.
    assert!(decode_detection(br#"{"status":"detected"}"#).is_err());
}
