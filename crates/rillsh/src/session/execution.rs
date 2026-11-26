//! Foreground waits retain transports and partial captures across interactive suspension.
use super::Session;
use rill_runtime::{
    Error,
    host::{Response, RunMode},
};
use rill_system::{
    job::{Job, LaunchMode, State, read_chunk},
    plan::Plan,
};
use std::{
    io,
    os::fd::OwnedFd,
    sync::atomic::{AtomicUsize, Ordering},
};
use tokio::io::unix::AsyncFd;

#[derive(Clone, Copy)]
pub(super) enum RunOutput {
    Command(RunMode),
    Glob,
}
impl RunOutput {
    pub const fn captures(self) -> bool {
        matches!(self, Self::Command(RunMode::Capture) | Self::Glob)
    }
}

pub(super) struct Running {
    id: i64,
    plan: Plan,
    pub output: RunOutput,
    pub job: Job,
    committed: bool,
    stdout: Capture,
    stderr: Capture,
    retained: AtomicUsize,
    limit: usize,
    modes: Option<rustix::termios::Termios>,
}
struct Capture {
    source: Option<AsyncFd<OwnedFd>>,
    bytes: Vec<u8>,
}
impl Capture {
    async fn drain(&mut self, limit: usize, retained: &AtomicUsize) -> io::Result<()> {
        while let Some(source) = &self.source {
            let chunk = read_chunk(source).await?;
            if chunk.is_empty() {
                self.source.take();
                break;
            }
            if let Err(used) = retained.try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                used.checked_add(chunk.len())
                    .filter(|total| *total <= limit)
            }) {
                let observed = used as u128 + chunk.len() as u128;
                return Err(io::Error::new(
                    io::ErrorKind::FileTooLarge,
                    format!(
                        "capture observed {observed} bytes across stdout and stderr (limit {limit})"
                    ),
                ));
            }
            self.bytes.extend(chunk);
        }
        Ok(())
    }
}
impl Running {
    pub fn reads_stdin(&self) -> bool {
        !self.output.captures()
            && self
                .plan
                .stages
                .first()
                .is_some_and(rill_system::plan::Stage::uses_input)
    }

    pub fn response(self) -> Result<Response, rill_system::resources::SourceError> {
        let terminations = self.job.completed_terminations()?;
        let RunOutput::Command(mode) = self.output else {
            return super::glob::response(&terminations, &self.stdout.bytes, &self.stderr.bytes);
        };
        Ok(Response::Run {
            id: self.id,
            mode,
            plan: self.plan,
            terminations,
            stdout: self.stdout.bytes,
            stderr: self.stderr.bytes,
            cancelled: false,
        })
    }

    pub async fn advance(
        &mut self,
        terminal: Option<&rill_system::terminal::Terminal>,
    ) -> io::Result<()> {
        if !self.committed {
            if !self.output.captures()
                && let Some(terminal) = terminal
            {
                terminal.handoff(
                    self.job
                        .group()
                        .ok_or_else(|| io::Error::other("missing process group"))?,
                )?;
            }
            self.job.commit().await?;
            self.committed = true;
        }
        tokio::try_join!(
            self.stdout.drain(self.limit, &self.retained),
            self.stderr.drain(self.limit, &self.retained),
            async {
                match self.job.wait().await? {
                    State::Finished => Ok(()),
                    State::Stopped => Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        "foreground job stopped",
                    )),
                    State::Running => unreachable!("wait returns a settled state"),
                }
            }
        )
        .map(|_| ())
    }

    pub async fn suspend(&mut self, terminal: &rill_system::terminal::Terminal) -> io::Result<()> {
        self.job.signal(rustix::process::Signal::STOP)?;
        self.job.wait().await?;
        if !self.output.captures() {
            self.modes = Some(terminal.modes()?);
        }
        Ok(())
    }
    pub fn resume(&mut self, terminal: &rill_system::terminal::Terminal) -> io::Result<()> {
        if !self.output.captures() {
            terminal.handoff(
                self.job
                    .group()
                    .ok_or_else(|| io::Error::other("missing process group"))?,
            )?;
            if let Some(modes) = &self.modes {
                terminal.set_modes(modes)?;
            }
        }
        self.job.resume()
    }
}
#[expect(
    clippy::future_not_send,
    reason = "Session futures borrow the traced VM on the current-thread coordinator"
)]
impl Session {
    pub(super) async fn run(
        &mut self,
        plan: Plan,
        mode: RunMode,
        max_bytes: usize,
    ) -> Result<Response, Error> {
        let run = self
            .prepare_run(plan, RunOutput::Command(mode), max_bytes)
            .await?;
        self.continue_run(run).await
    }

    pub(super) async fn prepare_run(
        &mut self,
        plan: Plan,
        output: RunOutput,
        max_bytes: usize,
    ) -> Result<Running, Error> {
        let capture = output.captures();
        self.check_input_lease(&plan, capture)?;
        let id = self.jobs.allocate()?;
        let mut job = Job::prepare(
            &self.launcher,
            &plan,
            &self.snapshot,
            if capture {
                LaunchMode::Capture
            } else {
                LaunchMode::Foreground
            },
        )
        .await?;
        let stdout = Capture {
            source: job.stdout.take(),
            bytes: Vec::new(),
        };
        let stderr = Capture {
            source: job.stderr.take(),
            bytes: Vec::new(),
        };
        Ok(Running {
            id,
            plan,
            output,
            job,
            stdout,
            stderr,
            committed: false,
            retained: AtomicUsize::new(0),
            limit: max_bytes,
            modes: None,
        })
    }
    pub(super) async fn continue_run(&mut self, mut run: Running) -> Result<Response, Error> {
        let capture = run.output.captures();
        let execution = run.advance(self.terminal.as_ref());
        let result = tokio::select! {
            result = execution => result,
            _ = self.interrupt.recv(), if !self.engine.cleaning() => {
                self.interrupted = true;
                Err(io::Error::new(io::ErrorKind::Interrupted, "evaluation cancelled"))
            }
            () = super::stop_event(&mut self.stop), if self.terminal.is_some() && !self.engine.cleaning() => {
                self.suspend_requested = true;
                Err(io::Error::new(io::ErrorKind::WouldBlock, "evaluation stopped"))
            }
        };
        if self.terminal.is_some()
            && !self.engine.cleaning()
            && (self.suspend_requested
                || result
                    .as_ref()
                    .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock))
        {
            self.suspend_requested = true;
            self.pending = Some(super::continuation::Pending::Run(Box::new(run)));
            return Ok(Response::Unit);
        }
        let restoration = self
            .terminal
            .as_ref()
            .map_or(Ok(()), rill_system::terminal::Terminal::restore);
        let result = Error::combine(
            [result.err(), restoration.err()]
                .into_iter()
                .flatten()
                .map(Error::from),
        );
        match result {
            Ok(()) => {
                run.job.reap()?;
                if !capture && !self.engine.cleaning() && run.job.interrupted() {
                    self.interrupted = true;
                    return Err(Error::cancelled("foreground evaluation cancelled"));
                }
                run.response().map_err(Error::from)
            }
            Err(mut error) => {
                if let Err(cleanup) = run.job.cancel().await {
                    error.notes.push(cleanup.to_string());
                }
                if self.interrupted
                    || (!capture && !self.engine.cleaning() && run.job.interrupted())
                {
                    self.interrupted = true;
                    let mut cancelled = Error::cancelled("foreground evaluation cancelled");
                    cancelled.notes = error.notes;
                    return Err(cancelled);
                }
                Err(error)
            }
        }
    }
}
