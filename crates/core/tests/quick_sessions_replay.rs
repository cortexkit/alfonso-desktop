//! Replay, through the public quick-sessions API only, two histories in which
//! a first message and a delete race over the same row. A late reply must
//! never bring a deleted row back, send a second write, or clear the editor
//! twice, and a row with the same ID on another computer must be untouched.
//!
//! Everything is offline: the tests deliver recorded and synthetic replies by
//! hand and never open a link.

mod quick_sessions_replay {
    use alfonso_core::panes::quick_sessions::{
        CheckBlock, ConsumerId, DeleteBlock, DeleteState, DeleteTicket, FolderSnapshot, Generation,
        ListPurpose, ModelRead, ModelSnapshot, OpenBlock, OpenDraftId, OpenPicks, OpenPlace,
        OpenPress, OpenSnapshots, OpenState, OpenTicket, OwnerKey, PageReport, PageTicket,
        ReadOutcome, Retired, RetirementCause, RowKey, ScopeStatus, Sessions, WatchId,
    };
    use alfonso_core::wire::Op;
    use alfonso_core::wire::head_model::{Choice, Choices, Selection};
    use alfonso_core::wire::quick_sessions::Request;
    use serde_json::{Value, json};

    const LIMIT: u32 = 7;
    const TEXT: &str = "Hello";
    const OPEN_KEY: &str = "open-chat";
    const DELETE_KEY: &str = "delete-chat";
    const POSITIVE_DELETE: &[u8] = br#"{"result":{"deleted":true}}"#;

    fn recording(archive: &str, file: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(archive)
            .join(file);
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    /// Row R: the session the recorded `session.open` of open-chat.json
    /// returned. It carries the attempt's owner, key and every compared field.
    fn row_r() -> Value {
        recording("quick-sessions-v1.4", "open-chat.json")["reply"]["result"]["session"].clone()
    }

    fn text(value: &Value) -> &str {
        value.as_str().unwrap()
    }

    fn body(value: &Value) -> Vec<u8> {
        serde_json::to_vec(value).unwrap()
    }

    fn key_of(row: &Value) -> RowKey {
        RowKey {
            owner: OwnerKey::new(text(&row["computer"]["id"])),
            id: text(&row["id"]).to_owned(),
        }
    }

    /// The model offer, approved folders and picks a person would have
    /// reviewed for row R on its own computer.
    struct Input {
        owner: OwnerKey,
        picks: OpenPicks,
        models: Choices,
        folders: Vec<String>,
    }

    impl Input {
        fn for_row(row: &Value) -> Self {
            let model: Selection = serde_json::from_value(row["model"].clone()).unwrap();
            let runner = text(&row["runner"]).to_owned();
            let folder = text(&row["folder"]).to_owned();
            Self {
                owner: key_of(row).owner,
                models: Choices {
                    catalog_version: "example-catalog".into(),
                    empty_reason: None,
                    runner_module: runner.clone(),
                    models: vec![Choice {
                        provider: model.provider.clone(),
                        model: model.model.clone(),
                        variants: Vec::new(),
                        default_variant: None,
                        service_tiers: vec!["standard".into()],
                        pin_only: false,
                        billing: Default::default(),
                    }],
                },
                picks: OpenPicks {
                    place: OpenPlace::Project {
                        id: text(&row["project_id"]).into(),
                        folder: Some(folder.clone()),
                    },
                    runner,
                    harness: text(&row["harness"]).into(),
                    model: Some(model),
                    persona: Some(text(&row["persona"]).into()),
                },
                folders: vec![folder],
            }
        }

        fn snapshots(&self) -> OpenSnapshots<'_> {
            OpenSnapshots {
                models: ModelSnapshot {
                    owner: &self.owner,
                    runner: &self.picks.runner,
                    harness: &self.picks.harness,
                    revision: 1,
                    read: ModelRead::Read(&self.models),
                },
                folders: FolderSnapshot {
                    owner: &self.owner,
                    project_id: self.picks.place.project_id().unwrap_or_default(),
                    revision: 1,
                    approved: &self.folders,
                },
            }
        }
    }

    /// Take the single subscribe demand for this owner and deliver no frame.
    fn subscribe(sessions: &mut Sessions, owner: &OwnerKey) -> WatchId {
        let demands: Vec<_> = sessions
            .subscribe_demand()
            .filter(|demand| demand.owner() == owner)
            .collect();
        let [demand] = demands.try_into().unwrap();
        let (watch, request) = sessions.take_subscribe(&demand).unwrap();
        assert_eq!(request.op(), Op::CoreSessionWatch);
        watch
    }

    fn baseline(sessions: &mut Sessions, watch: &WatchId) {
        sessions.watch_notice(watch, br#"{"version":0,"changed":[]}"#);
    }

    fn take_page(
        sessions: &mut Sessions,
        owner: &OwnerKey,
        purpose: ListPurpose,
    ) -> (PageTicket, Request) {
        let demand = sessions
            .list_demand()
            .find(|demand| demand.watch().owner() == owner && demand.purpose() == purpose)
            .unwrap();
        let (ticket, request) = sessions.take_list(&demand).unwrap();
        assert_eq!(request.op(), Op::CoreSessionList);
        (ticket, request)
    }

    fn page(
        sessions: &mut Sessions,
        ticket: &PageTicket,
        rows: &[Value],
        cursor: Option<&str>,
    ) -> PageReport {
        let mut reply = json!({"result":{"sessions":rows}});
        if let Some(cursor) = cursor {
            reply["result"]["next_cursor"] = json!(cursor);
        }
        let report = sessions.list_reply(ticket, Ok(&body(&reply))).unwrap();
        assert!(report.dropped.is_empty() && report.rejected.is_empty());
        assert_eq!(report.fault, None);
        report
    }

    fn open_success(row: &Value) -> Vec<u8> {
        body(&json!({"result":{"session":row}}))
    }

    fn no_check_page(sessions: &Sessions, draft: OpenDraftId) -> bool {
        sessions
            .list_demand()
            .all(|demand| demand.purpose() != ListPurpose::CheckAgain(draft))
    }

    /// The shared setup, all on the original owner after it is built:
    /// the open is pressed and emitted (Sending), then the baseline arrives,
    /// then a rail page applies R (the open is still Sending), then a delete
    /// of R is pressed and in flight. Another computer holds a row with R's
    /// ID throughout.
    struct Replay {
        sessions: Sessions,
        input: Input,
        draft: OpenDraftId,
        rail: ConsumerId,
        watch: WatchId,
        press: OpenPress,
        open: OpenTicket,
        delete: DeleteTicket,
        r: RowKey,
        r_value: Value,
        elsewhere: RowKey,
    }

    impl Replay {
        fn new() -> Self {
            let r_value = row_r();
            let r = key_of(&r_value);
            let input = Input::for_row(&r_value);
            let mut sessions = Sessions::new(LIMIT);

            // Another computer lists a row with the same ID and the same
            // open key. Nothing that happens to R may touch it.
            let other = OwnerKey::new("other-computer");
            let mut elsewhere_value = r_value.clone();
            elsewhere_value["computer"]["id"] = json!(other.as_str());
            let elsewhere = key_of(&elsewhere_value);
            assert_eq!(elsewhere.id, r.id);
            sessions.connect(&other, Generation::new(1));
            sessions.acquire(&other, None);
            let other_watch = subscribe(&mut sessions, &other);
            baseline(&mut sessions, &other_watch);
            let (ticket, _) = take_page(&mut sessions, &other, ListPurpose::Rail);
            page(&mut sessions, &ticket, &[elsewhere_value], None);
            assert!(sessions.row(&elsewhere).is_some());

            sessions.connect(&input.owner, Generation::new(1));
            let (read, request) = sessions.request_personas(&input.owner).unwrap();
            assert_eq!(request.op(), Op::CoreSessionPersonas);
            let choices = &recording("session-personas-v1.3", "read-default.json")["reply"];
            assert_eq!(
                sessions.personas_reply(&read, Ok(&body(choices))),
                Some(ReadOutcome::Applied)
            );
            let rail = sessions.acquire(&input.owner, None);
            let watch = subscribe(&mut sessions, &input.owner);

            let draft = OpenDraftId::new(1);
            assert!(sessions.create_open_draft(draft, input.owner.clone(), TEXT.into()));
            sessions.set_open_picks(draft, input.picks.clone());
            let press = sessions.review_open(draft, input.snapshots()).unwrap();
            let (open, request) = sessions
                .press_open(
                    draft,
                    &press,
                    input.snapshots(),
                    OPEN_KEY,
                    "message-example",
                )
                .unwrap();
            assert_eq!(request.op(), Op::CoreSessionOpen);
            assert_eq!(request.params()["request_key"], OPEN_KEY);
            assert_eq!(request.params()["folder"], r_value["folder"]);
            assert_eq!(open.owner(), &input.owner);
            assert_eq!(open.generation(), Generation::new(1));
            assert_eq!(sessions.open_state(draft), Some(&OpenState::Sending));

            baseline(&mut sessions, &watch);
            let (ticket, _) = take_page(&mut sessions, &input.owner, ListPurpose::Rail);
            page(&mut sessions, &ticket, std::slice::from_ref(&r_value), None);
            assert_eq!(sessions.status(rail), Some(ScopeStatus::Complete));
            assert_eq!(
                sessions.row(&r).map(|row| row.open_request_key.as_str()),
                Some(OPEN_KEY)
            );
            assert_eq!(sessions.open_state(draft), Some(&OpenState::Sending));

            let delete_press = sessions.review_delete(&r).unwrap();
            let (delete, request) = sessions.press_delete(&delete_press, DELETE_KEY).unwrap();
            assert_eq!(request.op(), Op::CoreSessionDelete);
            assert_eq!(
                request.params(),
                &json!({"id": r.id, "request_key": DELETE_KEY})
            );
            assert_eq!(sessions.delete_state(&r), Some(DeleteState::Sending));
            assert!(sessions.take_retired().is_empty());

            let replay = Self {
                sessions,
                input,
                draft,
                rail,
                watch,
                press,
                open,
                delete,
                r,
                r_value,
                elsewhere,
            };
            replay.assert_no_check_while_sending();
            replay
        }

        /// Check again belongs only to an Ambiguous attempt. While the
        /// write is Sending, the press is refused and no page is offered.
        fn assert_no_check_while_sending(&self) {
            assert_eq!(
                self.sessions.open_state(self.draft),
                Some(&OpenState::Sending)
            );
            assert!(!self.sessions.check_running(self.draft));
            assert!(no_check_page(&self.sessions, self.draft));
        }

        fn press_check_while_sending(&mut self) {
            self.assert_no_check_while_sending();
            assert_eq!(
                self.sessions.check_again(self.draft),
                Err(CheckBlock::NotAmbiguous)
            );
            assert!(no_check_page(&self.sessions, self.draft));
        }

        fn text(&self) -> &str {
            self.sessions.open_draft(self.draft).unwrap().text()
        }

        fn assert_confirmed_without_reinsertion(&self) {
            match self.sessions.open_state(self.draft) {
                Some(OpenState::Confirmed {
                    row,
                    version_notice,
                }) => {
                    assert_eq!(row.id, self.r.id);
                    assert_eq!(row.computer.id, self.r.owner.as_str());
                    assert_eq!(row.open_request_key, OPEN_KEY);
                    assert_eq!(version_notice, &None);
                }
                other => panic!("expected a confirmed open, got {other:?}"),
            }
            assert!(self.sessions.row(&self.r).is_none());
            assert!(
                self.sessions
                    .projection(self.rail)
                    .all(|row| row.id != self.r.id)
            );
        }

        /// The delayed receipt for the in-flight delete arrives last and
        /// changes nothing; then every way to emit a second write is refused,
        /// the cleared editor is not cleared again, and the other computer's
        /// row with the same ID is still there.
        fn finish(mut self, cause: RetirementCause) {
            assert_eq!(self.text(), "");
            self.sessions
                .set_open_text(self.draft, "Next message".into());

            assert_eq!(
                self.sessions
                    .delete_reply(&self.delete, Ok(POSITIVE_DELETE)),
                None
            );
            assert!(
                !self
                    .sessions
                    .open_reply(&self.open, Ok(&open_success(&self.r_value)))
            );
            assert_eq!(
                self.sessions.take_retired(),
                [Retired {
                    key: self.r.clone(),
                    cause,
                }]
            );
            self.assert_confirmed_without_reinsertion();
            assert_eq!(self.text(), "Next message");

            let snapshots = self.input.snapshots();
            assert_eq!(
                self.sessions.press_open(
                    self.draft,
                    &self.press,
                    snapshots,
                    "other-key",
                    "message-2"
                ),
                Err(OpenBlock::StalePress)
            );
            assert_eq!(
                self.sessions.check_again(self.draft),
                Err(CheckBlock::NotAmbiguous)
            );
            assert_eq!(self.sessions.delete_state(&self.r), None);
            assert_eq!(
                self.sessions.review_delete(&self.r),
                Err(DeleteBlock::RowUnavailable)
            );
            assert_eq!(
                self.sessions.review_delete_retry(&self.r),
                Err(DeleteBlock::RowUnavailable)
            );
            assert!(no_check_page(&self.sessions, self.draft));

            let elsewhere = self.sessions.row(&self.elsewhere).unwrap();
            assert_eq!(elsewhere.computer.id, "other-computer");
            assert_eq!(elsewhere.open_request_key, OPEN_KEY);
            assert!(self.sessions.take_retired().is_empty());
        }
    }

    #[test]
    fn retired_while_sending_then_confirmed_by_the_direct_reply() {
        let mut s = Replay::new();

        s.sessions
            .watch_notice(&s.watch, br#"{"version":1,"deleted":["qs_chat"]}"#);
        assert!(s.sessions.row(&s.r).is_none());
        assert_eq!(s.sessions.delete_state(&s.r), None);
        s.press_check_while_sending();

        // The reply comes on the ticket's own, still-current link.
        assert_eq!(s.open.generation(), Generation::new(1));
        assert!(
            s.sessions
                .open_reply(&s.open, Ok(&open_success(&s.r_value)))
        );
        s.assert_confirmed_without_reinsertion();

        s.finish(RetirementCause::WatchDeletion);
    }

    #[test]
    fn retired_after_loss_then_confirmed_only_by_check_again() {
        let mut s = Replay::new();
        s.press_check_while_sending();

        s.sessions.link_lost(&s.input.owner, Generation::new(1));
        assert_eq!(s.sessions.open_state(s.draft), Some(&OpenState::Ambiguous));
        assert_eq!(s.sessions.delete_state(&s.r), Some(DeleteState::Ambiguous));
        assert_eq!(s.text(), TEXT);

        // A clean complete rail enumeration on the new link without R
        // retires it. Retirement does not settle the open.
        s.sessions.connect(&s.input.owner, Generation::new(2));
        let watch = subscribe(&mut s.sessions, &s.input.owner);
        assert_eq!(watch.generation(), Generation::new(2));
        baseline(&mut s.sessions, &watch);
        let owner = s.input.owner.clone();
        let (ticket, _) = take_page(&mut s.sessions, &owner, ListPurpose::Rail);
        page(&mut s.sessions, &ticket, &[], None);
        assert_eq!(s.sessions.status(s.rail), Some(ScopeStatus::Complete));
        assert!(s.sessions.row(&s.r).is_none());
        assert_eq!(s.sessions.delete_state(&s.r), None);
        assert_eq!(s.sessions.open_state(s.draft), Some(&OpenState::Ambiguous));

        // The original success, still tagged with the lost link and its
        // consumed ticket, settles nothing.
        assert_eq!(s.open.generation(), Generation::new(1));
        assert!(
            !s.sessions
                .open_reply(&s.open, Ok(&open_success(&s.r_value)))
        );
        assert_eq!(s.sessions.open_state(s.draft), Some(&OpenState::Ambiguous));
        assert!(s.sessions.row(&s.r).is_none());
        assert_eq!(s.text(), TEXT);

        // A fresh explicit Check again finds R on its first page, but only
        // its clean terminal continuation may settle the attempt.
        assert_eq!(s.sessions.check_again(s.draft), Ok(()));
        assert!(s.sessions.check_running(s.draft));
        let check = ListPurpose::CheckAgain(s.draft);
        let (first, request) = take_page(&mut s.sessions, &owner, check);
        assert_eq!(first.watch(), &watch);
        assert_eq!(request.params()["project_id"], s.r_value["project_id"]);
        page(
            &mut s.sessions,
            &first,
            std::slice::from_ref(&s.r_value),
            Some("next"),
        );
        assert_eq!(s.sessions.open_state(s.draft), Some(&OpenState::Ambiguous));
        assert_eq!(s.text(), TEXT);
        let (last, request) = take_page(&mut s.sessions, &owner, check);
        assert_eq!(request.params()["cursor"], "next");
        page(&mut s.sessions, &last, &[], None);
        assert!(!s.sessions.check_running(s.draft));
        s.assert_confirmed_without_reinsertion();

        s.finish(RetirementCause::ConfirmedAbsence);
    }
}
