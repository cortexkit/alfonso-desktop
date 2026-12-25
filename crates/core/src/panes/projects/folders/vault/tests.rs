use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::wire::Op;

const ME: &str = "ada";

fn account(id: u64, login: &str, kind: AccountType, contents_read: bool) -> Installation {
    Installation {
        installation_id: id,
        account_login: login.into(),
        account_type: kind,
        contents_read,
    }
}

fn accounts() -> Vec<Installation> {
    vec![
        account(1, "studio-labs", AccountType::Organization, true),
        account(2, "garden-dev", AccountType::User, true),
        account(3, "oak-studio", AccountType::Organization, false),
    ]
}

fn repo(full_name: &str, private: bool) -> Repository {
    Repository {
        full_name: full_name.into(),
        default_branch: "main".into(),
        private,
    }
}

fn page(rows: &[&str], cursor: Option<&str>) -> Page {
    Page {
        repositories: rows.iter().map(|row| repo(row, false)).collect(),
        cursor: cursor.map(str::to_owned),
    }
}

struct World {
    picker: Picker,
    cooldowns: Cooldowns,
    now: Instant,
}

impl World {
    fn new() -> Self {
        Self {
            picker: Picker::default(),
            cooldowns: Cooldowns::default(),
            now: Instant::now(),
        }
    }

    fn state(&self) -> State {
        self.picker.state(ME, &self.cooldowns, self.now)
    }

    fn next(&mut self) -> Option<Out> {
        self.picker.next_read(ME, &self.cooldowns)
    }

    fn check_again(&mut self) -> Option<Out> {
        self.picker.check_again(ME, &mut self.cooldowns, self.now)
    }

    fn more(&mut self) -> Option<Out> {
        self.picker.more(ME, &mut self.cooldowns, self.now)
    }

    fn accounts(&mut self, out: &Out, read: Read<Vec<Installation>>) -> bool {
        assert_eq!(out.call, Call::Accounts);
        self.picker
            .answer_accounts(out.ticket, read, ME, &mut self.cooldowns, self.now)
    }

    fn page(&mut self, out: &Out, read: Read<Page>) -> bool {
        self.picker
            .answer_repositories(out.ticket, read, ME, &mut self.cooldowns, self.now)
    }

    /// The accounts listed and `id` chosen, with its first page listed.
    fn listed(id: u64, first: Page) -> Self {
        let mut world = Self::new();
        let out = world.next().unwrap();
        assert!(world.accounts(&out, Read::Listed(accounts())));
        assert!(world.picker.choose_account(id));
        let out = world.next().unwrap();
        assert_eq!(
            out.call,
            Call::Repositories {
                installation_id: id,
                cursor: None
            }
        );
        assert!(world.page(&out, Read::Listed(first)));
        world
    }

    fn shown(&self) -> Vec<&str> {
        self.picker
            .repositories()
            .iter()
            .map(|row| row.full_name.as_str())
            .collect()
    }
}

fn limited(seconds: u64) -> Declined {
    Declined::RateLimited {
        retry_after: Duration::from_secs(seconds),
    }
}

#[test]
fn project_folders_github_reads_the_accounts_with_their_picker_off_and_lists_them() {
    let mut world = World::new();
    assert_eq!(world.state(), State::ReadingAccounts);
    assert_eq!(
        world.state().reading(),
        Some("Reading GitHub accounts\u{2026}")
    );
    assert!(!world.state().accounts_enabled());
    let out = world.next().unwrap();
    assert_eq!(out.call.request().op(), Op::GithubInstallations);
    assert_eq!(out.call.request().params(), &json!({}));
    assert_eq!(world.next(), None, "one read out at a time");
    assert_eq!(world.state(), State::ReadingAccounts);
    assert!(world.accounts(&out, Read::Listed(accounts())));
    assert_eq!(world.state(), State::ChooseAccount);
    assert!(world.state().accounts_enabled());
    let details: Vec<_> = world.picker.accounts().iter().map(account_detail).collect();
    assert_eq!(details, ["Organization", "Personal", "Needs permission"]);
    assert_eq!(
        world.next(),
        None,
        "nothing more until an account is chosen"
    );
}

#[test]
fn project_folders_github_reads_a_page_with_its_picker_off_and_shows_visibility() {
    let mut world = World::new();
    let out = world.next().unwrap();
    world.accounts(&out, Read::Listed(accounts()));
    assert!(world.picker.choose_account(1));
    assert_eq!(world.state(), State::ReadingRepositories);
    assert_eq!(
        world.state().reading(),
        Some("Reading repositories\u{2026}")
    );
    assert!(!world.state().repositories_enabled());
    let out = world.next().unwrap();
    assert_eq!(out.call.request().op(), Op::GithubInstallationRepositories);
    assert_eq!(out.call.request().params(), &json!({"installation_id": 1}));
    let listed = Page {
        repositories: vec![
            repo("studio-labs/garden", true),
            repo("studio-labs/seeds", false),
        ],
        cursor: None,
    };
    assert!(world.page(&out, Read::Listed(listed)));
    assert_eq!(world.state(), State::ChooseRepository);
    assert!(world.state().repositories_enabled());
    let words: Vec<_> = world.picker.repositories().iter().map(visibility).collect();
    assert_eq!(words, ["Private", "Public"]);
    assert!(
        !world.picker.more_offered(),
        "the last page returned no cursor"
    );
    assert!(world.picker.choose_repository("studio-labs/garden"));
    assert_eq!(world.state(), State::Chosen);
    assert_eq!(
        world.picker.chosen(),
        Some(NewSource::Github {
            installation_id: 1,
            repository: "studio-labs/garden".into()
        })
    );
}

#[test]
fn project_folders_github_maps_each_answer_to_its_state() {
    let cases = [
        (Read::Listed(Vec::new()), State::NoAccounts),
        (Read::Declined(Declined::SignInRequired), State::SignIn),
        (Read::Declined(Declined::Unavailable), State::Offline),
        (Read::Transport(Transport::NotTrusted), State::NotTrusted),
        (Read::Transport(Transport::Failed), State::AccountsFailed),
        (Read::Unreadable, State::AccountsFailed),
    ];
    for (read, state) in cases {
        let mut world = World::new();
        let out = world.next().unwrap();
        world.accounts(&out, read);
        assert_eq!(world.state(), state);
        assert_eq!(world.state().check_again(), Some(true), "{state:?}");
        assert!(world.state().note().is_some(), "{state:?}");
        assert_eq!(world.next(), None, "never read again on its own: {state:?}");
        let again = world.check_again().unwrap();
        assert_eq!(again.call, Call::Accounts, "{state:?}");
        assert_eq!(world.state(), State::ReadingAccounts);
    }
}

#[test]
fn project_folders_github_notices_have_their_titles() {
    let note = |state: State| state.note().unwrap();
    assert_eq!(
        note(State::AccountsFailed).title,
        "Couldn\u{2019}t read GitHub accounts."
    );
    assert_eq!(
        note(State::RepositoriesFailed).title,
        "Couldn\u{2019}t read repositories."
    );
    assert_eq!(
        note(State::NoAccounts).title,
        "No GitHub accounts connected"
    );
    assert_eq!(note(State::SignIn).title, "Sign in to CortexKit first");
    let offline = note(State::Offline);
    assert_eq!(offline.title, "GitHub repository access is off.");
    assert_eq!(
        offline.body.as_deref(),
        Some("For a public repository, choose Public HTTPS address under Start with.")
    );
    assert_eq!(
        note(State::NotTrusted).title,
        "CortexKit doesn\u{2019}t recognize this copy of Alfonso."
    );
    let access = note(State::Access {
        login: "oak-studio".into(),
    });
    assert_eq!(
        access.title,
        "The GitHub App can\u{2019}t read files in oak-studio."
    );
    let wait = note(State::Wait {
        words: "Check again in 1 minute".into(),
        ready: false,
        more: true,
    });
    assert_eq!(wait.title, "GitHub asked us to wait.");
    assert_eq!(
        wait.body.as_deref(),
        Some("Check again in 1 minute to see more repositories.")
    );
}

#[test]
fn project_folders_github_an_account_without_permission_shows_access_and_reads_no_repositories() {
    let mut world = World::new();
    let out = world.next().unwrap();
    world.accounts(&out, Read::Listed(accounts()));
    assert!(world.picker.choose_account(3));
    assert_eq!(
        world.state(),
        State::Access {
            login: "oak-studio".into()
        }
    );
    assert_eq!(world.next(), None);
    assert_eq!(world.picker.chosen(), None);
    // Check again reads the accounts, to see whether the permission came.
    let again = world.check_again().unwrap();
    assert_eq!(again.call, Call::Accounts);
    let mut granted = accounts();
    granted[2].contents_read = true;
    world.accounts(&again, Read::Listed(granted));
    assert_eq!(world.state(), State::ReadingRepositories);
    let first = world.next().unwrap();
    assert_eq!(
        first.call,
        Call::Repositories {
            installation_id: 3,
            cursor: None
        }
    );
}

#[test]
fn project_folders_github_pages_on_demand_with_each_cursor_on_its_own_account() {
    let mut world = World::listed(1, page(&["studio-labs/garden"], Some("c1")));
    assert!(world.picker.more_offered());
    assert_eq!(world.next(), None, "a further page only on demand");
    let more = world.more().unwrap();
    assert_eq!(
        more.call.request().params(),
        &json!({"installation_id": 1, "cursor": "c1"})
    );
    assert_eq!(
        world.shown(),
        ["studio-labs/garden"],
        "rows stay while reading"
    );
    assert!(world.page(
        &more,
        Read::Listed(page(&["studio-labs/seeds"], Some("c2")))
    ));
    assert_eq!(world.shown(), ["studio-labs/garden", "studio-labs/seeds"]);
    let last = world.more().unwrap();
    assert!(world.page(&last, Read::Listed(page(&["studio-labs/tools"], None))));
    assert!(!world.picker.more_offered());
    assert_eq!(world.more(), None);
    assert_eq!(world.shown().len(), 3);
}

#[test]
fn project_folders_github_the_account_changing_during_paging_drops_the_late_page() {
    let mut world = World::listed(1, page(&["studio-labs/garden"], Some("c1")));
    let more = world.more().unwrap();
    assert!(world.picker.choose_account(2));
    assert!(world.shown().is_empty(), "the rows went with the account");
    assert_eq!(world.picker.repository(), None);
    assert!(
        !world.picker.more_offered(),
        "the cursor stays with its account"
    );
    assert!(
        !world.page(&more, Read::Listed(page(&["studio-labs/seeds"], None))),
        "the late page is dropped"
    );
    assert!(world.shown().is_empty());
    let first = world.next().unwrap();
    assert_eq!(
        first.call,
        Call::Repositories {
            installation_id: 2,
            cursor: None
        }
    );
}

#[test]
fn project_folders_github_a_stale_choice_is_refused() {
    let mut world = World::listed(1, page(&["studio-labs/garden"], None));
    assert!(world.picker.choose_account(2));
    assert!(!world.picker.choose_repository("studio-labs/garden"));
    assert!(!world.picker.choose_account(9), "not listed");
    assert_eq!(world.picker.chosen(), None);
    world.picker.drop_all();
    assert!(
        !world.picker.choose_account(1),
        "nothing read since the drop"
    );
}

#[test]
fn project_folders_github_a_late_error_is_ignored() {
    let mut world = World::new();
    let first = world.next().unwrap();
    world.picker.drop_all();
    assert!(!world.accounts(&first, Read::Transport(Transport::Failed)));
    assert_eq!(world.state(), State::ReadingAccounts);
    let fresh = world.next().unwrap();
    assert!(!world.accounts(&first, Read::Unreadable), "still late");
    assert!(world.accounts(&fresh, Read::Listed(accounts())));
    assert_eq!(world.state(), State::ChooseAccount);
}

#[test]
fn project_folders_github_paging_stops_on_a_repeated_cursor_duplicate_rows_or_a_contradiction() {
    let stops = [
        page(&["studio-labs/seeds"], Some("c1")),
        page(&["studio-labs/seeds"], Some("c0")),
        page(&["studio-labs/garden"], Some("c2")),
        page(&[], Some("c2")),
    ];
    for stop in stops {
        let mut world = World::listed(1, page(&["studio-labs/garden"], Some("c0")));
        let more = world.more().unwrap();
        assert!(world.page(&more, Read::Listed(page(&["studio-labs/a"], Some("c1")))));
        let again = world.more().unwrap();
        assert!(world.page(&again, Read::Listed(stop)));
        assert_eq!(world.shown(), ["studio-labs/garden", "studio-labs/a"]);
        assert!(!world.picker.more_offered());
        assert_eq!(world.more(), None);
    }
}

#[test]
fn project_folders_github_a_failed_page_keeps_the_rows_and_check_again_repeats_it() {
    let mut world = World::listed(1, page(&["studio-labs/garden"], Some("c1")));
    let more = world.more().unwrap();
    assert!(world.page(&more, Read::Transport(Transport::Failed)));
    assert_eq!(world.state(), State::RepositoriesFailed);
    assert_eq!(world.shown(), ["studio-labs/garden"]);
    assert_eq!(world.next(), None);
    let again = world.check_again().unwrap();
    assert_eq!(again.call, more.call, "the same page, with the same cursor");
    assert_eq!(world.check_again(), None, "one read out");
}

#[test]
fn project_folders_github_a_wait_sends_nothing_before_or_at_its_deadline() {
    let mut world = World::new();
    let out = world.next().unwrap();
    world.accounts(&out, Read::Declined(limited(45)));
    let wait = |ready| State::Wait {
        words: "Check again in 45 seconds".into(),
        ready,
        more: false,
    };
    assert_eq!(world.state(), wait(false));
    assert_eq!(
        world.state().note().unwrap().body.as_deref(),
        Some("Check again in 45 seconds.")
    );
    assert_eq!(world.state().check_again(), Some(false));
    assert_eq!(world.check_again(), None, "Check again is off");
    assert_eq!(world.next(), None);
    let deadline = world.now + Duration::from_secs(45);
    assert_eq!(world.cooldowns.wake(world.now), Some(deadline));
    world.now = deadline;
    assert_eq!(world.state(), wait(true));
    assert_eq!(world.next(), None, "nothing at the deadline on its own");
    assert_eq!(world.cooldowns.wake(world.now), None, "one wake");
    let again = world.check_again().unwrap();
    assert_eq!(again.call, Call::Accounts);
    assert_eq!(world.check_again(), None, "exactly one read");
    assert_eq!(world.next(), None);
}

#[test]
fn project_folders_github_a_wait_outlasts_a_change_of_computer_and_reopening_the_form() {
    let mut world = World::new();
    let out = world.next().unwrap();
    world.accounts(&out, Read::Declined(limited(90)));
    world.picker.drop_all();
    assert_eq!(world.next(), None, "a change of computer reads nothing");
    assert!(matches!(world.state(), State::Wait { ready: false, .. }));
    // Reopened: a new form, the same owner's waits.
    world.picker = Picker::default();
    assert_eq!(world.next(), None);
    assert_eq!(
        world.state(),
        State::Wait {
            words: "Check again in 2 minutes".into(),
            ready: false,
            more: false,
        }
    );
    assert_eq!(world.check_again(), None);
    world.now += Duration::from_secs(90);
    assert_eq!(world.next(), None);
    assert_eq!(
        world.check_again().map(|out| out.call),
        Some(Call::Accounts)
    );
}

#[test]
fn project_folders_github_check_again_after_a_wait_revives_no_rows() {
    let mut world = World::listed(1, page(&["studio-labs/garden"], Some("c1")));
    let more = world.more().unwrap();
    world.page(&more, Read::Declined(limited(60)));
    assert_eq!(
        world.state(),
        State::Wait {
            words: "Check again in 1 minute".into(),
            ready: false,
            more: true,
        }
    );
    assert_eq!(world.shown(), ["studio-labs/garden"]);
    // Another account drops the rows; back on the first, its wait holds.
    assert!(world.picker.choose_account(2));
    assert!(world.picker.choose_account(1));
    assert!(world.shown().is_empty());
    assert_eq!(world.next(), None, "its wait holds every page of it");
    world.now += Duration::from_secs(60);
    assert_eq!(world.next(), None);
    let again = world.check_again().unwrap();
    assert_eq!(
        again.call,
        Call::Repositories {
            installation_id: 1,
            cursor: None
        },
        "the first page, not the dropped cursor"
    );
    assert!(
        world.shown().is_empty(),
        "no rows come back before the answer"
    );
}

#[test]
fn project_folders_github_add_reads_the_accounts_again_and_sends_only_when_unchanged() {
    let mut world = World::listed(1, page(&["studio-labs/garden"], None));
    assert!(world.picker.choose_repository("studio-labs/garden"));
    let out = world
        .picker
        .recheck(4, ME, &mut world.cooldowns, world.now)
        .unwrap();
    assert_eq!(out.call.request().op(), Op::GithubInstallations);
    assert!(world.picker.rechecking());
    assert_eq!(
        world.picker.recheck(4, ME, &mut world.cooldowns, world.now),
        None,
        "one recheck at a time"
    );
    let answer = world.picker.answer_recheck(
        out.ticket,
        Read::Listed(accounts()),
        4,
        ME,
        &mut world.cooldowns,
        world.now,
    );
    assert_eq!(
        answer,
        Rechecked::Send(NewSource::Github {
            installation_id: 1,
            repository: "studio-labs/garden".into()
        })
    );
    assert!(!world.picker.rechecking());
    let again = world
        .picker
        .recheck(4, ME, &mut world.cooldowns, world.now)
        .unwrap();
    let changed = world.picker.answer_recheck(
        again.ticket,
        Read::Listed(accounts()),
        5,
        ME,
        &mut world.cooldowns,
        world.now,
    );
    assert_eq!(changed, Rechecked::Changed, "the review moved");
    let late = world.picker.answer_recheck(
        again.ticket,
        Read::Listed(accounts()),
        5,
        ME,
        &mut world.cooldowns,
        world.now,
    );
    assert_eq!(late, Rechecked::Ignored);
}

#[test]
fn project_folders_github_permission_lost_before_add_sends_nothing_for_public_or_private() {
    for private in [false, true] {
        let mut world = World::listed(
            1,
            Page {
                repositories: vec![repo("studio-labs/garden", private)],
                cursor: None,
            },
        );
        assert!(world.picker.choose_repository("studio-labs/garden"));
        let out = world
            .picker
            .recheck(1, ME, &mut world.cooldowns, world.now)
            .unwrap();
        let mut lost = accounts();
        lost[0].contents_read = false;
        let answer = world.picker.answer_recheck(
            out.ticket,
            Read::Listed(lost),
            1,
            ME,
            &mut world.cooldowns,
            world.now,
        );
        assert_eq!(answer, Rechecked::Refused, "private: {private}");
        assert_eq!(
            world.state(),
            State::Access {
                login: "studio-labs".into()
            }
        );
        assert_eq!(world.picker.chosen(), None);
        assert!(world.shown().is_empty());
    }
}

#[test]
fn project_folders_github_add_sends_nothing_when_the_account_is_gone_or_github_is_off() {
    let cases = [
        (
            Read::Listed(vec![account(2, "garden-dev", AccountType::User, true)]),
            State::ChooseAccount,
        ),
        (Read::Declined(Declined::Unavailable), State::Offline),
        (Read::Declined(Declined::SignInRequired), State::SignIn),
        (Read::Transport(Transport::Failed), State::AccountsFailed),
    ];
    for (read, state) in cases {
        let mut world = World::listed(1, page(&["studio-labs/garden"], None));
        assert!(world.picker.choose_repository("studio-labs/garden"));
        let out = world
            .picker
            .recheck(1, ME, &mut world.cooldowns, world.now)
            .unwrap();
        let answer =
            world
                .picker
                .answer_recheck(out.ticket, read, 1, ME, &mut world.cooldowns, world.now);
        assert_eq!(answer, Rechecked::Refused, "{state:?}");
        assert_eq!(world.state(), state);
        assert_eq!(world.picker.chosen(), None, "{state:?}");
    }
}

#[test]
fn project_folders_github_add_waits_for_githubs_deadline_before_its_recheck() {
    let mut world = World::listed(1, page(&["studio-labs/garden"], None));
    assert!(world.picker.choose_repository("studio-labs/garden"));
    world
        .cooldowns
        .hold(Call::Accounts.key(ME), Duration::from_secs(30), world.now);
    assert_eq!(
        world.picker.recheck(1, ME, &mut world.cooldowns, world.now),
        None
    );
    world.now += Duration::from_secs(30);
    assert!(
        world
            .picker
            .recheck(1, ME, &mut world.cooldowns, world.now)
            .is_some()
    );
}

#[test]
fn project_folders_github_reads_the_same_local_vault_whatever_the_destination() {
    // The picker has no destination: a paired computer's form reads this
    // computer's vault with the very same requests, and a change of
    // computer only drops what was read.
    let mut world = World::listed(1, page(&["studio-labs/garden"], None));
    world.picker.drop_all();
    let out = world.next().unwrap();
    assert_eq!(out.call.request(), github::installations());
    world.accounts(&out, Read::Listed(accounts()));
    assert!(world.picker.choose_account(1));
    let first = world.next().unwrap();
    assert_eq!(
        first.call.request(),
        github::installation_repositories(1, None)
    );
}
#[test]
fn connect_github_switch_off_keeps_the_empty_vault_notice_and_retry() {
    let connection = crate::sign_ins::connect_github::State::NotConnected;
    assert!(
        State::NoAccounts
            .connection_offer(&connection, false)
            .is_none()
    );
    assert_eq!(
        State::NoAccounts.note().unwrap().title,
        "No GitHub accounts connected"
    );
    assert_eq!(State::NoAccounts.check_again(), Some(true));
    assert!(
        State::NoAccounts
            .connection_offer(&connection, true)
            .is_some()
    );
    assert!(
        State::ReadingAccounts
            .connection_offer(&connection, true)
            .is_none()
    );
    assert!(
        State::ChooseAccount
            .connection_offer(&connection, true)
            .is_none()
    );
}
