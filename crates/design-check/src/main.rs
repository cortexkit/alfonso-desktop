mod report;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use alfonso_design_check::{Capture, Frame, StatePictures, Tolerances, compare};

use report::{Report, write_pictures, write_report};

const USAGE: &str = "Usage: design-check --reference <dir> --native <dir> --out <dir>\n\
    [--board <name>]... [--state <name>]...\n\
    [--box-tolerance 1.0] [--colour-tolerance 12] [--ink-tolerance 24]\n\
    [--pixel-threshold 32] [--picture-limit 0.02]";

#[derive(Default)]
struct Filters {
    boards: BTreeSet<String>,
    states: BTreeSet<String>,
}

impl Filters {
    fn accepts(&self, key: &Key) -> bool {
        (self.boards.is_empty() || self.boards.contains(&key.board))
            && (self.states.is_empty() || self.states.contains(&key.state))
    }

    fn describe(&self) -> String {
        fn names(filter: &BTreeSet<String>) -> String {
            if filter.is_empty() {
                "all".into()
            } else {
                format!("{filter:?}")
            }
        }
        format!(
            "boards: {}; states: {}",
            names(&self.boards),
            names(&self.states)
        )
    }
}

struct Args {
    reference: PathBuf,
    native: PathBuf,
    out: PathBuf,
    filters: Filters,
    tolerances: Tolerances,
}

fn text_value<'a>(flag: &str, value: &'a OsStr) -> Result<&'a str, String> {
    value
        .to_str()
        .ok_or_else(|| format!("{flag} needs a text value"))
}

fn byte_value(flag: &str, value: &OsStr) -> Result<u8, String> {
    text_value(flag, value)?
        .parse()
        .map_err(|_| format!("{flag} must be a whole number from 0 to 255"))
}

fn number_value(flag: &str, value: &OsStr, max: f64, reason: &str) -> Result<f64, String> {
    text_value(flag, value)?
        .parse::<f64>()
        .ok()
        .filter(|&value| value >= 0.0 && value <= max)
        .ok_or_else(|| format!("{flag} {reason}"))
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Args, String> {
    let (mut reference, mut native, mut out) = (None, None, None);
    let mut filters = Filters::default();
    let mut tolerances = Tolerances::default();
    let mut seen = BTreeSet::new();
    while let Some(flag) = args.next() {
        let flag = flag
            .into_string()
            .map_err(|flag| format!("Unknown argument {flag:?}"))?;
        if !matches!(flag.as_str(), "--board" | "--state") && !seen.insert(flag.clone()) {
            return Err(format!("{flag} may only be given once"));
        }
        let value = args
            .next()
            .filter(|value| !value.is_empty() && !value.to_string_lossy().starts_with("--"))
            .ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--reference" => reference = Some(value.into()),
            "--native" => native = Some(value.into()),
            "--out" => out = Some(value.into()),
            "--board" => {
                filters.boards.insert(text_value(&flag, &value)?.into());
            }
            "--state" => {
                filters.states.insert(text_value(&flag, &value)?.into());
            }
            "--box-tolerance" => {
                tolerances.box_tolerance = number_value(
                    &flag,
                    &value,
                    f64::MAX,
                    "must be a finite, non-negative number",
                )?
            }
            "--colour-tolerance" => tolerances.colour_tolerance = byte_value(&flag, &value)?,
            "--ink-tolerance" => tolerances.ink_tolerance = byte_value(&flag, &value)?,
            "--pixel-threshold" => tolerances.pixel_threshold = byte_value(&flag, &value)?,
            "--picture-limit" => {
                tolerances.picture_limit =
                    number_value(&flag, &value, 1.0, "must be a number from 0 to 1")?
            }
            _ => return Err(format!("Unknown argument {flag:?}")),
        }
    }
    Ok(Args {
        reference: reference.ok_or("--reference is required")?,
        native: native.ok_or("--native is required")?,
        out: out.ok_or("--out is required")?,
        filters,
        tolerances,
    })
}

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Key {
    board: String,
    state: String,
}

#[derive(Default)]
struct Files {
    json: Option<PathBuf>,
    png: Option<PathBuf>,
}

type Inventory = BTreeMap<Key, Files>;

fn discover(root: &Path) -> Result<Inventory, String> {
    let read = |error| format!("Could not list {}: {error}", root.display());
    let mut states = Inventory::new();
    for board in fs::read_dir(root).map_err(read)? {
        let board = board.map_err(read)?;
        if !board.file_type().map_err(read)?.is_dir() {
            continue;
        }
        let board_name = board
            .file_name()
            .into_string()
            .map_err(|name| format!("Board name {name:?} is not text"))?;
        let list = |error| format!("Could not list {}: {error}", board.path().display());
        for file in fs::read_dir(board.path()).map_err(list)? {
            let path = file.map_err(list)?.path();
            let is_json = match path.extension().and_then(|ext| ext.to_str()) {
                Some("json") => true,
                Some("png") => false,
                _ => continue,
            };
            let state = path
                .file_stem()
                .and_then(|name| name.to_str())
                .ok_or_else(|| format!("State name in {} is not text", path.display()))?;
            let files = states
                .entry(Key {
                    board: board_name.clone(),
                    state: state.into(),
                })
                .or_default();
            if is_json {
                files.json = Some(path);
            } else {
                files.png = Some(path);
            }
        }
    }
    Ok(states)
}

fn selected<'a>(
    reference: &'a Inventory,
    native: &'a Inventory,
    filters: &Filters,
) -> Result<BTreeSet<&'a Key>, String> {
    if !reference.keys().any(|key| filters.accepts(key)) {
        let describe = |inventory: &Inventory| {
            if inventory.is_empty() {
                "none".to_string()
            } else {
                inventory
                    .keys()
                    .map(|key| format!("{}/{}", key.board, key.state))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        };
        return Err(format!(
            "No reference states match ({}). Reference states: {}. App states: {}.",
            filters.describe(),
            describe(reference),
            describe(native)
        ));
    }
    Ok(reference
        .keys()
        .chain(native.keys())
        .filter(|key| filters.accepts(key))
        .collect())
}

fn load(key: &Key, files: Option<&Files>) -> Result<Option<Capture>, String> {
    let Some(files) = files else {
        return Ok(None);
    };
    let (json, png) = match (&files.json, &files.png) {
        (Some(json), Some(png)) => (json, png),
        (Some(json), None) => return Err(format!("{} has no matching PNG", json.display())),
        (None, Some(png)) => return Err(format!("{} has no matching JSON", png.display())),
        (None, None) => unreachable!("an inventory entry has at least one file"),
    };
    let read = |error| format!("Could not read {}: {error}", json.display());
    let bytes = fs::read(json).map_err(read)?;
    let frame: Frame = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Could not read {}: {error}", json.display()))?;
    if frame.board != key.board || frame.state != key.state {
        return Err(format!(
            "{} names board {:?} and state {:?}; expected {:?} and {:?}",
            json.display(),
            frame.board,
            frame.state,
            key.board,
            key.state
        ));
    }
    let picture = image::open(png)
        .map_err(|error| format!("Could not read {}: {error}", png.display()))?
        .into_rgb8();
    Capture::new(frame, picture)
        .map(Some)
        .map_err(|error| format!("{}: {error}", json.display()))
}

fn run(args: Args) -> Result<bool, String> {
    let reference = discover(&args.reference)?;
    let native = discover(&args.native)?;
    let keys = selected(&reference, &native, &args.filters)?;
    let mut report = Report::default();
    for key in keys {
        let reference = load(key, reference.get(key))?;
        let native = load(key, native.get(key))?;
        let pictures = match (&reference, &native) {
            (Some(reference), Some(native)) => StatePictures::Both { reference, native },
            (Some(reference), None) => StatePictures::ReferenceOnly(reference),
            (None, Some(native)) => StatePictures::NativeOnly(native),
            (None, None) => unreachable!("a selected state is in at least one inventory"),
        };
        let comparison = compare(pictures, args.tolerances);
        let paths = write_pictures(
            &args.out,
            key,
            reference.as_ref().map(Capture::picture),
            native.as_ref().map(Capture::picture),
            comparison.difference.as_ref(),
        )?;
        report.push(comparison.report, paths);
    }
    write_report(&args.out, &report)?;
    report.print()?;
    Ok(report.matches() == report.len())
}

fn main() -> ExitCode {
    let args = match parse(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inventory(board: &str, state: &str) -> Inventory {
        [(
            Key {
                board: board.into(),
                state: state.into(),
            },
            Files::default(),
        )]
        .into()
    }

    #[test]
    fn a_filter_without_a_reference_state_explains_the_selection_and_available_states() {
        let reference = inventory("settings", "empty");
        let native = inventory("settigns", "empty");
        let filters = Filters {
            boards: ["settigns".into()].into(),
            states: ["empty".into()].into(),
        };
        let error = selected(&reference, &native, &filters).unwrap_err();
        assert!(error.contains("boards: {\"settigns\"}"), "{error}");
        assert!(error.contains("states: {\"empty\"}"), "{error}");
        assert!(
            error.contains("Reference states: settings/empty"),
            "{error}"
        );
        assert!(error.contains("App states: settigns/empty"), "{error}");
        assert!(selected(&Inventory::new(), &native, &Filters::default()).is_err());
        assert_eq!(
            selected(&reference, &native, &Filters::default())
                .unwrap()
                .len(),
            2
        );
    }
}
