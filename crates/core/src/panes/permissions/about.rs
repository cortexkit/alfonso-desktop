//! What kind of thing a permission is about, which gives its row an icon where
//! no service's logo stands, and the line under its name for an app or a
//! website, whose own words only repeat the name.

use super::{ScopeKind, scope_line, subject_text};
use crate::wire::permissions::Grant;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
    Website,
    App,
    /// The whole computer, with its mouse and keyboard.
    Computer,
    Mail,
    Calendar,
    Contacts,
    Reminders,
    /// A key, a sign-in or a token of the vault.
    Secret,
    /// Commands and programs that may run.
    Program,
    /// Hiring other Fonsos.
    Fonsos,
    /// Working inside the person's chats.
    Chats,
    /// A connected service whose logo isn't known.
    Service,
    /// Anything else, by the module that keeps the permission.
    KeptBy(String),
}

/// The modules whose rules name a service in their title.
const CONNECTIONS: &str = "plexus";

impl About {
    /// What `grant` is about, by the kind of scope its module gave it. The
    /// words of a scope are written for people and may change, so only a
    /// change in the person's own lists, which has one kind for all of them,
    /// is told apart by the place its words begin with.
    pub fn of(grant: &Grant) -> Self {
        let kept_by = || Self::KeptBy(grant.module.clone());
        let kind = match &grant.scope_kind {
            Some(ScopeKind::Email(_)) => return Self::Mail,
            Some(ScopeKind::AbilityChange) => {
                let place = grant.scope.to_lowercase();
                return if place.starts_with("the calendar") {
                    Self::Calendar
                } else if place.starts_with("the contact") {
                    Self::Contacts
                } else if place.starts_with("the list") || place.starts_with("the reminder") {
                    Self::Reminders
                } else {
                    kept_by()
                };
            }
            Some(ScopeKind::TargetRule | ScopeKind::ActionRule) | None => {
                return if grant.module == CONNECTIONS {
                    Self::Service
                } else {
                    kept_by()
                };
            }
            Some(ScopeKind::Unknown(kind)) => kind.as_str().unwrap_or_default(),
        };
        match kind {
            "site" | "all_sites" => Self::Website,
            "app" => Self::App,
            "whole_computer" => Self::Computer,
            "mail_read" => Self::Mail,
            "api_key" | "site_login" | "account_token" | "read" | "list" | "local_ssh_sign"
            | "fleet-grant" => Self::Secret,
            "local_sudo" | "programs" => Self::Program,
            "agent_hires" => Self::Fonsos,
            "chat_module" | "module_hooks" => Self::Chats,
            "plugin_access" | "connection" => Self::Service,
            _ => kept_by(),
        }
    }
}

/// Where an app's permission counts, under its name.
const APP_HERE: &str = "An app on this computer";
/// The same for one that counts on several.
const APP_SHARED: &str = "An app on your computers";
const SITE: &str = "In the Fonsos\u{2019} own browser";
const ALL_SITES: &str = "Every site in the Fonsos\u{2019} own browser";

/// The line under the name of `grant`: its module's own words, but for an app,
/// a website or the whole computer, whose words are the name again.
pub(super) fn covers(grant: &Grant) -> String {
    let (name, scope) = (subject_text(grant), grant.scope.trim());
    let says = |words: String| scope.eq_ignore_ascii_case(&words);
    match About::of(grant) {
        About::App if says(format!("the app {name}")) && grant.shared.is_some() => {
            APP_SHARED.into()
        }
        About::App if says(format!("the app {name}")) => APP_HERE.into(),
        About::Website if says(format!("the site {name} in the agent browser")) => SITE.into(),
        About::Website if says("every site in the agent browser".into()) => ALL_SITES.into(),
        About::Computer => {
            let rest = scope.split_once(", ").filter(|(whole, _)| {
                whole
                    .strip_prefix("the ")
                    .is_some_and(|whole| whole.eq_ignore_ascii_case(&name))
            });
            scope_line(rest.map_or(scope, |(_, rest)| rest))
        }
        _ => scope_line(&grant.scope),
    }
}

/// `scope` for a row that comes from the paired computer called `on`.
pub(super) fn covers_there(scope: String, on: &str) -> String {
    if scope == APP_HERE {
        format!("An app on {on}")
    } else {
        scope
    }
}

/// The oldest a permission can be, ten years, and how far ahead another
/// computer's clock may be, in milliseconds. A time beyond either is one that
/// the module left out or got wrong: a missing one reads as 1970.
const OLDEST: i64 = 10 * 365 * 86_400_000;
const AHEAD: i64 = 86_400_000;

/// Whether `at` can be when a permission was given, as seen at `now`.
pub(super) fn believable(at: i64, now: i64) -> bool {
    at > 0 && (-AHEAD..=OLDEST).contains(&now.saturating_sub(at))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::wire::permissions;

    fn grant(module: &str, scope: &str, name: &str, words: &str) -> Grant {
        let reply = json!({
            "version": "v",
            "modules": [{"module": module, "status": "ok", "grants": [{
                "id": "a", "module": module, "scope": scope, "granted_at_ms": 1,
                "scope_label": words, "subject_label": name,
                "holder": {"kind": "agent", "agent_id": "agent-a"},
            }]}],
        });
        one(&reply)
    }

    fn one(reply: &Value) -> Grant {
        permissions::tests::inventory_of_reply(reply).grants[0].clone()
    }

    #[test]
    fn each_kind_of_permission_has_its_icon() {
        for (module, scope, words, about) in [
            (
                "cerebellum",
                "site",
                "the site a.example in the agent browser",
                About::Website,
            ),
            (
                "cerebellum",
                "all_sites",
                "every site in the agent browser",
                About::Website,
            ),
            ("cerebellum", "app", "the app TextEdit", About::App),
            (
                "cerebellum",
                "whole_computer",
                "the whole computer",
                About::Computer,
            ),
            (
                "cerebellum",
                "ability_change",
                "The calendar \u{201c}Work\u{201d}",
                About::Calendar,
            ),
            ("claustrum", "api_key", "the archive API key", About::Secret),
            (
                "claustrum",
                "local_sudo",
                "run sudo as root on this computer",
                About::Program,
            ),
            ("plexus", "agent_hires", "hire helpers", About::Fonsos),
            (
                "prefrontal",
                "module_hooks",
                "Can read your messages",
                About::Chats,
            ),
            (
                "plexus",
                "action_rule",
                "read and change pages",
                About::Service,
            ),
            ("plexus", "plugin_access", "Can use Notion.", About::Service),
            // One this app has never heard of shows its module's icon.
            ("aft", "something_new", "do it", About::KeptBy("aft".into())),
        ] {
            assert_eq!(
                About::of(&grant(module, scope, "Name", words)),
                about,
                "{scope}"
            );
        }
    }

    #[test]
    fn the_second_line_never_repeats_the_first() {
        for (scope, name, words, line) in [
            (
                "app",
                "TextEdit",
                "the app TextEdit",
                "An app on this computer",
            ),
            (
                "site",
                "github.com",
                "the site github.com in the agent browser",
                "In the Fonsos\u{2019} own browser",
            ),
            (
                "all_sites",
                "All sites",
                "every site in the agent browser",
                "Every site in the Fonsos\u{2019} own browser",
            ),
            (
                "whole_computer",
                "Whole computer",
                "the whole computer, including your mouse and keyboard",
                "Including your mouse and keyboard",
            ),
            // Words that say more than the name stay as they came.
            (
                "app",
                "TextEdit",
                "the app TextEdit, only to read",
                "The app TextEdit, only to read",
            ),
        ] {
            assert_eq!(covers(&grant("cerebellum", scope, name, words)), line);
        }
        assert_eq!(covers_there(APP_HERE.into(), "studio"), "An app on studio");
        assert_eq!(covers_there(SITE.into(), "studio"), SITE);
    }

    #[test]
    fn a_missing_or_absurd_time_isnt_one() {
        const NOW: i64 = 1_798_000_000_000;
        for (at, believed) in [
            (0, false),
            (-5, false),
            (1_700_000_000, false),
            (NOW - 1, true),
            (NOW + 60_000, true),
            (NOW + 40 * AHEAD, false),
            (i64::MAX, false),
        ] {
            assert_eq!(believable(at, NOW), believed, "{at}");
        }
    }
}
