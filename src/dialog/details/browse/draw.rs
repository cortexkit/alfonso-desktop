//! How the folder picker looks: the shared folder browser's crumbs, list
//! and open folder path, under the picker's own head; what to do on the
//! holder's first page and why an Add was refused under them; and Cancel
//! and Add in the foot. Every size is named here or comes from the scale.

use alfonso_core::model::Agent;
use alfonso_core::panes::details_dialog::elsewhere::Control;
use alfonso_core::panes::details_dialog::folder_browser::View;
use alfonso_core::panes::details_dialog::folders::browse::{self as rules, Picker, Standing};
use alfonso_core::panes::details_dialog::{self as details_rules};
use rune::{El, col, el, row};

use super::super::Opened;
use super::super::draw::{button, wrap};
use super::{
    ADD, AGAIN, CANCEL, InDetails, add, add_control, can_retry, close, registry, retry, seen_of,
    standing,
};
use crate::dialog::folder_browser::{self as shared, DETAIL_SIZE, HINTS, NAME_SIZE, Status};
use crate::dialog::{Foot, Frame, Ground, Head, Weight};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{S12, S16};

/// How far the picker's content stands in from the dialog's sides, as the
/// details' rows do.
const INSET: f32 = 20.;
/// The side of the computer in the head.
const TILE_ICON: f32 = 23.;

/// The picker as a page of the details.
pub(in crate::dialog::details) fn frame(
    s: &InWindow,
    opened: &Opened,
    picker: &Picker,
    agent: &Agent,
) -> Frame {
    let p = &s.palette;
    let computer = picker.origin.computer.as_str();
    let project = registry(opened)
        .and_then(|registry| registry.project(&picker.origin.project))
        .map(|project| project.name.as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(agent.project.as_str());
    let title = rules::title(computer);
    let mut head = Head::new(s, title.clone());
    head.tile = Some(icon(&icons::MONITOR, TILE_ICON, p.ink_2).a11y_hidden());
    head.subtitle = Some(rules::subtitle(&agent.name, project));
    head.close_last = true;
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
    let drawn = super::super::remote::review(s, s.id());
    let addable = picker
        .addable(registry(opened).and_then(|registry| registry.project(&picker.origin.project)))
        .map(|(path, visit)| (path.to_owned(), visit));
    let enabled = add_control(s, opened, None) == Some(Control::Button { enabled: true });
    let label = if standing.current() {
        picker.add_label()
    } else {
        rules::ADD_FOLDER.into()
    };
    foot.actions.push(button(
        s,
        ADD,
        &label,
        Weight::Primary,
        enabled,
        move |s, tx| {
            if let (Some(drawn), Some((path, visit))) = (&drawn, &addable) {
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
    let browser = picker.browser();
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
            &seen_of(opened, picker),
            computer,
            &status,
            &again,
        ))
        .child(rule(s))
        .children(under(s, opened, picker, &status, project, &again));
    Frame {
        width: details_rules::WIDTH,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

fn rule(s: &App) -> El {
    el().w_full().h(1.).fill(s.palette.rule)
}

/// Try again under a read that failed.
fn try_again(s: &App, opened: &Opened) -> El {
    row().child(
        button(
            s,
            AGAIN,
            details_rules::TRY_AGAIN,
            Weight::Plain,
            can_retry(s, opened),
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
    if let Some(failure) = picker.refused().filter(|_| status.current) {
        let words = rules::refusal(failure, registry(opened), project, computer);
        lines.push(
            wrap(words, DETAIL_SIZE, p.danger)
                .key("details-browse-refused")
                .role("alert"),
        );
    }
    lines
}
