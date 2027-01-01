use super::*;

const WHITE: Color = Color::WHITE;
const BLACK: Color = Color::BLACK;

fn element(name: &str, parent: Option<usize>, rect: Rect) -> ElementInfo {
    ElementInfo {
        path: name.to_owned(),
        parent,
        rect,
        visible: rect,
        ..ElementInfo::stub(name)
    }
}

fn panel(name: &str, parent: Option<usize>, rect: Rect, fill: Color) -> ElementInfo {
    ElementInfo {
        effective_fill: Some(fill),
        ..element(name, parent, rect)
    }
}

fn words(name: &str, parent: usize, rect: Rect, size: [f32; 2]) -> ElementInfo {
    ElementInfo {
        text: Some(name.to_owned()),
        text_size: Some(size),
        ..element(name, Some(parent), rect)
    }
}

#[test]
fn ink_uses_line_boxes_through_wrappers_and_stops_at_nested_surfaces() {
    let elements = [
        panel("ground", None, [0., 0., 120., 100.], WHITE),
        panel("same ground", Some(0), [0., 0., 120., 100.], WHITE),
        panel("card", Some(1), [10., 8., 100., 84.], BLACK),
        element("layout only", Some(2), [10., 8., 100., 50.]),
        words("first line", 3, [20., 12., 80., 30.], [45., 16.]),
        panel("inner card", Some(2), [20., 48., 80., 36.], WHITE),
        words("inside", 5, [24., 51., 72., 28.], [44., 16.]),
    ];
    let survey = measure(&elements, (120., 100.));
    assert_eq!(survey.boxes.len(), 3, "matching fill is not a second box");
    assert_eq!(survey.boxes[1].room, [4., 10., 8., 10.]);
    assert_eq!(
        survey.boxes[1].against,
        [Some(4), Some(5), Some(5), Some(4)]
    );
    assert_eq!(survey.boxes[2].room, [3., 32., 17., 4.]);
    assert!(
        survey
            .findings
            .iter()
            .any(|f| f.element == 2 && f.rule == Rule::Cramped)
    );
}

#[test]
fn short_text_does_not_inherit_the_size_of_its_container() {
    let elements = [
        panel("ground", None, [0., 0., 120., 100.], WHITE),
        words("one line", 0, [10., 10., 100., 40.], [42., 15.]),
        panel("card", Some(0), [10., 27., 100., 55.], BLACK),
    ];
    let survey = measure(&elements, (120., 100.));
    let hits: Vec<_> = survey
        .findings
        .iter()
        .filter(|f| f.rule == Rule::Touching)
        .collect();
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].element, hits[0].other), (2, Some(1)));
    assert_eq!(hits[0].gap, Some(2.));
}

#[test]
fn clipped_edges_do_not_turn_scrolling_into_cramped_padding() {
    let mut elements = [
        panel("card", None, [20., -10., 80., 30.], WHITE),
        words("part of a line", 0, [30., -6., 60., 16.], [60., 16.]),
    ];
    elements[0].visible = [20., 0., 80., 20.];
    elements[1].visible = [30., 0., 60., 10.];
    let survey = measure(&elements, (120., 100.));
    assert_eq!(survey.boxes[0].room, [10., 10., 10., 10.]);
    assert!(survey.findings.is_empty());
}

#[test]
fn compare_first_lines_of_rows_in_the_same_list() {
    let mut elements = [
        panel("list", None, [0., 0., 120., 100.], WHITE),
        element("one line", Some(0), [0., 0., 120., 40.]),
        words("one", 1, [12., 12., 96., 16.], [35., 16.]),
        element("two lines", Some(0), [0., 40., 120., 60.]),
        words("two", 3, [12., 44., 96., 32.], [44., 32.]),
    ];
    elements[1].role = "listitem";
    elements[3].role = "listitem";
    let survey = measure(&elements, (120., 100.));
    let finding = survey
        .findings
        .iter()
        .find(|f| f.rule == Rule::RowAgainstRow)
        .unwrap();
    assert_eq!(
        (finding.element, finding.other, finding.room[0]),
        (3, Some(1), 4.)
    );
}
