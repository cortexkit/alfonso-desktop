//! The work behind voice input: reading an Alfonso's word list and privacy
//! from Voice & Media, and turning a recording into text with the engine
//! routing picks, on the app's runtime. Answers go to the window through
//! voice input's own inbox ([`crate::voice::Arrivals`]).

use std::sync::Arc;

use alfonso_core::voice::engine::{self, Audio, Engine, Recognizer, Routed};
use alfonso_core::voice::{End, Outcome};
use alfonso_core::wire::conn::{CancelWrite, Conn, Write};
use alfonso_core::wire::voice::{self as wire, Job, LocalCandidate, Pack, Wanted};

use super::Live;
use crate::voice::{Arrival, Arrivals};

/// One recording to turn into text.
pub(crate) struct Run {
    pub(crate) recording: u64,
    pub(crate) wav: Arc<[u8]>,
    /// The box's Alfonso; a room's box names none, and only this
    /// computer's recognizer serves it.
    pub(crate) agent: Option<String>,
    pub(crate) pack: Option<Pack>,
    pub(crate) hints: Vec<speech_hints::Term>,
    pub(crate) bias_remote: bool,
    pub(crate) recognizer: Recognizer,
    pub(crate) cancel: Arc<CancelWrite>,
}

fn hand(arrivals: &Arrivals, arrival: Arrival, live: Option<&Live>) {
    arrivals
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(arrival);
    if let Some(live) = live {
        (live.poll_waker())();
    }
}

/// Starts reading `agent`'s word list and privacy. False without the app's
/// link to the daemon on this computer, which routes the call to Voice &
/// Media.
pub(crate) fn read_pack(
    live: Option<&Live>,
    agent: &str,
    previous: Option<Pack>,
    arrivals: Arrivals,
) -> bool {
    let Some(live) = live else {
        return false;
    };
    let Some(conn) = live.here_conn() else {
        return false;
    };
    let wake = live.poll_waker();
    let agent = agent.to_owned();
    live.runtime.spawn(async move {
        let pack = wire::read_pack(&conn, &agent, previous).await;
        if pack.is_none() {
            alfonso_core::log_line!("voice: Voice & Media's word list couldn't be read");
        }
        arrivals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Arrival::Pack { agent, pack });
        wake();
    });
    true
}

/// Lets Voice & Media get its speech model ready while the person speaks.
/// Nothing waits for it.
pub(crate) fn prepare(live: Option<&Live>) {
    if let Some((live, conn)) = live.and_then(|live| Some((live, live.here_conn()?))) {
        live.runtime
            .spawn(async move { wire::prepare(&conn).await });
    }
}

/// Only a preview: no audio, charge or routing decision. A late reply
/// belongs to the press that requested it, not to the current composer.
pub(crate) fn preview(
    live: Option<&Live>,
    recording: u64,
    audio: Audio,
    bias: bool,
    arrivals: Arrivals,
) {
    let reply = move |result| Arrival::Preview {
        recording,
        audio,
        bias,
        result,
    };
    let Some((live, conn)) = live.and_then(|live| Some((live, live.here_conn()?))) else {
        return hand(&arrivals, reply(wire::Availability::Unknown), live);
    };
    let wake = live.poll_waker();
    live.runtime.spawn(async move {
        let result = wire::preview(&conn, audio, bias).await;
        hand(&arrivals, reply(result), None);
        wake();
    });
}

/// Asks routing for the engine and turns `run`'s recording into text with
/// it. Routing is asked only for a box that names an Alfonso; while it
/// doesn't answer with an engine, this computer's recognizer serves where
/// there is one.
pub(crate) fn transcribe(live: Option<&Live>, run: Run, arrivals: Arrivals) {
    let recording = run.recording;
    let Some(live) = live else {
        let outcome = Outcome::Ended(End::Failed);
        let arrival = Arrival::Transcribed {
            recording,
            outcome,
            routed: None,
        };
        return hand(&arrivals, arrival, None);
    };
    let conn = live.here_conn();
    let wake = live.poll_waker();
    let local = local_candidate(run.recognizer);
    live.runtime.spawn(async move {
        let conn = conn.as_ref();
        let local = local.as_ref();
        let mut routed = pick(conn, &run, local, None).await;
        let mut outcome = hear(conn, &run, routed.clone()).await;
        let failed = match &routed {
            Routed::Remote(first) => first.next_without(&outcome).map(str::to_owned),
            _ => None,
        };
        if let Some(failed) = failed.filter(|_| !run.cancel.cancelled()) {
            alfonso_core::log_line!(
                "voice: {failed} couldn't take the recording; asking for another"
            );
            let next = pick(conn, &run, local, Some(&failed)).await;
            let heard = hear(conn, &run, next.clone()).await;
            // When nothing else could take it either, what happened first is
            // what the person reads.
            if !matches!(heard, Outcome::Ended(End::Failed | End::NoEngine)) {
                (routed, outcome) = (next, heard);
            }
        }
        let asked = engine::asks_routing(run.agent.is_some());
        arrivals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Arrival::Transcribed {
                recording,
                outcome,
                routed: asked.then_some(routed),
            });
        wake();
    });
}

impl Run {
    fn requires_bias(&self) -> bool {
        // The extra hints must not make routing rule out an otherwise usable engine.
        self.pack
            .as_ref()
            .is_some_and(|pack| !pack.terms.is_empty())
    }
}

/// Asks routing for the engine for `run`'s recording, leaving out `without`.
async fn pick(
    conn: Option<&Conn>,
    run: &Run,
    local: Option<&LocalCandidate>,
    without: Option<&str>,
) -> Routed {
    if !engine::asks_routing(run.agent.is_some()) {
        return Routed::NotAsked;
    }
    let Some(conn) = conn else {
        return Routed::Unreachable;
    };
    let wanted = Wanted {
        input_bytes: run.wav.len(),
        length: alfonso_core::voice::recorded_length(&run.wav),
        audio: (run.pack.as_ref()).map_or(Audio::StaysHere, |pack| pack.audio),
        bias: run.requires_bias(),
        local,
        without,
    };
    wire::select(conn, &wanted).await
}

/// Turns `run`'s recording into text with the engine `routed` stands for.
async fn hear(conn: Option<&Conn>, run: &Run, routed: Routed) -> Outcome {
    match engine::choose(routed, run.recognizer) {
        Ok(Engine::Remote(decision)) => {
            let Some(conn) = conn else {
                return Outcome::Ended(End::Failed);
            };
            let write = Write::new(conn.clone(), run.cancel.clone());
            // A fresh id for each submission: Try again is a new job for the
            // same recording.
            let (_, client_job_id) = alfonso_core::wire::attempt();
            let terms = run
                .hints
                .iter()
                .filter_map(|term| serde_json::to_value(term).ok())
                .collect::<Vec<_>>();
            let job = Job {
                agent: run.agent.as_deref(),
                client_job_id: &client_job_id,
                decision: &decision,
                object_id: "",
                bytes: run.wav.len(),
                sha256: "",
                terms: &terms,
                bias_required: run.requires_bias(),
                bias_remote: run.bias_remote,
            };
            wire::transcribe(&write, &run.cancel, &run.wav, job).await
        }
        Ok(Engine::Local) => {
            let words = run
                .hints
                .iter()
                .take(BIAS_PHRASES)
                .map(|term| term.text.clone())
                .collect();
            here(run.wav.clone(), words).await
        }
        Err(end) => Outcome::Ended(end),
    }
}

/// How many phrases of an Alfonso's word list this computer's recognizer
/// takes: Apple's guidance for the contextual strings that favour them.
const BIAS_PHRASES: usize = 100;

/// This computer's recognizer, as routing weighs it: macOS's on-device
/// speech recognition, for the person's language, taking a word list of up
/// to [`BIAS_PHRASES`] phrases.
fn local_candidate(recognizer: Recognizer) -> Option<LocalCandidate> {
    if recognizer != Recognizer::Ready {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        let (_, language) = crate::voice::mac::recognizer()?;
        Some(LocalCandidate {
            provider: "apple",
            model: "mac-transcriber",
            languages: vec![language],
            bias_phrases: Some(BIAS_PHRASES),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Turns `wav` into text on this computer, favouring `words`. The system
/// asks the person once whether the app may use its recognizer.
async fn here(wav: Arc<[u8]>, words: Vec<String>) -> Outcome {
    #[cfg(target_os = "macos")]
    {
        use crate::voice::mac;
        if mac::speech() == mac::Access::Undecided {
            let (send, answer) = tokio::sync::oneshot::channel();
            mac::ask_speech(move |granted| {
                let _ = send.send(granted);
            });
            if !answer.await.unwrap_or(false) {
                return Outcome::Ended(End::SpeechOff);
            }
        }
        if mac::speech() == mac::Access::Refused {
            return Outcome::Ended(End::SpeechOff);
        }
        let (send, outcome) = tokio::sync::oneshot::channel();
        mac::transcribe(&wav, &words, move |outcome| {
            let _ = send.send(outcome);
        });
        outcome.await.unwrap_or(Outcome::Ended(End::Failed))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (wav, words);
        Outcome::Ended(End::NoEngine)
    }
}

#[cfg(test)]
tests_in! { screens:
#[test]
fn new_voice_hints_do_not_require_routing_to_find_a_bias_capable_engine() {
    let mut run = Run {
        recording: 1,
        wav: Arc::from([]),
        agent: Some("example-agent".into()),
        pack: None,
        hints: vec![speech_hints::Term { text: "Fonso".into(), weight: 1.into() }],
        bias_remote: false,
        recognizer: Recognizer::Absent,
        cancel: Arc::new(CancelWrite::default()),
    };
    assert!(!run.requires_bias());
    run.pack = Some(Pack {
        audio: Audio::MayLeave,
        version: None,
        bias_remote: false,
        terms: vec![serde_json::json!({"text":"example-agent","weight":1.0})],
    });
    assert!(run.requires_bias());
}
}
