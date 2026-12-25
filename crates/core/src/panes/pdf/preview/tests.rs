use super::*;

const SCALE: f32 = 1.;

/// Eight 100-point pages in a 124 by 300 point pane: at fit each is 100
/// points wide, so pages 0 to 2 are in sight and page 3 is read ahead.
fn open() -> Preview {
    let mut preview = Preview::new();
    assert!(!preview.apply(Event::Measured(vec![PageSize::new(100., 100.); 8])));
    assert!(preview.view_mut().unwrap().resize(124., 300.));
    preview
}

/// The ask the preview plans now, sent, with what was asked for still on
/// its way when `pending` says so.
fn send(preview: &mut Preview, pending: &[Raster]) -> Option<Ask> {
    let step = preview.next(SCALE, pending);
    if let Some(ask) = &step.ask {
        preview.sent(ask.clone());
    }
    step.ask
}

fn pages(ask: &Option<Ask>) -> (Vec<usize>, Option<usize>) {
    match ask {
        Some(Ask::Pages { visible, ahead, .. }) => (
            visible.iter().map(|t| t.page).collect(),
            ahead.map(|t| t.page),
        ),
        other => panic!("not an ask for pages: {other:?}"),
    }
}

fn targets(ask: &Option<Ask>) -> Vec<Target> {
    match ask {
        Some(Ask::Pages { visible, ahead, .. }) => visible.iter().chain(ahead).copied().collect(),
        other => panic!("not an ask for pages: {other:?}"),
    }
}

fn pending(targets: &[Target]) -> Vec<Raster> {
    targets.iter().map(|t| Raster::from(*t)).collect()
}

fn rendered(target: Target) -> Event {
    Event::Rendered {
        page: target.page,
        width: target.width,
        height: target.height,
    }
}

#[test]
fn a_preview_asks_for_the_page_sizes_once_and_then_for_the_pages_in_sight() {
    let mut preview = Preview::new();
    assert_eq!(preview.status(), &Status::Opening);
    assert_eq!(send(&mut preview, &[]), Some(Ask::Measure));
    assert_eq!(
        send(&mut preview, &[]),
        None,
        "the sizes are asked for once"
    );
    preview.apply(Event::Measured(vec![PageSize::new(100., 100.); 8]));
    // Nothing is asked for before the pane has a size.
    assert_eq!(
        send(&mut preview, &[]),
        Some(Ask::Pages {
            count: 8,
            visible: Vec::new(),
            ahead: None
        })
    );
    preview.view_mut().unwrap().resize(124., 300.);
    let ask = send(&mut preview, &[]);
    assert_eq!(pages(&ask), (vec![0, 1, 2], Some(3)));
    assert_eq!(targets(&ask)[0].width, 100);
}

#[test]
fn sizes_that_cannot_be_laid_out_and_a_failed_measure_are_file_failures() {
    let mut preview = Preview::new();
    preview.apply(Event::Measured(vec![PageSize::new(f32::NAN, 100.)]));
    assert_eq!(preview.status(), &Status::FileFailed);
    assert_eq!(send(&mut preview, &[]), Some(Ask::Nothing));
    let mut preview = Preview::new();
    preview.apply(Event::Measured(Vec::new()));
    assert_eq!(preview.status(), &Status::FileFailed);
    let mut preview = Preview::new();
    preview.apply(Event::FileFailed);
    assert_eq!(preview.status(), &Status::FileFailed);
    // A late answer to a document that already failed changes nothing.
    preview.apply(Event::Measured(vec![PageSize::new(100., 100.)]));
    assert_eq!(preview.status(), &Status::FileFailed);
}

#[test]
fn a_failed_page_is_remembered_and_never_asked_for_again_while_the_others_stay() {
    let mut preview = open();
    let ask = send(&mut preview, &[]);
    let [first, second, ..] = targets(&ask)[..] else {
        panic!("pages asked for")
    };
    assert!(preview.apply(rendered(first)));
    preview.apply(Event::PageFailed(1));
    assert!(preview.shows_failure(1));
    assert!(!preview.shows_failure(0));
    assert_eq!(preview.view().map(View::count), Some(8), "the pages stay");
    // Zooming, resizing and scrolling never ask for page 1 again.
    let view = preview.view_mut().unwrap();
    view.zoom_in();
    view.resize(150., 320.);
    view.scroll_by(0., 10.);
    let ask = send(&mut preview, &pending(&[second]));
    assert!(!pages(&ask).0.contains(&1), "{ask:?}");
    assert!(preview.shows_failure(1));
}

#[test]
fn a_page_read_ahead_that_failed_shows_its_failure_only_once_it_is_in_sight() {
    let mut preview = open();
    let ask = send(&mut preview, &[]);
    assert_eq!(pages(&ask).1, Some(3));
    preview.apply(Event::PageFailed(3));
    assert!(!preview.shows_failure(3), "page 3 is not in sight yet");
    preview.view_mut().unwrap().scroll_by(0., 200.);
    assert!(preview.view().unwrap().in_sight().contains(&3));
    assert!(preview.shows_failure(3));
}

#[test]
fn a_picture_and_a_page_failure_land_the_same_in_either_order() {
    let finish = |picture_first: bool| {
        let mut preview = open();
        let ask = send(&mut preview, &[]);
        let first = targets(&ask)[0];
        let events = [rendered(first), Event::PageFailed(1)];
        let order: Vec<_> = if picture_first {
            events.into_iter().collect()
        } else {
            events.into_iter().rev().collect()
        };
        let kept: Vec<bool> = order.into_iter().map(|e| preview.apply(e)).collect();
        assert!(kept.contains(&true), "the picture is kept");
        (preview.shows_failure(1), preview.held.clone())
    };
    assert_eq!(finish(true), finish(false));
}

#[test]
fn a_missing_renderer_ends_the_preview_whether_it_comes_before_or_after_a_picture() {
    for picture_first in [true, false] {
        let mut preview = open();
        let ask = send(&mut preview, &[]);
        let first = targets(&ask)[0];
        if picture_first {
            assert!(preview.apply(rendered(first)));
            preview.apply(Event::Unavailable);
        } else {
            preview.apply(Event::Unavailable);
            assert!(!preview.apply(rendered(first)), "a late picture is dropped");
        }
        assert_eq!(preview.status(), &Status::Unavailable);
        assert!(preview.held.is_empty());
        assert_eq!(send(&mut preview, &[]), Some(Ask::Nothing));
        assert_eq!(send(&mut preview, &[]), None);
    }
}

#[test]
fn a_page_let_go_by_scrolling_is_not_a_failure_and_is_asked_for_again_on_return() {
    let mut preview = open();
    let ask = send(&mut preview, &[]);
    let asked = targets(&ask);
    // Scrolling far down cancels the first pages; nothing has failed.
    preview.view_mut().unwrap().scroll_by(0., 500.);
    let ask = send(&mut preview, &pending(&asked));
    assert!(!pages(&ask).0.contains(&0));
    assert!(!preview.shows_failure(0) && preview.failed.is_empty());
    preview.view_mut().unwrap().home();
    let ask = send(&mut preview, &[]);
    assert_eq!(pages(&ask).0, vec![0, 1, 2]);
}

#[test]
fn a_picture_of_a_page_no_longer_wanted_is_dropped() {
    let mut preview = open();
    let ask = send(&mut preview, &[]);
    let first = targets(&ask)[0];
    preview.view_mut().unwrap().scroll_by(0., 600.);
    assert!(!preview.apply(rendered(first)));
    assert!(preview.held.is_empty());
}

#[test]
fn each_ask_names_again_what_is_still_on_its_way_and_still_wanted() {
    let mut preview = open();
    let ask = send(&mut preview, &[]);
    let asked = targets(&ask);
    // Page 0 arrives; the others are still running. A small scroll keeps
    // them all wanted and brings no new page into sight.
    assert!(preview.apply(rendered(asked[0])));
    let still: Vec<Target> = asked[1..].to_vec();
    preview.view_mut().unwrap().scroll_by(0., 4.);
    let ask = send(&mut preview, &pending(&still));
    assert_eq!(targets(&ask), still, "the running requests are named again");
    // With nothing changed, nothing new is asked.
    assert_eq!(send(&mut preview, &pending(&still)), None);
}

#[test]
fn an_ask_that_was_refused_leaves_the_last_one_standing() {
    let mut preview = open();
    let first = preview.next(SCALE, &[]).ask;
    assert!(first.is_some());
    // Not sent: the next plan proposes it again.
    assert_eq!(preview.next(SCALE, &[]).ask, first);
}

#[test]
fn a_hidden_preview_asks_again_once_it_forgets_what_it_asked() {
    let mut preview = open();
    let ask = send(&mut preview, &[]);
    assert_eq!(send(&mut preview, &pending(&targets(&ask))), None);
    assert!(preview.apply(rendered(targets(&ask)[0])));
    preview.hide();
    assert_eq!(send(&mut preview, &[]), ask);
}

#[test]
fn the_words_name_open_in_only_where_the_reader_offers_it() {
    assert_eq!(label(false), "PDF preview.");
    assert_eq!(
        label(true),
        "PDF preview. Use Open in\u{2026} to read the text in another app."
    );
    assert_eq!(file_failed(false), "This PDF couldn\u{2019}t be shown.");
    assert_eq!(
        file_failed(true),
        "This PDF couldn\u{2019}t be shown. Try Open in\u{2026}"
    );
    let mut preview = open();
    let view = preview.view_mut().unwrap();
    view.next_page();
    view.zoom_in();
    assert_eq!(announcement(view), "Page 2 of 8, 125%");
}
