//! What the lists and dialogs for a chat's commands show.
//!
//! A sheet is the dialog that opens when someone picks a command. A preview
//! is the module's reply describing what the command would do now with the
//! given settings, or why it cannot run. Settings settle when typing pauses
//! or the person commits an edit, so the app asks about the whole edit at
//! once. A preview settles when its request gets a reply or fails.
//!
//! An attempt is one request to run a command, kept with its reply so the
//! sheet can show what happened. A retry sends the same request and id so
//! the module can answer without applying the change twice. The input gate
//! checks that a person's press authorizes the exact change about to be sent.

use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::commands::{Action, Lead, Row, Section};
use crate::gate::Operation;
use crate::input::RETURN;
use crate::wire::commands::{
    self, AppPreviewRequest, AppRunRequest, Arg, ArgKind, AttemptState, Command, CommandPreview,
    Commands, Confirmation, Figure, Given, ListedCommand, Preview, Subject, Table, Unready,
};
use crate::wire::transcript::{Key, Readable};

/// How long the person must keep the run button or its key down to confirm.
pub const HOLD: Duration = crate::hold::DURATION;
/// How long to wait after typing before asking for a new preview.
pub const SETTLE: Duration = Duration::from_millis(400);

/// A slash word searches the list; a word with an argument must name one row.
#[derive(Debug, PartialEq, Eq)]
pub struct Slash<'a> {
    name: &'a str,
    rest: Option<&'a str>,
}

/// What follows the slash when the entire message box holds a slash word.
fn filter(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('/')?;
    (!rest.chars().any(char::is_whitespace)).then_some(rest)
}

/// A command search or an exact invocation from the whole message box.
pub fn slash(text: &str) -> Option<Slash<'_>> {
    if let Some(word) = filter(text) {
        return Some(Slash {
            name: word,
            rest: None,
        });
    }
    if text.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    let (name, rest) = text.strip_prefix('/')?.split_once(char::is_whitespace)?;
    (!name.is_empty()).then_some(Slash {
        name,
        rest: Some(rest.trim_start()),
    })
}

fn slash_name(word: &str) -> String {
    let word = word.to_lowercase().replace('_', "-");
    word.strip_prefix("ctx-").unwrap_or(&word).to_owned()
}

// The desktop already has a hold dialog that binds the stop to the reviewed
// session and turn. Don't offer a second route through a module command.
fn uses_stop_dialog(row: &ListedCommand) -> bool {
    row.module == "prefrontal" && row.command.id == "stop_everything"
}

/// The matching titles or ids, in the order the modules list them.
fn offered<'a>(listed: &'a [ListedCommand], filter: &str) -> Vec<&'a ListedCommand> {
    let filter = filter.to_lowercase();
    let alias = slash_name(&filter);
    listed
        .iter()
        .filter(|c| !uses_stop_dialog(c))
        .filter(|c| {
            c.command.title.to_lowercase().contains(&filter) || c.command.id.contains(&filter) || {
                c.command
                    .title
                    .to_lowercase()
                    .replace('_', "-")
                    .contains(&alias)
                    || slash_name(&c.command.id).contains(&alias)
            }
        })
        .collect()
}

/// A row owned by the app, not an operation listed by a module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalSlash {
    Context,
    Dreamer,
    Unknown,
}

impl LocalSlash {
    const LINKS: [(&str, Self); 2] = [("status", Self::Context), ("dream", Self::Dreamer)];

    pub fn title(self) -> &'static str {
        match self {
            Self::Context => "Context",
            Self::Dreamer => "Dreamer",
            Self::Unknown => "Magic Context in CortexKit has no such command.",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Context => "What this chat’s Fonso has in mind, and its notes",
            Self::Dreamer => "Nightly upkeep of this project, and Run now",
            Self::Unknown => "",
        }
    }
}

#[derive(Clone)]
pub enum SlashItem<'a> {
    Command(&'a ListedCommand),
    Local(LocalSlash),
    StopEverything(String),
}

impl<'a> Slash<'a> {
    pub fn namespaced(&self) -> bool {
        self.name
            .to_ascii_lowercase()
            .replace('_', "-")
            .starts_with("ctx-")
    }

    pub fn rest(&self) -> Option<&'a str> {
        self.rest
    }

    /// Completing a namespaced word by typing a space or pressing Return
    /// stops the search: a near match must not be sent or picked by mistake.
    pub fn rows<'b>(&self, listed: &'b [ListedCommand], finished: bool) -> Vec<SlashItem<'b>> {
        let namespaced = self.namespaced();
        let name = slash_name(self.name);
        if namespaced && let Some((_, link)) = LocalSlash::LINKS.iter().find(|(id, _)| *id == name)
        {
            return vec![SlashItem::Local(*link)];
        }
        if self.rest().is_some() || namespaced && finished {
            let mut matches = listed
                .iter()
                .filter(|c| !uses_stop_dialog(c) && slash_name(&c.command.id) == name);
            // More than one match is not a single command the person named.
            if let Some(command) = matches.next().filter(|_| matches.next().is_none()) {
                return vec![SlashItem::Command(command)];
            }
            return if namespaced {
                vec![SlashItem::Local(LocalSlash::Unknown)]
            } else {
                Vec::new()
            };
        }
        let mut rows: Vec<_> = offered(listed, self.name)
            .into_iter()
            .map(SlashItem::Command)
            .collect();
        if namespaced {
            rows.extend(
                LocalSlash::LINKS.into_iter().filter_map(|(id, link)| {
                    id.starts_with(&name).then_some(SlashItem::Local(link))
                }),
            );
        }
        rows
    }

    /// Keep a Fonso's own controls available even before the list of commands
    /// arrives. Context commands and arguments belong to their own handlers.
    pub fn chat_rows<'b>(
        &self,
        listed: &'b [ListedCommand],
        finished: bool,
        model: &crate::model::Model,
        agent: &str,
    ) -> Vec<SlashItem<'b>> {
        let mut rows = self.rows(listed, finished);
        if self.rest.is_none()
            && !self.namespaced()
            && "stop-everything".starts_with(&slash_name(self.name))
            && let Some(title) = super::stop_all::command(model, agent)
        {
            rows.push(SlashItem::StopEverything(title));
        }
        rows
    }
}

/// The first setting may take an argument; later settings always start at their defaults.
pub fn initial_settings(args: &[Arg], rest: Option<&str>) -> Vec<Given> {
    let mut given: Vec<_> = args.iter().map(commands::given_default).collect();
    if let (Some(first), Some(rest)) = (args.first(), rest.filter(|rest| !rest.is_empty()))
        && matches!(first.kind, ArgKind::Number | ArgKind::Text)
    {
        let picked = Given::Typed(rest.to_owned());
        if commands::settings(std::slice::from_ref(first), std::slice::from_ref(&picked)).is_ok() {
            given[0] = picked;
        }
    }
    given
}

/// Moves the highlight by `by` rows, wrapping at either end. `count` must be
/// nonzero because there is nothing to highlight in an empty list.
pub fn step(at: usize, count: usize, by: isize) -> usize {
    (at as isize + by).rem_euclid(count as isize) as usize
}

/// No list is known until the chat has a readable host and the host answers.
pub fn chat_commands<'a>(
    all: &'a Commands,
    chat: &Key,
    host: Readable,
) -> Option<(Subject, &'a [ListedCommand])> {
    let subject = Subject::session(all.subject(chat, host)?.clone());
    let listed = &all.list(&subject)?.reply.as_ref()?.commands;
    Some((subject, listed))
}

/// The request for a preview at the command's defaults, or none if a value
/// still needs to be given. A list row can show the summary in that case.
pub fn params(subject: &Subject, module: &str, command: &Command) -> Option<AppPreviewRequest> {
    let given: Vec<_> = command.args.iter().map(commands::given_default).collect();
    let args = commands::settings(&command.args, &given).ok()?;
    Some(AppPreviewRequest::new(
        module,
        command.id.clone(),
        subject.clone(),
        args,
    ))
}

/// One command in the list that opens above the message box on a slash word.
pub struct SlashRow {
    /// The command's name on the first line.
    pub title: String,
    /// The module's display name beside the title, not its wire identifier.
    pub module: String,
    /// The quieter line underneath: a summary, preview, or reason.
    pub line: String,
    /// False only if a preview says the command cannot run. Such a row is
    /// dimmed, but can still be picked to read why. A row without a preview
    /// looks available; this flag does not authorize a run.
    pub available: bool,
}

/// Words and availability for a list row, using a preview of the defaults
/// when one exists.
pub fn slash_row(
    all: &Commands,
    listed: &ListedCommand,
    params: Option<&AppPreviewRequest>,
) -> SlashRow {
    let (line, available) = preview_line(all, params, &listed.command.summary);
    SlashRow {
        title: listed.command.title.clone(),
        module: commands::module_name(&listed.module),
        line,
        available,
    }
}

/// The summary before a preview arrives, the reason if unavailable, or the
/// module's one line with its first fact and figure. The boolean is false
/// only when a preview explicitly says the command is unavailable.
pub fn preview_line(
    all: &Commands,
    params: Option<&AppPreviewRequest>,
    summary: &str,
) -> (String, bool) {
    let Some(preview) = params
        .and_then(|params| all.preview(params))
        .and_then(|held| held.reply.as_ref())
    else {
        return (summary.to_owned(), true);
    };
    if !preview.available {
        return (reason(preview).to_owned(), false);
    }
    let mut line = vec![preview.effect.clone().unwrap_or_else(|| summary.to_owned())];
    if let Some(fact) = preview.facts.as_ref().and_then(|facts| facts.first()) {
        line.push(fact_words(&serde_json::to_value(fact).unwrap_or(Value::Null)).text);
    }
    if let Some(figure) = &preview.figure {
        line.push(format!(
            "{} {}",
            figure.label.to_lowercase(),
            figure_value(figure, figure.value)
        ));
    }
    (line.join(" · "), true)
}

/// The chat's Commands section in module list order. Picking a row opens
/// its sheet without running it. Search matches the module and summary even
/// when the row draws a live preview instead of the summary.
pub fn palette_entries(chat: &Key, listed: &[ListedCommand]) -> Section {
    Section::new(
        "Commands",
        listed
            .iter()
            .filter(|listed| !uses_stop_dialog(listed))
            .map(|listed| {
                Row::new(
                    &listed.command.title,
                    Lead::Command,
                    Action::Command {
                        chat: chat.clone(),
                        module: listed.module.clone(),
                        id: listed.command.id.clone(),
                    },
                )
                .detail(format!(
                    "{} · {}",
                    commands::module_name(&listed.module),
                    listed.command.summary
                ))
            })
            .collect(),
    )
}

/// Names the exact action the input gate authorizes: the command, the chat,
/// the settings, and the preview version the person saw. A new run gets its
/// request id only when confirmed, so an operation named at the start of a
/// hold has no request id. A retry includes the old id to name one attempt.
pub fn bound_operation(request: &AppRunRequest, retry: bool) -> Operation {
    let mut body = serde_json::to_value(request).expect("a command request encodes");
    if !retry {
        body.as_object_mut()
            .expect("a request is an object")
            .remove("request_id");
    }
    Operation {
        kind: if retry {
            "commands.try_again"
        } else {
            "commands.run"
        },
        target: request.module.clone(),
        choice: body.to_string(),
    }
}

/// Names a new run for a press or the start of a hold, but only if the
/// current preview can be run with these settings.
pub fn operation(all: &Commands, params: &AppPreviewRequest) -> Option<Operation> {
    let preview = all.runnable(params)?;
    Some(bound_operation(
        &AppRunRequest::new(params.clone(), &preview.version, "authorization"),
        false,
    ))
}

/// Names a retry of the kept request, or none if that attempt no longer
/// offers Try again.
pub fn try_again_operation(all: &Commands, id: &str) -> Option<Operation> {
    all.try_again_request(id).map(|r| bound_operation(&r, true))
}

/// The command's name, source and effects at the top of the sheet.
pub struct Header<'a> {
    /// The command's display title.
    pub title: &'a str,
    /// The module's display name next to the title.
    pub module: String,
    /// The module's description, even before a preview is read.
    pub summary: &'a str,
    /// The recognized effects, in the order the module declares them.
    pub tags: Vec<Tag>,
}

/// A short label describing one effect of the command.
pub struct Tag {
    /// The words on the tag, such as “Only reads.”
    pub words: &'static str,
    /// Whether to emphasize the tag. Read-only and reversible effects use
    /// ordinary styling; other recognized effects stand out.
    pub strong: bool,
}

/// Builds the heading from the command declaration, independently of any
/// live reply. An unknown effect does not get a tag.
pub fn header<'a>(module: &str, command: &'a Command) -> Header<'a> {
    Header {
        title: &command.title,
        module: commands::module_name(module),
        summary: &command.summary,
        tags: command
            .effects
            .iter()
            .filter_map(|effect| {
                Some(Tag {
                    words: commands::effect_words(effect)?,
                    strong: !matches!(effect.as_str(), "read" | "reversible"),
                })
            })
            .collect(),
    }
}

/// What the sheet needs to draw one editable or module-supplied setting.
pub struct Setting<'a> {
    /// The module's label beside the control and for a screen reader.
    pub label: &'a str,
    /// The declared kind, which tells the sheet what control to draw.
    pub kind: ArgKind,
    /// The value the control currently holds, even if it is not yet valid.
    pub given: Given,
    /// Whether to mark the field “Needed” because there is no default.
    /// A toggle already supplies on or off and does not get the mark.
    pub needed: bool,
    /// The advice to show under this control if its value is invalid.
    pub error: Option<&'static str>,
}

/// Combines the module's field declaration with the value on screen. A
/// validation error belongs only to the field named in `wanted`.
pub fn setting<'a>(
    arg: &'a Arg,
    given: Given,
    wanted: &Result<Map<String, Value>, Unready>,
) -> Setting<'a> {
    Setting {
        label: &arg.label,
        kind: arg.kind,
        needed: arg.default.is_none() && !matches!(given, Given::Toggle(_)),
        given,
        error: match wanted {
            Err(Unready::Wrong { key, words }) if *key == arg.key => Some(words),
            _ => None,
        },
    }
}

/// Mark beside a field that has no default and must be filled in.
pub const NEEDED: &str = "Needed";
/// Placeholder in a choice control with no option picked yet.
pub const CHOOSE: &str = "Choose";
/// Text in place of an input for a setting the sheet cannot edit.
pub const SET_BY_MODULE: &str = "Set by its module";

/// Whether the settings on screen no longer match the request being
/// previewed, so that request must not be used to run the command.
pub fn changing(
    params: Option<&AppPreviewRequest>,
    wanted: &Result<Map<String, Value>, Unready>,
) -> bool {
    wanted.as_ref().ok() != params.map(|params| &params.args)
}

/// The preview to draw, which can be for earlier settings while an edit is
/// waiting for its own reply.
pub struct SelectedPreview<'a> {
    /// The kept read to draw, if any. It can hold a reply or an error.
    pub held: Option<&'a CommandPreview>,
    /// Whether to draw the preview dimmed to show that its figures may not
    /// describe the settings on screen. A faded preview cannot be run.
    pub faded: bool,
    /// The words beside “NOW” about how and when figures update. The sheet
    /// shows these words only when drawing a preview reply.
    pub caption: Option<&'static str>,
}

/// Use the new preview once it settles (even if the read failed). Until
/// then the last one that came stays on screen, faded.
pub fn select_preview<'a>(
    all: &'a Commands,
    params: Option<&AppPreviewRequest>,
    shown: &mut Option<AppPreviewRequest>,
    wanted: &Result<Map<String, Value>, Unready>,
    has_settings: bool,
) -> SelectedPreview<'a> {
    let changing = changing(params, wanted);
    let current = params.and_then(|params| all.preview(params));
    let settled = current.is_some_and(|held| held.reply.is_some() || held.failed.is_some());
    if settled {
        *shown = params.cloned();
    }
    let (held, faded) = match params {
        None => (None, false),
        Some(params) if settled || shown.as_ref() == Some(params) => (current, changing),
        Some(_) => match shown.as_ref().and_then(|shown| all.preview(shown)) {
            Some(earlier) => (Some(earlier), true),
            None => (current, changing),
        },
    };
    let caption = if !has_settings {
        Some("· updates while open")
    } else if wanted.is_err() {
        None
    } else if changing || faded {
        Some("· updating…")
    } else {
        Some("· updates as you change it")
    };
    SelectedPreview {
        held,
        faded,
        caption,
    }
}

/// The meaning the sheet conveys with a fact's colour or a result notice.
/// The apps choose the actual colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Ordinary text, with no special significance.
    Neutral,
    /// Information worth drawing attention to, not a success or warning.
    Info,
    /// A favourable status or an outcome that took effect or was scheduled.
    Success,
    /// A caution, such as a preview that changed before a run.
    Warning,
    /// A serious status or a request the module refused.
    Danger,
    /// Muted text for a fact's dash when its value could not be read.
    Quiet,
}

/// One reported value, ready to draw in a fact tile or table cell.
pub struct Fact {
    /// What the value describes.
    pub label: String,
    /// The value in display words, including units or a dash if unreadable.
    pub text: String,
    /// The meaning to convey when styling the value.
    pub tone: Tone,
}

/// Occipital words numbers for every app. Keep the label of a fact it
/// refuses, with a dash for the value, rather than hiding the other facts.
pub fn fact_words(fact: &Value) -> Fact {
    use occipital_lang::Tone as Source;
    match occipital_lang::format_fact(fact) {
        Ok(formatted) => Fact {
            label: formatted.label,
            text: formatted.text,
            tone: match formatted.tone {
                Source::Neutral => Tone::Neutral,
                Source::Info => Tone::Info,
                Source::Success => Tone::Success,
                Source::Warning => Tone::Warning,
                Source::Danger => Tone::Danger,
            },
        },
        Err(error) => {
            crate::log_line!("commands: a fact this app can't word: {error}");
            Fact {
                label: fact["label"].as_str().unwrap_or("").to_owned(),
                text: "—".into(),
                tone: Tone::Quiet,
            }
        }
    }
}

/// Formats every fact in the order received, retaining unreadable ones as
/// dashes so a bad value does not hide the rest.
pub fn facts<T: serde::Serialize>(facts: &[T]) -> Vec<Fact> {
    facts
        .iter()
        .map(|fact| fact_words(&serde_json::to_value(fact).unwrap_or(Value::Null)))
        .collect()
}

fn figure_value(figure: &Figure, value: f64) -> String {
    fact_words(&json!({"label": figure.label, "value": value, "unit": figure.unit})).text
}

/// A single numerical measure from a preview, with an optional comparison.
pub struct FigureWords<'a> {
    /// What the measure describes, such as “Context after.”
    pub label: &'a str,
    /// The value the preview reports, formatted with its units.
    pub now: String,
    /// The earlier value, with “was” already included, if one was reported.
    pub was: Option<String>,
    /// A visual comparison for a ratio, not for a count or other unit.
    pub bar: Option<Bar>,
}

/// The fill lengths for a ratio bar, each as a share of its full width.
pub struct Bar {
    /// The preview's value, limited to the range zero through one.
    pub now: f32,
    /// The earlier value on the same scale, if the preview includes one.
    pub was: Option<f32>,
}

/// Formats both values in the module's declared unit and gives ratio
/// figures bar lengths that fit inside the bar even for out-of-range values.
pub fn figure_words(figure: &Figure) -> FigureWords<'_> {
    let share = |value: f64| value.clamp(0., 1.) as f32;
    FigureWords {
        label: &figure.label,
        now: figure_value(figure, figure.value),
        was: figure
            .was
            .map(|was| format!("was {}", figure_value(figure, was))),
        bar: (figure.unit == "ratio").then(|| Bar {
            now: share(figure.value),
            was: figure.was.map(share),
        }),
    }
}

/// The preview's table with its formatted values and any visible headings.
pub struct TableWords<'a> {
    /// Headings for the value columns, shown only when there is more than one.
    pub columns: Option<&'a [String]>,
    /// The rows in the order they were reported.
    pub rows: Vec<TableRow<'a>>,
}

/// One labelled row of a preview's table.
pub struct TableRow<'a> {
    /// The text at the start of the row, before its values.
    pub label: &'a str,
    /// The values in column order, each with its own wording and tone.
    pub cells: Vec<Fact>,
}

/// Formats each table value like a fact, using the row's label for context.
/// A single value column needs no heading because the row names it.
pub fn table_words(table: &Table) -> TableWords<'_> {
    TableWords {
        columns: (table.columns.len() > 1).then_some(&table.columns),
        rows: table
            .rows
            .iter()
            .map(|row| TableRow {
                label: &row.label,
                cells: row
                    .cells
                    .iter()
                    .map(|cell| {
                        let mut fact = serde_json::to_value(cell).unwrap_or(Value::Null);
                        if let Some(object) = fact.as_object_mut() {
                            object.insert("label".into(), Value::String(row.label.clone()));
                        }
                        fact_words(&fact)
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// The notice about a run that has answered, been refused, or gone stale.
pub struct Callout {
    /// How to distinguish success, caution and refusal at a glance.
    pub tone: Tone,
    /// The person-facing outcome or reason.
    pub words: &'static str,
    /// Any results the module reported with its answer, drawn below the notice.
    pub facts: Vec<Fact>,
}

/// The notice for a finished attempt. While a request is still out, the
/// footer says what it is waiting for instead.
pub fn callout(state: Option<&AttemptState>) -> Option<Callout> {
    let (tone, words, facts) = match state? {
        AttemptState::Answered(reply) => (
            if commands::outcome_done(&reply.outcome) {
                Tone::Success
            } else if commands::nothing_to_do(&reply.outcome).is_some()
                || commands::outcome_words(&reply.outcome) == commands::UNKNOWN_OUTCOME
            {
                // Neither a no-op nor an unrecognized outcome proves a failure.
                Tone::Info
            } else {
                Tone::Warning
            },
            commands::outcome_words(&reply.outcome),
            reply.facts.as_deref().map(facts).unwrap_or_default(),
        ),
        AttemptState::Stale => (
            Tone::Warning,
            commands::outcome_words("preview_stale"),
            Vec::new(),
        ),
        AttemptState::NotReady => (
            Tone::Warning,
            commands::outcome_words("not_ready"),
            Vec::new(),
        ),
        AttemptState::Refused { failure, .. } => (Tone::Danger, failure.words(), Vec::new()),
        AttemptState::Waiting => return None,
    };
    Some(Callout { tone, words, facts })
}

/// The heading above what the command would do now.
pub const NOW: &str = "NOW";
/// The label on the run button while the person is holding it down.
pub const KEEP_HOLDING: &str = "Keep holding…";
/// The accessibility description of a run button that cannot be pressed.
pub const NOT_AVAILABLE: &str = "Not available now";

/// What to draw where the sheet shows the command's preview.
pub enum PreviewBody<'a> {
    /// The command answered, so show its results instead of a preview.
    Hidden,
    /// An explanation of which required setting to give before a read.
    Needed(String),
    /// The brief reading or failure message when there is no preview reply.
    Quiet(&'static str),
    /// The reason a previewed command cannot run now.
    Unavailable(&'static str),
    /// The module described what the command would do.
    Available {
        /// A short description of what would happen, if reported.
        effect: Option<&'a str>,
        /// The individual values shown as tiles, in the module's order.
        facts: Vec<Fact>,
        /// The highlighted measure, optionally with a before-and-after bar.
        figure: Option<FigureWords<'a>>,
        /// The detailed rows and values, if the module included a table.
        table: Option<TableWords<'a>>,
    },
}

fn reason(preview: &Preview) -> &'static str {
    commands::reason_words(preview.reason.as_deref().unwrap_or(""))
}

/// Chooses between the preview's contents, the reason they are missing, or
/// hiding the preview when the sheet has results to show instead.
pub fn preview_body<'a>(
    held: Option<&'a CommandPreview>,
    wanted: &Result<Map<String, Value>, Unready>,
    state: Option<&AttemptState>,
) -> PreviewBody<'a> {
    if matches!(state, Some(AttemptState::Answered(_))) {
        return PreviewBody::Hidden;
    }
    if let Err(unready @ Unready::Needed { .. }) = wanted {
        return PreviewBody::Needed(unready.words());
    }
    let Some(preview) = held.and_then(|held| held.reply.as_ref()) else {
        return PreviewBody::Quiet(
            held.and_then(|held| held.failed.as_ref())
                .map_or("Reading…", |failure| failure.words()),
        );
    };
    if !preview.available {
        return PreviewBody::Unavailable(reason(preview));
    }
    PreviewBody::Available {
        effect: preview.effect.as_deref(),
        facts: preview.facts.as_deref().map(facts).unwrap_or_default(),
        figure: preview.figure.as_ref().map(figure_words),
        table: preview.table.as_ref().map(table_words),
    }
}

/// Runs the command when a single press is enough.
pub const RUN_HINT: &str = "Run";
/// The command needs a held key, not a tap.
pub const HOLD_HINT: &str = "Hold 1.5 seconds";
/// The previous attempt can be retried.
pub const RETRY_HINT: &str = "Try again";

/// The run was sent, or goes on after its answer, whether the sheet stays
/// open or not.
pub const KEEPS_GOING: &str = "Closing this doesn’t stop it.";

/// The explanation and control at the bottom of the sheet.
pub struct Footer<'a> {
    /// The confirmation instruction or status hint beside the control;
    /// empty when there is nothing to add.
    pub hint: String,
    /// The button, waiting label, or absence of a control.
    pub control: RunControl<'a>,
}

/// The sheet's run control and what the person can do with it now.
pub enum RunControl<'a> {
    /// No control, for a preview-only command or an answered run.
    None,
    /// A noninteractive label while the run or its approval is pending.
    Busy(&'static str),
    /// A button labelled “Try again” that resends the kept request.
    Retry(&'static str),
    /// A command that can be confirmed with a single press.
    Press {
        /// The command title shown on the button.
        title: &'a str,
        /// Whether the button can run the command on the current preview.
        enabled: bool,
    },
    /// A command that needs a sustained press before it can run.
    Hold {
        /// The command title shown on the button before the hold starts.
        title: &'a str,
        /// Whether the current preview lets the person start a hold.
        enabled: bool,
    },
}

/// Chooses the footer from the command's confirmation rule and the latest
/// attempt. A control for a new run is enabled only when the caller has
/// checked that the current settings and preview can run (`runnable`).
pub fn footer<'a>(
    command: &'a Command,
    name: &str,
    state: Option<&AttemptState>,
    preview: Option<&Preview>,
    runnable: bool,
) -> Footer<'a> {
    let confirmation = commands::confirmation(command);
    let control = |control| Footer {
        control,
        hint: String::new(),
    };
    if confirmation == Confirmation::NoRun {
        return control(RunControl::None);
    }
    match state {
        Some(AttemptState::Waiting) => {
            return Footer {
                hint: KEEPS_GOING.into(),
                control: RunControl::Busy(
                    if confirmation == Confirmation::HoldThenModuleApproval {
                        "Waiting for approval on this computer"
                    } else {
                        "Running…"
                    },
                ),
            };
        }
        Some(AttemptState::Refused {
            try_again: true, ..
        }) => return control(RunControl::Retry("Try again")),
        Some(AttemptState::Answered(_)) => return control(RunControl::None),
        _ => {}
    }
    let hint = match confirmation {
        _ if !preview.is_some_and(|p| p.available) => preview
            .map(|_| "This can change by itself. You can leave this open.".to_owned())
            .unwrap_or_default(),
        Confirmation::Press => String::new(),
        Confirmation::HoldThenModuleApproval => format!(
            "Hold the button, or {RETURN}, for 1.5 seconds. Then its module asks you to approve it on this computer."
        ),
        _ if command.effects.iter().any(|e| e == "context_change") => format!(
            "Hold the button, or {RETURN}, for 1.5 seconds. {name} sees the change at its next request."
        ),
        _ => format!("Hold the button, or {RETURN}, for 1.5 seconds."),
    };
    let title = &command.title;
    let control = if confirmation == Confirmation::Press {
        RunControl::Press {
            title,
            enabled: runnable,
        }
    } else {
        RunControl::Hold {
            title,
            enabled: runnable,
        }
    };
    Footer { hint, control }
}

#[cfg(test)]
mod tests;
