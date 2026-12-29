//! What the status page says about one module besides its name and health
//! word: the figures its list row and hover card show, the wash its row
//! takes, the command its health report ends with, and the words a screen
//! reader says for its row.

use super::figures::{self, Figure};
use super::rows::{AttentionLine, HealthWord, Row};
use crate::status_page::supervisor_reads::{ModuleResources, SpawnSnapshot};
use crate::wire::health::reported_command;

/// The last line of a hover card: how to reach the module's details.
pub const CARD_HINT: &str = if cfg!(target_os = "macos") {
    "Click or press Return for details and its log"
} else {
    "Click or press Enter for details and its log"
};

/// The words beside a healthy module's health word on its hover card.
pub const RUNNING_NORMALLY: &str = "Running normally";

/// The labels of a hover card's three figures, in their order.
pub const CARD_FIGURES: [&str; 3] = ["CPU now", "Memory", "Running for"];

impl AttentionLine<'_> {
    /// The command the module's health report ends its summary with, to run
    /// in a terminal. None when the report gives none: the page keeps no
    /// commands of its own.
    pub fn command(&self) -> Option<&str> {
        reported_command(&self.reason)
    }

    /// The reason without the command at its end, which the page shows on
    /// a line of its own with a button that copies it. A reason with no
    /// command is shown whole.
    pub fn words(&self) -> &str {
        let Some(command) = self.command() else {
            return &self.reason;
        };
        // `reported_command` found the summary to end with the command in
        // backticks, maybe followed by a full stop: take both away.
        let reason = self.reason.trim();
        let reason = reason.strip_suffix('.').unwrap_or(reason);
        reason
            .strip_suffix('`')
            .and_then(|rest| rest.strip_suffix(command))
            .and_then(|rest| rest.strip_suffix('`'))
            .map_or(reason, str::trim_end)
    }
}

/// The reason as it reads where the app offers its own fix in place of the
/// command. A summary's last sentence usually leads into the command
/// ("Signing in again usually fixes it: run"), and without the command it
/// would end mid-sentence, so that sentence is left out. A reason that
/// already ends a sentence, or that is one sentence only, is kept whole.
pub fn without_lead_in(words: &str) -> &str {
    let words = words.trim_end();
    if words.ends_with(['.', '!', '?']) {
        return words;
    }
    words.rfind(". ").map_or(words, |stop| &words[..=stop])
}

/// A module's memory as its row and card show it: the module with its
/// children where the daemon measures that tree, as CPU now does, and
/// otherwise the module's own process. A size the daemon didn't give is a
/// dash, never 0.
pub fn memory(module: Option<&ModuleResources>) -> Figure {
    figures::memory(module.and_then(memory_bytes))
}

/// The bytes behind [`memory`], for the page's totals.
pub fn memory_bytes(module: &ModuleResources) -> Option<u64> {
    match &module.tree {
        Some(tree) => tree.memory_bytes,
        None => module.resources.as_ref()?.memory_bytes,
    }
}

/// How long a module has run: since its running root process started, by
/// the spawn snapshot, on the model's minute clock `now`. A dash when no
/// root process of it is running.
pub fn running_for(now: i64, spawns: Option<&SpawnSnapshot>, module_id: &str) -> Figure {
    let started = spawns
        .and_then(|spawns| spawns.live.iter().find(|root| root.module_id == module_id))
        .and_then(|root| i64::try_from(root.spawned_at_ms).ok());
    figures::uptime(now, started)
}

/// What a row shows at its end: the health word of a module that isn't
/// healthy, or the memory of one that is. One that was healthy before the link
/// went keeps its memory: every row would otherwise change for a link that is
/// back in a moment, and the heading says that there is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Glance {
    Word(HealthWord),
    Memory(Figure),
}

pub fn glance(word: HealthWord, memory: Figure) -> Glance {
    match word {
        HealthWord::Healthy | HealthWord::LastSeenRunning => Glance::Memory(memory),
        other => Glance::Word(other),
    }
}

/// The wash a row lies on for its module's health: amber for a degraded
/// module, red for a failing one. Other rows have none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Degraded,
    Failing,
}

pub fn tint(word: HealthWord) -> Option<Tint> {
    match word {
        HealthWord::Degraded => Some(Tint::Degraded),
        HealthWord::Failing => Some(Tint::Failing),
        HealthWord::Healthy
        | HealthWord::LastSeenRunning
        | HealthWord::Checking
        | HealthWord::NotBackYet
        | HealthWord::NotReported
        | HealthWord::TurnedOff => None,
    }
}

/// What a screen reader says for a module's row. The list carries every
/// fact the brain shows, so the brain can stay hidden from screen readers:
/// the module's name and health, why it needs attention, CPU now and
/// memory, and where it sits in the brain. A figure the daemon didn't give
/// is said as "not reported".
pub fn spoken(
    row: &Row<'_>,
    attention: Option<&AttentionLine<'_>>,
    cpu: &Figure,
    memory: &Figure,
) -> String {
    let mut label = format!("{}, {}", row.name, row.word.label().to_lowercase());
    if let Some(line) = attention {
        // The sentence goes on after the reason, so its own closing stop or
        // colon would double the one that follows.
        let words = line.words().trim_end_matches(['.', ':']);
        if !words.is_empty() {
            label.push_str(": ");
            label.push_str(words);
        }
    }
    label.push_str(&format!(
        ". CPU {}, memory {}.",
        cpu.spoken(),
        memory.spoken()
    ));
    if let Some(place) = row.in_the_brain() {
        label.push_str(" In the brain: ");
        label.push_str(&lower_first(place));
        label.push('.');
    }
    label
}

fn lower_first(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

/// The hover card: a module's short form, which its details show in full.
#[derive(Debug, PartialEq, Eq)]
pub struct Card<'a> {
    pub name: &'a str,
    pub module_id: &'a str,
    pub word: HealthWord,
    /// The words beside the health word: [`RUNNING_NORMALLY`] for a healthy
    /// module.
    pub aside: Option<&'static str>,
    /// Why it needs attention, without the command.
    pub reason: Option<&'a str>,
    /// CPU now, memory and how long it has run, under [`CARD_FIGURES`].
    pub figures: [(&'static str, Figure); 3],
    /// Where it sits in the brain; none for a module the brain has no part
    /// for.
    pub in_the_brain: Option<&'static str>,
    pub hint: &'static str,
}

pub fn card<'a>(
    row: &Row<'a>,
    attention: Option<&'a AttentionLine<'a>>,
    [cpu, memory, running_for]: [Figure; 3],
) -> Card<'a> {
    let [cpu_label, memory_label, running_label] = CARD_FIGURES;
    Card {
        name: row.name,
        module_id: row.module_id,
        word: row.word,
        aside: (row.word == HealthWord::Healthy).then_some(RUNNING_NORMALLY),
        reason: attention.map(AttentionLine::words),
        figures: [
            (cpu_label, cpu),
            (memory_label, memory),
            (running_label, running_for),
        ],
        in_the_brain: row.in_the_brain(),
        hint: CARD_HINT,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use serde_json::json;

    use super::super::anatomy::anatomy;
    use super::super::figures::CpuNow;
    use super::*;
    use crate::status_page::supervisor_reads::{ProcessTree, RootResources, decode_spawn_snapshot};

    fn line(reason: &str) -> AttentionLine<'static> {
        AttentionLine {
            module_id: "claustrum",
            name: "Credential Vault",
            word: HealthWord::Degraded,
            reason: reason.into(),
        }
    }

    fn row<'a>(module_id: &'a str, name: &'a str, word: HealthWord) -> Row<'a> {
        Row {
            module_id,
            name,
            word,
            anatomy: anatomy(module_id),
            roster: None,
            report: None,
        }
    }

    /// CPU now as two cumulative readings a second apart give it.
    fn cpu(cpu_ms: u64) -> Figure {
        let start = Instant::now();
        let mut cpu = CpuNow::default();
        cpu.observe(start, Some(1_000), false);
        cpu.observe(start + Duration::from_secs(1), Some(1_000 + cpu_ms), false);
        cpu.shown().clone()
    }

    #[test]
    fn a_command_comes_only_from_the_end_of_the_health_summary() {
        let vault = line("Sign in to use the vault. `ck auth login`");
        assert_eq!(vault.command(), Some("ck auth login"));
        assert_eq!(vault.words(), "Sign in to use the vault.");

        let queue = line("Replies are slow while the queue drains. Run `ck health bluebird`.");
        assert_eq!(queue.command(), Some("ck health bluebird"));
        assert_eq!(
            queue.words(),
            "Replies are slow while the queue drains. Run"
        );

        // With no command the summary is shown whole, with no command line
        // and nothing to copy.
        let plain = line("It still works, but it reports a problem it didn’t describe.");
        assert_eq!(plain.command(), None);
        assert_eq!(plain.words(), plain.reason);
        let quoted = line("Check the file `config.jsonc`");
        assert_eq!(quoted.command(), None);
        assert_eq!(quoted.words(), "Check the file `config.jsonc`");
    }

    #[test]
    fn a_fix_in_the_app_leaves_out_the_sentence_that_led_into_the_command() {
        let vault = line(
            "1 login needs signing in again: oauth:anthropic:ada-home. Signing in \
             again usually fixes it: run `ck auth login --provider anthropic --id \
             oauth:anthropic:ada-home --replace`",
        );
        assert_eq!(
            without_lead_in(vault.words()),
            "1 login needs signing in again: oauth:anthropic:ada-home."
        );
        // A reason that ends its sentence, or has only one, stays whole.
        assert_eq!(
            without_lead_in("Sign in to use the vault."),
            "Sign in to use the vault."
        );
        assert_eq!(without_lead_in("Sign in again with"), "Sign in again with");
    }

    #[test]
    fn a_row_says_its_health_reason_figures_and_place_in_the_brain() {
        let vault = row("claustrum", "Credential Vault", HealthWord::Degraded);
        let trouble = line("1 login needs signing in again. `ck auth login`");
        assert_eq!(
            spoken(
                &vault,
                Some(&trouble),
                &cpu(2),
                &figures::memory(Some(48_000_000))
            ),
            "Credential Vault, degraded: 1 login needs signing in again. CPU 0.2%, \
             memory 48 MB. In the brain: a thin sheet deep under the side."
        );
    }

    #[test]
    fn a_figure_nobody_gave_is_said_as_not_reported() {
        let planner = row("prefrontal", "Agent Coordination", HealthWord::Healthy);
        assert_eq!(
            spoken(&planner, None, &Figure::default(), &memory(None)),
            "Agent Coordination, healthy. CPU not reported, memory not reported. \
             In the brain: the front of the brain, which plans."
        );
    }

    #[test]
    fn a_module_the_brain_has_no_part_for_leaves_out_the_brain() {
        let unknown = row("reed-reader", "Reader", HealthWord::NotReported);
        assert_eq!(
            spoken(
                &unknown,
                None,
                &cpu(0),
                &figures::memory(Some(1_500_000_000))
            ),
            "Reader, not reported. CPU 0%, memory 1.5 GB."
        );
    }

    #[test]
    fn memory_is_the_trees_where_measured_and_otherwise_the_modules_own() {
        let resources = |memory: Option<u64>| -> Option<RootResources> {
            Some(
                serde_json::from_value(json!({
                    "status": "ok", "reason": null, "cpu_user_ms": 1, "cpu_system_ms": 1,
                    "memory_bytes": memory, "memory_kind": null, "swap_bytes": null,
                }))
                .unwrap(),
            )
        };
        let tree = |memory: Option<u64>| -> Option<ProcessTree> {
            Some(
                serde_json::from_value(json!({
                    "measured_at_ms": null, "cpu_ms": 1, "memory_bytes": memory,
                    "memory_kind": null, "process_count": 2, "source": null,
                    "bound": null, "own": null,
                }))
                .unwrap(),
            )
        };
        let module = |resources, tree| ModuleResources {
            module_id: "aft".into(),
            resources,
            tree,
            tree_unavailable: None,
            cpu_last_hour: None,
        };
        assert_eq!(
            memory(Some(&module(
                resources(Some(5_200_000_000)),
                tree(Some(9_800_000_000))
            )))
            .text(),
            "9.8 GB"
        );
        assert_eq!(
            memory(Some(&module(resources(Some(48_000_000)), None))).text(),
            "48 MB"
        );
        // A tree the daemon measured without its memory is not the module's
        // own process: the figure is absent.
        assert_eq!(
            memory(Some(&module(resources(Some(48_000_000)), tree(None)))).text(),
            "—"
        );
        assert_eq!(memory(Some(&module(None, None))).text(), "—");
        assert_eq!(memory(None).text(), "—");
    }

    #[test]
    fn running_for_counts_from_the_live_root_and_is_a_dash_without_one() {
        let snapshot = decode_spawn_snapshot(
            json!({
                "cursor": {"daemon_incarnation": "reed-fixture-daemon", "seq": 1},
                "ring_bound": 4096,
                "live": [{
                    "module_id": "reed-reader", "pid": 4201, "spawn_generation": 1,
                    "spawned_at_ms": 1_793_600_000_000_i64,
                }],
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        let now = 1_793_600_000_000 + (6 * 60 + 54) * 60_000;
        assert_eq!(
            running_for(now, Some(&snapshot), "reed-reader").text(),
            "6h 54m"
        );
        assert_eq!(running_for(now, Some(&snapshot), "claustrum").text(), "—");
        assert_eq!(running_for(now, None, "reed-reader").text(), "—");
    }

    #[test]
    fn a_row_ends_with_its_word_unless_healthy_and_only_trouble_is_washed() {
        let memory = figures::memory(Some(866_000_000));
        assert_eq!(
            glance(HealthWord::Healthy, memory.clone()),
            Glance::Memory(memory.clone())
        );
        assert_eq!(
            glance(HealthWord::Degraded, memory.clone()),
            Glance::Word(HealthWord::Degraded)
        );
        assert_eq!(
            glance(HealthWord::TurnedOff, memory),
            Glance::Word(HealthWord::TurnedOff)
        );
        assert_eq!(tint(HealthWord::Degraded), Some(Tint::Degraded));
        assert_eq!(tint(HealthWord::Failing), Some(Tint::Failing));
        for word in [
            HealthWord::Healthy,
            HealthWord::NotReported,
            HealthWord::TurnedOff,
        ] {
            assert_eq!(tint(word), None, "{word:?}");
        }
    }

    #[test]
    fn the_card_is_the_short_form_of_the_details() {
        let vault = row("claustrum", "Credential Vault", HealthWord::Degraded);
        let trouble = line("1 login needs signing in again. `ck auth login`");
        let figures = [cpu(2), figures::memory(Some(48_000_000)), Figure::default()];
        let shown = card(&vault, Some(&trouble), figures);
        assert_eq!(shown.name, "Credential Vault");
        assert_eq!(shown.module_id, "claustrum");
        assert_eq!(shown.aside, None);
        assert_eq!(shown.reason, Some("1 login needs signing in again."));
        assert_eq!(
            shown
                .figures
                .iter()
                .map(|(label, figure)| (*label, figure.text()))
                .collect::<Vec<_>>(),
            [
                ("CPU now", "0.2%"),
                ("Memory", "48 MB"),
                ("Running for", "—")
            ]
        );
        assert_eq!(shown.in_the_brain, Some("A thin sheet deep under the side"));
        assert_eq!(shown.hint, CARD_HINT);

        let planner = row("prefrontal", "Agent Coordination", HealthWord::Healthy);
        let calm = card(&planner, None, Default::default());
        assert_eq!(calm.aside, Some(RUNNING_NORMALLY));
        assert_eq!(calm.reason, None);
    }
}
