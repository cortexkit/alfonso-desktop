//! macOS's side of voice input: the system's permission for the microphone
//! and for speech recognition, the on-device speech recognizer that turns a
//! recording into text on this Mac, and the privacy settings pages.
//!
//! The Speech and AVFoundation frameworks are loaded when first used, so the
//! app starts as before on a Mac that never records.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::{Arc, Mutex};

use alfonso_core::voice::{End, Outcome};
use block2::RcBlock;
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{class, msg_send};

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

const RTLD_LAZY: c_int = 1;

/// Loads a system framework once and answers its handle.
fn framework(path: &'static CStr) -> Option<*mut c_void> {
    // SAFETY: a system framework's path, loaded lazily; dlopen of an
    // already loaded image only answers its handle.
    let handle = unsafe { dlopen(path.as_ptr(), RTLD_LAZY) };
    (!handle.is_null()).then_some(handle)
}

fn speech_framework() -> bool {
    framework(c"/System/Library/Frameworks/Speech.framework/Speech").is_some()
}

/// Whether the system lets the app use a device or service, or will ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    Granted,
    Undecided,
    Refused,
}

/// Whether the app's bundle says why it asks for the microphone and, with
/// `speech`, for speech recognition. macOS ends an app that asks without
/// saying why, so a bundle without the words records nothing.
pub(crate) fn says_why(speech: bool) -> bool {
    let keys: &[&str] = if speech {
        &[
            "NSMicrophoneUsageDescription",
            "NSSpeechRecognitionUsageDescription",
        ]
    } else {
        &["NSMicrophoneUsageDescription"]
    };
    autoreleasepool(|_| {
        // SAFETY: NSBundle's main bundle and its info dictionary lookups
        // with a valid NSString key.
        unsafe {
            let bundle: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
            if bundle.is_null() {
                return false;
            }
            keys.iter().all(|key| {
                let key = ns_string(key);
                let value: *mut AnyObject = msg_send![bundle, objectForInfoDictionaryKey: &*key];
                !value.is_null()
            })
        }
    })
}

/// AVFoundation's media type for audio, from the framework itself.
fn audio_media_type() -> Option<*mut AnyObject> {
    let handle = framework(c"/System/Library/Frameworks/AVFoundation.framework/AVFoundation")?;
    // SAFETY: AVMediaTypeAudio is an exported `NSString *const`.
    unsafe {
        let symbol = dlsym(handle, c"AVMediaTypeAudio".as_ptr()) as *const *mut AnyObject;
        (!symbol.is_null()).then(|| *symbol)
    }
}

/// Whether the app may record from the microphone.
pub(crate) fn microphone() -> Access {
    let Some(audio) = audio_media_type() else {
        return Access::Refused;
    };
    let Some(device) = AnyClass::get(c"AVCaptureDevice") else {
        return Access::Refused;
    };
    // SAFETY: a class method taking AVFoundation's own media type.
    let status: isize = unsafe { msg_send![device, authorizationStatusForMediaType: audio] };
    match status {
        0 => Access::Undecided,
        3 => Access::Granted,
        _ => Access::Refused,
    }
}

/// Asks the person, through the system, to let the app record. `answer`
/// runs on a thread of the system's with whether they did.
pub(crate) fn ask_microphone(answer: impl FnOnce(bool) + Send + 'static) {
    let (Some(audio), Some(device)) = (audio_media_type(), AnyClass::get(c"AVCaptureDevice"))
    else {
        return answer(false);
    };
    let answer = once(answer);
    let completion = RcBlock::new(move |granted: Bool| answer(granted.as_bool()));
    // SAFETY: the system copies the block and calls it once.
    unsafe {
        let _: () =
            msg_send![device, requestAccessForMediaType: audio, completionHandler: &*completion];
    }
}

fn recognizer_class() -> Option<&'static AnyClass> {
    if !speech_framework() {
        return None;
    }
    AnyClass::get(c"SFSpeechRecognizer")
}

/// Whether the app may use the system's speech recognizer.
pub(crate) fn speech() -> Access {
    let Some(class) = recognizer_class() else {
        return Access::Refused;
    };
    // SAFETY: a class method with no arguments.
    let status: isize = unsafe { msg_send![class, authorizationStatus] };
    match status {
        0 => Access::Undecided,
        3 => Access::Granted,
        _ => Access::Refused,
    }
}

/// Asks the person, through the system, to let the app use the speech
/// recognizer. `answer` runs on a thread of the system's.
pub(crate) fn ask_speech(answer: impl FnOnce(bool) + Send + 'static) {
    let Some(class) = recognizer_class() else {
        return answer(false);
    };
    let answer = once(answer);
    let handler = RcBlock::new(move |status: isize| answer(status == 3));
    // SAFETY: the system copies the block and calls it once.
    unsafe {
        let _: () = msg_send![class, requestAuthorization: &*handler];
    }
}

/// A speech recognizer for the person's language that recognizes on this
/// Mac, with that language as a tag such as `en-US`; none where the system has no
/// such recognizer.
pub(crate) fn recognizer() -> Option<(Retained<AnyObject>, String)> {
    let class = recognizer_class()?;
    autoreleasepool(|_| {
        // SAFETY: SFSpeechRecognizer's designated initializer for the
        // current locale, and its plain properties.
        unsafe {
            let allocated: Allocated<AnyObject> = msg_send![class, alloc];
            let recognizer: Option<Retained<AnyObject>> = msg_send![allocated, init];
            let recognizer = recognizer?;
            let on_device: bool = msg_send![&*recognizer, supportsOnDeviceRecognition];
            if !on_device {
                return None;
            }
            let locale: *mut AnyObject = msg_send![&*recognizer, locale];
            if locale.is_null() {
                return None;
            }
            let identifier: *mut AnyObject = msg_send![locale, localeIdentifier];
            let language = rust_string(identifier)?.replace('_', "-");
            Some((recognizer, language))
        }
    })
}

/// Turns `wav` into text on this Mac, with `words` (the Alfonso's word
/// list) as phrases to favour. `done` runs once, on a thread of the
/// system's, with the outcome.
pub(crate) fn transcribe(
    wav: &[u8],
    words: &[String],
    done: impl FnOnce(Outcome) + Send + 'static,
) {
    let done = once(done);
    let Some((recognizer, _)) = recognizer() else {
        alfonso_core::log_line!("voice: this Mac's speech recognizer isn't available");
        return done(Outcome::Ended(End::Failed));
    };
    // The recognizer reads a file; the recording lives there only until it
    // has been read.
    let path = std::env::temp_dir().join(format!(
        "alfonso-voice-{}-{}.wav",
        std::process::id(),
        NEXT_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if let Err(error) = std::fs::write(&path, wav) {
        alfonso_core::log_line!(
            "voice: the recording couldn't be written for the recognizer: {error}"
        );
        return done(Outcome::Ended(End::Failed));
    }
    let removed = path.clone();
    let finish = Arc::new(Mutex::new(Some(move |outcome: Outcome| {
        let _ = std::fs::remove_file(&removed);
        done(outcome);
    })));
    // The recognizer, its request and task stay alive until the handler's
    // last call, which lets them go.
    let kept: Arc<Mutex<Vec<Retained<AnyObject>>>> = Arc::default();
    let held = kept.clone();
    let finished = finish.clone();
    let handler = RcBlock::new(move |result: *mut AnyObject, error: *mut AnyObject| {
        // SAFETY: the system hands a live result or error for the call.
        let outcome = unsafe { outcome_of(result, error) };
        if let Some(outcome) = outcome
            && let Some(finish) = finished.lock().unwrap_or_else(|e| e.into_inner()).take()
        {
            finish(outcome);
            held.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    });
    let started = autoreleasepool(|_| {
        // SAFETY: SFSpeechURLRecognitionRequest's initializer with a file
        // URL, its plain setters, and the recognizer's task method.
        unsafe {
            let path_text = ns_string(&path.to_string_lossy());
            let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: &*path_text];
            let request_class = AnyClass::get(c"SFSpeechURLRecognitionRequest")?;
            let allocated: Allocated<AnyObject> = msg_send![request_class, alloc];
            let request: Option<Retained<AnyObject>> = msg_send![allocated, initWithURL: url];
            let request = request?;
            let _: () = msg_send![&*request, setRequiresOnDeviceRecognition: true];
            let _: () = msg_send![&*request, setShouldReportPartialResults: false];
            let strings: Vec<Retained<AnyObject>> =
                words.iter().map(|word| ns_string(word)).collect();
            let pointers: Vec<*const AnyObject> = strings.iter().map(Retained::as_ptr).collect();
            let list: *mut AnyObject = msg_send![class!(NSArray), arrayWithObjects: pointers.as_ptr(), count: pointers.len()];
            let _: () = msg_send![&*request, setContextualStrings: list];
            // Answers come on a queue of their own, not the window's thread.
            let queue: Retained<AnyObject> = msg_send![class!(NSOperationQueue), new];
            let _: () = msg_send![&*recognizer, setQueue: &*queue];
            let task: Option<Retained<AnyObject>> = msg_send![&*recognizer, recognitionTaskWithRequest: &*request, resultHandler: &*handler];
            let task = task?;
            kept.lock().unwrap_or_else(|e| e.into_inner()).extend([
                recognizer.clone(),
                request,
                queue,
                task,
            ]);
            Some(())
        }
    });
    if started.is_none()
        && let Some(finish) = finish.lock().unwrap_or_else(|e| e.into_inner()).take()
    {
        alfonso_core::log_line!("voice: this Mac's speech recognizer didn't start");
        finish(Outcome::Ended(End::Failed));
    }
}

static NEXT_FILE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// What one call of the recognizer's handler means: the final text, no
/// speech, a failure, or nothing yet.
///
/// # Safety
/// `result` and `error` are null or live objects of their kinds.
unsafe fn outcome_of(result: *mut AnyObject, error: *mut AnyObject) -> Option<Outcome> {
    unsafe {
        if !error.is_null() {
            let code: isize = msg_send![error, code];
            let domain: *mut AnyObject = msg_send![error, domain];
            let domain = rust_string(domain).unwrap_or_default();
            // The recognizer's own "no speech detected".
            if code == 1110 {
                return Some(Outcome::Ended(End::NoSpeech));
            }
            alfonso_core::log_line!("voice: this Mac's speech recognizer failed: {domain} {code}");
            return Some(Outcome::Ended(End::Failed));
        }
        if result.is_null() {
            return None;
        }
        let last: bool = msg_send![result, isFinal];
        if !last {
            return None;
        }
        let best: *mut AnyObject = msg_send![result, bestTranscription];
        if best.is_null() {
            return Some(Outcome::Ended(End::NoSpeech));
        }
        let text: *mut AnyObject = msg_send![best, formattedString];
        Some(Outcome::Text(rust_string(text).unwrap_or_default()))
    }
}

/// Opens System Settings at the privacy page `end` names.
pub(crate) fn open_settings(end: End) {
    open_privacy_page(match end {
        End::SpeechOff => "Privacy_SpeechRecognition",
        _ => "Privacy_Microphone",
    });
}

/// Opens System Settings at the Privacy & Security page `page` names, such
/// as "Privacy_Microphone".
pub(crate) fn open_privacy_page(page: &str) {
    let address = format!("x-apple.systempreferences:com.apple.preference.security?{page}");
    autoreleasepool(|_| {
        // SAFETY: NSURL from a valid string, opened by the shared workspace.
        unsafe {
            let text = ns_string(&address);
            let url: *mut AnyObject = msg_send![class!(NSURL), URLWithString: &*text];
            if url.is_null() {
                return;
            }
            let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let _: bool = msg_send![workspace, openURL: url];
        }
    });
}

fn ns_string(text: &str) -> Retained<AnyObject> {
    let text = CString::new(text.replace('\0', "")).unwrap_or_default();
    // SAFETY: NSString's initializer with a NUL-terminated UTF-8 string.
    unsafe {
        let allocated: Allocated<AnyObject> = msg_send![class!(NSString), alloc];
        msg_send![allocated, initWithUTF8String: text.as_ptr()]
    }
}

/// # Safety
/// `string` is null or a live NSString.
unsafe fn rust_string(string: *mut AnyObject) -> Option<String> {
    if string.is_null() {
        return None;
    }
    unsafe {
        let utf8: *const c_char = msg_send![string, UTF8String];
        (!utf8.is_null()).then(|| CStr::from_ptr(utf8).to_string_lossy().into_owned())
    }
}

/// `f` as a closure a block can call more than once, running `f` the first
/// time only.
fn once<T>(f: impl FnOnce(T) + Send + 'static) -> impl Fn(T) + Send + Sync + 'static {
    let f = Mutex::new(Some(f));
    move |value| {
        if let Some(f) = f.lock().unwrap_or_else(|e| e.into_inner()).take() {
            f(value);
        }
    }
}
