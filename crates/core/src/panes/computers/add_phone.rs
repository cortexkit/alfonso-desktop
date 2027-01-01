//! Adding a phone to this computer: Alfonso draws a code, the person scans it
//! with the phone, types the four words the phone then shows, and this
//! computer checks that it's them. The four words never reach Alfonso from
//! Connected Devices, so typing them proves that the phone in the person's
//! hand is the one that used the code.

use subc_client_rs::CatalogList;

use crate::gate::Operation;
use crate::panes::projects::removal::served::serves;
use crate::phrases::capitalized;
use crate::wire::Op;
use crate::wire::computers::{Device, Proof};
use crate::wire::phone_code::{OpenRefusal, Purpose, Refusal, Write};

pub mod attempt;

/// The dialog's name, word for word as the phone names it.
const TITLE: &str = "Add a phone";
/// Its name for a phone that is there already and proves itself again.
const CHECK_TITLE: &str = "Check this phone again";
/// The button that opens it.
pub const OPEN: &str = "Add a phone\u{2026}";
/// In place of the list while no phone is added.
pub const NONE: &str = "No phone is added to this computer yet.";

pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close";
pub const DONE: &str = "Done";
const ADD: &str = "Add phone";
const CHECK: &str = "Check phone";
pub const NEW_CODE: &str = "New code";
pub const PAIR_AGAIN: &str = "Pair again";
pub const TRY_AGAIN: &str = "Try again";
pub const SIGN_IN: &str = "Sign in or create an account";
pub const SIGN_IN_COMMAND: &str = "Sign in to add a phone";
pub const SIGN_IN_TITLE: &str = "Sign in to add your phone and your other computers";
pub const SIGN_IN_WORDS: &str =
    "You then see all your Fonsos in one place and can back up your chats.";
pub const READING_ACCOUNT: &str = "Reading your account…";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Unknown,
    SignIn,
    Reading,
    Add,
}

/// A computer can offer a code only after its account list is ready.
pub fn availability(
    standing: Option<&crate::account_login::Standing>,
    listed: bool,
) -> Availability {
    use crate::account_login::Standing;
    match standing {
        Some(Standing::NotIn) => Availability::SignIn,
        Some(Standing::In(_)) if listed => Availability::Add,
        Some(Standing::In(_)) => Availability::Reading,
        _ => Availability::Unknown,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remedy {
    SignIn,
    Retry,
}

/// The words and the available next step after an unsuccessful open.
pub fn cannot_open(why: &OpenRefusal) -> (&'static str, &'static str, Option<Remedy>) {
    match why {
        OpenRefusal::NotInAccount => (
            "Sign in first",
            "A phone can be added once this computer is in your account.",
            Some(Remedy::SignIn),
        ),
        OpenRefusal::DeviceListMissing | OpenRefusal::NotReady => (
            "Not ready yet",
            "This computer hasn’t read your account’s devices yet. That takes a moment.",
            Some(Remedy::Retry),
        ),
        OpenRefusal::NobodyCanConnect => (
            "No connection",
            "No other device can reach this computer right now. Check its network.",
            Some(Remedy::Retry),
        ),
        OpenRefusal::Failed(_) => (
            "No code right now",
            "This computer couldn’t make a code.",
            None,
        ),
        OpenRefusal::Unanswered => (
            "No code right now",
            "CortexKit didn’t answer.",
            Some(Remedy::Retry),
        ),
    }
}

#[test]
fn the_phone_offer_requires_both_account_standing_and_a_synced_list() {
    use crate::account_login::Standing;

    assert_eq!(availability(None, false), Availability::Unknown);
    assert_eq!(availability(None, true), Availability::Unknown);
    assert_eq!(
        availability(Some(&Standing::NotIn), true),
        Availability::SignIn
    );
    let here = Standing::In("account".into());
    assert_eq!(availability(Some(&here), false), Availability::Reading);
    assert_eq!(availability(Some(&here), true), Availability::Add);
}

#[test]
fn a_code_that_cannot_open_shows_only_a_remedy_that_can_help() {
    for (why, title, action) in [
        (
            OpenRefusal::NotInAccount,
            "Sign in first",
            Some(Remedy::SignIn),
        ),
        (
            OpenRefusal::DeviceListMissing,
            "Not ready yet",
            Some(Remedy::Retry),
        ),
        (OpenRefusal::NotReady, "Not ready yet", Some(Remedy::Retry)),
        (
            OpenRefusal::NobodyCanConnect,
            "No connection",
            Some(Remedy::Retry),
        ),
        (OpenRefusal::Failed(None), "No code right now", None),
        (
            OpenRefusal::Unanswered,
            "No code right now",
            Some(Remedy::Retry),
        ),
    ] {
        let (shown, sentence, remedy) = cannot_open(&why);
        assert_eq!((shown, remedy), (title, action));
        assert!(sentence.ends_with('.'));
    }
}

pub const SCAN: &str = "Open Alfonso on the phone, sign in to the same account and scan this code.";
/// They find each other over the account, wherever they are. An Alfonso on the
/// phone from before that needs the same network.
pub const NETWORK: &str = "Both need to be online. If the phone can\u{2019}t reach this computer, \
     put them on the same network.";
pub const MAKING: &str = "Making a code\u{2026}";
pub const CODE_LABEL: &str = "The code to scan with the phone";
pub const WORDS: &str = "The four words";
pub const WORDS_HINT: &str = "Four words, with spaces between them";
pub const CHECKING: &str = "Verify it\u{2019}s you on this computer\u{2026}";
/// A device that isn't on the account tried the code.
pub const STRANGER: &str =
    "A device that isn\u{2019}t on your account tried this code. It was turned away.";

/// Whether this computer's Connected Devices offers all four operations the
/// dialog uses, as the module catalog lists them. An older one lacks some.
pub fn served(catalog: &CatalogList) -> bool {
    [
        Op::CallosumPhoneCodeOpen,
        Op::CallosumPhoneCodeWatch,
        Op::CallosumPhoneCodeConfirm,
        Op::CallosumPhoneCodeCancel,
    ]
    .into_iter()
    .all(|op| serves(catalog, op))
}

/// The operation the press that sends `write` must authorize at the input
/// gate. The typed words prove which phone it is, so they stay out of it:
/// the press sends them in the same step, and the window they are for
/// counts once.
pub fn operation(write: &Write, purpose: &Purpose) -> Operation {
    let choice = match purpose {
        Purpose::Add => "add",
        Purpose::Check(_) => "check",
    };
    let target = match write {
        Write::Open(Purpose::Add) => "phone".into(),
        Write::Open(Purpose::Check(fingerprint)) => fingerprint.clone(),
        Write::Confirm { window, .. } | Write::Cancel { window } => window.to_string(),
    };
    Operation {
        kind: write.op().name(),
        target,
        choice: choice.into(),
    }
}

/// How the phone is called before anything names it.
const UNNAMED: &str = "the phone";

/// Why a phone that is paired isn't confirmed. Only Android phones send a
/// proof, so an iPhone never has one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unconfirmed {
    Unlocked,
    NotHardware,
    Revoked,
    OtherApp,
    Invalid,
    /// This computer couldn't ask yet, and asks again by itself.
    ListTooOld,
    /// A reason from a later Connected Devices.
    Other,
}

impl Unconfirmed {
    pub fn read(reason: &str) -> Self {
        match reason {
            "unlocked" => Self::Unlocked,
            "not_hardware" => Self::NotHardware,
            "revoked" => Self::Revoked,
            "other_app" => Self::OtherApp,
            "invalid" => Self::Invalid,
            "list_too_old" => Self::ListTooOld,
            _ => Self::Other,
        }
    }

    /// None for a proof that was accepted, and for a state from a later
    /// Connected Devices, of which nothing can be said.
    pub fn of(proof: &Proof) -> Option<Self> {
        match proof.state.as_str() {
            "waiting" => Some(Self::ListTooOld),
            "refused" | "withdrawn" => {
                Some(Self::read(proof.reason.as_deref().unwrap_or_default()))
            }
            _ => None,
        }
    }

    /// The sentences are the phone's own, seen from this computer.
    pub fn words(self) -> &'static str {
        match self {
            Self::Unlocked => {
                "This phone\u{2019}s system protection is switched off (its bootloader is unlocked)."
            }
            Self::NotHardware => "This phone has no secure hardware that can confirm the app.",
            Self::Revoked => {
                "Google has withdrawn this phone\u{2019}s security key. A system update may bring a \
                 new one."
            }
            Self::OtherApp => {
                "This isn\u{2019}t the released version of Alfonso. Install Alfonso on the phone \
                 again from Google Play or cortexkit.io."
            }
            Self::Invalid => {
                "This computer couldn\u{2019}t accept this phone\u{2019}s proof. Pair it once more. \
                 If the same message comes again, this phone can\u{2019}t approve here."
            }
            Self::ListTooOld => {
                "This computer couldn\u{2019}t ask Google yet whether this phone\u{2019}s key is \
                 still valid. It checks again by itself as soon as it\u{2019}s online."
            }
            Self::Other => {
                "This computer couldn\u{2019}t confirm it and has no reason Alfonso knows."
            }
        }
    }
}

/// How an attempt ended without a phone added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// Nobody scanned the code in time.
    CodeRanOut,
    /// The words weren't typed in time.
    WordsLate,
    /// The words typed weren't the phone's.
    Mismatch,
    /// The phone's side ended it.
    Declined,
    /// No code could be made.
    NoCode,
    /// Nothing said how it ended, and the device list doesn't hold the
    /// phone as it would be had it gone through.
    Gone,
    /// Nothing said how it ended, and the device list couldn't be read.
    Unknown,
}

impl Over {
    pub fn new_code(self) -> bool {
        self != Self::NoCode
    }

    pub fn title(self, purpose: &Purpose) -> &'static str {
        match (self, purpose) {
            (Self::CodeRanOut, _) => "The code ran out",
            (Self::NoCode, _) => "No code right now",
            (Self::Unknown, Purpose::Add) => "Alfonso can\u{2019}t tell if the phone was added",
            (Self::Unknown, Purpose::Check(_)) => {
                "Alfonso can\u{2019}t tell if the phone was confirmed"
            }
            (_, Purpose::Add) => "The phone wasn\u{2019}t added",
            (_, Purpose::Check(_)) => "The phone wasn\u{2019}t confirmed",
        }
    }

    pub fn words(self, purpose: &Purpose) -> &'static str {
        match self {
            Self::CodeRanOut => "Nobody scanned it within five minutes. Nothing was added.",
            Self::WordsLate => "The four words weren\u{2019}t typed within two minutes.",
            Self::Mismatch => {
                "These aren\u{2019}t the words the phone showed. If you didn\u{2019}t mistype them, \
                 another device may have used the code."
            }
            Self::Declined => "The phone ended it. Nothing was added.",
            Self::NoCode => "This computer couldn’t make a code.",
            Self::Gone => match purpose {
                Purpose::Add => concat!(
                    "Alfonso lost touch with ",
                    crate::module_name!(CALLOSUM),
                    " before this finished. The phone isn\u{2019}t on this computer\u{2019}s list."
                ),
                // The phone was on the list before.
                Purpose::Check(_) => concat!(
                    "Alfonso lost touch with ",
                    crate::module_name!(CALLOSUM),
                    " before this finished."
                ),
            },
            Self::Unknown => concat!(
                "It lost touch with ",
                crate::module_name!(CALLOSUM),
                " before this finished. Look for the phone under Phones and apps in Computers."
            ),
        }
    }
}

/// Why the words weren't taken, under their field, which keeps them for
/// another try. None when there is nothing to try again.
pub(crate) fn refused(refusal: &Refusal) -> Option<String> {
    Some(match refusal {
        Refusal::Said(sentence) => sentence.clone(),
        Refusal::Declined => {
            "This computer\u{2019}s check was declined. Nothing was added yet.".into()
        }
        Refusal::Wait(Some(ms)) => format!(
            "Wait {} seconds before you verify it\u{2019}s you again.",
            ms.div_ceil(1000)
        ),
        Refusal::Wait(None) => "Wait a moment before you verify it\u{2019}s you again.".into(),
        Refusal::AppOnly => {
            "This computer\u{2019}s safety level allows this change only from the Alfonso app."
                .into()
        }
        Refusal::Busy => "Another check for this phone is already open on this computer. Answer \
                          that one first."
            .into(),
        Refusal::Refused => "This computer couldn\u{2019}t check it just now. Nothing was added \
                             yet. Try again."
            .into(),
        Refusal::Ended | Refusal::Unanswered | Refusal::Open(_) => return None,
    })
}

/// The key that opens Add a phone…, where an open computer's row has no use
/// for it, and its words in the status bar.
pub const ADD_KEY: (&str, &str) = ("a", TITLE);
/// The key that opens Check this phone again… for the phone at the cursor.
pub const CHECK_KEY: (&str, &str) = ("r", CHECK_TITLE);

/// The button that lets an added phone prove itself again.
pub const CHECK_AGAIN: &str = "Check this phone again\u{2026}";

/// What the row of an added phone says of a proof this computer didn't
/// accept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unproven {
    pub words: String,
    /// Whether the phone can try again. While this computer couldn't ask
    /// yet, it asks by itself, and there is nothing to press.
    pub again: bool,
    /// The phone's row says nothing of a proof. That means it has none only
    /// where Connected Devices offers what this page uses ([`served`]): an
    /// older one may just not say it, and then nothing is shown.
    pub silent: bool,
}

/// None for a phone that is confirmed, for any other device, and for a state
/// from a later Connected Devices, of which nothing can be said.
pub fn unproven(device: &Device) -> Option<Unproven> {
    if let Some(proof) = &device.proof {
        return not_accepted(proof);
    }
    // Rows of iPhones never name a proof, only whether there is one.
    (device.class == "phone" && device.pairing_release_build == Some(false)).then(|| Unproven {
        words: format!(
            "{UNCONFIRMED_TITLE}. It hasn\u{2019}t proved yet that it runs the released app."
        ),
        again: true,
        silent: true,
    })
}

fn not_accepted(proof: &Proof) -> Option<Unproven> {
    let why = Unconfirmed::read(proof.reason.as_deref().unwrap_or_default());
    let (words, again) = match proof.state.as_str() {
        "waiting" => (Unconfirmed::ListTooOld.words().to_owned(), false),
        "refused" => (
            format!(
                "{UNCONFIRMED_TITLE}. {} It can do almost nothing on this computer.",
                why.words()
            ),
            true,
        ),
        "withdrawn" => (
            "Google has withdrawn this phone\u{2019}s security key. This phone can still read and \
             write in chats, but not approve."
                .to_owned(),
            true,
        ),
        _ => return None,
    };
    Some(Unproven {
        words,
        again,
        silent: false,
    })
}

fn named(name: Option<&str>) -> &str {
    name.map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(UNNAMED)
}

/// The dialog's name until a phone used the code.
pub fn title(purpose: &Purpose) -> &'static str {
    match purpose {
        Purpose::Add => TITLE,
        Purpose::Check(_) => CHECK_TITLE,
    }
}

/// The button that sends the words.
pub fn confirm(purpose: &Purpose) -> &'static str {
    match purpose {
        Purpose::Add => ADD,
        Purpose::Check(_) => CHECK,
    }
}

/// "Add Ada's iPhone?", once a phone used the code.
pub fn words_title(purpose: &Purpose, name: Option<&str>) -> String {
    match purpose {
        Purpose::Add => format!("Add {}?", named(name)),
        Purpose::Check(_) => format!("Check {}?", named(name)),
    }
}

pub fn type_words(name: Option<&str>) -> String {
    let name = named(name);
    let shown = capital(name);
    format!(
        "{shown} shows four words. Type them here, so this computer knows it\u{2019}s that phone."
    )
}

/// Said quietly beside the words when the phone claiming the code is paired
/// with this computer already: a new pairing replaces the old one's access.
pub fn already_paired(name: Option<&str>) -> String {
    format!(
        "{} is already paired here. Pairing it again starts afresh.",
        capital(named(name))
    )
}

/// Why Connected Devices didn't pair a phone although the four words were
/// right: its `mismatch` answer carried a `reason`. The window has ended in
/// every case, so this code takes no more words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    DeviceNotAvailable,
    DeviceChanged,
    PairedOtherwise,
    NotAVerifiedPhone,
    NoProof,
    /// A reason from a later Connected Devices.
    Other,
}

/// What the primary button of an attempt that ended with a [`Reason`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    /// Asks for a new code for the same purpose.
    NewCode,
    /// Asks for a code to pair the phone afresh, instead of checking a proof.
    PairAgain,
    /// Only Close stands: a new code cannot help.
    OnlyClose,
}

impl Reason {
    pub fn read(reason: &str) -> Self {
        match reason {
            "device_not_available" => Self::DeviceNotAvailable,
            "device_changed" => Self::DeviceChanged,
            "paired_otherwise" => Self::PairedOtherwise,
            "not_a_verified_phone" => Self::NotAVerifiedPhone,
            "no_proof" => Self::NoProof,
            _ => Self::Other,
        }
    }

    /// The sentence in place of the words field. None of these says the
    /// words were wrong: they were right, and pairing still didn't happen.
    pub fn words(self, name: Option<&str>) -> String {
        match self {
            Self::DeviceNotAvailable => {
                format!(
                    "{} isn\u{2019}t in your account any more.",
                    capital(named(name))
                )
            }
            Self::DeviceChanged => {
                "Something changed while you were pairing. Show a new code.".into()
            }
            Self::PairedOtherwise => format!(
                "{} is paired here in another way, for example as a computer. Unpair it first.",
                capital(named(name))
            ),
            Self::NotAVerifiedPhone | Self::NoProof => {
                "This phone couldn\u{2019}t show that it\u{2019}s paired here. Pair it again."
                    .into()
            }
            Self::Other => {
                "The words were right, but the phone couldn\u{2019}t be paired. Show a new code."
                    .into()
            }
        }
    }

    pub fn again(self) -> Again {
        match self {
            Self::DeviceNotAvailable | Self::DeviceChanged | Self::Other => Again::NewCode,
            Self::NotAVerifiedPhone | Self::NoProof => Again::PairAgain,
            Self::PairedOtherwise => Again::OnlyClose,
        }
    }
}

pub fn added_title(purpose: &Purpose, name: Option<&str>) -> String {
    let name = capital(named(name));
    match purpose {
        Purpose::Add => format!("{name} is added"),
        Purpose::Check(_) => format!("{name} is confirmed"),
    }
}

pub const ADDED: &str = "It can read and write in this computer\u{2019}s chats now. What else it may do \
                         is on its row in Computers.";
pub const UNCONFIRMED_TITLE: &str = "This computer can\u{2019}t confirm this phone";

/// What an added phone that isn't confirmed can do.
pub fn unconfirmed_note(name: Option<&str>, why: Unconfirmed) -> Option<String> {
    (why != Unconfirmed::ListTooOld).then(|| {
        format!(
            "{} is paired, but it can do almost nothing on this computer.",
            capital(named(name))
        )
    })
}

fn capital(name: &str) -> String {
    if name == UNNAMED {
        capitalized(name)
    } else {
        name.to_owned()
    }
}

/// "4:32", never below zero.
fn clock(left_ms: i64) -> String {
    let seconds = left_ms.max(0) / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub fn code_left(left_ms: i64) -> String {
    format!("This code works for {}", clock(left_ms))
}

pub fn words_left(left_ms: i64) -> String {
    format!("{} left", clock(left_ms))
}

/// The four words as Connected Devices takes them, once there are four.
pub fn typed(text: &str) -> Option<String> {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    (words.len() == 4).then(|| words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_words_are_taken_however_they_are_spaced() {
        assert_eq!(
            typed("  River apple\tcloud  LAMP ").as_deref(),
            Some("river apple cloud lamp")
        );
        for short in ["", "river apple cloud", "river apple cloud lamp stone"] {
            assert_eq!(typed(short), None, "{short:?}");
        }
    }

    #[test]
    fn a_phone_without_a_name_still_reads_as_a_sentence() {
        for name in [None, Some(""), Some("  ")] {
            assert_eq!(words_title(&Purpose::Add, name), "Add the phone?");
            assert_eq!(added_title(&Purpose::Add, name), "The phone is added");
            assert!(type_words(name).starts_with("The phone shows four words."));
        }
        assert_eq!(
            added_title(&Purpose::Add, Some("ada\u{2019}s phone")),
            "ada\u{2019}s phone is added"
        );
    }

    #[test]
    fn a_row_says_why_its_phone_isnt_confirmed_and_what_helps() {
        let proof = |state: &str, reason: Option<&str>| {
            not_accepted(&Proof {
                state: state.into(),
                reason: reason.map(str::to_owned),
            })
        };
        assert_eq!(proof("accepted", None), None);
        assert_eq!(proof("something_new", Some("unlocked")), None);
        assert!(!proof("waiting", Some("list_too_old")).unwrap().again);
        let refused = proof("refused", Some("unlocked")).unwrap();
        assert!(refused.again && refused.words.contains("bootloader"));
        let withdrawn = proof("withdrawn", Some("revoked")).unwrap();
        assert!(withdrawn.again && withdrawn.words.contains("but not approve"));
    }

    #[test]
    fn an_older_service_that_lacks_one_operation_offers_nothing() {
        let offers = |ops: &[&str]| {
            let ops: Vec<_> = ops
                .iter()
                .map(|op| serde_json::json!({"name": format!("callosum.pairing_qr_{op}"), "kind": "query"}))
                .collect();
            let list = serde_json::from_value(serde_json::json!({"generation": 1, "modules": [{
                "module_id": "callosum", "control_ops": [], "roles": [{
                    "role": "management_surface", "operations": ops,
                    "config_schema": {}, "observability": [], "identity_scope": [],
                }],
            }]}))
            .unwrap();
            served(&list)
        };
        let all = ["open", "watch", "confirm", "cancel"];
        assert!(offers(&all));
        for missing in all {
            let some: Vec<_> = all.into_iter().filter(|op| *op != missing).collect();
            assert!(!offers(&some), "without {missing}");
        }
    }

    #[test]
    fn a_phone_nothing_is_known_of_says_so_only_where_that_means_something() {
        let row = |class: &str, trust: &str| {
            let bytes = format!(
                r#"{{"devices":[{{"fingerprint":"f","device_class":"{class}","trust":"{trust}","tunnel":"dormant"}}]}}"#
            );
            let (list, _) = crate::wire::computers::inventory(bytes.as_bytes()).unwrap();
            unproven(&list.devices[0])
        };
        let iphone = row("phone", "verified").unwrap();
        assert!(iphone.again && iphone.silent);
        assert_eq!(
            iphone.words,
            "This computer can\u{2019}t confirm this phone. It hasn\u{2019}t proved yet that it \
             runs the released app."
        );
        assert_eq!(row("phone", "tombstoned"), None);
        assert_eq!(row("app", "verified"), None);
        assert_eq!(row("sim", "verified"), None);
        // Every recorded row of a phone with a proof speaks of that one.
        let rows: std::collections::BTreeMap<String, serde_json::Value> =
            serde_json::from_str(fixture!("android-proof-v1/devices-rows.json")).unwrap();
        for (state, row) in rows {
            let bytes = serde_json::to_vec(&serde_json::json!({ "devices": [row] })).unwrap();
            let (list, _) = crate::wire::computers::inventory(&bytes).unwrap();
            let shown = unproven(&list.devices[0]);
            assert_eq!(shown.is_none(), state == "accepted", "{state}");
            assert!(shown.is_none_or(|shown| !shown.silent), "{state}");
        }
    }

    #[test]
    fn a_phone_that_is_there_already_is_checked_and_never_added() {
        let check = Purpose::Check("4bb06f8e4e3a7715d201d573d0aa4237".into());
        assert_eq!(title(&check), "Check this phone again");
        assert_eq!(words_title(&check, Some("Pixel")), "Check Pixel?");
        assert_eq!(added_title(&check, None), "The phone is confirmed");
        assert_eq!(confirm(&check), "Check phone");
        for over in [Over::WordsLate, Over::Mismatch, Over::Declined, Over::Gone] {
            assert_eq!(over.title(&check), "The phone wasn\u{2019}t confirmed");
            assert_eq!(over.title(&Purpose::Add), "The phone wasn\u{2019}t added");
        }
        assert!(!Over::Gone.words(&check).contains("list"));
    }

    /// The list and the page name the heading alike.
    #[test]
    fn an_end_nobody_knows_says_where_to_look() {
        assert!(
            Over::Unknown
                .words(&Purpose::Add)
                .contains(crate::panes::computers::PHONES)
        );
    }

    #[test]
    fn time_left_never_goes_below_zero() {
        assert_eq!(code_left(272_900), "This code works for 4:32");
        assert_eq!(words_left(-1), "0:00 left");
    }

    #[test]
    fn an_already_paired_notice_names_the_phone_as_the_page_does() {
        assert_eq!(
            already_paired(Some("Ada\u{2019}s iPhone")),
            "Ada\u{2019}s iPhone is already paired here. Pairing it again starts afresh."
        );
        for name in [None, Some(""), Some("  ")] {
            assert_eq!(
                already_paired(name),
                "The phone is already paired here. Pairing it again starts afresh."
            );
        }
    }

    #[test]
    fn each_pairing_reason_has_its_sentence_and_button() {
        use Reason::*;
        for (reason, words, again) in [
            (
                DeviceNotAvailable,
                "iPhone isn\u{2019}t in your account any more.",
                Again::NewCode,
            ),
            (
                DeviceChanged,
                "Something changed while you were pairing. Show a new code.",
                Again::NewCode,
            ),
            (
                PairedOtherwise,
                "iPhone is paired here in another way, for example as a computer. Unpair it first.",
                Again::OnlyClose,
            ),
            (
                NotAVerifiedPhone,
                "This phone couldn\u{2019}t show that it\u{2019}s paired here. Pair it again.",
                Again::PairAgain,
            ),
            (
                NoProof,
                "This phone couldn\u{2019}t show that it\u{2019}s paired here. Pair it again.",
                Again::PairAgain,
            ),
            (
                Other,
                "The words were right, but the phone couldn\u{2019}t be paired. Show a new code.",
                Again::NewCode,
            ),
        ] {
            assert_eq!(reason.words(Some("iPhone")), words, "{reason:?}");
            assert_eq!(reason.again(), again, "{reason:?}");
            assert!(!words.contains("aren\u{2019}t the words"));
        }
        assert_eq!(Reason::read("device_changed"), DeviceChanged);
        assert_eq!(Reason::read("something_new"), Other);
        assert_eq!(
            DeviceNotAvailable.words(None),
            "The phone isn\u{2019}t in your account any more."
        );
        assert_eq!(
            PairedOtherwise.words(Some("")),
            "The phone is paired here in another way, for example as a computer. Unpair it first."
        );
    }

    #[test]
    fn a_reason_from_later_reads_as_unknown() {
        assert_eq!(Unconfirmed::read("unlocked"), Unconfirmed::Unlocked);
        assert_eq!(Unconfirmed::read("something_new"), Unconfirmed::Other);
        assert_eq!(unconfirmed_note(None, Unconfirmed::ListTooOld), None);
    }
}
