//! When to follow module settings and what to keep from their replies.

use std::time::Duration;

use subc_client_rs::{CallError, ConfigWatchEvent, SubcConsumer};
pub use subc_control::operator_prompt::{OperatorPrompt, OperatorPromptState, RULE_OUTDATED};

use crate::wire::{REOPEN_AFTER, projects::computers::is_machine_id};

use super::{Modules, modules_of, read_failure};

/// Let the first fleet and chat reads get through before warming Settings.
pub const WARM_AFTER: Duration = Duration::from_secs(3);
/// Bounds concurrent module schemas and level-pair reads.
pub const PAGE_READ_LIMIT: usize = 4;

/// How long a watch stays open after the last window leaves Settings.
pub const UNSHOWN_FOR: Duration = Duration::from_secs(60);
/// What Settings says when there is no daemon connection.
pub const NO_LINK: &str = crate::wire::reconnect::THERE_IS_NO_LINK;
/// What Settings says when the connected daemon does not serve settings.
pub const NOT_SERVED: &str =
    "This version of CortexKit doesn\u{2019}t serve settings yet. They show here once it updates.";
/// What a page says when a settings reply cannot be decoded.
pub const UNREADABLE: &str = "CortexKit sent settings this app can\u{2019}t read.";

/// What to do about a Settings watch when visibility or the link changes.
#[derive(Debug, PartialEq, Eq)]
pub enum WatchInterest {
    /// Leave the current watch or lack of a watch alone.
    Keep,
    /// No watch can start until the link arrives.
    NoLink,
    /// Start a watch on the connected daemon.
    Open,
}

/// A visible Settings window needs one watch, including when the link
/// first arrives after the window was drawn.
pub fn watch_interest(shown: bool, linked: bool, following: bool) -> WatchInterest {
    if !shown || following {
        WatchInterest::Keep
    } else if linked {
        WatchInterest::Open
    } else {
        WatchInterest::NoLink
    }
}

/// Close an open watch once the current spell away from Settings expires.
pub fn watch_close_due(shown: bool, remaining: Option<Duration>) -> bool {
    !shown && remaining.is_some_and(|wait| wait.is_zero())
}

/// A one-shot list without the cost of a watch while Settings is hidden.
pub async fn read_modules(consumer: &SubcConsumer) -> Result<Modules, String> {
    let reply = consumer
        .config_modules()
        .await
        .map_err(|error| read_failure(&error, "the settings", false))?;
    modules_of(reply.modules, reply.stamped).map_err(|error| {
        crate::log_line!("settings: an unreadable module list: {error}");
        UNREADABLE.into()
    })
}

/// What a running watch reports to the app.
pub enum News {
    /// The newest disk reading, including the absence of a measurement.
    Disk(Option<crate::wire::disk::DiskStatus>),
    /// Whether the daemon lists [`HUB_COMMANDS`], as it last said.
    HubCommands(bool),
    /// This daemon does not serve settings.
    NotServed,
    /// The watch reported a list or a change to it.
    Event(Box<ConfigWatchEvent>),
    /// The watch failed, in words for the person.
    Failed(String),
}

/// What a daemon names in `server.describe` when it serves the settings
/// calls. An older daemon answers them with an unknown-operation refusal.
const SERVED: &str = "config.settings/v1";
/// The capability of a Subconscious that also reads settings files in
/// project folders, and lists a row per project on a watch that asks.
const PROJECTS_SERVED: &str = "config.settings.projects/v1";

/// The capability of a daemon whose `ck`, installed with it, has
/// `ck hub join`: the command the Computers place names for a computer that
/// uses a different hub. It is listed only in `server.describe`, never in
/// the handshake, and `ck` is always placed with its daemon, so a daemon
/// that lists it means the command can be typed on this computer.
pub const HUB_COMMANDS: &str = "hub-commands/v1";

/// Capability a daemon's `server.describe` lists from the release whose `ck`
/// runs `ck setup operator-prompt --stream`: setting up only this computer's
/// check that it can ask whether it's the person. Listed on every system,
/// though only Linux reports `setup_required`.
pub const OPERATOR_PROMPT_SETUP: &str = "operator-prompt-setup/v1";

/// The capability of a service on which Settings protection can be turned on
/// without harm: everything that runs goes on, and starts again after a
/// restart. Older ones could bring CortexKit to a standstill.
pub const SETTINGS_PROTECTION: &str = "settings-protection/v1";

/// The longest pause before the watch is opened again after it failed.
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// The service check shared by the snapshot read and the watch.
pub struct Description {
    /// None when settings aren't served; otherwise whether project rows are served.
    pub projects: Option<bool>,
    pub disk: Option<crate::wire::disk::DiskStatus>,
    /// Whether the daemon lists [`HUB_COMMANDS`].
    pub hub_commands: bool,
    /// The described daemon's machine id, if it is 32 lowercase hex digits.
    pub machine_id: Option<String>,
    /// What this computer last said about asking for system confirmation.
    pub operator_prompt: Option<OperatorPrompt>,
    /// Whether the service lists [`OPERATOR_PROMPT_SETUP`], saying the `ck`
    /// installed with it can run that one part as a stream. False when
    /// absent: a missing capability means no button and today's sentence.
    pub operator_prompt_setup: bool,
    /// Whether the service lists [`SETTINGS_PROTECTION`].
    pub settings_protection: bool,
    /// Whether a safety level writes its matching defaults into the person's files.
    pub plan_level_all: bool,
    /// Whole-computer restore is a service operation, not a file export.
    pub restore_run: bool,
    /// Whether this daemon lists the operation that ends a part's current drain.
    pub drain_now: bool,
}

impl Description {
    fn with_machine_id(mut self, machine_id: Option<String>) -> Self {
        self.machine_id = machine_id.filter(|id| is_machine_id(id));
        self
    }
}

pub async fn describe(consumer: &SubcConsumer) -> Result<Description, String> {
    describe_typed(consumer)
        .await
        .map_err(|error| read_failure(&error, "the computer’s information", false))
}

pub async fn describe_typed(consumer: &SubcConsumer) -> Result<Description, CallError> {
    let reply = consumer.server_describe().await?;
    let mut described =
        description(&reply.capabilities, reply.disk.as_ref()).with_machine_id(reply.machine_id);
    described.operator_prompt = reply.operator_prompt;
    described.drain_now = crate::wire::health::offers_drain_now(&reply.subc_ops);
    Ok(described)
}

/// What a `server.describe` reply's capabilities and disk reading say.
pub fn description(
    capabilities: &[String],
    disk: Option<&crate::wire::disk::DiskStatus>,
) -> Description {
    let serves = |name| capabilities.iter().any(|capability| capability == name);
    Description {
        projects: serves(SERVED).then(|| serves(PROJECTS_SERVED)),
        disk: crate::wire::disk::reading(disk),
        hub_commands: serves(HUB_COMMANDS),
        machine_id: None,
        operator_prompt: None,
        operator_prompt_setup: serves(OPERATOR_PROMPT_SETUP),
        settings_protection: serves(SETTINGS_PROTECTION),
        plan_level_all: serves(super::safety::PLAN_LEVEL_ALL),
        restore_run: serves(crate::wire::restore_run::CAPABILITY),
        drain_now: false,
    }
}

/// Holds `config.watch` open, opening it again after a pause that grows while
/// it keeps failing. A clean end opens again after [`REOPEN_AFTER`].
pub async fn follow(consumer: &SubcConsumer, projects: bool, send: impl Fn(News) -> bool) {
    follow_with_end(consumer, projects, send, || true).await;
}

/// Also report an end with no error to display. Callers that use a live
/// snapshot to admit writes must stop trusting it before the retry.
pub async fn follow_with_end(
    consumer: &SubcConsumer,
    projects: bool,
    send: impl Fn(News) -> bool,
    ended: impl Fn() -> bool,
) {
    let mut pause = REOPEN_AFTER;
    loop {
        let opened = if projects {
            consumer.config_watch_projects(None).await
        } else {
            consumer.config_watch(None).await
        };
        match opened {
            Ok(mut watch) => loop {
                match watch.next().await {
                    Ok(Some(event)) => {
                        pause = REOPEN_AFTER;
                        if !send(News::Event(Box::new(event))) {
                            return;
                        }
                    }
                    Ok(None) => {
                        if !ended() {
                            return;
                        }
                        pause = REOPEN_AFTER;
                        break;
                    }
                    Err(error) if crate::wire::watch_route_dead("Subconscious", &error) => {
                        if !ended() {
                            return;
                        }
                        break;
                    }
                    Err(error) => {
                        if !send(News::Failed(read_failure(&error, "the settings", true))) {
                            return;
                        }
                        break;
                    }
                }
            },
            Err(error) if crate::wire::watch_route_dead("Subconscious", &error) => {
                if !ended() {
                    return;
                }
            }
            Err(error) => {
                if !send(News::Failed(read_failure(&error, "the settings", true))) {
                    return;
                }
            }
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn description_accepts_only_the_reported_daemon_machine_id() {
        use subc_control::ClientControlResponse;

        let mut reply: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/server-describe-disk-v1/healthy.json"
        ))
        .unwrap();
        reply["capabilities"] = serde_json::json!([SERVED, PROJECTS_SERVED, HUB_COMMANDS]);
        let valid = "0123456789abcdef0123456789abcdef";
        for id in [
            None,
            Some(""),
            Some("0123456789abcdef0123456789abcde"),
            Some("0123456789abcdef0123456789abcdef0"),
            Some("0123456789abcdef0123456789abcdeg"),
            Some("0123456789ABCDEF0123456789ABCDEF"),
            Some(valid),
        ] {
            if let Some(id) = id {
                reply["machine_id"] = id.into();
            }
            let ClientControlResponse::ServerDescribe {
                capabilities,
                disk,
                machine_id,
                ..
            } = serde_json::from_value(reply.clone()).unwrap()
            else {
                panic!("expected a server.describe reply");
            };
            let described = description(&capabilities, disk.as_deref()).with_machine_id(machine_id);
            assert_eq!(
                described.machine_id.as_deref(),
                id.filter(|id| *id == valid)
            );
            assert_eq!(described.projects, Some(true));
            assert!(described.disk.is_some());
            assert!(described.hub_commands);
            assert!(!described.operator_prompt_setup);
            let offered = description(&[SERVED.to_owned(), OPERATOR_PROMPT_SETUP.to_owned()], None);
            assert!(offered.operator_prompt_setup);
        }
    }
}
