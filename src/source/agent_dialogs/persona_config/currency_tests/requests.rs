//! What Made of asks the computer that holds its Fonso, counted request by
//! request. The page, its reads and watch, the input gate and Save are the
//! app's own. This computer and a paired one are each a recorder, so a test
//! says how many requests went, to which of the two, and with exactly what
//! in them.
//!
//! Every skill inventory here is synthetic: made up for these tests in the
//! shape `agent.configuration` gives one, never a reply a service sent.

use alfonso_core::gate::Gate;
use alfonso_core::panes::persona_config::skills::SKILLS_CHANGED;
use alfonso_core::panes::persona_config::{Draft, Item, Tab};
use alfonso_core::wire::Link;
use alfonso_core::wire::agent_configuration::{SkillMode, SkillPinState};
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use alfonso_core::wire::residence;
use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
use rune::{ElementInfo, Key, KeyEvent, Mods, Tx};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use super::*;
use crate::dialog::details;
use crate::dialog::persona_config::{self as page, KeptPress};
use crate::gate::take_authorized;
use crate::screen_tests::{click, rect_of};
use crate::source::reach::fake::Daemon;
use crate::source::reach::tests::elsewhere;

mod choices;
mod mixed;
mod moves;
mod reads;
mod rebase;
mod saves;

const CONFIGURE: &str = "agent.configure";
/// A tool that is off as read, so one press turns it on.
const TOOL: &str = "shell.exec/v1";
/// A synthetic skill saved as Search over a default of Off.
const SAVED: &str = "synthetic:saved";
/// A synthetic skill that follows its default, Off.
const FOLLOWS: &str = "synthetic:follows";

/// Where a test's Fonso is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    Here,
    Workshop,
}

const BOTH: [On; 2] = [On::Here, On::Workshop];

/// What a computer shares of a Fonso's configuration.
const CONFIGURATION: [Op; 3] = [
    Op::CoreAgentConfiguration,
    Op::CoreAgentConfigurationWatch,
    Op::CoreAgentConfigure,
];

/// Made of in a window, over its Fonso's details.
struct Page {
    rt: Box<Runtime<App>>,
    agent: String,
    /// Where the Fonso is held at first.
    on: On,
    /// The window a test acts in: the first one, or another by its key.
    window: Option<String>,
    /// The computer that holds the Fonso.
    holder: Arc<Recorder>,
    /// The other computer, which must never be asked what the Fonso is made
    /// of, nor told to change it.
    other: Arc<Recorder>,
    /// The Fonso was held on the other computer for a while, so that one was
    /// asked what the Fonso is made of too. It is still never told to change
    /// it.
    visited: bool,
    /// What the holder says the Fonso is made of.
    made_of: Value,
    /// Says to the open watch that the Fonso changed; none in a test whose
    /// watch never opens.
    watch: Option<mpsc::UnboundedSender<Vec<u8>>>,
    _daemon: Daemon,
}

/// A synthetic skill whose default is Off, saved as `saved`, or following
/// its default.
fn skill(id: &str, saved: Option<&str>) -> Value {
    json!({
        "id": id, "title": format!("Skill {id}"),
        "source": {"kind": "shared", "label": "Synthetic source"},
        "effective": saved.unwrap_or("off"), "default": "off", "override": saved,
        "allowed": ["off", "search", "pinned"], "pinState": "absent",
    })
}

/// A choice for a skill as Save sends it.
fn choice(id: &str, delivery: &str) -> Value {
    json!({"kind": "skill", "id": id, "delivery": delivery})
}

/// The tool turned on, as Save sends it.
fn tool_on() -> Value {
    json!({"kind": "capability", "id": TOOL, "checked": true})
}

/// The answer to a Save that made revision 8.
fn saved() -> Result<Vec<u8>, PairedError> {
    Ok(br#"{"result":{"revision":8}}"#.to_vec())
}

/// No answer to a Save that went: the change may have been saved.
fn lost() -> Result<Vec<u8>, PairedError> {
    Err(PairedError::Failed(PairedFailure::CannotBeReached))
}

/// A refusal of whatever it answers, with the code `code`.
fn refused(code: &str) -> Result<Vec<u8>, PairedError> {
    Err(PairedError::Refused {
        code: code.into(),
        message: "a synthetic refusal".into(),
        detail: None,
    })
}

/// Gives the window the made-up Fonsos it started with (`Model::sample`) as
/// a live fleet would, so they stay in it while it has a connection.
fn seed_fleet(s: &mut App) {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ))
    .unwrap();
    let ids: Vec<(String, String)> = s
        .model
        .agents
        .iter()
        .map(|agent| (agent.id.clone(), agent.name.clone()))
        .collect();
    let mut reply = fixture[0]["reply"]["result"].clone();
    let entry = reply["agents"][2].clone();
    reply["agents"] = ids
        .iter()
        .map(|(id, name)| {
            let mut entry = entry.clone();
            entry["agentId"] = json!(id);
            entry["displayName"] = json!(name);
            entry
        })
        .collect();
    let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
    let Presence::Present(agents) = reply.agents else {
        panic!("the fixture names Fonsos")
    };
    let rows: Vec<Value> = ids
        .iter()
        .map(|(id, _)| {
            json!({
                "agentId": id, "activity": "idle",
                "residence": {"harness": "broca", "session": id, "state": "active"},
            })
        })
        .collect();
    let rows = json!({"kind": "resync", "cursor": "test:1", "final": true, "agents": rows});
    s.data.fleet.replace(agents);
    let notice = residence::notice_for_tests(rows.to_string().as_bytes());
    s.data.apply_residences(residence::Update::Notice(notice));
}

/// Has the app find `agent` held on the workshop, and the workshop's link
/// open.
fn hold_on_workshop(s: &mut App, agent: &str, workshop: &Arc<Recorder>) {
    link_workshop(s, Some(workshop));
    let place = elsewhere(agent, WORKSHOP_BOX, "Workshop");
    s.data.places.by_agent.insert(agent.to_owned(), place);
}

/// The link to the workshop, or none while it hasn't answered.
fn link_workshop(s: &mut App, workshop: Option<&Arc<Recorder>>) {
    let link = (WORKSHOP.to_owned(), workshop.map(|there| there.link()));
    s.data.links.stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [link]);
}

/// Whether the open watch of `agent` said something the window hasn't taken.
fn unheard(s: &App, agent: &str) -> bool {
    let held = Shown::peek(&s.data.configurations);
    let taken = held.reads[agent].currency.receipt;
    !held.watches[agent].signal.current(taken)
}

/// The key of one part of a skill's row.
fn skill_part(id: &str, part: &str) -> String {
    page::control_key(&Item::skill(id), part)
}

/// The keyboard's Save.
fn save_keys() -> KeyEvent {
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    KeyEvent {
        key: Key::Enter,
        mods: cmd,
    }
}

impl Page {
    /// Made of, open on the Fonso with everything read and nothing changed.
    fn open(on: On) -> Self {
        let mut page = Self::details(on, true);
        page.open_made_of();
        page.settled();
        page
    }

    /// The Fonso's details, holding what it is made of at revision 7 with
    /// the inventory A. Unless `watched`, its watch never opens.
    fn details(on: On, watched: bool) -> Self {
        Self::over(on, watched, &[])
    }

    /// The same, where the holder also gives `lists`: for each operation it
    /// shares beside the Fonso's configuration, how it answers one. With
    /// none, a Fonso held here is read through a stand-in that says when the
    /// app has taken a hint; the lists of this computer are read only over
    /// its real client.
    fn over(on: On, watched: bool, lists: &[(Op, Value)]) -> Self {
        let samples =
            include_str!("../../../../../fixtures/agent-configuration-v1.12/samples.json");
        let samples: Value = serde_json::from_str(samples).unwrap();
        let mut made_of = samples["fresh"]["reply"]["result"].clone();
        made_of["revision"] = json!(7);
        made_of["skillInventory"] = json!({
            "revision": "A", "unavailableSources": [],
            "items": [skill(SAVED, Some("search")), skill(FOLLOWS, None)],
        });

        let (here, workshop) = (Recorder::new(), Recorder::new());
        let live = Live::for_avatar_benchmark(Arc::new(|| {}));
        let daemon = if lists.is_empty() {
            here.serve_here(&live)
        } else {
            here.serve_all_here(&live)
        };
        let shared = lists.iter().map(|(op, _)| *op).chain(CONFIGURATION);
        workshop.offer(&shared.collect::<Vec<_>>());
        let (holder, other) = match on {
            On::Here => (here, workshop.clone()),
            On::Workshop => (workshop.clone(), here),
        };
        // Asked only once the Fonso moves there: the same Fonso, with the
        // same skills by the same ids and names, at the same revisions.
        other.reply(READ, json!({"result": made_of}).to_string());
        holder
            .reply(READ, json!({"result": made_of}).to_string())
            .answer_when(CONFIGURE, json!({}), saved());
        // No plugin has a permission to sign, so each goes as the press on Save
        // let it through.
        let only_here: Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/shared-permissions-writing-v1.1-pretag/switch-prepare-only-this-computer.json"
        ))
        .unwrap();
        let prepare = Op::PluginAccessPrepare.name();
        holder.reply(prepare, only_here["reply"].to_string());
        for (op, reply) in lists {
            holder.reply(op.name(), reply.to_string());
        }
        let watch = watched.then(|| holder.live_events(WATCH));

        let mut rt = Box::new(window_of((1400., 1000.)));
        let agent = rt.state.windows.first().focus.to_string();
        rt.update(|s, _| {
            seed_fleet(s);
            if on == On::Workshop {
                hold_on_workshop(s, &agent, &workshop);
            }
            *s.data.link = Link::Connected {
                modules: 4,
                ready: 4,
            };
            *s.live = Some(live);
        });
        let mut page = Self {
            rt,
            agent,
            on,
            window: None,
            holder,
            other,
            visited: false,
            made_of,
            watch,
            _daemon: daemon,
        };
        if let Some(watch) = &page.watch {
            // Every watch starts by saying where the configuration is now.
            watch.send(page.event("resync")).unwrap();
        }
        page.frame();
        let agent = page.agent.clone();
        page.update(|s, tx| {
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
            details::open(s, &agent, tx);
        });
        page.settled();
        page
    }

    /// Opens the details again, which reads what the Fonso is made of afresh,
    /// and shows its tools.
    fn reopen(&mut self) {
        let agent = self.agent.clone();
        self.update(|s, tx| details::open(s, &agent, tx));
        self.open_made_of();
    }

    fn open_made_of(&mut self) {
        let agent = self.agent.clone();
        self.update(|s, tx| {
            crate::dialog::persona_config::scenes::on_tab(
                s,
                &agent,
                alfonso_core::panes::persona_config::Tab::Tools,
                tx,
            )
        });
    }

    /// Opens Made of on the same Fonso in a second window, for the test to
    /// act in.
    fn open_beside(&mut self) {
        crate::windows::let_tests_open_windows();
        self.rt.update(crate::windows::new_window);
        self.frame();
        self.window = Some(self.rt.shared_window_keys()[0].to_owned());
        self.update(|s, tx| {
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        });
        self.open_made_of();
        self.settled();
    }

    /// Runs `act` on the window the test acts in.
    fn with<R>(&mut self, act: impl FnOnce(&mut Runtime<App>) -> R) -> R {
        match &self.window {
            Some(key) => self.rt.with_window(key, act).expect("the window is open"),
            None => act(&mut self.rt),
        }
    }

    fn update(&mut self, act: impl FnOnce(&mut App, &mut Tx)) {
        self.with(|rt| rt.update(act));
    }

    /// Draws every window once.
    fn frame(&mut self) {
        self.rt.frame(0.);
        let others: Vec<String> = self
            .rt
            .shared_window_keys()
            .iter()
            .map(|key| key.to_string())
            .collect();
        for key in others {
            self.rt.with_window(&key, |rt| rt.frame(0.));
        }
    }

    #[track_caller]
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(self) {
            assert!(Instant::now() < deadline, "never saw {what}");
            self.frame();
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// Draws for a while, so that a request that would go has gone.
    fn idle(&mut self) {
        for _ in 0..25 {
            self.frame();
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// Waits until the last read asked for has landed and can be saved over,
    /// and no other is wanted.
    #[track_caller]
    fn settled(&mut self) {
        self.until("a read that lands", |page| {
            let data = &page.rt.state.data;
            fresh(&page.rt.state, &page.agent)
                .is_some_and(|read| page.watch.is_none() || read.watch.is_some())
                && !reading(data, &page.agent)
                && changes_configuration(data, &page.agent)
        });
        self.idle();
    }

    /// An event of the Fonso's watch, at the revision its holder has.
    fn event(&self, kind: &str) -> Vec<u8> {
        json!({"agentId": self.agent, "kind": kind, "revision": self.made_of["revision"]})
            .to_string()
            .into_bytes()
    }

    /// Has the holder say `times` that the Fonso changed. The window has
    /// each waiting for it, and has taken none.
    #[track_caller]
    fn hint(&mut self, times: usize) {
        let done = self.holder.handled(WATCH) + times;
        for _ in 0..times {
            let event = self.event("changed");
            self.watch.as_ref().unwrap().send(event).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.holder.handled(WATCH) < done {
            assert!(Instant::now() < deadline, "the watch never took it");
            std::thread::sleep(Duration::from_millis(1));
        }
        // Over this computer's real client the hint is still on its way then.
        while !unheard(&self.rt.state, &self.agent) {
            assert!(Instant::now() < deadline, "the hint never came");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Changes what the holder says the Fonso is made of in the reads made
    /// from now on.
    fn make(&mut self, change: impl FnOnce(&mut Value)) {
        change(&mut self.made_of);
        let reply = json!({"result": self.made_of}).to_string();
        self.holder
            .replace_reply_when(READ, json!({}), reply.as_bytes());
    }

    /// What the holder says of the configuration once it saved the tool and
    /// the skill, at revision 8.
    fn make_saved(&mut self) {
        self.make(|made| {
            made["revision"] = json!(8);
            let tools = made["capabilities"].as_array_mut().unwrap();
            let tool = tools.iter_mut().find(|row| row["tag"] == TOOL);
            tool.unwrap()["checked"] = json!(true);
            made["skillInventory"]["items"][1] = skill(FOLLOWS, Some("search"));
        });
    }

    /// Changes how the holder answers a Save from now on.
    fn answer_saves(&self, answer: Result<Vec<u8>, PairedError>) {
        self.holder.replace_answer(CONFIGURE, json!({}), answer);
    }

    /// Holds back the answer to the next read until the sender is used.
    fn hold_read(&self) -> oneshot::Sender<()> {
        self.holder.pause_reply(READ)
    }

    /// How many times the holder was asked what the Fonso is made of. The
    /// other computer never is.
    #[track_caller]
    fn reads(&self) -> usize {
        self.asked(READ).len()
    }

    /// What each Save sent the holder, in order. The other computer never
    /// gets one.
    #[track_caller]
    fn sent(&self) -> Vec<Value> {
        let sent = self.asked(CONFIGURE);
        assert!(sent.iter().all(|asked| asked.write), "sent as a read");
        sent.into_iter().map(|asked| asked.params).collect()
    }

    #[track_caller]
    fn asked(&self, method: &str) -> Vec<crate::source::reach::fake::Asked> {
        let elsewhere: Vec<String> = self
            .other
            .asked()
            .into_iter()
            .filter(|asked| asked.write || !self.visited)
            .map(|asked| asked.method)
            .filter(|asked| asked.starts_with("agent.configur"))
            .collect();
        assert!(elsewhere.is_empty(), "the wrong computer got {elsewhere:?}");
        let mut asked = self.holder.asked();
        asked.retain(|asked| asked.method == method);
        assert!(asked.iter().all(|asked| asked.names(&self.agent)));
        asked
    }

    fn element(&mut self, key: &str) -> Option<ElementInfo> {
        self.with(|rt| rt.elements())
            .into_iter()
            .find(|element| !element.exiting && element.key.as_deref() == Some(key))
    }

    /// The words beside Save.
    fn note(&mut self) -> Option<String> {
        self.element("persona-config-note")?.text
    }

    fn draft(&self) -> &Draft {
        let which = match self.window {
            Some(_) => self.rt.state.windows.ids()[1],
            None => self.rt.state.windows.first_id(),
        };
        page::draft_for_test(&self.rt.state, which).expect("Made of is open")
    }

    /// The revision of the inventory the page's changes are made over.
    fn inventory(&self) -> String {
        let inventory = &self.draft().read().skill_inventory;
        inventory.as_ref().unwrap().revision.clone()
    }

    /// Whether the details still have something of the last Save or of the
    /// draft to settle, rather than say that everything is saved.
    fn page_open(&mut self) -> bool {
        self.with(|rt| {
            let window = rt.state.windows.id_of(rt.window_key());
            page::waits_for_test(&rt.state, window)
        })
    }

    fn turn_tool_on(&mut self) {
        self.update(|s, tx| {
            page::pick_tab(s, Tab::Tools, tx);
            page::toggle(s, &Item::capability(TOOL), tx);
        });
        self.frame();
    }

    /// Changes the page's draft, as a control of the Skills tab will.
    fn edit(&mut self, change: impl FnOnce(&mut Draft) -> bool) {
        self.update(|s, tx| page::edit_for_test(s, tx, change));
        self.frame();
    }

    fn pick(&mut self, id: &str, mode: SkillMode) {
        self.edit(|draft| {
            assert!(draft.pick_skill(id, mode), "{id} takes no {mode:?}");
            true
        });
    }

    /// Shows the tab `tab` with the control `key` of it in sight, and gives
    /// where that is drawn.
    #[track_caller]
    fn show(&mut self, tab: Tab, key: &str) -> [f32; 4] {
        let control = key.to_owned();
        self.update(|s, tx| page::pick_tab(s, tab, tx));
        self.frame();
        // Only the rows near sight are built: scroll until its own is.
        for _ in 0..20 {
            if self.element(&control).is_some() {
                break;
            }
            self.with(|rt| {
                let [x, y, w, h] = rect_of(rt, &page::list_key(tab)).expect("the tab's list");
                rt.wheel(x + w / 2., y + h / 2., -h / 2.);
            });
            self.frame();
            self.frame();
        }
        self.update(move |_, tx| tx.scroll_into_view_in(page::list_key(tab), control));
        self.frame();
        self.frame();
        self.with(|rt| rect_of(rt, key))
            .unwrap_or_else(|| panic!("{key} isn\u{2019}t drawn"))
    }

    /// Clicks the control `key` of the tab `tab`.
    #[track_caller]
    fn press_on(&mut self, tab: Tab, key: &str) {
        let at = self.show(tab, key);
        self.apart();
        self.with(|rt| click(rt, at));
        self.frame();
    }

    /// Picks the choice named `word` of the skill `id`, by its own control.
    #[track_caller]
    fn choose(&mut self, id: &str, word: &str) {
        self.show(Tab::Skills, &skill_part(id, "choices"));
        let choice = self.choice(id, word);
        self.apart();
        self.with(|rt| click(rt, choice.rect));
        self.frame();
    }

    /// The choice named `word` of the skill `id`, as the Skills tab draws it.
    #[track_caller]
    fn choice(&mut self, id: &str, word: &str) -> ElementInfo {
        let choices = self.element(&skill_part(id, "choices"));
        let within = format!("{}/", choices.expect("the skill's choices").path);
        self.with(|rt| rt.elements())
            .into_iter()
            .find(|e| {
                let choice = !e.exiting && e.role == "radio" && e.path.starts_with(&within);
                choice && e.label.as_deref() == Some(word)
            })
            .unwrap_or_else(|| panic!("no choice named {word}"))
    }

    /// Whether the page shows `words` anywhere on the tab in sight.
    fn says(&mut self, words: &str) -> bool {
        let elements = self.with(|rt| rt.elements());
        let mut texts = elements.into_iter().filter(|e| !e.exiting);
        texts.any(|e| e.text.is_some_and(|text| text.contains(words)))
    }

    /// Whether a Save of the Fonso's configuration is still to be answered.
    fn saving(&self) -> bool {
        let held = Shown::peek(&self.rt.state.data.configurations);
        !held.configuring.is_empty()
    }

    /// Every change sent to the holder so far, whatever it changes, each
    /// with its method. The other computer never gets one.
    #[track_caller]
    fn written(&self) -> Vec<Value> {
        let writes = |computer: &Recorder| -> Vec<Value> {
            let asked = computer.asked().into_iter().filter(|asked| asked.write);
            let sent = asked.map(|asked| json!({"method": asked.method, "params": asked.params}));
            sent.collect()
        };
        assert_eq!(writes(&self.other), [] as [Value; 0], "the wrong computer");
        writes(&self.holder)
    }

    /// How many changes of the kind `method` the holder got.
    fn count(&self, method: &str) -> usize {
        let written = self.written();
        written
            .iter()
            .filter(|sent| sent["method"] == method)
            .count()
    }

    /// Clicks Save, which passes the input gate once, and gives each request
    /// that press let through.
    #[track_caller]
    fn press_save(&mut self, case: &str) -> Vec<Value> {
        self.apart();
        take_authorized();
        assert!(self.save_on(), "{case}: Save is off");
        self.click_save();
        let passed = take_authorized();
        assert_eq!(passed.len(), 1, "{case}: {passed:?}");
        match serde_json::from_str(&passed[0].choice).unwrap() {
            Value::Array(parts) => parts,
            one => vec![one],
        }
    }

    /// Checks that since it had `before` changes the holder got each of
    /// `parts` once and nothing else. The configuration's change goes beside
    /// the others, so either may come first.
    #[track_caller]
    fn check_went(&self, before: usize, parts: &[Value], case: &str) {
        let by_method = |parts: &[Value]| {
            let mut parts = parts.to_vec();
            parts.sort_by_key(|part| part["method"].to_string());
            parts
        };
        let went = by_method(&self.written()[before..]);
        assert_eq!(went, by_method(parts), "{case}: not what the press allowed");
    }

    /// Opens a new watch on the holder once the one there is now ends. Gives
    /// what keeps that one open meanwhile.
    fn watch_again(&mut self) -> Option<mpsc::UnboundedSender<Vec<u8>>> {
        let next = self.holder.next_live_events(WATCH);
        next.send(self.event("resync")).unwrap();
        self.watch.replace(next)
    }

    /// The Fonso moves to the other computer, which the window finds out as
    /// it does in the app, and reads there what the Fonso is made of.
    #[track_caller]
    fn move_away(&mut self) {
        self.visited = true;
        let (agent, on, there) = (self.agent.clone(), self.on, self.other.clone());
        self.update(|s, _| match on {
            On::Here => hold_on_workshop(s, &agent, &there),
            On::Workshop => {
                s.data.places.by_agent.remove(&agent);
            }
        });
        let read = there.answered(READ);
        self.until("a read on the other computer", |_| {
            there.answered(READ) > read
        });
        self.idle();
        assert_eq!(self.rt.state.data.elsewhere(&self.agent), on == On::Here);
    }

    /// The Fonso moves back to the computer that held it at first.
    fn move_back(&mut self) {
        let old = self.watch_again();
        let (agent, on, holder) = (self.agent.clone(), self.on, self.holder.clone());
        self.update(|s, _| match on {
            On::Here => {
                s.data.places.by_agent.remove(&agent);
            }
            On::Workshop => hold_on_workshop(s, &agent, &holder),
        });
        self.frame();
        assert_eq!(self.rt.state.data.elsewhere(&self.agent), on != On::Here);
        drop(old);
    }

    /// The press on Save as it is drawn now, to make later.
    fn kept_press(&mut self) -> KeptPress {
        let window = self.with(|rt| rt.state.windows.id_of(rt.window_key()));
        page::save_as_drawn(&self.rt.state, window).expect("Made of is open")
    }

    /// Lets the time of a double click pass, so the next press is one of its
    /// own.
    fn apart(&mut self) {
        self.update(|s, _| s.gate_clock += 1.);
        self.with(|rt| rt.frame(1.));
    }

    fn save_on(&mut self) -> bool {
        // There is no Save while nothing waits for it.
        self.element(page::SAVE).is_some_and(|save| !save.disabled)
    }

    fn click_save(&mut self) {
        self.with(|rt| {
            if let Some(save) = rect_of(rt, page::SAVE) {
                click(rt, save);
            }
        });
    }

    fn key_save(&mut self) {
        self.with(|rt| rt.key(save_keys()));
    }

    /// Makes the press `kept` from an earlier drawing: nothing passes the
    /// input gate and nothing goes.
    #[track_caller]
    fn nothing_from(&mut self, kept: &KeptPress, case: &str) {
        let before = self.sent();
        self.apart();
        take_authorized();
        self.update(|s, tx| kept(s, tx));
        assert_eq!(take_authorized(), [], "{case}: an old press passed");
        self.idle();
        assert_eq!(self.sent(), before, "{case}: an old press went");
    }

    /// Save is off, and no way to press it sends anything: the button, the
    /// keyboard, or a press on an earlier drawing of it.
    #[track_caller]
    fn sends_nothing(&mut self, kept: &KeptPress, case: &str) {
        let before = self.sent();
        self.apart();
        take_authorized();
        assert!(!self.save_on(), "{case}: Save is on");
        self.click_save();
        self.apart();
        self.key_save();
        assert_eq!(take_authorized(), [], "{case}: a press passed the gate");
        self.idle();
        assert_eq!(self.sent(), before, "{case}: a press went");
        self.nothing_from(kept, case);
    }

    /// One press on Save's button passes the input gate once, for exactly
    /// the one request that then reaches the holder, once. Gives what that
    /// request sent.
    #[track_caller]
    fn sends_once(&mut self, case: &str) -> Value {
        self.sends_once_by(Self::click_save, case)
    }

    /// The same, with Save pressed as `press` does.
    #[track_caller]
    fn sends_once_by(&mut self, press: impl FnOnce(&mut Self), case: &str) -> Value {
        let before = self.sent().len();
        self.apart();
        take_authorized();
        assert!(self.save_on(), "{case}: Save is off");
        press(self);
        self.until("the Save on its computer", |page| {
            page.sent().len() > before
        });
        self.idle();
        let sent = self.sent();
        assert_eq!(sent.len(), before + 1, "{case}: sent more than once");
        let passed = take_authorized();
        assert_eq!(passed.len(), 1, "{case}: {passed:?}");
        let allowed: Value = serde_json::from_str(&passed[0].choice).unwrap();
        let went = json!({"method": CONFIGURE, "params": sent[before]});
        assert_eq!(allowed, went, "{case}: not what the press allowed");
        sent[before].clone()
    }

    /// Checks the whole of what a Save sent: `changes` in that order, over
    /// the revision `over`, naming the inventory they were made over, or none
    /// for a Save with no skill in it.
    #[track_caller]
    fn check_sent(&self, sent: &Value, changes: &[Value], over: u64, inventory: Option<&str>) {
        let key = sent["requestKey"].as_str().expect("a request key");
        assert!(!key.is_empty());
        let mut whole = json!({
            "agentId": self.agent, "changes": changes,
            "expectedRevision": over, "requestKey": key,
        });
        if let Some(inventory) = inventory {
            whole["skillInventoryRevision"] = json!(inventory);
        }
        assert_eq!(*sent, whole);
    }
}
