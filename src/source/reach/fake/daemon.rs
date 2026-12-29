//! The daemon that stands behind a [`Recorder`], for this library's own tests
//! of what goes over the app's real client.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use alfonso_core::wire::conn::{CatalogKind, CatalogOp, PairedError, PairedStream};
use serde_json::{Value, json};
use subc_protocol::{ErrorBody, Flags, Frame, FrameType, Priority};
use subc_transport::{read_frame, write_frame};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::oneshot;
use tokio::task::{JoinHandle, JoinSet};

use super::{Events, Recorder, method};
use crate::source::Live;
use crate::source::settings_reads::shared::offline_transport;

impl Recorder {
    /// Stands in for this computer in `live`. The reads and watches the app
    /// makes here come to this recorder, and so does every call it sends
    /// over this computer's own client, as the details' Save does: the real
    /// client takes those to a private daemon, which asks the recorder and
    /// answers as it does. Nothing outside the test is reached. The daemon
    /// ends when what this returns is dropped.
    pub(crate) fn serve_here(self: &Arc<Self>, live: &Live) -> Daemon {
        live.stand_in_here(self.conn("this-computer"));
        self.serve_all_here(live)
    }

    /// The same, but the reads and watches made here go over that client
    /// too, as they do in the app. Made of reads this computer's own plugins
    /// and abilities no other way.
    pub(crate) fn serve_all_here(self: &Arc<Self>, live: &Live) -> Daemon {
        let (file, accept) = offline_transport::listen(&live.runtime);
        let worker = live.runtime.spawn(serve(accept, Arc::downgrade(self)));
        let consumer = file.connect(&live.runtime);
        assert!(live.consumer.set(consumer).is_ok(), "one client");
        Daemon {
            _file: file,
            worker,
        }
    }
}

/// The private daemon behind [`Recorder::serve_here`].
pub(crate) struct Daemon {
    _file: offline_transport::ConnectionFile,
    worker: JoinHandle<()>,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

/// Answers the client's one connection from `recorder`. Each call is
/// answered on its own, and so is each watch, so one whose reply the test
/// holds back keeps no other waiting.
async fn serve(mut accept: offline_transport::Accept, recorder: Weak<Recorder>) {
    let (mut reader, writer) = tokio::io::split(accept.next().await);
    let writer = Arc::new(tokio::sync::Mutex::new(writer));
    let mut calls = JoinSet::new();
    // Dropping one of these ends the watch it is kept for.
    let mut watches = HashMap::new();
    let mut routes = 0_u16;
    while let Ok(Some(frame)) = read_frame(&mut reader).await {
        let corr = frame.header.corr;
        if frame.header.ty != FrameType::Request {
            if frame.header.ty == FrameType::Cancel {
                watches.remove(&(frame.header.channel, corr));
            }
            continue;
        }
        let body: Value = serde_json::from_slice(&frame.body).unwrap_or_default();
        if body["op"] == "route.open" {
            routes += 1;
            let opened = json!({"op": "route.open", "route_channel": routes, "route_epoch": 1});
            let writer = &mut *writer.lock().await;
            offline_transport::answer(writer, &frame, FrameType::Response, corr, opened).await;
            continue;
        }
        let Some(recorder) = recorder.upgrade() else {
            return;
        };
        let writer = Arc::clone(&writer);
        if frame.header.flags.is_subscription() {
            let opened = recorder.open_watch(&method(&frame.body), body["params"].clone());
            let (open, closed) = oneshot::channel();
            watches.insert((frame.header.channel, corr), open);
            calls.spawn(give_events(writer, frame, opened, closed));
            continue;
        }
        calls.spawn(async move {
            let write = is_change(&method(&frame.body));
            let reply = recorder.request(frame.body.to_vec(), write).await;
            let writer = &mut *writer.lock().await;
            let (kind, body) = match reply {
                Ok(body) => (
                    FrameType::Response,
                    serde_json::from_slice(&body).expect("a pinned reply is JSON"),
                ),
                Err(PairedError::Refused {
                    code,
                    message,
                    detail,
                }) => (FrameType::Error, error_body(code, message, detail)),
                Err(PairedError::Failed(_)) => return end_route(writer, &frame).await,
                Err(other) => panic!("this computer got the call, so it can't answer {other:?}"),
            };
            offline_transport::answer(writer, &frame, kind, corr, body).await;
        });
    }
}

/// Gives the client the events of the watch it asked for with `request`,
/// until they end or `closed` says the client has stopped it. A watch the
/// recorder doesn't open is refused.
async fn give_events(
    writer: Arc<tokio::sync::Mutex<impl AsyncWrite + Unpin>>,
    request: Frame,
    opened: Result<Events, PairedError>,
    mut closed: oneshot::Receiver<()>,
) {
    let end = match opened {
        Ok(mut events) => loop {
            // Only the wait for an event is given up, never a frame half
            // written.
            let event = tokio::select! {
                _ = &mut closed => return,
                event = events.next() => event,
            };
            match event {
                Ok(Some(event)) => {
                    let event = serde_json::from_slice(&event).expect("an event is JSON");
                    let writer = &mut *writer.lock().await;
                    let (kind, corr) = (FrameType::StreamData, request.header.corr);
                    offline_transport::answer(writer, &request, kind, corr, event).await;
                }
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            }
        },
        Err(error) => Err(error),
    };
    let (kind, body) = match end {
        Ok(()) => (FrameType::StreamEnd, json!({})),
        Err(PairedError::Refused {
            code,
            message,
            detail,
        }) => (FrameType::Error, error_body(code, message, detail)),
        Err(other) => {
            let message = format!("the recorder keeps no such watch open: {other:?}");
            (
                FrameType::Error,
                error_body("not_here".into(), message, None),
            )
        }
    };
    let writer = &mut *writer.lock().await;
    offline_transport::answer(writer, &request, kind, request.header.corr, body).await;
}

fn error_body(code: String, message: String, detail: Option<Value>) -> Value {
    serde_json::to_value(ErrorBody {
        code,
        message,
        detail,
    })
    .unwrap()
}

/// Whether `method` changes something, among the operations the details and
/// the pages over them use.
fn is_change(method: &str) -> bool {
    CatalogOp::details_offers().any(|op| op.method == method && op.kind == CatalogKind::Mutate)
}

/// Ends the route `request` came over, with no reply to it: the client knows
/// only that it sent the request, not what became of it.
async fn end_route(stream: &mut (impl AsyncWrite + Unpin), request: &Frame) {
    let goodbye = Frame::build_with_version(
        request.header.ver,
        FrameType::Goodbye,
        Flags::new(false, Priority::Interactive, false),
        request.header.channel,
        request.header.epoch,
        0,
        Vec::new(),
    )
    .unwrap();
    write_frame(stream, &goodbye).await.unwrap();
    stream.flush().await.unwrap();
}
