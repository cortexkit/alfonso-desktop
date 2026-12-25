//! A chat's settings as data: the kinds of thing a chat holds, the four
//! levels that are named sets of values for them, and what each is called.
//!
//! A level says how much of the Fonso's work the chat shows, from its
//! messages alone to everything. A person's changes apply to every chat at
//! that level, without changing which level the pane has picked.
//!
//! The table of the four levels (`fixtures/rune-chat/README.md` shows
//! every form).

use serde::{Deserialize, Serialize};

/// A kind of thing in a chat that the settings can show, group or shorten.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Thinking,
    Commentary,
    Shell,
    Edits,
    Reads,
    Workers,
    /// Messages to other Fonsos.
    Sent,
    /// What arrives from others.
    Arrivals,
    /// What comes with a call's result.
    Rides,
    Housekeeping,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::Thinking,
        Kind::Commentary,
        Kind::Shell,
        Kind::Edits,
        Kind::Reads,
        Kind::Workers,
        Kind::Sent,
        Kind::Arrivals,
        Kind::Rides,
        Kind::Housekeeping,
        Kind::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Thinking => "Thinking",
            Kind::Commentary => "Commentary",
            Kind::Shell => "Commands",
            Kind::Edits => "Edits",
            Kind::Reads => "Reading and searching",
            Kind::Workers => "Workers",
            Kind::Sent => "Messages to other Fonsos",
            Kind::Arrivals => "What arrives from others",
            Kind::Rides => "What comes with a result",
            Kind::Housekeeping => "Housekeeping",
            Kind::Other => "Other tools",
        }
    }

    /// Whether the kind can stand outside the stretch of work it happened
    /// in. What comes with a call's result can't: it goes where its call
    /// goes.
    pub fn can_stand_apart(self) -> bool {
        self != Kind::Rides
    }

    /// What the kind's short form is, for the kinds that have one.
    pub fn short_form(self) -> Option<&'static str> {
        match self {
            Kind::Thinking => Some("Three lines of each piece"),
            Kind::Commentary => Some("One line"),
            Kind::Shell => Some("Without their output"),
            Kind::Sent | Kind::Arrivals => Some("One line each"),
            Kind::Rides => Some("A sign on the call"),
            Kind::Edits | Kind::Reads | Kind::Workers | Kind::Housekeeping | Kind::Other => None,
        }
    }

    /// The kinds that are the work itself, which the Activity level counts
    /// in a stretch's line.
    fn is_work(self) -> bool {
        matches!(
            self,
            Kind::Shell | Kind::Edits | Kind::Reads | Kind::Workers | Kind::Other
        )
    }
}

/// What the settings do with one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KindView {
    /// Whether it shows at all. A hidden kind doesn't end a stretch, so
    /// the work on either side of it stays in the same stretch.
    pub show: bool,
    /// Whether it belongs to the stretch of work it happened in, or stands
    /// in the chat by itself.
    pub group: bool,
    /// Whether it is kept to its short form.
    pub collapse: bool,
}

// Name each kind on disk: an older build must reject a file with kinds it
// does not understand, not silently apply the values to different kinds.
macro_rules! kinds {
    ($($field:ident: $variant:ident),+ $(,)?) => {
        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Kinds { $($field: KindView),+ }

        impl Kinds {
            fn new(make: impl Fn(Kind) -> KindView) -> Self {
                Self { $($field: make(Kind::$variant)),+ }
            }

            fn get(&self, kind: Kind) -> KindView {
                match kind { $(Kind::$variant => self.$field),+ }
            }

            fn get_mut(&mut self, kind: Kind) -> &mut KindView {
                match kind { $(Kind::$variant => &mut self.$field),+ }
            }
        }
    };
}

kinds! {
    thinking: Thinking,
    commentary: Commentary,
    shell: Shell,
    edits: Edits,
    reads: Reads,
    workers: Workers,
    sent: Sent,
    arrivals: Arrivals,
    rides: Rides,
    housekeeping: Housekeeping,
    other: Other,
}

/// How the stretches of work stand in the chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stretches {
    Hidden,
    /// One line each.
    Collapsed,
    /// The newest open, older ones one line.
    Older,
    /// All open.
    Open,
}

impl Stretches {
    pub const ALL: [Self; 4] = [Self::Hidden, Self::Collapsed, Self::Older, Self::Open];

    pub fn label(self) -> &'static str {
        match self {
            Stretches::Hidden => "Not shown",
            Stretches::Collapsed => "One line each",
            Stretches::Older => "Newest open, older one line",
            Stretches::Open => "All open",
        }
    }
}

/// A chat's settings, whole. An override must name every value: missing
/// members are not a partial set of edits to the current default table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    /// Whether the Fonso's messages are in bubbles, as in a messaging app.
    pub bubbles: bool,
    pub stretches: Stretches,
    /// How long each call took.
    pub time: bool,
    /// What each result costs, in tokens.
    pub tokens: bool,
    /// The mark on a call's result that Magic Context will drop from the
    /// model's context.
    pub seal: bool,
    /// Lines between calls.
    pub lines: bool,
    kinds: Kinds,
}

impl View {
    pub fn kind(&self, kind: Kind) -> KindView {
        self.kinds.get(kind)
    }

    pub fn kind_mut(&mut self, kind: Kind) -> &mut KindView {
        self.kinds.get_mut(kind)
    }

    /// There is nowhere to group a row when stretches are hidden. Keep the
    /// saved choice so it takes effect again when the person shows them.
    pub fn grouping_available(&self) -> bool {
        self.stretches != Stretches::Hidden
    }

    pub fn displayed_kind(&self, kind: Kind) -> KindView {
        let mut value = self.kind(kind);
        value.group &= self.grouping_available();
        value
    }

    /// Whether Occipital's Simple view, which includes messages and asks
    /// but not the Fonso's work, has everything this pane needs to show.
    pub fn shows_no_work(&self) -> bool {
        self.stretches == Stretches::Hidden && Kind::ALL.iter().all(|&kind| !self.kind(kind).show)
    }
}

/// The levels, least to most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Conversation,
    /// What a following chat shows when the technical level is unknown.
    #[default]
    Activity,
    Work,
    Everything,
}

impl Level {
    pub const ALL: [Level; 4] = [
        Level::Conversation,
        Level::Activity,
        Level::Work,
        Level::Everything,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Level::Conversation => "Conversation",
            Level::Activity => "Activity",
            Level::Work => "Work",
            Level::Everything => "Everything",
        }
    }

    /// What the level shows, in a sentence that names the chat's Fonso.
    pub fn says(self, agent: &str) -> String {
        match self {
            Level::Conversation => {
                format!("Messages only. While {agent} works, one line says what it is doing.")
            }
            Level::Activity => "Messages, and between them one line for each stretch of work. A press opens it.".into(),
            Level::Work => "The newest stretch open, call by call, with thinking and the mark of what is to be dropped. Older stretches are one line.".into(),
            Level::Everything => "Every call, housekeeping too, with all thinking, times, token costs and what arrived, in full.".into(),
        }
    }

    /// [`Self::says`] for a chat that never marks what is to be dropped from
    /// its context, as a quick session's never does.
    pub fn says_without_drops(self, agent: &str) -> String {
        match self {
            Level::Work => "The newest stretch open, call by call, with thinking. Older stretches are one line.".into(),
            _ => self.says(agent),
        }
    }

    /// The level's default values, before the person's changes.
    pub fn view(self) -> View {
        let each = |show: fn(Kind) -> bool, group: fn(Kind) -> bool, collapse: bool| {
            Kinds::new(|kind| KindView {
                show: show(kind),
                group: group(kind),
                collapse,
            })
        };
        match self {
            Level::Conversation => View {
                bubbles: true,
                stretches: Stretches::Hidden,
                time: false,
                tokens: false,
                seal: false,
                lines: false,
                kinds: each(|_| false, |_| true, true),
            },
            Level::Activity => View {
                bubbles: true,
                stretches: Stretches::Collapsed,
                time: false,
                tokens: false,
                seal: false,
                lines: false,
                kinds: each(
                    |kind| kind.is_work() || matches!(kind, Kind::Sent | Kind::Arrivals),
                    |_| true,
                    true,
                ),
            },
            Level::Work => View {
                bubbles: false,
                stretches: Stretches::Older,
                time: false,
                tokens: false,
                seal: true,
                lines: false,
                kinds: each(|kind| kind != Kind::Housekeeping, |_| true, true),
            },
            Level::Everything => View {
                bubbles: false,
                stretches: Stretches::Open,
                time: true,
                tokens: true,
                seal: true,
                lines: false,
                // Messages to and from others stand by themselves here.
                kinds: each(
                    |_| true,
                    |kind| !matches!(kind, Kind::Sent | Kind::Arrivals),
                    false,
                ),
            },
        }
    }
}

/// The chat column's widths, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Width {
    Focused,
    #[default]
    Comfortable,
    Wide,
}

impl Width {
    pub const ALL: [Self; 3] = [Self::Focused, Self::Comfortable, Self::Wide];

    pub fn label(self) -> &'static str {
        match self {
            Self::Focused => "Focused",
            Self::Comfortable => "Comfortable",
            Self::Wide => "Wide",
        }
    }

    pub fn points(self) -> f32 {
        match self {
            Width::Focused => 560.,
            Width::Comfortable => 720.,
            Width::Wide => 960.,
        }
    }
}

/// The choices saved with a Chat pane, independent of the Fonso it shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detail {
    /// No pick means the pane follows the person's technical level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    /// Panes written without a width keep the original width.
    #[serde(default)]
    pub width: Width,
}

impl Detail {
    pub fn resolve(self, technical_level: Level) -> ResolvedDetail {
        ResolvedDetail {
            level: self.level.unwrap_or(technical_level),
            width: self.width,
        }
    }
}

/// A chat reader's level and width after applying the person's technical level.
#[derive(Clone, Copy, Debug, Default)]
pub struct ResolvedDetail {
    pub level: Level,
    pub width: Width,
}

/// The whole sets the person has changed, as kept in `chat-levels.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Levels {
    /// No entry keeps the default Conversation values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    conversation: Option<View>,
    /// No entry keeps the default Activity values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    activity: Option<View>,
    /// No entry keeps the default Work values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    work: Option<View>,
    /// No entry keeps the default Everything values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    everything: Option<View>,
}

impl Levels {
    /// A damaged file or one from a build with unknown settings has no
    /// effect. Keep the file intact and log why it could not be used.
    pub fn from_text(text: &str) -> Self {
        match serde_json::from_str::<Self>(text) {
            Ok(mut levels) => {
                for level in Level::ALL {
                    if !levels.changed(level) {
                        levels.reset(level);
                    }
                }
                levels
            }
            Err(error) => {
                log_line!("chat-levels.json could not be read: {error}");
                Self::default()
            }
        }
    }

    pub fn to_text(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self)
    }

    fn saved(&self, level: Level) -> &Option<View> {
        match level {
            Level::Conversation => &self.conversation,
            Level::Activity => &self.activity,
            Level::Work => &self.work,
            Level::Everything => &self.everything,
        }
    }

    fn saved_mut(&mut self, level: Level) -> &mut Option<View> {
        match level {
            Level::Conversation => &mut self.conversation,
            Level::Activity => &mut self.activity,
            Level::Work => &mut self.work,
            Level::Everything => &mut self.everything,
        }
    }

    pub fn view(&self, level: Level) -> View {
        self.saved(level).clone().unwrap_or_else(|| level.view())
    }

    pub fn changed(&self, level: Level) -> bool {
        self.saved(level)
            .as_ref()
            .is_some_and(|view| *view != level.view())
    }

    /// Saves a whole set only while it differs from the default, and
    /// reports whether readers of the level have anything new to show.
    pub fn set(&mut self, level: Level, view: View) -> bool {
        let new = (view != level.view()).then_some(view);
        let saved = self.saved_mut(level);
        if *saved == new {
            return false;
        }
        *saved = new;
        true
    }

    pub fn reset(&mut self, level: Level) -> bool {
        self.saved_mut(level).take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// The stable id each kind has in the pinned JSON. The table names no
    /// ids, so these come from the variants: the Shell kind takes the id of
    /// the words the panel shows for it ("Commands"), the rest lowercase
    /// their variant. The phone app pins the JSON and matches these ids.
    fn kind_id(kind: Kind) -> &'static str {
        match kind {
            Kind::Thinking => "thinking",
            Kind::Commentary => "commentary",
            Kind::Shell => "commands",
            Kind::Edits => "edits",
            Kind::Reads => "reads",
            Kind::Workers => "workers",
            Kind::Sent => "sent",
            Kind::Arrivals => "arrivals",
            Kind::Rides => "rides",
            Kind::Housekeeping => "housekeeping",
            Kind::Other => "other",
        }
    }

    /// The stable id each level has in the pinned JSON, from its variant.
    /// Wasteful to look up anywhere else: the levels' saved file names the
    /// variants themselves.
    fn level_id(level: Level) -> &'static str {
        match level {
            Level::Conversation => "conversation",
            Level::Activity => "activity",
            Level::Work => "work",
            Level::Everything => "everything",
        }
    }

    fn stretches_id(stretches: Stretches) -> &'static str {
        match stretches {
            Stretches::Hidden => "hidden",
            Stretches::Collapsed => "collapsed",
            Stretches::Older => "older",
            Stretches::Open => "open",
        }
    }

    fn width_id(width: Width) -> &'static str {
        match width {
            Width::Focused => "focused",
            Width::Comfortable => "comfortable",
            Width::Wide => "wide",
        }
    }

    /// The whole table as the pinned JSON holds it: kinds in the table's
    /// order, then levels in order with each level's default values keyed
    /// by kind id, then the stretch choices, the widths, and the level a
    /// new chat pane opens with. A level's sentence uses the literal
    /// placeholder `{agent}` where it names the chat's Fonso; the
    /// Activity sentence names none.
    /// A kind's `short` is whether the settings keep it to its short form.
    fn export_text() -> String {
        use serde_json::{Map, Value};
        let kinds: Vec<Value> = Kind::ALL
            .iter()
            .map(|&kind| {
                serde_json::json!({
                    "id": kind_id(kind),
                    "label": kind.label(),
                    "short_form": kind.short_form(),
                    "can_stand_apart": kind.can_stand_apart(),
                })
            })
            .collect();
        let levels: Vec<Value> = Level::ALL
            .iter()
            .map(|&level| {
                let view = level.view();
                let mut defaults = Map::new();
                for &kind in &Kind::ALL {
                    let shown = view.kind(kind);
                    defaults.insert(
                        kind_id(kind).to_string(),
                        serde_json::json!({
                            "show": shown.show,
                            "group": shown.group,
                            "short": shown.collapse,
                        }),
                    );
                }
                serde_json::json!({
                    "id": level_id(level),
                    "name": level.name(),
                    "sentence": level.says("{agent}"),
                    "defaults": Value::Object(defaults),
                    "stretches": stretches_id(view.stretches),
                    "bubbles": view.bubbles,
                    "time": view.time,
                    "tokens": view.tokens,
                    "seal": view.seal,
                    "lines": view.lines,
                })
            })
            .collect();
        let stretches: Vec<Value> = Stretches::ALL
            .iter()
            .map(|&choice| {
                serde_json::json!({
                    "id": stretches_id(choice),
                    "label": choice.label(),
                })
            })
            .collect();
        let widths: Vec<Value> = Width::ALL
            .iter()
            .map(|&width| {
                serde_json::json!({
                    "id": width_id(width),
                    "label": width.label(),
                    "points": width.points(),
                    "default": width == Width::default(),
                })
            })
            .collect();
        let mut text = serde_json::to_string_pretty(&serde_json::json!({
            "kinds": kinds,
            "levels": levels,
            "stretches": stretches,
            "widths": widths,
            "default_level": level_id(Level::default()),
        }))
        .expect("the table serialises to JSON");
        text.push('\n');
        text
    }

    /// The files the fixture's manifest lists, in the manifest's order.
    /// Both pinned JSON files and this manifest are checked below; the
    /// tool table's own test owns `tool-kinds.json` but this manifest
    /// covers it, so regenerating either JSON file rewrites the manifest
    /// from the files that are there.
    const MANIFEST_FILES: [&str; 3] = ["README.md", "chat-levels.json", "tool-kinds.json"];

    fn write_manifest(dir: &std::path::Path) {
        let mut out = String::new();
        for name in MANIFEST_FILES {
            let Ok(bytes) = std::fs::read(dir.join(name)) else {
                continue;
            };
            out.push_str(&format!("{}  {name}\n", hex::encode(Sha256::digest(bytes))));
        }
        std::fs::write(dir.join("SHA256SUMS"), out).expect("the manifest writes");
    }

    fn check_manifest(dir: &std::path::Path) {
        let manifest = std::fs::read_to_string(dir.join("SHA256SUMS")).expect("the manifest reads");
        assert!(
            manifest.ends_with('\n'),
            "SHA256SUMS ends each line, last one included"
        );
        let mut names = Vec::new();
        for line in manifest.lines() {
            let (expected, name) = line
                .split_once("  ")
                .expect("SHA256SUMS lines are '<hash>  <name>'");
            let bytes =
                std::fs::read(dir.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(hex::encode(Sha256::digest(bytes)), expected, "{name}");
            names.push(name.to_string());
        }
        let wanted: Vec<String> = MANIFEST_FILES.iter().map(|name| name.to_string()).collect();
        assert_eq!(names, wanted, "SHA256SUMS lists exactly {MANIFEST_FILES:?}");
    }

    // The phone app pins a copy of this table (`fixtures/chat-levels-v1/`)
    // and tests its own table against that copy, so this test keeps the
    // checked-in JSON equal to the table, byte for byte. With
    // `REGENERATE_CHAT_LEVELS=1` the test writes the JSON and refreshes the
    // manifest instead, so a change to the table regenerates the fixture.
    #[test]
    fn exported_chat_levels_match_the_pinned_json() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/chat-levels-v1");
        let text = export_text();
        if std::env::var("REGENERATE_CHAT_LEVELS").is_ok() {
            std::fs::write(dir.join("chat-levels.json"), &text).expect("the JSON writes");
            write_manifest(&dir);
            return;
        }
        let pinned =
            std::fs::read_to_string(dir.join("chat-levels.json")).expect("the pinned JSON reads");
        assert_eq!(
            pinned, text,
            "chat-levels.json differs from the table; regenerate it with REGENERATE_CHAT_LEVELS=1"
        );
        check_manifest(&dir);
    }

    #[test]
    fn the_simple_read_depends_on_values_not_the_level_name() {
        let mut conversation = Level::Conversation.view();
        assert!(conversation.shows_no_work());
        conversation.kind_mut(Kind::Shell).show = true;
        assert!(!conversation.shows_no_work());
        conversation.kind_mut(Kind::Shell).show = false;
        conversation.stretches = Stretches::Open;
        assert!(!conversation.shows_no_work());
        assert!(!Level::Activity.view().shows_no_work());
    }

    #[test]
    fn the_three_widths_have_their_points() {
        assert_eq!(Width::ALL.map(Width::points), [560., 720., 960.]);
        assert_eq!(Detail::default().width, Width::Comfortable);
    }

    #[test]
    fn tuning_saves_one_whole_set_and_reset_leaves_nothing_changed() {
        let mut levels = Levels::default();
        let mut tuned = Level::Work.view();
        tuned.time = true;
        assert!(levels.set(Level::Work, tuned.clone()));
        assert!(!levels.set(Level::Work, tuned.clone()));
        let disk = levels.to_text().unwrap();
        let wire: serde_json::Value = serde_json::from_str(&disk).unwrap();
        assert_eq!(wire.as_object().unwrap().len(), 1);
        assert_eq!(wire["work"]["kinds"]["shell"]["show"], true);
        assert_eq!(wire["work"]["time"], true);
        let mut opened = Levels::from_text(&disk);
        assert!(opened.changed(Level::Work));
        assert_eq!(opened.view(Level::Work), tuned);
        assert_eq!(opened.view(Level::Activity), Level::Activity.view());
        assert!(opened.reset(Level::Work));
        assert!(!opened.reset(Level::Work));
        assert_eq!(opened.to_text().unwrap(), "{}");
    }

    #[test]
    fn damaged_or_unknown_levels_files_apply_no_changes() {
        let mut levels = Levels::default();
        let mut tuned = Level::Work.view();
        tuned.time = true;
        levels.set(Level::Work, tuned);
        let valid = levels.to_text().unwrap();
        let unknown_level = valid.replacen('{', "{\"custom\": null,", 1);
        let unknown_kind = valid.replacen("\"shell\"", "\"unknown\"", 1);
        let renamed_switch = valid.replacen("\"time\"", "\"duration\"", 1);
        let partial = r#"{"work":{"time":true}}"#;
        for file in [&unknown_level, &unknown_kind, &renamed_switch, partial, "{"] {
            assert_eq!(Levels::from_text(file), Levels::default());
        }
    }

    // The four levels and the items each shows.
    #[test]
    fn each_level_shows_its_own_kinds() {
        let conversation = Level::Conversation.view();
        assert!(conversation.bubbles);
        assert_eq!(conversation.stretches, Stretches::Hidden);
        assert!(Kind::ALL.iter().all(|kind| !conversation.kind(*kind).show));

        let activity = Level::Activity.view();
        assert_eq!(activity.stretches, Stretches::Collapsed);
        let shown: Vec<Kind> = Kind::ALL
            .into_iter()
            .filter(|kind| activity.kind(*kind).show)
            .collect();
        assert_eq!(
            shown,
            [
                Kind::Shell,
                Kind::Edits,
                Kind::Reads,
                Kind::Workers,
                Kind::Sent,
                Kind::Arrivals,
                Kind::Other
            ]
        );
        assert!(!activity.seal && !activity.time && !activity.tokens);

        let work = Level::Work.view();
        assert!(!work.bubbles && work.seal && !work.time);
        assert_eq!(work.stretches, Stretches::Older);
        assert!(!work.kind(Kind::Housekeeping).show);
        assert!(work.kind(Kind::Thinking).show && work.kind(Kind::Thinking).collapse);

        let everything = Level::Everything.view();
        assert!(everything.time && everything.tokens && everything.seal);
        assert_eq!(everything.stretches, Stretches::Open);
        assert!(Kind::ALL.iter().all(|kind| {
            let view = everything.kind(*kind);
            view.show && !view.collapse
        }));
        // Only messages to and from others stand outside their stretch.
        let apart: Vec<Kind> = Kind::ALL
            .into_iter()
            .filter(|kind| !everything.kind(*kind).group)
            .collect();
        assert_eq!(apart, [Kind::Sent, Kind::Arrivals]);
    }
}
