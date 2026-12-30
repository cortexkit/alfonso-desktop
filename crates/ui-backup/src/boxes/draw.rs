//! Draws the boxes of `boxes`: the opened restore point's Export… and Delete…
//! (or why it can't be deleted), the delete and export boxes in its card, the
//! older-than box under a computer's heading, and the Storage card's limit.

use alfonso_core::panes::backup::delete::{self as deleting, Deletable, Span};
use alfonso_core::panes::backup::{self as rules, export as exports, limit as limits};
use alfonso_core::wire::backup::{Place, Selector};
use rune::{El, Key, Tx, col, row, text, text_input};

use super::super::draw::{command, words};
use super::super::{cannot_ask, own_mut, point_of};
use super::{
    all_key, change_key, delete_key, export_key, field_key, older_key, shown_delete, shown_export,
    shown_limit, shown_older,
};
use alfonso_desktop::palette::Palette;
use alfonso_desktop::source::backup::Writing;
use alfonso_desktop::state::{App, InWindow, WindowId};
use alfonso_desktop::ui::action::{Size, Weight};
use alfonso_desktop::ui::kit::{Choice, choice_or_off};
use alfonso_desktop::ui::scale::{self, S2, S8, S10, S12};
use alfonso_desktop::ui::{REGULAR, SEMIBOLD};

/// A button of a box, keyed so the keyboard can be handed back to it, and
/// named for the tests. A box's own answers take the form height; a
/// command beside a line of words takes the compact one.
fn small(
    s: &App,
    key: String,
    id: &str,
    said: &str,
    (weight, size): (Weight, Size),
    disabled: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    command(s, said, weight, size, !disabled, press)
        .key(key)
        .test_id(id)
}

/// A box in a card: a sheet a step darker than the card's, with a hairline.
fn frame(key: String, id: &str, label: String, p: &Palette) -> El {
    col()
        .key(key)
        .test_id(id)
        .role("group")
        .label(label)
        .mx(8.)
        .mb(6.)
        .px(14.)
        .py(S12)
        .gap(S8)
        .radius(10.)
        .fill(p.sheet_2)
        .border(1., p.rule)
        .border_layout()
}

/// The box's question, on as many lines as it takes.
fn question(said: impl Into<String>, p: &Palette) -> El {
    words(said, 13., 18., SEMIBOLD, p.ink)
        .role("heading")
        .w_full()
        .min_w(0.)
        .wrap()
}

/// What the press on the box's button `control` was refused with, if it was,
/// until the next press.
fn refusal(s: &App, window: WindowId, control: &str, writing: &Writing) -> Option<El> {
    cannot_ask::written(s, control, writing, |said| {
        alfonso_desktop::ui::refusal_text(said, !s.windows.get(window).looks_only(), |text| {
            line(text, true, &s.palette)
        })
    })
}

/// A line of the box, wrapping.
fn line(said: impl Into<String>, danger: bool, p: &Palette) -> El {
    let el = words(
        said,
        12.5,
        17.,
        REGULAR,
        if danger { p.danger } else { p.ink_2 },
    )
    .w_full()
    .min_w(0.)
    .wrap();
    if danger { el.role("status") } else { el }
}

/// The note beside a box's buttons: engram asks this computer's check, or
/// is waiting for it now. None while the box says that this computer couldn't
/// ask for it.
fn check_note(writing: Option<&Writing>, p: &Palette) -> Option<El> {
    if writing.is_some_and(|writing| writing.cannot_ask) {
        return None;
    }
    let waiting = writing.is_some_and(|writing| writing.out);
    let note = words(
        if waiting {
            rules::WAITING_FOR_CHECK
        } else {
            rules::ASKS_CHECK
        },
        12.,
        16.,
        REGULAR,
        p.ink_3,
    );
    Some(note.min_w(0.).shrink().truncate())
}

fn buttons() -> El {
    row().gap(S8).pt(S2).min_w(0.).center_y()
}

fn close_button(s: &App, pane: u64, said: &str) -> El {
    small(
        s,
        format!("backup-{pane}-box-close"),
        "button:box-close",
        said,
        (Weight::Plain, Size::Form),
        false,
        move |s: &mut App, tx| super::close(s, pane, tx),
    )
}

/// The opened restore point's Export… and Delete…, at the right of its
/// head. Only at the restore point's top.
pub(crate) fn head_actions(s: &InWindow, pane: u64, place: &Place) -> Option<El> {
    if !super::at_top(place) {
        return None;
    }
    let point = point_of(s, s.id(), place)?;
    let export = exports::offered(point).then(|| {
        small(
            s,
            export_key(pane),
            "button:export",
            exports::EXPORT,
            (Weight::Plain, Size::Compact),
            false,
            |s: &mut App, tx| super::export_opened(s, tx),
        )
    });
    let delete = match deleting::deletable(point) {
        Deletable::Offered => {
            // Pressed once, it waits for the preview that opens the box.
            let reading = super::previewing(s, point);
            Some(small(
                s,
                delete_key(pane),
                "button:delete",
                deleting::DELETE,
                (Weight::Plain, Size::Compact),
                reading,
                |s: &mut App, tx| super::delete_opened(s, tx),
            ))
        }
        // Said under the head instead ([`kept_note`]).
        Deletable::Blocked(_) | Deletable::Silent => None,
    };
    (export.is_some() || delete.is_some())
        .then(|| row().gap(S8).center_y().children(export).children(delete))
}

/// Why the opened restore point can't be deleted, on a line of its own
/// under the head. Only at the restore point's top.
pub(crate) fn kept_note(s: &InWindow, place: &Place) -> Option<El> {
    if !super::at_top(place) {
        return None;
    }
    let point = point_of(s, s.id(), place)?;
    let Deletable::Blocked(why) = deleting::deletable(point) else {
        return None;
    };
    let computers = super::super::computers(s);
    let removed = rules::removed_computer(&point.computer, computers.as_deref());
    let why = deleting::blocked(point, why, removed);
    Some(
        words(why, 12., 16., REGULAR, s.palette.ink_3)
            .test_id("delete-blocked")
            .w_full()
            .min_w(0.)
            .wrap(),
    )
}

/// What a computer that has a name is called, for the words about its last
/// restore point.
fn own_name(s: &App, computer: &str) -> Option<String> {
    let computers = super::super::computers(s);
    rules::own_name(computer, computers.as_deref()).map(str::to_owned)
}

/// The box that confirms deleting the restore point opened, once its
/// preview has answered.
pub(crate) fn delete_box(s: &InWindow, pane: u64) -> Option<El> {
    let (point, held) = shown_delete(s, s.id())?;
    let p = &s.palette;
    let title = deleting::one_title(point, s.shown_now(), s.zone());
    let frame = frame(
        format!("backup-{pane}-delete-box"),
        "delete-box",
        title.clone(),
        p,
    )
    .child(question(title, p));
    if let Some(failure) = &held.read_failure {
        return Some(
            frame
                .child(line(failure.clone(), true, p))
                .child(buttons().child(close_button(s, pane, "Close"))),
        );
    }
    let plan = held.plan.as_ref()?;
    if let Some(why) = deleting::one_kept(plan) {
        return Some(
            frame
                .child(line(why, false, p))
                .child(buttons().child(close_button(s, pane, "Close"))),
        );
    }
    let sending = held.sending();
    let confirm = format!("backup-{pane}-delete-confirm");
    let refused = held.write.as_ref();
    let refused = refused.and_then(|writing| refusal(s, s.id(), &confirm, writing));
    Some(
        frame
            .child(line(
                deleting::one_says(plan, own_name(s, &point.computer).as_deref()),
                false,
                p,
            ))
            .children(refused)
            .child(
                buttons()
                    .child(small(
                        s,
                        confirm,
                        "button:delete-confirm",
                        deleting::DELETE_ONE,
                        (Weight::Danger, Size::Form),
                        sending || held.reading,
                        |s: &mut App, tx| super::delete_pressed(s, tx),
                    ))
                    .child(close_button(s, pane, "Cancel"))
                    .children(check_note(held.write.as_ref(), p)),
            ),
    )
}

/// The box under `computer`'s heading that deletes its restore points
/// older than a span, or all of them: the spans, if it has any, then the
/// preview's words and buttons once it has answered. Built by the restore
/// point list for window `window`.
pub(crate) fn older_box(s: &App, window: WindowId, pane: u64, computer: &str) -> Option<El> {
    let (span, held) = shown_older(s, window, computer)?;
    let p = &s.palette;
    let (now, zone) = (s.shown_now(), s.zone());
    let name = own_name(s, computer);
    let spans = span.map(|span| {
        let picked = Span::ALL.iter().position(|each| *each == span);
        let owner = computer.to_owned();
        // The deletion on its way is of the span picked when it was sent.
        let off = super::deleting(s);
        let spans = choice_or_off(
            s,
            super::spans_key(pane),
            deleting::OLDER_HEAD,
            &Span::ALL.map(|span| Choice::text(span.words())),
            picked,
            off,
            move |s: &mut App, at, tx| {
                if let Some(span) = Span::ALL.get(at) {
                    super::span_picked(s, &owner, *span, tx);
                }
            },
        );
        row().w_full().min_w(0.).child(spans)
    });
    let (id, title) = match span {
        Some(_) => ("older-box", deleting::OLDER_HEAD.to_owned()),
        None => ("all-box", deleting::all_title(name.as_deref())),
    };
    let mut frame = frame(
        format!("backup-{pane}-{id}-{computer}"),
        id,
        title.clone(),
        p,
    )
    .child(question(title, p))
    .children(spans);
    let Some(held) = held else {
        // Another window's deletion is held: this box reads its own again
        // once the person is back in this window.
        return Some(frame.child(buttons().child(close_button(s, pane, "Cancel"))));
    };
    if let Some(failure) = &held.read_failure {
        return Some(
            frame
                .child(line(failure.clone(), true, p))
                .child(buttons().child(close_button(s, pane, "Close"))),
        );
    }
    let Some(plan) = &held.plan else {
        // The preview is out: the spans show, and its words follow.
        return Some(frame.child(buttons().child(close_button(s, pane, "Cancel"))));
    };
    // `shown_older` holds only a deletion by date.
    let Selector::OlderThan(before) = held.deletion.selector else {
        return None;
    };
    let said = match span {
        Some(_) => deleting::older(plan, name.as_deref(), before, now, zone),
        None => deleting::all(plan, name.as_deref()),
    };
    for said in said.lines {
        frame = frame.child(line(said, false, p));
    }
    let confirm = format!("backup-{pane}-older-confirm");
    let refused = held.write.as_ref();
    frame = frame.children(refused.and_then(|writing| refusal(s, window, &confirm, writing)));
    let sending = held.sending();
    Some(
        frame.child(match said.button {
            Some(button) => buttons()
                .child(small(
                    s,
                    confirm,
                    "button:older-confirm",
                    &button,
                    (Weight::Danger, Size::Form),
                    sending || held.reading,
                    |s: &mut App, tx| super::delete_pressed(s, tx),
                ))
                .child(close_button(s, pane, "Cancel"))
                .children(check_note(held.write.as_ref(), p)),
            None => buttons().child(close_button(s, pane, "Close")),
        }),
    )
}

/// The quiet "Delete older…" at the end of `computer`'s heading.
pub(crate) fn older_action(s: &App, pane: u64, computer: &str) -> El {
    let owner = computer.to_owned();
    small(
        s,
        older_key(pane, computer),
        "button:older",
        deleting::OLDER,
        (Weight::Plain, Size::Compact),
        false,
        move |s: &mut App, tx| super::older_opened(s, &owner, tx),
    )
}

/// The quiet "Delete all…" at the end of a removed computer's heading, after
/// its "Delete older…".
pub(crate) fn all_action(s: &App, pane: u64, computer: &str) -> El {
    let owner = computer.to_owned();
    small(
        s,
        all_key(pane, computer),
        "button:all",
        deleting::ALL,
        (Weight::Plain, Size::Compact),
        false,
        move |s: &mut App, tx| super::all_opened(s, &owner, tx),
    )
}

/// The box that exports the restore point opened into a new folder.
pub(crate) fn export_box(s: &InWindow, pane: u64) -> Option<El> {
    let (point, dir, writing) = shown_export(s, s.id())?;
    let p = &s.palette;
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    let shown = rules::shown_path(dir, home.as_deref());
    let title = exports::title(point, s.shown_now(), s.zone());
    let sending = writing.is_some_and(|writing| writing.out);
    let blocked = sending || s.data.backup.changed_points.contains(&Place::of(point));
    let operation = super::wire::export_operation(
        &point.computer,
        point.generation,
        point.manifest_id.as_deref(),
        dir,
    );
    let picker_problem = match &super::own(s, s.id()).boxed {
        Some(super::Boxed::Export { picker_problem, .. }) => *picker_problem,
        _ => None,
    };
    let confirm = format!("backup-{pane}-export-confirm");
    let refused = match picker_problem {
        Some(problem) => Some(line(problem, true, p)),
        None => super::export_refused(s, s.id())
            .and_then(|writing| refusal(s, s.id(), &confirm, writing)),
    };
    Some(
        frame(
            format!("backup-{pane}-export-box"),
            "export-box",
            title.clone(),
            p,
        )
        .child(question(title, p))
        .child(line(exports::SAYS, false, p))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .center_y()
                .role("label")
                .label(format!("{} {shown}", exports::INTO))
                .help(dir.to_owned())
                .child(
                    words(exports::INTO, 12.5, 16., REGULAR, p.ink_3)
                        .w(40.)
                        .a11y_hidden(),
                )
                .child(
                    words(shown, 12.5, 16., REGULAR, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .a11y_hidden(),
                )
                .child(small(
                    s,
                    format!("backup-{pane}-export-change"),
                    "button:export-change",
                    "Change\u{2026}",
                    (Weight::Plain, Size::Compact),
                    blocked,
                    |s: &mut App, tx| super::export_change(s, tx),
                )),
        )
        .children(refused)
        .child(
            buttons()
                .child(small(
                    s,
                    confirm,
                    "button:export-confirm",
                    "Export",
                    (Weight::Plain, Size::Form),
                    blocked,
                    move |s: &mut App, tx| super::export_pressed(s, tx, &operation),
                ))
                .child(close_button(s, pane, "Cancel"))
                .children(check_note(writing, p)),
        ),
    )
}

/// The end of the Storage card: "Change the limit…", or the field in GB
/// with Save and Cancel and the rule under it, or why the limit typed was
/// refused.
pub(crate) fn limit_part(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let window = s.id();
    let Some((field, writing)) = shown_limit(s, window) else {
        return row().test_id("limit").child(small(
            s,
            change_key(pane),
            "button:limit-change",
            limits::CHANGE,
            (Weight::Plain, Size::Compact),
            false,
            move |s: &mut App, tx| super::limit_opened(s, pane, tx),
        ));
    };
    let sending = writing.is_some_and(|writing| writing.out);
    let save = format!("backup-{pane}-limit-save");
    let refused = writing.and_then(|writing| {
        cannot_ask::written(s, &save, writing, |said| {
            alfonso_desktop::ui::refusal_text(said, !s.windows.get(s.id()).looks_only(), |text| {
                words(text, 12., 16., REGULAR, p.danger)
            })
            .role("status")
            .w_full()
            .min_w(0.)
            .wrap()
        })
    });
    let input = text_input(field, scale::BODY)
        .key(field_key(pane))
        .test_id("limit-field")
        .label(format!("{} in {}", limits::LABEL, limits::UNIT))
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .shrink()
        .on_edit(move |s: &mut App| {
            own_mut(s, window)
                .limit
                .get_or_insert_with(Default::default)
        })
        .on_input_change(move |s: &mut App, _| {
            if let Some(field) = own_mut(s, window).limit.as_mut() {
                alfonso_desktop::ui::number_edit::group_digits(field);
            }
        })
        .on_focus_change(move |s: &mut App, focused, _| {
            if !focused {
                super::settle_limit(s, window);
            }
        })
        .on_submit(move |s: &mut App, tx| super::limit_saved(s, pane, tx))
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.key == Key::Escape {
                super::limit_closed(s, pane, tx);
                true
            } else {
                false
            }
        });
    let waiting = sending
        && writing
            .and_then(|writing| writing.about.parse::<u64>().ok())
            .is_some_and(|bytes| {
                let held = &s.data.backup;
                limits::lowers(
                    bytes,
                    held.usage
                        .as_ref()
                        .and_then(|usage| usage.limit_bytes)
                        .or(held
                            .overview
                            .as_ref()
                            .and_then(|overview| overview.limit_bytes)),
                )
            });
    col()
        .test_id("limit")
        .w_full()
        .min_w(0.)
        .gap(S8)
        .pt(S2)
        .child(
            row()
                .gap(S8)
                .center_y()
                .child(
                    words(limits::LABEL, 12.5, 16., REGULAR, p.ink_2)
                        .w(40.)
                        .a11y_hidden(),
                )
                .child(
                    row()
                        .w(90.)
                        .h(28.)
                        .px(S8)
                        .radius(6.)
                        .fill(p.sheet)
                        .border(1., p.picked_mark)
                        .border_layout()
                        .center_y()
                        .child(input),
                )
                .child(words(limits::UNIT, 12.5, 16., REGULAR, p.ink_2).a11y_hidden()),
        )
        .children(super::super::account_maximum(s).map(|maximum| {
            text(limits::account_ceiling(maximum))
                .font(scale::TEXT)
                .color(p.ink_3)
                .min_w(0.)
                .wrap()
        }))
        .child(match refused {
            Some(refused) => refused,
            None => words(
                if waiting {
                    rules::WAITING_FOR_CHECK
                } else {
                    limits::SAYS
                },
                12.,
                16.,
                REGULAR,
                p.ink_3,
            )
            .w_full()
            .min_w(0.)
            .wrap(),
        })
        .child(
            row()
                .gap(S8)
                .child(small(
                    s,
                    save,
                    "button:limit-save",
                    "Save",
                    (Weight::Plain, Size::Form),
                    sending,
                    move |s: &mut App, tx| super::limit_saved(s, pane, tx),
                ))
                .child(small(
                    s,
                    format!("backup-{pane}-limit-cancel"),
                    "button:limit-cancel",
                    "Cancel",
                    (Weight::Plain, Size::Form),
                    false,
                    move |s: &mut App, tx| super::limit_closed(s, pane, tx),
                )),
        )
}
