//! Signing a started Allow off the window's thread: the key store asks the
//! person, which can take as long as they take, and its reply comes back to
//! the app as a kept result, like any other arrival.

use alfonso_core::grant_approval::SigningJob;

use super::send::Report;
use super::{Completion, Live};
use crate::source::approval_key::store;

impl Live {
    /// Runs `job` once with `signer` on a thread that may wait. Its result
    /// is kept for the next poll under `attempt`, which alone may send it.
    pub(super) fn sign_grant_answer(&self, job: SigningJob, signer: store::Signer, attempt: u64) {
        // The promise to report is made before the work is handed over, so
        // a job that never runs, or a signer that panics, is still heard of.
        let mut signing = Signing {
            job: Some(job),
            report: Some(Report::new(self.out.clone(), attempt)),
        };
        self.runtime.spawn_blocking(move || {
            let Some(job) = signing.job.take() else {
                return;
            };
            let signed = job.run(&signer);
            if let Some(report) = signing.report.take() {
                report.send(Completion::Signed(signed));
            }
        });
    }
}

/// A signature under way, and the promise to tell the app how it ended.
struct Signing {
    job: Option<SigningJob>,
    report: Option<Report>,
}

impl Drop for Signing {
    fn drop(&mut self) {
        // The unrun job goes first: dropping it gives its reservation back
        // to the rules, which the report then finds.
        drop(self.job.take());
        if let Some(report) = self.report.take() {
            report.send(Completion::Dropped);
        }
    }
}
