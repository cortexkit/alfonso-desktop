//! The foot under a Settings module's pages, which holds its draft's count,
//! Discard and Review…, and routes the presses that discard the draft or
//! open its review. The review itself is a dialog
//! (`crate::dialog::settings_review`).

use alfonso_core::panes::settings::navigation::Anchor;
use alfonso_core::panes::settings::{
    self as settings_rules, Page, foot as foot_rules, review as rules, validation, words,
};
use alfonso_core::wire::settings::{DraftKey, DraftPart, Level, Schema};
use rune::{El, col, row};

use super::{fields, line};
use crate::dialog::settings_review;
use crate::palette::Palette;
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow, Which};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S2, S8, S12, SETTINGS_COLUMN_WIDTH, TEXT};
use crate::ui::{REGULAR, SEMIBOLD};

pub(super) const DISCARD: &str = "settings-discard";
/// The foot's Review…, where the keyboard goes back to once the review
/// closes over a draft that is still there.
pub(crate) const REVIEW: &str = "settings-review-edits";

/// Where `key`'s draft is saved, as the foot and its review name it: the
/// module's title, then its scope as window `which`'s scope button names
/// it, or, for the person's own settings for one project, as
/// [`draft_scope`] names them.
pub(crate) fn target(s: &App, which: impl Which, key: &DraftKey) -> String {
    let module = settings_rules::module_row(&s.data.settings, &key.module_id).map_or_else(
        || key.module_id.clone(),
        |row| settings_rules::module_title(row, &s.data.module_names),
    );
    match key.part {
        DraftPart::PersonalProject(_) => match super::pages::personal::scope_label(s, key) {
            Some(label) => words::draft_target(&module, &words::personal_scope(&label)),
            None => module,
        },
        _ => words::draft_target(&module, &super::scope_picker::label(s, which, &key.level)),
    }
}

/// The scope of `key`'s draft in words: as window `which`'s scope button
/// names its level, or, for the person's own settings for one project,
/// "your personal settings for" that project's workspace and name, never
/// Everywhere's name for the file they are saved in.
pub(crate) fn draft_scope(s: &App, which: impl Which, key: &DraftKey) -> String {
    match key.part {
        DraftPart::PersonalProject(_) => super::pages::personal::scope_label(s, key)
            .map(|label| words::personal_scope(&label))
            .unwrap_or_default(),
        _ => super::scope_picker::label(s, which, &key.level),
    }
}

/// A scope as window `which`'s scope button names it: Everywhere, a
/// workspace, or a project with its workspace, numbered where two under one
/// workspace share a name.
pub(crate) fn scope_name(s: &App, which: impl Which, level: &Level) -> String {
    super::scope_picker::label(s, which, level)
}

fn muted(words: &str, p: &Palette) -> El {
    line(words, 12., REGULAR, p.ink_3).min_w(0.).wrap_anywhere()
}

pub(super) fn danger(words: &str, p: &Palette) -> El {
    line(words, 12., REGULAR, p.danger)
        .label(words)
        .min_w(0.)
        .wrap_anywhere()
}

/// One of the foot's commands. `disabled` keeps its place and its words
/// while it can't act.
pub(super) fn button(
    key: &str,
    label: &str,
    weight: Weight,
    size: Size,
    disabled: bool,
    p: &Palette,
) -> El {
    fields::command(p, label, weight, size, !disabled).key(key.to_owned())
}

/// The review sheet already explains the wait. Its own window keeps the
/// form drawn as it was behind the sheet; other windows still show the lock.
pub(super) fn quiet_behind_apply(s: &App, window: impl Which, key: &DraftKey) -> bool {
    Driver::level_review(&s.data).locked(key) && settings_review::held(s, window, key)
}

/// The foot under a module's pages while its draft at the scope shown
/// holds anything. It says how many edits the draft holds and where it is
/// saved (the module and the scope, even while nothing but a setting to fix
/// is held), names the edits that pages other than this one hold, then
/// what to fix or why review waits, then Discard and Review…, which act on
/// the whole draft from any of its pages. On a scope with no changes while
/// another scope of the same module has some, it says so and offers to
/// show that scope.
pub(super) fn foot(s: &InWindow, pane: u64, key: &DraftKey) -> Option<El> {
    let state = &s.data.settings;
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    // The count and the mark to fix cover the whole draft, rows the Remote
    // Builds rule hides included; only links to those rows are left out.
    let shows = super::visibility(s);
    let Some(draft) = state.drafts.get(key).filter(|draft| {
        !draft.held().is_empty()
            || validation::fixes_visible(schema, draft, shows).count() > 0
            || draft.schema_notice().is_some()
    }) else {
        return elsewhere(s, pane, key, schema);
    };
    let p = &s.palette;
    let fixes = validation::fixes_visible(schema, draft, shows);
    let count = draft.held().len();
    let review = Driver::level_review(&s.data);
    let owner = Driver::owner(s, s.id());
    let reads = Driver::level_reads(&s.data);
    // A draft with a change in a hidden row can't be reviewed in part, so
    // Review… keeps its place and words but doesn't act.
    let strict = Driver::review_visibility(&s.data, key);
    let waiting = review.available_visible(state, reads, key, owner, strict);
    let quiet_apply = quiet_behind_apply(s, s.id(), key);
    let checking = shows.draft_edits_visible(state, key) && !strict.draft_edits_visible(state, key);
    let replaced = checking && Driver::remote_builds_draft_replaced(&s.data, key);
    let waiting_notice = match &waiting {
        Err(rules::Waiting::Applying(_)) if quiet_apply => None,
        // The page already offers Read again. There is no outstanding
        // read to wait for when the two answers did not make a pair.
        Err(rules::Waiting::Above) if reads.status(key).retry_reason().is_some() => None,
        Err(why) => why.notice(state, &s.data.module_names),
        Ok(()) => None,
    };
    let has_changes = count > 0 || fixes.count() > 0;
    let jump = fixes
        .first()
        .map(|fix| (fix.group.clone(), fix.issue.path.clone()));
    // A sent approval, or another window's review of this draft, keeps it
    // as it is here; a review of another draft leaves it free to discard.
    let locked = Driver::read_only(s, s.id()) || review.locked_for(key, owner);
    // After the saved settings changed under a review, Review… compares
    // them with the draft once they have been read again; it plans nothing.
    let compare = matches!(waiting, Err(rules::Waiting::Compare));
    let planning = matches!(waiting, Err(rules::Waiting::Planning));
    // This window's own review or comparison, which its dialog shows. Were
    // that dialog gone while the review stands (an approval refused for
    // saved settings that changed, after the person closed the dialog),
    // Review… shows it again rather than leave the draft stuck.
    let own = matches!(
        waiting,
        Err(rules::Waiting::Planning | rules::Waiting::Open | rules::Waiting::Comparing)
    );
    let reopen = own && !settings_review::held(s, s.id(), key);
    // A draft holding a change to routing's global pay-per-token fallback
    // that routing refuses now is never planned; the foot says why.
    let held_back = super::routing::plan_hold(s, key);
    let editable = !locked && held_back.is_none() && (waiting.is_ok() || compare || reopen);
    // Typing that withdrew the open review says so here, where the person
    // reviews again; so does a plan set aside because it didn't match the
    // edits, couldn't be checked or would change nothing.
    let withdrawn = review.notice(key) == Some(words::REVIEW_DRAFT_CHANGED);
    let module = settings_rules::module_row(state, &key.module_id).map_or_else(
        || key.module_id.clone(),
        |row| settings_rules::module_title(row, &s.data.module_names),
    );
    let target = target(s, s.id(), key);
    let summary = words::unsaved_at(count, &target);
    let counted = if count == 0 {
        0
    } else {
        words::unsaved(count).len()
    };
    let page = match super::shown_page(s, s.id()) {
        Page::Values(_, path) => Some(path.as_str()),
        _ => None,
    };
    let others = foot_rules::other_pages_visible(schema, draft, page, shows);
    let says: Option<El> = if let Some((group, path)) = jump {
        fixes.notice().map(|words| {
            // The link keeps its own width rather than the foot's.
            row().min_w(0.).child(fields::activate(
                fields::action(&words, p),
                "settings-fix-count",
                move |s, tx| focus_issue(s, pane, group.clone(), &path, tx),
            ))
        })
    } else if let Some(why) = held_back {
        Some(plain(why, p))
    } else if replaced {
        Some(plain(settings_rules::routing_page::words::STALE, p))
    } else if checking {
        Some(muted(settings_rules::MODULE_READING, p))
    } else if let Some(why) = waiting_notice.as_deref() {
        Some(if matches!(waiting, Err(rules::Waiting::RereadFailed)) {
            // The read that would show the settings saved now failed: the
            // person may read them again, and nothing else moves on.
            row()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(muted(why, p).shrink())
                .child(fields::read_again(
                    s,
                    key,
                    format!("settings-foot-read-again-{pane}"),
                    &module,
                ))
        } else {
            muted(why, p)
        })
    } else if withdrawn {
        Some(plain(words::REVIEW_WITHDRAWN, p))
    } else if let Some(why) = review.set_aside(key) {
        Some(plain(why, p))
    } else {
        draft.schema_notice().map(|why| muted(&why, p))
    };
    // Nothing can be applied any more, and Alfonso waits for these changes to
    // go before it opens again.
    let reopens = crate::module_health::recovery::restarted::stands(s) && has_changes;
    let summary = if reopens {
        alfonso_core::service_restart::DISCARD_FIRST.to_owned()
    } else {
        summary
    };
    let (counted, others, says) = if reopens {
        (0, None, None)
    } else {
        (counted, others, says)
    };
    let editable = editable && !reopens;
    let summary_ink = if reopens { p.ink } else { p.ink_3 };
    let lead = col()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S2)
        .child(
            line(&summary, 13., REGULAR, summary_ink)
                .spans(vec![
                    rune::Span::new(0, counted).weight(SEMIBOLD).color(p.ink),
                ])
                .key(SUMMARY)
                .label(&summary)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .children(others.map(|others| muted(&others, p).key(OTHER_PAGES)))
        .children(says);
    let discard = review.discard_press(state, key, owner)?;
    let request = key.clone();
    // On a project's page that also shows the person's own settings for
    // it, Review… acts only while the page's authority it was drawn under
    // holds: the same visit, project, proof and claim of the page.
    let page_press = super::pages::personal::press(s, s.id(), key);
    // The person's own settings for a project are reviewed only under the
    // page's authority.
    let unbound = matches!(key.part, DraftPart::PersonalProject(_)) && page_press.is_none();
    let editable = editable && !unbound;
    // Discard edits the draft only. Review also needs the live check it
    // showed, not another check that came after the press began.
    let account = super::drawn_account(s, &key.module_id);
    let proof = super::drawn_proof(s, &key.module_id);
    let pinned = super::affected(&key.module_id);
    Some(
        bar()
            .child(dot(p))
            .child(lead)
            .children(has_changes.then(|| {
                let control = fields::activate(
                    button(
                        DISCARD,
                        "Discard",
                        Weight::Plain,
                        Size::Form,
                        locked || !review.can_discard(key, owner),
                        p,
                    ),
                    DISCARD,
                    move |s: &mut App, tx| discard_drawn(s, pane, &discard, account, tx),
                );
                super::pinned_button(s, pinned, DISCARD, control)
            }))
            .children(has_changes.then(|| {
                // The review opens a separate dialog. Its plan must not
                // resize the Review button on the page behind it.
                if planning && !reopen {
                    let face = button(REVIEW, "Review…", Weight::Primary, Size::Form, false, p);
                    return super::pinned_review_button(
                        s,
                        pinned,
                        REVIEW,
                        crate::ui::action::dim_waiting(face),
                    );
                }
                let control = fields::activate(
                    button(REVIEW, "Review…", Weight::Primary, Size::Form, !editable, p),
                    REVIEW,
                    move |s, tx| {
                        // The press counts only while this window still
                        // shows the draft it was drawn for.
                        let window = tx.window_key();
                        if !s.windows.has(window)
                            || unbound
                            || !super::shows_draft(s, window, &request)
                            || super::pressed_proof(s, &request.module_id) != proof
                            || super::routing::plan_hold(s, &request).is_some()
                            || page_press.as_ref().is_some_and(|press| {
                                !super::pages::personal::review_holds(
                                    s,
                                    s.windows.id_of(window),
                                    press,
                                )
                            })
                        {
                            return;
                        }
                        let waiting = Driver::level_review(&s.data).available_visible(
                            &s.data.settings,
                            Driver::level_reads(&s.data),
                            &request,
                            Driver::owner(s, window),
                            Driver::review_visibility(&s.data, &request),
                        );
                        // A review or comparison this window has under way
                        // only opens again; anything else asks for a plan,
                        // or opens the comparison once the saved settings
                        // changed.
                        if !matches!(
                            waiting,
                            Err(rules::Waiting::Planning
                                | rules::Waiting::Open
                                | rules::Waiting::Comparing)
                        ) {
                            Driver::review_level(s, window, &request);
                        }
                        if let Some(settings_review::Shows::Review(_)) =
                            settings_review::open(s, window, pane, &request)
                        {
                            crate::ui::focus_when_shown(tx, settings_review::APPLY);
                        }
                    },
                );
                super::pinned_review_button(s, pinned, REVIEW, control)
            })),
    )
}

/// The key of the foot's first line: the count and where the draft is saved.
pub(super) const SUMMARY: &str = "settings-edits-summary";

/// The press of a foot's Discard drawn with the Remote Builds answer
/// `drawn`. A press from a different account discards nothing; otherwise
/// the existing owner and lock checks decide.
pub(super) fn discard_drawn(
    s: &mut App,
    pane: u64,
    discard: &settings_rules::review::Discard,
    drawn: Option<u64>,
    tx: &mut rune::Tx,
) {
    if super::drawn_account(s, &discard.key().module_id) != drawn {
        return;
    }
    if Driver::discard_pressed(s, tx.window_key(), discard) {
        s.panes.settings.editors = Default::default();
        crate::ui::focus(tx, crate::holder::pane_key(pane));
    }
}
/// The key of the foot's line naming the edits on other pages.
pub(super) const OTHER_PAGES: &str = "settings-edits-other-pages";

/// A line of the foot in the page's ink, for why the last review closed.
fn plain(words: &str, p: &Palette) -> El {
    super::toolbar::styled(words, TEXT, p.ink)
        .label(words)
        .min_w(0.)
        .wrap()
}

/// The foot of a scope with no changes while another scope of the same
/// module holds some: it names that scope as the scope button does, and
/// its Show switches the scope there. The person's own settings for a
/// project count as that project's scope. A draft of them that lost its
/// proof of the project for good is named here alone, on any page of its
/// module, and its one action is Discard ([`stranded`]).
fn elsewhere(s: &InWindow, pane: u64, key: &DraftKey, schema: &Schema) -> Option<El> {
    if let Some(stranded) = stranded(s, pane, key, schema) {
        return Some(stranded);
    }
    let state = &s.data.settings;
    let shows = super::visibility(s);
    let said_of = |draft: &settings_rules::editing::Draft, scope: &str| {
        let fixes = validation::fixes_visible(schema, draft, shows).count();
        // A draft that holds nothing yet, only settings to fix, has no
        // unsaved change to count.
        if draft.held().is_empty() {
            (fixes > 0).then(|| words::fix_in(fixes, scope))
        } else {
            Some(words::unsaved_in(draft.held().len(), scope))
        }
    };
    let same_part = state.drafts.iter().find_map(|(other, draft)| {
        (other.module_id == key.module_id && other.part == key.part && other.level != key.level)
            .then(|| super::scope_picker::label(s, s.id(), &other.level))
            .and_then(|scope| said_of(draft, &scope))
            .map(|said| (other.level.clone(), said))
    });
    let personal = || {
        state.drafts.iter().find_map(|(other, draft)| {
            let DraftPart::PersonalProject(id) = &other.part else {
                return None;
            };
            let level = Level::Project(id.clone());
            (other.module_id == key.module_id
                && !draft.personal_stranded()
                && !(key.part == DraftPart::Module && key.level == level))
                .then(|| draft_scope(s, s.id(), other))
                .filter(|scope| !scope.is_empty())
                .and_then(|scope| said_of(draft, &scope))
                .map(|said| (level, said))
        })
    };
    let (level, said) = same_part.or_else(personal)?;
    let p = &s.palette;
    Some(
        bar()
            .child(dot(p))
            .child(elsewhere_words(&said, p))
            .child(fields::activate(
                button(
                    SHOW_THERE,
                    words::SHOW_THERE,
                    Weight::Plain,
                    Size::Form,
                    false,
                    p,
                ),
                SHOW_THERE,
                move |s: &mut App, tx| super::select_level(s, pane, level.clone(), tx),
            )),
    )
}

pub(super) const SHOW_THERE: &str = "settings-show-there";

/// The words of a foot that names a draft of another scope.
fn elsewhere_words(words: &str, p: &Palette) -> El {
    line(words, 13., REGULAR, p.ink)
        .min_w(0.)
        .grow(1.)
        .shrink()
        .wrap()
}

/// The foot that names the drafts of the person's own settings for a project
/// that lost their proof of the project for good (the project went, moved
/// or was contradicted). For the first that still holds changes or settings
/// to fix it says how many, under the project's last proven name. A draft
/// left empty by a schema change that dropped all it held has a line of its
/// own that says so: until it is discarded, its project's settings can't be
/// changed. Discard is each draft's one action: none is ever reviewed or
/// applied, and none claims a page.
fn stranded(s: &InWindow, pane: u64, key: &DraftKey, schema: &Schema) -> Option<El> {
    let lost = || {
        s.data.settings.drafts.iter().filter(|(other, draft)| {
            other.module_id == key.module_id
                && matches!(other.part, DraftPart::PersonalProject(_))
                && draft.personal_stranded()
        })
    };
    let to_fix = |draft: &settings_rules::editing::Draft| {
        let fixes = validation::fixes(schema, draft);
        fixes.first().is_some().then_some(fixes.targets.len())
    };
    let holding = lost().find_map(|(other, draft)| {
        let scope = draft_scope(s, s.id(), other);
        let said = if draft.held().is_empty() {
            words::fix_in(to_fix(draft)?, &scope)
        } else {
            words::unsaved_in(draft.held().len(), &scope)
        };
        stranded_line(s, pane, other, &said, STRANDED, DISCARD_STRANDED)
    });
    let emptied = lost().filter_map(|(other, draft)| {
        if !draft.held().is_empty() || to_fix(draft).is_some() {
            return None;
        }
        let (line, discard) = emptied_keys(other);
        stranded_line(s, pane, other, &draft.schema_notice()?, &line, &discard)
    });
    let mut lines: Vec<El> = holding.into_iter().chain(emptied).collect();
    if lines.len() < 2 {
        return lines.pop();
    }
    Some(col().w_full().min_w(0.).gap(S8).children(lines))
}

/// One stranded draft in the foot: what `said` tells of it, and Discard for
/// that draft alone.
fn stranded_line(
    s: &InWindow,
    pane: u64,
    draft: &DraftKey,
    said: &str,
    key: &str,
    discard_key: &str,
) -> Option<El> {
    let review = Driver::level_review(&s.data);
    let owner = Driver::owner(s, s.id());
    let discard = review.discard_press(&s.data.settings, draft, owner)?;
    let locked = Driver::read_only(s, s.id()) || !review.can_discard(draft, owner);
    let p = &s.palette;
    Some(
        bar()
            .child(dot(p))
            .child(elsewhere_words(said, p).key(key.to_owned()).label(said))
            .child(fields::activate(
                button(discard_key, "Discard", Weight::Plain, Size::Form, locked, p),
                discard_key,
                move |s: &mut App, tx| {
                    if Driver::discard_pressed(s, tx.window_key(), &discard) {
                        s.panes.settings.editors = Default::default();
                        crate::ui::focus(tx, crate::holder::pane_key(pane));
                    }
                },
            )),
    )
}

/// The keys of an emptied stranded draft's words and of its Discard, which
/// tell it apart from another project's on the same foot.
pub(super) fn emptied_keys(draft: &DraftKey) -> (String, String) {
    let project = match &draft.part {
        DraftPart::PersonalProject(id) => id.as_str(),
        _ => "",
    };
    (
        format!("{STRANDED}-{project}"),
        format!("{DISCARD_STRANDED}-{project}"),
    )
}

/// The key of the foot's words for the stranded draft that still holds
/// something, and of its Discard.
pub(super) const STRANDED: &str = "settings-stranded-summary";
pub(super) const DISCARD_STRANDED: &str = "settings-discard-stranded";

/// The row of the foot's words and buttons; [`frame_foot`] holds it along the
/// bottom of the page.
pub(in crate::panes) fn bar() -> El {
    row().w_full().min_w(0.).gap(S8).center_y()
}

/// The foot along the bottom of the page. Its row starts and ends where the
/// cards over it do, `side` inside the page's column.
pub(super) fn frame_foot(content: El, side: f32, p: &Palette) -> El {
    frame_page_foot(content, side, SETTINGS_COLUMN_WIDTH, p)
        .key("settings-edits")
        .justify_center()
}

/// A changes bar outside the scrolling list, so even its last row stays reachable.
pub(in crate::panes) fn frame_page_foot(content: El, side: f32, width: f32, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .px(side)
        .py(S12)
        .fill(p.raised)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .child(content.max_w(width - 2. * side))
}

/// The small dot that marks changes not approved yet.
pub(crate) fn dot(p: &Palette) -> El {
    rune::el().size(8., 8.).radius(4.).fill(p.picked_mark)
}

fn focus_issue(s: &mut App, pane: u64, group: String, path: &str, tx: &mut rune::Tx) {
    let Some(key) = super::key_for(s, tx.window_key()) else {
        return;
    };
    // A link drawn before the Remote Builds rule hid its row reveals nothing.
    if !super::visibility(s).edit_allowed(&key.module_id, path) {
        return;
    }
    let settings = &s.data.settings;
    let json_open = settings
        .drafts
        .get(&key)
        .is_some_and(|draft| draft.json_text(path).is_some());
    let container = settings
        .schemas
        .get(&key.module_id)
        .and_then(|schema| schema.as_ref().ok())
        .and_then(|schema| {
            alfonso_core::panes::settings::editing::allowed_field(schema, &key.level, path)
        })
        .filter(|field| {
            matches!(
                alfonso_core::panes::settings::forms::form(
                    field,
                    alfonso_core::panes::settings::forms::Position::Row
                ),
                alfonso_core::panes::settings::forms::Form::Object
                    | alfonso_core::panes::settings::forms::Form::Switches
            )
        });
    let entry = container.is_some_and(|field| field.pointer.is_empty());
    let row = fields::row_key(pane, path);
    let focus = if json_open {
        format!("settings-json-{pane}-{path}")
    } else if container.is_some() && !entry {
        row.clone()
    } else {
        fields::control_key(pane, path)
    };
    // An issue inside a setting whose values have their own page shows on
    // that page, the deepest one along its path; any other shows on the
    // module's page.
    let owner = settings
        .schemas
        .get(&key.module_id)
        .and_then(|schema| schema.as_ref().ok())
        .and_then(|schema| alfonso_core::panes::settings::rows::owner_page(schema, path))
        .map(str::to_owned);
    let _ = group;
    let page = match owner {
        Some(owner) => Page::Values(key.module_id.clone(), owner),
        None => Page::Module(key.module_id.clone()),
    };
    // The draft's settings are on the tab the window is at already.
    let tab = super::views(s, tx.window_key()).routing.tab;
    super::go_on(s, pane, page, tab, tx);
    for fold in s.panes.settings.feature_folds.values_mut() {
        fold.reveal();
    }
    let own = &mut s.windows.get_mut(tx.window_key()).panes.settings;
    // An issue in a row deeper than the depth switch shows is revealed on
    // its page, as a search's match is; the switch stays where it is.
    own.reveal = Some(Anchor {
        module: key.module_id.clone(),
        path: path.to_owned(),
    });
    // An entry-level issue can be about a missing member. Open that entry
    // itself so the person can reach the member after focusing its header.
    for i in path
        .match_indices('/')
        .skip(1)
        .map(|(i, _)| i)
        .chain(entry.then_some(path.len()))
    {
        own.open_entries.insert((key.clone(), path[..i].into()));
    }
    tx.scroll_into_view_in(super::scroll(pane, "page"), row);
    crate::ui::focus_when_shown(tx, focus);
}
