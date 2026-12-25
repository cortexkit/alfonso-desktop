//! The recovery choice dialog's steps drawn from sample state, in a window
//! that only looks. The file names and words in the pictures open no vault.

use alfonso_core::sign_ins::passkey_file as passkey;
use alfonso_core::sign_ins::recovery::{Ids, Known};
use alfonso_core::sign_ins::recovery_choice::{File, Flow, Saved, Step, Way};
use alfonso_core::wire::recovery::{Words, decode_status};

use crate::dialog::recovery_choice;
use crate::panes::sign_ins::scenes::{Preview, show};
use crate::state::{App, SCENE};
use crate::system_passkey::{Scripted, System};

const KEY: &str = "98eb754175c8f03265af4994858466a0";
const EXPIRES: i64 = 1_796_914_320_000;
const FOLDER: &str = "iCloud Drive › CortexKit";
const NONE: &str =
    include_str!("../../../../fixtures/recovery-status-desktop-v1/status.no-key.json");
const KEPT: &str =
    include_str!("../../../../fixtures/recovery-status-desktop-v1/status.kept-agreeing.json");

fn ids() -> Ids {
    Ids {
        request_id: "00000000000000000000000000000001".into(),
        recovery_key_id: KEY.into(),
        expires_at_ms: EXPIRES,
    }
}

fn page(s: &mut App, passkey: bool, status: &str) {
    show(s, Preview::Rest);
    let recovery = &mut s.panes.sign_ins.recovery;
    recovery.known = Known {
        status: decode_status(Ok(status.as_bytes())).ok(),
        failure: None,
    };
    recovery.passkey = if passkey {
        System::scripted(Scripted::new([]))
    } else {
        System::none()
    };
}

pub(super) fn choose(s: &mut App, passkey: bool, checking: bool, notice: Option<&'static str>) {
    page(s, passkey, NONE);
    let mut flow = Flow::create(passkey);
    flow.step = Step::Choose { checking, notice };
    recovery_choice::open(s, SCENE, flow);
}

fn created(s: &mut App, way: Way, step: Step) {
    page(s, way == Way::Passkey, NONE);
    let mut flow = Flow::create(way == Way::Passkey);
    flow.prepared = Some(ids());
    flow.step = step;
    recovery_choice::open(s, SCENE, flow);
    let window = s.windows.id_of(SCENE);
    if let Some(opened) = recovery_choice::opened_mut(s, window) {
        opened.words = Words::from_text(super::scenes::PICTURE_WORDS);
    }
}

fn password(s: &mut App, first: &str, again: &str) {
    created(
        s,
        Way::Password,
        Step::Password {
            checking: false,
            notice: None,
        },
    );
    let window = s.windows.id_of(SCENE);
    if let Some(opened) = recovery_choice::opened_mut(s, window) {
        opened.password[0].text = first.into();
        opened.password[1].text = again.into();
    }
}

fn file(way: Way) -> File {
    File {
        way,
        name: match way {
            Way::Passkey => "cortexkit-recovery-98eb7541-3c0f19a2.ckrec",
            _ => "cortexkit-recovery-98eb7541-password.ckrec",
        }
        .into(),
        size: 1024,
    }
}

fn saved(way: Way, folder: &str) -> Saved {
    let file = file(way);
    Saved {
        path: std::path::Path::new(folder).join(&file.name),
        file,
        folder: folder.into(),
    }
}

fn saving(s: &mut App, way: Way) {
    created(
        s,
        way,
        Step::Save {
            file: file(way),
            choosing: false,
            notice: None,
        },
    );
}

fn kept(s: &mut App, way: Way, showing_words: bool) {
    created(
        s,
        way,
        Step::Saved {
            saved: saved(way, FOLDER),
            showing_words,
        },
    );
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("recovery-choice-choose", |s| choose(s, true, false, None)),
    ("recovery-choice-choose-linux", |s| {
        choose(s, false, false, None)
    }),
    ("recovery-choice-choose-checking", |s| {
        choose(s, true, true, None)
    }),
    ("recovery-choice-passkey-window", |s| {
        created(
            s,
            Way::Passkey,
            Step::Passkey(passkey::Step::Passkey {
                request: passkey::Request {
                    request_id: ids().request_id,
                    recovery_key_id: KEY.into(),
                    expires_at_ms: EXPIRES,
                },
            }),
        );
    }),
    ("recovery-choice-passkey-save", |s| saving(s, Way::Passkey)),
    ("recovery-choice-password", |s| {
        password(s, "picture-sample", "")
    }),
    ("recovery-choice-password-short", |s| {
        password(s, "picture!", "picture!")
    }),
    ("recovery-choice-password-differ", |s| {
        password(s, "picture-sample", "picture-fault")
    }),
    ("recovery-choice-password-save", |s| {
        saving(s, Way::Password)
    }),
    ("recovery-choice-kept-password", |s| {
        kept(s, Way::Password, false)
    }),
    ("recovery-choice-kept-passkey", |s| {
        kept(s, Way::Passkey, false)
    }),
    ("recovery-choice-kept-words-shown", |s| {
        kept(s, Way::Password, true)
    }),
    ("recovery-choice-confirming", |s| {
        created(
            s,
            Way::Password,
            Step::Confirming {
                saved: saved(Way::Password, FOLDER),
                sent_at_ms: EXPIRES - 10_000,
            },
        );
    }),
    ("recovery-choice-unsure", |s| {
        created(
            s,
            Way::Password,
            Step::Verify {
                saved: saved(Way::Password, FOLDER),
                sent_at_ms: EXPIRES - 10_000,
                refusal: None,
                restarting: false,
                notice: None,
            },
        );
    }),
    ("recovery-choice-not-kept", |s| {
        created(s, Way::Password, Step::NotKept { refusal: None });
    }),
    ("recovery-choice-kept-long-folder", |s| {
        created(
            s,
            Way::Password,
            Step::Saved {
                saved: saved(
                    Way::Password,
                    "OneDrive - Northwind Traders International Holdings › Engineering Department Shared Documents › Recovery files for every computer in the office",
                ),
                showing_words: true,
            },
        );
    }),
    ("recovery-password-file-saved", |s| {
        page(s, false, KEPT);
        if let Some(status) = &mut s.panes.sign_ins.recovery.known.status {
            status.password_file_made_at_ms =
                alfonso_core::wire::recovery::FileMade::At(1_800_000_000_002);
        }
        let mut flow = Flow::kept(KEY.into());
        flow.step = Step::Saved {
            saved: saved(Way::Password, FOLDER),
            showing_words: false,
        };
        recovery_choice::open(s, SCENE, flow);
    }),
];
