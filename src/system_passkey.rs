//! The system's own passkey window, which makes the passkey that opens a
//! passkey file (`alfonso_core::sign_ins::passkey_file`): a new passkey for
//! the relying party `recovery.cortexkit.io`, under a fresh random user
//! handle that is never stored, named for the recovery key, with its PRF run
//! over the vault's input. The same window opens a passkey file the person
//! chose, to take their other computers' recovery key
//! (`alfonso_core::sign_ins::key_import`): an existing passkey, the one the
//! file names, with its PRF run over the input in the file's header. The
//! window is the system's, so the app only asks and waits for one answer.
//!
//! macOS uses AuthenticationServices when this copy can make recovery
//! passkeys. Windows is not implemented yet, and Linux has no system
//! passkey a file can use, so neither offers the Passkey file strip nor a
//! passkey file as a source of the other computers' key.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use alfonso_core::sign_ins::key_import::Open;
use alfonso_core::sign_ins::passkey_file::{Ask, Made};
use alfonso_core::wire::recovery::passkey::PrfOutput;

#[cfg(any(target_os = "macos", test))]
mod decision;
#[cfg(target_os = "macos")]
mod mac;

/// Takes the passkey window's one answer, from any thread.
pub(crate) type Answer = Box<dyn FnOnce(Made) + Send>;

/// A system's way of making a recovery passkey.
pub(crate) trait SystemPasskey: Send + Sync {
    /// Opens the system's passkey window for `ask` and calls `answer` once
    /// with what it answered: the passkey and its PRF output, the window
    /// cancelled, a passkey app that gave no PRF output, or a failure with
    /// its reason for the log.
    fn make(&self, ask: Ask, answer: Answer);

    /// Opens the system's passkey window on the existing passkey `open`
    /// names, and only that one, and calls `answer` once with what it
    /// answered: the passkey's PRF output over the file's input, the window
    /// cancelled, a passkey app that gave no PRF output, or a failure with
    /// its reason for the log.
    fn open(&self, open: Open, answer: Answer);
}

/// The system passkey this computer has, if any.
#[derive(Clone)]
pub(crate) struct System(Option<Arc<dyn SystemPasskey>>);

impl Default for System {
    fn default() -> Self {
        #[cfg(target_os = "macos")]
        if mac::offered() {
            return Self(Some(Arc::new(mac::Mac)));
        }
        Self::none()
    }
}

impl System {
    /// No system passkey, as on Linux.
    pub(crate) fn none() -> Self {
        Self(None)
    }

    /// A system whose passkey code this copy of the app doesn't have, for
    /// the tests of how the dialog words a passkey window that can't open.
    #[cfg(test)]
    pub(crate) fn unbuilt() -> Self {
        Self(Some(Arc::new(Unbuilt)))
    }

    /// The scripted window, for tests and pictures.
    pub(crate) fn scripted(window: Arc<Scripted>) -> Self {
        Self(Some(window))
    }

    /// Whether this computer can make a recovery passkey at all, so the
    /// strip is offered.
    pub(crate) fn offered(&self) -> bool {
        self.0.is_some()
    }

    /// Asks the system's window for the passkey; with none, the answer is
    /// that this copy can't.
    pub(crate) fn make(&self, ask: Ask, answer: Answer) {
        match &self.0 {
            Some(system) => system.make(ask, answer),
            None => answer(Made::Failed("this computer has no system passkey".into())),
        }
    }

    /// Asks the system's window to open a passkey file with its passkey;
    /// with none, the answer is that this copy can't.
    pub(crate) fn open(&self, open: Open, answer: Answer) {
        match &self.0 {
            Some(system) => system.open(open, answer),
            None => answer(Made::Failed("this computer has no system passkey".into())),
        }
    }
}

/// A system without passkey code: every ask is answered at once with a
/// failure, which the dialog words as this copy of the app can't.
#[cfg(test)]
struct Unbuilt;

#[cfg(test)]
impl SystemPasskey for Unbuilt {
    fn make(&self, _: Ask, answer: Answer) {
        answer(Made::Failed(
            "this copy of the app has no system passkey code yet".into(),
        ));
    }

    fn open(&self, _: Open, answer: Answer) {
        answer(Made::Failed(
            "this copy of the app has no system passkey code yet".into(),
        ));
    }
}

/// What the scripted window answers next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Script {
    /// A passkey, with the vault's public test vector's credential id and PRF
    /// output (`fixtures/recovery-passkey-file-v1`), which open no real file.
    Made,
    Cancelled,
    NoPrf,
    #[cfg(test)]
    Failed,
    /// The window stays open until [`Scripted::release`].
    #[cfg(test)]
    Hold,
}

/// A passkey window that answers from a script, records what it was asked,
/// and opens nothing on the screen. Making a passkey and opening a file
/// take their answers from the one script, in the order asked.
#[derive(Default)]
pub(crate) struct Scripted {
    script: Mutex<VecDeque<Script>>,
    #[cfg(test)]
    asks: Mutex<Vec<Ask>>,
    #[cfg(test)]
    opens: Mutex<Vec<Open>>,
    held: Mutex<Option<Answer>>,
}

/// The public test vector's credential id.
pub(crate) const CREDENTIAL_ID: [u8; 5] = [0x00, 0x80, 0xff, 0x43, 0x4b];

impl Scripted {
    /// A window that answers each ask with the next of `script`, and holds
    /// any ask after the script runs out.
    pub(crate) fn new(script: impl IntoIterator<Item = Script>) -> Arc<Self> {
        Arc::new(Self {
            script: Mutex::new(script.into_iter().collect()),
            ..Self::default()
        })
    }

    /// Every ask so far, oldest first.
    #[cfg(test)]
    pub(crate) fn asks(&self) -> Vec<Ask> {
        self.asks.lock().unwrap().clone()
    }

    /// Every passkey file the window was asked to open, oldest first.
    #[cfg(test)]
    pub(crate) fn opens(&self) -> Vec<Open> {
        self.opens.lock().unwrap().clone()
    }

    /// Answers the ask the window holds with `script`. Returns whether one
    /// was held.
    #[cfg(test)]
    pub(crate) fn release(&self, script: Script) -> bool {
        self.release_with(scripted_answer(script))
    }

    #[cfg(test)]
    pub(crate) fn release_with(&self, made: Made) -> bool {
        let held = self.held.lock().unwrap().take();
        held.map(|answer| answer(made)).is_some()
    }
}

/// The answer `script` stands for.
pub(crate) fn scripted_answer(script: Script) -> Made {
    match script {
        Script::Made => Made::Made {
            credential_id: CREDENTIAL_ID.to_vec(),
            prf_output: PrfOutput::new((0x20..0x40).collect::<Vec<u8>>())
                .expect("the vector's output is a whole PRF output"),
        },
        Script::Cancelled => Made::Cancelled,
        Script::NoPrf => Made::NoPrf,
        #[cfg(test)]
        Script::Failed | Script::Hold => Made::Failed("scripted".into()),
    }
}

impl SystemPasskey for Scripted {
    fn make(&self, ask: Ask, answer: Answer) {
        #[cfg(test)]
        self.asks.lock().unwrap().push(ask);
        #[cfg(not(test))]
        drop(ask);
        self.answer(answer);
    }

    fn open(&self, open: Open, answer: Answer) {
        #[cfg(test)]
        self.opens.lock().unwrap().push(open);
        #[cfg(not(test))]
        drop(open);
        self.answer(answer);
    }
}

impl Scripted {
    /// Answers with the script's next answer, or holds the answer when the
    /// script says so or has run out.
    fn answer(&self, answer: Answer) {
        match self.script.lock().unwrap().pop_front() {
            #[cfg(test)]
            Some(Script::Hold) => *self.held.lock().unwrap() = Some(answer),
            None => *self.held.lock().unwrap() = Some(answer),
            Some(script) => answer(scripted_answer(script)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    fn ask() -> Ask {
        Ask {
            rp_id: "recovery.cortexkit.io",
            name: "CortexKit recovery 98eb7541".into(),
            user_handle: [1; 32],
            prf_input: vec![0x40; 32],
        }
    }

    fn answer_of(system: &System) -> Made {
        let (out, answer) = mpsc::channel();
        system.make(
            ask(),
            Box::new(move |made| {
                out.send(made).unwrap();
            }),
        );
        answer.try_recv().expect("answered at once")
    }

    #[test]
    fn a_system_without_passkey_code_says_this_copy_cant() {
        assert!(System::unbuilt().offered());
        assert!(matches!(answer_of(&System::unbuilt()), Made::Failed(_)));
        assert!(!System::none().offered());
        assert!(matches!(answer_of(&System::none()), Made::Failed(_)));
    }

    #[test]
    fn no_system_offers_a_passkey_file_before_its_passkey_code_exists() {
        assert!(!System::default().offered());
    }

    fn open() -> Open {
        Open {
            rp_id: "recovery.cortexkit.io",
            credential_id: CREDENTIAL_ID.to_vec(),
            prf_input: vec![0x40; 32],
        }
    }

    fn opened_by(system: &System) -> Option<Made> {
        let (out, answer) = mpsc::channel();
        system.open(
            open(),
            Box::new(move |made| {
                out.send(made).unwrap();
            }),
        );
        answer.try_recv().ok()
    }

    #[test]
    fn opening_a_passkey_file_answers_from_the_script_or_says_this_copy_cant() {
        assert!(matches!(opened_by(&System::none()), Some(Made::Failed(_))));
        assert!(matches!(
            opened_by(&System::unbuilt()),
            Some(Made::Failed(_))
        ));
        let window = Scripted::new([Script::Made, Script::Cancelled]);
        let system = System::scripted(window.clone());
        let Some(Made::Made { credential_id, .. }) = opened_by(&system) else {
            panic!("the file was opened");
        };
        assert_eq!(credential_id, CREDENTIAL_ID);
        assert!(matches!(opened_by(&system), Some(Made::Cancelled)));
        let (out, answer) = mpsc::channel();
        system.open(
            open(),
            Box::new(move |made| {
                out.send(made).unwrap();
            }),
        );
        assert!(answer.try_recv().is_err(), "held once the script runs out");
        assert!(window.release(Script::NoPrf));
        assert!(matches!(answer.try_recv(), Ok(Made::NoPrf)));
        assert_eq!(window.opens(), [open(), open(), open()]);
        assert!(window.asks().is_empty(), "no passkey was made");
    }

    #[test]
    fn the_scripted_window_answers_in_order_and_holds_when_told() {
        let window = Scripted::new([Script::Cancelled, Script::Hold]);
        let system = System::scripted(window.clone());
        assert!(matches!(answer_of(&system), Made::Cancelled));
        let (out, answer) = mpsc::channel();
        system.make(
            ask(),
            Box::new(move |made| {
                out.send(made).unwrap();
            }),
        );
        assert!(answer.try_recv().is_err(), "held open");
        assert!(window.release(Script::Made));
        let Ok(Made::Made { credential_id, .. }) = answer.try_recv() else {
            panic!("the passkey was made");
        };
        assert_eq!(credential_id, CREDENTIAL_ID);
        assert!(!window.release(Script::Made), "one answer per ask");
        assert_eq!(window.asks(), [ask(), ask()]);
    }
}
