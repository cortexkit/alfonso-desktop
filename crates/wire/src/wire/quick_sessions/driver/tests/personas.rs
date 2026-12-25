//! When persona choices are read, how refreshes fold together, and what
//! [`PersonaStatus`] shows along the way.

use super::*;

/// A bound under 1 on a fresh link that will answer with `answers`.
fn bound(answers: Vec<Answer>) -> (Arc<Link>, Binding) {
    let link = Link::new();
    for answer in answers {
        link.answer(answer);
    }
    let binding = bind(a(), 1, &link.conn("paired-a"));
    (link, binding)
}

#[tokio::test(start_paused = true)]
async fn two_owners_get_one_read_each_and_a_refusal_spares_the_other() {
    let mut rig = Rig::new();
    let (link_a, binding_a) = bound(vec![starters()]);
    let link_b = Link::new();
    link_b.answer(stored());
    let binding_b = bind(b(), 1, &link_b.conn("paired-b"));
    let both = [binding_a.clone(), binding_b.clone()];
    assert_eq!(rig.reconcile(&both, &[a(), b()], &[]), changed());
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    assert_eq!(link_a.sent(), vec![READ]);
    assert_eq!(link_b.sent(), vec![READ]);
    let revision = rig.revision(&b());
    // Two links for A in one call refuse A alone.
    let doubled = [
        binding_a.clone(),
        bind(a(), 2, &Link::new().conn("paired-a")),
        binding_b,
    ];
    assert_eq!(
        rig.reconcile(&doubled, &[a(), b()], &[]),
        Reconciled {
            rejected: vec![a()],
            changed: true,
        }
    );
    assert_eq!(rig.status(&a()), PersonaStatus::NotRequested);
    assert_eq!(rig.status(&b()), PersonaStatus::Ready);
    assert_eq!(rig.revision(&b()), revision);
    assert_eq!(rig.first_slot(&b()), "@example/session-custom");
    assert!(rig.choices(&b()).unwrap().is_verified());
    rig.assert_idle(&[&link_a, &link_b]).await;
    assert_eq!(link_a.sent(), vec![READ]);
    assert_eq!(link_b.sent(), vec![READ]);
    assert_clean(&[&link_a, &link_b]);
}

#[tokio::test(start_paused = true)]
async fn first_interest_and_a_refresh_in_one_call_send_one_read() {
    let mut rig = Rig::new();
    let (link, binding) = bound(vec![starters()]);
    assert_eq!(rig.reconcile(&[binding], &[a()], &[a()]), changed());
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![READ]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_refresh_for_choices_nobody_shows_is_dropped() {
    let mut rig = Rig::new();
    let (link, binding) = bound(vec![starters()]);
    let bindings = [binding];
    // Never shown: the refresh is not kept for the first interest.
    assert_eq!(rig.reconcile(&bindings, &[], &[a()]), changed());
    assert_eq!(link.sent(), Vec::<String>::new());
    rig.reconcile(&bindings, &[a()], &[]);
    assert!(rig.deliver().await);
    assert_eq!(link.sent(), vec![READ]);
    // Shown once, hidden, refreshed while hidden, shown again: no read.
    assert_eq!(rig.reconcile(&bindings, &[], &[a()]), Reconciled::default());
    assert_eq!(rig.reconcile(&bindings, &[a()], &[]), Reconciled::default());
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![READ]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_new_link_reads_again_and_ignores_the_old_answer() {
    let mut rig = Rig::new();
    let (first, binding) = bound(vec![starters()]);
    rig.reconcile(&[binding], &[a()], &[]);
    let old = rig.event().await;
    let second = Link::new();
    let release = second.hold();
    let replaced = [bind(a(), 2, &second.conn("paired-a"))];
    assert_eq!(rig.reconcile(&replaced, &[a()], &[]), changed());
    settle().await;
    assert_eq!(second.sent(), vec![READ]);
    assert!(!rig.handle(old));
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    assert_eq!(rig.choices(&a()), None);
    release
        .send(Ok(recorded_reply("read-stored.json")))
        .unwrap();
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    assert_eq!(rig.first_slot(&a()), "@example/session-custom");
    rig.assert_idle(&[&first, &second]).await;
    assert_eq!(first.sent(), vec![READ]);
    assert_eq!(second.sent(), vec![READ]);
    assert_clean(&[&first, &second]);
}

#[tokio::test(start_paused = true)]
async fn a_refresh_reads_again_and_applies() {
    let mut rig = Rig::new();
    let (link, binding) = bound(vec![starters(), stored()]);
    let bindings = [binding];
    rig.reconcile(&bindings, &[a()], &[]);
    assert!(rig.deliver().await);
    let revision = rig.revision(&a());
    assert_eq!(rig.first_slot(&a()), "@cortexkit/persona-session-chat");
    assert_eq!(rig.reconcile(&bindings, &[a()], &[a()]), changed());
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    assert!(rig.revision(&a()) > revision);
    assert_eq!(rig.first_slot(&a()), "@example/session-custom");
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![READ, READ]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_failed_first_read_is_not_repeated() {
    let mut rig = Rig::new();
    let (link, binding) = bound(vec![Answer::Now(refusal())]);
    let bindings = [binding];
    rig.reconcile(&bindings, &[a()], &[]);
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Failed);
    assert_eq!(rig.choices(&a()), None);
    assert_eq!(rig.reconcile(&bindings, &[a()], &[]), Reconciled::default());
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![READ]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn refreshes_during_a_read_send_one_follow_up_whose_failure_keeps_the_choices() {
    let mut rig = Rig::new();
    let link = Link::new();
    let release = link.hold();
    link.answer(Answer::Now(refusal()));
    let bindings = [bind(a(), 1, &link.conn("paired-a"))];
    rig.reconcile(&bindings, &[a()], &[]);
    settle().await;
    for _ in 0..3 {
        assert_eq!(
            rig.reconcile(&bindings, &[a()], &[a()]),
            Reconciled::default()
        );
    }
    assert_eq!(link.sent(), vec![READ]);
    release
        .send(Ok(recorded_reply("read-default.json")))
        .unwrap();
    // The answer applies, and the follow-up keeps the status from settling.
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    let revision = rig.revision(&a());
    let choices = rig.choices(&a()).cloned();
    settle().await;
    assert_eq!(link.sent(), vec![READ, READ]);
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Failed);
    assert_eq!(rig.revision(&a()), revision);
    assert_eq!(rig.choices(&a()).cloned(), choices);
    assert!(rig.choices(&a()).unwrap().is_verified());
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![READ, READ]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn the_status_follows_each_read_and_resets_with_the_link() {
    let mut rig = Rig::new();
    let (first, binding) = bound(vec![starters(), starters()]);
    let bindings = [binding];
    assert_eq!(rig.status(&a()), PersonaStatus::NotRequested);
    assert_eq!(rig.reconcile(&bindings, &[a()], &[]), changed());
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    assert_eq!(rig.reconcile(&bindings, &[a()], &[]), Reconciled::default());
    // A refresh changes nothing but the status, and that alone is reported.
    assert_eq!(rig.reconcile(&bindings, &[a()], &[a()]), changed());
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    // Loss of the link.
    assert_eq!(rig.reconcile(&[], &[a()], &[]), changed());
    assert_eq!(rig.status(&a()), PersonaStatus::NotRequested);
    // A new link nobody shows the choices of reads nothing yet.
    let second = Link::new();
    second.answer(starters());
    let replaced = [bind(a(), 2, &second.conn("paired-a"))];
    assert_eq!(rig.reconcile(&replaced, &[], &[]), changed());
    assert_eq!(rig.status(&a()), PersonaStatus::NotRequested);
    assert_eq!(rig.reconcile(&replaced, &[a()], &[]), changed());
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    // Replacement of the link.
    let third = Link::new();
    let replaced = [bind(a(), 3, &third.conn("paired-a"))];
    assert_eq!(rig.reconcile(&replaced, &[], &[]), changed());
    assert_eq!(rig.status(&a()), PersonaStatus::NotRequested);
    rig.assert_idle(&[&first, &second, &third]).await;
    assert_eq!(first.sent(), vec![READ, READ]);
    assert_eq!(second.sent(), vec![READ]);
    assert_eq!(third.sent(), Vec::<String>::new());
    assert_clean(&[&first, &second, &third]);
}

#[tokio::test(start_paused = true)]
async fn hiding_the_choices_drops_the_follow_up_but_not_the_read() {
    let mut rig = Rig::new();
    let link = Link::new();
    let release = link.hold();
    let bindings = [bind(a(), 1, &link.conn("paired-a"))];
    rig.reconcile(&bindings, &[a()], &[]);
    assert_eq!(
        rig.reconcile(&bindings, &[a()], &[a()]),
        Reconciled::default()
    );
    assert_eq!(rig.reconcile(&bindings, &[], &[]), Reconciled::default());
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    release
        .send(Ok(recorded_reply("read-default.json")))
        .unwrap();
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    assert!(rig.choices(&a()).unwrap().is_verified());
    // Shown again on the same link: nothing until a refresh.
    assert_eq!(rig.reconcile(&bindings, &[a()], &[]), Reconciled::default());
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![READ]);
    assert_clean(&[&link]);
}
