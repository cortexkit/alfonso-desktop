//! The pick in the app's macOS preferences, as `defaults read <bundle id>
//! AppIcon` shows it, and the notification that says it changed.

use objc2_core_foundation::{
    CFPreferencesCopyValue, CFPreferencesSetValue, CFPreferencesSynchronize, CFPropertyList,
    CFRetained, CFString, kCFPreferencesAnyHost, kCFPreferencesCurrentUser,
};
use objc2_foundation::{NSDistributedNotificationCenter, NSString};

/// The place of this user's own value on every computer: the file
/// `defaults` writes too.
fn place() -> (&'static CFString, &'static CFString) {
    // SAFETY: constants of the system's library, set before any code runs.
    unsafe { (kCFPreferencesCurrentUser, kCFPreferencesAnyHost) }
}

/// The color's id that the app with the bundle identifier `app` keeps. None
/// for Automatic, and for a value that isn't text.
pub fn read(app: &str) -> Option<String> {
    let (app, (user, host)) = (CFString::from_str(app), place());
    // Takes over what another program wrote since the last read.
    CFPreferencesSynchronize(&app, user, host);
    let value = CFPreferencesCopyValue(&CFString::from_static_str(super::KEY), &app, user, host)?;
    let id: CFRetained<CFString> = value.downcast().ok()?;
    Some(id.to_string())
}

/// Keeps `id` for the app with the bundle identifier `app`, no value for
/// Automatic, and tells its plug-in in the Dock. Does nothing where the
/// value is already the same. False when macOS couldn't save it.
pub fn tell(app: &str, id: Option<&str>) -> bool {
    if read(app).as_deref() == id {
        return true;
    }
    let (domain, (user, host)) = (CFString::from_str(app), place());
    let value = id.map(CFString::from_str);
    let value: Option<&CFPropertyList> = value.as_deref().map(|text| text.as_ref());
    // SAFETY: text is a kind of value preferences can hold.
    unsafe {
        CFPreferencesSetValue(
            &CFString::from_static_str(super::KEY),
            value,
            &domain,
            user,
            host,
        );
    }
    if !CFPreferencesSynchronize(&domain, user, host) {
        return false;
    }
    // The notification only says that there is something to read, so one that
    // another program sends can't set a color.
    // SAFETY: no object and no further information are passed.
    unsafe {
        NSDistributedNotificationCenter::defaultCenter()
            .postNotificationName_object_userInfo_deliverImmediately(
                &NSString::from_str(app),
                None,
                None,
                true,
            );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A preferences domain of this test's own, emptied when it ends.
    struct Domain(String);

    impl Drop for Domain {
        fn drop(&mut self) {
            tell(&self.0, None);
        }
    }

    #[test]
    fn a_pick_is_read_back_and_automatic_leaves_no_value() {
        let app = Domain(format!("dev.cortexkit.alfonso.test-{}", std::process::id()));
        assert_eq!(read(&app.0), None);
        for id in [
            Some("butter"),
            Some("night"),
            None,
            Some("a-color-of-another-version"),
            None,
        ] {
            assert!(tell(&app.0, id));
            assert_eq!(read(&app.0).as_deref(), id);
        }
    }
}
