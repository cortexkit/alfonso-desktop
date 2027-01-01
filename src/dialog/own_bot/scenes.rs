//! Pictures of a Fonso's own GitHub bot: the row in its details in each of
//! its states, the question, the steps, and the ends without a bot. Each
//! fills what the app holds and opens the page as a press on the row does.

use alfonso_core::panes::details_dialog::window::Part;
use alfonso_core::panes::own_bot::{
    self as rules, Accounts, Bot, End, Pick, Run, Standing, Step, Work,
};
use rune::Tx;

use crate::Scene;
use crate::dialog::details;
use crate::state::App;

const NAME: &str = "Mira";
const BOT: &str = "mira-alfonso";
/// GitHub gives a bot at most 34 characters, and an organization 39.
const LONG_BOT: &str = "a-fonso-with-a-very-long-n-alfonso";
const LONG_ORGANIZATION: &str = "an-organization-with-the-longest-name-1";

pub(crate) const SCENES: &[Scene] = &[
    ("own-bot-row-key", |s| row(s, Standing::NoBot { key: true })),
    ("own-bot-row-no-key", |s| {
        row(s, Standing::NoBot { key: false });
    }),
    ("own-bot-row-setting-up", |s| {
        row(s, Standing::NoBot { key: false });
        hold(s, |bot| {
            bot.work = Some(Work::Setup);
            bot.run = Some(Run::new());
            bot.page_open = true;
        });
    }),
    ("own-bot-row-unfinished", |s| row(s, Standing::Unfinished)),
    ("own-bot-row-waiting", |s| row(s, Standing::Waiting)),
    ("own-bot-row-ready", |s| row(s, writes())),
    ("own-bot-row-nowhere", |s| {
        row(s, Standing::NoneInProjects { login: BOT.into() });
    }),
    ("own-bot-row-unheard", |s| {
        row(s, Standing::Unheard { login: BOT.into() });
    }),
    ("own-bot-row-retry-notices", |s| {
        row(s, Standing::Unheard { login: BOT.into() });
        hold(s, |bot| {
            bot.notice_issue = Some(rules::NoticeIssue::Refused("relay_unavailable".into()))
        });
    }),
    ("own-bot-row-retry-update", |s| {
        row(s, Standing::Unheard { login: BOT.into() });
        hold(s, |bot| {
            bot.notice_issue = Some(rules::NoticeIssue::NeedsUpdate {
                last: "relay_unavailable".into(),
            })
        });
    }),
    ("own-bot-row-elsewhere", |s| {
        let computer = "studio".into();
        row(s, Standing::Elsewhere { computer });
    }),
    ("own-bot-row-disabled", |s| row(s, Standing::Disabled)),
    ("own-bot-row-moving", |s| row(s, Standing::Moving)),
    ("own-bot-row-long", |s| {
        long(s, |bot| {
            let login = LONG_BOT.into();
            bot.standing = Some(Standing::Unheard { login });
        });
    }),
    ("own-bot-question", |s| question(s, &[], |_| {})),
    ("own-bot-question-organization", |s| {
        question(s, &["acme"], |_| {});
    }),
    ("own-bot-question-typed", |s| {
        question(s, &["acme"], |bot| {
            bot.question.pick(Pick::Typed);
            bot.question.typed = "studio".into();
        });
    }),
    ("own-bot-question-mistyped", |s| {
        question(s, &["acme"], |bot| {
            bot.question.pick(Pick::Typed);
            bot.question.typed = "the studio".into();
        });
    }),
    ("own-bot-question-long", |s| {
        long(s, |bot| {
            bot.question.pick(Pick::Known(LONG_ORGANIZATION.into()));
        });
        accounts(s, &[LONG_ORGANIZATION, "acme"]);
        open(s);
    }),
    ("own-bot-step-create", |s| run(s, Run::at(Step::Create))),
    ("own-bot-step-repositories", |s| {
        run(s, Run::at(Step::Repositories));
    }),
    ("own-bot-step-allow-soon", |s| run(s, Run::at(Step::Allow))),
    ("own-bot-step-allow", |s| {
        let mut waiting = Run::at(Step::Allow);
        waiting.request = true;
        run(s, waiting);
    }),
    ("own-bot-step-ready", |s| {
        run(s, Run::at(Step::Ready));
        hold(s, |bot| bot.standing = Some(writes()));
    }),
    ("own-bot-end-too-long", |s| {
        end(s, Step::Create, "github_app_code_invalid");
    }),
    ("own-bot-end-no-repositories", |s| {
        end(s, Step::Repositories, "install_not_finished");
    }),
    ("own-bot-end-not-known", |s| {
        end(s, Step::Create, "github_app_conversion_unknown");
    }),
    ("own-bot-end-create-not-finished", |s| {
        end(s, Step::Create, "create_not_finished");
    }),
    ("own-bot-end-elsewhere", |s| {
        end(s, Step::Create, "agent_held_elsewhere");
    }),
    ("own-bot-end-exists", |s| {
        end(s, Step::Create, "github_app_agent_exists");
    }),
    ("own-bot-end-unsaved", |s| {
        end(s, Step::Create, "github_app_unsaved");
    }),
    ("own-bot-end-accounts", |s| {
        end(s, Step::Repositories, "multiple_installations");
    }),
    ("own-bot-end-declined", |s| {
        end(s, Step::Allow, "approval_declined");
    }),
    ("own-bot-end-vault", |s| {
        end(s, Step::Allow, "vault_unavailable");
    }),
    ("own-bot-end-other", |s| {
        run(s, Run::at(Step::Allow));
        hold(s, |bot| {
            let end =
                End::new("github_app_failed").with_message("The vault couldn’t finish the setup.");
            bot.run.as_mut().expect("the sheet shows the steps").end = Some(end);
        });
    }),
    ("own-bot-end-notices-full", |s| {
        end(s, Step::Allow, "relay_slot_limit")
    }),
    ("own-bot-end-old-vault", |s| {
        end(s, Step::Repositories, "continue_needs_update")
    }),
    ("own-bot-end-missing", |s| {
        end(s, Step::Repositories, "not_found")
    }),
    ("own-bot-end-long", |s| {
        long(s, |bot| bot.run = Some(Run::new()));
        open(s);
        ended(s, Step::Create, "github_app_conversion_unknown");
    }),
    ("own-bot-step-create-long", |s| {
        long(s, |bot| bot.run = Some(Run::new()));
        open(s);
    }),
];

fn writes() -> Standing {
    Standing::Ready {
        login: BOT.into(),
        repositories: Some(3),
    }
}

/// The Fonso whose details a scene has open.
fn agent(s: &App) -> String {
    let window = s.windows.first_id();
    details::held_agents(s, window)
        .first()
        .map(|&agent| agent.to_owned())
        .expect("the scene opened the details")
}

fn hold(s: &mut App, change: impl FnOnce(&mut Bot)) {
    let agent = agent(s);
    change(s.data.own_bots.bots.entry(agent).or_default());
}

fn accounts(s: &mut App, organizations: &[&str]) {
    s.data.own_bots.accounts = Accounts {
        own: Some("ada-example".into()),
        organizations: organizations.iter().map(|&one| one.to_owned()).collect(),
    };
}

/// Mira's details at GitHub, with the row standing so.
fn row(s: &mut App, standing: Standing) {
    details::scenes::start(s, false, false);
    let id = agent(s);
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.name = NAME.into();
    }
    accounts(s, &[]);
    hold(s, |bot| {
        bot.standing = Some(standing);
        bot.login = Some(BOT.into());
    });
    details::window::show(s, Part::GitHub, &mut Tx::default());
}

/// The details of a Fonso whose names are as long as they can be.
fn long(s: &mut App, change: impl FnOnce(&mut Bot)) {
    details::scenes::start(s, false, true);
    accounts(s, &[]);
    hold(s, |bot| {
        bot.standing = Some(Standing::NoBot { key: true });
        bot.login = Some(LONG_BOT.into());
        change(bot);
    });
    details::window::show(s, Part::GitHub, &mut Tx::default());
}

pub(super) fn open(s: &mut App) {
    details::window::show(s, Part::GitHub, &mut Tx::default());
    details::window::open_bot(s, &mut Tx::default());
}

fn question(s: &mut App, organizations: &[&str], change: impl FnOnce(&mut Bot)) {
    row(s, Standing::NoBot { key: true });
    accounts(s, organizations);
    hold(s, change);
    open(s);
}

/// The sheet with `run`, which got there while the sheet was open: one that
/// opens on a run with nothing left to do asks the question again.
fn run(s: &mut App, run: Run) {
    row(s, Standing::NoBot { key: true });
    hold(s, |bot| bot.run = Some(Run::new()));
    open(s);
    hold(s, |bot| bot.run = Some(run));
}

fn end(s: &mut App, at: Step, code: &str) {
    run(s, Run::at(at));
    ended(s, at, code);
}

fn ended(s: &mut App, at: Step, code: &str) {
    let mut run = Run::at(at);
    let mut end = End::new(code);
    end.computer = Some("studio".into());
    run.end = Some(end);
    hold(s, |bot| bot.run = Some(run));
}
