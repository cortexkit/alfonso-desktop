//! Link states for pictures, without a daemon.

use std::path::PathBuf;

use alfonso_core::model::Model;
use alfonso_core::stack::Here;
use alfonso_core::wire::Link;
use alfonso_core::wire::recognition::trust::{Approval, Outcome};
use alfonso_core::wire::recognition::{Cdhash, FileIdentity, Recovery, RunningProgram};
use alfonso_core::wire::reconnect::outage::Stage;

use super::no_link::Absence;
use super::recovery::TrustCommand;
#[cfg(any(feature = "tooling", test))]
use super::recovery::restarted;
use crate::state::App;

/// CortexKit's service restarted, and something of the person's keeps this
/// copy from opening itself again.
#[cfg(any(feature = "tooling", test))]
pub(crate) const RESTARTED: &[crate::Scene] = &[
    ("restarted-recovery-page", |s| {
        s.data.recognised = true;
        installed(s);
    }),
    ("restarted-form", |s| {
        s.show_view_keyed("Fleet");
        crate::dialog::new_room::open(s, crate::state::SCENE);
        restarted::scene(s);
    }),
    ("restarted-form-elsewhere", |s| {
        crate::panes::projects::scene(s, "adding");
        s.show_view_keyed("Fleet");
        restarted::scene(s);
    }),
    ("restarted-recording", |s| {
        crate::dialog::restart::scenes::record(s);
        s.show_view_keyed("Fleet");
        restarted::scene(s);
    }),
    ("restarted-update", |s| {
        use crate::dialog::update::scenes::{RESTARTING, RUN, run};
        run(s, RUN, RESTARTING, None, &[]);
        s.show_view_keyed("Fleet");
        restarted::scene(s);
    }),
    ("restarted-three", |s| {
        crate::dialog::restart::scenes::record(s);
        let agent = crate::rail::order(&s.model, None)[0].id.clone();
        let file = alfonso_core::attachments::stage("notes.txt", b"Notes".to_vec());
        if let (Ok(file), Some(held)) = (file, s.composer_mut(&agent)) {
            held.files_mut().staged.push(file);
        }
        crate::panes::projects::scene(s, "adding");
        s.show_view_keyed("Fleet");
        restarted::scene(s);
    }),
    ("restarted-soon", |s| {
        s.show_view_keyed("Fleet");
        restarted::scene_asked(s);
    }),
    ("restarted-settings", |s| {
        crate::panes::settings::scene(s, crate::panes::settings::Scene::Changed);
        restarted::scene(s);
    }),
    ("restarted-budgets", |s| {
        use crate::panes::analytics::budgets_scenes::{State, approved};
        approved(s, State::Draft);
        restarted::scene(s);
    }),
];
#[cfg(not(any(feature = "tooling", test)))]
pub(crate) const RESTARTED: &[crate::Scene] = &[];

/// The build hash and the place on the disk the page shows in these scenes.
const CDHASH: &str = "3f9a61c27d04b8e53f9a61c27d04b8e53f9a61c2";
const BUNDLE: &str = "/Users/ada/Applications/Alfonso.app";
/// A place whose command is longer than the page is wide.
const LONG_BUNDLE: &str = "/Users/ada/Library/Developer/Xcode/DerivedData/alfonso-desktop-bqhzkvdjtnaexwfmcgoyplrsuidk/Build/Products/Release-with-debug-symbols/Alfonso for Ada's second computer.app";

fn startup(s: &mut App, link: Link) {
    *s.model = Model::live(s.model.now, Vec::new(), Default::default());
    *s.connection_scene = true;
    *s.data.link = link;
}

/// The first try is out for longer than an ordinary start takes.
pub fn connecting(s: &mut App) {
    startup(s, Link::Connecting);
    *s.outage = Absence::fixed(Stage::Said);
}

/// A connection that was made broke and stayed away.
pub(crate) const BROKE: &[crate::Scene] = &[
    ("link-broke", |s| broke(s, Stage::Said)),
    ("link-broke-long", |s| broke(s, Stage::Overdue)),
];

fn broke(s: &mut App, stage: Stage) {
    startup(
        s,
        Link::Connected {
            modules: 12,
            ready: 12,
        },
    );
    s.data
        .health
        .connection_changed(subc_client_rs::ConnectionState::Dropped);
    *s.outage = Absence::fixed(stage);
}

pub fn unavailable(s: &mut App) {
    *s.outage = Absence::fixed(Stage::Said);
    startup(s, Link::Unavailable("CortexKit did not accept the connection: the local connection information was found, but the service didn't answer before the connection timed out. It may still be starting after this computer restarted or updating the modules that run your Fonsos.".into()));
}

/// The first frame on a computer whose files say CortexKit isn't set up,
/// while the first try to connect is still out: the welcome. The files'
/// word is set here in memory; a scene looks at no file.
pub fn hinted(s: &mut App, here: Here) {
    connecting(s);
    *s.data.stack_hint = here;
}

/// Subconscious answered but doesn't recognise this copy, a development
/// build that can be trusted from a terminal.
pub fn untrusted(s: &mut App) {
    untrusted_at(s, BUNDLE, false);
}

pub fn untrusted_long_path(s: &mut App) {
    untrusted_at(s, LONG_BUNDLE, false);
}

/// The same build where Subconscious can be asked to trust it: before a press,
/// while the person decides, and after each end that leaves its own words.
/// Their buttons do nothing, as there is no connection behind a scene.
pub(crate) const TRUST: &[crate::Scene] = &[
    ("trust-build", |s| untrusted_at(s, BUNDLE, true)),
    ("trust-build-waiting", |s| {
        untrusted_at(s, BUNDLE, true);
        s.data.trust.begin();
    }),
    ("trust-build-trusted", |s| tried(s, Outcome::Trusted)),
    ("trust-build-replaced", |s| tried(s, Outcome::Replaced)),
    ("trust-build-too-long", |s| tried(s, Outcome::TookTooLong)),
    ("trust-build-not-you", |s| tried(s, Outcome::CannotConfirm)),
    ("trust-build-not-you-long-path", |s| {
        untrusted_at(s, LONG_BUNDLE, true);
        ended(s, Outcome::CannotConfirm);
    }),
    ("trust-build-busy", |s| tried(s, Outcome::Busy)),
    ("trust-build-not-here", |s| tried(s, Outcome::CannotApprove)),
    ("trust-build-no-answer", |s| tried(s, Outcome::Unanswered)),
];

fn tried(s: &mut App, outcome: Outcome) {
    untrusted_at(s, BUNDLE, true);
    ended(s, outcome);
}

fn ended(s: &mut App, outcome: Outcome) {
    let mut approval = Approval::default();
    approval.begin();
    approval.ended(outcome);
    *s.data.trust = approval;
}

fn untrusted_at(s: &mut App, bundle: &str, can_ask: bool) {
    // The picture's program is on no disk: every look at it finds one file.
    fn same(_: &std::path::Path) -> Option<FileIdentity> {
        Some(FileIdentity {
            device: 1,
            file: 2,
            size: 3,
            modified: (4, 5),
        })
    }
    let program = PathBuf::from(bundle).join("Contents/MacOS/alfonso-desktop");
    *s.trust_command = TrustCommand::of(RunningProgram::remember_as(program, same), same);
    startup(
        s,
        Link::Recovery(Recovery::Untrusted {
            cdhash: Cdhash::read(CDHASH).expect("forty hexadecimal digits"),
            can_ask,
        }),
    );
}

/// The installed copy is ready to open in place of this one.
pub fn installed(s: &mut App) {
    startup(s, Link::Recovery(Recovery::Installed));
}

/// Nothing more helpful is known of this build than its hash.
pub fn unchecked(s: &mut App) {
    startup(
        s,
        Link::Recovery(Recovery::Unchecked {
            cdhash: Cdhash::read(CDHASH),
        }),
    );
}

pub fn unchecked_without_build(s: &mut App) {
    startup(s, Link::Recovery(Recovery::Unchecked { cdhash: None }));
}
