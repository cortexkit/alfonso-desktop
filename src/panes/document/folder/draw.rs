use alfonso_core::{
    panes::{
        document::{self, notes::sending},
        folder::{self as rules, Columns},
    },
    wire::folders::Kind,
};
use rune::{Cursor, El, GrowthSpec, ScrollSpec, Tx, col, row};

use super::{DocumentView, Opened, active, back, copy_path, open_outside, pick};
use crate::state::{InWindow, Which};
use crate::ui::scale::{S6, S8, S10, S12};
use crate::{
    dialog::{self, Foot, Frame, Ground, Head, frame_text, head_tile},
    icons, menu,
    shown::Shown,
    state::App,
    ui::{MEDIUM, REGULAR, icon},
};

const MENU: &str = "folder-open-in";
const LIST: &str = "folder-list";
const ROW: f32 = 33.;

pub(in crate::panes::document) fn frame(
    s: &InWindow,
    view: &DocumentView,
    folder: &Opened,
    [wide, high]: [f32; 2],
) -> Frame {
    let window = s.id();
    // The poll reads the listing only while the folder shows. Until that
    // read starts, the frame carries the mark that asks at once for the
    // frame whose poll starts it, keyed by the folder read: another folder
    // opened here asks again.
    folder.visible.set(true);
    let reads = (folder.model.waiting() && folder.pending.is_none()).then(|| {
        use std::hash::{Hash, Hasher};
        let mut path = std::collections::hash_map::DefaultHasher::new();
        folder.model.path().hash(&mut path);
        let key = format!("folder-reads-{}-{:016x}", view.serial, path.finish());
        crate::ui::poll_mark(key, |_| {})
    });
    let p = &s.palette;
    let width = s.documents.layout.width_for(rules::WIDTH, wide);
    crate::panes::document::draw_width(s, width);
    let path = folder.model.path();
    let title = super::super::draw::as_it_is(rules::name(path));
    let shown_path = rules::shown_path(
        path,
        s.documents
            .home
            .as_deref()
            .and_then(std::path::Path::to_str),
    );
    let columns = folder.model.columns(width);
    let mut head = Head::new(s, title.clone()).key_title("folder-name");
    head.tile = Some(head_tile(&icons::FOLDER, p.sheet_3, p.ink_2));
    head.fill = Some(p.sheet);
    head.subtitle_content = Some(
        frame_text(
            rules::detail(
                &super::super::draw::as_it_is(&shown_path),
                folder.model.listing(),
            ),
            12.,
            16.,
            REGULAR,
            p.ink_3,
        )
        .key("folder-detail")
        .min_w(0.)
        .shrink()
        .truncate(),
    );
    head.commands.extend([
        super::super::draw::open_in_button(s, MENU.into(), true)
            .on_press(move |s: &mut App, _: &mut Tx| open_menu(s, window)),
        super::super::draw::copy_path_button(s, "folder-copy-path", folder.copied, true)
            .on_press(copy_path),
    ]);
    let mut foot = Foot::new(rules::hints(&folder.model, width));
    foot.fill = Some(p.sheet);
    for label in ["Up", "Back to list"] {
        foot.bind_hint(label, Some("←"), move |hint| {
            hint.role("button")
                .label(label)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    back(s, width, tx);
                })
        });
    }
    let preview_visible = columns != Columns::List && folder.model.picked().is_some();
    let page = view.page_source().is_some();
    let notes = preview_visible
        .then(|| super::super::draw::visible_notes(view, page))
        .flatten();
    let height = (rules::dialog_height(high)
        - head.height(width)
        - if notes.is_some() {
            45.
        } else {
            dialog::FOOT_HEIGHT
        })
    .max(0.);
    let mut notes_footer = None;
    let body = match columns {
        Columns::List => list(s, folder, width),
        Columns::File => preview(s, view, folder, width, height, &mut notes_footer),
        Columns::Both => {
            let aside = rules::LIST_WIDTH;
            row()
                .w_full()
                .h_full()
                .min_w(0.)
                .min_h(0.)
                .child(
                    list(s, folder, aside)
                        .border_sides([0., 1., 0., 0.], p.rule)
                        .border_layout(),
                )
                .child(if folder.model.picked().is_some() {
                    preview(s, view, folder, width - aside, height, &mut notes_footer)
                } else {
                    col()
                        .key("folder-preview-empty")
                        .grow(1.)
                        .h_full()
                        .min_w(0.)
                        .center()
                        .child(
                            frame_text(rules::PICK_FILE, 13., 18., REGULAR, p.ink_3)
                                .wrap_anywhere(),
                        )
                })
        }
    };
    if preview_visible && view.find_hints(view.field_focused()) == document::find::Hints::Field {
        foot.escape_action(document::find::CLOSE_LABEL);
    }
    if let Some(notes) = notes {
        if let Some(action) = notes.escape_action() {
            foot.escape_action(action);
        }
        if let Some(footer) = notes_footer {
            super::super::notes::frame_footer(s, &mut foot, notes, footer, width);
        }
    }
    Frame {
        width,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head,
        foot,
        body: col()
            .w_full()
            .h(height)
            .min_w(0.)
            .min_h(0.)
            .children(
                view.action_error
                    .as_ref()
                    .filter(|_| !preview_visible)
                    .map(|message| {
                        frame_text(message, 12., 16., REGULAR, p.ink_3)
                            .wrap_anywhere()
                            .padding(S12)
                    }),
            )
            .child(body)
            .children(reads),
    }
}

fn list(s: &InWindow, folder: &Opened, width: f32) -> El {
    let window = s.id();
    let p = &s.palette;
    let model = &folder.model;
    let mut names = model.breadcrumbs().peekable();
    let mut crumbs = row()
        .key("folder-breadcrumbs")
        .w_full()
        .min_w(0.)
        .shrink()
        .px(13.)
        .h(36.)
        .center_y()
        .gap(S6);
    while let Some(name) = names.next() {
        let current = names.peek().is_none();
        crumbs = crumbs.child(
            frame_text(
                name,
                12.,
                16.,
                if current { MEDIUM } else { REGULAR },
                if current { p.ink } else { p.ink_3 },
            )
            .min_w(0.)
            .shrink()
            .truncate(),
        );
        if !current {
            crumbs = crumbs.child(icon(&icons::CHEVRON_RIGHT, 10., p.ink_4).a11y_hidden());
        }
    }
    let mut side = col().w(width).h_full().min_w(0.).min_h(0.).child(crumbs);
    if let Some(notice) = model.notice() {
        side = side.child(
            frame_text(notice, 12., 16., REGULAR, p.ink_3)
                .key("folder-notice")
                .px(13.)
                .min_w(0.)
                .wrap_anywhere(),
        );
    }
    let Some(listing) = model.listing() else {
        return side;
    };
    if let Some(truncated) = rules::truncated(listing) {
        side = side.child(
            frame_text(truncated, 12., 16., REGULAR, p.ink_3)
                .key("folder-truncated")
                .px(13.)
                .pb(S8)
                .min_w(0.)
                .wrap_anywhere(),
        );
    }
    side.child(
        col()
            .key(LIST)
            .role("list")
            .label(rules::LIST_LABEL)
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .child(
                col()
                    .w_full()
                    .px(S6)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        listing.entries.len(),
                        ROW,
                        |_: &App, at| slot(at).into(),
                        // Rune builds the rows in sight later, handing each the app.
                        move |s: &App, at| entry(&InWindow::new(s, window), at),
                    )
                    .virtual_rows_version(Shown::version(&s.windows.get(window).dialog))
                    .virtual_overscan(0.25, 0.25),
            ),
    )
}

fn slot(at: usize) -> String {
    format!("folder-slot-{at}")
}

pub(super) fn reveal(at: usize, tx: &mut Tx) {
    tx.scroll_into_view_in(LIST, slot(at));
}

fn entry(s: &InWindow, at: usize) -> El {
    let window = s.id();
    let Some(folder) = active(s, window).and_then(|view| view.folder.as_ref()) else {
        return row();
    };
    let Some(entry) = folder
        .model
        .listing()
        .and_then(|listing| listing.entries.get(at))
    else {
        return row();
    };
    let p = &s.palette;
    let directory = entry.kind == Kind::Folder;
    let picked = folder.model.cursor() == Some(at);
    let size = rules::entry_size(entry);
    let name = super::super::draw::as_it_is(&entry.name);
    let label = if directory {
        format!("{name}, folder")
    } else if let Some(size) = &size {
        format!("{name}, {size}")
    } else {
        name.clone()
    };
    let mut line = row()
        .key(format!("folder-row-{at}"))
        .role("button")
        .label(label)
        .h(ROW - 1.)
        .w_full()
        .min_w(0.)
        .shrink()
        .px(S10)
        .center_y()
        .gap(S10)
        .radius(6.)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .keyboard_focus_only()
        .hover(p.sheet_3)
        .on_press(move |s: &mut App, tx: &mut Tx| pick(s, at, tx))
        .child(
            icon(
                if directory {
                    &icons::FOLDER
                } else {
                    &icons::FILE_TEXT
                },
                16.,
                if directory { p.folder_ink() } else { p.ink_2 },
            )
            .a11y_hidden(),
        )
        .child(
            frame_text(name, 13., 18., REGULAR, p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(size.map(|size| frame_text(size, 12., 16., REGULAR, p.ink_3).nowrap()))
        .children(directory.then(|| icon(&icons::CHEVRON_RIGHT, 13., p.ink_4).a11y_hidden()));
    if picked {
        line = line.fill(p.sheet_3);
    }
    line
}

fn preview(
    s: &InWindow,
    view: &DocumentView,
    folder: &Opened,
    width: f32,
    height: f32,
    notes_footer: &mut Option<sending::Footer>,
) -> El {
    let p = &s.palette;
    let header = 41.;
    let page = view.page_source().is_some();
    let kind = (page || view.shape.is_some())
        .then(|| document::tile(view.shape.as_ref(), page, false, false));
    let detail = rules::file_detail(&folder.model, kind);
    let find = super::super::find::bar(s, view, false);
    let find_height = if find.is_some() { 38. } else { 0. };
    let content = super::super::draw::content(
        s,
        view,
        width,
        (height - header - find_height).max(0.),
        page,
        Some(notes_footer),
    );
    col()
        .key("folder-preview")
        .w(width)
        .h_full()
        .min_w(0.)
        .min_h(0.)
        .shrink()
        .child(
            row()
                .w_full()
                .h(header)
                .min_w(0.)
                .shrink()
                .px(18.)
                .center_y()
                .gap(9.)
                .border_sides([0., 0., 1., 0.], p.rule)
                .border_layout()
                .child(icon(&icons::FILE_TEXT, 16., p.ink_2).a11y_hidden())
                .child(
                    frame_text(
                        super::super::draw::as_it_is(&view.title),
                        13.,
                        18.,
                        MEDIUM,
                        p.ink,
                    )
                    .key("folder-picked-name")
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
                )
                .child(
                    frame_text(detail, 12., 16., REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(super::super::draw::faces(s, view, page, true))
                .child(
                    super::super::draw::open_in_button(
                        s,
                        super::super::draw::file_menu_key(view),
                        true,
                    )
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        super::outside::file(s, document::FileCommand::OpenIn, None, tx)
                    }),
                )
                .children(
                    super::super::draw::visible_notes(view, page)
                        .map(|_| super::super::draw::whole_comment(s, true)),
                ),
        )
        .children(find.map(|field| row().h(find_height).px(18.).center_y().child(field)))
        .child(super::super::draw::draw(
            s,
            view,
            width,
            (height - header - find_height).max(0.),
            content,
            true,
        ))
}

pub(super) fn open_menu(s: &mut App, which: impl Which) {
    *s.windows.get_mut(which).menu = Some(menu::Opened::new(
        MENU.into(),
        document::FileCommand::OpenIn.label(),
        vec![menu::Item::action(rules::OPEN_MANAGER, open_outside)],
    ));
}
