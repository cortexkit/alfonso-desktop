//! Voice input in the message boxes: the microphone beside Send, the strip
//! that stands in the box's field while a voice message records and turns
//! into text, and where the text goes. The rules (bounds, words, keys,
//! engine choice) are `alfonso_core::voice`; this holds each box's
//! recording, the microphone, and the presses and keys.
//!
//! One microphone records at a time. A recording belongs to one message
//! box, wherever that box shows; its text goes in at the caret of the
//! window it was recorded in, and is never sent by itself.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use alfonso_core::gate::Operation;
use alfonso_core::voice::engine::{self, Audio, Offer, Recognizer, Routed};
use alfonso_core::voice::{self, Done, End, Outcome, Phase, Session};
use alfonso_core::wire::conn::CancelWrite;
use alfonso_core::wire::voice::{Availability, Pack};
use rune::{Key, KeyEvent, Tx};

use crate::shown::{Shown, ShownBy};
use crate::state::App;
use crate::state::window::WindowId;

mod hints;
#[cfg(target_os = "macos")]
pub(crate) mod mac;
pub(crate) mod record;
pub(crate) mod scenes;
mod strip;

pub(crate) use strip::{microphone, strip};

/// The message box a recording belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum VoiceBox {
    /// An Alfonso's chat.
    Chat { agent: String },
    /// A room's post box.
    Room { room: String },
    /// The question to the Alfonso that asks, or (`answer`) the answer in
    /// the person's own words, of ask `ask`.
    Ask { ask: String, answer: bool },
    /// The review note being written in a window's document reader.
    Note { window: WindowId, note: String },
    /// One window's own box over a quick session's chat, by the chat's
    /// whole key: each window writes its own words to each chat.
    Quick {
        window: WindowId,
        chat: alfonso_core::wire::quick_chat::QuickChatKey,
    },
}

/// One place a message box is drawn: which box, the Alfonso whose word
/// list and privacy apply, the prefix of the strip's keys there, and the
/// key of the field the keyboard goes back to once the strip is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Spot {
    pub(crate) at: VoiceBox,
    pub(crate) alfonso: Option<String>,
    pub(crate) prefix: String,
    pub(crate) field: String,
}

impl Spot {
    /// The key of one of the strip's buttons here.
    pub(crate) fn control(&self, control: voice::Control) -> String {
        format!("{}-{}", self.prefix, control.key())
    }

    pub(crate) fn strip_key(&self) -> String {
        format!("{}-voice", self.prefix)
    }

    pub(crate) fn microphone_key(&self) -> String {
        format!("{}-microphone", self.prefix)
    }
}

/// The Alfonso a room's voice messages are biased toward and whose privacy they
/// follow. A room names none, as on the phone: only this computer's recognizer
/// serves it, with no word list.
pub(crate) fn room_alfonso(_room: &str) -> Option<String> {
    None
}

/// Whether this build records voice messages on this system. Linux waits
/// for its build machines to carry the audio headers the microphone
/// library needs there; this one answer turns it on.
pub(crate) fn records_on_this_system() -> bool {
    cfg!(any(target_os = "macos", windows))
}

/// What this computer offers voice input: whether it records, and its own
/// recognizer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Here {
    pub(crate) records: bool,
    pub(crate) recognizer: Recognizer,
}

impl Here {
    /// What the app can tell by itself, before the system has answered
    /// ([`ask_system`]). A recognizer counts as ready then, as it is for
    /// nearly everybody, so that the microphone doesn't come into the box a
    /// moment after everything else. On macOS the bundle must say why it asks
    /// for the microphone (and for speech recognition, for the recognizer),
    /// or the system would end the app at the first press.
    fn untold() -> Self {
        #[cfg(target_os = "macos")]
        {
            use std::sync::OnceLock;
            static SAYS_WHY: OnceLock<(bool, bool)> = OnceLock::new();
            let (records, recognizes) = *SAYS_WHY.get_or_init(|| {
                let records = records_on_this_system() && mac::says_why(false);
                (records, records && mac::says_why(true))
            });
            Self {
                records,
                recognizer: match recognizes {
                    true => Recognizer::Ready,
                    false => Recognizer::Absent,
                },
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self {
                records: records_on_this_system(),
                recognizer: Recognizer::Absent,
            }
        }
    }

    /// What the system says now. That is a question to another program, which
    /// can take long to answer: one permission window that nobody answers
    /// holds up all of them. So the window's thread never asks this.
    #[cfg(target_os = "macos")]
    fn now() -> Self {
        let untold = Self::untold();
        let recognizer = match untold.recognizer {
            Recognizer::Ready if mac::recognizer().is_none() => Recognizer::Absent,
            Recognizer::Ready if mac::speech() == mac::Access::Refused => Recognizer::Refused,
            untold => untold,
        };
        Self {
            recognizer,
            ..untold
        }
    }
}

/// An Alfonso's word list and privacy, as last read from Voice & Media.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PackRead {
    Reading,
    Read(Pack),
    /// Keep offering the microphone while privacy is read again.
    Refreshing(Pack),
    /// The read failed at this time on the model's clock (ms); it is read
    /// again after [`voice::PACK_RETRY`].
    Failed(i64),
}

/// What a box's recording holds.
pub(crate) struct Held {
    pub(crate) session: Session,
    /// The recording's number, for the input gate and to tell its answers
    /// from an earlier recording's.
    pub(crate) recording: u64,
    pub(crate) spot: Spot,
    /// The window it was recorded in, whose caret the text goes in at.
    window: WindowId,
    /// The recording as a WAV file, once the microphone stopped.
    wav: Option<Arc<[u8]>>,
    /// Fixed when the microphone stops, together with the recording.
    hints: Vec<speech_hints::Term>,
    hint_remote: bool,
    /// Stops a transcription under way.
    cancel: Option<Arc<CancelWrite>>,
}

impl Held {
    fn unfinished(&self) -> bool {
        match &self.session.phase {
            Phase::Checking => false,
            Phase::Ended(end) => end.keeps_recording(),
            Phase::Recording | Phase::Stopped | Phase::Transcribing => true,
        }
    }
}

/// What background work hands the window: the system's answers, routing's
/// and the engines', and Voice & Media's word lists.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Arrival {
    Preview {
        recording: u64,
        audio: Audio,
        bias: bool,
        result: Availability,
    },
    Microphone {
        recording: u64,
        granted: bool,
        preview: Option<(Audio, bool)>,
    },
    Transcribed {
        recording: u64,
        outcome: Outcome,
        /// Routing's answer, when routing was asked.
        routed: Option<Routed>,
    },
    Pack {
        agent: String,
        pack: Option<Pack>,
    },
    /// What the system says this computer offers. Only macOS is asked.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    System(Here),
}

pub(crate) type Arrivals = Arc<Mutex<Vec<Arrival>>>;

/// Every box's recording, the microphone, and what voice input knows of
/// the Alfonsos and of routing.
#[derive(Default)]
pub(crate) struct Voice {
    held: HashMap<VoiceBox, Held>,
    recorder: Option<(VoiceBox, record::Recorder)>,
    next: u64,
    arrivals: Arrivals,
    packs: HashMap<String, PackRead>,
    /// Alfonsos a draw found no word list for; the poll reads them.
    wanted: RefCell<Vec<String>>,
    /// When routing last refused the desktop, on the model's clock (ms).
    routing_refused_at: Option<i64>,
    refusal_logged: bool,
    /// What a test or a picture says this computer offers, in place of the
    /// system.
    pub(crate) here: Option<Here>,
    /// What the system last said this computer offers.
    told: Option<Here>,
    /// The system was asked and hasn't answered yet.
    asking: bool,
    /// The system a named scene (a picture drawn with no window, by
    /// `script/try.sh`) shows the strip's words and buttons for, in
    /// place of the one it is drawn on.
    pub(crate) system: Option<voice::System>,
    /// The transcriptions a test started, by recording, in place of the
    /// engines.
    #[cfg(test)]
    pub(crate) started: Vec<u64>,
}

impl Voice {
    pub(crate) fn held(&self, at: &VoiceBox) -> Option<&Held> {
        self.held.get(at)
    }

    /// The box at `at` lets go of its recording, as its Cancel does.
    #[cfg(test)]
    pub(crate) fn forget_for_test(&mut self, at: &VoiceBox) {
        self.held.remove(at);
    }

    /// Whether any box holds a recording whose text isn't in it yet. One
    /// that ended without text counts while it can still be tried again.
    pub(crate) fn unfinished(&self) -> bool {
        self.held.values().any(Held::unfinished)
    }

    /// Whether such a recording is in a box that only window `window` has.
    /// One for a Fonso, a room or a question goes on in another window.
    pub(crate) fn unfinished_only_in(&self, window: WindowId) -> bool {
        self.held.iter().any(|(at, held)| {
            matches!(at, VoiceBox::Note { window: own, .. } | VoiceBox::Quick { window: own, .. }
                if *own == window)
                && held.unfinished()
        })
    }

    fn here(&self) -> Here {
        self.here.or(self.told).unwrap_or_else(Here::untold)
    }

    /// The system whose words and buttons the strip shows.
    pub(crate) fn system(&self) -> voice::System {
        self.system.unwrap_or(voice::System::HERE)
    }

    /// Hands the window an answer, as background work does.
    #[cfg(test)]
    pub(crate) fn arrive(&self, arrival: Arrival) {
        self.arrivals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(arrival);
    }

    /// Holds a word list for `agent`, as Voice & Media's answer does.
    #[cfg(test)]
    pub(crate) fn set_pack(&mut self, agent: &str, pack: Pack) {
        self.packs.insert(agent.to_owned(), PackRead::Read(pack));
    }

    /// Holds a recording in `spot`'s box as a picture shows it.
    pub(crate) fn show(&mut self, spot: Spot, window: WindowId, session: Session) {
        self.next += 1;
        self.held.insert(
            spot.at.clone(),
            Held {
                session,
                recording: self.next,
                spot,
                window,
                wav: None,
                hints: Vec::new(),
                hint_remote: false,
                cancel: None,
            },
        );
    }

    /// The microphone recording now, for a test to feed.
    #[cfg(test)]
    pub(crate) fn recorder(&self) -> Option<&record::Recorder> {
        self.recorder.as_ref().map(|(_, recorder)| recorder)
    }
}

/// What the box at `spot` knows when it decides whether to offer the
/// microphone. A draw asks the poll to read a word list it lacks.
pub(crate) fn offer(s: &App, spot: &Spot) -> Offer {
    let voice = &*s.voice;
    let here = voice.here();
    let audio = spot
        .alfonso
        .as_deref()
        .and_then(|agent| match voice.packs.get(agent) {
            Some(PackRead::Read(pack) | PackRead::Refreshing(pack)) => Some(pack.audio),
            Some(PackRead::Reading) => None,
            Some(PackRead::Failed(at)) => {
                // Only whether to read again: what the box shows doesn't
                // depend on the clock here, so the read isn't followed.
                let now = ShownBy::peek(&s.model).now;
                if now.saturating_sub(*at) >= voice::PACK_RETRY.as_millis() as i64 {
                    want(s, agent);
                }
                Some(Audio::StaysHere)
            }
            None => {
                want(s, agent);
                None
            }
        });
    Offer {
        records: here.records,
        recognizer: here.recognizer,
        audio,
        routing_refused_at: voice.routing_refused_at,
        // The clock decides only how long routing's refusal hides the
        // microphone, so a box follows it only while one stands.
        now: if voice.routing_refused_at.is_some() {
            s.model.now
        } else {
            0
        },
    }
}

fn want(s: &App, agent: &str) {
    let voice = Shown::peek(&s.voice);
    let mut wanted = voice.wanted.borrow_mut();
    if !wanted.iter().any(|held| held == agent) {
        wanted.push(agent.to_owned());
        drop(wanted);
        s.wake_for_poll();
    }
}

/// Whether the box at `spot` shows the microphone.
pub(crate) fn offered(s: &App, spot: &Spot) -> bool {
    engine::offered(&offer(s, spot))
}

/// Whether `ev` is the chord that starts a recording: ⌘⇧M on macOS,
/// Ctrl+Shift+M elsewhere.
pub(crate) fn start_chord(ev: &KeyEvent) -> bool {
    let other = if cfg!(target_os = "macos") {
        ev.mods.ctrl
    } else {
        ev.mods.logo
    };
    ev.mods.cmd
        && ev.mods.shift
        && !ev.mods.alt
        && !other
        && matches!(ev.key, Key::Command('m' | 'M'))
}

/// A microphone press can start recording only once this computer has a
/// recognizer or Routing confirms a match. A look-only window records nothing.
pub(crate) fn press(s: &mut App, spot: &Spot, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).gate.looks_only()
        || s.voice.recorder.is_some()
        || s.voice.held.contains_key(&spot.at)
    {
        return false;
    }
    let offer = offer(s, spot);
    if !engine::offered(&offer) {
        return false;
    }
    // The optimistic icon at startup is not proof of a recognizer.
    let ready = s
        .voice
        .here
        .or(s.voice.told)
        .is_some_and(|here| here.recognizer == Recognizer::Ready);
    let session = if ready {
        Session::recording()
    } else if let Some(end) = engine::before_recording(&offer) {
        Session::refused(end)
    } else if preview_inputs(s, spot).is_some() {
        Session::checking()
    } else {
        Session::refused(End::CheckFailed)
    };
    let recording = session.phase == Phase::Recording;
    let checking = session.phase == Phase::Checking;
    s.voice.show(spot.clone(), window, session);
    let number = s.voice.next;
    if recording {
        request_microphone(s, &spot.at, number, None);
    } else if checking
        && s.voice.here.is_none()
        && let Some((audio, bias)) = preview_inputs(s, spot)
    {
        crate::source::voice::preview(
            Shown::peek(&s.live).as_ref(),
            number,
            audio,
            bias,
            s.voice.arrivals.clone(),
        );
    }
    focus_strip(s, &spot.at, tx);
    true
}

fn preview_inputs(s: &App, spot: &Spot) -> Option<(Audio, bool)> {
    match s.voice.packs.get(spot.alfonso.as_ref()?)? {
        PackRead::Read(pack) | PackRead::Refreshing(pack) => {
            Some((pack.audio, !pack.terms.is_empty()))
        }
        _ => None,
    }
}

fn request_microphone(s: &mut App, at: &VoiceBox, number: u64, preview: Option<(Audio, bool)>) {
    match microphone_access(s) {
        Access::Granted => start_recording(s, at),
        Access::Refused => end(s, at, End::MicrophoneOff),
        Access::Undecided => ask_microphone(s, number, preview),
    }
}

/// Whether the system lets the app record. Only macOS asks the person
/// first, and says up front that it won't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "only macOS asks first or refuses up front")
)]
enum Access {
    Granted,
    Undecided,
    Refused,
}

fn microphone_access(s: &App) -> Access {
    if s.voice.here.is_some() {
        return Access::Granted;
    }
    #[cfg(target_os = "macos")]
    {
        match mac::microphone() {
            mac::Access::Granted => Access::Granted,
            mac::Access::Undecided => Access::Undecided,
            mac::Access::Refused => Access::Refused,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Access::Granted
    }
}

fn ask_microphone(s: &App, recording: u64, preview: Option<(Audio, bool)>) {
    let arrivals = s.voice.arrivals.clone();
    let wake = s.poll_waker();
    let answer = move |granted: bool| {
        arrivals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Arrival::Microphone {
                recording,
                granted,
                preview,
            });
        if let Some(wake) = wake {
            wake();
        }
    };
    #[cfg(target_os = "macos")]
    mac::ask_microphone(answer);
    #[cfg(not(target_os = "macos"))]
    answer(true);
}

fn start_recording(s: &mut App, at: &VoiceBox) {
    if let Some(agent) = s
        .voice
        .held
        .get(at)
        .and_then(|held| held.spot.alfonso.clone())
        && let Some(PackRead::Read(pack)) = s.voice.packs.get(&agent)
    {
        let mut previous = pack.clone();
        let reading = crate::source::voice::read_pack(
            Shown::peek(&s.live).as_ref(),
            &agent,
            Some(previous.clone()),
            s.voice.arrivals.clone(),
        );
        let next = if reading {
            PackRead::Refreshing(previous)
        } else {
            // Without a fresh privacy answer, old hints only work on this computer.
            previous.bias_remote = false;
            previous.version = None;
            PackRead::Read(previous)
        };
        if s.voice.packs.get(&agent) != Some(&next) {
            s.voice.packs.insert(agent, next);
        }
    }
    if goes_to_voice_and_media(s, at) {
        crate::source::voice::prepare(Shown::peek(&s.live).as_ref());
    }
    let recorder = if s.voice.here.is_some() {
        record::Recorder::detached()
    } else {
        record::start(s.input.microphone.clone(), s.poll_waker())
    };
    s.voice.recorder = Some((at.clone(), recorder));
}

/// Whether the recording in `at` may go to Voice & Media: only the box of a
/// Fonso asks routing for an engine. A room's or a quick session's uses this
/// computer's own recognizer.
fn goes_to_voice_and_media(s: &App, at: &VoiceBox) -> bool {
    s.voice
        .held
        .get(at)
        .is_some_and(|held| held.spot.alfonso.is_some())
}

fn end(s: &mut App, at: &VoiceBox, end: End) {
    if let Some(held) = s.voice.held.get_mut(at) {
        held.session = Session {
            phase: Phase::Ended(end),
            ..held.session.clone()
        };
    }
}

/// The keyboard goes to the strip's last button, which Return and Space
/// press, once the strip shows.
fn focus_strip(s: &App, at: &VoiceBox, tx: &mut Tx) {
    let Some(held) = s.voice.held.get(at) else {
        return;
    };
    let controls = voice::controls(&held.session.phase, s.voice.system());
    if let Some(last) = controls.last() {
        crate::ui::focus_when_shown(tx, held.spot.control(*last));
    }
}

/// [`focus_strip`] for what the poll heard of a recording, where the person
/// still waits for it.
fn focus_strip_here(s: &App, at: &VoiceBox, tx: &mut Tx) {
    if waited_for(s, at, tx) {
        focus_strip(s, at, tx);
    }
}

/// Whether the poll runs in the window the recording at `at` was made in, and
/// the keyboard is still in its strip. What comes of a recording can take a
/// while. By then the person may write in another box, and what they type must
/// not land in this one.
fn waited_for(s: &App, at: &VoiceBox, tx: &Tx) -> bool {
    let here = s.windows.id_of(tx.window_key());
    let held = Shown::peek(&s.voice).held.get(at);
    held.is_some_and(|held| held.window == here && tx.focus_within(&held.spot.strip_key()))
}

/// The keyboard goes back to the box's field, once the strip is gone.
fn focus_field(field: String, tx: &mut Tx) {
    crate::ui::focus_when_shown(tx, field);
}

/// One of the strip's buttons, or its key, in the box at `at`.
pub(crate) fn control(s: &mut App, at: &VoiceBox, control: voice::Control, tx: &mut Tx) {
    let Some(held) = s.voice.held.get(at) else {
        return;
    };
    let (recording, field, button, phase) = (
        held.recording,
        held.spot.field.clone(),
        held.spot.control(control),
        &held.session.phase,
    );
    match control {
        voice::Control::CheckAgain
            if matches!(phase, Phase::Ended(End::NoMatch | End::CheckFailed)) =>
        {
            if tx.key_repeat() || s.voice.recorder.is_some() {
                return;
            }
            let spot = held.spot.clone();
            discard(s, at);
            if !press(s, &spot, tx) {
                focus_field(field, tx);
            }
        }
        voice::Control::SpeechSetup if *phase == Phase::Ended(End::NoMatch) => {
            crate::dialog::speech_model::open(s, &button, tx);
        }
        voice::Control::CheckAgain | voice::Control::SpeechSetup => {}
        voice::Control::Done => done(s, at, &button, tx),
        voice::Control::Cancel | voice::Control::Discard => {
            discard(s, at);
            focus_field(field, tx);
        }
        voice::Control::TryAgain => {
            if !s.allows(&button, &Operation::transcribe(recording), tx) {
                return;
            }
            if let Some(held) = s.voice.held.get_mut(at)
                && held.session.try_again()
            {
                transcribe(s, at);
                focus_strip(s, at, tx);
            }
        }
        voice::Control::OpenSettings => {
            if let Phase::Ended(end) = phase {
                open_settings(end.clone());
            }
        }
    }
}

/// Return and Esc wherever the keyboard is in the strip, except Return on
/// one of its buttons, which presses that button.
pub(crate) fn strip_key(s: &mut App, at: &VoiceBox, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(held) = s.voice.held.get(at) else {
        return false;
    };
    if ev.mods != rune::Mods::default() {
        return false;
    }
    let strip = held.spot.strip_key();
    let on_a_button = tx.focus_within(&strip) && tx.focused() != Some(strip.as_str());
    let key = match ev.key {
        Key::Enter if on_a_button => return false,
        Key::Enter => voice::StripKey::Return,
        Key::Escape => voice::StripKey::Escape,
        _ => return false,
    };
    let Some(pressed) = voice::key(&held.session.phase, key) else {
        return false;
    };
    // A held key acts once.
    if !tx.key_repeat() {
        control(s, at, pressed, tx);
    }
    true
}

fn done(s: &mut App, at: &VoiceBox, button: &str, tx: &mut Tx) {
    let Some(held) = s.voice.held.get(at) else {
        return;
    };
    if !matches!(held.session.phase, Phase::Recording | Phase::Stopped) {
        return;
    }
    let (recording, field) = (held.recording, held.spot.field.clone());
    if held.session.heard >= voice::SHORTEST
        && !s.allows(button, &Operation::transcribe(recording), tx)
    {
        return;
    }
    take_audio(s, at);
    let Some(held) = s.voice.held.get_mut(at) else {
        return;
    };
    match held.session.done() {
        Done::Dropped => {
            discard(s, at);
            focus_field(field, tx);
        }
        Done::Transcribe => {
            transcribe(s, at);
            focus_strip(s, at, tx);
        }
        Done::Ignored => {}
    }
}

/// Stops the microphone if it records for `at`, keeping what it recorded as
/// the box's WAV file.
fn take_audio(s: &mut App, at: &VoiceBox) {
    if s.voice
        .recorder
        .as_ref()
        .is_none_or(|(box_at, _)| box_at != at)
    {
        return;
    }
    let Some((_, recorder)) = s.voice.recorder.take() else {
        return;
    };
    let samples = recorder.finish();
    let Some(held) = s.voice.held.get(at) else {
        return;
    };
    let (pack, hint_remote) = match held
        .spot
        .alfonso
        .as_ref()
        .and_then(|agent| s.voice.packs.get(agent))
    {
        Some(PackRead::Read(pack)) => (Some(pack), pack.bias_remote),
        Some(PackRead::Refreshing(pack)) => (Some(pack), false),
        _ => (None, false),
    };
    let hints = hints::at_end(s, held, pack);
    if let Some(held) = s.voice.held.get_mut(at) {
        held.wav = Some(voice::wav(&samples, voice::SAMPLE_RATE).into());
        held.hints = hints;
        held.hint_remote = hint_remote;
    }
}

/// The message box of `agent`'s chat is gone, because the Fonso lives where
/// nothing can be sent. A recording has no place to show in then, and must
/// not go on unseen.
pub(crate) fn box_gone(s: &mut App, agent: &str) {
    let at = VoiceBox::Chat {
        agent: agent.to_owned(),
    };
    if Shown::peek(&s.voice).held.contains_key(&at) {
        discard(s, &at);
    }
}

fn discard(s: &mut App, at: &VoiceBox) {
    if s.voice
        .recorder
        .as_ref()
        .is_some_and(|(box_at, _)| box_at == at)
    {
        s.voice.recorder = None;
    }
    if let Some(held) = s.voice.held.remove(at)
        && let Some(cancel) = held.cancel
    {
        cancel.cancel();
    }
}

/// Starts turning `at`'s recording into text.
fn transcribe(s: &mut App, at: &VoiceBox) {
    let voice = &mut *s.voice;
    let here = voice.here();
    let Some(held) = voice.held.get_mut(at) else {
        return;
    };
    let cancel = Arc::new(CancelWrite::default());
    held.cancel = Some(cancel.clone());
    let (pack, bias_remote) = held
        .spot
        .alfonso
        .as_deref()
        .and_then(|agent| voice.packs.get(agent))
        .map_or((None, false), |read| match read {
            PackRead::Read(pack) => (Some(pack.clone()), held.hint_remote && pack.bias_remote),
            PackRead::Refreshing(pack) => (Some(pack.clone()), false),
            _ => (None, false),
        });
    let run = crate::source::voice::Run {
        recording: held.recording,
        wav: held
            .wav
            .clone()
            .unwrap_or_else(|| voice::wav(&[], voice::SAMPLE_RATE).into()),
        agent: held.spot.alfonso.clone(),
        pack,
        hints: held.hints.clone(),
        bias_remote,
        recognizer: here.recognizer,
        cancel,
    };
    #[cfg(test)]
    if voice.here.is_some() {
        voice.started.push(run.recording);
        return;
    }
    let arrivals = voice.arrivals.clone();
    crate::source::voice::transcribe(Shown::peek(&s.live).as_ref(), run, arrivals);
}

fn open_settings(end: End) {
    #[cfg(target_os = "macos")]
    mac::open_settings(end);
    #[cfg(windows)]
    if end == End::MicrophoneOff {
        // Windows' own privacy page for the microphone.
        if let Err(error) = std::process::Command::new("explorer.exe")
            .arg("ms-settings:privacy-microphone")
            .spawn()
        {
            alfonso_core::log_line!("voice: Settings didn't open: {error}");
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = end;
}

/// Takes what the microphone and background work have given, and starts
/// the word-list reads draws asked for. Returns whether a box changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let arrivals = std::mem::take(
        &mut *Shown::peek(&s.voice)
            .arrivals
            .lock()
            .unwrap_or_else(|e| e.into_inner()),
    );
    let mut changed = false;
    for arrival in arrivals {
        changed |= apply(s, arrival, tx);
    }
    changed |= listen(s, tx);
    read_packs(s);
    if Shown::peek(&s.voice).told.is_none() {
        ask_system(s);
    }
    changed
}

/// Asks the system on a thread of its own what this computer offers: at the
/// start, when a window becomes active (the person may come from the system's
/// settings) and after a recording was turned into text, which can ask the
/// person for the permission. Only macOS has anything to say about it.
pub(crate) fn ask_system(s: &mut App) {
    let voice = Shown::peek(&s.voice);
    let asks = !voice.asking && voice.here.is_none() && Here::untold().records;
    #[cfg(target_os = "macos")]
    if asks {
        let (arrivals, wake) = (voice.arrivals.clone(), s.poll_waker());
        let ask = move || {
            let here = Here::now();
            arrivals
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Arrival::System(here));
            if let Some(wake) = wake {
                wake();
            }
        };
        let asked = std::thread::Builder::new()
            .name("alfonso-voice".to_owned())
            .spawn(ask);
        Shown::quiet(&mut s.voice).asking = asked.is_ok();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = asks;
}

/// A routing reply and the system permission can each come after the person
/// left the box. Neither can start recording for a different composer.
fn still_selected(s: &App, held: &Held, tx: &Tx, preview: Option<(Audio, bool)>) -> bool {
    let window = s.windows.get(tx.window_key());
    waited_for(s, &held.spot.at, tx)
        && *window.window_active
        && tx.window_visible()
        && !window.gate.looks_only()
        && s.voice.recorder.is_none()
        && match preview {
            Some(inputs) => preview_inputs(s, &held.spot) == Some(inputs),
            None => s
                .voice
                .here
                .or(s.voice.told)
                .is_some_and(|here| here.recognizer == Recognizer::Ready),
        }
}

fn apply(s: &mut App, arrival: Arrival, tx: &mut Tx) -> bool {
    match arrival {
        Arrival::Preview {
            recording,
            audio,
            bias,
            result,
        } => {
            let Some(at) = box_of(s, recording) else {
                return false;
            };
            let Some(held) = s
                .voice
                .held
                .get(&at)
                .filter(|held| held.session.phase == Phase::Checking)
            else {
                return false;
            };
            let current = still_selected(s, held, tx, Some((audio, bias)));
            match result {
                Availability::Ready if current => {
                    s.voice.held.get_mut(&at).unwrap().session = Session::recording();
                    request_microphone(s, &at, recording, Some((audio, bias)));
                }
                Availability::NoMatch if current => end(s, &at, End::NoMatch),
                _ => end(s, &at, End::CheckFailed),
            }
            focus_strip_here(s, &at, tx);
            true
        }
        Arrival::Microphone {
            recording,
            granted,
            preview,
        } => {
            let Some(at) = box_of(s, recording) else {
                return false;
            };
            let Some(held) = s
                .voice
                .held
                .get(&at)
                .filter(|held| held.session.phase == Phase::Recording)
            else {
                return false;
            };
            if !granted {
                end(s, &at, End::MicrophoneOff);
                focus_strip_here(s, &at, tx);
            } else if still_selected(s, held, tx, preview) {
                start_recording(s, &at);
            } else if s
                .voice
                .recorder
                .as_ref()
                .is_none_or(|(current, _)| current != &at)
            {
                end(s, &at, End::CheckFailed);
                focus_strip_here(s, &at, tx);
            } else {
                return false;
            }
            true
        }
        Arrival::Transcribed {
            recording,
            outcome,
            routed,
        } => {
            ask_system(s);
            if let Some(routed) = &routed
                && engine::refuses_desktop(routed)
            {
                refused_by_routing(s);
            }
            let Some(at) = box_of(s, recording) else {
                return false;
            };
            let waited_for = waited_for(s, &at, tx);
            let Some(held) = s.voice.held.get_mut(&at) else {
                return false;
            };
            let Some(words) = held.session.transcribed(outcome) else {
                focus_strip_here(s, &at, tx);
                return true;
            };
            let Some(held) = s.voice.held.remove(&at) else {
                return true;
            };
            let window = if s.windows.has(held.window) {
                held.window
            } else {
                s.windows.first_id()
            };
            insert(s, window, &at, &words);
            if waited_for {
                focus_field(held.spot.field, tx);
            }
            true
        }
        Arrival::Pack { agent, pack } => {
            let read = match (pack, s.voice.packs.get(&agent)) {
                (Some(pack), _) => PackRead::Read(pack),
                (None, Some(PackRead::Refreshing(pack))) => {
                    let mut local = pack.clone();
                    local.version = None;
                    local.bias_remote = false;
                    PackRead::Read(local)
                }
                (None, _) => PackRead::Failed(s.model.now),
            };
            if Shown::peek(&s.voice).packs.get(&agent) == Some(&read) {
                return false;
            }
            s.voice.packs.insert(agent, read);
            true
        }
        Arrival::System(here) => {
            Shown::quiet(&mut s.voice).asking = false;
            if Shown::peek(&s.voice).told == Some(here) {
                return false;
            }
            s.voice.told = Some(here);
            true
        }
    }
}

/// Routing doesn't take the desktop's voice messages: where nothing but
/// Voice & Media could transcribe, the microphone hides for a while. Said
/// in the log once, not at every press.
fn refused_by_routing(s: &mut App) {
    s.voice.routing_refused_at = Some(s.model.now);
    if !s.voice.refusal_logged {
        s.voice.refusal_logged = true;
        alfonso_core::log_line!(
            "voice: routing doesn't take the desktop's voice messages yet (consumer_not_owned); this computer's recognizer transcribes where there is one"
        );
    }
}

fn box_of(s: &App, recording: u64) -> Option<VoiceBox> {
    Shown::peek(&s.voice)
        .held
        .iter()
        .find(|(_, held)| held.recording == recording)
        .map(|(at, _)| at.clone())
}

/// Takes the microphone's new audio into its box's strip; stops the
/// microphone at the longest recording, and when it fails.
fn listen(s: &mut App, tx: &mut Tx) -> bool {
    let Some((at, recorder)) = &Shown::peek(&s.voice).recorder else {
        return false;
    };
    let (at, taken) = (at.clone(), recorder.take());
    if let Some(failed) = taken.failed {
        // What was recorded before the microphone failed stays, for Try
        // again.
        take_audio(s, &at);
        end(s, &at, failed);
        focus_strip_here(s, &at, tx);
        return true;
    }
    let Some(held) = Shown::peek(&s.voice).held.get(&at) else {
        s.voice.recorder = None;
        return true;
    };
    if taken.levels.is_empty() && taken.heard == held.session.heard {
        return false;
    }
    let Some(held) = s.voice.held.get_mut(&at) else {
        return false;
    };
    if held.session.heard(taken.heard, &taken.levels) {
        take_audio(s, &at);
    }
    true
}

/// Starts reading the word lists draws asked for, once each.
fn read_packs(s: &mut App) {
    let wanted = std::mem::take(&mut *Shown::peek(&s.voice).wanted.borrow_mut());
    for agent in wanted {
        let reading = match Shown::peek(&s.voice).packs.get(&agent) {
            Some(PackRead::Reading | PackRead::Read(_) | PackRead::Refreshing(_)) => true,
            Some(PackRead::Failed(at)) => {
                s.model.now.saturating_sub(*at) < voice::PACK_RETRY.as_millis() as i64
            }
            None => false,
        };
        if reading {
            continue;
        }
        let arrivals = Shown::peek(&s.voice).arrivals.clone();
        if crate::source::voice::read_pack(Shown::peek(&s.live).as_ref(), &agent, None, arrivals) {
            s.voice.packs.insert(agent, PackRead::Reading);
        }
    }
}

/// Puts `words` into `at`'s box at the caret of window `window`'s editor,
/// with a space before them when the text before needs one, and gives that
/// field the keyboard back.
fn insert(s: &mut App, window: WindowId, at: &VoiceBox, words: &str) {
    let put = |edit: &mut rune::TextEdit| {
        let caret = edit.range().0.min(edit.range().1).min(edit.text.len());
        let joined = voice::at_caret(&edit.text[..caret], words);
        edit.insert(&joined);
    };
    match at {
        VoiceBox::Chat { agent } => {
            if s.composer(agent).is_none() {
                return;
            }
            put(s.chat_draft_field(window, agent, None));
            s.keep_chat_draft(window, agent);
        }
        VoiceBox::Room { room } => crate::panes::room_posts::voice_words(s, window, room, put),
        VoiceBox::Ask { ask, answer } => {
            crate::panes::ask_dialog::voice_words(s, window, ask, *answer, put);
        }
        VoiceBox::Note { window, note } => {
            crate::panes::document::notes::voice_words(s, *window, note, put);
        }
        VoiceBox::Quick { window: own, chat } => {
            // Only into the words it was recorded for: its own window's box
            // over that very chat, while that window is open. Text for a
            // window since closed is dropped, never put in another's box.
            if window != *own || !s.windows.has(*own) {
                return;
            }
            put(crate::source::quick_sessions::chats::field(
                s, *own, chat, None,
            ));
            crate::source::quick_sessions::chats::keep(s, *own, chat);
        }
    }
}
