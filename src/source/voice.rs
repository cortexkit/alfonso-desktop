//! The work behind voice input: reading an Alfonso's word list and privacy
//! from Voice & Media, and turning a recording into text with the engine
//! routing picks, on the app's runtime. Answers go to the window through
//! voice input's own inbox ([`crate::voice::Arrivals`]).

use std::sync::Arc;
use std::time::Duration;

use alfonso_core::voice::engine::{self, Audio, Engine, Recognizer, Routed};
use alfonso_core::voice::{End, Outcome};
use alfonso_core::wire::conn::{CancelWrite, Write};
use alfonso_core::wire::voice::{self as wire, Job, LocalCandidate, Pack, Wanted};

use super::Live;
use crate::voice::{Arrival, Arrivals};

/// One recording to turn into text.
pub(crate) struct Run {
    pub(crate) recording: u64,
    pub(crate) wav: Arc<[u8]>,
    pub(crate) length: Duration,
    /// The box's Alfonso; a room's box names none, and only this
    /// computer's recognizer serves it.
    pub(crate) agent: Option<String>,
    pub(crate) pack: Option<Pack>,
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
pub(crate) fn read_pack(live: Option<&Live>, agent: &str, arrivals: Arrivals) -> bool {
    let Some(live) = live else {
        return false;
    };
    let Some(conn) = live.here_conn() else {
        return false;
    };
    let wake = live.poll_waker();
    let agent = agent.to_owned();
    live.runtime.spawn(async move {
        let pack = match wire::read_pack(&conn, &agent).await {
            Ok(pack) => Some(pack),
            Err(error) => {
                alfonso_core::log_line!("voice: {error}");
                None
            }
        };
        arrivals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Arrival::Pack { agent, pack });
        wake();
    });
    true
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
        let terms = run
            .pack
            .as_ref()
            .map(|pack| pack.terms.clone())
            .unwrap_or_default();
        let audio = run
            .pack
            .as_ref()
            .map_or(Audio::StaysHere, |pack| pack.audio);
        let asks = engine::asks_routing(run.agent.is_some());
        let routed = match (&conn, asks) {
            (_, false) => Routed::NotAsked,
            (None, true) => Routed::Unreachable,
            (Some(conn), true) => {
                let wanted = Wanted {
                    input_bytes: run.wav.len(),
                    length: run.length,
                    audio,
                    bias: !terms.is_empty(),
                    local: local.as_ref(),
                };
                wire::select(conn, &wanted).await
            }
        };
        let outcome = match engine::choose(routed.clone(), run.recognizer) {
            Ok(Engine::Remote(decision)) => match conn {
                Some(conn) => {
                    let write = Write::new(conn, run.cancel.clone());
                    // A fresh id for each submission: Try again is a new
                    // job for the same recording.
                    let (_, client_job_id) = alfonso_core::wire::attempt();
                    let job = Job {
                        agent: run.agent.as_deref(),
                        client_job_id: &client_job_id,
                        decision: &decision,
                        object_id: "",
                        bytes: run.wav.len(),
                        sha256: "",
                        terms: &terms,
                    };
                    wire::transcribe(&write, &run.cancel, &run.wav, job).await
                }
                None => Outcome::Ended(End::Failed),
            },
            Ok(Engine::Local) => {
                let mut words = run.pack.as_ref().map(Pack::words).unwrap_or_default();
                words.truncate(BIAS_PHRASES);
                here(run.wav.clone(), words).await
            }
            Err(end) => Outcome::Ended(end),
        };
        arrivals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Arrival::Transcribed {
                recording,
                outcome,
                routed: asks.then_some(routed),
            });
        wake();
    });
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
