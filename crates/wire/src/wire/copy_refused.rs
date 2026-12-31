//! The CortexKit service refuses this copy of Alfonso: it answers every
//! request to open a route to a module with `operator_carrier_required`, and
//! a sentence of its own that says why. That happens on macOS to a released
//! copy that is older than the service accepts or was changed after it was
//! signed, and to a development build whose trust was taken back while it ran.
//!
//! Each module's page could only say that its module didn't let the app in.
//! This finds out that it is the service instead, and holds what the one
//! page for the whole app says. A copy the service reports as untrusted
//! when it connects never gets this far: a page of its own stands in place of
//! the workspace then ([`super::recognition`]).
//! On Windows and Linux the recognition check has a separate use for these
//! observations: was the connection refused, or did a module answer normally?

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use subc_client_rs::{CallError, CallOptions, SubcConsumer};
use subc_protocol::RouteTarget;
use subc_protocol::error_codes::OPERATOR_CARRIER_REQUIRED;

use super::{app_identity, call_options, target_module};
use crate::visible_text::shows;

pub const TITLE: &str = "CortexKit doesn’t accept this copy of Alfonso";
/// The line where the service gave no sentence.
pub const NO_MESSAGE: &str = "Install Alfonso again, then open it.";
/// The line while a newer version of Alfonso waits to be put in place.
pub const NEWER_WAITS: &str = "A newer version is ready. Restart Alfonso to use it.";
/// The most characters of the service's message the page shows, its command
/// included.
const LIMIT: usize = 400;
/// A longer text between backticks is no command to paste.
const COMMAND_LIMIT: usize = 120;

/// What the service said as it refused this copy, ready to be shown as plain
/// text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    line: String,
    command: Option<String>,
}

/// The page's first button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Connects anew: the service decides about a copy once per connection.
    CheckAgain,
    /// Opens the question that restarts Alfonso into the version that waits.
    Restart,
}

/// What the page says under [`TITLE`], and its first button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice<'a> {
    pub line: &'a str,
    /// Stands on a line of its own, and is copied exactly as it is here.
    pub command: Option<&'a str>,
    pub button: Button,
}

impl Refusal {
    /// Reads the service's message. It marks a command with backticks, the
    /// only formatting it uses, and they are never shown.
    pub fn read(message: &str) -> Self {
        let message = one_line(message);
        let mut words = without_title(&message).to_owned();
        if words.len() < message.len()
            && let Some(first) = words.get_mut(..1)
        {
            first.make_ascii_uppercase();
        }
        let parts: Vec<&str> = words.split('`').collect();
        // Every second part stands between two backticks, but for a last one
        // whose second backtick is missing.
        let quoted = (1..parts.len().saturating_sub(1)).step_by(2);
        let at = quoted.into_iter().find(|&at| is_command(parts[at]));
        let command = at.map(|at| parts[at].to_owned());
        let line = match at {
            // The sentence ends with its command, which then stands below it.
            Some(at) if parts[at + 1..].concat().trim_matches(['.', ' ']).is_empty() => {
                let before = parts[..at].concat();
                let before = before.trim_end_matches([' ', ':']);
                if before.is_empty() {
                    String::new()
                } else {
                    format!("{before}:")
                }
            }
            _ => parts.concat(),
        };
        let room = LIMIT - command.as_ref().map_or(0, String::len);
        let line = cut(line, room);
        Self {
            line: if line.is_empty() {
                NO_MESSAGE.into()
            } else {
                line
            },
            command,
        }
    }

    /// For a copy that the service forgot as it restarted on Windows or Linux,
    /// while it can't open the installed one either. `ck` says why it can't.
    pub fn after_restart() -> Self {
        Self {
            line: "CortexKit restarted and no longer recognises this copy. Close Alfonso, then \
                   open it in a terminal with:"
                .into(),
            command: Some("ck app open alfonso".into()),
        }
    }

    /// For a copy the service hasn't recognised and won't admit to a module.
    pub fn unrecognised() -> Self {
        Self {
            line: "CortexKit doesn’t recognise this copy. Close Alfonso, then open it in a terminal with:"
                .into(),
            command: Some("ck app open alfonso".into()),
        }
    }

    /// The page's words. `newer_waits` says whether a newer version of
    /// Alfonso waits to be put in place, which is then the way out.
    pub fn notice(&self, newer_waits: bool) -> Notice<'_> {
        if newer_waits {
            return Notice {
                line: NEWER_WAITS,
                command: None,
                button: Button::Restart,
            };
        }
        Notice {
            line: &self.line,
            command: self.command.as_deref(),
            button: Button::CheckAgain,
        }
    }
}

/// `message` on one line, without control characters or invisible ones.
fn one_line(message: &str) -> String {
    let spaced: String = message
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| shows(*c))
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `words` without a first part that only repeats [`TITLE`].
fn without_title(words: &str) -> &str {
    let plain = |c: char| match c {
        '\u{2019}' => '\'',
        c => c.to_ascii_lowercase(),
    };
    let mut rest = words.chars();
    let repeats = TITLE
        .chars()
        .all(|c| rest.next().is_some_and(|said| plain(said) == plain(c)));
    let rest = rest.as_str().trim_start();
    let ends = [':', '.', ',', ';', '-', '\u{2013}', '\u{2014}'];
    if repeats && (rest.is_empty() || rest.starts_with(ends)) {
        rest.trim_start_matches(ends).trim_start()
    } else {
        words
    }
}

/// Whether `quoted` is a command of CortexKit's `ck` program and nothing else.
/// The person pastes it into a terminal, so one that could do more there than
/// run `ck` stays part of the sentence.
fn is_command(quoted: &str) -> bool {
    quoted.starts_with("ck ")
        && quoted.len() <= COMMAND_LIMIT
        && quoted
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " -_./:@=+".contains(c))
}

/// `line` in at most `room` characters.
fn cut(line: String, room: usize) -> String {
    if line.chars().count() <= room {
        return line;
    }
    let mut kept: String = line.chars().take(room - 1).collect();
    kept.truncate(kept.trim_end().len());
    kept.push('\u{2026}');
    kept
}

/// What one request showed about its route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen<'a> {
    /// The module was reached.
    Opened,
    /// `route.open` was refused with [`OPERATOR_CARRIER_REQUIRED`] and this
    /// message.
    Refused(&'a str),
}

impl<'a> Seen<'a> {
    /// Nothing, for a request that failed for any other reason.
    fn of<T>(result: &'a Result<T, CallError>) -> Option<Self> {
        match result {
            // A module that refuses a request was reached to do so.
            Ok(_) | Err(CallError::Module(_)) => Some(Self::Opened),
            Err(error) => error
                .route_open_refusal()
                .filter(|body| body.code == OPERATOR_CARRIER_REQUIRED)
                .map(|body| Self::Refused(&body.message)),
        }
    }
}

/// How many modules the service has to have refused.
const MODULES: usize = 2;

/// What the routes of one consumer have shown.
///
/// A module can refuse a route itself, and the service passes that on with
/// nothing the client library tells apart. The service's own refusal differs
/// in two ways: it is the same sentence for every module, and no route opens
/// on that connection at all.
#[derive(Debug, Default)]
struct Routes {
    /// The connection `opened` and `refused` speak of. The client counts its
    /// connections from 1.
    epoch: u64,
    opened: bool,
    /// Each module refused on it, with the message.
    refused: Vec<(RouteTarget, String)>,
    /// The service's refusal, from the second module it refused on one
    /// connection until a route opens.
    standing: Option<Standing>,
}

#[derive(Debug)]
struct Standing {
    refusal: Refusal,
    /// Modules that were refused.
    modules: Vec<RouteTarget>,
    /// The newest connection known to refuse them, or asked about them.
    asked: u64,
}

impl Routes {
    /// Takes in what a request to `target` showed on connection `epoch`, and
    /// says whether the refusal to show changed.
    fn see(&mut self, epoch: u64, target: &RouteTarget, seen: Seen) -> bool {
        if epoch < self.epoch {
            return false;
        }
        if epoch > self.epoch {
            self.epoch = epoch;
            self.opened = false;
            self.refused.clear();
        }
        let message = match seen {
            Seen::Opened => {
                self.opened = true;
                self.refused.clear();
                return self.standing.take().is_some();
            }
            Seen::Refused(_) if self.opened => return false,
            Seen::Refused(message) => message,
        };
        let module = target_module(target);
        self.refused
            .retain(|(refused, _)| target_module(refused) != module);
        self.refused.push((target.clone(), message.to_owned()));
        let modules: Vec<RouteTarget> = self
            .refused
            .iter()
            .filter(|(_, said)| said == message)
            .map(|(refused, _)| refused.clone())
            .take(MODULES)
            .collect();
        if modules.len() < MODULES {
            return false;
        }
        let refusal = Refusal::read(message);
        let changed = (self.standing.as_ref()).is_none_or(|standing| standing.refusal != refusal);
        self.standing = Some(Standing {
            refusal,
            modules,
            asked: epoch,
        });
        changed
    }

    /// The modules to ask for a route again on connection `epoch`, once for
    /// each connection.
    fn due_to_ask(&mut self, epoch: u64) -> Vec<RouteTarget> {
        match &mut self.standing {
            Some(standing) if standing.asked < epoch => {
                standing.asked = epoch;
                standing.modules.clone()
            }
            _ => Vec::new(),
        }
    }
}

struct Watched {
    consumer: Weak<SubcConsumer>,
    observer: Observer,
}

enum Observer {
    Routes {
        routes: Routes,
        tell: Box<dyn Fn(Option<Refusal>) + Send>,
    },
    Access(Box<dyn Fn(u64, ModuleAccess) + Send>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleAccess {
    Answered,
    Refused,
}

impl ModuleAccess {
    fn of<T>(result: &Result<T, CallError>, reply: bool) -> Option<Self> {
        match result {
            Err(error) if carrier_required(error) => Some(Self::Refused),
            Ok(_) | Err(CallError::Module(_)) if reply => Some(Self::Answered),
            _ => None,
        }
    }
}

/// A refusal of the caller, not of the operation it was trying to send.
fn carrier_required(error: &CallError) -> bool {
    let body = match error {
        CallError::Module(body) => Some(body),
        _ => error.route_open_refusal(),
    };
    body.is_some_and(|body| body.code == OPERATOR_CARRIER_REQUIRED)
}

/// The request didn't get past the check of this copy. An existing automatic
/// retry can wait for admission just as it waits for the connection.
pub(super) fn carrier_wait(error: &CallError) -> bool {
    super::recognition::Platform::here() == super::recognition::Platform::WindowsOrLinux
        && carrier_required(error)
        && !super::maybe_sent(error)
}

/// The consumers whose requests are looked at: the app's one, and each of a
/// test's.
static WATCHED: Mutex<Vec<Watched>> = Mutex::new(Vec::new());

/// Whether a refusal stands, for the words of a refused request, which are
/// made on any thread.
static STANDS: AtomicBool = AtomicBool::new(false);

fn watched() -> MutexGuard<'static, Vec<Watched>> {
    WATCHED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Looks at what the requests over `consumer` show from here on. `tell` gets
/// the service's refusal each time it changes, and none once it is over.
pub fn watch(consumer: &Arc<SubcConsumer>, tell: impl Fn(Option<Refusal>) + Send + 'static) {
    register(
        consumer,
        Observer::Routes {
            routes: Routes::default(),
            tell: Box::new(tell),
        },
    );
}

/// Reports module access, without keeping the module's name or reply text.
pub fn watch_access(
    consumer: &Arc<SubcConsumer>,
    tell: impl Fn(u64, ModuleAccess) + Send + 'static,
) {
    register(consumer, Observer::Access(Box::new(tell)));
}

fn register(consumer: &Arc<SubcConsumer>, observer: Observer) {
    let mut watched = watched();
    watched.retain(|one| one.consumer.strong_count() > 0);
    watched.push(Watched {
        consumer: Arc::downgrade(consumer),
        observer,
    });
}

/// `watched`'s entry for `consumer`. An entry keeps its consumer's place in
/// memory taken, so no other one can be found under its address.
fn of<'a>(watched: &'a mut [Watched], consumer: &SubcConsumer) -> Option<&'a mut Watched> {
    watched
        .iter_mut()
        .find(|one| std::ptr::eq(one.consumer.as_ptr(), consumer))
}

/// Waits for `sent`, a request over `consumer` to `target`, and takes in what
/// it shows about this copy of Alfonso. Its result is passed on as it came.
pub(super) async fn seen<T>(
    consumer: &SubcConsumer,
    target: RouteTarget,
    sent: impl Future<Output = Result<T, CallError>>,
) -> Result<T, CallError> {
    observe(consumer, Some(target), false, sent).await
}

/// Unlike opening a route or starting a subscription, a successful call
/// proves the module answered the request.
pub(super) async fn seen_reply<T>(
    consumer: &SubcConsumer,
    target: RouteTarget,
    sent: impl Future<Output = Result<T, CallError>>,
) -> Result<T, CallError> {
    observe(consumer, Some(target), true, sent).await
}

/// For one-shot calls that don't take part in the macOS route check.
pub(super) async fn access_reply<T>(
    consumer: &SubcConsumer,
    sent: impl Future<Output = Result<T, CallError>>,
) -> Result<T, CallError> {
    observe(consumer, None, true, sent).await
}

async fn observe<T>(
    consumer: &SubcConsumer,
    target: Option<RouteTarget>,
    reply: bool,
    sent: impl Future<Output = Result<T, CallError>>,
) -> Result<T, CallError> {
    let started = consumer.current_epoch();
    let result = sent.await;
    if let Some(one) = of(&mut watched(), consumer) {
        let epoch = consumer.current_epoch();
        match &mut one.observer {
            Observer::Routes { routes, tell } => {
                if let Some(target) = target
                    && let Some(seen) = Seen::of(&result)
                    && routes.see(epoch, &target, seen)
                {
                    let refusal = routes.standing.as_ref().map(|one| one.refusal.clone());
                    STANDS.store(refusal.is_some(), Ordering::Relaxed);
                    tell(refusal);
                }
            }
            // A call spanning two connections can't tell us which one gave
            // the answer. Wait for a call wholly on the replacement.
            Observer::Access(tell) if started == epoch => {
                if let Some(access) = ModuleAccess::of(&result, reply) {
                    tell(epoch, access);
                }
            }
            Observer::Access(_) => {}
        }
    }
    result
}

/// How long [`ask_again`] waits for a module that is only starting.
const ASK_WAIT: Duration = Duration::from_secs(5);

/// Asks once more for a route to the modules the service refused, over the
/// connection `consumer` has now, if that is a newer one. Nothing is sent over
/// a route that opens; the next request to that module uses it. The readers
/// that were refused may wait for minutes before they ask again.
pub async fn ask_again(consumer: &SubcConsumer) {
    let targets = of(&mut watched(), consumer).and_then(|one| match &mut one.observer {
        Observer::Routes { routes, .. } => Some(routes.due_to_ask(consumer.current_epoch())),
        Observer::Access(_) => None,
    });
    let mut targets = targets.into_iter().flatten();
    tokio::join!(
        open(consumer, targets.next()),
        open(consumer, targets.next())
    );
}

async fn open(consumer: &SubcConsumer, target: Option<RouteTarget>) {
    let Some(target) = target else { return };
    let options = CallOptions {
        timeout: ASK_WAIT,
        route_retry_deadline: ASK_WAIT,
        ..call_options()
    };
    let opening = consumer.open_route(target.clone(), app_identity(), options);
    // What it showed is all that is wanted of it.
    let _ = seen(consumer, target, opening).await;
}

/// `words`, which say that a module didn't let the app in, or while the
/// service refuses this copy of Alfonso that it does, so that nothing the
/// window or its log says of that time contradicts its page.
pub(super) fn instead_of(words: String) -> String {
    said(words, STANDS.load(Ordering::Relaxed))
}

fn said(words: String, stands: bool) -> String {
    if stands { format!("{TITLE}.") } else { words }
}

#[cfg(test)]
mod tests;
