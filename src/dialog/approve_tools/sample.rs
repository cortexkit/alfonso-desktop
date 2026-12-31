//! A made-up issue tracker's tool list, for the pictures of the dialog that
//! approves many tools: rows as Service Connections lists them, of every
//! label, each held for approval. No name here is a real vendor's.

use serde_json::{Value, json};

/// What the tracker keeps, one and many, with where one belongs.
const THINGS: [(&str, &str, &str, &str); 25] = [
    ("issue", "Issue", "Issues", "a team"),
    ("project", "Project", "Projects", "the workspace"),
    ("cycle", "Cycle", "Cycles", "a team"),
    ("milestone", "Milestone", "Milestones", "a project"),
    ("comment", "Comment", "Comments", "an issue"),
    ("label", "Label", "Labels", "a team"),
    ("document", "Document", "Documents", "a project"),
    ("attachment", "Attachment", "Attachments", "an issue"),
    ("team", "Team", "Teams", "the workspace"),
    ("view", "Saved view", "Saved views", "a team"),
    ("template", "Template", "Templates", "a team"),
    ("release", "Release", "Releases", "a project"),
    ("roadmap", "Roadmap", "Roadmaps", "the workspace"),
    ("status", "Status", "Statuses", "a team"),
    ("customer", "Customer", "Customers", "the workspace"),
    (
        "request",
        "Customer request",
        "Customer requests",
        "a customer",
    ),
    ("reminder", "Reminder", "Reminders", "an issue"),
    ("relation", "Issue link", "Issue links", "an issue"),
    ("update", "Project update", "Project updates", "a project"),
    ("webhook", "Webhook", "Webhooks", "the workspace"),
    ("field", "Custom field", "Custom fields", "a team"),
    ("checklist", "Checklist", "Checklists", "an issue"),
    ("estimate", "Estimate", "Estimates", "an issue"),
    ("rotation", "Triage rotation", "Triage rotations", "a team"),
    ("sprint", "Sprint", "Sprints", "a team"),
];

/// Changes that are neither a create nor an update.
const OTHER_CHANGES: [(&str, &str, &str); 21] = [
    (
        "assign_issue",
        "Assign issue",
        "Gives an issue to a person or takes it back",
    ),
    (
        "move_issue",
        "Move issue",
        "Moves an issue to another team, with its comments",
    ),
    (
        "close_issue",
        "Close issue",
        "Closes an issue with the status the team uses for done",
    ),
    ("reopen_issue", "Reopen issue", "Opens a closed issue again"),
    (
        "add_issue_label",
        "Add label to issue",
        "Adds a label the team already has",
    ),
    (
        "remove_issue_label",
        "Remove label from issue",
        "Takes a label off an issue",
    ),
    (
        "set_priority",
        "Set priority",
        "Sets how urgent an issue is, from none to urgent",
    ),
    (
        "set_due_date",
        "Set due date",
        "Sets or clears the day an issue is due",
    ),
    (
        "add_issue_to_cycle",
        "Add issue to cycle",
        "Plans an issue into a cycle of its team",
    ),
    ("start_cycle", "Start cycle", "Starts the next cycle early"),
    (
        "resolve_comment",
        "Resolve comment",
        "Marks a comment thread as settled",
    ),
    (
        "react_to_comment",
        "React to comment",
        "Adds an emoji to a comment",
    ),
    (
        "subscribe",
        "Subscribe to issue",
        "Sends the person news of an issue",
    ),
    (
        "unsubscribe",
        "Unsubscribe from issue",
        "Stops news of an issue",
    ),
    (
        "publish_release",
        "Publish release",
        "Shows a release’s notes to the workspace",
    ),
    (
        "share_view",
        "Share saved view",
        "Lets a team open a saved view",
    ),
    (
        "pin_document",
        "Pin document",
        "Keeps a document at the top of its project",
    ),
    (
        "archive_project",
        "Archive project",
        "Hides a finished project and keeps its issues",
    ),
    (
        "invite_member",
        "Invite member",
        "Sends a person an invitation to the workspace",
    ),
    (
        "mark_read",
        "Mark notification read",
        "Marks one notification as read",
    ),
    (
        "snooze",
        "Snooze notification",
        "Hides a notification until later",
    ),
];

const DESTRUCTIVE: [(&str, &str, &str); 8] = [
    (
        "delete_issue",
        "Delete issue",
        "Deletes an issue and its comments for everyone",
    ),
    (
        "delete_project",
        "Delete project",
        "Deletes a project; its issues stay with their teams",
    ),
    (
        "delete_comment",
        "Delete comment",
        "Deletes a comment for everyone",
    ),
    (
        "delete_document",
        "Delete document",
        "Deletes a document and its history",
    ),
    (
        "delete_attachment",
        "Delete attachment",
        "Deletes a file from an issue",
    ),
    (
        "merge_issues",
        "Merge issues",
        "Joins two issues; the second one can’t be split off again",
    ),
    (
        "remove_member",
        "Remove member",
        "Takes a person out of the workspace",
    ),
    (
        "purge_archive",
        "Purge archive",
        "Deletes every archived issue older than a day you give",
    ),
];

const UNCLASSIFIED: [(&str, &str, &str); 4] = [
    (
        "run_automation",
        "Run automation",
        "Runs one of the workspace’s automations now",
    ),
    (
        "query",
        "Run query",
        "Runs a query in the tracker’s own language",
    ),
    (
        "sync_repository",
        "Sync repository",
        "Reads a repository’s branches and links them to issues",
    ),
    (
        "ask_assistant",
        "Ask assistant",
        "Asks the tracker’s assistant a question",
    ),
];

/// A description of several paragraphs, to show one opened.
const LONG: &str = "Lists the issues of a team, newest first.\n\nFilter by status, label, person, project or cycle; filters given together must all match. Without a filter the list holds every open issue the connected account can see, up to 50 at a time, with a cursor for the next page.\n\nEach issue comes with its number, title, status, priority, the person it is assigned to and when it last changed. The description and comments are left out: use Get issue for one issue whole.";

fn article(thing: &str) -> &'static str {
    if thing.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    }
}

fn row(name: &str, title: &str, description: &str, label: &str, at: usize) -> Value {
    // Every sixth tool was approved before and has changed since.
    let reason = if at % 6 == 5 {
        "tool_changed_requires_approval"
    } else {
        "new_tool_requires_approval"
    };
    json!({
        "name": name,
        "title": title,
        "description": description,
        "revision": format!("sha256:{at:064x}"),
        "status": "held",
        "held_reason": reason,
        "label": label,
        "label_source": if label == "unclassified" { "reviewed" } else { "server" },
        "tags": [],
    })
}

/// The 135 held tools of the made-up tracker: 52 that only read, 71 that
/// change data, 8 destructive and 4 not classified.
pub(crate) fn tools() -> Vec<Value> {
    let mut rows: Vec<(String, String, String, &str)> = Vec::new();
    let mut add = |name: String, title: String, description: String, label: &'static str| {
        rows.push((name, title, description, label));
    };
    for (name, one, many, home) in THINGS {
        let lower = one.to_lowercase();
        add(
            format!("list_{name}s"),
            format!("List {}", many.to_lowercase()),
            if name == "issue" {
                LONG.into()
            } else {
                format!("Lists the {} of {home}, newest first", many.to_lowercase())
            },
            "read",
        );
        add(
            format!("get_{name}"),
            format!("Get {lower}"),
            format!("Reads one {lower} whole, by its number or address"),
            "read",
        );
    }
    add(
        "search".into(),
        "Search the workspace".into(),
        "Finds issues, projects and documents by their words".into(),
        "read",
    );
    add(
        "whoami".into(),
        "Get connected account".into(),
        "Reads the name and teams of the account this connection uses".into(),
        "read",
    );
    for (name, one, _, home) in THINGS {
        let lower = one.to_lowercase();
        add(
            format!("create_{name}"),
            format!("Create {lower}"),
            format!("Adds {} {lower} to {home}", article(&lower)),
            "write",
        );
        add(
            format!("update_{name}"),
            format!("Update {lower}"),
            format!("Changes the fields given and leaves the {lower}’s others as they are"),
            "write",
        );
    }
    let rest = [
        (&OTHER_CHANGES[..], "write"),
        (&DESTRUCTIVE[..], "destructive"),
        (&UNCLASSIFIED[..], "unclassified"),
    ];
    for (tools, label) in rest {
        for (name, title, description) in tools {
            add(
                (*name).into(),
                (*title).into(),
                (*description).into(),
                label,
            );
        }
    }
    rows.iter()
        .enumerate()
        .map(|(at, (name, title, description, label))| row(name, title, description, label, at))
        .collect()
}

/// Three tools beside [`tools`] that can't be approved: each can return the
/// workspace's credentials.
pub(crate) fn blocked() -> Vec<Value> {
    [
        ("create_api_key", "Create API key"),
        ("reveal_webhook_secret", "Reveal webhook secret"),
        ("export_tokens", "Export access tokens"),
    ]
    .iter()
    .enumerate()
    .map(|(at, (name, title))| {
        let mut row = row(
            name,
            title,
            "Returns a secret of the workspace",
            "write",
            900 + at,
        );
        row["held_reason"] = json!("credential_returning_tool");
        row
    })
    .collect()
}
