//! Adding this computer to an account. The caller supplies process lines,
//! exit status, and time; it takes each command once and sends user actions
//! through the input gate before asking the flow to carry them out.

pub use alfonso_wire::add_computer as lines;

use crate::account_login::{Secret, UNKNOWN_ARGUMENTS, Wait};
use crate::gate::Operation;
use lines::{
    Accept, Add, Added, Code, HubChoice, Join, Joined, Leave, Line, OpenLink, Refusal, SignIn,
};

mod events;
#[cfg(test)]
mod tests;

pub const CONTINUE: &str = "Continue";
pub const SIGN_IN: &str = "Sign in instead";
pub const UNDO: &str = "That’s wrong: undo it";
pub const REMOVE_OTHER: &str = "Take it out of that account";
pub const RETRY: &str = "Try again";
pub const TRY_NOW: &str = "Try now";
pub const OPEN_BROWSER: &str = "Open browser";
pub const FAILED: &str = "Couldn’t finish adding this computer.";
pub const EARLIER_WORK: &str = "This computer was in another account. Confirm that it’s you to bring its chats, saved keys and permissions along.";
/// The page Computers has the card with the button for it.
pub const WORK_STAYS_APART: &str = "Your earlier work on this computer stays apart. You can bring it in later, in Alfonso under Computers.";
pub const CONNECTS_BY_ITSELF: &str =
    "This computer is added. It connects with your other computers by itself, as soon as it can.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Add,
    SignIn,
    Accept,
    Leave,
    Join,
}

impl Program {
    pub fn args(self) -> &'static [&'static str] {
        match self {
            Self::Add => &["account", "login", "--pair", "--json", "--new"],
            Self::SignIn => &["account", "login", "--pair", "--json", "--sign-in"],
            Self::Accept => &["account", "devices", "accept", "--json"],
            Self::Leave => &["account", "devices", "leave", "--json"],
            Self::Join => &["setup", "join", "--continue", "--json"],
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Page {
    Preparing,
    Code(Code),
    Renewing,
    Confirm,
    Taken,
    WaitingForDevice(String),
    Adding,
    Review,
    Accepting,
    EarlierWork,
    Accepted,
    ConnectionPending,
    Connected,
    Joining(Option<String>),
    Done(Joined),
    Leaving,
    VerifyLeave {
        last_approver: bool,
    },
    SigningIn,
    SignInLink {
        link: OpenLink,
        browser_failed: bool,
    },
    SignedIn(Option<String>),
    SignInCode(Secret),
    AlreadyAdded,
    SignInDone,
    Refused(Failure),
    ConnectionRefused {
        sentence: String,
        retry: Program,
    },
    UsePreviousPage,
    Closed,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub sentence: String,
    pub other_account: bool,
    pub not_added: bool,
    pub no_result: bool,
    pub retryable: bool,
    retry: Program,
    retry_at_ms: Option<u64>,
    account: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Continue,
    SignIn,
    Undo,
    Retry,
    OpenBrowser,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Start(Program),
    CloseInput,
}

#[derive(Debug)]
struct Running {
    program: Program,
    terminal: bool,
    close_input: bool,
    closing: bool,
}

#[derive(Debug)]
pub struct Flow {
    page: Page,
    running: Option<Running>,
    next: Option<Program>,
    added: Option<Added>,
    connect_only: bool,
    left: bool,
    browser: bool,
    counted: bool,
    earlier_work_answered: bool,
    work_stays_apart: bool,
    resumed_only: bool,
}

impl Flow {
    pub fn new() -> Self {
        Self {
            page: Page::Preparing,
            running: None,
            next: Some(Program::Add),
            added: None,
            connect_only: false,
            left: false,
            browser: false,
            counted: false,
            earlier_work_answered: false,
            work_stays_apart: false,
            resumed_only: false,
        }
    }

    /// Reopen an approved addition, not a new sign-in or code. The marker in
    /// account status can disappear before this command starts.
    pub fn resumed(exit: Option<i32>, stdout: &[u8]) -> Option<Self> {
        if exit != Some(0) {
            return None;
        }
        let mut lines = stdout.split(|byte| *byte == b'\n');
        let first = lines.next()?;
        if !matches!(lines::add_line(first), Line::Event(Add::Resumed)) {
            return None;
        }
        let mut flow = Self::new();
        flow.resumed_only = true;
        flow.take_next(true);
        flow.line(first, 0);
        for line in lines.filter(|line| !line.is_empty()) {
            if !matches!(
                lines::add_line(line),
                Line::Event(Add::Added(_) | Add::Done(_))
            ) {
                return None;
            }
            flow.line(line, 0);
        }
        flow.ended(exit);
        matches!(
            flow.page,
            Page::Review | Page::ConnectionPending | Page::Connected
        )
        .then_some(flow)
    }

    pub fn resumed_only(&self) -> bool {
        self.resumed_only
    }

    pub fn page(&self) -> &Page {
        &self.page
    }

    pub fn added(&self) -> Option<&Added> {
        self.added.as_ref()
    }

    /// Once the account has allowed this computer, the older invitation to
    /// join it does not help, even if the person has not pressed Continue.
    pub fn is_added(&self) -> bool {
        self.added.is_some() || matches!(self.page, Page::AlreadyAdded | Page::SignInDone)
    }

    pub fn connect_only(&self) -> bool {
        self.connect_only
    }

    pub fn left(&self) -> bool {
        self.left
    }

    pub fn deadline_ms(&self) -> Option<u64> {
        match &self.page {
            Page::Code(code) => Some(code.expires_at_ms),
            Page::Refused(failure) => failure.retry_at_ms,
            _ => None,
        }
    }

    pub fn expire(&mut self, now_ms: u64) -> bool {
        if self.deadline_ms().is_none_or(|deadline| now_ms < deadline) {
            return false;
        }
        match &mut self.page {
            Page::Code(_) => self.page = Page::Renewing,
            Page::Refused(failure) => failure.retry_at_ms = None,
            _ => return false,
        }
        true
    }

    pub fn hub_choices(&self) -> &[HubChoice] {
        match &self.page {
            Page::Done(done) if done.hub.state == lines::HubState::Question => &done.hub.choices,
            _ => &[],
        }
    }

    pub fn ready_for_hub_review(&self) -> bool {
        self.running.is_none() && !self.hub_choices().is_empty()
    }

    pub fn browser_link(&mut self) -> Option<&str> {
        if !std::mem::take(&mut self.browser) {
            return None;
        }
        match &self.page {
            Page::SignInLink { link, .. } => link.browser_page(),
            _ => None,
        }
    }

    pub fn browser_failed(&mut self) -> bool {
        if let Page::SignInLink { browser_failed, .. } = &mut self.page {
            return !std::mem::replace(browser_failed, true);
        }
        false
    }

    /// `ready_to_join` is supplied by the caller: accepting the connection
    /// counts immediately, but the hub must wait for installation to end.
    pub fn take_next(&mut self, ready_to_join: bool) -> Option<Next> {
        if let Some(run) = &mut self.running {
            return std::mem::take(&mut run.close_input).then_some(Next::CloseInput);
        }
        let program = self.next.filter(|p| *p != Program::Join || ready_to_join)?;
        self.next = None;
        if program == Program::Join {
            self.page = Page::Joining(None);
        }
        self.running = Some(Running {
            program,
            terminal: false,
            close_input: false,
            closing: false,
        });
        Some(Next::Start(program))
    }

    pub fn close(&mut self) {
        self.page = Page::Closed;
        self.added = None;
        self.browser = false;
        self.queue(None);
    }

    /// Begin again after Back, keeping the previous child in `running` until
    /// its exit arrives. Its remaining lines are ignored while it closes.
    pub fn reopen(&mut self) -> bool {
        if self.page != Page::Closed {
            return false;
        }
        let running = self.running.take();
        *self = Self::new();
        self.running = running;
        true
    }

    pub fn operation(&self, action: Action, owner: u64) -> Option<Operation> {
        let (kind, choice) = match action {
            Action::Continue if matches!(self.page, Page::Review) => {
                ("add_computer.continue", CONTINUE)
            }
            Action::SignIn
                if matches!(
                    self.page,
                    Page::Preparing
                        | Page::Code(_)
                        | Page::Renewing
                        | Page::Confirm
                        | Page::Taken
                        | Page::WaitingForDevice(_)
                ) =>
            {
                ("add_computer.sign_in", SIGN_IN)
            }
            Action::Undo if matches!(self.page, Page::Review | Page::Done(_)) => {
                ("add_computer.undo", UNDO)
            }
            Action::Undo if matches!(&self.page, Page::Refused(failure) if failure.other_account) => {
                ("add_computer.undo", REMOVE_OTHER)
            }
            Action::Retry if matches!(&self.page, Page::Refused(failure) if failure.retryable && failure.retry_at_ms.is_none() && !failure.other_account) => {
                ("add_computer.retry", RETRY)
            }
            Action::Retry if matches!(self.page, Page::ConnectionRefused { .. }) => {
                ("add_computer.retry", RETRY)
            }
            Action::Retry if self.page == Page::ConnectionPending => {
                ("add_computer.retry", TRY_NOW)
            }
            Action::OpenBrowser
                if matches!(
                    self.page,
                    Page::SignInLink {
                        browser_failed: true,
                        ..
                    }
                ) =>
            {
                ("add_computer.open_browser", OPEN_BROWSER)
            }
            _ => return None,
        };
        let target = if let Some(added) = &self.added {
            format!(
                "{owner}:{:?}:{:?}",
                added.membership.account.account, added.by
            )
        } else if let Page::Refused(failure) = &self.page
            && let Some(account) = &failure.account
        {
            format!("{owner}:{account:?}")
        } else {
            owner.to_string()
        };
        Some(Operation {
            kind,
            target,
            choice: choice.to_owned(),
        })
    }

    /// Carries out a press only on the page where the caller admitted it.
    pub fn press(&mut self, action: Action, owner: u64, admitted: &Operation) -> bool {
        if self.operation(action, owner).as_ref() != Some(admitted) {
            return false;
        }
        let program = match action {
            Action::Continue => Program::Accept,
            Action::SignIn => Program::SignIn,
            Action::Undo => Program::Leave,
            Action::Retry => match &self.page {
                Page::Refused(failure) => failure.retry,
                Page::ConnectionRefused { retry, .. } => *retry,
                Page::ConnectionPending => Program::Join,
                _ => return false,
            },
            Action::OpenBrowser => {
                if let Page::SignInLink { browser_failed, .. } = &mut self.page {
                    *browser_failed = false;
                    self.browser = true;
                    return true;
                }
                return false;
            }
        };
        self.page = match program {
            Program::Add => Page::Preparing,
            Program::SignIn => Page::SigningIn,
            Program::Accept => Page::Accepting,
            Program::Leave => Page::Leaving,
            Program::Join => Page::Accepted,
        };
        self.queue(Some(program));
        true
    }

    fn queue(&mut self, next: Option<Program>) {
        self.next = next;
        if let Some(run) = &mut self.running
            && (!run.terminal || next.is_none())
            && !run.closing
        {
            run.close_input = true;
            run.closing = true;
        }
    }
}

impl Default for Flow {
    fn default() -> Self {
        Self::new()
    }
}
