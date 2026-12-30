//! What moves the GitHub connection from one state to the next: the
//! person's presses, what the program that connects it prints, and what
//! `ck` answers when it's asked how the connection stands. This starts
//! nothing itself; it says what to start, open and end.

use crate::github_relay::{Answer, Event, Line, Refusal, Standing, connect_args, github_page};
use alfonso_wire::account_login::Secret;

use super::{State, UPDATE_FIRST};

/// How long a connection must be reported broken before anyone is told, in
/// seconds: the service behind it can be away for a moment.
pub const DOUBT: f64 = 30.;

/// What was last learned of the connection.
#[derive(Debug, Default)]
enum Known {
    #[default]
    Unknown,
    NotConnected,
    Connected {
        repositories: usize,
        by_other: bool,
    },
    NotWorking(String),
}

/// One press's run of the program.
#[derive(Debug, Default)]
struct Attempt {
    /// More repositories for the connection there is, not a new one.
    add: bool,
    /// An earlier attempt was given up for this one.
    restarted: bool,
    /// The program said something this app can read.
    heard: bool,
    page: Option<Secret>,
}

#[derive(Debug)]
enum Doing {
    Connecting(Attempt),
    Disconnecting,
}

/// What went wrong last. It stands until the next press, or until the
/// person comes back to the pages that show it.
#[derive(Debug)]
enum Trouble {
    Connect {
        add: bool,
        code: String,
        sentence: String,
    },
    Disconnect {
        sentence: String,
    },
}

/// What a line of the program asks of the app.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// Open this page: the one the person's press asked for.
    Open(Secret),
    /// End the program and start it once more with these arguments.
    Restart(Vec<String>),
    /// End the program: nothing more comes of it.
    End,
    /// GitHub is connected.
    Connected,
}

/// What Try again repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    Connect { add: bool },
    Disconnect,
}

#[derive(Debug, Default)]
pub struct Connection {
    known: Known,
    doing: Option<Doing>,
    trouble: Option<Trouble>,
    /// When `ck` first reported the connection broken.
    doubt: Option<f64>,
    /// The person ended the connection here, and there has been none since.
    /// It is known only for as long as the app runs.
    ended_here: bool,
}

impl Connection {
    pub fn state(&self) -> State {
        match (&self.doing, &self.trouble) {
            (Some(Doing::Connecting(attempt)), _) if attempt.add => return State::Choosing,
            (Some(Doing::Connecting(_)), _) => return State::Waiting,
            (None, Some(Trouble::Connect { code, sentence, .. })) => {
                return State::Refused {
                    code: code.clone(),
                    sentence: sentence.clone(),
                };
            }
            (None, Some(Trouble::Disconnect { sentence })) => {
                return State::NotDisconnected {
                    sentence: sentence.clone(),
                };
            }
            _ => {}
        }
        match &self.known {
            Known::Unknown => State::Unknown,
            Known::NotConnected if self.ended_here => State::Disconnected,
            Known::NotConnected => State::NotConnected,
            &Known::Connected {
                repositories,
                by_other,
            } => State::Connected {
                repositories,
                by_other,
            },
            Known::NotWorking(sentence) => State::NotWorking {
                sentence: sentence.clone(),
            },
        }
    }

    /// Whether a program of a press still works. Nothing else is started
    /// beside it.
    pub fn busy(&self) -> bool {
        self.doing.is_some()
    }

    pub fn connecting(&self) -> bool {
        matches!(self.doing, Some(Doing::Connecting(_)))
    }

    /// GitHub's page, while the program waits for the person there.
    pub fn page(&self) -> Option<&Secret> {
        match &self.doing {
            Some(Doing::Connecting(attempt)) => attempt.page.as_ref(),
            _ => None,
        }
    }

    pub fn again(&self) -> Option<Again> {
        self.trouble.as_ref().map(|trouble| match trouble {
            Trouble::Connect { add, .. } => Again::Connect { add: *add },
            Trouble::Disconnect { .. } => Again::Disconnect,
        })
    }

    /// A press connects GitHub, or with `add` chooses more repositories.
    /// Gives the program's arguments.
    pub fn connect(&mut self, add: bool) -> Vec<String> {
        // A cancel goes back to the offer the person pressed.
        if !add && matches!(self.known, Known::Unknown) {
            self.known = Known::NotConnected;
        }
        self.trouble = None;
        self.doing = Some(Doing::Connecting(Attempt {
            add,
            ..Attempt::default()
        }));
        connect_args(add, false)
    }

    pub fn disconnect(&mut self) {
        self.trouble = None;
        self.doing = Some(Doing::Disconnecting);
    }

    /// Cancel: the connection stands as before the press.
    pub fn cancel(&mut self) {
        if self.connecting() {
            self.doing = None;
        }
    }

    /// Keep, after a failed disconnect.
    pub fn keep(&mut self) {
        if matches!(self.trouble, Some(Trouble::Disconnect { .. })) {
            self.trouble = None;
        }
    }

    /// The person comes to a page that shows the connection, after none
    /// did: what went wrong before is put away.
    pub fn visit(&mut self) {
        self.trouble = None;
    }

    fn fail(&mut self, code: &str, sentence: &str) {
        let add = matches!(&self.doing, Some(Doing::Connecting(attempt)) if attempt.add);
        self.doing = None;
        self.trouble = Some(Trouble::Connect {
            add,
            code: code.into(),
            sentence: sentence.into(),
        });
    }

    /// Takes one line of the program. Only the first page of a press is to
    /// be opened: the person pressed once.
    pub fn hear(&mut self, line: Line) -> Next {
        let Some(Doing::Connecting(attempt)) = &mut self.doing else {
            return Next::Nothing;
        };
        attempt.heard |= line != Line::Unreadable;
        let Line::Event(event) = line else {
            return Next::Nothing;
        };
        match event {
            Event::Waiting | Event::Saving => Next::Nothing,
            Event::Link(url) => {
                if github_page(&url).is_none() {
                    self.fail("unexpected_link", "");
                    return Next::End;
                }
                match attempt.page.replace(url.clone()) {
                    None => Next::Open(url),
                    Some(_) => Next::Nothing,
                }
            }
            // The page of that earlier attempt can't be opened any more, so
            // the person would wait for nothing.
            Event::Resumed if !attempt.restarted => {
                attempt.restarted = true;
                Next::Restart(connect_args(attempt.add, true))
            }
            Event::Resumed => {
                self.fail("resumed", "");
                Next::End
            }
            Event::Done { repositories } => {
                self.doing = None;
                // Who watches is only in the answer of the next look.
                self.known = Known::Connected {
                    repositories,
                    by_other: false,
                };
                self.doubt = None;
                self.ended_here = false;
                Next::Connected
            }
            // A no in the browser ends the attempt like Cancel does here.
            Event::Refused(refusal) if refusal.declined() => {
                self.cancel();
                Next::Nothing
            }
            Event::Refused(refusal) => {
                self.fail(&refusal.code, refusal.sentence());
                Next::Nothing
            }
        }
    }

    /// The program ended, or never `started`. What it said before that
    /// stands. One that ran and said nothing readable is too old to be asked
    /// this.
    pub fn ended(&mut self, started: bool) {
        let Some(Doing::Connecting(attempt)) = &self.doing else {
            return;
        };
        let code = if started && !attempt.heard {
            UPDATE_FIRST
        } else {
            "stopped"
        };
        self.fail(code, "");
    }

    /// When to ask `ck` again whether the connection is really broken.
    pub fn recheck_at(&self) -> Option<f64> {
        self.doubt.map(|since| since + DOUBT)
    }

    /// Takes what `ck` said at `now` of how the connection stands. None
    /// means that it didn't answer in time.
    pub fn status(&mut self, answer: Option<Answer>, now: f64) {
        let standing = match answer {
            Some(Answer::Standing(standing)) => standing,
            // Without an account there is no connection. Connecting then says
            // that signing in comes first.
            Some(Answer::Refused(refusal)) if refusal.signed_out() => Standing::NotConnected,
            Some(Answer::Unreadable) => {
                self.known = Known::Unknown;
                self.doubt = None;
                return;
            }
            Some(Answer::Refused(_)) | None => {
                self.doubt = None;
                return;
            }
        };
        self.stands(standing, now);
    }

    fn stands(&mut self, standing: Standing, now: f64) {
        let sentence = match standing {
            Standing::NotConnected => {
                self.doubt = None;
                self.known = Known::NotConnected;
                // There is nothing left to disconnect or to add to.
                if !matches!(self.trouble, Some(Trouble::Connect { add: false, .. })) {
                    self.trouble = None;
                }
                return;
            }
            Standing::Connected {
                repositories,
                by_other,
            } => {
                self.doubt = None;
                self.ended_here = false;
                self.known = Known::Connected {
                    repositories,
                    by_other,
                };
                if matches!(self.trouble, Some(Trouble::Connect { add: false, .. })) {
                    self.trouble = None;
                }
                return;
            }
            Standing::NeedsAttention { sentence } => sentence,
        };
        self.ended_here = false;
        let since = *self.doubt.get_or_insert(now);
        if matches!(self.known, Known::NotWorking(_)) || now >= since + DOUBT {
            self.known = Known::NotWorking(sentence);
            self.doubt = None;
        }
    }

    /// Takes how a disconnect ended. None means that it didn't answer in
    /// time.
    pub fn disconnected(&mut self, answer: Option<Answer>, now: f64) {
        if !matches!(self.doing, Some(Doing::Disconnecting)) {
            return;
        }
        self.doing = None;
        let sentence = match answer {
            Some(Answer::Standing(standing)) => {
                let still = standing != Standing::NotConnected;
                self.stands(standing, now);
                if !still {
                    self.ended_here = true;
                    return;
                }
                String::new()
            }
            Some(Answer::Refused(refusal)) => not_disconnected(&refusal),
            Some(Answer::Unreadable) | None => String::new(),
        };
        self.trouble = Some(Trouble::Disconnect { sentence });
    }
}

fn not_disconnected(refusal: &Refusal) -> String {
    if refusal.signed_out() {
        // The program's own sentence names a command for a terminal.
        "Sign in to CortexKit first.".into()
    } else {
        refusal.sentence().to_owned()
    }
}

#[cfg(test)]
mod tests;
