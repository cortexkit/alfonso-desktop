use super::*;
use alfonso_core::{
    model::{Ask, AskKind},
    wire::{
        delivery,
        snapshot::Update,
        user_notices::{FirstPage, Page, SaidIn, Sender, Severity},
    },
};

#[derive(Default)]
struct Recording {
    shown: Vec<Post>,
    removed: Vec<String>,
}

impl Poster for Recording {
    fn post(&mut self, post: Post) -> bool {
        self.shown.push(post);
        true
    }
    fn remove(&mut self, key: &str) {
        self.removed.push(key.into());
    }
}

fn ask(model: &Model, id: &str, kind: AskKind, q: &str) -> Ask {
    let mut ask = model.asks[0].clone();
    ask.id = id.into();
    ask.agent = model.agents[0].id.clone();
    ask.kind = kind;
    ask.q = q.into();
    ask.thread.clear();
    ask
}

fn pending(ask: Ask) -> Pending {
    Pending {
        ask,
        hire_decision: None,
        asker_session: None,
        asker_agent: None,
        head_agent: None,
        settled: false,
        deliver: Some(Deliver::Desktop),
        revision: 1,
        reply_deliver: Vec::new(),
        revision_deliver: None,
        review_notice: None,
    }
}

fn notice(id: u64) -> Notice {
    Notice {
        id,
        sender: Sender {
            kind: "agent".into(),
            id: "scout".into(),
            name: "Scout".into(),
            subject: None,
        },
        title: "Build finished".into(),
        body: Some("Ready for review.".into()),
        key: None,
        severity: Severity::Urgent,
        requested_severity: Severity::Urgent,
        state: State::Unread,
        muted: false,
        rate_limited: "none".into(),
        created_ms: 0,
        updated_ms: 0,
        read_ms: None,
        resolved_ms: None,
        resolution: None,
        label: None,
        attachments: Vec::new(),
        message: None,
    }
}

fn items<'a>(
    model: &'a Model,
    asks: Vec<&'a Pending>,
    cards: Vec<&'a str>,
    notices: Vec<Notice>,
) -> Items<'a> {
    // No test here has a hint unless it brings its own.
    static NONE: std::sync::LazyLock<Hints> = std::sync::LazyLock::new(Hints::default);
    Items {
        asks: Some(asks),
        computers: Vec::new(),
        cards: Some(cards),
        notices: Some(notices),
        hints: &NONE,
        model,
        data: None,
    }
}

#[test]
fn notification_posts_each_desktop_item_once_with_shared_words_and_removes_settled_items() {
    let mut model = Model::sample(0);
    model.agents[0].name = "Scout".into();
    let ask = pending(ask(&model, "ask", AskKind::Ask, "Proceed?"));
    let card = super::tests::ask(&model, "card", AskKind::Approval, "Allow this change?");
    model.asks = vec![ask.ask.clone(), card];
    let mut policy = Policy::default();
    let mut poster = Recording::default();
    policy.lists(&items(&model, vec![], vec![], vec![]), 0., &mut poster);
    let now = items(
        &model,
        vec![&ask],
        vec!["card", "elsewhere"],
        vec![notice(1), notice(2)],
    );
    for _ in 0..2 {
        policy.lists(&now, 1., &mut poster);
        assert_eq!(
            policy.notifier.followed(Kind::Card).len(),
            if poster.shown.len() == 1 { 2 } else { 0 }
        );
        policy.decisions(
            Kind::Card,
            &[
                ("card".into(), Deliver::Desktop),
                ("elsewhere".into(), Deliver::Phone),
            ],
            &now,
            &mut poster,
        );
        policy.decisions(
            Kind::Notice,
            &[
                (delivery::notice_id(1), Deliver::Desktop),
                (delivery::notice_id(2), Deliver::Nowhere),
            ],
            &now,
            &mut poster,
        );
    }
    let actual = poster
        .shown
        .iter()
        .map(|p| (p.key.as_str(), p.title.as_str(), p.body.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        [
            ("ask:ask", "Scout asks", "Proceed?"),
            ("card:card", "Scout asks for approval", "Allow this change?"),
            ("notice:1", "Scout · Build finished", "Ready for review."),
        ]
    );
    let mut read = notice(1);
    read.state = State::Read;
    policy.lists(&items(&model, vec![], vec![], vec![read]), 2., &mut poster);
    poster.removed.sort();
    assert_eq!(poster.removed, ["ask:ask", "card:card", "notice:1"]);
}

#[test]
fn notification_learns_the_startup_backlog_without_posting_it() {
    let mut policy = Policy::default();
    let mut poster = Recording::default();
    let mut model = Model::sample(0);
    let old = pending(ask(
        &model,
        "waiting-before",
        AskKind::Ask,
        "An old question?",
    ));
    let new = pending(ask(
        &model,
        "arrives-after",
        AskKind::Ask,
        "A new question?",
    ));
    model.asks = [&old, &new].map(|p| p.ask.clone()).to_vec();
    policy.lists(
        &items(&model, vec![&old], vec!["old-card"], vec![notice(1)]),
        0.,
        &mut poster,
    );
    assert!(poster.shown.is_empty());
    assert!(policy.notifier.followed(Kind::Card).is_empty());
    assert!(policy.notifier.followed(Kind::Notice).is_empty());
    policy.lists(
        &items(&model, vec![&old, &new], vec!["old-card"], vec![notice(1)]),
        1.,
        &mut poster,
    );
    assert_eq!(poster.shown.len(), 1);
    assert_eq!(poster.shown[0].key, "ask:arrives-after");
}

/// A Fonso needs a permission on this Mac: one notification, with the hint's
/// words, unless a window of the app is in front or the system has the app's
/// notifications off. It goes when the hint does.
#[test]
fn a_permission_a_fonso_needs_is_posted_only_while_no_window_is_in_front() {
    use alfonso_core::panes::settings::computer_permissions::{Feature, test_support::requests};
    let model = Model::sample(0);
    let wanted = |id| requests(&[(id, "computer-use", &["accessibility", "screen-recording"])]);
    for (in_front, off, posts) in [(false, false, 1), (true, false, 0), (false, true, 0)] {
        let mut hints = Hints::default();
        let mut policy = Policy {
            off,
            ..Policy::default()
        };
        let mut poster = Recording::default();
        let mut tell = |hints: &Hints| {
            let items = Items {
                hints,
                ..items(&model, vec![], vec![], vec![])
            };
            policy.permissions(&items, in_front, &mut poster);
        };
        hints.take(Some(&requests(&[])));
        tell(&hints);
        hints.take(Some(&wanted("r1")));
        tell(&hints);
        tell(&hints);
        hints.close(Feature::ComputerUse);
        tell(&hints);
        let shown: Vec<_> = poster
            .shown
            .iter()
            .map(|post| (post.key.as_str(), post.title.as_str(), post.body.as_str()))
            .collect();
        assert_eq!(
            shown,
            vec![
                (
                    "permission:computer-use",
                    "Computer Use needs 2 permissions on this Mac",
                    "Set it up in Settings, under Computer permissions.",
                );
                posts
            ]
        );
        assert!(poster.shown.iter().all(|post| post.picture.is_none()));
        assert_eq!(poster.removed.len(), posts);
    }
}

#[test]
fn notification_accepts_only_a_post_from_this_run() {
    let mut policy = Policy {
        run: "this-run".into(),
        ..Policy::default()
    };
    let item = Opens::Notice(4);
    policy.posted.insert(item.clone());
    let click = |run: &str, key| Click {
        key,
        run: run.into(),
        token: None,
    };
    assert_eq!(policy.clicked(click("prior-run", item.key())), None);
    assert_eq!(
        policy.clicked(click("this-run", Opens::Notice(5).key())),
        None
    );
    assert_eq!(
        policy.clicked(click("this-run", item.key())),
        Some((item.clone(), None))
    );
    assert_eq!(policy.clicked(click("this-run", item.key())), None);
}

#[test]
fn notification_reply_waits_for_the_shared_grace_and_stays_quiet_when_seen() {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../fixtures/ask-thread-deliver-v1/reply-desktop.json"
    ))
    .unwrap();
    let body = serde_json::to_vec(&serde_json::json!({"result": [sample["get"]]})).unwrap();
    let (mut rows, unreadable) = alfonso_core::wire::asks::pending(&body).unwrap();
    assert!(unreadable.is_empty());
    let with_reply = rows.pop().unwrap();
    let mut before = with_reply.clone();
    before.reply_deliver.clear();
    let mut model = Model::sample(0);
    model.asks = vec![with_reply.ask.clone()];
    let waiting = items(&model, vec![&with_reply], vec![], vec![]);
    for seen in [true, false] {
        let mut policy = Policy::default();
        let mut poster = Recording::default();
        policy.lists(
            &items(&model, vec![&before], vec![], vec![]),
            0.,
            &mut poster,
        );
        let due = policy.lists(&waiting, 1., &mut poster).unwrap();
        assert_eq!(due, 2.5);
        policy.due_replies(2.49, &waiting, |_, _| seen, &mut poster);
        assert!(poster.shown.is_empty());
        policy.due_replies(due, &waiting, |_, _| seen, &mut poster);
        assert_eq!(poster.shown.len(), usize::from(!seen));
    }
}

fn hold(s: &mut App, n: Notice) {
    s.data.notices.apply(Update::All {
        rows: vec![FirstPage(Page {
            notices: vec![n],
            mutes: Vec::new(),
            next_cursor: None,
        })],
        at: None,
    });
    s.notice_calls = Some(crate::source::NoticeCalls::default());
}

#[test]
fn notification_click_opens_a_notice_without_sending_anything() {
    use crate::screen_tests::{click, rect_of, settle};
    use rune::{AppSpec, Env};

    // Even when called during a real admitted press, opening a notification
    // must not use that press to mark the notice read or make another call.
    let spec = AppSpec::new(
        "Notice",
        (900., 620.),
        || {
            App::with_config(
                crate::state::Options {
                    sample: true,
                    ..Default::default()
                },
                None,
                false,
            )
        },
        |s, cx| {
            rune::col()
                .w_full()
                .h_full()
                .child(
                    rune::el()
                        .key("notification-test-press")
                        .size(30., 30.)
                        .on_press(|s: &mut App, tx: &mut rune::Tx| {
                            open::item(s, &Opens::Notice(4), tx)
                        }),
                )
                .child(crate::view(s, cx))
        },
    );
    let mut rt = rune::App::new(spec).headless_runtime((900., 620.), Env::new(false, 1.));
    rt.update(|s, _| hold(s, notice(4)));
    settle(&mut rt, 3);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s))
    });
    let press = rect_of(&rt, "notification-test-press").unwrap();
    click(&mut rt, press);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().notices_panel.is_open());
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.text.as_deref() == Some("Ready for review."))
    );
    let sent = rt.state.notice_calls.as_ref().unwrap();
    assert!(sent.actions.is_empty(), "click sent {:?}", sent.actions);
    assert!(sent.older.is_empty(), "click asked for an older page");
    assert_eq!(rt.state.data.notices.list()[0].state, State::Unread);
}

#[test]
fn notification_click_opens_an_ask_or_card_and_a_say_notices_chat() {
    let mut rt = crate::screen_tests::window();
    rt.update(|s, tx| {
        for kind in [AskKind::Ask, AskKind::Approval] {
            let ask = ask(&s.model, "chosen", kind, "Proceed?");
            s.model.asks = vec![ask];
            let opens = if kind == AskKind::Ask {
                Opens::Ask("chosen".into())
            } else {
                Opens::Card("chosen".into())
            };
            open::item(s, &opens, tx);
            assert!(matches!(
                *s.windows.get(tx.window_key()).dialog,
                Some(crate::dialog::Dialog::Ask(_))
            ));
            s.close_dialog(tx.window_key());
        }
        let mut say = notice(5);
        let agent = s.model.agents[1].id.clone();
        say.sender.id = agent.clone();
        say.message = Some(SaidIn {
            runner: "broca".into(),
            harness: "broca".into(),
            session: "session".into(),
            call_key: "say".into(),
            deliver: "desktop".into(),
        });
        hold(s, say);
        open::item(s, &Opens::Notice(5), tx);
        assert_eq!(*s.windows.get(tx.window_key()).focus, agent);
        assert!(!s.windows.get(tx.window_key()).notices_panel.is_open());
        assert!(s.notice_calls.as_ref().unwrap().actions.is_empty());
    });
}

/// The person may be writing in a dialog when a notification is clicked. The
/// click shows what it names beneath the dialog and closes nothing.
#[test]
fn notification_click_on_a_notice_leaves_an_open_dialog_open() {
    let mut rt = crate::screen_tests::window();
    rt.update(|s, tx| {
        let ask = ask(&s.model, "being-answered", AskKind::Ask, "Proceed?");
        s.model.asks = vec![ask];
        crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Press(tx),
            "being-answered",
        );
        assert!(matches!(
            *s.windows.get(tx.window_key()).dialog,
            Some(crate::dialog::Dialog::Ask(_))
        ));

        hold(s, notice(4));
        open::item(s, &Opens::Notice(4), tx);
        assert!(
            s.windows.get(tx.window_key()).notices_panel.is_open(),
            "the notices open beneath"
        );
        assert!(
            matches!(
                *s.windows.get(tx.window_key()).dialog,
                Some(crate::dialog::Dialog::Ask(_))
            ),
            "a notice's notification closed the dialog"
        );

        let mut say = notice(5);
        let agent = s.model.agents[1].id.clone();
        say.sender.id = agent.clone();
        say.message = Some(SaidIn {
            runner: "broca".into(),
            harness: "broca".into(),
            session: "session".into(),
            call_key: "say".into(),
            deliver: "desktop".into(),
        });
        hold(s, say);
        open::item(s, &Opens::Notice(5), tx);
        assert_eq!(
            *s.windows.get(tx.window_key()).focus,
            agent,
            "the chat shows beneath"
        );
        assert!(
            matches!(
                *s.windows.get(tx.window_key()).dialog,
                Some(crate::dialog::Dialog::Ask(_))
            ),
            "a say notice's notification closed the dialog"
        );
        assert!(s.notice_calls.as_ref().unwrap().actions.is_empty());
    });
}

#[test]
fn notification_bundles_declare_only_their_ids_and_no_link_scheme_document_type_or_service() {
    let script = include_str!("../../script/bundle.sh");
    assert_eq!(script.matches("<key>CFBundleIdentifier</key>").count(), 2);
    let identifiers: Vec<_> = script
        .lines()
        .filter(|line| line.contains("bundle_id") || line.contains("dev.cortexkit.alfonso"))
        .map(str::trim)
        .collect();
    assert_eq!(
        identifiers,
        [
            "bundle_id=dev.cortexkit.alfonso.review",
            "bundle_id=io.cortexkit.alfonso.desktop",
            "bundle_id=io.cortexkit.alfonso.setup",
            "bundle_id=dev.cortexkit.alfonso",
            r#"python3 "$project/script/release/entitlements.py" --from-profile "$bundle_id" > "$entitlements""#,
            "<key>CFBundleIdentifier</key><string>$bundle_id.dock-tile</string>",
            "<key>NSPrincipalClass</key><string>AlfonsoDockTile_${bundle_id//./_}</string>",
            "<key>CFBundleIdentifier</key><string>$bundle_id</string>",
            r#"sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id" --entitlements "$entitlements")"#,
            r#"helper_sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id.pdf-renderer")"#,
            r#"drag_sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id.drag-carrier")"#,
            r#"dock_sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id.dock-tile")"#,
        ],
        "only the app and its Dock plug-in declare a bundle identifier; the plug-in, the \
         renderer and the drag carrier have the app's with a suffix of their own"
    );
    for key in ["CFBundleURLTypes", "CFBundleDocumentTypes", "NSServices"] {
        assert!(!script.contains(key), "the macOS bundle declares {key}");
    }
}

/// Subconscious trusts a development build only when it is signed with the
/// hardened runtime under the app's identifier and carries no entitlement
/// that would let other code into the process. Every bundle has the
/// microphone's, which the hardened runtime requires before the app can
/// record a voice message. A bundle signed with a provisioning profile also
/// claims the recovery passkey's domain and the app and team identifiers;
/// script/release/entitlements.py writes that list from the profile and
/// checks it, so the profile's other grants are never claimed. The PDF
/// renderer, the drag carrier and the Dock plug-in are signed first, with the
/// same identity but no entitlements.
#[test]
fn notification_bundles_are_signed_with_the_hardened_runtime_and_only_the_microphone_entitlement() {
    let entitlements = include_str!("../../script/entitlements.plist");
    let keys: Vec<&str> = entitlements
        .lines()
        .filter_map(|line| line.trim().strip_prefix("<key>")?.split_once("</key>"))
        .map(|(key, _)| key)
        .collect();
    assert_eq!(
        keys,
        ["com.apple.security.device.audio-input"],
        "the bundle's only entitlement is the microphone's"
    );
    let script = include_str!("../../script/bundle.sh");
    let signs: Vec<&str> = script
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("codesign "))
        .collect();
    assert_eq!(
        signs,
        [
            r#"codesign "${helper_sign_args[@]}" "$helper" >&2"#,
            r#"codesign "${drag_sign_args[@]}" "$drag_helper" >&2"#,
            r#"codesign "${dock_sign_args[@]}" "$dock_plug_in" >&2"#,
            r#"codesign "${sign_args[@]}" "$app" >&2"#,
        ],
        "the outer signature must seal the already signed renderer, drag carrier and Dock plug-in"
    );
    let args: Vec<&str> = script
        .lines()
        .map(str::trim)
        .filter(|line| {
            [
                "sign_args",
                "helper_sign_args",
                "drag_sign_args",
                "dock_sign_args",
            ]
            .iter()
            .any(|name| line.starts_with(name))
        })
        .collect();
    assert_eq!(
        args,
        [
            r#"sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id" --entitlements "$entitlements")"#,
            r#"helper_sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id.pdf-renderer")"#,
            r#"drag_sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id.drag-carrier")"#,
            r#"dock_sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id.dock-tile")"#,
            "sign_args+=(--timestamp)",
            "helper_sign_args+=(--timestamp)",
            "drag_sign_args+=(--timestamp)",
            "dock_sign_args+=(--timestamp)",
            r#"sign_args+=(--keychain "$keychain")"#,
            r#"helper_sign_args+=(--keychain "$keychain")"#,
            r#"drag_sign_args+=(--keychain "$keychain")"#,
            r#"dock_sign_args+=(--keychain "$keychain")"#,
        ],
        "all four use the hardened runtime and the same release options; only the app \
         receives the entitlements"
    );
    let chosen: Vec<&str> = script
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("entitlements="))
        .collect();
    assert_eq!(
        chosen,
        [
            r#"entitlements="$project/script/entitlements.plist""#,
            r#"entitlements="$profile_dir/entitlements.plist""#,
        ],
        "a bundle claims the microphone's entitlement, or the list entitlements.py writes from a \
         provisioning profile, and nothing else"
    );
    // The three entitlements that would let other code into the process,
    // which Subconscious refuses to trust.
    for word in [
        "get-task-allow",
        "disable-library-validation",
        "allow-dyld-environment-variables",
    ] {
        assert!(!script.contains(word), "the bundle script names {word}");
        assert!(
            !entitlements.contains(word),
            "the bundle's entitlements name {word}"
        );
    }
    assert!(
        script.contains("<key>CortexKitBuildTime</key><string>$built</string>"),
        "the bundle doesn't say when it was built"
    );
}

/// Focus cannot wait for the next frame. Navigation must wait for the
/// selected window, even if another window draws first.
#[test]
fn a_notification_click_opens_in_the_window_used_last() {
    let (mut rt, b) = crate::screen_tests::window_draws::two_windows();
    let id = rt.state.model.asks[0].id.clone();
    let number = rt.state.windows.number(Some(b.as_str()));
    let opens = alfonso_core::notify::Opens::Ask(id.clone());
    rt.update(move |s, _| {
        s.window_place.focused(number);
        let mut policy = Policy {
            run: "this-run".into(),
            ..Policy::default()
        };
        policy.posted.insert(opens.clone());
        let click = || Click {
            run: "this-run".into(),
            key: opens.key(),
            token: Some("ticket".into()),
        };
        let (target, token) = policy.clicked(click()).unwrap();
        let mut raised = false;
        open::activate(s, target, token, |_, token| {
            assert_eq!(token.as_deref(), Some("ticket"));
            raised = true;
        });
        assert!(
            raised,
            "the covered window may get no frame until it is raised"
        );
        assert!(policy.clicked(click()).is_none());
        assert!(s.windows.get(s.last_used_window()).dialog.is_none());
    });
    crate::screen_tests::settle(&mut rt, 2);
    assert!(
        rt.state.windows.get(None::<&str>).dialog.is_none(),
        "the click opened in A, the window whose frame heard it"
    );
    rt.with_window(&b, |window| crate::screen_tests::settle(window, 2))
        .expect("the second window is open");
    assert!(
        matches!(
            &*rt.state.windows.get(Some(b.as_str())).dialog,
            Some(crate::dialog::Dialog::Ask(opened)) if opened.id == id
        ),
        "the click opened the ask in B, the window used last"
    );
}
