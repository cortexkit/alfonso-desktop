//! Which links a computer may use, and how a refused one leaves the other
//! computers alone.

use super::*;

/// Computer B, bound under 1 and shown alongside A, whose choices must come
/// through every refusal of A's links unchanged.
struct Other {
    link: Arc<Link>,
    binding: Binding,
}

impl Other {
    fn new() -> Self {
        let link = Link::new();
        link.answer(starters());
        let binding = bind(b(), 1, &link.conn("paired-b"));
        Self { link, binding }
    }

    fn assert_untouched(&self, rig: &Rig) {
        assert_eq!(rig.status(&b()), PersonaStatus::Ready);
        assert!(rig.choices(&b()).expect("B's choices").is_verified());
        assert_eq!(self.link.sent(), vec![READ]);
    }
}

/// A bound under `generation` with its first read answered, beside B.
async fn both_ready(rig: &mut Rig, other: &Other, generation: u64) -> Arc<Link> {
    let link = Link::new();
    link.answer(starters());
    let bindings = [
        bind(a(), generation, &link.conn("paired-a")),
        other.binding.clone(),
    ];
    rig.reconcile(&bindings, &[a(), b()], &[]);
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    other.assert_untouched(rig);
    link
}

/// Supply A's entries beside B's link and return the result.
fn offer(rig: &mut Rig, other: &Other, entries: &[Binding]) -> Reconciled {
    let mut bindings = entries.to_vec();
    bindings.push(other.binding.clone());
    rig.reconcile(&bindings, &[a(), b()], &[])
}

fn refused(changed: bool) -> Reconciled {
    Reconciled {
        rejected: vec![a()],
        changed,
    }
}

/// A was cut off: the engine no longer trusts its choices and nothing reads.
fn assert_cut_off(rig: &Rig) {
    assert_eq!(rig.status(&a()), PersonaStatus::NotRequested);
    assert!(!rig.choices(&a()).expect("A's last choices").is_verified());
}

/// A single entry above every number seen reconnects A and reads again.
async fn recover(rig: &mut Rig, other: &Other, generation: u64) {
    let link = Link::new();
    link.answer(stored());
    let result = offer(rig, other, &[bind(a(), generation, &link.conn("paired-a"))]);
    assert_eq!(result, changed());
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    assert!(rig.choices(&a()).unwrap().is_verified());
    assert_eq!(link.sent(), vec![READ]);
    other.assert_untouched(rig);
    rig.assert_idle(&[&link, &other.link]).await;
    assert_clean(&[&link, &other.link]);
}

#[tokio::test(start_paused = true)]
async fn the_same_link_supplied_again_sends_nothing() {
    let mut rig = Rig::new();
    let other = Other::new();
    let link = Link::new();
    link.answer(starters());
    let conn = link.conn("paired-a");
    let bindings = [bind(a(), 1, &conn), other.binding.clone()];
    rig.reconcile(&bindings, &[a(), b()], &[]);
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    let revision = rig.revision(&a());
    for _ in 0..3 {
        // A clone of the same connection is the same link.
        let again = [bind(a(), 1, &conn.clone()), other.binding.clone()];
        assert_eq!(
            rig.reconcile(&again, &[a(), b()], &[]),
            Reconciled::default()
        );
    }
    assert_eq!(rig.revision(&a()), revision);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    assert_eq!(link.sent(), vec![READ]);
    other.assert_untouched(&rig);
    rig.assert_idle(&[&link, &other.link]).await;
    assert_clean(&[&link, &other.link]);
}

#[tokio::test(start_paused = true)]
async fn a_different_link_under_the_number_in_use_cuts_the_owner_off() {
    // A new link object with the same fingerprint, then the same link object
    // under another fingerprint: neither is the link the number was given to.
    for same_link in [false, true] {
        let mut rig = Rig::new();
        let other = Other::new();
        let link = Link::new();
        link.answer(starters());
        let bindings = [bind(a(), 1, &link.conn("paired-a")), other.binding.clone()];
        rig.reconcile(&bindings, &[a(), b()], &[]);
        // B's answer is handled; A's stays queued while its link changes.
        let first = rig.event().await;
        let second = rig.event().await;
        let (queued, b_answer) = if owner_of(&first) == &a() {
            (first, second)
        } else {
            (second, first)
        };
        assert!(rig.handle(b_answer));
        let replacement = Link::new();
        let conn = if same_link {
            link.conn("paired-a-elsewhere")
        } else {
            replacement.conn("paired-a")
        };
        assert_eq!(
            offer(&mut rig, &other, &[bind(a(), 1, &conn)]),
            refused(true)
        );
        assert!(!rig.handle(queued));
        assert_eq!(rig.choices(&a()), None);
        assert_eq!(rig.status(&a()), PersonaStatus::NotRequested);
        // The number stays refused, whichever link comes with it.
        assert_eq!(
            offer(&mut rig, &other, &[bind(a(), 1, &conn)]),
            refused(false)
        );
        let original = bind(a(), 1, &link.conn("paired-a"));
        assert_eq!(offer(&mut rig, &other, &[original]), refused(false));
        assert_eq!(link.sent(), vec![READ]);
        assert_eq!(replacement.sent(), Vec::<String>::new());
        other.assert_untouched(&rig);
        assert_clean(&[&link, &replacement]);
        recover(&mut rig, &other, 2).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_skipped_number_is_a_new_link() {
    let mut rig = Rig::new();
    let other = Other::new();
    let first = both_ready(&mut rig, &other, 1).await;
    let revision = rig.revision(&a());
    let third = Link::new();
    third.answer(stored());
    let result = offer(&mut rig, &other, &[bind(a(), 3, &third.conn("paired-a"))]);
    assert_eq!(result, changed());
    // The new link reads the choices again, and only on the new link.
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    assert!(rig.revision(&a()) > revision);
    assert_eq!(rig.first_slot(&a()), "@example/session-custom");
    assert_eq!(first.sent(), vec![READ]);
    assert_eq!(third.sent(), vec![READ]);
    other.assert_untouched(&rig);
    rig.assert_idle(&[&first, &third, &other.link]).await;
    assert_clean(&[&first, &third, &other.link]);
}

#[tokio::test(start_paused = true)]
async fn an_older_or_lost_number_is_refused() {
    // 1, 3, then 1 again with its own link; and 1, 3, then 2.
    for replayed in [1, 2] {
        let mut rig = Rig::new();
        let other = Other::new();
        let first = both_ready(&mut rig, &other, 1).await;
        let third = Link::new();
        third.answer(starters());
        offer(&mut rig, &other, &[bind(a(), 3, &third.conn("paired-a"))]);
        assert!(rig.deliver().await);
        let old = if replayed == 1 {
            first.clone()
        } else {
            Link::new()
        };
        let entry = bind(a(), replayed, &old.conn("paired-a"));
        assert_eq!(
            offer(&mut rig, &other, std::slice::from_ref(&entry)),
            refused(true)
        );
        assert_cut_off(&rig);
        assert_eq!(offer(&mut rig, &other, &[entry]), refused(false));
        // 3 was lost with the refusal, so it cannot come back either.
        let lost = bind(a(), 3, &third.conn("paired-a"));
        assert_eq!(offer(&mut rig, &other, &[lost]), refused(false));
        let expected = if replayed == 1 { vec![READ] } else { vec![] };
        assert_eq!(old.sent(), expected);
        assert_eq!(first.sent(), vec![READ]);
        assert_eq!(third.sent(), vec![READ]);
        other.assert_untouched(&rig);
        assert_clean(&[&first, &third, &old]);
        recover(&mut rig, &other, 7).await;
    }
}

#[tokio::test(start_paused = true)]
async fn two_links_for_one_owner_raise_its_number_and_are_refused() {
    let mut rig = Rig::new();
    let other = Other::new();
    let first = both_ready(&mut rig, &other, 1).await;
    let links: Vec<_> = (0..3).map(|_| Link::new()).collect();
    let entry = |generation: u64| {
        bind(
            a(),
            generation,
            &links[generation as usize - 4].conn("paired-a"),
        )
    };
    assert_eq!(
        offer(&mut rig, &other, &[entry(4), entry(6)]),
        refused(true)
    );
    assert_cut_off(&rig);
    // Every number up to the highest supplied stays refused.
    for generation in [4, 5, 6] {
        assert_eq!(
            offer(&mut rig, &other, &[entry(generation)]),
            refused(false)
        );
    }
    for link in &links {
        assert_eq!(link.sent(), Vec::<String>::new());
    }
    assert_eq!(first.sent(), vec![READ]);
    other.assert_untouched(&rig);
    assert_clean(&[&first, &links[0], &links[1], &links[2]]);
    recover(&mut rig, &other, 7).await;
}

#[tokio::test(start_paused = true)]
async fn a_new_owner_supplied_twice_is_refused_without_a_change() {
    let mut rig = Rig::new();
    let links: Vec<_> = (0..2).map(|_| Link::new()).collect();
    let entry = |generation: u64| {
        bind(
            a(),
            generation,
            &links[generation as usize - 1].conn("paired-a"),
        )
    };
    // Nothing was connected, so nothing a window shows has changed.
    assert_eq!(
        rig.reconcile(&[entry(1), entry(2)], &[a()], &[]),
        refused(false)
    );
    assert_eq!(rig.reconcile(&[entry(2)], &[a()], &[]), refused(false));
    assert_eq!(rig.status(&a()), PersonaStatus::NotRequested);
    assert_eq!(rig.choices(&a()), None);
    rig.assert_idle(&[&links[0], &links[1]]).await;
    for link in &links {
        assert_eq!(link.sent(), Vec::<String>::new());
    }
    assert_clean(&[&links[0], &links[1]]);
    let third = Link::new();
    third.answer(starters());
    let recovered = [bind(a(), 3, &third.conn("paired-a"))];
    assert_eq!(rig.reconcile(&recovered, &[a()], &[]), changed());
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    assert_eq!(third.sent(), vec![READ]);
    assert_clean(&[&third]);
}

#[tokio::test(start_paused = true)]
async fn an_absent_owner_loses_its_link_and_keeps_its_number() {
    let mut rig = Rig::new();
    let other = Other::new();
    let link = Link::new();
    let release = link.hold();
    let conn = link.conn("paired-a");
    let bindings = [bind(a(), 2, &conn), other.binding.clone()];
    rig.reconcile(&bindings, &[a(), b()], &[]);
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    let result = rig.reconcile(std::slice::from_ref(&other.binding), &[a(), b()], &[]);
    assert_eq!(result, changed());
    settle().await;
    // The read on its way was stopped with the link.
    assert!(release.is_closed());
    assert_eq!(rig.status(&a()), PersonaStatus::NotRequested);
    assert_eq!(
        offer(&mut rig, &other, &[bind(a(), 2, &conn)]),
        refused(false)
    );
    assert_eq!(link.sent(), vec![READ]);
    other.assert_untouched(&rig);
    assert_clean(&[&link]);
    recover(&mut rig, &other, 3).await;
}
