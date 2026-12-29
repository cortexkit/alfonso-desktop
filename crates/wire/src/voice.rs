//! Voice input in a message box: the person records a voice message, and it
//! turns into text that goes into the box at the caret, never sent by itself.
//!
//! While a recording is under way or turns into text, the box's field gives
//! way to a strip: a red dot, the time and the level while recording, then
//! "Turning it into text…", or why it couldn't. This module holds the
//! strip's words and controls, the keys it takes, the bounds of a recording,
//! where the text goes, the audio's format, and which engine turns a
//! recording into text: this computer's own recognizer, or Voice & Media
//! (Colliculus) when routing picks it and the Alfonso's privacy lets audio
//! leave the computer.

use std::time::Duration;

pub mod engine;
#[cfg(test)]
mod tests;

/// Recordings are mono, 16-bit, at 16 kHz: what speech recognizers take,
/// and what Voice & Media and routing size their limits by (ten minutes is
/// 19.2 MB).
pub const SAMPLE_RATE: u32 = 16_000;

/// A recording shorter than this is dropped without a word: a press of the
/// microphone and Done at once.
pub const SHORTEST: Duration = Duration::from_millis(500);

/// The longest recording. At this length the recording stops and waits for
/// Done, so turning it into text still takes the person's own press.
pub const LONGEST: Duration = Duration::from_secs(600);

/// How many level bars the strip shows, newest on the right.
pub const BARS: usize = 20;

/// How much audio one level bar stands for.
pub const BAR_SPAN: Duration = Duration::from_millis(100);

/// How long the microphone stays hidden after routing refused the desktop,
/// where nothing but Voice & Media could turn a recording into text. After
/// it, the microphone shows again, so it comes back by itself once routing
/// takes the desktop's requests.
pub const ROUTING_REFUSAL_HIDES: Duration = Duration::from_secs(3600);

/// How long a failed read of an Alfonso's word list and privacy is kept
/// before the box reads it again.
pub const PACK_RETRY: Duration = Duration::from_secs(300);

/// The microphone button's spoken name.
pub const MICROPHONE: &str = "Record a voice message";

/// The microphone button's hover tip, with its key.
pub fn microphone_tip(mac: bool) -> String {
    format!("{MICROPHONE} ({})", start_key(mac))
}

/// The key that starts a recording in the box that has the keyboard.
pub fn start_key(mac: bool) -> &'static str {
    if mac {
        "\u{2318}\u{21e7}M"
    } else {
        "Ctrl+Shift+M"
    }
}

pub const ESC_CANCELS: &str = "Esc cancels";
pub const TRANSCRIBING: &str = "Turning it into text\u{2026}";
pub const STOPPED: &str = "Stopped at ten minutes.";

/// The time a recording has run, as the strip shows it: `0:12`, `10:00`.
pub fn clock(heard: Duration) -> String {
    let seconds = heard.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// What a screen reader hears for the red dot and the time.
pub fn recording_spoken(heard: Duration) -> String {
    format!("Recording, {}", clock(heard))
}

/// How a recording ended without text in the box. The strip says so until
/// the person discards it or tries again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// There is no recording yet. The person can check again or set up a model.
    NoMatch,
    /// The read-only check didn't finish. This says nothing about installed models.
    CheckFailed,
    /// The engine couldn't turn it into text.
    Failed,
    /// No engine can take it: routing found none, or there is none here.
    NoEngine,
    /// The engine heard no speech in it.
    NoSpeech,
    /// The system doesn't let the app record.
    MicrophoneOff,
    /// The system doesn't let the app use its speech recognizer, and
    /// nothing else could turn the recording into text.
    SpeechOff,
    /// Voice and Media turned it away because a spending limit was
    /// reached; `card` says an approval card for the limit is open. The
    /// recording stays for Try again.
    SpendLimit { card: bool },
    /// The Spending Tracker held it back though no limit may be reached at
    /// all, for the reason these words give. The recording stays.
    SpendHeld(String),
}

impl End {
    /// What the strip says. `mac` names the system's own settings app.
    pub fn words(&self, mac: bool) -> String {
        use sentences::Language::English;
        match self {
            Self::NoMatch => "No speech model is available for this chat right now.",
            Self::CheckFailed => "Couldn’t check whether speech recognition is available.",
            Self::Failed => "Couldn\u{2019}t turn the recording into text.",
            Self::NoEngine => "No transcription engine can handle this recording.",
            Self::NoSpeech => "No speech was heard.",
            Self::MicrophoneOff if mac => {
                "Microphone access is off for Alfonso. You can turn it on in System Settings."
            }
            Self::MicrophoneOff => {
                "Microphone access is off for Alfonso. You can turn it on in Settings."
            }
            Self::SpeechOff => {
                "Speech recognition is off for Alfonso. You can turn it on in System Settings."
            }
            Self::SpendLimit { card: false } => return crate::spend_pause::voice_message(English),
            Self::SpendLimit { card: true } => {
                return crate::spend_pause::voice_message_card(English);
            }
            Self::SpendHeld(words) => words,
        }
        .to_owned()
    }

    /// Whether the words read as a failure, in the palette's danger colour.
    /// A setting the person can change, and a spending limit, which is a
    /// wait rather than a fault, read in the strip's ordinary text colour.
    pub fn is_failure(&self) -> bool {
        matches!(self, Self::Failed | Self::NoEngine | Self::NoSpeech)
    }

    /// Whether a recording remains that Try again sends again.
    pub fn keeps_recording(&self) -> bool {
        matches!(
            self,
            Self::Failed
                | Self::NoEngine
                | Self::NoSpeech
                | Self::SpendLimit { .. }
                | Self::SpendHeld(_)
        )
    }
}

/// Where a box's recording is. A box with none rests, its field showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// No microphone access or recording until a transcription method is known.
    Checking,
    /// The microphone is on.
    Recording,
    /// The recording reached [`LONGEST`] and waits for Done or Cancel.
    Stopped,
    /// An engine is turning it into text.
    Transcribing,
    /// It ended without text.
    Ended(End),
}

/// One of the strip's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    CheckAgain,
    SpeechSetup,
    Cancel,
    Done,
    Discard,
    TryAgain,
    /// Opens the system's privacy settings for the microphone or for
    /// speech recognition.
    OpenSettings,
}

impl Control {
    pub fn label(self) -> &'static str {
        match self {
            Self::CheckAgain => "Try again",
            Self::SpeechSetup => "Set up speech…",
            Self::Cancel => "Cancel",
            Self::Done => "Done",
            Self::Discard => "Discard",
            Self::TryAgain => "Try again",
            Self::OpenSettings => "Open Settings",
        }
    }

    /// The button's key in the window, after its box's own.
    pub fn key(self) -> &'static str {
        match self {
            Self::CheckAgain => "voice-check-again",
            Self::SpeechSetup => "voice-setup",
            Self::Cancel => "voice-cancel",
            Self::Done => "voice-done",
            Self::Discard => "voice-discard",
            Self::TryAgain => "voice-try-again",
            Self::OpenSettings => "voice-open-settings",
        }
    }
}

/// Which system the app runs on, for the controls only some offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Mac,
    Windows,
    Linux,
}

impl System {
    pub const HERE: System = if cfg!(target_os = "macos") {
        System::Mac
    } else if cfg!(windows) {
        System::Windows
    } else {
        System::Linux
    };

    pub fn is_mac(self) -> bool {
        self == System::Mac
    }

    /// Whether the system has a settings page for `end` that the app can
    /// open: the microphone's privacy page on macOS and Windows, and on
    /// macOS the speech recognizer's.
    pub fn opens_settings_for(self, end: &End) -> bool {
        match end {
            End::MicrophoneOff => matches!(self, System::Mac | System::Windows),
            End::SpeechOff => self == System::Mac,
            _ => false,
        }
    }
}

/// The strip's buttons in `phase`, left to right; the last one gets the
/// keyboard when the strip appears.
pub fn controls(phase: &Phase, system: System) -> Vec<Control> {
    match phase {
        Phase::Recording | Phase::Stopped => vec![Control::Cancel, Control::Done],
        Phase::Checking | Phase::Transcribing => vec![Control::Cancel],
        Phase::Ended(End::NoMatch) => {
            vec![Control::Cancel, Control::SpeechSetup, Control::CheckAgain]
        }
        Phase::Ended(End::CheckFailed) => vec![Control::Cancel, Control::CheckAgain],
        Phase::Ended(end) if end.keeps_recording() => vec![Control::Discard, Control::TryAgain],
        Phase::Ended(end) if system.opens_settings_for(end) => {
            vec![Control::Discard, Control::OpenSettings]
        }
        Phase::Ended(_) => vec![Control::Discard],
    }
}

/// A key the strip takes wherever the keyboard is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripKey {
    Return,
    Escape,
}

/// What `key` does in `phase`: Return is Done while recording, and Esc
/// cancels or discards. Other keys, and Return once the recording has
/// ended, are the focused button's.
pub fn key(phase: &Phase, key: StripKey) -> Option<Control> {
    match (phase, key) {
        (Phase::Checking | Phase::Ended(End::NoMatch | End::CheckFailed), StripKey::Escape) => {
            Some(Control::Cancel)
        }
        (Phase::Recording | Phase::Stopped, StripKey::Return) => Some(Control::Done),
        (Phase::Recording | Phase::Stopped | Phase::Transcribing, StripKey::Escape) => {
            Some(Control::Cancel)
        }
        (Phase::Ended(_), StripKey::Escape) => Some(Control::Discard),
        _ => None,
    }
}

/// A recording's life in one box, as the strip shows it. The audio itself
/// is the app's; this follows how long it is and what came of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub phase: Phase,
    /// How much audio was recorded.
    pub heard: Duration,
    /// The latest levels, oldest first, at most [`BARS`], each 0 to 1.
    pub levels: Vec<f32>,
}

/// What Done does with a recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// Shorter than [`SHORTEST`]: dropped, and the box rests.
    Dropped,
    /// Turn it into text.
    Transcribe,
    /// Nothing: the recording isn't waiting for Done.
    Ignored,
}

/// What came of turning a recording into text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Text(String),
    Ended(End),
}

impl Session {
    pub fn checking() -> Self {
        Self {
            phase: Phase::Checking,
            heard: Duration::ZERO,
            levels: Vec::new(),
        }
    }

    pub fn recording() -> Self {
        Self {
            phase: Phase::Recording,
            heard: Duration::ZERO,
            levels: Vec::new(),
        }
    }

    /// The microphone couldn't be opened: the strip says why.
    pub fn refused(end: End) -> Self {
        Self {
            phase: Phase::Ended(end),
            heard: Duration::ZERO,
            levels: Vec::new(),
        }
    }

    /// The recording is `heard` long now, with `levels` new since the last
    /// call. Returns true when this reached [`LONGEST`]: the recording stops
    /// there and waits for Done.
    pub fn heard(&mut self, heard: Duration, levels: &[f32]) -> bool {
        if self.phase != Phase::Recording {
            return false;
        }
        self.heard = heard.min(LONGEST);
        self.levels.extend_from_slice(levels);
        let over = self.levels.len().saturating_sub(BARS);
        self.levels.drain(..over);
        if heard >= LONGEST {
            self.phase = Phase::Stopped;
            return true;
        }
        false
    }

    /// Done, by its button or Return.
    pub fn done(&mut self) -> Done {
        if !matches!(self.phase, Phase::Recording | Phase::Stopped) {
            return Done::Ignored;
        }
        if self.heard < SHORTEST {
            return Done::Dropped;
        }
        self.phase = Phase::Transcribing;
        Done::Transcribe
    }

    /// Try again, on a recording that ended without text: the same
    /// recording is turned into text again.
    pub fn try_again(&mut self) -> bool {
        match &self.phase {
            Phase::Ended(end) if end.keeps_recording() => {
                self.phase = Phase::Transcribing;
                true
            }
            _ => false,
        }
    }

    /// The engine answered. Returns the words to put in the box, after
    /// which the box rests; otherwise the strip says why there are none.
    /// Words that are only white space were no speech.
    pub fn transcribed(&mut self, outcome: Outcome) -> Option<String> {
        if self.phase != Phase::Transcribing {
            return None;
        }
        match outcome {
            Outcome::Text(text) if !text.trim().is_empty() => Some(text.trim().to_string()),
            Outcome::Text(_) => {
                self.phase = Phase::Ended(End::NoSpeech);
                None
            }
            Outcome::Ended(end) => {
                self.phase = Phase::Ended(end);
                None
            }
        }
    }
}

/// What goes into a box at its caret: `words`, after a space when the text
/// before the caret ends in anything but white space.
pub fn at_caret(before: &str, words: &str) -> String {
    match before.chars().last() {
        Some(last) if !last.is_whitespace() => format!(" {words}"),
        _ => words.to_string(),
    }
}

/// The loudness of `samples` from 0 (silence, or quieter than 50 decibels
/// below the loudest sample a recording can hold) to 1 (that loudest
/// sample), on a decibel scale so speech moves the bars.
pub fn level(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.;
    }
    let sum: f64 = samples
        .iter()
        .map(|sample| {
            let value = f64::from(*sample) / 32768.;
            value * value
        })
        .sum();
    let rms = (sum / samples.len() as f64).sqrt();
    if rms <= 0. {
        return 0.;
    }
    let decibels = 20. * rms.log10();
    ((decibels + 50.) / 50.).clamp(0., 1.) as f32
}

/// A level bar's height in points, from 4 at silence to 24 at full scale.
pub fn bar_height(level: f32) -> f32 {
    4. + 20. * level.clamp(0., 1.)
}

/// Turns the microphone's frames, at its own rate and channel count, into
/// a recording's samples: mono at [`SAMPLE_RATE`]. Each output sample is
/// the mean of the input it stands for, which keeps speech clear without a
/// longer filter.
#[derive(Clone, Debug)]
pub struct Resampler {
    channels: usize,
    /// The microphone's rate: input frames per second.
    rate: u64,
    /// Input counted toward the next output sample, in frames times
    /// [`SAMPLE_RATE`], so the count is exact at any rate and a long
    /// recording keeps time.
    filled: u64,
    sum: f64,
    count: u32,
    last: f32,
}

impl Resampler {
    pub fn new(rate: u32, channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            rate: u64::from(rate.max(1)),
            filled: 0,
            sum: 0.,
            count: 0,
            last: 0.,
        }
    }

    /// Adds interleaved frames, each value -1 to 1, and appends the samples
    /// they complete to `out`.
    pub fn push(&mut self, interleaved: &[f32], out: &mut Vec<i16>) {
        for frame in interleaved.chunks(self.channels) {
            let mono = frame.iter().sum::<f32>() / frame.len() as f32;
            self.last = mono;
            self.sum += f64::from(mono);
            self.count += 1;
            self.filled += u64::from(SAMPLE_RATE);
            while self.filled >= self.rate {
                let value = if self.count > 0 {
                    self.sum / f64::from(self.count)
                } else {
                    f64::from(self.last)
                };
                out.push((value.clamp(-1., 1.) * 32767.).round() as i16);
                self.filled -= self.rate;
                self.sum = 0.;
                self.count = 0;
            }
        }
    }
}

/// How long `samples` at [`SAMPLE_RATE`] last.
pub fn length(samples: usize) -> Duration {
    Duration::from_secs_f64(samples as f64 / f64::from(SAMPLE_RATE))
}

pub(crate) const WAV_HEADER: usize = 44;

/// Duration of our own finished recording. The last microphone samples can
/// arrive after the recording timer was drawn, just before the person stops it.
pub fn recorded_length(wav: &[u8]) -> Duration {
    length(wav.len().saturating_sub(WAV_HEADER) / size_of::<i16>())
}

/// `samples` as a WAV file: 16-bit PCM, mono, at `rate`.
pub fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(WAV_HEADER + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    // PCM, one channel.
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 2).to_le_bytes());
    // Two bytes a frame, 16 bits a sample.
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}
