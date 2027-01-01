//! How the folder picker looks: the shared folder browser's crumbs, list
//! and open folder path; what to do on the
//! holder's first page and why an Add was refused under them; and Cancel
//! and Add in the foot. Every size is named here or comes from the scale.

use alfonso_core::model::Agent;
use alfonso_core::panes::details_dialog::elsewhere::Control;
use alfonso_core::panes::details_dialog::folder_browser::View;
use alfonso_core::panes::details_dialog::folders::browse::{self as rules, Picker, Standing};
use alfonso_core::panes::details_dialog::{self as details_rules};
use alfonso_core::panes::projects::project_folder::check_listed;
use rune::{El, col, el, row};

use super::super::Opened;
use super::super::draw::{button, wrap};
use super::super::window::Content;
use super::{
    ADD, AGAIN, CANCEL, InDetails, add, add_control, can_retry, close, registry, retry, seen_of,
    standing,
};
use crate::dialog::folder_browser::{
    self as shared, DETAIL_SIZE, HINTS, Host, Move, NAME_SIZE, Status,
};
use crate::dialog::{Foot, Weight};
use crate::state::{App, InWindow};
use crate::ui::scale::{S12, S16};

/// How far the picker's content stands in from the dialog's sides, as the
/// details' rows do.
const INSET: f32 = 20.;

/// The picker as a page of the details.
pub(in crate::dialog::details) fn content(
    s: &InWindow,
    opened: &Opened,
    picker: &Picker,
    agent: &Agent,
) -> Content {
    let computer = picker.origin.computer.as_str();
    let project = registry(opened)
        .and_then(|registry| registry.project(&picker.origin.project))
        .map(|project| project.name.as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(agent.project.as_str());
    let mut foot = Foot::new(HINTS);
    foot.escape_action(details_rules::CANCEL);
    foot.actions.push(button(
        s,
        CANCEL,
        details_rules::CANCEL,
        Weight::Plain,
        true,
        |s, tx| {
            close(s, tx);
        },
    ));
    let standing = standing(s, opened, picker);
    let feedback = opened
        .browse_feedback
        .0
        .as_ref()
        .filter(|face| standing.current() && picker.visit() == face.visit);
    let visible = feedback.map_or(picker, |face| &face.before);
    let drawn = super::super::remote::review(s, s.id());
    let addable = picker
        .addable(registry(opened).and_then(|registry| registry.project(&picker.origin.project)))
        .map(|(path, visit)| (path.to_owned(), visit));
    let enabled = add_control(s, opened, None) == Some(Control::Button { enabled: true });
    let git_folder = picker
        .complete()
        .filter(|folder| check_listed(&folder.path).is_err());
    let label = if git_folder.is_some() && standing.current() {
        "Choose another…".into()
    } else if standing.current() {
        visible.add_label()
    } else {
        rules::ADD_FOLDER.into()
    };
    let wait = feedback
        .filter(|face| face.kind == super::Pressed::Add)
        .map(|face| face.wait)
        .unwrap_or_default();
    let parent = git_folder.map(|folder| {
        folder
            .parents
            .iter()
            .rposition(|parent| check_listed(&parent.path).is_ok())
    });
    foot.actions.push(super::super::draw::feedback_action(
        s,
        ADD,
        (&label, "Adding…"),
        Weight::Primary,
        enabled || git_folder.is_some() && standing.current(),
        wait,
        move |s, tx| {
            if let Some(parent) = parent {
                let which = s.windows.id_of(tx.window_key());
                if InDetails::current(s, which) && InDetails::act(s, which, Move::Crumb(parent)) {
                    s.wake_for_poll();
                    tx.instant();
                }
            } else if let (Some(drawn), Some((path, visit))) = (&drawn, &addable) {
                add(s, tx, drawn, path, *visit);
            }
        },
    ));
    let held_by = &s.agent(opened.agent()).unwrap_or(&opened.original).name;
    let status = Status {
        current: standing.current(),
        // A lost permission or a replaced link leaves nothing of what the
        // picker showed; a move keeps it in sight.
        cleared: matches!(standing, Standing::Reconnected | Standing::Lost),
        held: picker.adding().is_some(),
        ended: standing.words(held_by, computer),
    };
    let again = || try_again(s, opened);
    let browser = visible.browser();
    let body = col()
        .key("details-browse")
        .min_w(0.)
        .w_full()
        .px(INSET)
        .py(S16)
        .gap(S12)
        .child(shared::trail::<InDetails>(s, browser, computer, &status))
        .child(rule(s))
        .child(shared::list::<InDetails>(
            s,
            &seen_of(opened, visible),
            computer,
            &status,
            &again,
        ))
        .child(rule(s))
        .children(under(
            s,
            opened,
            visible,
            &status,
            project,
            &again,
            wait.busy(),
        ));
    Content {
        title: rules::title(computer),
        subtitle: None,
        body,
        foot,
    }
}

fn rule(s: &App) -> El {
    el().w_full().h(1.).fill(s.palette.rule)
}

/// Try again under a read that failed.
fn try_again(s: &App, opened: &Opened) -> El {
    let wait = opened
        .browse_feedback
        .0
        .as_ref()
        .filter(|face| face.kind == super::Pressed::Retry)
        .map(|face| face.wait)
        .unwrap_or_default();
    row().child(
        super::super::draw::feedback_action(
            s,
            AGAIN,
            (details_rules::TRY_AGAIN, "Reading…"),
            Weight::Plain,
            can_retry(s, opened),
            wait,
            retry,
        )
        .control,
    )
}

/// What stands under the list: on the first page what to do, in a folder
/// what the shared browser says of it; then why Add was refused.
fn under(
    s: &App,
    opened: &Opened,
    picker: &Picker,
    status: &Status,
    project: &str,
    again: &dyn Fn() -> El,
    dim_refusal: bool,
) -> Vec<El> {
    let p = &s.palette;
    let computer = picker.origin.computer.as_str();
    let browser = picker.browser();
    let mut lines = Vec::new();
    if matches!(browser.view(), View::Places(_)) && !status.cleared {
        lines.push(wrap(rules::open_one(project), NAME_SIZE, p.ink_2));
    }
    lines.extend(shared::folder_lines::<InDetails>(
        s, browser, computer, status, again,
    ));
    if let Some(words) = picker
        .complete()
        .filter(|_| status.current)
        .and_then(|folder| check_listed(&folder.path).err())
    {
        lines.push(wrap(words, DETAIL_SIZE, p.danger).role("status"));
    }
    if let Some(failure) = picker.refused().filter(|_| status.current) {
        let words = rules::refusal(failure, registry(opened), project, computer);
        lines.push(
            wrap(words, DETAIL_SIZE, p.danger)
                .key("details-browse-refused")
                .opacity(if dim_refusal { 0.55 } else { 1. })
                .role("alert"),
        );
    }
    lines
}
