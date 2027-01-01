//! The Catalog side's parts for an installed package beyond its facts: what
//! uses it (each Alfonso, project or computer a link to it), the update
//! this computer's Fonsos and Projects offers for it, which opens the same
//! review an install has (`review`), and its removal, with the box that
//! removes it from everything that uses it in one press.
//!
//! What each says, and which press does what, are core's rules
//! (`alfonso_core::panes::catalog::{used_by, update, remove}`); the reads
//! and writes go out from `source::catalog_reads::manage` . A removal goes
//! out only at a press on the box's action, after it passed the input gate,
//! and names the plan the box showed.

use alfonso_core::panes::catalog::remove::{self as removal, Also, Removing, Tone};
use alfonso_core::panes::catalog::update::service::Choice;
use alfonso_core::panes::catalog::used_by::{self as rules, Group};
use alfonso_core::panes::catalog::{Pick, flow_hint, parents, removable, selection, update};
use alfonso_core::wire::cloud_catalog::browse::Package;
use alfonso_core::wire::outbox;
use alfonso_core::wire::projects::catalog_remove::Leaving;
use alfonso_core::wire::projects::catalog_uses::{User, UserKind};
use alfonso_core::wire::projects::kinds::Installed;
use rune::{Cursor, El, Tx, col, row};

use super::super::flows::{caption, line};
use super::Open;
use super::side::program;
use crate::icons;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::catalog_reads::{can_write, drawn_updates, manage as send};
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S2, S4, S6, S8, S10, S12, TEXT};
use crate::ui::{REGULAR, SEMIBOLD, icon};

pub(super) fn review_key(pane: u64) -> String {
    format!("catalog-{pane}-review-update")
}

pub(super) fn remove_key(pane: u64) -> String {
    format!("catalog-{pane}-remove")
}

fn confirm_key(pane: u64) -> String {
    format!("catalog-{pane}-remove-confirm")
}

fn box_key(pane: u64) -> String {
    format!("catalog-{pane}-remove-box")
}

fn close_key(pane: u64) -> String {
    format!("catalog-{pane}-remove-close")
}

/// What the side of pane `pane` in this window shows in place of
/// `package`'s own view, while that package is picked.
pub(super) fn open_for<'a>(
    s: &'a App,
    which: impl crate::state::Which,
    package: &str,
) -> Option<&'a Open> {
    s.windows
        .get(which)
        .panes
        .catalog
        .open
        .as_ref()
        .filter(|open| match open {
            Open::Remove(name) => {
                name == package
                    && (can_remove(s, name)
                        || s.data
                            .cloud_catalog
                            .removals
                            .of(name)
                            .and_then(|r| r.write.as_ref())
                            .is_some_and(|w| w.stage == removal::Stage::Removed))
            }
            Open::RemoveServer(_) => false,
        })
}

/// A change made elsewhere can close a review. Forget it even if the
/// package later reverts to its original version: that needs a new review.
pub(super) fn retire_closed(s: &mut App, tx: &Tx) -> bool {
    let window = tx.window_key();
    let own = &s.windows.get(window).panes.catalog;
    match &own.open {
        None => return false,
        Some(Open::RemoveServer(id)) => {
            let id = id.clone();
            if !program::removal_ended(s, window, &id) {
                return false;
            }
            // Forgotten too, so that it doesn't stand open elsewhere.
            crate::source::connections::add_server::stdio::side::close_removal(s, &id);
            s.windows.get_mut(window).panes.catalog.open = None;
            return true;
        }
        Some(Open::Remove(_)) => {}
    }
    if let Some(super::Pick::Package(name)) = &own.pick
        && open_for(s, window, name).is_some()
    {
        return false;
    }
    s.windows.get_mut(window).panes.catalog.open = None;
    true
}

/// A list refresh can arrive between drawing a button and its press.
fn can_remove(s: &App, name: &str) -> bool {
    selection(name, s.data.cloud_catalog.installed.as_ref())
        .selected()
        .is_some_and(removable)
}

/// The package named `name` as the list last gave it.
pub(super) fn package(s: &App, name: &str) -> Option<Package> {
    s.data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .find(|package| package.name == name)
        .cloned()
}

/// A user as the person knows it: an Alfonso or a project by its name, a
/// computer by its name, a kind of project by its title. One the app can't
/// name reads as what it is, never as its id.
pub(super) fn user_name(s: &App, user: &User) -> String {
    match user.kind {
        UserKind::Agent => s
            .agent(&user.id)
            .map_or_else(|| "a Fonso".into(), |agent| agent.name.clone()),
        UserKind::Project => crate::panes::projects::projects(s)
            .and_then(|list| {
                list.into_iter()
                    .find(|(id, _)| *id == user.id)
                    .map(|(_, name)| name)
            })
            .unwrap_or_else(|| "a project".into()),
        UserKind::Computer => s
            .data
            .computer_label(&user.id)
            .unwrap_or("a computer")
            .to_owned(),
        UserKind::Kind => rules::kind_name(&user.id, crate::panes::projects::kinds(s)),
        UserKind::Other => "something else".into(),
    }
}

/// A package's short name, from its full one.
fn short(name: &str) -> String {
    name.rsplit('/').next().unwrap_or(name).to_owned()
}

/// One user, drawn as a chip: an Alfonso with its creature, a project with
/// a folder, a computer with a screen, each a link that opens it. A kind
/// of project is only named.
pub(super) fn chip(s: &InWindow, pane: u64, user: &User) -> El {
    let p = &s.palette;
    let name = user_name(s, user);
    let lead = match user.kind {
        UserKind::Agent => s
            .agent(&user.id)
            .map(|agent| crate::ui::avatar(s, agent, 16.)),
        UserKind::Project => Some(icon(&icons::FOLDER, 12., p.ink_2)),
        UserKind::Computer => Some(icon(&icons::MONITOR, 12., p.ink_2)),
        UserKind::Kind | UserKind::Other => None,
    };
    let body = row()
        .center_y()
        .gap(5.)
        .pl(if lead.is_some() { 3. } else { S8 })
        .pr(S8)
        .py(S2)
        .radius(11.)
        .fill(p.sheet_2)
        .min_w(0.)
        .children(lead.map(El::a11y_hidden))
        .child(
            line(name.clone(), 12., REGULAR, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    let id = user.id.clone();
    let open: Option<fn(&mut App, &str, &mut Tx)> = match user.kind {
        UserKind::Agent if s.agent(&user.id).is_some() => {
            Some(|s: &mut App, id: &str, tx: &mut Tx| s.show_alfonso(id, tx))
        }
        UserKind::Project => Some(|s: &mut App, id: &str, tx: &mut Tx| {
            crate::panes::projects::show_project(s, id.to_owned(), tx);
        }),
        UserKind::Computer => Some(|s: &mut App, _: &str, tx: &mut Tx| {
            s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx);
        }),
        UserKind::Agent | UserKind::Kind | UserKind::Other => None,
    };
    let Some(open) = open else {
        return body.role("label").label(name);
    };
    body.key(format!("catalog-{pane}-user-{}-{id}", kind_word(user.kind)))
        .role("link")
        .label(name)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| open(s, &id, tx))
}

fn kind_word(kind: UserKind) -> &'static str {
    match kind {
        UserKind::Agent => "agent",
        UserKind::Project => "project",
        UserKind::Computer => "computer",
        UserKind::Kind => "kind",
        UserKind::Other => "other",
    }
}

/// How many users of one group the side draws as chips; the rest are
/// counted after them. Fonsos and Projects sends up to 256.
const SHOWN_USERS: usize = 12;

/// One group's line: how its users use the package, then each of them. The
/// heading above already says "Used by", so a group doesn't say it again.
pub(super) fn group_row(s: &InWindow, pane: u64, group: &Group) -> El {
    let p = &s.palette;
    let rest = group.users.len().saturating_sub(SHOWN_USERS);
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .items_start()
        .children(
            (group.label != rules::CAPTION)
                .then(|| line(group.label, 12.5, REGULAR, p.ink_2).pt(S2)),
        )
        .child(
            row()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .gap(S6)
                .flex_wrap()
                .children(
                    group
                        .users
                        .iter()
                        .take(SHOWN_USERS)
                        .map(|user| chip(s, pane, user)),
                )
                .children(
                    (rest > 0)
                        .then(|| line(format!("and {rest} more"), 12., REGULAR, p.ink_3).pt(S2)),
                ),
        )
}

pub(super) fn words(words: impl Into<String>, p: &Palette) -> El {
    line(words, 12.5, REGULAR, p.ink_2).min_w(0.).wrap()
}

pub(super) fn quiet(words: impl Into<String>, p: &Palette) -> El {
    line(words, 11.5, REGULAR, p.ink_3).min_w(0.).wrap()
}

fn section(caption_words: &str, body: Vec<El>, p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(caption(caption_words, p))
        .children(body)
}

/// What uses an installed package.
pub(super) fn used_by(s: &InWindow, pane: u64, package: &Package, installed: &Installed) -> El {
    let p = &s.palette;
    let read = s.data.cloud_catalog.used_by.of(&package.name);
    let mut body: Vec<El> = Vec::new();
    let parents = parents(installed);
    if !parents.is_empty() {
        for parent in parents {
            let title = selection(parent, s.data.cloud_catalog.installed.as_ref())
                .selected()
                .and_then(|row| row.title.as_deref())
                .unwrap_or(parent);
            body.push(words(title, p));
        }
        body.push(quiet(
            "This package can’t be removed while another package needs it.",
            p,
        ));
    }
    body.extend(rules::lead(package.kind).map(|words_| words(words_, p)));
    let uses = read
        .and_then(|read| read.read())
        .map_or(&[][..], |used| &used.users[..]);
    let here = super::plugin_enabled_for(s, &package.name);
    let missing = rules::unreported(&package.name, uses, here)
        .filter(|_| package.kind == alfonso_core::wire::cloud_catalog::browse::Kind::Plugin);
    if let Some(count) = missing {
        body.push(words(rules::local_count(count), p));
        if read.and_then(|answer| answer.read()).is_some() {
            body.push(quiet(rules::MISSING_NAMES, p));
        }
    }
    match rules::status(package.kind, read) {
        Some(rules::NO_FONSO) if missing.is_some() => {}
        Some(rules::NOTHING) if !parents.is_empty() => {}
        Some(status) => body.push(quiet(status, p)),
        None => {
            body.extend(
                rules::groups(package.kind, uses)
                    .iter()
                    .map(|group| group_row(s, pane, group)),
            );
            body.extend(rules::not_here(package.kind, uses, here).map(|words_| quiet(words_, p)));
        }
    }
    body.extend(
        flow_hint(package.kind, installed)
            .or_else(|| rules::after(package.kind))
            .map(|words_| quiet(words_, p)),
    );
    section(rules::CAPTION, body, p)
}

/// A command of the update or the removal, at the form height. A name in
/// the words can be long: they give way at the side's width, and the
/// spoken label keeps them whole.
pub(super) fn button(s: &InWindow, key: String, words: String, weight: Weight) -> El {
    super::command(&s.palette, &words, weight, Size::Form, true)
        .key(key)
        .min_w(0.)
        .shrink()
}

/// The button whose words are red, for a removal.
fn danger(s: &InWindow, key: String, words: String, enabled: bool) -> El {
    super::command(&s.palette, &words, Weight::PlainDanger, Size::Form, enabled)
        .key(key)
        .min_w(0.)
        .shrink()
}

/// The update this computer's Fonsos and Projects offers for `package` ,
/// with its button, which opens the review of exactly that release and
/// sends nothing itself. The service chose the release after checking every
/// package that depends on this one, so it can be older than the public
/// list's latest; the side never compares versions itself.
pub(super) fn update_section(
    s: &InWindow,
    pane: u64,
    package: &Package,
    this_year: i32,
) -> Option<El> {
    let p = &s.palette;
    let choice = offered(s, package)?;
    let mut offer = update::offer(package, &choice, this_year);
    if let Some(reason) = drawn_updates(s)?
        .rows()
        .iter()
        .find(|row| row.choice() == Some(&choice))
        .and_then(|row| row.inventory.eligibility)
        .and_then(|eligibility| update::automatic::reason(eligibility, s.zone()))
    {
        offer.push(' ');
        offer.push_str(&reason);
    }
    let container = super::review::offer_row(&choice.stamp, &choice.package);
    let review = button(s, review_key(pane), update::REVIEW.into(), Weight::Plain)
        .on_press(move |s: &mut App, tx: &mut Tx| review_update(s, pane, &choice, tx));
    Some(section(
        "Update",
        vec![words(offer, p), container.child(review)],
        p,
    ))
}

/// The service's offer to update `package`, as it was last current. It
/// stands while the offers are read again, after the connection dropped or
/// the stream of changes to what's installed was interrupted; a press then
/// opens nothing, since opening asks whether the offer is current now. None
/// when no read ever vouched for one, when the offer is for another kind of
/// package or another installed version than the list of what's installed
/// selects, while a removal of the package is out, and while a change of it
/// sent this session hasn't ended.
fn offered(s: &App, package: &Package) -> Option<Choice> {
    let choice = drawn_updates(s)?
        .rows()
        .iter()
        .filter_map(|row| row.choice())
        .find(|choice| choice.package == package.name)?;
    (choice.kind == package.kind
        && super::review::update_fits(s, choice)
        && super::install::unresolved(s, &package.name).is_none())
    .then(|| choice.clone())
}

/// "Review update…" on the side of pane `pane`, drawn for `choice`: opens
/// the review of exactly that release while this window's side still
/// offers it, whole. A press drawn before the offer changed, before the
/// pick moved on, or before the same version came back from a later read
/// of what's installed, opens nothing.
fn review_update(s: &mut App, pane: u64, choice: &Choice, tx: &mut Tx) {
    let window = tx.window_key();
    let own = &s.windows.get(window).panes.catalog;
    let picked = matches!(&own.pick, Some(Pick::Package(name)) if *name == choice.package);
    if !picked || open_for(s, window, &choice.package).is_some() {
        return;
    }
    let Some(package) = package(s, &choice.package) else {
        return;
    };
    if offered(s, &package).as_ref() == Some(choice) {
        super::review::open_update(s, pane, review_key(pane), choice, tx);
    }
}

/// "Remove…", which opens the box.
pub(super) fn remove_button(s: &InWindow, pane: u64, package: &Package) -> El {
    let name = package.name.clone();
    row().w_full().min_w(0.).child(
        button(s, remove_key(pane), removal::REMOVE.into(), Weight::Plain)
            .on_press(move |s: &mut App, tx: &mut Tx| open_remove(s, pane, &name, tx)),
    )
}

/// Opens the box that removes the package named `name`, and reads what
/// removing it would do. Nothing is removed until the box's own press.
fn open_remove(s: &mut App, pane: u64, name: &str, tx: &mut Tx) {
    if !can_remove(s, name) {
        return;
    }
    let window = tx.window_key();
    s.windows.get_mut(window).panes.catalog.open = Some(Open::Remove(name.to_owned()));
    if can_write(s)
        && Shown::quiet(&mut s.data.cloud_catalog)
            .removals
            .previewing(name)
    {
        send::send_plan(s, name.to_owned());
    }
    crate::ui::focus_when_shown(tx, close_key(pane));
    crate::ui::sight::show(tx, super::side::scroll_key(pane), box_key(pane));
}

/// Closes the removal the side of pane `pane` shows, and gives the
/// keyboard back to the button that opened it. False when it shows none.
pub(super) fn close(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let window = tx.window_key();
    let Some(open) = s.windows.get_mut(window).panes.catalog.open.take() else {
        return false;
    };
    let key = match open {
        Open::Remove(_) => remove_key(pane),
        Open::RemoveServer(_) => program::remove_key(pane),
    };
    crate::ui::focus_when_shown(tx, key);
    true
}

/// The box that removes `package`.
pub(super) fn remove_box(s: &InWindow, pane: u64, package: &Package) -> El {
    let p = &s.palette;
    let empty = Removing::default();
    let removing = s
        .data
        .cloud_catalog
        .removals
        .of(&package.name)
        .unwrap_or(&empty);
    let shown = removal::removal_box(
        package,
        removing,
        super::connection::removal_facts(s, package),
        |user| user_name(s, user),
        short,
    );
    let offer = match removing.write.as_ref().map(|write| &write.stage) {
        Some(removal::Stage::CannotAsk(today)) => {
            use alfonso_core::wire::projects::{PRESENCE_UNAVAILABLE, presence_words};
            Some(crate::ui::setup_offer::cannot_ask(
                s,
                presence_words(PRESENCE_UNAVAILABLE).unwrap_or(""),
                today,
            ))
        }
        _ => None,
    };
    let refusal = || {
        offer.as_ref().map(|offer| {
            crate::ui::setup_offer::element(
                s,
                &format!("catalog-{pane}-remove-setup-operator-prompt"),
                offer,
                |text| {
                    line(text, TEXT.size, REGULAR, p.page_warning)
                        .min_w(0.)
                        .wrap()
                },
            )
        })
    };
    let digest = removing.plan().map(|plan| plan.digest.clone());
    let name = package.name.clone();
    let action = shown.button.as_ref().map(|(words_, enabled)| {
        if matches!(
            removing.write.as_ref().map(|write| &write.stage),
            Some(removal::Stage::Removing)
        ) {
            return crate::ui::action::dim_waiting(danger(
                s,
                confirm_key(pane),
                words_.clone(),
                true,
            ));
        }
        let name = name.clone();
        let digest = digest.clone();
        danger(s, confirm_key(pane), words_.clone(), *enabled).on_press(
            move |s: &mut App, tx: &mut Tx| {
                if let Some(digest) = &digest {
                    confirm(s, pane, &name, digest, tx);
                }
            },
        )
    });
    let close = button(s, close_key(pane), shown.close.into(), Weight::Plain).on_press(
        move |s: &mut App, tx: &mut Tx| {
            close(s, pane, tx);
        },
    );
    col()
        .key(box_key(pane))
        .role("group")
        .label(shown.title.clone())
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(S12)
        .py(S12)
        .radius(10.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(
            line(shown.title, 13.5, SEMIBOLD, p.ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .children(shown.groups.iter().map(|group| group_row(s, pane, group)))
        .children(shown.lines.into_iter().map(|(tone, words_)| match tone {
            Tone::Text => words(words_, p),
            Tone::Quiet => quiet(words_, p),
            Tone::Notice => line(words_, 12., REGULAR, p.page_warning).min_w(0.).wrap(),
        }))
        .children(
            offer
                .as_ref()
                .is_some_and(|offer| !offer.button)
                .then(refusal)
                .flatten(),
        )
        .children(
            shown
                .button
                .as_ref()
                .and_then(|_| also_removed(s, pane, &package.name, removing)),
        )
        .children(
            offer
                .as_ref()
                .is_some_and(|offer| offer.button)
                .then(refusal)
                .flatten(),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .flex_wrap()
                .children(action)
                .child(close),
        )
}

/// The key of the button that names every package that goes along.
fn leaving_key(pane: u64) -> String {
    format!("catalog-{pane}-remove-leaving")
}

/// The line naming the packages that go along with the one named `package`,
/// by the titles this computer's installed list gives them.
fn also_removed(s: &InWindow, pane: u64, package: &str, removing: &Removing) -> Option<El> {
    let p = &s.palette;
    let installed = s.data.cloud_catalog.installed.as_ref();
    let installed = installed.and_then(|answer| answer.read());
    let title = |leaving: &Leaving| {
        installed
            .into_iter()
            .flatten()
            .find(|one| one.name == leaving.name && one.version == leaving.version)
            .and_then(|one| one.title.clone())
            .unwrap_or_else(|| short(&leaving.name))
    };
    Some(match removal::also_removed(package, removing, title)? {
        Also::Whole(words_) => quiet(words_, p),
        Also::Cut { start, more, end } => {
            let name = package.to_owned();
            row()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .flex_wrap()
                .center_y()
                .child(quiet(start, p).shrink())
                .child(
                    super::command(p, &more, Weight::Plain, Size::Compact, true)
                        .key(leaving_key(pane))
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            s.data.cloud_catalog.removals.show_all_leaving(&name);
                            // The button is gone now: the keyboard goes to the
                            // one that changes nothing.
                            crate::ui::focus(tx, close_key(pane));
                        })
                        .press_on_return(),
                )
                .child(quiet(end, p).shrink())
        }
    })
}

/// A press on the box's action for the package named `name`, drawn for
/// the plan whose digest is `digest`: the removal goes out only while that
/// plan is still the one held, and only if the press passes the input
/// gate. The same plan again is a retry, under the key it had.
fn confirm(s: &mut App, pane: u64, name: &str, digest: &str, tx: &mut Tx) {
    let held = &s.data.cloud_catalog;
    let Some(removing) = held.removals.of(name) else {
        return;
    };
    let Some(plan) = removing.plan() else {
        return;
    };
    let Some(current) = package(s, name) else {
        return;
    };
    if !can_remove(s, name)
        || held.removals.out(name)
        || plan.digest != digest
        || removal::missing_users(&current, plan, super::plugin_enabled_for(s, name)).is_some()
        || !can_write(s)
    {
        return;
    }
    // The key is kept for the plan whether or not the press passes, so a
    // later press on the same plan reads as a retry. No pane draws it.
    let key = Shown::quiet(&mut s.data.cloud_catalog)
        .removals
        .key(name, digest, outbox::new_id);
    let operation = removal::remove_operation(name, digest, &key);
    if !s.allows(&confirm_key(pane), &operation, tx) {
        return;
    }
    s.data
        .cloud_catalog
        .removals
        .removing(name, digest, key.clone());
    send::send_remove(s, name, digest, key);
}
