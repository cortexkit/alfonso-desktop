use serde_json::Value;

use super::*;

fn vector(text: &str) -> (Value, Result<Vec<u8>, CallError>) {
    let vector: Value = serde_json::from_str(text).unwrap();
    let reply = vector["reply"].as_str().unwrap();
    let body: Value = serde_json::from_str(reply).unwrap();
    let result = match body.get("error") {
        Some(error) => Err(CallError::Module(subc_protocol::ErrorBody::new(
            error["code"].as_str().unwrap(),
            "The test replaces the message so only the refusal code can identify the outcome.",
        ))),
        None => Ok(reply.as_bytes().to_vec()),
    };
    (vector["request"].clone(), result)
}

#[test]
fn folder_view_decodes_the_order_sizes_and_total_from_each_served_listing() {
    let (sent, reply) = vector(fixture!("operator-dir-list-v1/list-normal.json"));
    assert_eq!(sent["method"], Op::CoreDirList.name());
    assert_eq!(Op::CoreDirList.module(), Op::CoreFileRead.module());
    assert_eq!(Op::CoreDirList.reach(), Op::CoreFileRead.reach());
    assert_eq!(Op::CoreDirList.far_module(), Op::CoreFileRead.far_module());
    let listing = decode(reply).unwrap();
    assert_eq!(listing.path, "$FIXTURE_ROOT/field-notes");
    assert_eq!((listing.total, listing.truncated), (4, false));
    assert_eq!(
        listing
            .entries
            .iter()
            .map(|entry| (
                entry.name.as_str(),
                &entry.kind,
                entry.size,
                entry.modified_ms
            ))
            .collect::<Vec<_>>(),
        [
            ("archive", &Kind::Folder, None, 1700000000123),
            ("Drafts", &Kind::Folder, None, 1700000000123),
            ("alpha.txt", &Kind::File, Some(3), 1700000000123),
            ("Zebra.txt", &Kind::File, Some(5), 1700000000123),
        ]
    );
    let (_, reply) = vector(fixture!("operator-dir-list-v1/list-truncated.json"));
    let limited = decode(reply).unwrap();
    assert_eq!((limited.total, limited.truncated), (4, true));
    assert_eq!(limited.entries, listing.entries[..1]);
}

#[test]
fn folder_view_decodes_every_served_refusal_using_only_the_code() {
    for (fixture, expected) in [
        (
            fixture!("operator-dir-list-v1/refusal-file-missing.json"),
            Failure::Missing,
        ),
        (
            fixture!("operator-dir-list-v1/refusal-missing-under-file.json"),
            Failure::Missing,
        ),
        (
            fixture!("operator-dir-list-v1/refusal-not-a-folder.json"),
            Failure::NotAFolder,
        ),
        (
            fixture!("operator-dir-list-v1/refusal-path-denied.json"),
            Failure::Denied,
        ),
        (
            fixture!("operator-dir-list-v1/refusal-path-not-absolute.json"),
            Failure::NotAbsolute,
        ),
        (
            fixture!("operator-dir-list-v1/refusal-caller-not-phone.json"),
            Failure::CallerNotPhone,
        ),
        (
            fixture!("operator-dir-list-v1/refusal-invalid-limit.json"),
            Failure::InvalidParams,
        ),
        (
            fixture!("operator-dir-list-v1/refusal-unknown-field.json"),
            Failure::InvalidParams,
        ),
    ] {
        assert_eq!(decode(vector(fixture).1), Err(expected));
    }
}
