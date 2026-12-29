//! What the review dialog shows of a checked review, block by block, in
//! the order it draws them, in the dialog's words: the package's own
//! lines, the warnings that stand over the review, each module's part
//! beside its exact package and version, the sign-ins to connect, the
//! lists to pick from, and for an update, what uses the package.
//!
//! Only what the review's own facts say is shown. A count the service
//! leaves out is a dash, never zero; an empty list of what a flow can read
//! or change says "Nothing" only because the flow's module says so; an
//! update whose change in access couldn't be checked says that, never
//! "unchanged".

use std::collections::BTreeSet;

use super::assess::on_github;
use super::words::{self, Noun};
use super::{
    ACCESS_UNCHECKED, Access, Assessment, Compared, FleetChange, FlowCard, NOT_CHECKED, NOT_OURS,
    NewAccess, Operation, Outside, Part, PluginAccess, PluginCard, Reviewed, Together,
};
use crate::panes::catalog::package_label;
use crate::phrases::{and_list, capitalized};
use crate::wire::persona_authoring::github_skill;
use crate::wire::projects::catalog_uses::UserKind;
use crate::wire::projects::review::{DiffChange, Need, PackageRef, Pick, ReviewUse};

mod plugin_view;
pub mod update;

use plugin_view::plugin;
pub use plugin_view::{
    ACCESS_CHANGES, ACTION_CHANGES, FONSO_ACCESS, FONSOS_KEEP_ACCESS, FONSOS_LOSE_ACCESS,
    FONSOS_NEED_ACCESS, Group, GroupRow, NEW_CONNECTION, NEW_SIGN_IN, NO_CONNECTION,
    REMOVED_CONNECTION, REMOVED_SIGN_IN, REQUESTED_ACCESS, RowChange, SERVICE_CONNECTION, SIGN_IN,
    SIGN_IN_AFTER, SIGN_IN_BEFORE, has_asking_actions, note_open_approvals, still_to_allow,
    supports_open_approvals,
};

/// The words for a package the change adds.
pub const WILL_INSTALL: &str = "Will install";
/// The words for a package the change keeps as it is installed.
pub const ALREADY_INSTALLED: &str = "Already installed";
/// The label of the persona a persona builds on.
pub const PARENT_PERSONA: &str = "Parent persona";
/// What a flow can read and change.
pub const CAN_READ: &str = "Can read";
pub const CAN_CHANGE: &str = "Can change";
/// What a flow's module says it reads or changes when it says nothing.
pub const NOTHING: &str = "Nothing";
/// A plugin's rows.
pub const ADDRESS: &str = "Address";
pub const BEFORE: &str = "Before";
pub const AFTER: &str = "After";
pub const READ_TOOLS: &str = "Read tools";
pub const WRITE_TOOLS: &str = "Write tools";
pub const TOOLS: &str = "Tools";
pub const INCLUDED_SKILLS: &str = "Included skills";
/// What a plugin whose server lists its tools once connected says of them.
pub const FROM_SERVER: &str = "The server supplies the list after you connect.";
/// A count the service leaves out.
pub const DASH: &str = "\u{2014}";
/// The warning over an update that moves a plugin to another address.
pub const ADDRESS_CHANGES: &str = "The server address changes";
pub const ADDRESS_CHANGES_BODY: &str = "Existing access does not carry over to the new address.";
/// The disclosures of a card.
pub const DETAILS: &str = "Details";
pub const SOURCE_CODE: &str = "Source code";
pub const COMPARE_FILES: &str = "Compare files";
/// The caption over the lists to pick from.
pub const CHOOSE: &str = "Choose what it may use";
/// The caption over what uses an updated package.
pub const USED_BY: &str = "Used by";
/// What an updated package nothing uses says.
pub const NO_USES: &str = "No Fonsos";
/// What an open comparison says while it is read.
pub const COMPARING: &str = "Comparing the two versions\u{2026}";
/// What a comparison says when the service left some files' text
/// differences out.
pub const DIFFS_LEFT_OUT: &str = "Some files\u{2019} differences aren\u{2019}t shown.";

/// How one file of a comparison changed.
pub fn file_change(change: &DiffChange) -> &'static str {
    match change {
        DiffChange::Added => "Added",
        DiffChange::Changed => "Changed",
        DiffChange::Removed => "Removed",
        // A checked comparison has none: it ends the review instead.
        DiffChange::Unrecognized(_) => "Changed",
    }
}

/// The lines under a comparison's files. The service's one word that it
/// shortened the reply covers both a cut list of uses and left-out text
/// differences, so differences are said to be left out only when the uses
/// were listed in full; the uses are counted in full either way.
pub fn compared_notes(compared: &Compared) -> Vec<String> {
    let mut notes = Vec::new();
    if compared.truncated && !compared.uses_truncated {
        notes.push(DIFFS_LEFT_OUT.to_owned());
    }
    let uses = compared.used_by_total;
    notes.push(match uses {
        0 => "Nothing uses this package.".to_owned(),
        1 => "1 thing uses this package.".to_owned(),
        _ => format!("{uses} things use this package."),
    });
    notes
}

/// The release's own title, which the review's heading shows over the
/// line that names the exact package: the title its publisher gave the very
/// release the review is of. None when it gave none, or only the package's
/// own name again.
pub fn release_title(reviewed: &Reviewed) -> Option<&str> {
    let opening = reviewed.opening();
    let subject = &reviewed.review().subject;
    (subject.name == opening.package && subject.version == opening.version)
        .then_some(subject.title.as_deref())
        .flatten()
        .filter(|title| !title.trim().is_empty() && *title != opening.package)
}

/// The version an update moves the reviewed package from. None for any
/// other review.
pub fn updated_from(reviewed: &Reviewed) -> Option<&str> {
    let root = reviewed.opening().package.as_str();
    match &reviewed.assessment().line(root)?.change {
        Some(FleetChange::Updated { from }) => Some(from),
        _ => None,
    }
}

/// The version in the line under the review's title, after its publisher,
/// or both versions of an update ("1.0.0 → 1.0.1").
pub fn meta_versions(version: &str, from: Option<&str>) -> String {
    match from {
        Some(from) => format!("{from} \u{2192} {version}"),
        None => format!("Version {version}"),
    }
}

/// The caption over the flows a persona brings: "2 flows from this
/// persona", or "from this parent" when the persona it builds on brings
/// them.
pub fn flows_from(count: usize, parent: bool) -> String {
    let flows = if count == 1 {
        "automation"
    } else {
        "automations"
    };
    let from = if parent { "parent" } else { "persona" };
    format!("{count} {flows} from this {from}")
}

/// What one package of the review shows on its row, from its fleet row.
pub fn change_words(change: &FleetChange) -> String {
    match change {
        FleetChange::Added => WILL_INSTALL.into(),
        FleetChange::AlreadyInstalled => ALREADY_INSTALLED.into(),
        FleetChange::Updated { from } => format!("Will update from {}", short(from)),
        FleetChange::Removed => "Will remove".into(),
    }
}

/// The first characters of a commit, as GitHub shows one. A version is
/// shown whole.
fn short(version: &str) -> &str {
    let commit = version.len() == 40
        && version
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'));
    if commit { &version[..7] } else { version }
}

/// A package's name and what stands quietly behind it: its version, or for
/// a skill on GitHub its repository and commit.
pub fn named(package: &str, version: &str) -> (String, String) {
    match github_skill(package) {
        Some((repository, skill)) => (
            skill.to_owned(),
            format!("from {}, {}", on_github(repository), short(version)),
        ),
        None => (package.to_owned(), version.to_owned()),
    }
}

/// How one part of a review is named: by the title the Catalog's list has
/// for it, with its version quietly behind, or by its exact name while no
/// title is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartName {
    pub name: String,
    pub version: String,
    /// The package's exact name where a title stands in its place. The
    /// title comes from the publisher; only this says which package it is.
    pub exact: Option<String>,
}

impl PartName {
    pub fn new(package: &str, version: &str, title: Option<&str>) -> Self {
        let (exact, version) = named(package, version);
        let name = match title.map(str::trim).filter(|title| !title.is_empty()) {
            // A skill on GitHub is in no list that could give it a title.
            Some(title) if github_skill(package).is_none() => package_label(package, Some(title)),
            _ => exact.clone(),
        };
        Self {
            exact: (name != exact).then_some(exact),
            name,
            version,
        }
    }

    /// The same for a screen reader, which has no tooltip to look into.
    pub fn spoken(&self) -> String {
        match &self.exact {
            Some(exact) => format!("{}, {exact}, {}", self.name, self.version),
            None => format!("{}, {}", self.name, self.version),
        }
    }
}

/// The body of the warning about skills that come from one repository on
/// GitHub.
fn github_body(repository: &str, skills: &[&str]) -> String {
    let named: Vec<String> = skills
        .iter()
        .map(|skill| format!("\u{201c}{skill}\u{201d}"))
        .collect();
    let subject = match named.as_slice() {
        [] => String::new(),
        [one] => format!("The skill {one} comes"),
        several => format!("The skills {} come", and_list(several)),
    };
    format!(
        "{subject} from {}. This computer asks you to verify it\u{2019}s you.",
        on_github(repository)
    )
}

/// The body of the warning about a package not published by CortexKit:
/// its publisher, and for a package the review is not of, which one.
pub fn not_ours_body(outside: &Outside, root: &str) -> String {
    if outside.package == root {
        format!(
            "The publisher is {}. This computer asks you to verify it\u{2019}s you.",
            outside.scope
        )
    } else {
        format!(
            "{} {} is published by {}. This computer asks you to verify it\u{2019}s you.",
            outside.package, outside.version, outside.scope
        )
    }
}

/// A box over the review that warns: a label and a line under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Callout {
    pub label: String,
    pub body: Option<String>,
}

/// One package of the review that no card of a module shows, on its own
/// row: its role, its exact name and version, and what the change does to
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageRow {
    pub role: String,
    pub package: Option<PackageRef>,
    pub status: Option<String>,
    pub skills: Option<Fact>,
    /// The package has a pair of archives the update moves it between.
    pub comparable: bool,
}

/// One row of a card: its label and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: &'static str,
    pub words: String,
}

impl super::Line {
    /// A dependency already installed can carry skill files without a
    /// service card. Show them on whichever row represents the package.
    pub fn skills(&self) -> Option<Fact> {
        (!self.bundled_skills.is_empty()).then(|| Fact {
            label: INCLUDED_SKILLS,
            words: self.bundled_skills.join("\n"),
        })
    }
}

/// A flow's card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowView<'a> {
    pub card: &'a FlowCard,
    pub facts: Vec<Fact>,
    /// What the card says under its rows: its warnings, and a change in
    /// access that couldn't be checked.
    pub warnings: Vec<String>,
    /// The package has a pair of archives the update moves it between.
    pub comparable: bool,
}

/// A plugin's card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginView<'a> {
    pub card: &'a PluginCard,
    pub title: &'a str,
    pub facts: Vec<Fact>,
    pub warnings: Vec<String>,
    pub comparable: bool,
    /// The permissions it requests or how its update changes them, then the
    /// actions its update removes, drawn in this order before the card.
    pub groups: Vec<Group>,
    /// For an update with groups or a removed connection, what happens to
    /// the Fonsos' permission to use the plugin, drawn after the groups.
    pub fonso_access: Option<&'static str>,
    /// The caption the card stands under after its groups; none when the
    /// module's own caption, drawn before the card, stands over it.
    pub caption: Option<&'static str>,
    /// Whether the card shows its own title: not when the review's heading
    /// already says the same over the reviewed plugin's only card.
    pub show_title: bool,
    /// Whether the card names its package's publisher, when the review
    /// doesn't already name that publisher for the package being installed.
    pub show_publisher: bool,
}

/// One block of the review, in the order the dialog draws them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block<'a> {
    /// A line under the package's identity.
    Lead(String),
    Callout(Callout),
    /// A flow's new access, with the box that allows it.
    NewAccess(&'a NewAccess),
    Package(PackageRow),
    Caption(String),
    Flow(FlowView<'a>),
    /// The same read-only tool warning applies to every plugin below it.
    SharedPluginWarning(String),
    Plugin(PluginView<'a>),
    /// A module's plain report, as it wrote it.
    Report(&'a str),
    /// The comparison of a package's two archives, which no card or row
    /// shows.
    Compare(&'a str),
    /// The sign-ins to connect, drawn by the Sign-ins & keys rows under
    /// their own caption and note.
    Connections(&'a [Need]),
    /// The lists to pick from, under their caption.
    Picks,
    /// What uses an updated package: its names, and how many more there
    /// are than the list shows.
    UsedBy {
        names: Vec<UseName>,
        more: u64,
    },
}

/// One thing that uses a package, as the dialog names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UseName {
    pub kind: UserKind,
    pub id: String,
}

/// The blocks of `reviewed`, for the change `operation`, of a package the
/// dialog calls a `noun`.
pub fn blocks<'a>(reviewed: &'a Reviewed, operation: Operation, noun: Noun) -> Vec<Block<'a>> {
    let assessment = reviewed.assessment();
    let root = reviewed.opening().package.as_str();
    let lone = lone_plugin(assessment, root);
    let mut blocks = Vec::new();
    let line = assessment.line(root);
    if let Some(line) = line {
        // A summary that only names the plugin's own service again stands
        // on its card already; any other summary is kept.
        let repeats = lone.is_some_and(|card| plugin_view::names_its_service(card, &line.summary));
        if !line.summary.trim().is_empty() && !repeats {
            blocks.push(Block::Lead(line.summary.clone()));
        }
    }
    // Only an incomplete review's list is shown: a complete one names none.
    let review = reviewed.review();
    let unchecked = if review.complete {
        Vec::new()
    } else {
        words::unchecked(&review.incomplete, Some(&review.subject))
    };
    callouts(assessment, root, &unchecked, &mut blocks);
    blocks.extend(assessment.new_access.iter().map(Block::NewAccess));
    // The warning over a review of this one plugin already says its access
    // couldn't be checked; its card doesn't say it again.
    let quiet = lone.is_some()
        && blocks.iter().any(
            |block| matches!(block, Block::Callout(callout) if callout.label == ACCESS_UNCHECKED),
        );
    packages(assessment, root, noun, &mut blocks);
    parts(
        assessment,
        root,
        release_title(reviewed),
        noun,
        quiet,
        noun == Noun::Skill && operation == Operation::Add,
        &mut blocks,
    );
    // Every pair of archives the update claims can be compared, from the
    // card or row of its package, or on its own when neither shows it.
    for pair in &assessment.comparable {
        let shown = blocks.iter().any(|block| match block {
            Block::Flow(view) => view.comparable && view.card.package == pair.package,
            Block::Plugin(view) => view.comparable && view.card.package == pair.package,
            Block::Package(row) => {
                row.comparable
                    && row
                        .package
                        .as_ref()
                        .is_none_or(|one| one.package == pair.package)
            }
            _ => false,
        });
        if !shown {
            blocks.push(Block::Compare(&pair.package));
        }
    }
    if !assessment.connections.is_empty() {
        blocks.push(Block::Connections(&assessment.connections));
    }
    if !assessment.picks.is_empty() {
        // A list of Fonsos asks its own question as its heading; any other
        // lists stand under the caption.
        let fonsos_alone = assessment
            .picks
            .iter()
            .all(|pick| super::picks::for_fonsos(&assessment.picks, &pick.key));
        if !fonsos_alone {
            blocks.push(Block::Caption(CHOOSE.into()));
        }
        blocks.push(Block::Picks);
    }
    if let (Operation::Update, Some(total), Some(update)) = (
        operation,
        assessment.used_by_total,
        reviewed.review().update.as_ref(),
    ) {
        let names: Vec<UseName> = update
            .used_by
            .iter()
            .filter_map(|one| match one {
                ReviewUse::Listed { user, .. } => Some(UseName {
                    kind: user.kind,
                    id: user.id.clone(),
                }),
                ReviewUse::Unrecognized(_) => None,
            })
            .collect();
        let more = total.saturating_sub(names.len() as u64);
        if !ticked_already(&names, more, &assessment.picks) {
            blocks.push(Block::Caption(used_by_caption(&names, more)));
            blocks.push(Block::UsedBy { names, more });
        }
    }
    blocks
}

/// Whether the lists to tick opened with exactly the Fonsos of `names`
/// ticked, who then stand first in them: naming them again under the lists
/// would say nothing new. That nobody uses the package is said nowhere else.
fn ticked_already(names: &[UseName], more: u64, picks: &[Pick]) -> bool {
    let used: BTreeSet<&str> = names.iter().map(|one| one.id.as_str()).collect();
    let ticked: BTreeSet<&str> = picks
        .iter()
        .filter(|pick| super::picks::for_fonsos(picks, &pick.key))
        .flat_map(|pick| pick.preselected.iter().flatten())
        .map(String::as_str)
        .collect();
    more == 0
        && !used.is_empty()
        && names.iter().all(|one| one.kind == UserKind::Agent)
        && used == ticked
}

/// Whether the review asks, in one of its lists, which Fonsos may use the
/// plugin `package`.
fn asks_who_may_use(assessment: &Assessment, package: &str) -> bool {
    assessment.picks.iter().any(|pick| {
        super::picks::for_fonsos(&assessment.picks, &pick.key)
            && pick.packages.iter().any(|one| one.package == package)
    })
}

/// The heading over what uses the package. It counts them when every one is
/// a Fonso; a list the service cut may leave out users of another kind.
fn used_by_caption(names: &[UseName], more: u64) -> String {
    let fonsos = more == 0 && names.iter().all(|one| one.kind == UserKind::Agent);
    match names.len() {
        1 if fonsos => format!("{USED_BY} 1 Fonso"),
        many if fonsos && many > 1 => format!("{USED_BY} {many} Fonsos"),
        _ => USED_BY.into(),
    }
}

/// What changes in the access of one plugin of a review of several updates:
/// the parts its own review shows for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessShown<'a> {
    pub warning: Option<Callout>,
    pub plugin: PluginView<'a>,
}

/// What changes in access when `package` is updated in the review
/// `together`: its own changes, and those of each package it brings in.
pub fn access_changes<'a>(together: &'a Together, package: &str) -> Vec<AccessShown<'a>> {
    let mut names = vec![package];
    names.extend(together.brought(package).map(|line| line.name.as_str()));
    together
        .assessment
        .plugins()
        .filter(|card| names.contains(&card.package.as_str()))
        .filter_map(|card| {
            let Some(PluginAccess::Changes(moves)) = &card.access else {
                return None;
            };
            let mut plugin = plugin(card, false, false);
            plugin.show_publisher = card.package != package;
            Some(AccessShown {
                warning: (!moves.is_empty()).then(address_changes),
                plugin,
            })
        })
        .collect()
}

/// Whether two reviews show the same changes in the access of `package`, at
/// the same versions: what the person read for one then holds for the other.
/// The handles a review gives its sign-ins are its own and don't count.
pub fn same_access(a: &Together, b: &Together, package: &str) -> bool {
    let shown = |together: &Together| {
        access_changes(together, package)
            .into_iter()
            .map(|shown| {
                let PluginView {
                    card,
                    title,
                    facts,
                    warnings,
                    groups,
                    fonso_access,
                    ..
                } = shown.plugin;
                let card = (card.package.clone(), card.version.clone());
                let words = (title.to_owned(), facts, warnings, fonso_access);
                (shown.warning, card, words, groups)
            })
            .collect::<Vec<_>>()
    };
    a.moved_from(package) == b.moved_from(package)
        && a.assessment.line(package).map(|line| &line.version)
            == b.assessment.line(package).map(|line| &line.version)
        && shown(a) == shown(b)
}

/// A package that an update brings with it, as its own review says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brought {
    /// What kind of package it is: "Skill".
    role: String,
    pub package: String,
    pub version: String,
    /// What happens to it, and that it isn't CortexKit's own.
    after: Vec<String>,
}

impl Brought {
    /// "Skill · Work tool 1.0.0 · Will install", with the `title` the
    /// Catalog's list has for it.
    pub fn line(&self, title: Option<&str>) -> String {
        let part = PartName::new(&self.package, &self.version, title);
        let named = format!("{} {}", part.name, part.version);
        [&self.role, &named]
            .into_iter()
            .chain(&self.after)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" \u{b7} ")
    }

    /// The exact name behind the `title`, when the line shows a title.
    pub fn exact(&self, title: Option<&str>) -> Option<String> {
        PartName::new(&self.package, &self.version, title).exact
    }
}

/// The packages that `package` brings in.
pub fn brought(together: &Together, package: &str) -> Vec<Brought> {
    together
        .brought(package)
        .map(|line| {
            let mut after: Vec<String> = line.change.iter().map(change_words).collect();
            if !line.origin.first_party {
                after.push(NOT_OURS.to_owned());
            }
            Brought {
                role: capitalized(Noun::of_review(&line.kind).word()),
                package: line.name.clone(),
                version: line.version.clone(),
                after,
            }
        })
        .collect()
}

fn address_changes() -> Callout {
    Callout {
        label: ADDRESS_CHANGES.into(),
        body: Some(ADDRESS_CHANGES_BODY.into()),
    }
}

/// The addresses whose Address rows, on the plugin cards of `blocks`, say
/// "Connected" in place of the "Connect what it needs" section, its rows
/// and its note. Only when the vault has said that every one of the
/// review's `needs` is connected (`rows`, the section's rows as
/// [`crate::connect::section`] words them), each need is a server address
/// that an Address row of a card shows, and no connected row has more to
/// say about permissions an update adds. None otherwise: the section is
/// drawn whole, with its note.
pub fn connected_on_cards<'b>(
    blocks: &'b [Block<'_>],
    assessment: &Assessment,
    needs: &[crate::connect::Need],
    rows: &[crate::connect::Row],
) -> Option<Vec<&'b str>> {
    if needs.is_empty() {
        return None;
    }
    let addresses: Vec<&'b str> = blocks
        .iter()
        .filter_map(|block| match block {
            Block::Plugin(view) => Some(view),
            _ => None,
        })
        .flat_map(|view| &view.facts)
        .filter(|fact| fact.label == ADDRESS)
        .map(|fact| fact.words.as_str())
        .collect();
    let mut marked: Vec<&'b str> = Vec::new();
    for need in needs {
        let resource = need.resource.as_deref()?;
        let shown = addresses.iter().copied().find(|shown| *shown == resource)?;
        let connected = rows
            .iter()
            .any(|row| row.need == *need && row.end == crate::connect::End::Connected);
        if !connected || still_to_allow(assessment, need).is_some() {
            return None;
        }
        if !marked.contains(&shown) {
            marked.push(shown);
        }
    }
    Some(marked)
}

/// The plugin a review is of, when the review changes that plugin alone, with
/// no other package, flow or report, and the plugin has permissions, action
/// changes or a removed connection to show: the review's own warning then
/// speaks for the card, and a summary that only names its service is left
/// to the card. None for any other review.
fn lone_plugin<'a>(assessment: &'a Assessment, root: &str) -> Option<&'a PluginCard> {
    let [line] = assessment.packages.as_slice() else {
        return None;
    };
    let reports = assessment
        .parts
        .iter()
        .any(|part| matches!(part, Part::Report { .. }));
    if line.name != root || reports || assessment.cards().next().is_some() {
        return None;
    }
    let mut plugins = assessment.plugins();
    let (Some(card), None) = (plugins.next(), plugins.next()) else {
        return None;
    };
    (card.package == root && plugin_view::grouped(card)).then_some(card)
}

/// The warnings over the review: each package not published by CortexKit,
/// an address that changes, and why the review can't be approved. The
/// warning that some packages couldn't be checked lists `unchecked` under
/// it, the lines naming each one the service named.
fn callouts(
    assessment: &Assessment,
    root: &str,
    unchecked: &[String],
    blocks: &mut Vec<Block<'_>>,
) {
    // The warning about the package the review is of names its publisher;
    // a package it brings from that same publisher needs no second one.
    let root_scope = assessment
        .outside
        .iter()
        .find(|outside| outside.package == root)
        .map(|outside| outside.scope.as_str());
    let mut repositories: Vec<(&str, Vec<&str>)> = Vec::new();
    for outside in &assessment.outside {
        if let Some((repository, skill)) = github_skill(&outside.package) {
            match repositories.iter_mut().find(|(one, _)| *one == repository) {
                Some((_, skills)) => skills.push(skill),
                None => repositories.push((repository, vec![skill])),
            }
            continue;
        }
        if outside.package != root && Some(outside.scope.as_str()) == root_scope {
            continue;
        }
        blocks.push(Block::Callout(Callout {
            label: NOT_OURS.into(),
            body: Some(not_ours_body(outside, root)),
        }));
    }
    for (repository, skills) in repositories {
        blocks.push(Block::Callout(Callout {
            label: NOT_OURS.into(),
            body: Some(github_body(repository, &skills)),
        }));
    }
    let moves = assessment
        .plugins()
        .any(|card| matches!(&card.access, Some(PluginAccess::Changes(rows)) if !rows.is_empty()));
    if moves {
        blocks.push(Block::Callout(address_changes()));
    }
    let mut reasons: Vec<&'static str> = Vec::new();
    for blocker in &assessment.blockers {
        let words = blocker.words();
        if !reasons.contains(&words) {
            reasons.push(words);
        }
    }
    for reason in reasons {
        let listed = reason == NOT_CHECKED && !unchecked.is_empty();
        blocks.push(Block::Callout(Callout {
            label: reason.into(),
            body: listed.then(|| unchecked.join("\n")),
        }));
    }
}

/// The packages no card shows, each on its own row; a skill reviewed alone
/// says so on its row.
fn packages(assessment: &Assessment, root: &str, noun: Noun, blocks: &mut Vec<Block<'_>>) {
    let carded = |name: &str| {
        assessment.cards().any(|card| card.package == name)
            || assessment.plugins().any(|card| card.package == name)
    };
    let comparable = |name: &str| {
        assessment
            .comparable
            .iter()
            .any(|pair| pair.package == name)
    };
    if noun == Noun::Skill
        && let [line] = assessment.packages.as_slice()
        && line.name == root
    {
        blocks.push(Block::Package(PackageRow {
            role: format!("This {} only", noun.word()),
            package: None,
            status: line.change.as_ref().map(change_words),
            skills: None,
            comparable: comparable(root),
        }));
        return;
    }
    let others = assessment.packages.iter().filter(|line| {
        (line.name != root || !line.bundled_skills.is_empty()) && !carded(&line.name)
    });
    for line in others {
        let role = match line.kind.as_str() {
            "persona" => PARENT_PERSONA.to_owned(),
            kind => capitalized(Noun::of_review(kind).word()),
        };
        blocks.push(Block::Package(PackageRow {
            role,
            package: Some(PackageRef {
                package: line.name.clone(),
                version: line.version.clone(),
            }),
            status: line.change.as_ref().map(change_words),
            skills: line.skills(),
            comparable: comparable(&line.name),
        }));
    }
}

/// The service names the tools in its warning. Only move an exact match
/// across all cards: a different tool list must stay beside its own plugin.
fn shared_read_warning(assessment: &Assessment) -> Option<&str> {
    let mut plugins = assessment.plugins();
    let first = plugins.next()?;
    let second = plugins.next()?;
    let warning = first.warnings.iter().find(|line| {
        line.starts_with("Some tools are treated as read-only, so they run without asking you: ")
    })?;
    (second.warnings.contains(warning) && plugins.all(|card| card.warnings.contains(warning)))
        .then_some(warning.as_str())
}

/// Each module's part, beside its packages. `quiet` is for a review of one
/// plugin whose own warning already says its access couldn't be checked;
/// `title` is the release's own title, which the review's heading shows.
fn parts<'a>(
    assessment: &'a Assessment,
    root: &str,
    title: Option<&str>,
    noun: Noun,
    quiet: bool,
    skill_install: bool,
    blocks: &mut Vec<Block<'a>>,
) {
    let root_origin = assessment.line(root).map(|line| &line.origin);
    let shared_warning = skill_install
        .then(|| shared_read_warning(assessment))
        .flatten();
    let mut above_first = shared_warning;
    let comparable = |name: &str| {
        assessment
            .comparable
            .iter()
            .any(|pair| pair.package == name)
    };
    // The review's only card is the reviewed plugin's.
    let alone = {
        let mut plugins = assessment.plugins();
        assessment.cards().next().is_none()
            && matches!((plugins.next(), plugins.next()), (Some(card), None) if card.package == root)
    };
    for part in &assessment.parts {
        match part {
            Part::Flows { label, cards, .. } => {
                if cards.is_empty() {
                    continue;
                }
                // A persona's flows are counted from the persona that brings
                // them; a flow on its own needs no caption.
                if noun == Noun::Persona {
                    let parent = cards.iter().all(|card| {
                        assessment.line(&card.package).is_some_and(|line| {
                            !line.parents.is_empty() && !line.parents.iter().any(|p| p == root)
                        })
                    });
                    blocks.push(Block::Caption(flows_from(cards.len(), parent)));
                } else if cards.iter().any(|card| card.package != root) {
                    blocks.push(Block::Caption(label.clone()));
                }
                for card in cards {
                    let asked =
                        (assessment.new_access.iter()).any(|one| one.package == card.package);
                    blocks.push(Block::Flow(flow(card, comparable(&card.package), asked)));
                }
            }
            Part::Plugins { label, plugins, .. } => {
                // A plugin with permissions or action changes to show stands
                // under captions of its own, each group before its card; the
                // module's caption stands once, over the first other plugin.
                let mut captioned = false;
                for card in plugins {
                    let mut view = plugin(card, comparable(&card.package), quiet);
                    if let Some(line) = assessment.line(&card.package)
                        && line.version == card.version
                    {
                        view.facts.extend(line.skills());
                    }
                    // The list to tick the Fonsos asks for just this.
                    if view.fonso_access == Some(FONSOS_NEED_ACCESS)
                        && asks_who_may_use(assessment, &card.package)
                    {
                        view.fonso_access = None;
                    }
                    // The review already names the skill's publisher. A
                    // dependency that differs, or has no checked origin, keeps its own line.
                    let same_publisher = skill_install
                        && card
                            .origin
                            .as_ref()
                            .is_some_and(|origin| Some(origin) == root_origin);
                    view.show_publisher = card.package != root && !same_publisher;
                    if view.caption.is_none() && !captioned {
                        // The review's only card is the reviewed plugin's,
                        // which the heading names: the module's caption
                        // says nothing more, nor does a card title that is
                        // the heading's own title.
                        if alone {
                            view.show_title = !title.is_some_and(|title| {
                                title.trim().to_lowercase() == view.title.trim().to_lowercase()
                            });
                        } else {
                            blocks.push(Block::Caption(label.clone()));
                        }
                        captioned = true;
                    }
                    if let Some(warning) = shared_warning {
                        view.warnings.retain(|line| line != warning);
                    }
                    if let Some(warning) = above_first.take() {
                        blocks.push(Block::SharedPluginWarning(format!(
                            "In every plugin below: {warning}"
                        )));
                    }
                    blocks.push(Block::Plugin(view));
                }
            }
            Part::Report { label, text, .. } => {
                blocks.push(Block::Caption(label.clone()));
                blocks.push(Block::Report(text));
            }
        }
    }
}

/// What a flow can read or change, one line each; "Nothing" when its
/// module lists nothing.
fn listed(items: &[String]) -> String {
    if items.is_empty() {
        NOTHING.into()
    } else {
        items.join("\n")
    }
}

/// `asked` is whether the review asks the person, over its cards, to allow what
/// the flow may do beyond its installed version.
fn flow(card: &FlowCard, comparable: bool, asked: bool) -> FlowView<'_> {
    let mut facts = vec![
        Fact {
            label: CAN_READ,
            words: listed(&card.can_read),
        },
        Fact {
            label: CAN_CHANGE,
            words: listed(&card.can_change),
        },
    ];
    facts.extend_from_slice(&card.details);
    if let Some(access) = &card.access {
        facts.push(Fact {
            label: "Permissions",
            words: match access {
                Access::NoChange => "No additional access.".into(),
                Access::Wider(_) if asked => "More than before, for you to allow above.".into(),
                Access::Wider(lines) => {
                    let lines: Vec<_> = lines.iter().map(|line| line.words.as_str()).collect();
                    lines.join("\n")
                }
                Access::Unchecked => "The change in access could not be verified.".into(),
            },
        });
    }
    FlowView {
        card,
        facts,
        warnings: card.warnings.clone(),
        comparable,
    }
}

#[cfg(test)]
mod tests;
