//! An HTML file in the Artifacts reader: its page in the system's web view,
//! built from the files Prefrontal stores, unchangeable, for that artifact
//! (`page.bundle`, see `alfonso_core::wire::page`), or its source in the mono
//! face, coloured as code. A Page / Source switch in the reader's head turns
//! between them, as in the document dialog's head, and the reader opens on
//! Page. Where the window shows no page view (a window a script drives,
//! Wayland, a system the view is not measured on) the reader shows the
//! source alone, with no switch, under the reason when there is a
//! particular one (Wayland).

use alfonso_core::wire::artifacts::{Kind, Row};
use rune::{El, col};

use super::{END, Wants, drawn, head, reads_mark, say, scrolling, stored};
use crate::panes::document::{face_switch, native_page};
use crate::panes::{Drawn, GUTTER};
use crate::state::{App, InWindow, Which};
use crate::ui::scale::S10;

/// Reader pane `pane` showing `row`, an HTML file stored as `artifact`.
pub(super) fn pane(s: &InWindow, pane: u64, row: &Row, artifact: &str) -> Drawn {
    let reader = &s.window().panes.reader;
    let available = native_page::shows_page_view(s, s.id());
    let failed = cfg!(target_os = "linux")
        && available
        && native_page::reader_unavailable(s, pane, artifact);
    let viewable = available && !failed;
    let source = !viewable
        || reader
            .source_faces
            .get(&pane)
            .is_some_and(|a| a == artifact);
    let faces = viewable.then(|| switch(s, pane, artifact, source));
    let head = head(s, row, faces, None);
    if !source {
        reader.want(pane, Wants::default());
        let body = col()
            .key(format!("reader-{pane}-page"))
            .w_full()
            .grow(1.)
            .shrink()
            .min_w(0.)
            .min_h(0.)
            // Clear of the pane's rounded corners, which the system's view
            // would paint over.
            .pb(END)
            .child(col().w_full().min_w(0.).px(GUTTER).pb(S10).child(head))
            .child(native_page::reader_page(s, pane, artifact));
        return drawn(body);
    }
    // Under Source the page's view stays, hidden, so turning back to Page
    // shows it without sealing the page again.
    native_page::keep_reader(s, s.id(), pane, available.then_some((artifact, true)));
    let mut wants = Wants::default();
    let body = stored(s, pane, artifact, Kind::Page, &row.title, false, &mut wants);
    let reads = reads_mark(s.id(), pane, &wants, &[]);
    reader.want(pane, wants);
    let p = &s.palette;
    // With no switch drawn, nothing points at Source: only a reason the
    // page can't show here, when there is one.
    let reason = if failed {
        Some(native_page::UNAVAILABLE)
    } else {
        native_page::no_page_view_reason(s, s.id())
    };
    let column = col()
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .pb(END)
        .gap(S10)
        .child(head)
        .children(reason.map(|line| say(line, p)))
        .child(body)
        .children(reads);
    drawn(scrolling(s, pane, &row.id, column))
}

/// Forgets any page reader pane `pane` showed: it shows something else.
pub(super) fn keep_none(s: &App, which: impl Which, pane: u64) {
    native_page::keep_reader(s, which, pane, None);
}

/// The Page and Source switch of reader pane `pane` showing `artifact`.
fn switch(s: &InWindow, pane: u64, artifact: &str, source: bool) -> El {
    let window = s.id();
    let artifact = artifact.to_owned();
    let key = format!("reader-{pane}-face");
    face_switch(
        s,
        &key,
        alfonso_core::panes::document::PAGE,
        source,
        false,
        move |s, show, _| {
            let own = &s.windows.get(window).panes.reader;
            let shows = own.source_faces.get(&pane) == Some(&artifact);
            // Written only when it changes: a write builds the reader again.
            if shows != show {
                let faces = &mut s.windows.get_mut(window).panes.reader.source_faces;
                if show {
                    faces.insert(pane, artifact.clone());
                } else {
                    faces.remove(&pane);
                }
            }
        },
    )
}
