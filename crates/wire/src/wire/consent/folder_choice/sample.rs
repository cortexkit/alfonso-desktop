//! Hand-written replies for exercising the same reader as a live connection.

use serde_json::{Value, json};

pub const ID: &str = "file-folder-choice";
pub const WIDER: &str = "allow_scope_4";
pub const NARROWEST: &str = "allow_scope_1";
pub const NOW: i64 = 1_800_000_000_000;

#[derive(Clone, Copy)]
pub enum PathStyle {
    Mac,
    Long,
    Windows,
}

pub fn card(feature: bool, style: PathStyle) -> Value {
    let (root, display, sep) = match style {
        PathStyle::Windows => (r"C:\Users\Alice", r"C:\Users\Alice", "\\"),
        _ => ("/Users/alice", "~", "/"),
    };
    let project = match style {
        PathStyle::Long => {
            "basal-settings-read-for-all-the-projects-and-workspaces-in-the-company-and-for-the-team-that-manages-them"
        }
        _ => "basal-settings-read",
    };
    let folders = [
        "Work",
        "Projects",
        "CortexKit-scratch",
        project,
        "test-vectors",
        "flows-causes-v1-pretag",
    ];
    let suggested = 4;
    let folder = |root, end| format!("{root}{sep}{}", folders[..end].join(sep));
    let filename = "phone-undo-reminder.json";
    let parent = folder(display, folders.len());
    let path = format!("{}{sep}{filename}", folder(root, folders.len()));
    let shortened = !feature && matches!(style, PathStyle::Mac);
    let mut options = vec![json!({"id":"allow_once", "effect":"grant", "label":"Allow once"})];
    for (i, end) in (1..=folders.len()).rev().enumerate() {
        if !feature && end != suggested {
            continue;
        }
        let id = if end == suggested {
            "allow_scope".into()
        } else {
            format!("allow_scope_{}", i + 1)
        };
        let label_path = if shortened {
            format!("~/Work/…/{project}")
        } else {
            folder(display, end)
        };
        let mut option = json!({"id": id, "effect": "grant", "label": format!("Always allow changes to everything in {label_path}")});
        if feature {
            option["folder"] = folder(root, end).into();
        }
        options.push(option);
    }
    options.push(json!({"id":"deny", "effect":"decline", "label":"Don't allow"}));
    let mut card = json!({
        "elicitationId": ID, "kind": "tool_permission", "state": "pending",
        "createdAtMs": NOW, "expiresAtMs": NOW + 600_000, "servedAtMs": NOW,
        "operation":"write", "paths": [path], "default":"deny", "noAnswer":"Don't allow",
        "subject": {"agentId":"basal", "headAgentId":"basal", "label":"BASAL"},
        "title":"Fonso permission", "prompt":format!("BASAL wants to change {filename}"),
        "facts":[{"label":"Folder", "value":parent}], "options":options,
    });
    if !matches!(style, PathStyle::Windows) {
        card["home"] = root.into();
    }
    if feature {
        card["suggestedIs"] = "project".into();
    }
    if shortened {
        card["facts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"label":"Covers", "value":folder(display, suggested)}));
    }
    card
}
