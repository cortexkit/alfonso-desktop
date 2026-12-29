use super::{Access, Control, Preview, Use, UseRef, UseState, find_use};
use crate::wire::device_access::{Class, Reason, Refusal};

pub const VIEW_ONLY: &str = "View only";
pub const VIEW_ONLY_DETAIL: &str = "Keeps what reads and turns off every change.";
pub const LOADING: &str = "Reading what this device may use…";
pub const UNDO: &str = "Undo changes";
/// Under the changes, when saving them asks the person first.
pub const ASKS: &str = "This computer asks you to verify it\u{2019}s you when you save.";
pub const KEYS: &[(&str, &str)] = &[
    ("↑ ↓", "Move"),
    ("→ ←", "Open or close"),
    ("Space", "Turn on or off"),
    ("Esc", "Close"),
];
pub const SAVE_KEY: (&str, &str) = ("Return", "Save");

pub fn caption(computer: &str) -> String {
    format!("What it may use on {computer}")
}

pub fn empty(device: &str, computer: &str) -> (String, String) {
    (
        format!("What {device} may use on {computer}"),
        format!("No module on {computer} offers it anything to switch."),
    )
}

pub fn count(on: usize, total: usize) -> String {
    format!("{on} of {total} on")
}

pub fn unsaved(count: usize) -> String {
    let word = if count == 1 { "change" } else { "changes" };
    format!("{count} {word} not saved")
}

pub fn button(control: Control, class: Class, armed: bool, retry: bool) -> &'static str {
    match (control, armed, retry, class) {
        (Control::Save, true, _, _) => "Press again to save",
        (Control::Reset, true, _, _) => "Press again to use the profile",
        (_, false, true, _) => "Try again",
        (Control::Save, false, false, _) => "Save",
        (Control::Reset, false, false, Class::Phone) => "Use the Phone profile",
        (Control::Reset, false, false, Class::App) => "Use the App profile",
    }
}

/// A catalog name without a title is shown in code type, not guessed at.
pub fn use_label(item: &Use) -> (&str, bool) {
    item.title
        .as_deref()
        .filter(|title| !title.trim().is_empty())
        .map_or((&item.name, true), |title| (title, false))
}

fn class_word(class: Class) -> &'static str {
    match class {
        Class::Phone => "phone",
        Class::App => "app",
    }
}

pub fn unavailable(access: &Access, module: &str, item: &Use, computer: &str) -> String {
    let device = class_word(access.class);
    match item.reason {
        Some(Reason::RequiresUnavailable) => {
            let requirement = item.requires.iter().find(|required| {
                find_use(access, required).is_none_or(|item| item.state == UseState::Unavailable)
            });
            match requirement
                .and_then(|required| find_use(access, required))
                .and_then(|item| item.title.as_deref())
                .filter(|title| !title.trim().is_empty())
            {
                Some(title) => format!("Needs {title} too, which this {device} can't be given."),
                None => format!("Needs another use this {device} can't be given."),
            }
        }
        Some(Reason::ReleaseBuildRequired) => "Needs a release build of the phone app.".into(),
        Some(Reason::ModuleNotRunning) => format!("{module} isn't running on {computer}."),
        _ => format!("This {device} can't be given this use."),
    }
}

fn ref_label<'a>(access: &'a Access, key: &UseRef) -> &'a str {
    find_use(access, key).map_or("another use", |item| use_label(item).0)
}

pub fn refused_names(refused: &[Refusal], access: &Access) -> Option<String> {
    (!refused.is_empty()).then(|| {
        refused
            .iter()
            .map(|refusal| ref_label(access, &refusal.target))
            .collect::<Vec<_>>()
            .join(", ")
    })
}

pub fn preview(
    preview: &Preview,
    access: &Access,
    difference: &[(UseRef, UseState)],
    computer: &str,
) -> Vec<String> {
    let listed = |keys: &[UseRef], off: bool| -> Vec<String> {
        keys.iter()
            .map(|key| {
                let title = ref_label(access, key);
                if off
                    && let Some(dependency) = find_use(access, key).and_then(|item| {
                        item.requires.iter().find(|needed| {
                            difference.iter().any(|(changed, state)| {
                                changed == *needed && *state == UseState::Off
                            })
                        })
                    })
                {
                    format!("{title}, which needs {}", ref_label(access, dependency))
                } else {
                    title.into()
                }
            })
            .collect()
    };
    let mut lines = Vec::new();
    // Refusals go first so a person sees what the computer won't change
    // even if the rest of the preview needs scrolling.
    for refusal in &preview.refused {
        let label = ref_label(access, &refusal.target);
        if let Some(item) = find_use(access, &refusal.target) {
            let mut item = item.clone();
            item.reason = Some(refusal.reason);
            let module = access
                .modules
                .iter()
                .find(|module| module.module == refusal.target.module)
                .map_or("This part of the app", |module| {
                    module.display_name.as_str()
                });
            lines.push(format!(
                "Can't turn on {label}. {}",
                unavailable(access, module, &item, computer)
            ));
        } else {
            lines.push("Can't turn on another requested use.".into());
        }
    }
    if !preview.also_on.is_empty() {
        lines.push(format!(
            "Also turns on: {}.",
            listed(&preview.also_on, false).join("; ")
        ));
    }
    if !preview.also_off.is_empty() {
        lines.push(format!(
            "Also turns off: {}.",
            listed(&preview.also_off, true).join("; ")
        ));
    }
    if preview.asks {
        lines.push(ASKS.into());
    }
    lines
}
