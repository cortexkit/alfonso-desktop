use alfonso_core::sign_ins::connect_github::is_github_key;
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::github::{self, AccountType, Read};
use serde_json::json;

use super::*;
use crate::dialog::{Dialog, details, own_bot as sheet};
use crate::state::WindowId;

pub(super) fn key(s: &App) -> bool {
    s.panes
        .sign_ins
        .vault
        .rows()
        .is_some_and(|rows| rows.iter().any(is_github_key))
}

pub(super) fn computer(s: &App, agent: &str) -> Option<String> {
    match s.data.shown_source(agent) {
        ShownSource::Paired(holder) => holder.name,
        ShownSource::Unavailable(_) => s.data.place_of(agent)?.holder_name.clone(),
        ShownSource::Local => None,
    }
}

pub(crate) fn opened(s: &mut App, agent: &str, window: WindowId) {
    if live(s) && local(s, agent) && !read(s, agent) {
        s.own_bot.opening.insert(window, agent.into());
    }
}

fn read(s: &mut App, agent: &str) -> bool {
    #[cfg(test)]
    if s.own_bot.playback.is_some() {
        let number = s.own_bot.next();
        s.own_bot.reads.insert(agent.into(), number);
        s.own_bot
            .playback
            .as_mut()
            .unwrap()
            .reads
            .push(agent.into());
        return true;
    }
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let Some(conn) = live.here_conn() else {
        return false;
    };
    let runtime = live.runtime.handle().clone();
    let out = Out(s.own_bot.send.clone(), live.poll_waker());
    let number = s.own_bot.next();
    let agent = agent.to_owned();
    s.own_bot.reads.insert(agent.clone(), number);
    runtime.spawn(async move {
        let reply = conn
            .call(
                Op::GithubBot,
                &json!({"agent_id":agent}),
                alfonso_core::wire::call_options(),
            )
            .await;
        out.send(&agent, number, Change::Read(wire::reply(reply)));
    });
    true
}

pub(crate) fn question(s: &mut App) {
    if !live(s) {
        return;
    }
    let Some(live) = s.live.as_ref() else { return };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let runtime = live.runtime.handle().clone();
    let out = Out(s.own_bot.send.clone(), live.poll_waker());
    let number = s.own_bot.next();
    s.own_bot.accounts_read = number;
    s.own_bot.accounts_pending = None;
    runtime.spawn(async move {
        let mut accounts = rules::Accounts::default();
        if let Read::Listed(rows) = github::read_installations(&consumer).await {
            for row in rows {
                let Some(login) =
                    rules::login(&row.account_login).filter(|login| login == &row.account_login)
                else {
                    continue;
                };
                match row.account_type {
                    AccountType::User if accounts.own.is_none() => accounts.own = Some(login),
                    AccountType::User => {}
                    AccountType::Organization => accounts.organizations.push(login),
                }
            }
        }
        out.send("", number, Change::Accounts(accounts));
    });
}

pub(super) fn take(s: &mut App, agent: &str, answer: Option<wire::Bot>) -> bool {
    if !local(s, agent) {
        return false;
    }
    let key = key(s);
    let computer = computer(s, agent);
    edit(s, agent, |bot| {
        if let Some(slug) = answer.as_ref().and_then(|row| row.slug.as_ref()) {
            if bot.login.as_ref().is_some_and(|login| login != slug) {
                bot.notices = None;
                bot.notice_issue = None;
            }
            if bot.run.is_none() || bot.run_slug.as_ref().is_none_or(|held| held == slug) {
                bot.login = Some(slug.clone());
            }
        }
        bot.standing = answer
            .as_ref()
            .and_then(|row| Standing::from_connection(row, key, computer.as_deref(), bot.notices));
        bot.connection = answer;
    })
}

fn follow(s: &mut App, agent: &str) -> bool {
    let card = s
        .data
        .own_bots
        .bots
        .get(agent)
        .and_then(|bot| super::card(s, agent, bot))
        .is_some();
    let running = running(s, agent);
    edit(s, agent, |bot| {
        let Some(run) = &mut bot.run else { return };
        run.request = card;
        if run.end.is_some() || run.at != Step::Allow || running {
            return;
        }
        let Some(row) = &bot.connection else { return };
        if row.slug != bot.run_slug || row.slug.is_none() {
            return;
        }
        match row.state {
            wire::State::Ready { .. } => run.at = Step::Ready,
            wire::State::NoRepository
                if !row.refused.is_empty()
                    && row.refused.iter().all(|repo| repo.code == "declined") =>
            {
                run.end = Some(End::new("approval_declined"));
            }
            wire::State::NoRepository => run.end = Some(End::new("no_repositories_in_projects")),
            _ => {}
        }
    })
}

fn shown_steps(s: &App) -> HashSet<String> {
    s.windows
        .ids()
        .into_iter()
        .filter_map(|window| sheet::shown_agent(s, window, true))
        .filter(|agent| local(s, agent))
        .filter(|agent| {
            s.data
                .own_bots
                .bots
                .get(*agent)
                .and_then(|bot| bot.run.as_ref())
                .is_some_and(|run| run.at >= Step::Repositories)
        })
        .map(str::to_owned)
        .collect()
}

/// A window only gets a timer while it displays the steps that need reads.
/// Closing the last sheet for that agent cancels the outstanding wake.
fn time_reads(s: &mut App, showing: &HashSet<String>) {
    let now = crate::gate::now(s);
    s.own_bot.due.retain(|agent, _| showing.contains(agent));
    for agent in showing {
        if let Some(due) = s.own_bot.due.get(agent) {
            if due.0 > now {
                continue;
            }
            read(s, agent);
        }
        if let Some(live) = s.live.as_ref() {
            let wake = live.poll_waker();
            let task = live.runtime.spawn(async move {
                tokio::time::sleep(EVERY).await;
                wake();
            });
            s.own_bot
                .due
                .insert(agent.clone(), Due(now + EVERY, Some(task)));
        }
        #[cfg(test)]
        if s.own_bot.playback.is_some() {
            s.own_bot.due.insert(agent.clone(), Due(now + EVERY, None));
        }
    }
}

fn pending_openings(s: &mut App) {
    let old = std::mem::take(&mut s.own_bot.opening);
    for (window, agent) in old {
        if s.windows.has(window)
            && details::held_agents(s, window).contains(&agent.as_str())
            && local(s, &agent)
            && !read(s, &agent)
        {
            s.own_bot.opening.insert(window, agent);
        }
    }
}

fn auto_open(s: &mut App, tx: &mut Tx) -> bool {
    let window = tx.window_key();
    if !*s.windows.get(window).window_active {
        return false;
    }
    let Some(agent) = sheet::shown_agent(s, window, false)
        .filter(|agent| local(s, agent))
        .map(str::to_owned)
    else {
        return false;
    };
    let Some(bot) = s.data.own_bots.bots.get(&agent) else {
        return false;
    };
    if !bot
        .run
        .as_ref()
        .is_some_and(|run| run.at == Step::Allow && run.end.is_none())
    {
        return false;
    }
    let Some(id) = super::card(s, &agent, bot) else {
        return false;
    };
    let key = (agent, id.clone());
    if s.own_bot.auto_opened.contains(&key)
        || s.window_holding_dialog(|dialog| matches!(dialog, Dialog::Ask(ask) if ask.id == id))
            .is_some()
    {
        return false;
    }
    if crate::panes::ask_dialog::open_from_view_over(s, &id, tx) {
        s.own_bot.auto_opened.insert(key);
        true
    } else {
        false
    }
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    pending_openings(s);
    let mut changed = false;
    let key = key(s);
    let needs_key: Vec<_> = s
        .data
        .own_bots
        .bots
        .iter()
        .filter_map(|(agent, bot)| match bot.standing {
            Some(Standing::NoBot { key: was }) if was != key => Some(agent.clone()),
            _ => None,
        })
        .collect();
    for agent in needs_key {
        changed |= edit(s, &agent, |bot| {
            bot.standing = Some(Standing::NoBot { key })
        });
    }
    if s.own_bot.accounts_pending.is_some()
        && !s.windows.ids().into_iter().any(|window| {
            sheet::shown_agent(s, window, true)
                .and_then(|agent| s.data.own_bots.bots.get(agent))
                .is_some_and(|bot| bot.run.is_none() && bot.question.has_pick())
        })
    {
        let accounts = s
            .own_bot
            .accounts_pending
            .take()
            .expect("there is an answer");
        if s.data.own_bots.accounts != accounts {
            s.data.own_bots.accounts = accounts;
            changed = true;
        }
    }
    let showing = shown_steps(s);
    time_reads(s, &showing);
    for agent in &showing {
        changed |= follow(s, agent);
    }
    changed | auto_open(s, tx)
}

pub(crate) fn elsewhere(s: &App, agent: &str) -> Option<Standing> {
    (!s.sample() && s.data.shown_source(agent) != ShownSource::Local).then(|| Standing::Elsewhere {
        computer: computer(s, agent).unwrap_or_default(),
    })
}
