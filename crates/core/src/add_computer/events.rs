use super::*;

impl Flow {
    /// The caller never logs stdout. Each command reads only the line types
    /// it produces, and a stopped child can't bring a discarded page back.
    pub fn line(&mut self, bytes: &[u8], now_ms: u64) -> bool {
        let Some(run) = &self.running else {
            return false;
        };
        if run.terminal || run.closing {
            return false;
        }
        let program = run.program;
        let next = match program {
            Program::Add => match lines::add_line(bytes) {
                Line::Event(event) => self.add_event(event, now_ms),
                _ => return self.expire(now_ms),
            },
            Program::SignIn => match lines::sign_in_line(bytes) {
                // Keep the phrase and the pairing code where they are while
                // they are still needed. Neither line opens a browser again.
                Line::Event(SignIn::Waiting(Wait::SignIn))
                    if matches!(self.page, Page::SignInLink { .. }) =>
                {
                    return false;
                }
                Line::Event(SignIn::Waiting(Wait::Approval))
                    if matches!(self.page, Page::SignInCode(_)) =>
                {
                    return false;
                }
                Line::Event(event) => self.sign_in_event(event, now_ms),
                _ => return false,
            },
            Program::Accept => match lines::accept_line(bytes) {
                Line::Event(Accept::Accepted { asks }) => {
                    self.counted = true;
                    if self.asks_about_earlier_work(asks) {
                        self.next = None;
                        Page::EarlierWork
                    } else {
                        self.accepted()
                    }
                }
                Line::Event(Accept::Done {
                    work_stays_apart, ..
                }) => {
                    self.terminal();
                    self.earlier_work_answered = self.page == Page::EarlierWork || work_stays_apart;
                    self.work_stays_apart = work_stays_apart;
                    self.accepted()
                }
                Line::Event(Accept::Refused(refused)) => self.refused(program, refused, now_ms),
                // The system window opened; the page already explains what it asks.
                Line::Event(Accept::ConfirmEarlierWork) => return false,
                _ => return false,
            },
            Program::Leave => match lines::leave_line(bytes) {
                Line::Event(Leave::Confirm(confirm)) => Page::VerifyLeave {
                    last_approver: confirm.last_approver,
                },
                Line::Event(Leave::Done(_)) => {
                    self.terminal();
                    self.reset_account();
                    self.left = true;
                    if self.resumed_only {
                        Page::Closed
                    } else {
                        self.next = Some(Program::Add);
                        Page::Preparing
                    }
                }
                Line::Event(Leave::Refused(refused)) => self.refused(program, refused, now_ms),
                _ => return false,
            },
            Program::Join => match lines::join_line(bytes) {
                Line::Event(Join::Accepted { asks }) if self.asks_about_earlier_work(asks) => {
                    Page::EarlierWork
                }
                Line::Event(Join::Accepted { .. }) => Page::Joining(None),
                Line::Event(Join::Working(sentence)) if self.page != Page::EarlierWork => {
                    Page::Joining(Some(plain(&sentence)))
                }
                Line::Event(Join::Done(mut done)) => {
                    self.terminal();
                    done.work_stays_apart |= self.work_stays_apart;
                    Page::Done(done)
                }
                Line::Event(Join::Refused(refused)) => self.refused(program, refused, now_ms),
                Line::Event(Join::ConfirmEarlierWork | Join::Working(_)) => return false,
                _ => return false,
            },
        };
        self.set_page(next)
    }

    fn add_event(&mut self, event: Add, now_ms: u64) -> Page {
        match event {
            Add::Code(code) => {
                self.connect_only = code.connect_only;
                if now_ms < code.expires_at_ms {
                    Page::Code(code)
                } else {
                    Page::Renewing
                }
            }
            Add::Confirm => Page::Confirm,
            Add::Taken => Page::Taken,
            Add::Waiting { by, .. } => Page::WaitingForDevice(by),
            Add::Resumed => Page::Adding,
            Add::Added(added) => {
                self.left = false;
                self.added = Some(added);
                Page::Adding
            }
            Add::Done(added) => {
                self.terminal();
                self.left = false;
                let page = if added.accepted {
                    self.counted = true;
                    if added
                        .membership
                        .works_with
                        .iter()
                        .all(|other| other.connected)
                    {
                        Page::Connected
                    } else {
                        Page::ConnectionPending
                    }
                } else {
                    Page::Review
                };
                self.added = Some(added);
                page
            }
            Add::Refused(refused) => self.refused(Program::Add, refused, now_ms),
        }
    }

    fn sign_in_event(&mut self, event: SignIn, now_ms: u64) -> Page {
        match event {
            SignIn::Link(link) => {
                self.browser = true;
                Page::SignInLink {
                    link,
                    browser_failed: false,
                }
            }
            SignIn::Waiting(_) => Page::SigningIn,
            SignIn::SignedIn(signed_in) => Page::SignedIn(signed_in.account.account_name),
            SignIn::Code(code) => Page::SignInCode(code),
            SignIn::Done(_) => {
                self.terminal();
                Page::SignInDone
            }
            SignIn::Refused(refused) => self.refused(Program::SignIn, refused, now_ms),
        }
    }

    fn terminal(&mut self) {
        if let Some(run) = &mut self.running {
            run.terminal = true;
        }
    }

    fn accepted(&mut self) -> Page {
        self.counted = true;
        self.next = Some(Program::Join);
        Page::Accepted
    }

    fn asks_about_earlier_work(&self, asks: bool) -> bool {
        self.page == Page::EarlierWork || (asks && !self.earlier_work_answered)
    }

    fn reset_account(&mut self) {
        self.connect_only = false;
        self.added = None;
        self.left = false;
        self.counted = false;
        self.earlier_work_answered = false;
        self.work_stays_apart = false;
    }

    fn refused(&mut self, program: Program, refusal: Refusal, now_ms: u64) -> Page {
        self.terminal();
        self.next = None;
        self.browser = false;
        match (program, refusal.code.as_str()) {
            (Program::Add, "already_added") => Page::AlreadyAdded,
            (Program::Add, "new_computer_unsupported") => Page::UsePreviousPage,
            (Program::Accept, "join_refused") if self.counted => Page::ConnectionRefused {
                sentence: plain(&refusal.message),
                retry: program,
            },
            (Program::Join, "connection_unconfirmed") => Page::ConnectionRefused {
                sentence: plain(
                    refusal
                        .message
                        .strip_suffix(" Try again.")
                        .unwrap_or(&refusal.message),
                ),
                retry: program,
            },
            (_, "not_in_account") => {
                self.reset_account();
                Page::Refused(Failure {
                    sentence: plain(&refusal.message),
                    retry: Program::Add,
                    retry_at_ms: None,
                    other_account: false,
                    not_added: false,
                    no_result: false,
                    retryable: true,
                    account: None,
                })
            }
            _ => {
                let retry_at_ms = refusal
                    .retry_after_s
                    .filter(|seconds| *seconds > 0)
                    .map(|seconds| now_ms.saturating_add(seconds.saturating_mul(1000)));
                Page::Refused(Failure {
                    sentence: plain(&refusal.message),
                    retry: self.retry_program(program),
                    retry_at_ms,
                    other_account: refusal.code == "in_other_account",
                    not_added: refusal.code == "not_added",
                    no_result: false,
                    retryable: refusal.code != "needs_terminal",
                    account: refusal.account,
                })
            }
        }
    }

    /// Only actual exit releases the program slot. A missing terminal line
    /// has no success meaning, even after an `added` or `accepted` line.
    pub fn ended(&mut self, exit: Option<i32>) -> bool {
        let Some(run) = self.running.take() else {
            return false;
        };
        if run.closing || run.terminal {
            return self.ready_for_hub_review();
        }
        self.next = None;
        self.browser = false;
        if matches!(run.program, Program::Add | Program::SignIn | Program::Join)
            && exit == Some(UNKNOWN_ARGUMENTS)
        {
            return self.set_page(Page::UsePreviousPage);
        }
        self.set_page(Page::Refused(Failure {
            sentence: FAILED.to_owned(),
            other_account: false,
            not_added: false,
            no_result: true,
            retryable: true,
            retry: self.retry_program(run.program),
            retry_at_ms: None,
            account: None,
        }))
    }

    fn retry_program(&self, program: Program) -> Program {
        // Once the press counted, a retry can finish the hub but does not
        // send a second standalone accept command.
        if program == Program::Accept && self.counted {
            Program::Join
        } else {
            program
        }
    }

    fn set_page(&mut self, page: Page) -> bool {
        if self.page == page {
            return false;
        }
        self.page = page;
        true
    }
}

fn plain(sentence: &str) -> String {
    sentence.replace('\'', "’")
}
