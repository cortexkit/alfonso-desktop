//! Pictures of the question before the app closes, and before one of several
//! windows does.

use alfonso_core::app_update::Unfinished;

use super::{Dialog, Opened, What};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("close-alfonso", |s| {
        let unfinished = vec![
            Unfinished::Recording,
            Unfinished::Settings,
            Unfinished::Loading {
                place: "Chat with Rowan".into(),
                count: 1,
            },
            Unfinished::Form,
        ];
        question(s, What::App, unfinished);
    }),
    ("close-window", |s| {
        question(
            s,
            What::Window,
            vec![Unfinished::Loading {
                place: "Quick session “Trip”".into(),
                count: 2,
            }],
        );
    }),
];

/// The app's question over what the window shows.
#[cfg(any(feature = "tooling", test))]
pub(in crate::dialog) fn over(s: &mut App, unfinished: Vec<Unfinished>) {
    question(s, What::App, unfinished);
}

fn question(s: &mut App, what: What, unfinished: Vec<Unfinished>) {
    let opened = Opened {
        what,
        quits: false,
        unfinished,
    };
    let window = s.windows.first_id();
    s.cover_with_reader(window, Dialog::CloseAlfonso(Box::new(opened)), None);
}
