use std::fmt::Display;

pub(crate) use alfonso_core::panes::picker::Kind;
use alfonso_core::panes::picker::unavailable;

pub(crate) fn answer<T>(
    result: Result<Option<T>, impl Display>,
    kind: Kind,
    control: &str,
) -> Result<Option<T>, &'static str> {
    result.map_err(|error| {
        let error = error.to_string();
        alfonso_core::log_line!("{control}: {error}");
        unavailable(kind, &error)
    })
}
