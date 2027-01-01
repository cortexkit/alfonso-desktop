use std::collections::BTreeSet;

use crate::shown::{Shown, ShownBy};
#[cfg(test)]
use crate::state::App;

#[cfg(test)]
const STATE: &str = include_str!("state.rs");
#[cfg(test)]
const WINDOW: &str = include_str!("state/window.rs");

#[derive(Clone, Copy, Debug)]
pub struct CellVersion {
    pub name: &'static str,
    pub(crate) id: u64,
    pub(crate) version: u64,
}

impl CellVersion {
    pub fn new<T>(name: &'static str, value: &impl Snapshot<T>, touch: bool) -> Self {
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

pub trait Snapshot<T> {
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

#[doc(hidden)]
#[macro_export]
macro_rules! snapshot {
    ($owner:ident, $self:ident, $touch:ident, $($field:ident),+ $(,)?) => {
        [$( $crate::shown_fields::CellVersion::new(
            concat!(stringify!($owner), "::", stringify!($field)), &$self.$field, $touch
        ) ),+]
    };
}

pub use snapshot;

#[cfg(test)]
pub(crate) fn versions(app: &App) -> Vec<CellVersion> {
    cells(app, false).collect()
}

#[cfg(test)]
/// Invalidates all pane and chrome dependencies without changing their values.
pub(crate) fn touch_all(app: &App) {
    cells(app, true).for_each(drop);
}

#[cfg(test)]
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

#[cfg(test)]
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

#[cfg(test)]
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
    ] {
        fields(owner, source, &mut exceptions, &mut names);
    }
    // An area's own tests hold its list against its state ([`names_in`]).
    let areas = crate::area::AreaStates::new().cell_versions(false);
    names.extend(areas.into_iter().map(|cell| cell.name.to_owned()));
    for (owner, source) in [
        ("Data", include_str!("source.rs")),
        ("ApprovalCells", include_str!("source/approval_key.rs")),
        ("States", include_str!("panes/mod.rs")),
    ] {
        fields(owner, source, &mut exceptions, &mut names);
    }
    assert!(exceptions.is_empty(), "stale exceptions: {exceptions:?}");
    names
}

/// The cells that the struct `owner` in `source` has, all of whose fields
/// have to be cells.
pub fn names_in(owner: &str, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    fields(owner, source, &mut BTreeSet::new(), &mut names);
    names
}

fn fields(owner: &str, source: &str, exceptions: &mut BTreeSet<&str>, names: &mut Vec<String>) {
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
        // A multiline type's closing delimiter can line up with the field.
        if continued && line.starts_with(['>', ')', ']']) {
            continued = !line.ends_with(',');
            continue;
        }
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if line.starts_with("#[") {
            test_only |= matches!(
                line,
                "#[cfg(test)]" | "#[cfg(any(test, feature = \"test-support\"))]"
            );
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
