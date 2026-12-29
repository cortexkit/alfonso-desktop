//! The sudo passwords of the person's other computers, one group for each
//! computer under this computer's own secrets. A row looks and opens as this
//! computer's own do. What it says and whose it is are core's
//! ([`alfonso_core::sign_ins::secrets::there`]).

use alfonso_core::sign_ins::secrets::Kind;
use alfonso_core::sign_ins::secrets::there::{self as rules, Owner};
use rune::{El, col};

use super::detail::{column, fact};
use super::draw;
use crate::panes::flows::line;
use crate::panes::sign_ins::note;
use crate::state::App;
use crate::ui::REGULAR;
use crate::ui::scale::{S2, SIGN_IN_ROW_FACTS};

/// Whose password the vault lists under its member id `computer`.
pub(super) fn owner(s: &App, computer: &str) -> Owner {
    rules::owner(computer, s.data.computers.ids.as_ref(), &|id| {
        s.data.computer_label(id).map(str::to_owned)
    })
}

/// What tells the password `name` of `computer` from every other secret on
/// the page, this computer's own of the same name included: no secret's name
/// holds an `@`.
pub(super) fn id(computer: &str, name: &str) -> String {
    format!("{name}@{computer}")
}

/// The card of the password `name` of `computer`, which is `owner`.
pub(super) fn card(
    s: &App,
    window: crate::state::WindowId,
    pane: u64,
    (computer, name): (&str, &str),
    owner: &Owner,
    [first, last]: [bool; 2],
) -> El {
    let page = &s.panes.sign_ins.secrets;
    let id = id(computer, name);
    let opened = page.opened.as_deref() == Some(&id);
    let words = owner.line();
    let label = format!("{name}, {words}");
    let title = draw::title(s, name);
    let words = line(words, SIGN_IN_ROW_FACTS, REGULAR, s.palette.ink_3)
        .min_w(0.)
        .truncate();
    let row = draw::disclose_row(s, pane, &id, label.clone(), opened).child(draw::tile(
        s,
        Kind::LocalProgram,
        None,
        None,
    ));
    let row = if super::fleet::narrow(s, pane) {
        row.child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(title)
                .child(words),
        )
    } else {
        row.child(title.shrink()).child(words.grow(1.).shrink())
    };
    draw::list_item(s, &label, first, last)
        .child(row.on_press(draw::toggle(&id)))
        .children(opened.then(|| {
            details(s, computer, name, owner)
                .children(super::there_delete::action(s, window, computer, name))
        }))
}

/// The accounts this password is for, and why the computer cannot use it.
fn details(s: &App, computer: &str, name: &str, owner: &Owner) -> El {
    let page = &s.panes.sign_ins.secrets;
    let Some(password) = page.book.password(computer, name) else {
        return rune::el();
    };
    column()
        .child(fact(
            s,
            "Used on",
            &alfonso_core::sign_ins::secrets::sudo_as(&password.targets),
        ))
        .child(note(s, &owner.explanation()))
}
