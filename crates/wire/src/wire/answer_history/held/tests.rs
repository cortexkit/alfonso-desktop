use super::super::tests::recorded;
use super::super::{AnsweredBy, Subject};
use super::*;

const HERE: At = None;

fn studio() -> At {
    Some("studio".into())
}

fn entry(id: &str, at: i64) -> Entry {
    Entry {
        id: id.into(),
        answered_at_ms: at,
        kind: "consent".into(),
        subject: Subject::default(),
        about: Vec::new(),
        summary: format!("Summary of {id}"),
        prompt: String::new(),
        service: None,
        facts: Vec::new(),
        details: Vec::new(),
        refused: Vec::new(),
        answer: "Allowed once".into(),
        answer_label: None,
        standing: false,
        picked: Vec::new(),
        answered_by: AnsweredBy::default(),
        shortened: false,
    }
}

/// A page of answers `prefix` and their time, with the cursor `next`.
fn page(prefix: &str, times: &[i64], next: Option<&str>) -> Page {
    Page {
        entries: times
            .iter()
            .map(|at| entry(&format!("{prefix}{at}"), *at))
            .collect(),
        next_before: next.map(str::to_owned),
        names: BTreeMap::new(),
    }
}

struct Bench {
    histories: Histories,
    query: Query,
    now: Instant,
}

impl Bench {
    fn new(computers: &[(At, Standing)]) -> Self {
        let mut bench = Self {
            histories: Histories::default(),
            query: Query::default(),
            now: Instant::now(),
        };
        bench.stand(computers);
        bench
    }

    fn stand(&mut self, computers: &[(At, Standing)]) -> bool {
        let computers = computers.iter().cloned().collect();
        self.histories
            .demand([self.query.clone()].into(), &computers)
    }

    /// The reads that go out, while the list's end is near when `older`.
    fn starts(&mut self, older: bool) -> Vec<Start> {
        let older = older.then(|| self.query.clone()).into_iter().collect();
        self.histories.starts(&older, self.now)
    }

    /// The one read that goes out.
    fn start(&mut self, older: bool) -> Start {
        let mut starts = self.starts(older);
        assert_eq!(starts.len(), 1, "{starts:?}");
        starts.remove(0)
    }

    fn land(&mut self, start: &Start, page: Page) -> bool {
        self.histories.landed(start, Ok(page), self.now)
    }

    fn fail(&mut self, start: &Start) {
        let failed = Err(Failure::Failed("It didn't answer.".into()));
        self.histories.landed(start, failed, self.now);
    }

    fn list(&self) -> &List {
        self.histories.list(&self.query).unwrap()
    }

    fn ids(&self) -> Vec<&str> {
        let shown = self.list().shown();
        shown.into_iter().map(|(_, e)| e.id.as_str()).collect()
    }
}

const ONE: Standing = Standing::Offered(1);

#[test]
fn a_page_end_of_one_computer_never_hides_newer_answers_of_another() {
    let mut bench = Bench::new(&[(HERE, ONE), (studio(), ONE)]);
    let starts = bench.starts(false);
    assert_eq!(starts.len(), 2);
    bench.land(&starts[0], page("h", &[100, 90, 80], Some("h80")));
    bench.land(&starts[1], page("s", &[95, 40], Some("s40")));
    // This computer has said everything down to 80. Whether it has more
    // between 80 and 40 isn't known, so 40 waits.
    assert_eq!(bench.ids(), ["h100", "s95", "h90", "h80"]);

    let older = bench.start(true);
    assert_eq!((&older.at, older.before.as_deref()), (&HERE, Some("h80")));
    assert!(bench.list().reading_older());
    assert!(bench.starts(true).is_empty(), "one read at a time");
    bench.land(&older, page("h", &[70, 30], Some("h30")));
    // Now the other computer is the one known least far down.
    assert_eq!(bench.ids(), ["h100", "s95", "h90", "h80", "h70", "s40"]);
    let older = bench.start(true);
    assert_eq!(
        (&older.at, older.before.as_deref()),
        (&studio(), Some("s40"))
    );
    bench.land(&older, page("s", &[20], None));
    assert_eq!(bench.ids().last(), Some(&"h30"));
    let older = bench.start(true);
    bench.land(&older, page("h", &[], None));
    assert_eq!(bench.ids().last(), Some(&"s20"));
    assert!(bench.starts(true).is_empty(), "both have said everything");
}

#[test]
fn answers_of_one_time_stand_still_across_a_page_end() {
    let mut bench = Bench::new(&[(HERE, ONE), (studio(), ONE)]);
    let starts = bench.starts(false);
    bench.land(&starts[0], page("h", &[90, 80], Some("h80")));
    bench.land(&starts[1], page("s", &[80, 80], None));
    // This computer's own answers of that time stand first, and more of
    // them may follow, so the other's wait.
    assert_eq!(bench.ids(), ["h90", "h80"]);
    let older = bench.start(true);
    let mut more = page("h", &[80, 10], None);
    more.entries[0].id = "h80b".into();
    bench.land(&older, more);
    assert_eq!(bench.ids(), ["h90", "h80", "h80b", "s80", "h10"]);
}

#[test]
fn a_late_or_silent_computer_holds_nobody_back() {
    let mut bench = Bench::new(&[(HERE, ONE), (studio(), ONE)]);
    let starts = bench.starts(false);
    bench.land(&starts[0], page("h", &[100, 50], None));
    assert_eq!(
        bench.ids(),
        ["h100", "h50"],
        "without waiting for the other"
    );
    assert!(bench.land(&starts[1], page("s", &[70], None)));
    assert_eq!(
        bench.ids(),
        ["h100", "s70", "h50"],
        "its answers take their places"
    );

    bench.histories.refresh(&studio());
    let again = bench.start(false);
    bench.fail(&again);
    assert_eq!(
        bench.ids(),
        ["h100", "s70", "h50"],
        "the last good answers stay"
    );
    let (_, held) = bench.list().computers().nth(1).unwrap();
    assert!(held.failed().is_some() && held.answered());
    assert!(bench.starts(false).is_empty(), "not again at once");
    let wait = bench.histories.next_retry(bench.now).unwrap();
    bench.now += wait;
    assert_eq!(bench.start(false).at, studio());
}

#[test]
fn a_computer_that_fails_on_an_older_page_lets_the_others_go_on() {
    let mut bench = Bench::new(&[(HERE, ONE), (studio(), ONE)]);
    let starts = bench.starts(false);
    bench.land(&starts[0], page("h", &[100, 10], None));
    bench.land(&starts[1], page("s", &[90, 80], Some("s80")));
    assert_eq!(bench.ids(), ["h100", "s90", "s80"]);
    let older = bench.start(true);
    bench.fail(&older);
    assert_eq!(bench.ids(), ["h100", "s90", "s80", "h10"]);
    assert!(bench.histories.retry(&bench.query.clone()));
    assert_eq!(bench.start(false).before, None, "it begins with the newest");
}

#[test]
fn reading_again_with_the_same_answers_changes_nothing() {
    let mut bench = Bench::new(&[(HERE, ONE)]);
    let first = bench.start(false);
    bench.land(&first, recorded("first page"));
    let older = bench.start(true);
    assert_eq!(older.before.as_deref(), Some("h1.1799928000000.8"));
    bench.land(&older, recorded("next page"));
    let held = bench.list().computers().next().unwrap().1.clone();
    assert!(
        bench.starts(false).is_empty(),
        "nothing more until asked for"
    );

    bench.histories.refresh(&HERE);
    let again = bench.start(false);
    assert!(
        !bench.land(&again, recorded("first page")),
        "nothing to draw"
    );
    assert_eq!(bench.list().computers().next().unwrap().1, &held);
    assert_eq!(bench.list().count(), 8, "the older page stays");
}

#[test]
fn a_new_answer_stands_on_top_and_a_gap_starts_the_list_again() {
    let mut bench = Bench::new(&[(HERE, ONE)]);
    let first = bench.start(false);
    bench.land(&first, page("h", &[50, 40], Some("h40")));
    let older = bench.start(true);
    bench.land(&older, page("h", &[30], Some("h30")));
    bench.histories.refresh(&HERE);
    let again = bench.start(false);
    assert!(bench.land(&again, page("h", &[60, 50], Some("h50"))));
    assert_eq!(bench.ids(), ["h60", "h50", "h40", "h30"]);
    assert_eq!(bench.start(true).before.as_deref(), Some("h30"));

    let mut bench = Bench::new(&[(HERE, ONE)]);
    let first = bench.start(false);
    bench.land(&first, page("h", &[50, 40], Some("h40")));
    bench.histories.refresh(&HERE);
    let again = bench.start(false);
    bench.land(&again, page("h", &[90, 80], Some("h80")));
    assert_eq!(bench.ids(), ["h90", "h80"], "what lies between isn't known");
    assert_eq!(bench.start(true).before.as_deref(), Some("h80"));
}

#[test]
fn a_deleted_history_leaves_only_what_the_computer_still_lists() {
    let mut bench = Bench::new(&[(HERE, ONE)]);
    let first = bench.start(false);
    bench.land(&first, recorded("first page"));
    bench.histories.refresh(&HERE);
    let again = bench.start(false);
    bench.land(&again, recorded("the list after deleting"));
    assert_eq!(bench.ids(), ["hd_1800028800000_12"]);
    assert!(bench.starts(true).is_empty());
}

#[test]
fn nothing_is_asked_out_of_sight_or_of_a_computer_that_doesnt_offer_it() {
    let unready = [Standing::Unknown, Standing::Absent, Standing::Unreachable];
    for standing in unready {
        let mut bench = Bench::new(&[(HERE, ONE), (studio(), standing)]);
        assert_eq!(bench.start(true).at, HERE, "{standing:?}");
    }
    let mut histories = Histories::default();
    let computers: BTreeMap<_, _> = [(HERE, ONE)].into();
    let query = Query::default();
    assert!(!histories.demand(BTreeSet::new(), &computers));
    histories.refresh(&HERE);
    let older: BTreeSet<_> = [query.clone()].into();
    assert!(histories.starts(&older, Instant::now()).is_empty());

    // What was on its way when the list left sight is dropped, and the list
    // is read again when it comes back.
    histories.demand([query.clone()].into(), &computers);
    let start = histories.starts(&older, Instant::now()).remove(0);
    histories.demand(BTreeSet::new(), &computers);
    assert!(!histories.landed(&start, Ok(page("h", &[1], None)), Instant::now()));
    histories.demand([query].into(), &computers);
    assert_eq!(histories.starts(&older, Instant::now()).len(), 1);
}

#[test]
fn a_replaced_link_drops_its_late_answer_and_is_asked_again() {
    let mut bench = Bench::new(&[(HERE, ONE)]);
    let lost = bench.start(false);
    bench.stand(&[(HERE, Standing::Unreachable)]);
    assert!(!bench.land(&lost, page("h", &[1], None)));
    assert!(bench.starts(false).is_empty());
    bench.stand(&[(HERE, Standing::Offered(2))]);
    let again = bench.start(false);
    bench.land(&again, page("h", &[2], None));
    assert!(
        !bench.stand(&[(HERE, Standing::Offered(3))]),
        "another number for the link looks the same"
    );
    assert_eq!(bench.ids(), ["h2"]);
    assert_eq!(bench.start(false).before, None);
}

#[test]
fn a_computer_that_stops_keeping_one_leaves_the_list_and_an_unpaired_one_goes() {
    let mut bench = Bench::new(&[(HERE, ONE), (studio(), ONE)]);
    for start in bench.starts(false) {
        let prefix = if start.at.is_none() { "h" } else { "s" };
        bench.land(&start, page(prefix, &[10], None));
    }
    bench.stand(&[(HERE, ONE), (studio(), Standing::Absent)]);
    assert_eq!(bench.ids(), ["h10"]);
    assert!(bench.list().computers().nth(1).unwrap().1.needs_update());
    assert!(bench.stand(&[(HERE, ONE)]));
    assert_eq!(bench.list().computers().count(), 1);
}

#[test]
fn a_page_with_nothing_readable_is_passed_over() {
    let mut bench = Bench::new(&[(HERE, ONE)]);
    let first = bench.start(false);
    bench.land(&first, page("h", &[], Some("further")));
    let older = bench.start(false);
    assert_eq!(older.before.as_deref(), Some("further"));
}

#[test]
fn a_page_that_leads_back_to_itself_isnt_asked_for_again() {
    let mut bench = Bench::new(&[(HERE, ONE)]);
    let first = bench.start(false);
    bench.land(&first, page("h", &[50, 40], Some("h40")));
    let older = bench.start(true);
    bench.land(&older, page("h", &[50, 40], Some("h40")));
    assert_eq!(bench.ids(), ["h50", "h40"]);
    assert!(bench.starts(true).is_empty());
}

#[test]
fn memory_holds_a_bounded_number_of_answers_and_lists() {
    let mut bench = Bench::new(&[(HERE, ONE)]);
    let mut at = 1_000_000;
    let mut start = bench.start(false);
    loop {
        let times: Vec<_> = (0..60).map(|i| at - i).collect();
        at -= 60;
        bench.land(&start, page("h", &times, Some(&format!("h{at}"))));
        match bench.starts(true).pop() {
            Some(next) => start = next,
            None => break,
        }
    }
    assert_eq!(bench.list().count(), MOST);
    assert!(bench.list().cut());

    let computers: BTreeMap<_, _> = [(HERE, ONE)].into();
    for agent in 0..20 {
        let query = Query {
            answered_by: None,
            agent: Some(agent.to_string()),
        };
        bench.histories.demand([query].into(), &computers);
    }
    assert_eq!(bench.histories.lists.len(), 1 + UNSEEN);
}
