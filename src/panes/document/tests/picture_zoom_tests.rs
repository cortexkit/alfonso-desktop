use super::*;

fn picture_frame(rt: &Runtime<App>) -> Option<[f32; 4]> {
    let view = active(&rt.state, crate::state::FIRST)?;
    rect_of(rt, &picture::frame_key(view.serial))
}

fn wait_for_picture(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    // The picture decodes off the window's thread. In a full parallel test
    // run that work can wait behind other tests' for several seconds, so the
    // deadline only guards against a picture that never comes.
    let deadline = Instant::now() + std::time::Duration::from_secs(60);
    loop {
        rt.frame(0.);
        if ready(rt) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the expected picture did not appear"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn large_picture_window() -> Runtime<App> {
    let mut rt = window_of((1400., 1000.));
    rt.set_viewport((1400., 1000.), 2.);
    rt.update(|s, _| large_picture(s, 0));
    wait_for_picture(&mut rt, |rt| rect_of(rt, "reader-zoom-tools").is_some());
    rt
}

fn picture_rect(rt: &Runtime<App>) -> [f32; 4] {
    rect_of(rt, "reader-picture").expect("the picture is drawn")
}

fn press_at(rt: &mut Runtime<App>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.pointer_up(x, y);
    rt.frame(0.);
}

fn close_enough(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

#[track_caller]
fn assert_picture_fits(rt: &Runtime<App>) {
    let [x, y, w, h] = picture_rect(rt);
    let [left, top, width, height] = picture_frame(rt).unwrap();
    assert!(
        w <= width + 0.05 && h <= height + 0.05,
        "the whole image fits, got {w} × {h} in {width} × {height}"
    );
    assert!(
        close_enough(w, width) || close_enough(h, height),
        "the picture uses the available room"
    );
    assert!(
        close_enough(x + w / 2., left + width / 2.) && close_enough(y + h / 2., top + height / 2.),
        "fit is centred"
    );
}

#[test]
fn pressing_a_picture_at_scale_two_shows_one_point_per_two_pixels_without_moving_the_anchor() {
    let mut rt = large_picture_window();
    assert_picture_fits(&rt);
    let [x, y, w, h] = picture_rect(&rt);
    let (u, v) = (0.36, 0.59);
    let pressed = (x + w * u, y + h * v);
    press_at(&mut rt, pressed);
    let [x, y, w, h] = picture_rect(&rt);
    assert!(
        (w - 1408.).abs() < 0.05 && (h - 1008.).abs() < 0.05,
        "100% at scale 2 must be 1408 × 1008 points, got {w} × {h}"
    );
    assert!(
        close_enough(x + w * u, pressed.0) && close_enough(y + h * v, pressed.1),
        "the image point pressed must stay under the pointer"
    );
    assert!(labelled(&rt, "Image, 100%. Press to fit").is_some());
    press_at(&mut rt, pressed);
    assert_picture_fits(&rt);
}

#[test]
fn dragging_and_wheeling_can_reach_all_picture_corners_without_exposing_the_backdrop() {
    let mut rt = large_picture_window();
    let [x, y, w, h] = picture_frame(&rt).unwrap();
    let centre = (x + w / 2., y + h / 2.);
    press_at(&mut rt, centre);
    for drag in [true, false] {
        for right in [false, true] {
            for bottom in [false, true] {
                let dx = if right { -2000. } else { 2000. };
                let dy = if bottom { -2000. } else { 2000. };
                if drag {
                    let (x, y) = centre;
                    rt.pointer_move(x, y);
                    rt.pointer_down(x, y);
                    rt.frame(0.);
                    rt.pointer_move(x + dx, y + dy);
                    rt.frame(0.);
                    rt.pointer_up(x + dx, y + dy);
                } else {
                    // The wheel moves the picture only with the command
                    // key held; on its own it zooms.
                    let mut wheel = rune::WheelEvent::new(dx, dy).at(centre.0, centre.1);
                    wheel.mods.cmd = cfg!(target_os = "macos");
                    wheel.mods.ctrl = !cfg!(target_os = "macos");
                    rt.wheel_event(wheel);
                }
                rt.frame(0.);
                let [left, top, width, height] = picture_rect(&rt);
                let edge_x = if right { left + width } else { left };
                let edge_y = if bottom { top + height } else { top };
                let expected_x = if right { x + w } else { x };
                let expected_y = if bottom { y + h } else { y };
                assert!(
                    close_enough(edge_x, expected_x) && close_enough(edge_y, expected_y),
                    "the picture corner must stop at the frame corner (drag={drag}, right={right}, bottom={bottom}): got ({edge_x}, {edge_y}), expected ({expected_x}, {expected_y})"
                );
                assert!(
                    left <= x + 0.05
                        && top <= y + 0.05
                        && left + width >= x + w - 0.05
                        && top + height >= y + h - 0.05
                );
            }
        }
    }
}

#[test]
fn picture_wheel_pinch_tools_and_keys_share_the_same_zoom() {
    let mut rt = large_picture_window();
    let [x, y, w, h] = picture_frame(&rt).unwrap();
    let centre = (x + w / 2., y + h / 2.);
    // The wheel alone zooms, with no key held.
    let wheel = rune::WheelEvent::new(0., 20.).at(centre.0, centre.1);
    let fit = picture_rect(&rt)[2];
    rt.wheel_event(wheel);
    rt.frame(0.);
    let wheeled = picture_rect(&rt)[2];
    assert!(close_enough(wheeled, fit * 0.2_f32.exp()));
    rt.magnify_event(rune::MagnifyEvent::new(0.2).at(centre.0, centre.1));
    rt.frame(0.);
    let pinched = picture_rect(&rt)[2];
    assert!(close_enough(pinched, wheeled * 1.2));
    assert_eq!(labelled(&rt, "Zoom in"), rect_of(&rt, "reader-zoom-in"));
    hit(&mut rt, "reader-zoom-in");
    assert!(close_enough(picture_rect(&rt)[2], pinched * 1.2));
    hit(&mut rt, "reader-zoom-out");
    assert!(close_enough(picture_rect(&rt)[2], pinched));
    hit(&mut rt, "reader-fit");
    assert_picture_fits(&rt);
    rt.update(|_, tx| tx.focus("reader-picture", true));
    key(&mut rt, Key::Text("1".into()));
    assert!(close_enough(picture_rect(&rt)[2], 1408.));
    key(&mut rt, Key::Text("=".into()));
    assert!(close_enough(picture_rect(&rt)[2], 1408. * 1.2));
    key(&mut rt, Key::Text("-".into()));
    assert!(close_enough(picture_rect(&rt)[2], 1408.));
    key(&mut rt, Key::Text("0".into()));
    assert_picture_fits(&rt);

    rt.set_viewport((900., 700.), 2.);
    wait_for_picture(&mut rt, |rt| {
        picture_frame(rt).is_some_and(|frame| {
            frame[2] < w
                && close_enough(picture_rect(rt)[2], frame[2].min(frame[3] * 2816. / 2016.))
        })
    });
    assert_picture_fits(&rt);
    let [tx, ty, tw, th] = rect_of(&rt, "reader-zoom-tools").unwrap();
    let [x, y, width, height] = picture_frame(&rt).unwrap();
    assert!(
        tx >= x && ty >= y && tx + tw <= x + width && ty + th <= y + height,
        "zoom controls stay inside the picture rather than covering the reader header"
    );
    let header = rect_of(&rt, crate::dialog::HEAD).unwrap();
    assert!(ty > header[1] + header[3]);
}

#[test]
fn ask_picture_arrows_pan_while_large_and_step_to_a_fitted_attachment_when_small() {
    let mut rt = window_of((1400., 1000.));
    rt.set_viewport((1400., 1000.), 2.);
    rt.update(|s, _| {
        attached(s, Some(2));
        for at in [2, 3] {
            s.documents.samples.insert(
                format!("art_{at:08x}"),
                Reply::Stored(None, content("image/jpeg", large_image().to_vec())),
            );
        }
    });
    wait_for_picture(&mut rt, |rt| rect_of(rt, "reader-zoom-tools").is_some());
    let [x, y, w, h] = picture_frame(&rt).unwrap();
    press_at(&mut rt, (x + w / 2., y + h / 2.));
    let before = picture_rect(&rt);
    key(&mut rt, Key::Right);
    assert!(
        picture_rect(&rt)[0] < before[0],
        "Right pans the zoomed image"
    );
    assert!(top_of(&rt, "3 of 7").is_some());
    hit(&mut rt, "next-file");
    wait_for_picture(&mut rt, |rt| {
        top_of(rt, "4 of 7").is_some() && rect_of(rt, "reader-zoom-tools").is_some()
    });
    assert_picture_fits(&rt);
    rt.update(|_, tx| tx.focus("reader-picture", true));
    key(&mut rt, Key::Left);
    wait_for_picture(&mut rt, |rt| {
        top_of(rt, "3 of 7").is_some() && rect_of(rt, "reader-zoom-tools").is_some()
    });
    assert_picture_fits(&rt);
}
