//! The review of removing a project together with a choice of its records,
//! drawn in the app's dialog frame from the model of the core editor
//! (`alfonso_core::panes::projects::removal::editor`). The editor decides
//! everything: what is offered, when Remove may be pressed and what each
//! reply did. This file draws its model and hands each press back to it
//! with the revision of the draw the press was made on, so a press drawn
//! before any change acts no more.
//!
//! [`Hosted`] is one opening of the review in one window. Its host passes
//! in the time and a [`Port`] for the requests the editor asks for: reads
//! go out through [`Port::read`] and the one write a press lets through
//! goes out through [`Port::write`]. Their answers come back through
//! [`Hosted::answer`] and [`Hosted::complete`]. Nothing here sends a request
//! or reads a clock.
//!
//! Once the registry confirmed the removal, the dialog shows its results
//! (`results`).

use alfonso_core::{
    panes::projects::removal::editor::{
        Answered, CHECKING_CHANGES, Choice, Completed, Computer, Confirm, Confirmation, Control,
        Draw, Editor, Footer, Opening, Read, Records, Row, Section, SendTicket, Shown, Ticket,
        Toggle, Write,
    },
    wire::projects::removal::{Registration, review::GroupId},
};
use rune::{Cursor, El, Tx, col, el, row, text};
use subc_client_rs::CallError;

use super::super::{Action, Pick};
use crate::{
    dialog::{
        self, BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Weight, foot_action,
        one_holder::Held,
    },
    state::{App, InWindow, WindowId},
    ui::scale::{BODY, HEADING, S2, S4, S6, S8, S12, S16, TEXT, TITLE},
    ui::tick::{MARK, tick_box},
};

/// The review's preferred width. A narrow window narrows it.
pub(super) const WIDTH: f32 = 580.;
/// How far in from a checkbox's edge the rule under a computer's chats
/// stands: through the middle of the checkboxes above it.
const RULE_INSET: f32 = MARK / 2.;

pub(crate) const CONFIRM: &str = "removal-review-confirm";
pub(crate) const RETRY: &str = "removal-review-retry";
pub(crate) const CLOSE: &str = "removal-review-close";
pub(crate) const LIST_ONLY: &str = "removal-review-list-only";
pub(crate) const TRY_REVIEW: &str = "removal-review-try-again";
pub(crate) const STOP_CLOSE: &str = "removal-review-stop-close";
pub(crate) const DETAILS: &str = "removal-review-details";
/// The count of checked groups beside the buttons.
pub(crate) const COUNT: &str = "removal-review-count";

const TITLE_WORDS: &str = "Remove project";
const ALSO_DELETE: &str = "Also delete";
const ONLY_CHECKED: &str =
    "Only checked items will be deleted, and only after removal. You can’t undo a deletion.";
const CHATS_CHANGE: &str = "If a chat changes before deletion, the chat and its records stay.";
const ASKS: &str = "This computer asks you to verify it\u{2019}s you.";
const SENDING: &str = "Waiting for you to verify it\u{2019}s you…";

/// Where the review's requests go: the host's connection, or a test's
/// recorder. Each is called once for each request, as the editor hands it
/// out.
pub(crate) trait Port {
    /// A read the review needs. Its answer goes to [`Hosted::answer`].
    fn read(&mut self, read: Read);
    /// The one write a press let through the input gate. Its answer goes to
    /// [`Hosted::complete`].
    fn write(&mut self, write: Write);
}

/// One opening of the review, held by the dialog in one window. Public as
/// the dialog list that holds it is; its module keeps it inside the app.
pub struct Hosted {
    editor: Editor,
    /// The project's registration. The dialog that holds it is the one
    /// dialog in any window that may review or remove that registration.
    pick: Pick,
    /// The Projects pane the review was opened from.
    pane: u64,
    /// Each computer with the project's folders, by machine id, and how
    /// many it has, from the registration's preview.
    folders: Vec<(String, u64)>,
    /// The latest time the host passed in. Every draw and press uses it.
    now_ms: u64,
    port: Box<dyn Port>,
    /// What ties the review to the daemon. None for one a test hosts.
    pub(super) live: Option<Box<super::live::Live>>,
}

impl Hosted {
    /// Whether records are ticked to go with the project, in a review that
    /// removed nothing yet.
    pub(crate) fn holds_changes(&self) -> bool {
        match self.editor.draw(self.now_ms).shown {
            Shown::Review { sections, .. } => sections
                .iter()
                .flat_map(|section| &section.rows)
                .any(|row| matches!(row, Row::Choice(choice) if choice.checked)),
            _ => false,
        }
    }
}

impl Hosted {
    /// Opens the review and hands its first reads to `port`.
    pub(crate) fn open(opening: Opening, pane: u64, now_ms: u64, port: Box<dyn Port>) -> Self {
        let pick = match &opening.plan.registration {
            Registration::Project { project, .. } => Pick::Project(project.project_id.clone()),
            Registration::Workspace { workspace, .. } => {
                Pick::Workspace(workspace.workspace_id.clone())
            }
        };
        let folders = opening
            .plan
            .computers
            .iter()
            .filter(|pc| pc.folders > 0)
            .map(|pc| (pc.machine_id.clone(), pc.folders))
            .collect();
        let mut hosted = Self {
            editor: Editor::open(opening),
            pick,
            pane,
            folders,
            now_ms,
            port,
            live: None,
        };
        hosted.tick(now_ms);
        hosted
    }

    pub(super) fn opening(&self) -> u64 {
        self.editor.opening()
    }

    /// Everything the dialog shows now, to tell whether it changed.
    pub(super) fn picture(&self) -> Draw {
        self.editor.draw(self.now_ms)
    }

    /// When a delayed review read or a visible result's status read falls due.
    pub(super) fn next_read_ms(&self) -> Option<u64> {
        self.editor.next_read_ms()
    }

    /// The removal is confirmed and some service still has a part to
    /// settle.
    pub(super) fn following(&self) -> bool {
        self.editor
            .progress()
            .is_some_and(|progress| !progress.settled())
    }

    pub(crate) fn held(&self) -> Held {
        Held::Registration(self.pick.clone())
    }

    /// Where the keyboard goes when the dialog closes: back to the project's
    /// More button, or to its pane once the project is gone from the list.
    pub(crate) fn return_focus(&self) -> String {
        match &self.pick {
            Pick::Project(id) if self.editor.progress().is_none() => Action::More(id.clone()).id(),
            _ => crate::holder::pane_key(self.pane),
        }
    }

    /// Whether the dialog stands centred down the window. The review and
    /// the results do. Every other frame (a stop, the wait while reading or
    /// sending, an unknown outcome) is one sentence over its buttons, so it
    /// stands a tenth of the window down as the app's other short dialogs
    /// do, its words right under the head instead of mid-window.
    pub(crate) fn centred(&self) -> bool {
        matches!(
            self.editor.draw(self.now_ms).shown,
            Shown::Review { .. } | Shown::Removed(_)
        )
    }

    /// The time is now `now_ms`; it never goes back. A review past its
    /// expiry stops, and status reads whose turn came go out.
    pub(crate) fn tick(&mut self, now_ms: u64) {
        self.now_ms = self.now_ms.max(now_ms);
        self.editor.tick(self.now_ms);
        self.send_reads();
    }

    /// Hands back the answer to one read, at `now_ms`.
    pub(crate) fn answer(
        &mut self,
        ticket: Ticket,
        result: Result<Vec<u8>, CallError>,
        now_ms: u64,
    ) -> Answered {
        self.now_ms = self.now_ms.max(now_ms);
        let answered = self.editor.answer(ticket, result, self.now_ms);
        self.send_reads();
        answered
    }

    /// Hands back the answer to the write. A confirmed removal starts its
    /// status reads at once.
    pub(crate) fn complete(
        &mut self,
        ticket: SendTicket,
        result: Result<Vec<u8>, CallError>,
        prompt: Option<alfonso_core::wire::settings::lifecycle::OperatorPrompt>,
    ) -> Completed {
        let completed = self.editor.complete_with_prompt(ticket, result, prompt);
        self.send_reads();
        completed
    }

    /// Tells the editor about anything else the host saw (a covering
    /// dialog, a new connection, the membership or the registry as last
    /// read), then hands out the reads that became due.
    pub(crate) fn update<R>(&mut self, change: impl FnOnce(&mut Editor) -> R) -> R {
        let changed = change(&mut self.editor);
        self.send_reads();
        changed
    }

    fn send_reads(&mut self) {
        for read in self.editor.reads() {
            self.port.read(read);
        }
    }

    /// The dialog as the editor's model stands now. The frame keeps the
    /// review inside `window`'s insets itself, so the size is not needed.
    pub(crate) fn draw(&self, s: &InWindow, _window: [f32; 2]) -> Frame {
        let draw = self.editor.draw(self.now_ms);
        match &draw.shown {
            Shown::Removed(results) => super::results::draw(s, results),
            Shown::Review {
                registration,
                computers,
                sections,
                footer,
                confirmation,
            } => self.review(
                s,
                &draw,
                Review {
                    registration,
                    computers,
                    sections,
                    footer,
                    confirmation,
                },
            ),
            Shown::Reading => stop(s, &draw, CHECKING_CHANGES, true, None),
            Shown::Stopped {
                text,
                offers_new_review: true,
                ..
            } => stopped_frame(s, &draw.title, text, draw.opening, Some(draw.revision)),
            Shown::Stopped {
                text,
                blocked_id: Some(id),
                ..
            } => {
                let words = blocker_words(s, id).unwrap_or_else(|| text.clone());
                let mut frame = stop(s, &draw, &words, false, None);
                if let Some(action) = details_button(s, id, draw.opening, Some(draw.revision)) {
                    frame.foot.actions.push(action);
                    frame.focus_surface = false;
                }
                frame
            }
            Shown::Refused { text, cannot_ask }
                if *cannot_ask && crate::ui::setup_offer::can_offer(s) =>
            {
                let mut frame = stop(s, &draw, text, false, None);
                let offer = crate::ui::setup_offer::unavailable(s, text);
                frame.body = stop_body(
                    s,
                    &draw.title,
                    crate::ui::setup_offer::element(
                        s,
                        "removal-review-setup-operator-prompt",
                        &offer,
                        |words| plain(words, BODY, s.palette.ink_2),
                    ),
                );
                frame
            }
            Shown::Stopped { text, .. } | Shown::Refused { text, .. } => {
                stop(s, &draw, text, false, None)
            }
            Shown::Sending => stop(s, &draw, SENDING, false, None),
            Shown::Unknown { text, retry } => stop(s, &draw, text, false, *retry),
        }
    }

    fn review(&self, s: &InWindow, draw: &Draw, review: Review<'_>) -> Frame {
        let p = &s.palette;
        let mut head = Head::new(s, TITLE_WORDS);
        head.subtitle = Some(draw.title.clone());
        let mut body = col().padding(S16).w_full().min_w(0.).gap(S12);
        for line in review.registration {
            body = body.child(plain(line, BODY, p.ink));
        }
        let folders: Vec<El> = self
            .folders
            .iter()
            .filter_map(|(id, count)| {
                // Every computer with folders is a member, so it has a label.
                let computer = review.computers.iter().find(|c| &c.id == id)?;
                let folders = super::super::draw::number(*count as usize, "folder", "folders");
                Some(plain(
                    &format!("{} · {folders}", computer.label),
                    TITLE,
                    p.ink,
                ))
            })
            .collect();
        if !folders.is_empty() {
            body = body.child(col().w_full().min_w(0.).gap(S6).children(folders));
        }
        body = body.child(plain(ASKS, TEXT, p.ink_2));
        if review
            .sections
            .iter()
            .any(|section| !section.rows.is_empty())
        {
            body = body.child(choices(s, draw, review.sections));
        }
        match review.confirmation {
            Confirmation::Counting => {}
            Confirmation::Checking(words) => body = body.child(plain(words, TEXT, p.ink_2)),
            // Keeps the line's place, so that nothing moves with each box.
            Confirmation::Ready { .. } => {
                body = body.child(
                    plain("\u{a0}", TEXT, p.ink_2)
                        .key("removal-review-ready")
                        .a11y_hidden(),
                );
            }
        }
        let mut foot = Foot::new([]);
        foot.hide_escape_hint();
        foot.cancel = true;
        foot.note = Some(review.footer.text.clone());
        foot.note_ink = Some(p.ink_2);
        foot.note_key = Some(COUNT);
        foot.actions
            .push(button(s, CLOSE, "Cancel", dialog::close_pressed));
        foot.actions.push(remove(s, draw, CONFIRM, review.footer));
        Frame {
            width: WIDTH,
            label: format!("{TITLE_WORDS}: {}", draw.title),
            ground: Ground::Flat(p.sheet),
            // The keyboard starts on the review itself, never on the red
            // button, so a Return meant for something else removes nothing.
            focus_surface: true,
            scroll: true,
            head,
            body,
            foot,
        }
    }
}

/// The parts of the editor's review model, borrowed from one draw.
struct Review<'a> {
    registration: &'a [String],
    computers: &'a [Computer],
    sections: &'a [Section],
    footer: &'a Footer,
    confirmation: &'a Confirmation,
}

/// The review open on top in `window`. Presses reach only this one.
fn top(s: &mut App, window: WindowId) -> Option<&mut Hosted> {
    match s.windows.get_mut(window).dialog.as_mut()? {
        Dialog::RemovalReview(hosted) => Some(&mut **hosted),
        _ => None,
    }
}

fn blocker<'a>(s: &'a App, id: &str) -> Option<(&'a str, bool)> {
    let agent = s.agent(id)?;
    let name = s
        .data
        .fleet
        .agents
        .get(id)
        .map(|agent| agent.display_name.as_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(agent.name.as_str());
    (!name.trim().is_empty()).then_some((
        name,
        agent
            .place
            .as_ref()
            .is_some_and(|place| place.is_archived()),
    ))
}

pub(super) fn blocker_words(s: &App, id: &str) -> Option<String> {
    let (name, archived) = blocker(s, id)?;
    Some(if archived {
        format!(
            "{name} is archived, but still belongs to this project. Bring {name} back to move it, or retire it. Nothing was removed."
        )
    } else {
        format!(
            "{name} still works on this project. Move or retire {name} before removing the project. Nothing was removed."
        )
    })
}

/// A navigation action for a Fonso whose details or archived card can open.
pub(super) fn details_button(
    s: &App,
    id: &str,
    opening: u64,
    revision: Option<u64>,
) -> Option<FootAction> {
    let (name, archived) = blocker(s, id)?;
    if !archived && !dialog::details::can_open(s, id) {
        return None;
    }
    let words = if archived {
        format!("Show {name} in Fleet")
    } else {
        format!("Open {name}’s details")
    };
    let id = id.to_owned();
    Some(foot_action(s, DETAILS, &words, Weight::Primary).bind(|button| {
        // The refusal arrives after the dialog already gave Close the keyboard.
        button.help(words).cursor(Cursor::Pointer).focusable(true).tab_index(BODY_TAB)
            .press_on_return().autofocus()
            .on_mount(|_: &mut App, tx: &mut Tx| crate::ui::focus_when_shown(tx, DETAILS))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if tx.key_repeat() || blocker(s, &id).is_none_or(|(_, now)| now != archived)
                    || (!archived && !dialog::details::can_open(s, &id)) {
                    return;
                }
                let window = s.windows.id_of(tx.window_key());
                let current = match s.windows.get(window).dialog.as_ref() {
                    Some(Dialog::RemoveRegistration(opened)) if opened.number == opening && revision.is_none() => {
                        matches!(&opened.stage,
                            super::Stage::Blocked { id: current, .. }
                            | super::Stage::ReviewStopped(alfonso_core::panes::projects::removal::editor::Stop::Blocked { id: Some(current), .. }) if current == &id)
                    }
                    Some(Dialog::RemovalReview(hosted)) => {
                        let draw = hosted.picture();
                        draw.opening == opening && Some(draw.revision) == revision
                            && matches!(draw.shown, Shown::Stopped { blocked_id: Some(current), .. } if current == id)
                    }
                    _ => false,
                };
                if current {
                    if archived {
                        dialog::close(s, tx);
                        crate::panes::fleet::archived::open_fonso(s, &id, tx);
                    } else {
                        dialog::details::open(s, &id, tx);
                    }
                }
            })
    }).for_review(opening, revision.unwrap_or(0), None, None, true))
}

pub(super) fn stopped_at(
    s: &App,
    window: WindowId,
    opening: u64,
    revision: u64,
) -> Option<(u64, &Pick, &super::live::Live)> {
    let Dialog::RemovalReview(hosted) = s.windows.get(window).dialog.as_ref()? else {
        return None;
    };
    let draw = hosted.picture();
    (draw.opening == opening
        && draw.revision == revision
        && matches!(
            draw.shown,
            Shown::Stopped {
                offers_new_review: true,
                ..
            }
        ))
    .then_some((hosted.pane, &hosted.pick, hosted.live.as_deref()?))
}

/// The review in `window`, on top or under a dialog covering it, for a
/// test that hosts it itself. Replies and the time reach it either way;
/// presses never reach a covered one.
#[cfg(test)]
pub(crate) fn in_window(s: &mut App, which: impl crate::state::Which) -> Option<&mut Hosted> {
    let state = s.windows.get_mut(which);
    state
        .dialog
        .iter_mut()
        .chain(state.covered_dialogs.iter_mut().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::RemovalReview(hosted) => Some(&mut **hosted),
            _ => None,
        })
}

/// A press on one checkbox, drawn at `revision` of `opening`. The editor
/// refuses it unless that draw is still the current one.
fn toggle(s: &mut App, opening: u64, revision: u64, control: Control, checked: bool, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    super::live::catch_up(s, window);
    let Some(hosted) = top(s, window) else {
        return;
    };
    let press = Toggle {
        opening,
        revision,
        control,
        checked,
    };
    let now_ms = hosted.now_ms;
    hosted.editor.toggle(press, now_ms);
    hosted.send_reads();
    super::live::hand_over(s, window);
    tx.instant();
}

/// A press on Remove, or on Try removal again, drawn for `press`. The
/// window's input gate is asked only for a press the editor would act on,
/// and only for exactly the operation the removal names; the write it lets
/// through goes to the port at once. While another change of the Projects
/// place waits for its answer, no removal is sent.
fn confirm(s: &mut App, press: Confirm, key: &'static str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    super::live::catch_up(s, window);
    if s.windows.get(window).menu.is_some()
        || s.panes.projects.prompted_write_pending()
        || top(s, window).is_none_or(|hosted| hosted.editor.opening() != press.opening)
    {
        return;
    }
    // The gate needs the whole app, so the review leaves its place for the
    // one call and comes straight back; nothing else runs meanwhile.
    let Some(Dialog::RemovalReview(mut hosted)) = (*s.windows.get_mut(window).dialog).take() else {
        return;
    };
    let now_ms = hosted.now_ms;
    let sent = hosted
        .editor
        .confirm(press, |operation| s.allows(key, operation, tx), now_ms);
    if let Ok(write) = sent {
        hosted.port.write(write);
    }
    hosted.send_reads();
    *s.windows.get_mut(window).dialog = Some(Dialog::RemovalReview(hosted));
    super::live::hand_over(s, window);
    tx.instant();
}

/// A plain button in the foot that takes an ordinary press.
pub(super) fn button(
    s: &App,
    key: &'static str,
    words: &str,
    act: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    foot_action(s, key, words, Weight::Plain).bind(|button| {
        button
            .cursor(Cursor::Pointer)
            .focusable(true)
            .tab_index(BODY_TAB)
            .press_on_return()
            .on_press(act)
    })
}

/// The red button, which may be pressed only once the registry's preview
/// of exactly the choices shown matched them. Its parent is keyed by the
/// draw's revision, so a press begun before any change lands nowhere.
fn remove(s: &App, draw: &Draw, key: &'static str, footer: &Footer) -> FootAction {
    red(s, draw, key, footer.button, footer.enabled)
}

fn red(s: &App, draw: &Draw, key: &'static str, words: &str, enabled: bool) -> FootAction {
    let press = Confirm {
        opening: draw.opening,
        revision: draw.revision,
    };
    let weight = if enabled {
        Weight::Danger
    } else {
        Weight::Preparing
    };
    foot_action(s, key, words, weight)
        .bind(|button| {
            if enabled {
                button
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .tab_index(BODY_TAB)
                    .press_on_return()
                    .on_press(move |s: &mut App, tx: &mut Tx| confirm(s, press, key, tx))
            } else {
                button
                    .disabled(true)
                    .focusable(false)
                    .cursor(Cursor::Default)
            }
        })
        .for_review(draw.opening, draw.revision, None, None, enabled)
}

/// Everything but the review itself: the project's name and one sentence,
/// with Close (Cancel while the services are still read) and, after an
/// unknown outcome that may be sent again, Try removal again.
fn stop(s: &InWindow, draw: &Draw, words: &str, reading: bool, retry: Option<&str>) -> Frame {
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    foot.cancel = reading;
    foot.actions.push(button(
        s,
        CLOSE,
        if reading { "Cancel" } else { "Close" },
        dialog::close_pressed,
    ));
    if let Some(retry) = retry {
        foot.actions.push(red(s, draw, RETRY, retry, true));
    }
    stop_frame(s, &draw.title, words, foot, true)
}

/// The rightmost button takes focus so Return or Escape can leave the
/// dialog without opening a different review.
pub(super) fn stopped_frame(
    s: &InWindow,
    title: &str,
    words: &str,
    opening: u64,
    revision: Option<u64>,
) -> Frame {
    use super::{Mode, start_over};

    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    for (key, label, mode) in [
        (LIST_ONLY, "Remove from the list only…", Mode::Registration),
        (TRY_REVIEW, "Try again", Mode::Records),
    ] {
        foot.actions.push(
            button(s, key, label, move |s, tx| {
                start_over(s, opening, revision, mode, tx);
            })
            .bind(|el| row().key(format!("{key}-{opening}-{revision:?}")).child(el)),
        );
    }
    foot.actions
        .push(button(s, STOP_CLOSE, "Close", dialog::close_pressed).bind(|el| el.autofocus()));
    stop_frame(s, title, words, foot, false)
}

fn stop_frame(s: &InWindow, title: &str, words: &str, foot: Foot, focus_surface: bool) -> Frame {
    let p = &s.palette;
    Frame {
        width: WIDTH,
        label: format!("{TITLE_WORDS}: {title}"),
        ground: Ground::Flat(p.sheet),
        focus_surface,
        scroll: true,
        head: Head::new(s, TITLE_WORDS),
        body: stop_body(
            s,
            title,
            crate::ui::refusal_text(words, !s.windows.get(s.id()).gate.looks_only(), |words| {
                plain(words, BODY, p.ink_2)
            }),
        ),
        foot,
    }
}

fn stop_body(s: &App, title: &str, notice: El) -> El {
    col()
        .padding(S16)
        .w_full()
        .min_w(0.)
        .gap(S12)
        .child(plain(title, HEADING, s.palette.ink).role("heading"))
        .child(notice)
}

/// What may also be deleted: the shared records first, then each computer
/// that has any, this computer first. A computer with nothing to delete has
/// no heading.
fn choices(s: &InWindow, draw: &Draw, sections: &[Section]) -> El {
    let p = &s.palette;
    let chats = sections.iter().flat_map(|s| &s.rows).any(|row| {
        matches!(
            row,
            Row::Choice(Choice {
                control: Control::Group {
                    group: GroupId::QuickSessions | GroupId::WorkerChats,
                    ..
                },
                ..
            })
        )
    });
    col()
        .key("removal-review-choices")
        .w_full()
        .min_w(0.)
        .gap(S12)
        .pt(S4)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(plain(ALSO_DELETE, HEADING, p.ink).role("heading"))
                .child(plain(ONLY_CHECKED, BODY, p.ink_2)),
        )
        .children(
            sections
                .iter()
                .enumerate()
                .filter(|(_, section)| !section.rows.is_empty())
                .map(|(at, section)| {
                    col()
                        .key(format!("removal-review-section-{at}"))
                        .w_full()
                        .min_w(0.)
                        .gap(S8)
                        .child(plain(&section.heading, TITLE, p.ink).role("heading"))
                        .children(
                            section
                                .rows
                                .iter()
                                .map(|row| draw_row(s, draw, at, &section.heading, row)),
                        )
                }),
        )
        .children(chats.then(|| plain(CHATS_CHANGE, TEXT, p.ink_2)))
}

fn draw_row(s: &InWindow, draw: &Draw, section: usize, heading: &str, shown: &Row) -> El {
    let p = &s.palette;
    match shown {
        Row::Choice(choice) => checkbox(s, draw, section, heading, choice),
        // In line with the checkboxes' words, so it reads as one of the
        // section's groups, though it has no checkbox.
        Row::Divergent(words) | Row::Warning(words) => indented(plain(words, TEXT, p.ink_2)),
        Row::Records(records) => {
            let content = match records {
                Records::Hint(words) | Records::Checking(words) => {
                    col().child(plain(words, TEXT, p.ink_2))
                }
                Records::Counted {
                    heading: chats,
                    choices,
                    notice,
                } => col()
                    .gap(S8)
                    .child(plain(chats, TITLE, p.ink))
                    .children(choices.iter().map(|choice| {
                        checkbox(s, draw, section, &format!("{heading}, {chats}"), choice)
                    }))
                    .children(notice.as_deref().map(|n| indented(plain(n, TEXT, p.ink_2)))),
            };
            // The chats' own records hang under the chats, behind a rule.
            row().w_full().min_w(0.).pl(RULE_INSET).child(
                content
                    .w_full()
                    .min_w(0.)
                    .shrink()
                    .pl(RULE_INSET + S8)
                    .py(S2)
                    .border_sides([0., 0., 0., 1.], p.rule)
                    .border_layout(),
            )
        }
    }
}

/// One checkbox, pressed by pointer, Space or Return. `place` names where
/// it stands, for a screen reader.
fn checkbox(s: &InWindow, draw: &Draw, section: usize, place: &str, choice: &Choice) -> El {
    let p = &s.palette;
    let name = match &choice.control {
        Control::Group { group, .. } => format!("{group:?}"),
        Control::Shared => "Shared".to_owned(),
        Control::Records { group, .. } => format!("Records{group:?}"),
    };
    let key = format!("removal-check-{section}-{name}");
    let (opening, revision) = (draw.opening, draw.revision);
    let (chosen, checked) = (choice.control.clone(), !choice.checked);
    let control = row()
        .key(key.clone())
        .role("checkbox")
        .label(format!("{place}: {}", choice.label))
        .checked(choice.checked)
        .focusable(true)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .shrink()
        .items_start()
        .gap(S8)
        .child(el().pt(1.).child(tick_box(p, choice.checked, true)))
        .child(
            text(choice.label.clone())
                .font(BODY)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
                .a11y_hidden(),
        );
    let control = crate::ui::pressable(control, move |s: &mut App, tx: &mut Tx| {
        toggle(s, opening, revision, chosen.clone(), checked, tx)
    });
    // Keyed by the draw's revision, as the red button is: a pointer pressed
    // before a change and released after it lands on no checkbox.
    row()
        .key(format!("removal-at-{opening}-{revision}-{key}"))
        .w_full()
        .min_w(0.)
        .child(control)
}

/// In line with a checkbox's words.
fn indented(words: El) -> El {
    row().w_full().min_w(0.).pl(MARK + S8).child(words)
}

/// Words that wrap anywhere, so a long name never runs out of the dialog.
pub(super) fn plain(words: &str, font: rune::TextStyle, ink: rune::Color) -> El {
    text(words.to_owned())
        .font(font)
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}
