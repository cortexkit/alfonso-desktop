use super::*;

#[test]
fn the_unread_filter_keeps_the_all_list_until_an_older_page_answers() {
    let mut rt = prepared();
    rt.update(|s, _| {
        hold(
            s,
            vec![notice(3, s.model.now, false)],
            Vec::new(),
            Some("older"),
        );
        notice_count(s, 1);
    });
    rt.frame(0.);
    open(&mut rt);
    let original = row_key(3);
    let before = rect_of(&rt, &original).expect("the All list is answered");
    let opacity = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(LIST))
            .expect("the list stays mounted")
            .opacity
    };
    hit(&mut rt, rules::UNREAD);
    assert_eq!(rt.state.notice_calls.as_ref().unwrap().older, ["older"]);
    assert_eq!(rect_of(&rt, &original), Some(before));
    assert_eq!(opacity(&rt), 1.);
    rt.frame(0.13);
    settle(&mut rt, 3);
    assert_eq!(rect_of(&rt, &original), Some(before));
    assert_eq!(opacity(&rt), 0.55);

    hit(&mut rt, &original);
    assert!(sent(&rt).is_empty());
    assert!(!panel(&rt).open.contains(&3));

    rt.update(|s, _| {
        s.data.notices.more(
            1,
            Ok(Page {
                notices: vec![notice(1, s.model.now - 2, true)],
                ..Page::default()
            }),
        );
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &row_key(1)).is_some());
    assert!(rect_of(&rt, &original).is_none());
    assert_eq!(opacity(&rt), 1.);
}
