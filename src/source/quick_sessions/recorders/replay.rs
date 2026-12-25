//! Explicitly queued wire replies, shared by the socket and paired stand-ins.
//! Leaving a method unscripted cannot return a reply from any other test.

use std::collections::{BTreeMap, VecDeque};

use serde_json::Value;

use super::{PairedError, asked, recording, rehome_row};

#[derive(Clone, Copy)]
pub(crate) enum Archive {
    QuickSessions,
    Personas,
    ChatV1,
    ChatV2,
    /// A send the runner proved never reached the agent's host.
    NotDelivered,
    /// What Magic Context answers a session's readers.
    MagicContext,
}

impl Archive {
    fn sample(self, stem: &str) -> (Value, Reply) {
        assert!(stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        let archive = match self {
            Self::QuickSessions => "quick-sessions-v1.3",
            Self::Personas => "session-personas-v1",
            Self::ChatV1 => "phone-reader-quick-session-v1",
            Self::ChatV2 => "phone-reader-quick-session-v2",
            Self::NotDelivered => "phone-reader-send-not-delivered-v1",
            Self::MagicContext => "mc-app-read-samples-v41",
        };
        let frame = recording(archive, &format!("{stem}.json"));
        match self {
            Self::QuickSessions | Self::Personas => {
                assert!(frame["request"].is_object() && frame["reply"].is_object());
                (
                    frame["request"].clone(),
                    Reply {
                        body: frame["reply"].clone(),
                        error: frame["frame"] == "error",
                    },
                )
            }
            Self::MagicContext => {
                let refusal = frame["response"].get("error");
                let reply = Reply {
                    error: refusal.is_some(),
                    body: refusal.unwrap_or(&frame["response"]).clone(),
                };
                (frame["request"].clone(), reply)
            }
            Self::ChatV1 | Self::ChatV2 | Self::NotDelivered => {
                let request = recording(archive, &format!("{stem}.request.json"));
                (
                    request,
                    Reply {
                        error: frame["code"].is_string(),
                        body: frame,
                    },
                )
            }
        }
    }
}

pub(super) struct Reply {
    pub(super) body: Value,
    pub(super) error: bool,
}

impl Reply {
    pub(super) fn success(body: Value) -> Self {
        Self { body, error: false }
    }

    pub(super) fn paired(self) -> Result<Vec<u8>, PairedError> {
        if self.error {
            return Err(PairedError::Refused {
                code: self.body["code"].as_str().unwrap().to_owned(),
                message: self.body["message"].as_str().unwrap().to_owned(),
                detail: self.body.get("detail").cloned(),
            });
        }
        Ok(serde_json::to_vec(&self.body).unwrap())
    }
}

/// Makes an answer of a request's params.
type Answer = Box<dyn Fn(&Value) -> Value + Send>;

#[derive(Default)]
pub(super) struct Replay {
    replies: BTreeMap<String, VecDeque<Reply>>,
    /// What answers a request once nothing is queued for it.
    served: BTreeMap<String, Answer>,
    watches: BTreeMap<String, VecDeque<Vec<Value>>>,
}

impl Replay {
    pub(super) fn queue_reply(&mut self, archive: Archive, sample: &str) -> Value {
        let (request, reply) = archive.sample(sample);
        self.push(&request, reply);
        request
    }

    pub(super) fn queue_open(&mut self, sample: &str, owner: &str, name: &str, id: &str) -> Value {
        let (request, mut reply) = Archive::QuickSessions.sample(sample);
        assert_eq!(method(&request), "session.open");
        assert!(!reply.error);
        rehome_row(&mut reply.body["result"]["session"], owner, name, id);
        self.push(&request, reply);
        request
    }

    /// Queues the recorded reply `sample` with `change` made to it: an
    /// answer this app must not take, made from a recorded one, for a test
    /// of what the app then does. Returns the recorded request.
    pub(super) fn queue_altered(
        &mut self,
        archive: Archive,
        sample: &str,
        change: impl FnOnce(&mut Value),
    ) -> Value {
        let (request, mut reply) = archive.sample(sample);
        change(&mut reply.body);
        self.push(&request, reply);
        request
    }

    pub(super) fn queue_refusal(&mut self, method: &str, code: &str) {
        self.replies
            .entry(method.to_owned())
            .or_default()
            .push_back(Reply {
                body: serde_json::json!({"code": code, "message": "refused in a test"}),
                error: true,
            });
    }

    pub(super) fn queue_refused(&mut self, name: &str, body: Value) {
        self.replies
            .entry(name.to_owned())
            .or_default()
            .push_back(Reply { body, error: true });
    }

    pub(super) fn serve(&mut self, name: &str, answer: Answer) {
        self.served.insert(name.to_owned(), answer);
    }

    fn push(&mut self, request: &Value, reply: Reply) {
        self.replies
            .entry(asked(method(request), &request["params"]))
            .or_default()
            .push_back(reply);
    }

    pub(super) fn queue_watch(&mut self, archive: Archive, samples: &[&str]) -> Value {
        let mut frames = samples.iter().map(|sample| archive.sample(sample));
        let (request, opening) = frames.next().expect("a recorded opening frame");
        assert!(!opening.error);
        let stream = std::iter::once(opening.body).chain(frames.map(|(next, frame)| {
            assert_eq!(
                next, request,
                "frames in one subscription share their request"
            );
            assert!(!frame.error);
            frame.body
        }));
        self.watches
            .entry(method(&request).to_owned())
            .or_default()
            .push_back(stream.collect());
        request
    }

    /// Queues `body` as the next answer to `method`, and `frames` as the next
    /// subscription to `watch`: sample content made up for a picture, never a
    /// recording's.
    pub(super) fn queue_made(&mut self, method: &str, body: Value) {
        self.replies
            .entry(method.to_owned())
            .or_default()
            .push_back(Reply::success(body));
    }

    pub(super) fn queue_made_watch(&mut self, watch: &str, frames: Vec<Value>) {
        self.watches
            .entry(watch.to_owned())
            .or_default()
            .push_back(frames);
    }

    pub(super) fn response(&mut self, method: &str, params: &Value) -> Option<Reply> {
        let name = asked(method, params);
        let queued = self.replies.get_mut(&name).and_then(VecDeque::pop_front);
        queued.or_else(|| Some(Reply::success((self.served.get(&name)?)(params))))
    }

    pub(super) fn watched(&mut self, method: &str) -> Option<Vec<Value>> {
        self.watches.get_mut(method)?.pop_front()
    }
}

fn method(request: &Value) -> &str {
    request["method"].as_str().expect("a recorded method")
}
