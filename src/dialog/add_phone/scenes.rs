//! Pictures of adding a phone: the button in Computers with phones and with
//! none, and each step of the dialog. The code in them is made up and pairs
//! nothing.

use alfonso_core::account_login::Standing;
use alfonso_core::panes::computers::add_phone::attempt::{Attempt, Stage};
use alfonso_core::panes::computers::add_phone::{Over, Reason, Unconfirmed};
use alfonso_core::wire::computers::{Device, Proof};
use alfonso_core::wire::phone_code::{OpenRefusal, Purpose};
use rune::TextEdit;

use super::{Dialog, Opened};
use crate::panes::computers::{Storyboard, storyboard};
use crate::source::phone_code::Held;
use crate::state::App;
use crate::ui::qr::Code;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-no-account", |s| {
        empty(s, Standing::NotIn, "waiting")
    }),
    ("computers-no-account-dark", |s| {
        empty(s, Standing::NotIn, "waiting");
        s.pick_theme(alfonso_core::appearance::Theme::Dark);
    }),
    ("computers-reading-account", |s| {
        empty(s, joined(), "waiting")
    }),
    ("computers-account-ready", |s| empty(s, joined(), "synced")),
    ("add-phone-sign-in-first", |s| {
        cannot_open(s, OpenRefusal::NotInAccount)
    }),
    ("add-phone-not-ready", |s| {
        cannot_open(s, OpenRefusal::DeviceListMissing)
    }),
    ("add-phone-no-connection", |s| {
        cannot_open(s, OpenRefusal::NobodyCanConnect)
    }),
    ("add-phone-cannot-make-code", |s| {
        cannot_open(s, OpenRefusal::Failed(None))
    }),
    ("add-phone-no-answer", |s| {
        cannot_open(s, OpenRefusal::Unanswered)
    }),
    ("add-phone-waiting-for-devices", |s| {
        let held = Held::still(Attempt::at(Purpose::Add, Stage::Making), None);
        empty(s, joined(), "synced");
        show_dialog(s, held, "");
    }),
    ("add-phone-row", |s| phones(s, None)),
    ("add-phone-row-none", page),
    ("add-phone-row-unproven", |s| {
        phones(s, Some("unlocked"));
    }),
    ("add-phone-making", |s| dialog(s, Stage::Making, "")),
    ("add-phone-code", |s| code(s, false)),
    ("add-phone-code-stranger", |s| code(s, true)),
    ("add-phone-words", |s| words(s, "", None, false)),
    ("add-phone-words-typed", |s| {
        words(s, "river apple cloud lamp", None, false);
    }),
    ("add-phone-words-refused", |s| {
        let note = "This computer\u{2019}s check was declined. Nothing was added yet.";
        words(s, "river apple cloud lamp", Some(note), false);
    }),
    ("add-phone-words-already-paired", |s| {
        words(s, "", None, true);
    }),
    ("add-phone-pair-again", |s| {
        let stage = Stage::NotPaired {
            reason: Reason::NotAVerifiedPhone,
            name: phone(),
        };
        check(s, stage, "");
    }),
    ("add-phone-checking", |s| {
        let stage = Stage::Checking {
            name: phone(),
            until_ms: s.model.now + 105_000,
            note: None,
            already_paired: false,
        };
        dialog(s, stage, "river apple cloud lamp");
    }),
    ("add-phone-added", |s| added(s, None)),
    ("add-phone-unconfirmed", |s| {
        added(s, Some(Unconfirmed::Unlocked));
    }),
    ("add-phone-late", |s| {
        dialog(s, Stage::Over(Over::CodeRanOut), "");
    }),
    ("add-phone-mismatch", |s| {
        dialog(s, Stage::Over(Over::Mismatch), "");
    }),
    ("add-phone-gone", |s| {
        dialog(s, Stage::Over(Over::Gone), "");
    }),
    ("add-phone-row-no-proof", |s| {
        phones(s, None);
        if let Some(held) = s.data.computers.inventory.as_mut() {
            for phone in held.devices.iter_mut().filter(|one| one.class == "phone") {
                phone.pairing_release_build = Some(phone.platform.as_deref() != Some("ios"));
            }
        }
    }),
    ("add-phone-check-words", |s| {
        let stage = Stage::Words {
            name: phone(),
            until_ms: s.model.now + 105_000,
            note: None,
            already_paired: false,
        };
        check(s, stage, "river apple cloud lamp");
    }),
    ("add-phone-check-done", |s| {
        let stage = Stage::Added {
            name: phone(),
            unconfirmed: None,
        };
        check(s, stage, "");
    }),
];

fn phone() -> Option<String> {
    Some("Ada\u{2019}s iPhone".into())
}

/// Computers with no phone added yet.
fn page(s: &mut App) {
    storyboard(s, Storyboard::Rest);
    s.panes.computers.add_here =
        crate::source::account_login::Driver::pictured(Some(joined()), None);
    *s.data.adds_phones = true;
}

fn joined() -> Standing {
    Standing::In("sample-account".into())
}

fn empty(s: &mut App, here: Standing, registry: &str) {
    storyboard(
        s,
        if here == Standing::NotIn {
            Storyboard::Rest
        } else {
            Storyboard::Joined
        },
    );
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    s.panes.computers.add_here = crate::source::account_login::Driver::pictured(Some(here), None);
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices.clear();
        list.registry = registry.into();
    }
    if let Some(inventory) = &mut s.data.computers.inventory {
        inventory.devices.clear();
    }
    *s.data.adds_phones = true;
}

fn cannot_open(s: &mut App, why: OpenRefusal) {
    empty(s, joined(), "synced");
    show_dialog(
        s,
        Held::still(Attempt::at(Purpose::Add, Stage::CannotOpen(why)), None),
        "",
    );
}

/// Computers with two phones, of which this computer doesn't confirm one when
/// `refused` names why.
fn phones(s: &mut App, refused: Option<&str>) {
    page(s);
    let held = s
        .data
        .computers
        .inventory
        .as_mut()
        .expect("the page's list");
    let sample = held.devices[0].clone();
    let phone = |name: &str, platform: &str, fingerprint: &str| Device {
        fingerprint: fingerprint.repeat(4),
        name: Some(name.into()),
        platform: Some(platform.into()),
        class: "phone".into(),
        shares: Some(Vec::new()),
        pairing_release_build: Some(true),
        ..sample.clone()
    };
    held.devices
        .push(phone("Ada\u{2019}s iPhone", "ios", "b7e21c04"));
    held.devices.push(Device {
        proof: refused.map(|reason| Proof {
            state: "refused".into(),
            reason: Some(reason.into()),
        }),
        ..phone("Ada\u{2019}s Pixel", "android", "5d90ae37")
    });
}

fn dialog(s: &mut App, stage: Stage, typed: &str) {
    dialog_of(
        s,
        Held::still(Attempt::at(Purpose::Add, stage), None),
        typed,
    );
}

/// The same dialog for a phone that is there already.
fn check(s: &mut App, stage: Stage, typed: &str) {
    let purpose = Purpose::Check("b7e21c04".repeat(4));
    dialog_of(s, Held::still(Attempt::at(purpose, stage), None), typed);
}

fn dialog_of(s: &mut App, held: Held, typed: &str) {
    page(s);
    show_dialog(s, held, typed);
}

fn show_dialog(s: &mut App, held: Held, typed: &str) {
    *s.data.phone_code = held;
    let window = s.windows.first_id();
    s.open_dialog(
        window,
        Dialog::AddPhone(Box::new(Opened {
            words: TextEdit::new(typed),
            stands: Default::default(),
            checking_by_button: false,
        })),
    );
}

fn code(s: &mut App, stranger: bool) {
    // As long as a real one, with nothing real in it.
    let text = format!("ckpair:1/{}", "ExampleOnlyThisCodePairsNothing_".repeat(6));
    let code = Code::new(&text).expect("a text a code can hold");
    let stage = Stage::Code {
        until_ms: s.model.now + 272_000,
        stranger,
    };
    let held = Held::still(Attempt::at(Purpose::Add, stage), Some(code));
    dialog_of(s, held, "");
}

fn words(s: &mut App, typed: &str, note: Option<&str>, already_paired: bool) {
    let until_ms = s.model.now + 105_000;
    dialog(
        s,
        Stage::Words {
            name: phone(),
            until_ms,
            note: note.map(str::to_owned),
            already_paired,
        },
        typed,
    );
}

fn added(s: &mut App, unconfirmed: Option<Unconfirmed>) {
    let name = if unconfirmed.is_some() {
        Some("Ada\u{2019}s Pixel".into())
    } else {
        phone()
    };
    dialog(s, Stage::Added { name, unconfirmed }, "");
}
