use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/artifact-module-maker-v1/",
            $name
        ))
    };
}

fn served(sample: &str) -> Vec<u8> {
    let record: Value = serde_json::from_str(sample).unwrap();
    serde_json::to_vec(&record["reply"]).unwrap()
}

#[test]
fn module_made_artifact_list_reads_an_image() {
    let (page, unreadable) = decode_artifact_list(&served(sample!("list.json"))).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    let [record] = page.records.as_slice() else {
        panic!("expected one listed artifact, got {:?}", page.records);
    };
    let row = artifact_row(record.clone());
    assert_eq!(row.kind, Kind::Image);
    assert_eq!(row.at, 1_765_400_000_000);
    assert_eq!(record.byte_count, Some(69));
    assert_eq!(record.made_by.as_deref(), Some("colliculus"));
}

#[tokio::test]
async fn module_made_artifact_get_reads_both_images() {
    for (name, sample, written, title, size, dimension) in [
        (
            "get-inline.json",
            sample!("get-inline.json"),
            sample!("create-inline.json"),
            "pixel.png",
            69,
            1,
        ),
        (
            "get-stream.json",
            sample!("get-stream.json"),
            sample!("append.json"),
            "tiles.png",
            117,
            4,
        ),
    ] {
        let described: Described =
            crate::wire::decode(&served(sample)).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(described.title, title, "{name}");
        assert_eq!(described.mime, "image/png", "{name}");
        assert_eq!(described.byte_count, Some(size), "{name}");
        assert_eq!(
            kind_for(&described.kind, &described.mime, &described.title),
            Kind::Image,
            "{name}"
        );
        assert_eq!(described.made_by.as_deref(), Some("colliculus"), "{name}");

        // The captures give the content in the write requests, not in stat
        // or range replies. Replay those bytes with the metadata from get.
        let get: Value = serde_json::from_slice(&served(sample)).unwrap();
        let get = &get["result"];
        let artifact_id = get["artifact_id"].as_str().unwrap();
        let request: Value = serde_json::from_str(written).unwrap();
        let bytes = STANDARD
            .decode(request["request"]["params"]["bytes_b64"].as_str().unwrap())
            .unwrap();
        let address = Address::Artifact(artifact_id.into());
        let read = read_content_with(&address, |op, params| {
            assert_eq!(params["artifactId"], artifact_id);
            let reply = match op {
                Op::CoreArtifactStat => serde_json::json!({"result": {
                    "artifactId": artifact_id, "size": get["byte_count"],
                    "sealed": get["sealed"], "mime": get["mime"]
                }})
                .to_string()
                .into_bytes(),
                Op::CoreArtifactRange => bytes.clone(),
                _ => panic!("{name}: unexpected reader operation {op:?}"),
            };
            std::future::ready(Ok(reply))
        })
        .await
        .unwrap_or_else(|error| panic!("{name}: {error}"));
        let Content::Bytes {
            mime,
            bytes,
            sealed,
            ..
        } = read.into_content()
        else {
            panic!("{name}: the reader did not return the image bytes");
        };
        assert_eq!(mime, "image/png", "{name}");
        assert!(sealed, "{name}");
        assert_eq!(bytes.len() as u64, size, "{name}");
        let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(
            (image.width(), image.height()),
            (dimension, dimension),
            "{name}"
        );
    }
}
