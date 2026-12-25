//! macOS: the running copy is found by its bundle identifier and activated
//! through AppKit. The alert is one the system draws, so the program needs no
//! window and no event loop of its own.

use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
use objc2_core_foundation::{CFString, CFUserNotification, kCFUserNotificationNoteAlertLevel};
use objc2_foundation::NSString;

use crate::OpenCopy;

/// Whether the system took the request to bring another copy of the bundle
/// forward. A program that runs outside a bundle has no identifier to look
/// for.
pub(crate) fn bring_forward(copy: OpenCopy) -> bool {
    let Some(id) = copy.bundle_id else {
        return false;
    };
    let id = NSString::from_str(id);
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&id)
        .to_vec()
        .iter()
        .filter(|app| u32::try_from(app.processIdentifier()) != Ok(std::process::id()))
        .any(|app| app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows))
}

/// The system keeps the alert on the screen until the person closes it, also
/// after this program has ended.
pub(crate) fn tell(_program: &str, title: &str, text: &str) {
    // A timeout of zero is none. Without a button title the system uses OK.
    let failed = CFUserNotification::display_notice(
        0.,
        kCFUserNotificationNoteAlertLevel,
        None,
        None,
        None,
        Some(&CFString::from_str(title)),
        Some(&CFString::from_str(text)),
        None,
    );
    if failed != 0 {
        eprintln!("the alert couldn't be shown ({failed}): {title}. {text}");
    }
}
