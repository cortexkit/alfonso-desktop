use std::collections::BTreeSet;

use crate::shown::{Shown, ShownBy};
use crate::state::App;

const STATE: &str = include_str!("state.rs");
const WINDOW: &str = include_str!("state/window.rs");

#[derive(Clone, Copy, Debug)]
pub(crate) struct CellVersion {
    pub(crate) name: &'static str,
    pub(crate) id: u64,
    pub(crate) version: u64,
}

impl CellVersion {
    pub(crate) fn new<T>(name: &'static str, value: &impl Snapshot<T>, touch: bool) -> Self {
        let value = value.snapshot(touch);
        if touch {
            Shown::touch(value);
        }
        Self {
            name,
            id: Shown::id(value),
            version: Shown::version(value),
        }
    }
}

pub(crate) trait Snapshot<T> {
    fn snapshot(&self, touch: bool) -> &Shown<T>;
}

impl<T> Snapshot<T> for Shown<T> {
    fn snapshot(&self, _: bool) -> &Shown<T> {
        self
    }
}

impl<K: Eq + std::hash::Hash, T> Snapshot<T> for ShownBy<K, T> {
    fn snapshot(&self, touch: bool) -> &Shown<T> {
        ShownBy::snapshot(self, touch)
    }
}

macro_rules! snapshot {
    ($owner:ident, $self:ident, $touch:ident, $($field:ident),+ $(,)?) => {
        [$( $crate::shown_fields::CellVersion::new(
            concat!(stringify!($owner), "::", stringify!($field)), &$self.$field, $touch
        ) ),+]
    };
}

pub(crate) use snapshot;

pub(crate) fn versions(app: &App) -> Vec<CellVersion> {
    cells(app, false).collect()
}

/// Invalidates all pane and chrome dependencies without changing their values.
pub(crate) fn touch_all(app: &App) {
    cells(app, true).for_each(drop);
}

fn cells(app: &App, touch: bool) -> impl Iterator<Item = CellVersion> {
    let windows: Vec<_> = app
        .windows
        .iter()
        .flat_map(|window| window.cell_versions(touch))
        .collect();
    app.cell_versions(touch)
        .into_iter()
        .chain(windows)
        .chain(app.data.cell_versions(touch))
        .chain(app.data.approval_keys.cells.cell_versions(touch))
        .chain(app.panes.cell_versions(touch))
}

/// The documented exceptions written above `pub struct {owner} {` in
/// `source`, one table row each.
fn exception_rows<'a>(source: &'a str, owner: &str) -> impl Iterator<Item = &'a str> {
    source
        .split_once(&format!("pub struct {owner} {{"))
        .expect("state struct definition")
        .0
        .lines()
        .rev()
        .take_while(|line| line.starts_with("// | "))
        .filter_map(|line| {
            let mut cells = line.strip_prefix("// | ")?.split(" | ");
            let field = cells.next()?;
            let reason = cells.next()?.trim_end_matches(" |");
            assert!(!reason.trim().is_empty(), "missing reason for {field}");
            field.contains("::").then_some(field)
        })
}

/// Lists the cell fields and rejects any field that is not tracked or exempt.
/// Field types can span lines after formatting; a new field must still have
/// a name and a type, even when it has a visibility modifier or an attribute.
pub(crate) fn names() -> Vec<String> {
    let mut exceptions: BTreeSet<_> = exception_rows(STATE, "App")
        .chain(exception_rows(WINDOW, "WindowState"))
        .collect();
    let mut names = Vec::new();
    for (owner, source) in [
        ("App", STATE),
        ("WindowState", WINDOW),
        ("PaneViews", include_str!("state/window/pane_views.rs")),
        ("Boxes", include_str!("state/window/boxes.rs")),
        ("Data", include_str!("source.rs")),
        ("ApprovalCells", include_str!("source/approval_key.rs")),
        ("States", include_str!("panes/mod.rs")),
    ] {
        let start = format!("pub struct {owner} {{\n");
        let (_, rest) = source.split_once(&start).expect("state struct definition");
        let (fields, _) = rest.split_once("\n}").expect("end of state struct");
        let mut test_only = false;
        let mut pending = None;
        let mut continued = false;
        for line in fields.lines() {
            // Rustfmt indents continuation lines beyond the field itself.
            if continued && line.starts_with("        ") {
                continue;
            }
            let line = line.trim();
            if line.is_empty() || line.starts_with("//") {
                continue;
            }
            if line.starts_with("#[") {
                test_only |= line == "#[cfg(test)]";
                continue;
            }
            let (field, ty) = if let Some(field) = pending.take() {
                (field, line)
            } else {
                let line = line
                    .strip_prefix("pub ")
                    .or_else(|| line.strip_prefix("pub(crate) "))
                    .or_else(|| line.strip_prefix("pub(super) "))
                    .unwrap_or(line);
                let (field, ty) = line.split_once(':').expect("state field and type");
                let ty = ty.trim_start();
                if ty.is_empty() {
                    pending = Some(field);
                    continue;
                }
                (field, ty)
            };
            let qualified = format!("{owner}::{field}");
            if !test_only {
                if ty.starts_with("Shown<") || ty.starts_with("ShownBy<") {
                    names.push(qualified);
                } else {
                    assert!(
                        exceptions.remove(qualified.as_str()),
                        "{qualified} must be Shown, ShownBy, or have a documented exception"
                    );
                }
            }
            test_only = false;
            continued = !ty.ends_with(',');
        }
        assert!(pending.is_none(), "missing field type in {owner}");
    }
    assert!(exceptions.is_empty(), "stale exceptions: {exceptions:?}");
    names
}

#[test]
fn pane_inputs_are_cells_or_documented_exceptions() {
    let declared = names();
    let app = App::with_config(
        crate::state::Options {
            sample: true,
            ..Default::default()
        },
        None,
        false,
    );
    let cells: Vec<_> = versions(&app).into_iter().map(|cell| cell.name).collect();
    assert_eq!(cells, declared, "the frame counters cover every cell");
}
