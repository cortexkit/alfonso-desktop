use super::*;
use crate::source::quick_sessions::recorders::Kind;

#[tokio::test]
async fn paired_recorder_serves_management_and_both_chat_recordings() {
    for runner in ["model-runner", "opencode2"] {
        let recorder = Recorder::new();
        let conn = recorder.conn("replay");
        let write = Write::new(conn.clone(), Arc::default());
        let open = recorder
            .script
            .queue_open("open-folder", A, "Recorder", "qs_folder");
        let delete = recorder
            .script
            .queue_reply(Archive::QuickSessions, "delete");
        let save = recorder
            .script
            .queue_reply(Archive::Personas, "set-accepted");
        let mut captured = Vec::new();
        for (request, op) in [
            (open, Op::CoreSessionOpen),
            (delete, Op::CoreSessionDelete),
            (save, Op::CoreSessionSetPersonas),
        ] {
            let bytes = write
                .call(op, &request["params"], call_options())
                .await
                .unwrap();
            let reply: Value = serde_json::from_slice(&bytes).unwrap();
            assert!(reply["result"].is_object());
            if op == Op::CoreSessionOpen {
                assert_eq!(reply["result"]["session"]["computer"]["id"], A);
                assert_eq!(
                    reply["result"]["session"]["folder"],
                    request["params"]["folder"]
                );
            }
            captured.push((request, Kind::Change(None)));
        }

        for (archive, sample, op, read) in [
            (
                Archive::ChatV1,
                "01-page",
                Op::OccipitalTranscriptPage,
                true,
            ),
            (
                Archive::ChatV1,
                "02-details",
                Op::OccipitalSessionDetails,
                true,
            ),
            (Archive::ChatV1, "03-send", Op::OccipitalSendMessage, false),
            (Archive::ChatV1, "04-stop", Op::OccipitalStop, false),
            (
                Archive::ChatV2,
                "04-claim",
                Op::OccipitalTranscriptPage,
                true,
            ),
            (
                Archive::ChatV2,
                "06-upload-begin",
                Op::OccipitalUploadBegin,
                false,
            ),
            (
                Archive::ChatV2,
                "07-upload-chunk",
                Op::OccipitalUploadChunk,
                false,
            ),
            (
                Archive::ChatV2,
                "08-upload-finish",
                Op::OccipitalUploadFinish,
                false,
            ),
            (
                Archive::ChatV2,
                "09-send-picture",
                Op::OccipitalSendMessage,
                false,
            ),
        ] {
            let request = recorder
                .script
                .queue_reply(archive, &format!("{runner}-{sample}"));
            let params = &request["params"];
            let (response, kind) = if read {
                (conn.call(op, params, call_options()).await, Kind::Call)
            } else if op == Op::OccipitalUploadChunk {
                // The recording keeps the header, not the chunk's bytes.
                let payload = vec![71, 72, 73];
                (
                    write
                        .framed(op, params, payload.clone(), call_options())
                        .await,
                    Kind::Change(Some(payload)),
                )
            } else {
                (
                    write.call(op, params, call_options()).await,
                    Kind::Change(None),
                )
            };
            let reply: Value = serde_json::from_slice(&response.unwrap()).unwrap();
            if op == Op::OccipitalSessionDetails {
                assert_eq!(reply["result"]["sender"]["interrupt"], true);
            }
            captured.push((request, kind));
        }

        let refused = recorder
            .script
            .queue_reply(Archive::ChatV1, &format!("{runner}-05-send-not-granted"));
        let result = recorder
            .change(
                "occipital",
                alfonso_core::wire::ChangeOrder::InTurn,
                serde_json::to_vec(&refused).unwrap(),
                None,
                Duration::from_secs(2),
                &Default::default(),
            )
            .await;
        assert!(
            matches!(result, Err(alfonso_core::wire::conn::PairedError::Refused { code, .. }) if code == "enqueue_not_authorized")
        );
        captured.push((refused, Kind::Change(None)));

        for (sample, op) in [
            ("03-watch-transcript", Op::OccipitalTranscriptWatch),
            ("05-watch-display", Op::OccipitalDisplayWatch),
        ] {
            let samples = [
                format!("{runner}-{sample}-00"),
                format!("{runner}-{sample}-01"),
            ];
            let request = recorder
                .script
                .queue_watch(Archive::ChatV2, &samples.each_ref().map(String::as_str));
            let mut watch = conn
                .watch(op, &request["params"], Default::default())
                .await
                .unwrap();
            for _ in 0..2 {
                let next = tokio::time::timeout(Duration::from_secs(2), watch.next())
                    .await
                    .unwrap();
                assert!(next.is_some());
            }
            captured.push((request, Kind::Watch));
        }
        let actual: Vec<_> = recorder
            .take_captured()
            .into_iter()
            .map(|got| {
                assert!(matches!(got.module, "prefrontal" | "occipital"));
                (got.body, got.kind)
            })
            .collect();
        let expected: Vec<_> = captured
            .into_iter()
            .map(|(request, kind)| (serde_json::to_vec(&request).unwrap(), kind))
            .collect();
        assert_eq!(
            actual, expected,
            "captured headers and payloads for {runner}"
        );
    }
}
