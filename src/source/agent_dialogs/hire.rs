//! The hire form's and a proposal card's calls, off the window thread: the
//! personas and models the form offers, what a persona would make the
//! Alfonso of, the hire one press sends, an answer to a head's proposal,
//! and how an approved proposal ended.

use std::sync::Arc;

use alfonso_core::wire::agent_configuration::{self as configuration, Configuration};
use alfonso_core::wire::agent_details::{self as details, Failure, PersonaChoices, Request};
use alfonso_core::wire::asks::Refused;
use alfonso_core::wire::conn::Write;
use alfonso_core::wire::harness_switch as moves;
pub(crate) use alfonso_core::wire::head_model::Choices;
use alfonso_core::wire::hire::{self as wire, Hired, Outcome, ProposalIdentity};
use alfonso_core::wire::projects::{self as projects, Pending};
use alfonso_core::wire::{Op, call_options, call_routing, no_link, no_paired_link, withheld};
use subc_client_rs::CallError;

use crate::source::reach::WritePlace;
use crate::state::{App, Which};

pub(crate) enum Call {
    /// Only a paired proposal reads its own list. Local hires use Projects.
    Enumerate,
    /// The personas a hire may take.
    Personas,
    /// Routing's models on a harness, by Prefrontal's name for it.
    Models(String),
    /// What a hire on a persona would be made of, by the persona's id.
    Preview(String),
    /// The hire one press authorised, or Try again's same request.
    Hire(Request),
    /// The new workspace or project a hire goes into, then the hire: one
    /// press authorised both, and the hire goes only once its place is made.
    PlaceThenHire(Box<Pending>, Request),
    /// An answer to a proposal that one press, or a finished hold,
    /// authorised.
    Answer(Request, WritePlace),
    /// How an answered proposal ended.
    Outcome {
        request: Request,
        at: WritePlace,
        decision: ProposalIdentity,
        observed_agent: Option<String>,
    },
}

pub(crate) enum Answer {
    Enumerated(Result<projects::PairedListing, String>),
    Personas(Result<PersonaChoices, Failure>),
    Models(String, Result<Choices, String>),
    Preview(String, Result<Configuration, String>),
    Hired(Request, Result<Hired, Failure>),
    /// The first request was refused with nothing made, and the hire goes
    /// again as the second ([`after_its_place`]).
    GoesAgain(Request, Request),
    /// What making the hire's place answered, with what is left to make
    /// when a write failed.
    Placed(Box<Pending>, Result<(), projects::Failure>),
    Answered(Request, Result<(), Refused>),
    Outcome(Result<Option<Outcome>, Failure>),
}

/// An answer, for the dialog that opened as `opening`.
pub(crate) struct Reply {
    pub opening: String,
    pub answer: Answer,
}

impl Call {
    /// Reads may still run in a window that a script drives; these never.
    fn writes(&self) -> bool {
        matches!(
            self,
            Self::Hire(_) | Self::PlaceThenHire(..) | Self::Answer(..)
        )
    }

    fn choices_read(&self) -> bool {
        matches!(
            self,
            Self::Enumerate | Self::Personas | Self::Models(_) | Self::Preview(_)
        )
    }

    fn answer(self, reply: Result<Vec<u8>, CallError>) -> Answer {
        match self {
            Self::Enumerate => Answer::Enumerated(
                reply
                    .ok()
                    .and_then(|bytes| projects::paired_listing(&bytes).ok())
                    .ok_or_else(|| {
                        "Couldn’t read the projects and workspaces on that computer.".to_owned()
                    }),
            ),
            Self::Personas => Answer::Personas(details::persona_choices_reply(reply)),
            Self::Models(harness) => {
                let listed = moves::choices_reply(reply);
                Answer::Models(harness, listed)
            }
            Self::Preview(persona) => {
                let read = configuration::preview_reply(&persona, reply);
                Answer::Preview(persona, read)
            }
            Self::Hire(request) | Self::PlaceThenHire(_, request) => {
                Answer::Hired(request, wire::hire_reply(reply))
            }
            Self::Answer(request, _) => Answer::Answered(request, wire::answer_reply(reply)),
            Self::Outcome {
                decision,
                observed_agent,
                ..
            } => Answer::Outcome(wire::reviewed_outcome_reply(
                &decision,
                observed_agent.as_deref(),
                reply,
            )),
        }
    }

    async fn on_bound_link(&self, write: &Write) -> Result<Vec<u8>, CallError> {
        match self {
            Self::Enumerate => {
                let request = projects::enumerate();
                write
                    .read(request.op(), request.params(), call_options())
                    .await
            }
            Self::Personas => {
                let request = wire::persona_choices();
                write
                    .read(request.op(), request.params(), request.options())
                    .await
            }
            Self::Models(harness) => {
                let params = moves::choices_params(harness)
                    .ok_or_else(|| withheld("no runner lists that harness's models"))?;
                write
                    .read(Op::RoutingHeadChoices, &params, call_options())
                    .await
            }
            Self::Preview(persona) => {
                let request = configuration::read_for_hire(persona);
                write
                    .read(request.op(), request.params(), request.options())
                    .await
            }
            Self::Hire(request) => {
                write
                    .call(request.op(), request.params(), wire::hire_options())
                    .await
            }
            Self::Answer(request, _) => {
                write
                    .call(request.op(), request.params(), request.options())
                    .await
            }
            Self::Outcome { request, .. } => {
                write
                    .read(request.op(), request.params(), request.options())
                    .await
            }
            Self::PlaceThenHire(..) => Err(withheld("a new place is only made on this computer")),
        }
    }

    #[cfg(test)]
    fn recorded(&self, calls: &mut super::Calls) -> Result<Vec<u8>, CallError> {
        match self {
            Self::Enumerate => unreachable!("paired listings never use the local recorder"),
            Self::Personas => {
                let request = wire::persona_choices();
                calls(request.op(), request.params().clone())
            }
            Self::Models(harness) => calls(
                Op::RoutingHeadChoices,
                moves::choices_params(harness).expect("a harness a hire runs on"),
            ),
            Self::Preview(persona) => {
                let request = configuration::read_for_hire(persona);
                calls(request.op(), request.params().clone())
            }
            Self::Hire(request)
            | Self::PlaceThenHire(_, request)
            | Self::Answer(request, _)
            | Self::Outcome { request, .. } => calls(request.op(), request.params().clone()),
        }
    }
}

/// Queues `reply`, from the computer at `at`, for its dialog.
fn receive(data: &mut crate::source::Data, at: &WritePlace, reply: Reply) {
    data.follow_hire(&reply, at.computer());
    // A later listing in this same drain may now retire the operation, even
    // if the answering dialog has already closed.
    crate::panes::ask_dialog::proposal::answer_received(data, &reply);
    data.agent_dialogs
        .replies
        .push(super::Reply::Hire(Box::new(reply)));
}

/// Sends `call` for the dialog in the window `which` that opened as
/// `opening`; its answer comes back through the Alfonso dialogs' inbox.
pub(crate) fn send(s: &mut App, which: impl Which, call: Call, opening: String) {
    send_at(s, which, call, opening, WritePlace::Here);
}

/// Uses the computer captured when the dialog opened, even if the proposer
/// moves. Answers and outcome reads carry the computer reviewed on the card.
pub(crate) fn send_at(s: &mut App, which: impl Which, call: Call, opening: String, at: WritePlace) {
    let at = match &call {
        Call::Answer(_, at) | Call::Outcome { at, .. } => at.clone(),
        _ => at,
    };
    // A window driven by a script, or drawn for a picture, never hires or
    // answers. It reads only when it has a link, so a scene keeps the state
    // it was given.
    if s.windows.get(which).gate.looks_only() && (call.writes() || !super::details::connected(s)) {
        return;
    }
    let reply = move |answer| Reply {
        opening: opening.clone(),
        answer,
    };
    if matches!(call, Call::Enumerate) && at == WritePlace::Here {
        return receive(
            &mut s.data,
            &at,
            reply(call.answer(Err(withheld(
                "a paired listing needs the reviewed computer",
            )))),
        );
    }
    if let Call::PlaceThenHire(place, request) = call {
        if at == WritePlace::Here {
            return place_then_hire(s, *place, request, reply);
        }
        return receive(
            &mut s.data,
            &at,
            reply(Answer::Placed(place, Err(projects::Failure::Unanswered))),
        );
    }
    #[cfg(test)]
    if at == WritePlace::Here
        && let Some(calls) = &mut s.data.agent_dialogs.calls
    {
        let result = call.recorded(calls);
        return receive(&mut s.data, &at, reply(call.answer(result)));
    }
    let Some(live) = s.live.as_ref() else {
        return receive(&mut s.data, &at, reply(call.answer(Err(no_link()))));
    };
    let out = live.out.clone();
    if at != WritePlace::Here || matches!(&call, Call::Answer(..) | Call::Outcome { .. }) {
        let Some(write) = live.write_at(&mut s.data, &at) else {
            let error = if at == WritePlace::Here {
                no_link()
            } else {
                no_paired_link()
            };
            return receive(&mut s.data, &at, reply(call.answer(Err(error))));
        };
        live.runtime.spawn(async move {
            let result = call.on_bound_link(&write).await;
            let choices = call.choices_read();
            let reply = reply(call.answer(result));
            out.change(move |data| {
                // A read already in flight can finish after the link went.
                // Unlike a write receipt, it is no longer useful then.
                if !choices || at.link_current(data) {
                    receive(data, &at, reply);
                }
            });
        });
        return;
    }
    let Some(consumer) = live.consumer.get().map(Arc::clone) else {
        return receive(&mut s.data, &at, reply(call.answer(Err(no_link()))));
    };
    live.runtime.spawn(async move {
        let result = match &call {
            Call::Personas => wire::persona_choices().call(&consumer).await,
            Call::Preview(persona) => configuration::read_for_hire(persona).call(&consumer).await,
            Call::Models(harness) => match moves::choices_params(harness) {
                Some(params) => {
                    call_routing(&consumer, Op::RoutingHeadChoices, &params, call_options()).await
                }
                None => Err(withheld("no runner lists that harness's models")),
            },
            Call::Hire(request) => wire::send_hire(request, &consumer).await,
            Call::Enumerate | Call::Answer(..) | Call::Outcome { .. } | Call::PlaceThenHire(..) => {
                unreachable!("bound calls and place making are routed above")
            }
        };
        let reply = reply(call.answer(result));
        out.change(move |data| receive(data, &at, reply));
    });
}

/// Whether the hire may follow what making its place answered: only once
/// the place is made, since the hire names a project that must exist.
fn hire_follows(placed: &Result<(), projects::Failure>) -> bool {
    placed.is_ok()
}

/// Sends the hire into a place that was made a moment ago. While Prefrontal
/// doesn't know the project yet it refuses, with nothing made, and the hire
/// goes again after a pause ([`wire::AFTER_A_NEW_PROJECT`]). `tell` hears of
/// every request before it goes, so that Try again never repeats another one.
async fn after_its_place<S, W>(
    mut request: Request,
    mut send: impl FnMut(Request) -> S,
    mut wait: impl FnMut(std::time::Duration) -> W,
    mut tell: impl FnMut(Request, Request),
) -> Answer
where
    S: Future<Output = Result<Vec<u8>, CallError>>,
    W: Future<Output = ()>,
{
    let mut pauses = wire::AFTER_A_NEW_PROJECT.into_iter();
    loop {
        let answer = wire::hire_reply(send(request.clone()).await);
        let pause = pauses
            .next()
            .filter(|_| wire::project_not_seen_yet(&answer));
        let Some(pause) = pause else {
            return Answer::Hired(request, answer);
        };
        wait(pause).await;
        let next = wire::under_another_key(&request, &alfonso_core::wire::outbox::new_id());
        tell(request, next.clone());
        request = next;
    }
}

/// Makes the hire's place, then sends the hire once the place is made,
/// both under the one press that authorised them. The place's answer comes
/// back first, so the dialog can mark the place made while the hire is on
/// its way, or say why it wasn't made and that nobody was hired.
fn place_then_hire(
    s: &mut App,
    mut place: Pending,
    request: Request,
    reply: impl Fn(Answer) -> Reply + Send + Sync + 'static,
) {
    #[cfg(test)]
    if let Some(calls) = s.data.agent_dialogs.calls.take() {
        let calls = std::cell::RefCell::new(calls);
        let call = |op: Op, params: serde_json::Value| (*calls.borrow_mut())(op, params);
        let placed = super::ready(
            place.send_with(|write| std::future::ready(call(write.op(), write.params().clone()))),
        );
        let follows = hire_follows(&placed);
        let mut answers = vec![Answer::Placed(Box::new(place), placed)];
        if follows {
            let again = std::cell::RefCell::new(Vec::new());
            let hired = super::ready(after_its_place(
                request,
                |request| std::future::ready(call(request.op(), request.params().clone())),
                |_| std::future::ready(()),
                |was, next| again.borrow_mut().push(Answer::GoesAgain(was, next)),
            ));
            answers.extend(again.into_inner());
            answers.push(hired);
        }
        s.data.agent_dialogs.calls = Some(calls.into_inner());
        for answer in answers {
            receive(&mut s.data, &WritePlace::Here, reply(answer));
        }
        return;
    }
    let Some(consumer) = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get().map(Arc::clone))
    else {
        // With no link nothing left the app, and a hire with no answer is
        // one whose outcome isn't known: the same words cover both.
        let answer = Answer::Placed(Box::new(place), Err(projects::Failure::Unanswered));
        receive(&mut s.data, &WritePlace::Here, reply(answer));
        return;
    };
    let live = s.live.as_ref().expect("a link is held");
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let placed = place.send(&consumer).await;
        let follows = hire_follows(&placed);
        let made = reply(Answer::Placed(Box::new(place), placed));
        out.change(move |data| receive(data, &WritePlace::Here, made));
        if follows {
            let send = |request: Request| {
                let consumer = &consumer;
                async move { wire::send_hire(&request, consumer).await }
            };
            let tell = |was, next| {
                let again = reply(Answer::GoesAgain(was, next));
                out.change(move |data| receive(data, &WritePlace::Here, again));
            };
            let hired = after_its_place(request, send, tokio::time::sleep, tell).await;
            let hired = reply(hired);
            out.change(move |data| receive(data, &WritePlace::Here, hired));
        }
    });
}

#[cfg(test)]
mod paired_hire_source {
    use super::*;
    use crate::dialog::hire::scenes::sample;
    use crate::source::connection::testing::LinkControl;
    use crate::source::reach::fake::Recorder;
    use alfonso_core::wire::conn::{
        CancelWrite, PairedError, PairedFuture, PairedLink, PairedStream,
    };
    use serde_json::json;
    use std::time::Duration;

    const COMPUTER: &str = "the-issuer";

    fn bind(s: &mut App, link: Arc<dyn PairedLink>) -> WritePlace {
        s.data.computer_bindings.resolve([(COMPUTER.into(), link)]);
        WritePlace::Paired {
            fingerprint: COMPUTER.into(),
            number: s.data.computer_bindings.get(COMPUTER).unwrap().number,
        }
    }

    struct HireDeadline(Arc<Recorder>);

    impl PairedLink for HireDeadline {
        fn call(
            &self,
            module: &'static str,
            body: Vec<u8>,
            deadline: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            self.0.call(module, body, deadline)
        }

        fn change<'a>(
            &'a self,
            module: &'static str,
            order: alfonso_core::wire::ChangeOrder,
            head: Vec<u8>,
            payload: Option<Vec<u8>>,
            deadline: Duration,
            cancel: &'a CancelWrite,
        ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
            assert_eq!(deadline, Duration::from_secs(180));
            self.0
                .change(module, order, head, payload, deadline, cancel)
        }

        fn watch(
            &self,
            module: &'static str,
            method: &'static str,
            params: Vec<u8>,
            deadline: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            self.0.watch(module, method, params, deadline)
        }
    }

    fn app(looks_only: bool) -> (App, LinkControl) {
        let mut s = App::with_config(Default::default(), None, looks_only);
        let (live, link) = LinkControl::start();
        *s.live = Some(live);
        (s, link)
    }

    fn hire_request() -> Request {
        wire::hire(
            &wire::Hire {
                name: "paired-triage".into(),
                tag: "paired-triage".into(),
                persona: wire::HirePersona::ById("@cortexkit/persona-swe-head".into()),
                configuration: Vec::new(),
                purpose: Some("Triage new GitHub issues for this project.".into()),
                harness: "opencode2".into(),
                model: alfonso_core::wire::head_model::Selection::plain(
                    "anthropic",
                    "claude-opus-4-7",
                ),
                placement: wire::Placement::Hire {
                    project: "project-reef".into(),
                },
                proposal: Some("ask-paired-desktop-change-first".into()),
                avatar: None,
                start_folder: Some("/work/hire-app/project".into()),
            },
            "paired-desktop-change-first",
        )
    }

    fn answered(s: &mut App, link: &LinkControl) -> Box<Reply> {
        link.wait_for_wake();
        s.live
            .as_ref()
            .unwrap()
            .take(&mut s.data, &mut s.chat_files);
        let super::super::Reply::Hire(reply) = s.data.agent_dialogs.replies.pop().unwrap() else {
            panic!("expected a hire reply");
        };
        reply
    }

    #[test]
    fn paired_choices_and_hire_never_use_the_local_recorder() {
        let (mut s, link) = app(false);
        let local = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let recorded = local.clone();
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            recorded.borrow_mut().push((op, params));
            Err(withheld("local recorder"))
        }));
        let far = Recorder::new();
        let at = bind(&mut s, Arc::new(HireDeadline(far.clone())));
        let which = s.windows.first_id();
        let pinned = hire_request();
        far.refuse_when(
            "agent.hire",
            pinned.params().clone(),
            br#"{"code":"store_busy","message":"Store is busy","detail":{"retry_after_ms":1}}"#,
        );
        for call in [
            Call::Personas,
            Call::Models("opencode2".into()),
            Call::Preview("swe-head".into()),
            Call::Hire(pinned.clone()),
        ] {
            send_at(&mut s, which, call, "paired-opening".into(), at.clone());
            let reply = answered(&mut s, &link);
            assert_eq!(reply.opening, "paired-opening");
            if let Answer::Hired(_, result) = reply.answer {
                assert!(matches!(result, Err(Failure::Refused(code)) if code == "store_busy"));
            }
        }
        let asked = far.asked();
        assert_eq!(
            asked
                .iter()
                .map(|r| (r.method.as_str(), r.write))
                .collect::<Vec<_>>(),
            [
                ("agent.persona_choices", false),
                ("route.head_choices", false),
                ("agent.configuration", false),
                ("agent.hire", true),
            ],
            "paired calls go only to the reviewed link, with one physical hire attempt"
        );
        assert_eq!(asked[0].params, json!({}));
        assert_eq!(
            asked[1].params,
            json!({"harness": "opencode2", "runner_module": "thalamus-harness"})
        );
        assert_eq!(asked[2].params, json!({"personaId": "swe-head"}));
        assert_eq!(
            asked[3].params,
            sample("hire-change-first-paired-desktop")["request"]["params"]
        );
        assert!(local.borrow().is_empty());

        send(&mut s, which, Call::Personas, "here-opening".into());
        assert_eq!(local.borrow()[0].0, Op::CoreAgentPersonaChoices);
        assert_eq!(far.asked().len(), 4);
    }

    #[test]
    fn a_waiting_or_replaced_hire_link_never_dispatches() {
        let (mut s, _link) = app(false);
        let which = s.windows.first_id();
        s.data.agent_dialogs.calls = Some(Box::new(|_, _| panic!("no local dispatch")));
        let original = Recorder::new();
        let waiting = WritePlace::Waiting(COMPUTER.into());
        send_at(
            &mut s,
            which,
            Call::Personas,
            "waiting".into(),
            waiting.clone(),
        );
        let old = bind(&mut s, original.link());
        let replacement = Recorder::new();
        let new = bind(&mut s, replacement.link());
        assert_ne!(old, new);
        for at in [waiting, old] {
            send_at(&mut s, which, Call::Hire(hire_request()), "old".into(), at);
        }
        assert!(original.asked().is_empty());
        assert!(replacement.asked().is_empty());
        let replies = &s.data.agent_dialogs.replies;
        assert_eq!(replies.len(), 3);
        for reply in &replies[1..] {
            assert!(matches!(reply, super::super::Reply::Hire(reply)
                if matches!(&reply.answer, Answer::Hired(_, Err(Failure::Unsent)))));
        }
    }

    #[test]
    fn a_look_only_hire_never_dispatches_on_either_link() {
        let (mut s, _link) = app(true);
        let which = s.windows.first_id();
        let far = Recorder::new();
        let at = bind(&mut s, far.link());
        s.data.agent_dialogs.calls = Some(Box::new(|_, _| panic!("no local dispatch")));
        send_at(
            &mut s,
            which,
            Call::Hire(hire_request()),
            "paired".into(),
            at,
        );
        send(&mut s, which, Call::Hire(hire_request()), "here".into());
        assert!(s.data.agent_dialogs.replies.is_empty());
        assert!(far.asked().is_empty());
    }

    #[test]
    fn paired_outcome_requires_the_reviewed_decision_and_observed_agent() {
        let (mut s, link) = app(false);
        let which = s.windows.first_id();
        let far = Recorder::new();
        let at = bind(&mut s, far.link());
        let opened = sample("ask-list-open-proposals");
        let (rows, _) =
            alfonso_core::wire::asks::pending(&serde_json::to_vec(&opened["reply"]).unwrap())
                .unwrap();
        let row = &rows[0];
        let outcome = sample("ask-answered-hire-started");
        far.reply("ask.get", serde_json::to_vec(&outcome["reply"]).unwrap());
        let send_read = |s: &mut App, observed_agent| {
            send(
                s,
                which,
                Call::Outcome {
                    request: wire::read_proposal(&row.ask.id),
                    at: at.clone(),
                    decision: ProposalIdentity::of(row).unwrap(),
                    observed_agent,
                },
                "original-opening".into(),
            );
            answered(s, &link)
        };
        let first = send_read(&mut s, None);
        assert_eq!(first.opening, "original-opening");
        let Answer::Outcome(Ok(Some(outcome))) = first.answer else {
            panic!("the matching approval should have an outcome");
        };
        assert!(outcome.made.is_some());
        let second = send_read(&mut s, Some("a-different-agent".into()));
        assert!(matches!(
            second.answer,
            Answer::Outcome(Err(Failure::Unanswered))
        ));
    }
}
