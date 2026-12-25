//! Loads and saves the Input settings on this computer, without using the
//! daemon: what each key that sends from a chat's message box does while
//! a reply runs, and the microphone voice input records from.

use std::path::Path;

use alfonso_core::input::{Input, KeyChoice, SendKey};

use super::{App, Options};

/// The person's saved choices, or the defaults for the design sample,
/// which shows how the app comes rather than this computer's choices.
pub(super) fn initial(options: &Options, path: Option<&Path>) -> Input {
    if options.sample {
        return Input::default();
    }
    path.map_or_else(Input::default, Input::read)
}

impl App {
    /// Sets what `key` does while a reply runs, and saves it.
    pub(crate) fn pick_send_key(&mut self, key: SendKey, choice: KeyChoice) {
        let input = self.input.with(key, choice);
        self.pick_input(input);
    }

    /// Sets the microphone voice input records from, None for the system's
    /// default input, and saves it.
    pub(crate) fn pick_microphone(&mut self, device: Option<String>) {
        let input = Input {
            microphone: device,
            ..(*self.input).clone()
        };
        self.pick_input(input);
    }

    fn pick_input(&mut self, input: Input) {
        // An unchanged value is not written: a write builds again every
        // pane that reads the choices.
        if input == *self.input {
            return;
        }
        self.save_input(&input);
        *self.input = input;
    }

    /// The choices belong to the person on this computer, shared by every
    /// window; a run that only looks keeps them unsaved.
    fn save_input(&self, input: &Input) {
        if self.run.looks_only() || self.windows.iter().any(|window| window.gate.looks_only()) {
            return;
        }
        let Some(path) = self.input_path.as_ref() else {
            return;
        };
        let bytes = serde_json::to_vec(input).expect("the input choices serialize");
        self.saves.save(path, bytes);
    }
}
