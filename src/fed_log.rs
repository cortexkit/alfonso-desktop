//! Starts the desktop log and forwards the account crate's warnings and errors.

use std::{
    fmt::{Debug, Write as _},
    path::Path,
};

use tracing::{
    Event, Level, Metadata, Subscriber,
    field::Field,
    metadata::LevelFilter,
    span::{Attributes, Id, Record},
};

pub(crate) fn install(path: &Path) {
    match alfonso_core::log::to_file(path) {
        Ok(()) => alfonso_core::log_line!("log: writing to {}", path.display()),
        Err(error) => alfonso_core::log_line!("log: couldn't write {}: {error}", path.display()),
    }
    if let Err(error) = tracing::subscriber::set_global_default(AccountLog) {
        alfonso_core::log_line!("account: couldn't start the warning log: {error}");
    }
    // A panic's message otherwise reaches only standard error, which the
    // system throws away for an app opened from the Dock or the Start menu,
    // so a crash would leave no cause behind. The earlier hook still runs.
    let earlier = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        alfonso_core::log_line!("crash: {info}\n{backtrace}");
        earlier(info);
    }));
}

struct AccountLog;

impl Subscriber for AccountLog {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let target = metadata.target();
        metadata.is_event()
            && matches!(*metadata.level(), Level::WARN | Level::ERROR)
            && (target == "alfonso_fed" || target.starts_with("alfonso_fed::"))
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::WARN)
    }

    fn event(&self, event: &Event<'_>) {
        if !self.enabled(event.metadata()) {
            return;
        }
        let mut message = String::new();
        let mut fields = String::new();
        event.record(&mut |field: &Field, value: &dyn Debug| {
            if field.name() == "message" {
                let _ = write!(message, " {value:?}");
            } else {
                let _ = write!(fields, " {}={value:?}", field.name());
            }
        });
        // A server's error detail can contain line breaks. Keep it in one log entry.
        let line = (message + &fields)
            .replace('\r', "\\r")
            .replace('\n', "\\n");
        alfonso_core::log_line!("account:{line}");
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        unreachable!("the account log does not enable spans")
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

#[cfg(test)]
#[path = "fed_log_tests.rs"]
mod tests;
