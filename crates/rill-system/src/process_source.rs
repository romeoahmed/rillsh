//! Process stdout is a source; terminal stderr uses an owned, cancellable output helper.
use crate::{
    job::{Job, Termination, WaitOutcome, read_chunk},
    plan::Plan,
    report,
    resources::SourceError,
};
use std::{io, os::fd::OwnedFd};
use tokio::io::unix::AsyncFd;

/// Own a process, its byte transports and optional terminal output relay until closure.
#[must_use = "process sources must be exhausted or explicitly closed"]
pub struct ProcessSource {
    pub job: Job,
    plan: Plan,
    stdout: Option<AsyncFd<OwnedFd>>,
    stderr: Option<AsyncFd<OwnedFd>>,
    finished: bool,
    relay: Option<crate::writer::Writer>,
    relaying: bool,
}
impl ProcessSource {
    /// Transfer a committed job. Captured stderr requires an owned relay writer.
    pub const fn new(mut job: Job, plan: Plan, relay: Option<crate::writer::Writer>) -> Self {
        Self {
            stdout: job.stdout.take(),
            stderr: job.stderr.take(),
            job,
            plan,
            finished: false,
            relay,
            relaying: false,
        }
    }
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, SourceError> {
        loop {
            if self.relaying {
                self.relay
                    .as_mut()
                    .expect("terminal stderr writer")
                    .flush()
                    .await?;
                self.relaying = false;
            }
            if self.stdout.is_none() && self.stderr.is_none() && self.finished {
                self.job.reap()?;
                if let Some(relay) = self.relay.as_mut() {
                    relay.finish().await?;
                }
                self.relay = None;
                self.check(|_, _| false)?;
                return Ok(None);
            }
            tokio::select! {
                result = read_optional(self.stdout.as_ref()) => {
                    let bytes = result?;
                    if bytes.is_empty() { self.stdout.take(); }
                    else { return Ok(Some(bytes)); }
                }
                result = read_optional(self.stderr.as_ref()) => {
                    let bytes = result?;
                    if bytes.is_empty() { self.stderr.take(); }
                    else {
                        self.relay.as_mut().expect("terminal stderr writer").begin(bytes.into())?;
                        self.relaying = true;
                    }
                }
                state = self.job.wait(), if !self.finished => {
                    match state? {
                        WaitOutcome::Finished => self.finished = true,
                        WaitOutcome::Stopped => return Err(SourceError::Stopped),
                    }
                }
            }
        }
    }
    /// The resource table has already signaled every process group.
    pub async fn wait_suspended(&mut self) -> io::Result<()> {
        if let Some(relay) = self.relay.as_mut() {
            relay.suspend().await?;
        }
        self.job.wait().await.map(|_| ())
    }
    pub fn resume(&mut self) -> io::Result<()> {
        if let Some(relay) = self.relay.as_mut() {
            relay.resume()?;
        }
        self.job.resume()
    }
    pub async fn close(mut self) -> Result<(), SourceError> {
        // Snapshot before closing pipes: new SIGPIPE can be caused by this cutoff,
        // but an already observed failure must keep its original meaning.
        let wait_error = self.job.try_wait().err().map(SourceError::from);
        let finished_before_close: Vec<_> = self
            .job
            .terminations()
            .map(|status| status.is_some())
            .collect();
        self.stdout.take();
        self.stderr.take();
        let job_cleanup = self.job.cancel().await.map_err(SourceError::from);
        let relay_cleanup = if let Some(writer) = self.relay.as_mut() {
            writer.cancel().await
        } else {
            Ok(())
        };
        let stage_error = job_cleanup.as_ref().ok().and_then(|()| {
            self.check(|index, termination| {
                !finished_before_close[index]
                    && (self.job.cleanup_termination(index)
                        || (crate::job::is_sigpipe(termination)
                            && self.plan.output_connected(index)))
            })
            .err()
        });
        SourceError::combine(
            [
                wait_error,
                stage_error,
                relay_cleanup.err().map(SourceError::from),
                job_cleanup.err(),
            ]
            .into_iter()
            .flatten(),
        )
    }
    fn check(
        &self,
        expected_cutoff: impl Fn(usize, Termination) -> bool,
    ) -> Result<(), SourceError> {
        let terminations = self.job.completed_terminations()?;
        let policy = report::classify_cutoff(&self.plan, &terminations, |index| {
            expected_cutoff(index, terminations[index])
        });
        if let Some(index) = policy.failure {
            return Err(SourceError::Process {
                stage: index,
                code: report::exit_code(terminations[index]),
            });
        }
        Ok(())
    }
}
async fn read_optional(source: Option<&AsyncFd<OwnedFd>>) -> io::Result<Vec<u8>> {
    match source {
        Some(source) => read_chunk(source).await,
        None => std::future::pending().await,
    }
}
