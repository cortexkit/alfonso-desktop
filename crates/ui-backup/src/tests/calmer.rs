use super::*;

fn opened(engram: &Engram) -> Runtime<App> {
    let mut rt = live(engram);
    rt.update(|s, tx| {
        super::super::open_point(s, tx.window_key(), "00000000000000000000000000000001", 1)
    });
    rt
}

fn contents(first: bool) -> Value {
    if first {
        json!({"result": {"nextCursor": "rest-of-point", "items": [
            {"entry": "occipital/one", "kind": "folder", "size": 1_000_000}
        ]}})
    } else {
        json!({"result": {"items": [
            {"entry": "occipital/two", "kind": "module_db", "size": 2_000_000},
            {"entry": "other-module/inner", "kind": "folder", "size": 1_000_000},
            {"entry": "engram/settings", "kind": "settings", "size": 96_000},
            {"entry": "repo/garden/My notes", "kind": "repo", "size": 212_000}
        ]}})
    }
}

fn press(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, _| gate_later(s, 1.));
    rt.frame(1.);
    let rect = boxed(rt, id).unwrap();
    click(rt, rect);
    settle(rt, 3);
}

fn tab_until(rt: &mut Runtime<App>, key: &str) {
    let mut through = Vec::new();
    for _ in 0..15 {
        let at = tab::press(rt, Key::Tab);
        if at == key {
            return;
        }
        through.push(at);
    }
    panic!("Tab should reach {key}; it reached {through:?}");
}

#[test]
fn backup_grouping_waits_for_every_page_and_then_opens_with_mouse_and_keyboard() {
    let engram = Engram::default();
    engram
        .entry_pages
        .lock()
        .unwrap()
        .push_back(Ok(contents(true).to_string().into_bytes()));
    // Hold the final page at its failure so the first page cannot briefly draw.
    engram
        .entry_pages
        .lock()
        .unwrap()
        .push_back(Err(refused("store_error")));
    let mut rt = opened(&engram);
    until(&mut rt, |rt| listing_again(rt).is_some());
    assert_eq!(boxed(&rt, "entry:0"), None);
    assert!(!shows(&rt, "Nothing here."));
    assert_eq!(engram.sent(Op::BackupBrowse)[1]["cursor"], "rest-of-point");
    engram
        .entry_pages
        .lock()
        .unwrap()
        .push_back(Ok(contents(false).to_string().into_bytes()));
    let again = listing_again(&rt).unwrap();
    click(&mut rt, again);
    until(&mut rt, |rt| boxed(rt, "entry:2").is_some());
    assert_eq!(boxed(&rt, "entry:3"), None);
    assert_shows(&rt, &["CortexKit’s data", "4 MB", "Settings", "My notes"]);
    assert!(!shows(&rt, "one"));
    // The row's two lines stand inside it, the next row doesn't cut them.
    let [_, top, _, height] = boxed(&rt, "entry:0").unwrap();
    let name = text_rect(&rt, "CortexKit’s data");
    let detail = text_rect(&rt, alfonso_core::panes::backup::contents::DETAIL);
    assert!(top <= name[1] && name[1] + name[3] <= detail[1]);
    assert!(
        detail[1] + detail[3] <= top + height,
        "{detail:?} in {top} + {height}"
    );
    press(&mut rt, "entry:0");
    until(&mut rt, |rt| shows(rt, "Chat Views"));
    assert_shows(&rt, &["other-module", "3 MB"]);
    assert_eq!(
        engram.sent(Op::BackupBrowse).len(),
        3,
        "opening the group is local"
    );
    press(&mut rt, "back");
    until(&mut rt, |rt| shows(rt, "Settings"));
    let pane = pane(&rt);
    tab::enter(&mut rt);
    tab_until(&mut rt, &format!("backup-{pane}-contents"));
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    until(&mut rt, |rt| shows(rt, "Chat Views"));
}

#[test]
fn backup_part_copy_reveals_on_hover_and_tab_and_reuses_only_the_lost_copys_key() {
    let engram = Engram::default();
    let mut data = contents(false);
    data["result"]["items"]
        .as_array_mut()
        .unwrap()
        .push(contents(true)["result"]["items"][0].clone());
    *engram.browse_replies.lock().unwrap() = Some((data, Value::Null));
    let mut rt = opened(&engram);
    until(&mut rt, |rt| boxed(rt, "entry:0").is_some());
    press(&mut rt, "entry:0");
    until(&mut rt, |rt| boxed(rt, "part:0").is_some());
    let pane = pane(&rt);
    let narrow = |rt: &Runtime<App>, at| boxed(rt, &format!("button:copy:{at}")).unwrap()[2] < 66.;
    rt.pointer_move(0., 0.);
    settle(&mut rt, 3);
    assert!(narrow(&rt, 0) && narrow(&rt, 1));
    let [x, y, w, h] = boxed(&rt, "part:0").unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    until(&mut rt, |rt| !narrow(rt, 0));
    assert!(narrow(&rt, 1));
    press(&mut rt, "button:copy:0");
    until(&mut rt, |rt| shows(rt, "Copy Chat Views to a folder"));
    let pick = |rt: &mut Runtime<App>, target: &str| {
        press(rt, "button:choose");
        rt.resolve_file_dialog(Some(target.into())).unwrap();
        until(rt, |rt| {
            rt.state
                .windows
                .first()
                .dialog
                .as_ref()
                .and_then(|dialog| dialog.as_area::<dialog::Opened>())
                .is_some_and(|opened| opened.restore.target == target)
        });
    };
    let lose = || {
        Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
            "reply lost",
        ))))
    };
    let answer_lost = |rt: &Runtime<App>| {
        rt.state
            .data
            .backup
            .start
            .as_ref()
            .is_some_and(|write| write.failure.is_some() && !write.out)
    };
    pick(&mut rt, "/home/example/first");
    take_authorized();
    engram.answer(lose());
    press(&mut rt, "button:restore");
    until(&mut rt, answer_lost);
    assert_eq!(take_authorized().len(), 1);
    let sent = engram.sent(Op::BackupRestoreStart);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["device"], "00000000000000000000000000000001");
    assert_eq!(sent[0]["generation"], 1);
    assert_eq!(sent[0]["manifestId"], "11111111111111111111111111111111");
    assert_eq!(sent[0]["targetRoot"], "/home/example/first");
    assert_eq!(sent[0]["paths"], json!(["occipital/one", "occipital/two"]));
    assert!(sent[0].get("entry").is_none());
    assert!(
        sent[0]["requestKey"]
            .as_str()
            .is_some_and(|key| !key.is_empty())
    );
    // Nothing repeats unless the person presses again.
    settle(&mut rt, 8);
    assert_eq!(engram.sent(Op::BackupRestoreStart), sent);
    engram.answer(lose());
    press(&mut rt, "button:restore");
    until(&mut rt, |rt| {
        answer_lost(rt) && engram.sent(Op::BackupRestoreStart).len() == 2
    });
    assert_eq!(engram.sent(Op::BackupRestoreStart)[1], sent[0]);
    pick(&mut rt, "/home/example/second");
    engram.answer(lose());
    press(&mut rt, "button:restore");
    until(&mut rt, |rt| {
        answer_lost(rt) && engram.sent(Op::BackupRestoreStart).len() == 3
    });
    let changed = &engram.sent(Op::BackupRestoreStart)[2];
    assert_eq!(changed["targetRoot"], "/home/example/second");
    assert_ne!(changed["requestKey"], sent[0]["requestKey"]);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    until(&mut rt, |rt| boxed(rt, "button:choose").is_none());
    assert_shows(&rt, &["It’s not known whether the copy began."]);
    rt.pointer_move(0., 0.);
    tab::enter(&mut rt);
    tab_until(&mut rt, &dialog::row_button(pane, 0));
    assert!(!narrow(&rt, 0) && narrow(&rt, 1));
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    until(&mut rt, |rt| shows(rt, "Copy Chat Views to a folder"));
}
