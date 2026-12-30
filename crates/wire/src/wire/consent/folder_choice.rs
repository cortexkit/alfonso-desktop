//! Reads the folder alternatives without relying on the rest of the card.

use serde_json::Value;

use super::Choice;
use crate::visible_text::folder_exact;

#[cfg(test)]
mod recordings;
#[cfg(any(test, feature = "test-support"))]
pub mod sample;
#[cfg(test)]
mod tests;

pub(super) const FEATURE: &str = "folder-choice";
pub const SUGGESTED: &str = "allow_scope";

/// Declares the feature on the answer to a card that offers folders: without
/// it, Approvals refuses the answers with a numbered id. The answers to other
/// cards don't need it and stay as they were recorded.
pub(super) fn declare_on_answer(card: &super::Card, params: &mut Value) {
    if card.folder_choices().is_none() {
        return;
    }
    let features = params["clientFeatures"]
        .as_array_mut()
        .expect("every answer declares its features");
    if !features.iter().any(|name| name == FEATURE) {
        features.push(FEATURE.into());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Read,
    Write,
}

impl Operation {
    pub(super) fn read(operation: &str) -> Option<Self> {
        match operation {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Read => "Always allow reading in",
            Self::Write => "Always allow changes in",
        }
    }
}

/// The option data needed to read the chooser, independently of any card.
pub struct OptionWords<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub folder: Option<&'a str>,
}

pub struct Card<'a> {
    pub operation: &'a str,
    pub options: &'a [OptionWords<'a>],
    pub home: Option<&'a str>,
    pub suggested_is: Option<&'a str>,
    pub paths: &'a [&'a str],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub name: String,
    pub separator: &'static str,
    pub folder: String,
    pub choice: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub id: String,
    pub folder: String,
    pub covers: String,
    display_path: String,
}

impl Words {
    pub fn button(&self, operation: Operation) -> String {
        format!("{} {}", operation.title(), self.display_path)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chooser {
    pub operation: Operation,
    pub pieces: Vec<Piece>,
    /// From the widest offered folder to the narrowest, like the pieces.
    pub choices: Vec<Words>,
    pub suggested: usize,
}

/// A new card can keep a pick only if the answer still means the same folder.
pub fn renewed((id, folder): (&str, &str), new: &Chooser) -> Option<usize> {
    new.choices
        .iter()
        .position(|choice| choice.id == id && choice.folder == folder)
}

pub(super) fn numbered(id: &str) -> bool {
    id.strip_prefix("allow_scope_")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Suggested {
    Project,
    Folder,
}

/// A path is compared one whole component at a time, independently of the
/// computer drawing it. A folder name is not a parent of a longer name.
#[derive(PartialEq, Eq)]
struct Path<'a> {
    root: &'a str,
    components: Vec<&'a str>,
    separator: &'static str,
}

impl<'a> Path<'a> {
    fn read(path: &'a str) -> Option<Self> {
        let (root, rest, separator) = if let Some(rest) = path.strip_prefix('/') {
            ("/", rest, "/")
        } else if let Some(rest) = path.strip_prefix(r"\\") {
            let (server, rest) = rest.split_once('\\')?;
            let (share, tail) = rest.split_once('\\').unwrap_or((rest, ""));
            if !Self::valid_part(server, true) || !Self::valid_part(share, true) {
                return None;
            }
            (&path[..path.len() - tail.len()], tail, "\\")
        } else if matches!(
            path.as_bytes(),
            [b'A'..=b'Z' | b'a'..=b'z', b':', b'\\', ..]
        ) {
            (&path[..3], &path[3..], "\\")
        } else {
            return None;
        };
        let components = if rest.is_empty() {
            Vec::new()
        } else {
            rest.split(separator).collect::<Vec<_>>()
        };
        if !components
            .iter()
            .all(|part| Self::valid_part(part, separator == "\\"))
        {
            return None;
        }
        Some(Self {
            root,
            components,
            separator,
        })
    }

    fn valid_part(part: &str, windows: bool) -> bool {
        !part.is_empty()
            && !matches!(part, "." | "..")
            && (!windows
                || !(part.ends_with(['.', ' '])
                    || part.contains(['/', ':', '*', '?', '"', '<', '>', '|'])))
    }

    fn strictly_in(&self, wider: &Self) -> bool {
        self.root == wider.root
            && self.components.len() > wider.components.len()
            && self.components.starts_with(&wider.components)
    }

    fn prefix(&self, depth: usize) -> String {
        format!(
            "{}{}",
            self.root,
            self.components[..depth].join(self.separator)
        )
    }
}

fn shown_name(name: &str) -> String {
    // Two leading backslashes can be part of a Unix name, not a network path.
    folder_exact(&format!("/{name}"))[1..].to_owned()
}

/// A choice can replace the lasting answer only if every alternative is an
/// unambiguous grant for one folder on the same path.
pub fn read(card: &Card<'_>, _language: sentences::Language) -> Option<Chooser> {
    let operation = Operation::read(card.operation)?;
    let meaning = match card.suggested_is {
        Some("project") => Some(Suggested::Project),
        Some("folder") => Some(Suggested::Folder),
        None => None,
        _ => return None,
    };
    let mut ids = std::collections::BTreeSet::new();
    let mut offered = Vec::<(&str, Path<'_>)>::new();
    let mut suggested = None;
    for option in card.options {
        if !ids.insert(option.id) {
            return None;
        }
        if option.id != SUGGESTED && !numbered(option.id) {
            if option.folder.is_some() {
                return None;
            }
            continue;
        }
        let depth = offered.len();
        if option.id == SUGGESTED {
            suggested = Some(depth);
        } else if option.id != format!("allow_scope_{}", depth + 1) {
            return None;
        }
        if option.label.trim().is_empty() || depth >= 8 {
            return None;
        }
        let folder = Path::read(option.folder?)?;
        if folder.components.is_empty()
            || offered
                .last()
                .is_some_and(|(_, narrower)| !narrower.strictly_in(&folder))
        {
            return None;
        }
        offered.push((option.id, folder));
    }
    let project = suggested?;
    if offered.len() < 2 {
        return None;
    }
    let narrowest = &offered.first()?.1;
    let home = card.home.and_then(Path::read).filter(|home| {
        home.separator == "/" && !home.components.is_empty() && narrowest.strictly_in(home)
    });
    if home
        .as_ref()
        .is_some_and(|home| !offered.last().unwrap().1.strictly_in(home))
    {
        return None;
    }
    let shown_depth = home.as_ref().map_or(0, |home| home.components.len());
    let mut pieces = vec![Piece {
        name: folder_exact(if home.is_some() { "~" } else { narrowest.root }),
        separator: "",
        folder: narrowest.prefix(shown_depth),
        choice: None,
    }];
    for (i, &name) in narrowest.components.iter().enumerate().skip(shown_depth) {
        let depth = i + 1;
        pieces.push(Piece {
            name: shown_name(name),
            separator: if i == 0 { "" } else { narrowest.separator },
            folder: narrowest.prefix(depth),
            choice: offered
                .iter()
                .find(|(_, path)| path.components.len() == depth)
                .map(|(id, _)| (*id).into()),
        });
    }
    let file = match card.paths {
        [file] => Path::read(file),
        _ => None,
    };
    let choices = offered
        .iter()
        .enumerate()
        .rev()
        .map(|(i, (id, path))| {
            let file_folder = file.as_ref().is_some_and(|file| {
                file.components.len() == path.components.len() + 1 && file.strictly_in(path)
            });
            let name = path
                .components
                .last()
                .expect("an offered folder below its root");
            let covers = covers(&shown_name(name), i, project, meaning, file_folder);
            let folder = path.prefix(path.components.len());
            let display_path = if home.is_some() {
                format!("~/{}", path.components[shown_depth..].join("/"))
            } else {
                folder.clone()
            };
            Words {
                id: (*id).into(),
                folder,
                covers,
                display_path: folder_exact(&display_path),
            }
        })
        .collect();
    Some(Chooser {
        operation,
        pieces,
        choices,
        suggested: offered.len() - project - 1,
    })
}

fn covers(
    name: &str,
    at: usize,
    suggested: usize,
    meaning: Option<Suggested>,
    file_folder: bool,
) -> String {
    match (at == suggested, meaning, file_folder) {
        (true, Some(Suggested::Project), _) => "Covers this project (suggested).".into(),
        (true, _, true) => "Covers the folder of this file (suggested).".into(),
        (false, _, true) => "Covers the folder of this file.".into(),
        (false, Some(Suggested::Project), _) if at < suggested => {
            "Covers this folder of the project.".into()
        }
        (true, _, false) => format!("Covers everything in {name} (suggested)."),
        _ => format!("Covers everything in {name}."),
    }
}

/// Keeps alternatives out of the ordinary answers when one chooser offers them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct OnCard {
    chooser: Option<Chooser>,
    alternatives: Vec<Choice>,
    ambiguous: std::collections::BTreeSet<String>,
    pub(super) answered: Option<String>,
}

impl OnCard {
    pub(super) fn read(
        value: &Value,
        raw: &[Value],
        options: &mut Vec<Choice>,
    ) -> Option<Box<Self>> {
        if value["kind"] != "tool_permission"
            || !raw.iter().any(|option| {
                option.get("folder").is_some() || option["id"].as_str().is_some_and(numbered)
            })
        {
            return None;
        }
        let mut ids = std::collections::BTreeSet::new();
        let ambiguous = raw
            .iter()
            .filter_map(|option| option["id"].as_str())
            .filter(|id| !ids.insert(*id))
            .map(str::to_owned)
            .collect();
        let mut on = Self {
            ambiguous,
            ..Self::default()
        };
        if value["state"] == "answered" {
            let answered = value["answeredChoiceId"].as_str();
            on.answered = options
                .iter()
                .find(|option| Some(option.id.as_str()) == answered && !on.blocks(&option.id))
                .map(|option| option.label.clone());
            options.retain(|option| !numbered(&option.id));
        } else if value["state"] == "pending" {
            on.chooser = on.read_chooser(value, raw, options);
            if on.chooser.is_some() {
                options.retain(|option| {
                    if numbered(&option.id) {
                        on.alternatives.push(option.clone());
                        false
                    } else {
                        true
                    }
                });
            }
        }
        Some(Box::new(on))
    }

    fn read_chooser(&self, value: &Value, raw: &[Value], options: &[Choice]) -> Option<Chooser> {
        if !self.ambiguous.is_empty() || raw.len() != options.len() {
            return None;
        }
        let plain = raw
            .iter()
            .zip(options)
            .map(|(raw, option)| {
                let folder = match raw.get("folder") {
                    Some(folder) => Some(folder.as_str()?),
                    None => None,
                };
                if folder.is_some() && (option.effect != "grant" || option.danger) {
                    return None;
                }
                Some(OptionWords {
                    id: &option.id,
                    label: &option.label,
                    folder,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let paths = value["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|path| path.as_str().unwrap_or_default())
            .collect::<Vec<_>>();
        let suggested = match value.get("suggestedIs") {
            Some(suggested) => Some(suggested.as_str()?),
            None => None,
        };
        read(
            &Card {
                operation: value["operation"].as_str()?,
                options: &plain,
                home: value["home"].as_str(),
                suggested_is: suggested,
                paths: &paths,
            },
            sentences::Language::English,
        )
    }

    pub(super) fn chooser(&self) -> Option<(Operation, &Chooser)> {
        self.chooser
            .as_ref()
            .map(|chooser| (chooser.operation, chooser))
    }

    pub(super) fn blocks(&self, id: &str) -> bool {
        self.ambiguous.contains(id)
    }

    pub(super) fn alternative(&self, id: &str) -> Option<&Choice> {
        self.alternatives.iter().find(|option| option.id == id)
    }
}
