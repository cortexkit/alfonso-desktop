//! The words of each sample page of restoring a vault on a replacement
//! computer, in the order the scenes draw them, and which of setup's parts each
//! page has reached. Nothing here is read from `ck`: the pages are sample state
//! for pictures only.

/// One part of a page's step, top to bottom.
pub(super) enum Bit {
    /// A sentence in the step's body type.
    Para(&'static str),
    /// A quieter sentence, as setup's own notes under a step are drawn.
    Hint(&'static str),
    /// A line to keep in mind, in setup's callout.
    Note(&'static str),
    /// One answer of several, as setup's question cards are drawn.
    Choice {
        label: &'static str,
        detail: &'static str,
        picked: bool,
    },
    /// The chosen recovery file, with the button that picks another.
    File,
    /// A masked field under its name.
    Field(&'static str),
    /// The 24 masked recovery word fields.
    Words,
    /// A computer that can read backups, with a Remove… button or not.
    Computer {
        name: &'static str,
        line: &'static str,
        remove: bool,
    },
}

pub(super) struct Page {
    pub title: &'static str,
    pub bits: Vec<Bit>,
    /// The main button, which Return presses.
    pub action: &'static str,
    /// The button beside it, when there is one.
    pub back: Option<&'static str>,
}

/// The chosen recovery file's name, as the sample computer saved it.
pub(super) const FILE_NAME: &str = "cortexkit-recovery-98eb7541.ckrec";
pub(super) const CHOOSE_ANOTHER_FILE: &str = "Choose another file\u{2026}";
pub(super) const REMOVE: &str = "Remove\u{2026}";
/// The parts column's heading.
pub(super) const PARTS_HEADING: &str = "SETUP";
/// The head's second line.
pub(super) const SUBTITLE: &str = "CortexKit \u{b7} on this computer";

/// Every page, in the order the scenes follow.
#[cfg(test)]
pub(super) const MODES: [&str; 44] = [
    "computer",
    "account",
    "key",
    "linux",
    "passkey",
    "password",
    "words",
    "old",
    "check",
    "pick",
    "none",
    "skipped",
    "network",
    "missing",
    "method",
    "copy",
    "verifying",
    "interrupted",
    "stopped",
    "abandon",
    "noaccount",
    "email",
    "done",
    "older",
    "registry",
    "earlier",
    "resumeImport",
    "replace",
    "replaceLater",
    "saved",
    "blocked",
    "access",
    "revoke",
    "again",
    "checking",
    "removed",
    "uncertain",
    "finish",
    "changed",
    "legacy",
    "failedCheck",
    "wrong",
    "pending",
    "busy",
];

fn choice(label: &'static str, detail: &'static str, picked: bool) -> Bit {
    Bit::Choice {
        label,
        detail,
        picked,
    }
}

fn computer(name: &'static str, line: &'static str, remove: bool) -> Bit {
    Bit::Computer { name, line, remove }
}

/// How the recovery key was kept: a file, or the words on paper.
fn methods() -> [Bit; 2] {
    [
        choice(
            "A recovery file",
            "A password file, or a passkey file where supported.",
            true,
        ),
        choice("The 24 words on paper", "", false),
    ]
}

fn page(
    title: &'static str,
    bits: impl IntoIterator<Item = Bit>,
    action: &'static str,
    back: &'static str,
) -> Page {
    Page {
        title,
        bits: bits.into_iter().collect(),
        action,
        back: (!back.is_empty()).then_some(back),
    }
}

/// The page named `mode`, one of [`MODES`].
pub(super) fn of(mode: &str) -> Page {
    use Bit::{Field, File, Hint, Note, Para, Words};
    match mode {
        "computer" => page(
            "What are you setting up?",
            [
                choice("My first CortexKit computer", "", false),
                choice(
                    "Another computer",
                    "I still have a computer that runs CortexKit.",
                    false,
                ),
                choice(
                    "A replacement computer",
                    "Restore my vault from a CortexKit backup. I lost my last computer.",
                    true,
                ),
            ],
            "Continue",
            "Cancel setup",
        ),
        "account" => page(
            "Restore your vault from a backup",
            [
                Para(
                    "Sign in to the CortexKit account you used for backups. You\u{2019}ll also need your recovery file and its password or passkey, or your 24 words.",
                ),
                Para(
                    "This brings back the vault\u{2019}s saved sign-ins and keys. It does not bring back your Alfonsos, chats, memories, notes, summaries, projects or files.",
                ),
                Hint(
                    "This computer starts a new fleet. You\u{2019}ll need to pair your devices again.",
                ),
            ],
            "Sign in\u{2026}",
            "Hold to stop setup",
        ),
        "key" => page(
            "How did you keep your recovery key?",
            [Para(
                "Use the key you kept for this account\u{2019}s backups.",
            )]
            .into_iter()
            .chain(methods())
            .chain([Hint(
                "This is the key for your vault, not your account sign-in.",
            )]),
            "Choose file\u{2026}",
            "Back",
        ),
        "linux" => page(
            "How did you keep your recovery key?",
            [
                choice(
                    "A password file",
                    "Choose the recovery file, then enter its password.",
                    true,
                ),
                choice("The 24 words on paper", "", false),
                Hint(
                    "This computer can\u{2019}t open passkey files. Use a password file or your 24 words, or open the passkey file on a supported computer.",
                ),
            ],
            "Choose file\u{2026}",
            "Back",
        ),
        "passkey" => page(
            "Open your recovery file",
            [
                File,
                Para(
                    "Use the passkey you made for this file. The passkey window will open on this computer.",
                ),
                Hint("The recovery key stays hidden."),
            ],
            "Use passkey\u{2026}",
            "Back",
        ),
        "password" => page(
            "Open your recovery file",
            [
                File,
                Field("File password"),
                Hint("Use the password you chose when you saved the file."),
            ],
            "Open file",
            "Back",
        ),
        "words" => page(
            "Your recovery words",
            [
                Para("Enter the 24 words in order, or paste them all at once."),
                Words,
                Hint("The words are hidden. They won\u{2019}t be saved in the setup log."),
            ],
            "Continue",
            "Back",
        ),
        "old" => page(
            "Your Backup & Restore code",
            [
                Para(
                    "These backups still use a separate code. Enter the code you kept when you first set up Backup & Restore.",
                ),
                Field("Backup & Restore code"),
                Hint(
                    "You\u{2019}ll also need the vault\u{2019}s recovery key to open the saved vault.",
                ),
            ],
            "Continue",
            "Back",
        ),
        "check" => page(
            "Give this computer access to your backups?",
            [
                Para(
                    "This computer asks you to verify it\u{2019}s you. With access, it can check which vault backups are available.",
                ),
                Note(
                    "This adds the computer to Backup & Restore even if there is no vault to restore or you stop setup afterwards.",
                ),
                Hint("This does not remove any other computer or change its backups."),
            ],
            "Give access\u{2026}",
            "Back",
        ),
        "pick" => page(
            "Which vault do you want to restore?",
            [
                Para(
                    "Choose the computer that held your sign-ins and keys. The date shows the latest vault backup found for each computer.",
                ),
                choice("Studio", "12 December, 09:10", false),
                choice("Notebook", "11 December, 20:05", true),
                Hint(
                    "This computer asks you to verify it\u{2019}s you. Only the vault will be restored.",
                ),
            ],
            "Restore vault\u{2026}",
            "Hold to stop setup",
        ),
        "none" => page(
            "No vault backup found",
            [
                Para(
                    "This computer has access to Backup & Restore, but no computer on this account has a saved backup.",
                ),
                Hint("You can stop setup or keep the new, empty vault on this computer."),
            ],
            "Hold to stop setup",
            "Keep new vault\u{2026}",
        ),
        "skipped" => page(
            "The backups don\u{2019}t include a vault",
            [Para(
                "Notebook has backups, but none contains its vault. This computer still has access to Backup & Restore.",
            )],
            "Choose another computer",
            "Hold to stop setup",
        ),
        "network" => page(
            "Couldn\u{2019}t read the list of backups",
            [
                Para(
                    "We couldn\u{2019}t check whether there\u{2019}s a vault to restore. Check your connection and try again.",
                ),
                Hint("This computer already has access to Backup & Restore."),
            ],
            "Try again",
            "Hold to stop setup",
        ),
        "missing" => page(
            "Part of the backup is missing",
            [Para(
                "The backup from Notebook on 11 December at 20:05 is incomplete. Your vault hasn\u{2019}t been restored.",
            )],
            "Choose another backup",
            "Hold to stop setup",
        ),
        "method" => page(
            "Couldn\u{2019}t check how to open your backups",
            [
                Para("Check your connection and try again. You may need to sign in again."),
                Hint("This computer hasn\u{2019}t been added to Backup & Restore."),
            ],
            "Try again",
            "Hold to stop setup",
        ),
        "copy" => page(
            "The recovery copy is missing",
            [Para(
                "This account has a backup history, but the copy needed to open the backups is missing. Contact support before continuing.",
            )],
            "Hold to stop setup",
            "",
        ),
        "verifying" => page(
            "Checking what finished",
            [
                Para(
                    "The connection closed before setup got an answer. We need to check whether this computer already has access to your backups.",
                ),
                Hint("If you close setup, run it again to continue."),
            ],
            "Check again",
            "Close",
        ),
        "interrupted" => page(
            "Finish restoring your vault",
            [
                Para(
                    "Setup stopped before it finished restoring the vault. The new vault on this computer is still empty.",
                ),
                Hint("You may need to sign in or give your recovery key again."),
            ],
            "Continue recovery",
            "Keep new vault\u{2026}",
        ),
        "stopped" => page(
            "Setup stopped",
            [
                Para(
                    "This computer still has access to Backup & Restore. Your vault hasn\u{2019}t been restored.",
                ),
                Hint("Run setup again to continue restoring your vault."),
            ],
            "Close",
            "",
        ),
        "abandon" => page(
            "Keep the new, empty vault?",
            [
                Para(
                    "Setup will finish without restoring your sign-ins or keys. Once you finish, setup can\u{2019}t restore a backup over this vault.",
                ),
                Hint(
                    "Keeping the new vault does not delete the backup or remove this computer from Backup & Restore.",
                ),
            ],
            "Go back",
            "Keep new vault",
        ),
        "noaccount" => page(
            "No cloud backup account found",
            [
                Para("Check that you used the same sign-in as on your lost computer."),
                Hint(
                    "A recovery key alone can\u{2019}t bring back a vault. You also need a backup.",
                ),
            ],
            "Sign in again\u{2026}",
            "Hold to stop setup",
        ),
        _ => later(mode),
    }
}

/// The pages from the restored vault on, split from [`of`] to keep each
/// match short.
fn later(mode: &str) -> Page {
    use Bit::{Hint, Note, Para};
    match mode {
        "email" => page(
            "This request needs another device",
            [
                Para(
                    "Your vault is restored. The account could not send a security email, so this request won\u{2019}t be approved automatically.",
                ),
                Hint(
                    "If you can sign in to this account by email, withdraw the request, sign in with an emailed code, then ask to join again.",
                ),
            ],
            "Close",
            "",
        ),
        "done" => page(
            "Your vault is restored",
            [
                Para(
                    "This computer now has the saved sign-ins and keys from Notebook\u{2019}s backup of 11 December at 20:05.",
                ),
                Para("Sign in again to Claude. Reconnect your plugins and pair your devices again."),
                Hint(
                    "Your Alfonsos, chats, memories, notes, summaries, projects and files were not restored.",
                ),
            ],
            "Continue",
            "",
        ),
        "older" => page(
            "This vault has keys for two previous fleets",
            [
                Para(
                    "This computer can keep the keys for the most recent fleet alongside its new fleet. It can\u{2019}t keep keys for both previous fleets.",
                ),
                Note(
                    "If you continue, the older fleet\u{2019}s keys won\u{2019}t be copied to this computer. You may need them to read older shared data later.",
                ),
                Hint(
                    "The backup stays unchanged. The saved sign-ins don\u{2019}t need the older fleet\u{2019}s keys.",
                ),
            ],
            "Go back",
            "Restore without older keys",
        ),
        "registry" => page(
            "Your vault is here, but setup isn\u{2019}t finished",
            [
                Para("Your saved sign-ins and keys are on this computer."),
                Note("Fonsos and Projects couldn\u{2019}t start the new fleet. Try setting up the fleet again."),
                Hint("Setup will keep the imported vault."),
            ],
            "Try again",
            "Close",
        ),
        "earlier" => page(
            "This backup needs a different recovery key",
            [
                Para(
                    "Use the recovery key you had on 11 December at 20:05, when Notebook made this backup.",
                ),
                Hint(
                    "Look for a recovery file with 98eb7541 in its name, or use the words you kept then.",
                ),
            ]
            .into_iter()
            .chain(methods()),
            "Choose file\u{2026}",
            "Back",
        ),
        "resumeImport" => page(
            "Finish importing your vault",
            [
                Para(
                    "Setup stopped while it was restoring the vault. The vault can\u{2019}t start until setup checks what finished.",
                ),
                Hint(
                    "Continue with the same backup. Setup will finish the import or return to the new, empty vault.",
                ),
            ],
            "Continue recovery",
            "Close",
        ),
        "replace" => page(
            "Make a new recovery key",
            [
                Para(
                    "Your vault is on this computer. Someone who can unlock the lost computer may still have the old recovery key.",
                ),
                choice(
                    "A passkey file",
                    "Use a passkey you can reach from another computer.",
                    true,
                ),
                choice(
                    "A password file",
                    "Keep its password somewhere other than the file.",
                    false,
                ),
                choice("The 24 words on paper", "", false),
                Hint("Keep the old key for older backups. Closing setup leaves recovery unfinished."),
            ],
            "Continue",
            "Close",
        ),
        "replaceLater" => page(
            "Your vault needs a new recovery key",
            [
                Para(
                    "You closed setup before saving a new recovery key. Your sign-ins and keys are on this computer.",
                ),
                Note(
                    "New backups are paused. Finish protecting this computer before you rely on its backups.",
                ),
            ],
            "Make a new key\u{2026}",
            "Close",
        ),
        "saved" => page(
            "Your new recovery key is saved",
            [
                Para(
                    "Your password file is saved in Documents as cortexkit-recovery-35ac9207.ckrec.",
                ),
                Para(
                    "Keep the password apart from this file. Keep your old recovery key for older backups.",
                ),
                Hint("Next, check which computers can still open your backups."),
            ],
            "Continue",
            "",
        ),
        "blocked" => page(
            "Backup protection is unfinished",
            [
                Para(
                    "Your new recovery key is saved, but Backup & Restore hasn\u{2019}t confirmed that it can open your backup account with this key.",
                ),
                Note("New backups are paused. Keep both your old and new recovery keys."),
            ],
            "Check again",
            "Close",
        ),
        _ => access(mode),
    }
}

/// The pages that review which computers keep backup access.
fn access(mode: &str) -> Page {
    use Bit::{Hint, Note, Para};
    const NOTEBOOK_LINE: &str = "Last backup 11 December at 20:05";
    const STUDIO_LINE: &str = "Last backup 12 December at 09:10";
    match mode {
        "access" => page(
            "Which computers can still open your backups?",
            [
                Para(
                    "Remove each computer you lost. It may still have the keys to read new backups.",
                ),
                computer("Notebook", NOTEBOOK_LINE, true),
                computer("Studio", STUDIO_LINE, true),
                Hint("Removing a computer does not delete its backups."),
            ],
            "Review access",
            "Close",
        ),
        "revoke" => page(
            "Remove Notebook from Backup & Restore?",
            [
                Para(
                    "Notebook will stop backing up. New backups will use keys it doesn\u{2019}t have. This computer asks you to verify it\u{2019}s you.",
                ),
                Note(
                    "Notebook may still be able to read older backups for up to 30 minutes. Files it already has will stay on it.",
                ),
                Hint("Removing Notebook from your CortexKit account is a separate step."),
            ],
            "Go back",
            "Remove Notebook\u{2026}",
        ),
        "again" => page(
            "Notebook was removed from Backup & Restore",
            [
                Para("Check that you still have every computer listed below before continuing."),
                computer("Studio", STUDIO_LINE, true),
                Hint("New backups on this computer are paused until you finish recovery."),
            ],
            "Review access",
            "Close",
        ),
        "checking" => page(
            "Checking your new recovery key",
            [
                Para(
                    "Backup & Restore is checking that the new key opens the recovery copy saved for this account.",
                ),
                Hint("If you close setup, the check must finish before new backups can start."),
            ],
            "Close",
            "",
        ),
        "removed" => page(
            "This computer is the only one with backup access",
            [
                Para("No other computer is listed in Backup & Restore."),
                Hint("Keep the keys you used for older backups."),
            ],
            "Review access",
            "Close",
        ),
        "uncertain" => page(
            "Did Backup & Restore remove Notebook?",
            [
                Para(
                    "The connection closed before we got an answer. Check the list of computers before trying again.",
                ),
                Hint("New backups on this computer are paused."),
            ],
            "Check again",
            "Close",
        ),
        "finish" => page(
            "Resume backups on this computer?",
            [
                Para("These computers will have access to new backups:"),
                computer("Laptop", "This computer", false),
                computer("Studio", STUDIO_LINE, false),
                Note("If a lost computer is still listed, go back and remove it first."),
                Hint(
                    "This computer asks you to verify it\u{2019}s you. Backups resume only after the new recovery key works and the list still matches.",
                ),
            ],
            "Go back",
            "Finish recovery\u{2026}",
        ),
        _ => last(mode),
    }
}

/// The pages after the review, and the closing ones.
fn last(mode: &str) -> Page {
    use Bit::{Hint, Para};
    match mode {
        "changed" => page(
            "The computer list changed",
            [
                Para(
                    "A computer was added or removed after you reviewed the list. Review it again before resuming backups.",
                ),
                Hint("New backups on this computer are still paused."),
            ],
            "Review computers",
            "Close",
        ),
        "legacy" => page(
            "Use your new recovery key for backups",
            [
                Para(
                    "Backup & Restore still uses a separate code. Switch to your new recovery key before resuming backups.",
                ),
                Hint(
                    "This computer asks you to verify it\u{2019}s you. Keep the old code until the change is confirmed.",
                ),
            ],
            "Move to my recovery key\u{2026}",
            "Close",
        ),
        "failedCheck" => page(
            "The check was cancelled",
            [
                Para(
                    "New backups on this computer are still paused. Your vault and its new recovery key are on this computer.",
                ),
                Hint("When you\u{2019}re ready, review which computers can open new backups."),
            ],
            "Review computers",
            "Close",
        ),
        "wrong" => page(
            "This key didn\u{2019}t open the backup",
            [
                Para(
                    "Check that you signed in to the account that owns the backup and chose its recovery key.",
                ),
                Hint(
                    "If you replaced the key, an older backup may need the key you kept before the change.",
                ),
            ],
            "Choose another key",
            "Back",
        ),
        "pending" => page(
            "Waiting for account approval",
            [
                Para(
                    "Your vault is restored. This computer can join the account on 14 December at 18:05 unless someone cancels the request.",
                ),
                Hint("You can close setup. The vault is already on this computer."),
            ],
            "Check again",
            "Close",
        ),
        "busy" => page(
            "This vault is already in use",
            [
                Para(
                    "This computer already has a vault with saved data. Setup can\u{2019}t replace it with a backup.",
                ),
                Hint("Your existing vault has not been replaced."),
            ],
            "Close",
            "",
        ),
        _ => unreachable!("no sample recovery page named {mode}"),
    }
}

/// How far setup's parts have come on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reached {
    Waiting,
    Done,
    /// The part setup is on, with the words under its name.
    Here(&'static str),
}

/// Setup's parts down the left on page `mode`, with how far each has come:
/// the restore adds Restore vault, New recovery key and Protect backups to
/// the parts a first computer's setup has.
pub(super) fn parts(mode: &str) -> Vec<(&'static str, Reached)> {
    let start = mode == "computer";
    let done = matches!(mode, "done" | "pending" | "email");
    let mut names = vec![
        "CortexKit",
        "Credential Vault",
        "Connected Devices",
        "Backup & Restore",
    ];
    if !start {
        names.push("Restore vault");
    }
    names.push("Fonsos and Projects");
    if !start {
        names.extend(["New recovery key", "Protect backups"]);
    }
    names.extend(["Agent Coordination", "Model Runner", "Chat Views"]);
    let step = match mode {
        "registry" => 5,
        "replace" | "replaceLater" => 6,
        "saved" | "blocked" | "access" | "revoke" | "again" | "checking" | "removed"
        | "uncertain" | "finish" | "changed" | "legacy" | "failedCheck" => 7,
        _ if done => 8,
        _ => 4,
    };
    let progress = match mode {
        "stopped" | "interrupted" => "Stopped",
        "busy" | "none" | "noaccount" | "skipped" | "network" | "missing" | "method" | "copy"
        | "registry" | "blocked" | "replaceLater" => "Needs attention",
        _ => "In progress",
    };
    names
        .into_iter()
        .enumerate()
        .map(|(at, name)| {
            let reached = if start {
                Reached::Waiting
            } else if at < step {
                Reached::Done
            } else if at == step && !done {
                Reached::Here(progress)
            } else {
                Reached::Waiting
            };
            (name, reached)
        })
        .collect()
}
