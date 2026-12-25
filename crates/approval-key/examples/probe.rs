//! Hand-run against a throwaway slot, never part of tests or CI.

#[cfg(target_os = "linux")]
mod linux_probe {
    use std::process::ExitCode;

    use alfonso_approval_key::{KeyError, KeyKind, KeyStore, Slot, linux};
    use p256::elliptic_curve::rand_core::{OsRng, RngCore as _};

    const SERVICE: &str = "dev.cortexkit.alfonso.approval-key-probe";
    const KIND: KeyKind = KeyKind::Approval;

    pub fn run() -> ExitCode {
        let mut nonce = [0; 16];
        if OsRng.try_fill_bytes(&mut nonce).is_err() {
            eprintln!("Could not choose a throwaway slot.");
            return ExitCode::FAILURE;
        }
        let account = hex::encode(nonce);
        let slot = Slot::new(SERVICE, &account, None);
        let before = linux::classify(&slot, KIND);
        if before != Ok(linux::SlotState::Gone) {
            eprintln!("SearchItems before make: {before:?}. No entries changed.");
            return ExitCode::FAILURE;
        }

        let store = linux::open();
        let mut messages = vec!["SearchItems before make: Gone".to_owned()];
        let result = exercise(&store, &slot, &mut messages);
        // A failed make can leave one entry. Clean up after any result, before
        // printing, so even a failed output write cannot leave a created key.
        let cleanup = store.delete(&slot, KIND).and_then(|()| {
            expect_state(&slot, linux::SlotState::Gone, "after delete", &mut messages)
        });
        for line in messages {
            println!("{line}");
        }
        println!("No signing: the Linux approval check is not implemented in the daemon client.");
        if let Err(error) = cleanup {
            eprintln!("Cleanup failed for service {SERVICE}, probe account {account}: {error}");
        }
        if let Err(error) = result {
            eprintln!("Probe failed: {error}");
        }
        if result.is_ok() && cleanup.is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    fn exercise(store: &KeyStore, slot: &Slot, messages: &mut Vec<String>) -> Result<(), KeyError> {
        let key = store.make_approval_if_absent(slot)?;
        expect_state(slot, linux::SlotState::Found, "after make", messages)?;
        messages.push(format!(
            "Public key (SEC1 base64): {}",
            key.public().to_base64()
        ));
        let reopened = linux::open().find_approval(slot)?;
        if reopened != key {
            return Err(KeyError::Backend);
        }
        messages.push("Reopened and found the same public record.".to_owned());
        Ok(())
    }

    fn expect_state(
        slot: &Slot,
        expected: linux::SlotState,
        step: &str,
        messages: &mut Vec<String>,
    ) -> Result<(), KeyError> {
        let actual = linux::classify(slot, KIND)?;
        messages.push(format!("SearchItems {step}: {actual:?}"));
        if actual == expected {
            Ok(())
        } else {
            Err(KeyError::Backend)
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux_probe::run()
}

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    use std::process::ExitCode;

    let Ok(group) = std::env::var("ALFONSO_APPROVAL_KEY_PROBE_GROUP") else {
        eprintln!("Run the probe with script/approval-key-probe.sh and a development profile.");
        return ExitCode::FAILURE;
    };
    if !group.ends_with(".dev.cortexkit.alfonso.approval-key-probe") {
        eprintln!("The probe requires its own access group.");
        return ExitCode::FAILURE;
    }
    native_probe(
        Some(group),
        "Secure Enclave",
        alfonso_approval_key::macos::open,
    )
}

#[cfg(windows)]
#[path = "probe/windows_owner.rs"]
mod windows_owner;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows_owner::run(|window| {
        native_probe(None, "Windows Hello", || {
            alfonso_approval_key::windows::open(window)
        })
    })
}

#[cfg(any(windows, target_os = "macos"))]
fn native_probe(
    group: Option<String>,
    backend: &str,
    open: impl Fn() -> alfonso_approval_key::KeyStore,
) -> std::process::ExitCode {
    use std::process::ExitCode;

    use alfonso_approval_key::{
        CheckOutcome, KeyError, KeyKind, Slot, sign_desktop_approval_bytes,
    };
    use p256::elliptic_curve::rand_core::{OsRng, RngCore as _};

    const SERVICE: &str = "dev.cortexkit.alfonso.approval-key-probe";
    const MESSAGE: &[u8] = b"Alfonso approval key probe";
    let mut nonce = [0; 16];
    if OsRng.try_fill_bytes(&mut nonce).is_err() {
        eprintln!("Could not choose a throwaway slot.");
        return ExitCode::FAILURE;
    }
    let account = hex::encode(nonce);
    let slot = Slot::new(SERVICE, &account, group);
    let store = open();
    let before = store.find_approval(&slot);
    if before != Err(KeyError::Gone(KeyKind::Approval)) {
        eprintln!("Expected a new approval slot, found {before:?}. No entries changed.");
        return ExitCode::FAILURE;
    }

    let mut steps = Vec::new();
    let result = (|| {
        let key = store.make_approval_if_absent(&slot)?;
        steps.push(format!("Made a {backend} key ({:?}).", key.guard()));
        let reopened = open().find_approval(&slot)?;
        if reopened != key {
            return Err(KeyError::Backend);
        }
        steps.push("Reopened and found the same public key and guard.".into());
        let signature = sign_desktop_approval_bytes(
            &store,
            &key,
            MESSAGE,
            "Sign the approval key probe",
            |_| CheckOutcome::Unavailable,
        )?;
        steps.push("Signed the probe message.".into());
        if !key.public().verify(MESSAGE, &signature) {
            return Err(KeyError::Backend);
        }
        steps.push("Verified the signature with the public key.".into());
        Ok(())
    })();
    let cleanup = store.delete(&slot, KeyKind::Approval).and_then(|()| {
        if store.find_approval(&slot) == Err(KeyError::Gone(KeyKind::Approval)) {
            steps.push("Deleted the throwaway key and confirmed it is gone.".into());
            Ok(())
        } else {
            Err(KeyError::Backend)
        }
    });
    for step in steps {
        println!("{step}");
    }
    if let Err(error) = result {
        eprintln!("Probe failed: {error}");
    }
    if let Err(error) = cleanup {
        eprintln!("Cleanup failed for service {SERVICE}, probe account {account}: {error}");
    }
    if result.is_ok() && cleanup.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn main() {
    eprintln!("This probe supports macOS, Windows and Linux.");
}
