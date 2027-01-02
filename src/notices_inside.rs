//! Windows Setup can run by itself when opened directly from a ZIP.

pub(crate) fn text() -> Option<&'static str> {
    #[cfg(all(windows, alfonso_notices))]
    {
        Some(include_str!(concat!(
            env!("OUT_DIR"),
            "/THIRD-PARTY-NOTICES.md"
        )))
    }
    #[cfg(not(all(windows, alfonso_notices)))]
    {
        None
    }
}
