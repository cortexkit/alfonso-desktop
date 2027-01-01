//! What the computer's own question says before a press that isn't the
//! person's own pointer or keyboard may change something: one line for each
//! kind of operation the input gate knows, such as "Unpair Build box" or
//! "Save 3 settings".
//!
//! The system shows the line outside the app's window, so it has to say by
//! itself what was pressed. It names a thing by the name the app shows for
//! it, never by an id. It doesn't repeat messages or other drafts; a rename
//! names the new name because that's what the press changes.
//!
//! A new kind of operation needs a line here, or a row in one of the tables
//! of [`crate::gate::unasked`] if it is never asked about. A development
//! build stops at the first press of a control that has neither.

use crate::gate::{Operation, unasked};
use crate::wire::{head_model::Selection, model_change::ModelFrom};

/// The longest line the service takes, in characters.
pub const MAX: usize = 200;
/// The longest name that goes into a line. Some names are another
/// computer's to choose, and must leave room for what the line says.
const NAME_MAX: usize = 60;

/// What a line can call by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Computer,
    Fonso,
    Project,
    Workspace,
    Room,
    /// The device a request for approval is about, or its removal.
    Request,
    /// A device in this computer's list of devices that may approve.
    Approver,
}

/// The names the app shows, for the ids an operation carries.
pub trait Names {
    /// The name of the `thing` that `target`, an operation's target, names
    /// by its id ([`names`]), if the app knows one.
    fn name(&self, thing: Thing, target: &str) -> Option<String>;

    /// The Fonso with this exact id, rather than any id found in a scope.
    fn fonso_name(&self, _id: &str) -> Option<String> {
        None
    }

    fn model_name(&self, _model: &Selection) -> Option<String> {
        None
    }
}

/// Whether `target` names `id`: as a whole, or as one part of what the
/// target spells out, never as a part of a longer id.
pub fn names(target: &str, id: &str) -> bool {
    let of_an_id = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
    !id.is_empty()
        && target.match_indices(id).any(|(at, _)| {
            !target[..at].ends_with(of_an_id) && !target[at + id.len()..].starts_with(of_an_id)
        })
}

/// One kind's line.
enum Line {
    Says(&'static str),
    /// What is done, to which thing, and how the thing is called when the
    /// app knows no name for it.
    Named(&'static str, Thing, &'static str),
    /// As `Named`, with words after the name.
    Around(&'static str, Thing, &'static str, &'static str),
    FonsoModel,
    FonsoIdentity {
        name: bool,
        avatar: bool,
    },
    SecretEdit,
    OwnBot(&'static str, &'static str),
    /// Saves this many settings, where the operation spells them out.
    Settings(usize),
}

/// The line for one press that does `operations`, or none for a kind that
/// has no words. The app then asks nothing and the press does nothing.
pub fn sentence(operations: &[Operation], names: &dyn Names) -> Option<String> {
    let line = match operations {
        [] => return None,
        [one] => single(one, names)?,
        [first, ..] => several(operations, first, names)?,
    };
    Some(clipped(&line, MAX))
}

/// Whether an operation of `kind` has its line, or never needs one.
pub fn covers(kind: &'static str) -> bool {
    let unasked = [unasked::VERIFIES, unasked::THIS_APP].into_iter().flatten();
    unasked
        .into_iter()
        .any(|row| row.kind == kind && row.choice.is_none())
        || line(&Operation {
            kind,
            target: String::new(),
            choice: String::new(),
        })
        .is_some()
}

fn single(operation: &Operation, names: &dyn Names) -> Option<String> {
    let name = |thing, or: &str| {
        names
            .name(thing, &operation.target)
            .map(|name| clipped(&name, NAME_MAX))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| or.to_owned())
    };
    Some(match line(operation)? {
        Line::Says(words) => words.to_owned(),
        Line::Named(does, thing, or) => format!("{does} {}", name(thing, or)),
        Line::Around(does, thing, or, after) => format!("{does} {}{after}", name(thing, or)),
        Line::OwnBot(does, at) => {
            let target = name(Thing::Fonso, "this Fonso");
            let what = operation.choice.lines().next().unwrap_or_default();
            if what.is_empty() {
                format!("{does} for {target}")
            } else {
                format!("{does} for {target} {at} {}", clipped(what, NAME_MAX))
            }
        }
        Line::FonsoModel => {
            #[derive(serde::Deserialize)]
            struct Request {
                agent_id: String,
                model: Selection,
                model_from: Option<ModelFrom>,
            }
            // The scope may contain other ids, so only the request identifies the Fonso.
            match serde_json::from_str::<Request>(&operation.choice) {
                Ok(request) => {
                    fonso_model_at(&request.agent_id, &request.model, request.model_from, names)
                }
                Err(_) => "Change a Fonso’s model".to_owned(),
            }
        }
        Line::FonsoIdentity {
            name: rename,
            avatar,
        } => {
            let target = name(Thing::Fonso, "this Fonso");
            if rename {
                let request = operation.choice.lines().next()?;
                let request: serde_json::Value = serde_json::from_str(request).ok()?;
                let new_name = clipped(request["params"]["name"].as_str()?, NAME_MAX);
                let tail = if avatar { ", and its avatar" } else { "" };
                format!("Change {target}’s name to {new_name}{tail}")
            } else {
                format!("Change {target}’s avatar")
            }
        }
        Line::SecretEdit => {
            let choice = serde_json::from_str::<serde_json::Value>(&operation.choice).ok();
            let part = choice.as_ref().and_then(|choice| choice["part"].as_str());
            let name = clipped(&operation.target, NAME_MAX);
            match part {
                Some("websites") => format!("Save the websites for {name}"),
                Some("key") => format!("Replace the key for {name}"),
                Some("password") => format!("Replace the password for {name}"),
                _ => "Edit a saved secret".to_owned(),
            }
        }
        Line::Settings(1) => "Save 1 setting".to_owned(),
        Line::Settings(count) => format!("Save {count} settings"),
    })
}

/// What a picker press would change, before a moment has been chosen.
pub fn fonso_model(agent: &str, model: &Selection, names: &dyn Names) -> String {
    fonso_model_at(agent, model, None, names)
}

fn fonso_model_at(
    agent: &str,
    model: &Selection,
    from: Option<ModelFrom>,
    names: &dyn Names,
) -> String {
    let subject = |name: Option<String>, fallback: &str| {
        name.map(|name| clipped(&name, NAME_MAX))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| clipped(fallback, NAME_MAX))
    };
    let agent = subject(names.fonso_name(agent), "a Fonso");
    let model = subject(names.model_name(model), &model.model);
    let when = match from {
        None => "",
        Some(ModelFrom::NextStep) => " now",
        Some(ModelFrom::NextRun) => " at the end of the turn",
    };
    format!("Change {agent}’s model to {model}{when}")
}

fn several(operations: &[Operation], first: &Operation, names: &dyn Names) -> Option<String> {
    let count = operations.len();
    let same = operations.iter().all(|one| one.kind == first.kind);
    Some(match first.kind {
        "notice.read" if same => format!("Mark {count} notices as read"),
        "notice.dismiss" if same => format!("Dismiss {count} notices"),
        "notice.mute" if same => format!("Mute {count} notices"),
        "notice.unmute" if same => format!("Unmute {count} notices"),
        _ => {
            // Every one of them must have words, or the question would hide
            // one that nobody can describe.
            for one in operations {
                line(one)?;
            }
            let more = count - 1;
            let changes = if more == 1 { "change" } else { "changes" };
            format!("{}, and {more} more {changes}", single(first, names)?)
        }
    })
}

/// `words` on one line, without characters that would change how the system
/// draws it, and no longer than `max`.
fn clipped(words: &str, max: usize) -> String {
    let plain: String = words
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !is_direction(*c))
        .collect();
    let plain = plain
        .split(' ')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>();
    let plain = plain.join(" ");
    if plain.chars().count() <= max {
        return plain;
    }
    let mut short: String = plain.chars().take(max - 1).collect();
    short.truncate(short.trim_end().len());
    short.push('\u{2026}');
    short
}

/// Marks that turn the direction of the text around them, or draw nothing.
fn is_direction(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// How many settings the request `text` changes, where it lists its edits.
fn edits(text: &str) -> Option<usize> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    Some(value.get("edits")?.as_array()?.len()).filter(|count| *count > 0)
}

/// Which way an answer goes, by the first word of the button that gives it.
/// Only these words are ever repeated: the rest may be somebody's own text.
fn answer(choice: &str) -> &'static str {
    let first = choice
        .split(|c: char| !c.is_alphabetic())
        .find(|word| !word.is_empty())
        .unwrap_or_default()
        .to_lowercase();
    match first.as_str() {
        "allow" | "approve" => "Allow a request",
        "run" => "Allow a command to run",
        "decline" | "deny" | "reject" | "don" => "Decline a request",
        _ => "Send the selected answer",
    }
}

fn line(operation: &Operation) -> Option<Line> {
    use Line::{Around, Named, OwnBot, Says, Settings};
    use Thing::{Computer, Fonso, Project, Request, Room, Workspace};
    let choice = operation.choice.as_str();
    let a_fonso = "a Fonso";
    let a_computer = "a computer";
    Some(match operation.kind {
        // Questions and requests.
        "approver.decide" => {
            let (action, _) = choice.split_once(':').unwrap_or_default();
            let (verb, after) = match action {
                "allow" => ("Allow", " to approve on this computer"),
                "deny" => ("Don’t allow", " to approve on this computer"),
                "remove" => (
                    "Remove",
                    " from the devices that may approve on this computer",
                ),
                _ => return Some(Says("Change whether a device may approve on this computer")),
            };
            Around(verb, Thing::Approver, "this device", after)
        }
        "ask.answer" => Says(answer(choice)),
        crate::wire::consent::DeclineOnce::KIND => Says("Decline this request"),
        "lasting_card.press" => Says("Always allow what this card asks for"),
        // A proposal's operation names its whole request, whose answer is one
        // of the app's own two words.
        "ask.persist_answer" => {
            let request = serde_json::from_str::<serde_json::Value>(choice).unwrap_or_default();
            Says(match request["params"]["answer"].as_str() {
                Some("Approve") => "Approve the proposal shown",
                Some("Decline") => "Decline the proposal shown",
                _ => "Answer the proposal shown",
            })
        }
        "ask.answer_with_notes" => Says("Send the answer and the notes on its documents"),
        "ask.clarify" => Says("Send a message about a question"),
        "ask.dismiss" => Says("Dismiss a question"),
        "ask.keep_for_later" => Says("Keep a question for later"),
        "ask.stop_keeping" => Says("Stop keeping a question for later"),
        "ask.reopen" => Says("Open the selected question again"),
        "review.round" => Says("Send the review notes and replies"),
        "review.decline" => Says("Decline a request that needs a full review"),
        "grant.answer" => Says("Answer a permission request"),
        "presence.decline" => Named("Decline a request from", Computer, a_computer),
        "presence.approve" => Named("Approve a request from", Computer, a_computer),
        "approval_key.setup" | "approval_key.setup_again" => {
            Named("Set up approvals with", Computer, a_computer)
        }
        "approval_key.turn_off" => Named("Turn off approvals with", Computer, a_computer),
        "consent.history_delete" => match operation.target.as_str() {
            "this_computer" => Says("Delete the history of your answers on this computer"),
            _ => Named(
                "Delete the history of your answers on",
                Computer,
                a_computer,
            ),
        },
        "hub.join" => Named("Let this computer join", Computer, a_computer),
        "hub.move" => Around("Make", Computer, a_computer, " your main computer"),
        "approval_key.first_allow" => Says("Set up approvals here and allow a request"),
        "approval_key.local_setup" | "approval_key.vault_setup" => {
            Says("Set up approvals on this computer")
        }
        "approval_key.local_turn_off" | "approval_key.vault_turn_off" => {
            Says("Turn off approvals on this computer")
        }
        "approval_key.local_replace" | "approval_key.vault_replace" => {
            Says("Replace this computer\u{2019}s approval key")
        }
        "permissions.revoke" => Says("Revoke the selected permission"),
        "permission.request" => Says(match choice {
            "automation" => "Turn on access to Mail",
            "screen-recording" => "Turn on screen recording",
            "calendars" => "Turn on calendar access",
            "reminders" => "Turn on reminders access",
            "contacts" => "Turn on contacts access",
            _ => "Turn on the selected computer permission",
        }),
        "permissions.went_back_seen" => Says("Dismiss the notice about restored permissions"),
        "permissions.confirm" | "permissions.switch_on" => Says("Confirm the permissions shown"),
        "permissions.lift" => Says("Let a Fonso ask again for what it isn\u{2019}t allowed"),
        "rules.add" | "rules.add_for_all" => Says("Add a rule for a connection"),
        "own_bot.create" => OwnBot("Create a GitHub bot", "in"),
        "own_bot.restart" => OwnBot("Start creating a GitHub bot again", "in"),
        "own_bot.stop_create" => Named("Stop setting up the GitHub bot for", Fonso, a_fonso),
        "own_bot.continue" | "own_bot.continue_details" => {
            OwnBot("Continue setting up a GitHub bot", "named")
        }
        "own_bot.reopen" => Named("Open the GitHub setup page again for", Fonso, a_fonso),
        "own_bot.approval" => Named(
            "Show the GitHub bot’s permission request for",
            Fonso,
            a_fonso,
        ),
        "own_bot.app" => Named("Open the GitHub bot for", Fonso, a_fonso),
        "own_bot.repositories" => Named(
            "Open the GitHub page to choose repositories for",
            Fonso,
            a_fonso,
        ),
        "own_bot.apps" => Named("Open your GitHub apps to check the bot for", Fonso, a_fonso),
        "own_bot.relay_retry" => OwnBot("Try connecting GitHub notices again", "for the bot named"),
        "own_bot.relay_updates" => Named(
            "Open Updates to try GitHub notices again for",
            Fonso,
            a_fonso,
        ),
        "own_bot.updates" => Named(
            "Open Updates to continue setting up the bot for",
            Fonso,
            a_fonso,
        ),
        "desktop.mail_review" => match operation.choice.lines().next() {
            Some("assign") => Named("Assign a mail address to", Thing::Fonso, "this Fonso"),
            Some("move") => Named("Move a mail address to", Thing::Fonso, "this Fonso"),
            Some("limit") => Named(
                "Limit mailbox access and assign an address to",
                Thing::Fonso,
                "this Fonso",
            ),
            Some("unassign") => Named("Unassign a mail address from", Thing::Fonso, "this Fonso"),
            Some("lift") => Named("Allow all mail for", Thing::Fonso, "this Fonso"),
            _ => Named("Save mail rules for", Thing::Fonso, "this Fonso"),
        },
        "desktop.mail_gap" => Named(
            "Dismiss a missed mail notice for",
            Thing::Fonso,
            "this Fonso",
        ),
        "policies.set" => Says("Change what a connection may do"),

        // Chats, commands and runs.
        "session.enqueue_user_message" => Says("Send the chat message"),
        "session.retry_unsent" => Says("Retry the unsent message on the selected model"),
        "dnd.clear+session.retry_unsent" => {
            Says("Wake the Fonso and retry the unsent message on the selected model")
        }
        "session.promote_send" => Says("Send the queued message now"),
        "session.stop" => Says("Stop the reply"),
        "session.stop+session.enqueue_user_message" => Says("Stop the reply and send the message"),
        "dnd.clear+session.enqueue_user_message" => {
            Says("Wake the Fonso and send the chat message")
        }
        "dnd.clear+session.promote_send" => Says("Wake the Fonso and send the queued message now"),
        "dnd.clear+session.stop+session.enqueue_user_message" => {
            Says("Wake the Fonso, stop the reply and send the message")
        }
        "session.chat_take_back" => Says("Delete the message that waits"),
        "session.chat_take_back+session.enqueue_user_message" => {
            Says("Send the message again in place of the old one")
        }
        "dnd.clear+session.chat_take_back+session.enqueue_user_message" => {
            Says("Wake the Fonso and send the message again in place of the old one")
        }
        "session.stop_all" => Says("Stop everything this chat runs"),
        "worker.control" => Says(match choice {
            "pause" => "Pause the selected worker",
            "resume" => "Resume the selected worker",
            "cancel" => "Cancel the selected worker",
            _ => "Change the selected worker’s state",
        }),
        "session.open" => Says("Start a session"),
        "session.delete" => Says("Delete the selected session"),
        "session.rename" => Says("Change this session’s name"),
        "session.set_model" => Says("Change this session’s model"),
        "session.set_personas" => Says("Change the personas of quick sessions"),
        "commands.run" => Says("Run the selected command"),
        "commands.try_again" => Says("Try the selected command again"),
        "shells.stop" => Says("Stop the selected command"),
        "voice.transcribe" => Says("Turn the voice message into text"),

        // Rooms and notices.
        "rooms.post" => Named("Post the message to", Room, "a room"),
        "rooms.signal" => Named("Send an answer to", Room, "a room"),
        "rooms.create" => Says("Create the room"),
        "rooms.invite" => Named("Add a Fonso to", Room, "a room"),
        "rooms.remove" => Named("Remove a Fonso from", Room, "a room"),
        "rooms.join" => Named("Join", Room, "the selected room"),
        "rooms.leave" => Named("Leave", Room, "the selected room"),
        "rooms.adjourn" => Named("Adjourn", Room, "the selected room"),
        "rooms.repair" => Named("Repair", Room, "the selected room"),
        "rooms.dismiss_rejected" => Says("Remove a rejected room post"),
        "notice.read" => Says("Mark a notice as read"),
        "notice.read_all" => Says(crate::panes::notices_panel::MARK_ALL_SPOKEN),
        "notice.dismiss" => Says("Dismiss a notice"),
        "notice.mute" => Says("Mute a notice"),
        "notice.unmute" => Says("Unmute a notice"),

        // Fonsos.
        "agent.hire" | "alfonso.new" => Says("Hire a new Fonso"),
        "agent.rename" => Line::FonsoIdentity {
            name: true,
            avatar: false,
        },
        "agent.set_avatar" => Line::FonsoIdentity {
            name: false,
            avatar: true,
        },
        crate::panes::details_dialog::RENAME_AND_SET_AVATAR => Line::FonsoIdentity {
            name: true,
            avatar: true,
        },
        "agent.configure" => Named("Change the settings of", Fonso, a_fonso),
        "agent.set_persona" => Named("Change the persona of", Fonso, a_fonso),
        "persona.save_for_agent" => Named("Save instructions for", Fonso, a_fonso),
        "agent.set_purpose" => Named("Change the purpose of", Fonso, a_fonso),
        "agent.set_supervisor" => Named("Change whom to ask first:", Fonso, a_fonso),
        "agent.dispose" => Named("Retire", Fonso, a_fonso),
        "agent.archive" => Named("Archive", Fonso, a_fonso),
        "agent.archive_cancel" => Named("Stop archiving", Fonso, a_fonso),
        "agent.restore" => Says("Restore a Fonso from its archive"),
        "agent.restore_cancel" => Says("Stop restoring a Fonso"),
        "agent.move" => Around("Move", Fonso, a_fonso, " to another computer"),
        "agent.move_abort" => Named("Stop moving", Fonso, a_fonso),
        "agent.switch_harness" => Named("Change the program that runs", Fonso, a_fonso),
        "agent.switch_harness_cancel" => {
            Named("Stop changing the program that runs", Fonso, a_fonso)
        }
        "runner_head.set_model" => Line::FonsoModel,
        "runner_head.set_model+session.retry_unsent" => Named(
            "Change the model and retry unsent messages for",
            Fonso,
            a_fonso,
        ),
        "runner_head.flush" => Named("Apply the waiting change of", Fonso, a_fonso),
        // Sleeping and waking are the same two operations, marked in the choice.
        "dnd.set" if choice.starts_with("agent_move") => Around("Put", Fonso, a_fonso, " to sleep"),
        "dnd.clear" if choice.starts_with("agent_move") => Named("Wake", Fonso, a_fonso),
        "dnd.set" => Named("Turn on Do not disturb for", Fonso, a_fonso),
        "dnd.clear" => Named("Turn off Do not disturb for", Fonso, a_fonso),
        "persona_config.save" => Named("Save the abilities of", Fonso, a_fonso),
        "persona.flows.override" => Named("Change the automations of", Fonso, a_fonso),
        "plugin_access.grant" | "ability_access.grant" => {
            Named("Give an ability to", Fonso, a_fonso)
        }
        "plugin_access.revoke" | "ability_access.revoke" => {
            Named("Take an ability from", Fonso, a_fonso)
        }
        "archive.save_copy" => Says("Save a copy of an archive"),
        "archive.ticket" => Says("Open a locked archive"),
        "archive.delete" => Says("Delete an archive"),
        "archive.import_begin" | "archive.import_commit" => Says("Open an archive"),

        // Personas, packages and flows.
        "persona.save" => Says("Save the persona"),
        "persona.delete" => Says("Delete the persona"),
        "persona.publish_prepare" => Says("Prepare the persona for publishing"),
        "catalog.publish_release" => Says("Publish the persona"),
        "catalog.review_apply" => Says("Install the reviewed packages"),
        "catalog.remove_from_all" => Says("Remove a package from every computer"),
        "catalog.auto_updates_set" => Says("Change automatic updates"),
        "flow.uninstall" => Says("Uninstall an automation"),
        "flow.disable" => Says("Pause an automation"),
        "flow.enable" => Says("Resume an automation"),
        "flow.restore_resume" if choice == "switch_back_on" => {
            Says("Switch the reviewed automations back on")
        }
        "flow.restore_resume" => Says("Keep the reviewed automations off"),
        "harness.install" => Says("Install a program that chats need"),
        "harness.remove" => Says("Remove a program that chats need"),
        "models.download" => Says("Download a model for voice messages"),
        "models.download.cancel" => Says("Stop the download of a model for voice messages"),
        "models.remove" => Says("Remove a model for voice messages"),
        "local_speech_model.set" => Says("Choose the model for voice messages"),

        // Projects and their folders.
        "register" => Named("Save the project", Project, "shown"),
        "project.add" => Says("Add a project"),
        "project.register_many" => Says("Add the projects shown"),
        "workspace.add" => Says("Add a workspace and its project"),
        "add_root" => Named("Add a folder to", Project, "a project"),
        "remove_root" => Named("Take a folder out of", Project, "a project"),
        "approve_root" | "approve_root_confirmed" | "approve_workspace_root_confirmed" => {
            Says("Allow Fonsos to use a folder")
        }
        "assign_workspace" => Around("Move", Project, "a project", " to a workspace"),
        "rebind_root" => Named("Use the replacement folder for", Project, "a project"),
        "project.relocate_root" => Named("Approve the new folder for", Project, "a project"),
        "set_workspace_root" => Named("Change the folder of", Workspace, "a workspace"),
        "agent_streams.choose_folder" => Says("Choose the working folder for this restored chat"),
        "project.set_domain" => Named("Change the kind of", Project, "a project"),
        "project.set_pack" | "project.clear_pack" => {
            Named("Change what comes with", Project, "a project")
        }
        "project.remove" => Named("Remove the project", Project, "shown"),
        "workspace.remove" => Named("Remove the workspace", Workspace, "shown"),
        "project.folder_add" => Named("Add a folder to", Workspace, "a workspace"),
        "project.folder_cancel" => Says("Stop adding a folder"),
        "backup.project_run" => Says("Back up a project\u{2019}s files"),
        "project_files.bring" => Says("Bring a project\u{2019}s files to this computer"),

        // Sign-ins and keys.
        "login.start" => Says("Start a sign-in"),
        "login.complete" => Says("Finish the sign-in"),
        "login.cancel" => Says("Cancel the sign-in"),
        "admin.logout" => Says("Sign out of the selected account"),
        "admin.remove" => Says("Remove the selected sign-in or key"),
        "admin.lost_login_drop" => Says("Take this line away"),
        // The same on the computer that keeps a login of which this one has a
        // copy.
        "manage.logout" => Says("Sign out on the computer that keeps this login"),
        "manage.remove" => Says("Remove a login from the computer that keeps it"),
        "manage.reactivate" => Says("Turn a login on again on the computer that keeps it"),
        "manage.clear_condition" => Says("Try a login again on the computer that keeps it"),
        "manage.set_plan" => Says("Change a login\u{2019}s plan on the computer that keeps it"),
        "admin.reactivate" => Says("Turn the selected sign-in on again"),
        "admin.login_move" => Says("Move a sign-in to another of your computers"),
        "admin.login_move_cancel" => Says("Stop the move of a sign-in to another computer"),
        "admin.clear_condition" => Says("Try the selected sign-in again"),
        "admin.grant_revoke_v2" => Says("Take away access to a sign-in or key"),
        "operator.request" => Says("Ask to give a part of CortexKit access to keys"),
        "admin.set_plan" => Says("Change the plan of a sign-in"),
        "admin.set_charge_basis" => Says("Change how a key is charged"),
        "admin.set_this_computer_only" | "admin.secret_set_this_computer_only" => {
            Says("Change which computers keep a key")
        }
        "admin.secret_put" => Says("Save a secret"),
        "admin.secret_edit" => Line::SecretEdit,
        "admin.secret_revoke_grant" => Says("Take away access to a secret"),
        "secret.delete" => Says("Delete a secret"),
        "secret.approve" | "secret.approve_batch" | "access.approve" => {
            Says("Allow access to a sign-in or key")
        }
        "gateway.create" | "apikey.create" | "key.create" | "connect.describe" => Says("Add a key"),
        "sync.resolve" => Says("Choose which version of a key to keep"),
        "recovery.key_create_prepare" => Says("Create a recovery key"),
        "recovery.key_create_confirm" => Says("Start using the new recovery key"),
        "recovery.lock_confirm" => Says(crate::panes::backup::recovery::lock_gate_words(choice)),
        "recovery.key_change_discard" => Says("Discard the new recovery key"),
        "recovery.passkey_prepare" => Says("Make a passkey file for the recovery key"),
        "recovery.password_file_create" => Says("Make a password file for the recovery key"),
        "recovery.key_import" => Says("Use the recovery key of another computer"),
        "recovery.transfer_start" => Says("Use the recovery key of another computer"),
        "recovery.transfer_cancel" => Says("Cancel the recovery key request"),
        "supervisor.restart" => Says("Restart the vault"),
        "supervisor.drain_now" => Says("Restart the part now"),

        // Connections.
        "connections.add_mcp" | "apikey.create+connections.add_mcp" => {
            Says("Install an MCP server")
        }
        "connections.remove_mcp" => Says("Remove an MCP server"),
        "connections.accept_mcp_change" => Says("Accept the changed program of an MCP server"),
        "config.plan+config.apply" | "apikey.create+config.plan+config.apply" => {
            Says("Save the program of an MCP server")
        }
        "connections.tools.approve" => Says("Approve the tools shown"),
        "connections.tools.set" => Says("Change whether a tool may be used"),
        "connections.ask_for_access.set" => match operation.choice.as_str() {
            "true" => Says("Turn on requests for more access for this sign-in"),
            "false" => Says("Turn off requests for more access for this sign-in"),
            _ => Says("Change whether this sign-in asks for more access"),
        },
        "search.set_monthly_limit" => Says("Change a monthly search limit"),
        "github.connection" => Says("Change the GitHub connection"),

        // Settings.
        "config.plan" => match edits(&operation.target).or_else(|| edits(choice)) {
            Some(count) => Settings(count),
            None => Says("Save the settings"),
        },
        "config.apply" => Says(match choice {
            "Turn on" => "Turn on settings approval",
            "Turn off" => "Turn off settings approval",
            _ => "Save the settings changes shown",
        }),
        "config.revert" => Says("Undo a settings change"),
        "config.plan_level" | "config.plan_level_all" => Says("Change the safety level"),
        "route.settings_page" => Says("Change which keys may be paid with"),
        "fleet.setting_publish" => Says("Save a limit for all computers"),
        "fleet.settings_renew" => Says("Confirm your shared settings with the new key"),
        "usage.use_saved_reset" => Says("Use a saved usage reset"),

        // Backup.
        "backup.pause" => Says("Pause backups"),
        "backup.resume" => Says("Resume backups"),
        "restore.start" => Says("Restore files from a backup"),
        "restore.cancel" => Says("Stop restoring files"),
        "export.start" => Says("Export a backup"),
        "export.cancel" => Says("Stop exporting a backup"),
        "backup.delete_restore_points" => Says("Delete backups"),
        "engram.quota_set" => Says("Change the storage limit for backups"),
        "engram.recovery_move" => Says("Move the backup\u{2019}s recovery key"),
        "engram.revoke" => Says("Finish removing a computer from your backups"),
        "engram.backup_enable" => Named("Turn on backup on", Computer, "this computer"),
        "engram.backup_join" => Named("Join the backup on", Computer, "this computer"),
        "engram.backup_enable_cancel" => {
            Named("Stop turning on backup on", Computer, "this computer")
        }

        // Computers, phones and the account.
        "callosum.unpair" => Named("Unpair", Computer, a_computer),
        "callosum.introduce" => Says("Pair two of your computers with each other"),
        crate::wire::start_anew::KIND => Says("Start as a new computer"),
        crate::wire::shared_permissions_use::KIND => {
            Says(crate::panes::computers::shared_permissions::ALLOW)
        }
        "callosum.device_removal_other_start" => {
            Around("Remove", Computer, "a device", " from the account")
        }
        "callosum.device_removal_other_cancel" => Says("Stop removing a device from the account"),
        "callosum.device_removal_other_confirm" => Says("Remove this device from the account"),
        "callosum.rename" => Named("Rename", Computer, a_computer),
        "callosum.sharing_set" => Named("Change what is shared with", Computer, a_computer),
        "callosum.vault_hold_clear" => Around(
            "Let",
            Computer,
            a_computer,
            " use this computer\u{2019}s keys",
        ),
        "callosum.device_access_save" => Named("Change what may be done by", Computer, "a device"),
        "callosum.device_access_reset" => Named("Reset what may be done by", Computer, "a device"),
        "callosum.device_approval_answer" => match choice {
            "Cancel" => Named("Cancel", Request, "a device\u{2019}s request"),
            _ => Named("Approve", Request, "a device"),
        },
        "callosum.pairing_computer_open" | "callosum.remote_pairing_open" => {
            Named("Pair with", Computer, a_computer)
        }
        "callosum.remote_pairing_batch_open" => {
            Says("Pair a new device with all of your computers")
        }
        "callosum.pairing_computer_confirm" | "callosum.remote_pairing_confirm" => {
            Says(match choice {
                "decline" | "mismatch" => "Say that the pairing codes differ",
                _ => "Say that the pairing codes match",
            })
        }
        "callosum.pairing_cancel"
        | "callosum.remote_pairing_cancel"
        | "callosum.remote_pairing_batch_cancel"
        | "callosum.pairing_qr_cancel" => Says("Cancel the pairing"),
        "callosum.remote_pairing_permission_set" => {
            Named("Change which devices may be added by", Computer, a_computer)
        }
        "callosum.pairing_qr_open" => Says("Add a phone"),
        "callosum.pairing_qr_confirm" => Says("Pair the phone that shows this code"),
        "callosum.computer_add_open" => Says("Continue with this code"),
        "callosum.computer_add_confirm" if choice == "review" => Says("Add it anyway"),
        "callosum.computer_add_confirm" => Says("Add the computer shown"),
        "callosum.computer_add_decline" => Says("Don’t add this computer"),
        "callosum.computer_add_take_back" => Says("Remove this computer"),
        "account.add_computer" if choice == "resume" => {
            Says("Show the code to approve this computer")
        }
        "account.add_computer" => Says("Add this computer to the account"),
        "account.open_add_page" => Says("Open the page that adds this computer"),
        "account.copy_add_link" => Says("Copy the link that adds this computer"),
        "account.sign_in" => Says("Sign in to the account"),
        "account.sign_in_second" => Says("Open a second account"),
        "account.email_code" => Says("Send a sign-in code by email"),
        "account.verify" => Says("Sign in with the code"),
        "account.copy_code" => Says("Copy the sign-in code"),
        "account.copy_code_and_open" => Says("Copy the sign-in code and open the page"),
        "account.open_sign_in_page" => Says("Open the sign-in page"),
        "account.cancel_join" => Says("Cancel joining the account"),
        "account.leave" => Says("Leave the account"),
        "account.remove_saved" => {
            Says("Remove this app’s saved sign-in and pairings on this computer")
        }
        "account.pair" => Named("Pair this app with", Computer, a_computer),
        "account.pair_answer" => Says(match operation.target.as_str() {
            "decline" => "Say that the pairing codes differ",
            _ => "Say that the pairing codes match",
        }),
        "account.delete_sign_in" => Says("Sign in to delete the account"),
        "account.delete_email_code" => Says("Send a code to delete the account"),
        "account.delete_verify" => Says("Check the code to delete the account"),
        "account.cancel_deletion" => Says("Keep the account"),

        // The installation itself.
        "update.start" => Says("Update CortexKit on this computer"),
        "update.stop" => Says("Stop the update on this computer"),
        "import.start" | "import.retry" => Says("Import from Legacy Magic Context"),
        "stack.start" => Says("Start CortexKit"),
        "machine.replaces_old" => {
            Says("Use this computer in place of the old computer and start your Fonsos here")
        }
        "machine.answer_open_vault" => {
            Says("Answer the question about opening your saved keys on this computer")
        }
        "app.open" => Says("Open Alfonso again"),
        "app.trust" => Says("Trust this build of Alfonso"),
        "setup.start" => Says("Set up CortexKit"),
        "setup.add_computer.continue" | "add_computer.continue" => {
            Says("Connect this computer to your other computers")
        }
        "setup.add_computer.sign_in" | "add_computer.sign_in" => Says("Sign in on this computer"),
        "setup.add_computer.undo" | "add_computer.undo" => {
            Says("Take this computer out of the account")
        }
        "setup.add_computer.retry" | "add_computer.retry" => Says("Try adding this computer again"),
        "setup.add_computer.open_browser" | "add_computer.open_browser" => {
            Says("Open the sign-in in your browser")
        }
        "setup.add_computer.reopen" | "add_computer.reopen" => Says("Add this computer"),
        "setup.add_computer.hub_review" | "add_computer.hub_review" => {
            Says("Look at what changes when this computer joins")
        }
        "setup.add_computer.hub_answer" => {
            Says("Answer the question about joining your other computers’ message hub")
        }
        "setup.answer" | "setup.words" => Says("Answer a question of the setup"),
        "setup.stop" => Says("Stop the setup"),
        "setup.open_app" => Says("Open Alfonso"),
        "doctor.fix" => Says("Fix the problem shown"),
        "doctor.setup" => Says("Set up the doctor\u{2019}s assistant"),
        "doctor.api_key" => Says("Use a key for the doctor\u{2019}s assistant"),
        "doctor.consent" => Says("Answer the doctor\u{2019}s assistant"),
        "doctor.ask" => Says("Send a question to the doctor\u{2019}s assistant"),
        "doctor.stop" => Says("Stop the doctor\u{2019}s assistant"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
