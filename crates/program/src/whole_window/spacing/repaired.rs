use alfonso_desktop::test_support::spacing::{measure, scene_light};
use rune::ElementInfo;

use super::SIZES;

#[test]
fn spacing_repaired_content_keeps_its_insets() {
    super::super::set_areas();
    type Selector = fn(&ElementInfo, &[ElementInfo]) -> bool;
    let cases: [(&str, Selector, f32, f32); 5] = [
        (
            "details-long",
            |e, _| e.key.as_deref() == Some("details-archive-alternative"),
            8.,
            10.,
        ),
        (
            "doctor-talk-answered",
            |e, _| e.path.contains("doctor-talk-content-2/") && e.border_color.is_some(),
            9.,
            11.,
        ),
        (
            "program-input-no-arguments",
            |e, _| e.path.contains("program-input-arguments-0/") && e.border_color.is_some(),
            9.,
            11.,
        ),
        (
            "conversation-middle",
            |e, elements| child_of_bubble(e, elements, "conversation-bubble"),
            8.,
            10.,
        ),
        (
            "call-aft-long",
            |e, _| e.key.as_deref() == Some("call-view-0"),
            8.,
            12.,
        ),
    ];
    for (name, accepts, vertical, horizontal) in cases {
        let (_, draw) = super::super::picture_scenes()
            .iter()
            .find(|(scene, _)| *scene == name)
            .unwrap_or_else(|| panic!("no scene {name}"));
        for size in SIZES {
            let rt = scene_light(*draw, size, 8);
            let elements = rt.elements();
            let measured = measure(&elements, size);
            let bx = measured
                .boxes
                .iter()
                .find(|bx| accepts(&elements[bx.element], &elements));
            let bx = bx.unwrap_or_else(|| panic!("{name} at {size:?} did not draw the content"));
            let [top, right, bottom, left] = bx.room;
            assert!(
                top.is_finite()
                    && top.min(bottom) >= vertical - 0.25
                    && right.is_finite()
                    && right.min(left) >= horizontal - 0.25,
                "{name} at {size:?}: top/right/bottom/left clearance = {:?}",
                bx.room,
            );
            if name == "conversation-middle" {
                wake_label_has_room(&elements, size);
            }
        }
    }
}

fn child_of_bubble(e: &ElementInfo, elements: &[ElementInfo], key: &str) -> bool {
    e.parent.and_then(|up| elements[up].key.as_deref()) == Some(key)
}

fn wake_label_has_room(elements: &[ElementInfo], size: (f32, f32)) {
    let label = elements
        .iter()
        .find(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.starts_with("Woke Clio at "))
        })
        .expect("the wake label is shown");
    let [_, height] = label.text_size.expect("the label has a line box");
    let bubble = elements
        .iter()
        .find(|e| child_of_bubble(e, elements, "conversation-ring"))
        .expect("the picked bubble is shown");
    let gap = bubble.rect[1] - (label.rect[1] + label.inset[1] + height);
    assert!(
        gap >= 3.75,
        "wake label at {size:?} is {gap:.2} points from its bubble"
    );
}
