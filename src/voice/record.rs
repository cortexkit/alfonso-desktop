//! The microphone, while a voice message records: its audio, turned into
//! the recording's 16 kHz mono samples as it arrives, and the level of each
//! tenth of a second for the strip's bars.
//!
//! The audio library (cpal) runs on macOS and Windows. A stream runs on a
//! thread of its own, which keeps the stream there for its whole life: some
//! systems' streams may not move between threads.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use alfonso_core::voice::{self, End, Resampler};

use rune::Waker;

/// What the microphone has given so far, shared with its thread.
#[derive(Default)]
#[cfg_attr(
    not(any(target_os = "macos", windows, test)),
    allow(
        dead_code,
        reason = "Linux records nothing until its build machines carry the audio headers"
    )
)]
pub(crate) struct Captured {
    /// The recording: mono, 16-bit, at [`voice::SAMPLE_RATE`].
    samples: Vec<i16>,
    /// Levels of whole bars not yet taken by the window.
    levels: Vec<f32>,
    /// Where the next bar starts in `samples`.
    bar_from: usize,
    /// Why the microphone couldn't record, once that is known.
    failed: Option<End>,
    resampler: Option<Resampler>,
}

impl Captured {
    /// Adds frames as the microphone delivers them: interleaved, each value
    /// -1 to 1, at `rate` with `channels`. Returns whether a bar completed,
    /// when the window is worth waking. Audio past the longest recording is
    /// not kept.
    #[cfg_attr(
        not(any(target_os = "macos", windows, test)),
        allow(
            dead_code,
            reason = "Linux records nothing until its build machines carry the audio headers"
        )
    )]
    pub(crate) fn push(&mut self, frames: &[f32], rate: u32, channels: usize) -> bool {
        let resampler = self
            .resampler
            .get_or_insert_with(|| Resampler::new(rate, channels));
        let longest = (voice::LONGEST.as_secs() * u64::from(voice::SAMPLE_RATE)) as usize;
        if self.samples.len() >= longest {
            return false;
        }
        resampler.push(frames, &mut self.samples);
        self.samples.truncate(longest);
        let bar = (voice::BAR_SPAN.as_millis() as usize) * voice::SAMPLE_RATE as usize / 1000;
        let mut completed = false;
        while self.samples.len() >= self.bar_from + bar {
            let level = voice::level(&self.samples[self.bar_from..self.bar_from + bar]);
            self.levels.push(level);
            self.bar_from += bar;
            completed = true;
        }
        completed || self.samples.len() >= longest
    }

    fn fail(&mut self, end: End) {
        self.failed.get_or_insert(end);
    }
}

/// What the window takes from the microphone at a poll.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Taken {
    pub(crate) heard: Duration,
    pub(crate) levels: Vec<f32>,
    pub(crate) failed: Option<End>,
}

/// A microphone recording. Dropping it stops the microphone.
pub(crate) struct Recorder {
    captured: Arc<Mutex<Captured>>,
    /// Ends the stream's thread when dropped, or when sent to.
    stop: Option<std::sync::mpsc::Sender<()>>,
}

impl Recorder {
    /// A recorder no microphone feeds, for tests and pictures: what it
    /// records is pushed into [`Recorder::captured`].
    pub(crate) fn detached() -> Self {
        Self {
            captured: Arc::default(),
            stop: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn captured(&self) -> &Arc<Mutex<Captured>> {
        &self.captured
    }

    /// The new levels, how long the recording is, and whether it failed.
    pub(crate) fn take(&self) -> Taken {
        let mut captured = self.captured.lock().unwrap_or_else(|e| e.into_inner());
        Taken {
            heard: voice::length(captured.samples.len()),
            levels: std::mem::take(&mut captured.levels),
            failed: captured.failed.clone(),
        }
    }

    /// Stops the microphone and keeps what it recorded.
    pub(crate) fn finish(mut self) -> Vec<i16> {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let mut captured = self.captured.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut captured.samples)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

/// Starts recording from the input device named `device`, or the system's
/// default when it is `None` or gone. `wake` wakes the window's poll as
/// audio arrives and when the microphone fails.
#[cfg(any(target_os = "macos", windows))]
pub(crate) fn start(device: Option<String>, wake: Option<Waker>) -> Recorder {
    let captured: Arc<Mutex<Captured>> = Arc::default();
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let shared = captured.clone();
    let spawned = std::thread::Builder::new()
        .name("voice-microphone".into())
        .spawn(move || run(device.as_deref(), &shared, wake.as_ref(), &stopped));
    if let Err(error) = spawned {
        alfonso_core::log_line!("voice: the microphone's thread didn't start: {error}");
        captured
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fail(End::Failed);
    }
    Recorder {
        captured,
        stop: Some(stop),
    }
}

/// Where the app doesn't record yet (Linux, until its build machines carry
/// the audio headers), nothing starts; the microphone isn't offered there.
#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn start(_device: Option<String>, wake: Option<Waker>) -> Recorder {
    let recorder = Recorder::detached();
    recorder
        .captured
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .fail(End::Failed);
    if let Some(wake) = wake {
        wake();
    }
    recorder
}

#[cfg(any(target_os = "macos", windows))]
fn run(
    device: Option<&str>,
    captured: &Arc<Mutex<Captured>>,
    wake: Option<&Waker>,
    stopped: &std::sync::mpsc::Receiver<()>,
) {
    use cpal::traits::StreamTrait;

    let fail = |end: End| {
        captured.lock().unwrap_or_else(|e| e.into_inner()).fail(end);
        if let Some(wake) = wake {
            wake();
        }
    };
    let stream = match open(device, captured, wake) {
        Ok(stream) => stream,
        Err(end) => return fail(end),
    };
    if let Err(error) = stream.play() {
        alfonso_core::log_line!("voice: the microphone didn't start: {error}");
        return fail(ended(&error));
    }
    // Waits until the window stops the recording or drops it.
    let _ = stopped.recv();
    drop(stream);
}

#[cfg(any(target_os = "macos", windows))]
fn open(
    device: Option<&str>,
    captured: &Arc<Mutex<Captured>>,
    wake: Option<&Waker>,
) -> Result<cpal::Stream, End> {
    use cpal::traits::{DeviceTrait, HostTrait};

    let host = cpal::default_host();
    let picked = device.and_then(|name| {
        host.input_devices().ok()?.find(|candidate| {
            candidate
                .description()
                .is_ok_and(|description| description.name() == name)
        })
    });
    if device.is_some() && picked.is_none() {
        alfonso_core::log_line!(
            "voice: the picked microphone is gone; recording from the system default"
        );
    }
    let Some(device) = picked.or_else(|| host.default_input_device()) else {
        alfonso_core::log_line!("voice: the system has no microphone");
        return Err(End::Failed);
    };
    let config = device.default_input_config().map_err(|error| {
        alfonso_core::log_line!("voice: the microphone has no usable format: {error}");
        ended(&error)
    })?;
    let (rate, channels) = (config.sample_rate(), usize::from(config.channels()));
    let format = config.sample_format();
    let stream_config = config.config();
    let errors = {
        let captured = captured.clone();
        let wake = wake.cloned();
        move |error: cpal::Error| {
            alfonso_core::log_line!("voice: the microphone stopped: {error}");
            captured
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .fail(ended(&error));
            if let Some(wake) = &wake {
                wake();
            }
        }
    };
    macro_rules! build {
        ($sample:ty, $to_f32:expr) => {{
            let captured = captured.clone();
            let wake = wake.cloned();
            let mut frames: Vec<f32> = Vec::new();
            device.build_input_stream::<$sample, _, _>(
                stream_config,
                move |data: &[$sample], _: &cpal::InputCallbackInfo| {
                    frames.clear();
                    frames.extend(data.iter().map($to_f32));
                    let woke = captured
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(&frames, rate, channels);
                    if woke && let Some(wake) = &wake {
                        wake();
                    }
                },
                errors,
                None,
            )
        }};
    }
    let built = match format {
        cpal::SampleFormat::F32 => build!(f32, |value: &f32| *value),
        cpal::SampleFormat::I16 => build!(i16, |value: &i16| f32::from(*value) / 32768.),
        cpal::SampleFormat::I32 => build!(i32, |value: &i32| *value as f32 / 2_147_483_648.),
        cpal::SampleFormat::U16 => {
            build!(u16, |value: &u16| (f32::from(*value) - 32768.) / 32768.)
        }
        other => {
            alfonso_core::log_line!(
                "voice: the microphone's format {other:?} isn't one the app reads"
            );
            return Err(End::Failed);
        }
    };
    built.map_err(|error| {
        alfonso_core::log_line!("voice: the microphone didn't open: {error}");
        ended(&error)
    })
}

/// What a microphone failure means for the strip: the system refusing the
/// app says how to turn access on; anything else couldn't record.
#[cfg(any(target_os = "macos", windows))]
fn ended(error: &cpal::Error) -> End {
    // Windows' audio service answers E_ACCESSDENIED when the microphone's
    // privacy setting is off for desktop apps.
    if error.kind() == cpal::ErrorKind::PermissionDenied || error.to_string().contains("0x80070005")
    {
        End::MicrophoneOff
    } else {
        End::Failed
    }
}
