//! Finalization is a traced continuation, so release callbacks can yield and fail safely.
use super::{Vm, descriptor, error_value, nominal};
use crate::stream::producer::{Handle, Phase, Producer, Protocol, Reason};
use crate::{Error, code::Instruction, host, value::Value};
use gc_arena::{Collect, Gc, Mutation, RefLock};
use rill_system::resources::SourceId;
use std::collections::HashSet;

pub(super) const MIN_REGISTRY_SWEEP: usize = 256;

pub enum After {
    Resume,
    Boundary,
}

enum Step<'gc> {
    Continue,
    ResumeCallback(super::callback::Handle<'gc>),
    Call(u64, Value<'gc>, Value<'gc>),
    Close(Vec<SourceId>),
    Done,
}

#[derive(Collect)]
#[collect(no_drop)]
enum Action<'gc> {
    Callback(super::callback::Handle<'gc>),
    CallbackDone(super::callback::Handle<'gc>),
    Producer(Handle<'gc>),
    Scope(u64),
    Invalidate(u64),
    Finish(Handle<'gc>),
    SecondCall(u64, Value<'gc>),
    CheckUnit,
    Close(#[collect(require_static)] Vec<SourceId>),
    Discard,
}
#[derive(Collect)]
#[collect(no_drop)]
pub struct Finalizer<'gc> {
    actions: Vec<Action<'gc>>,
    reply: Option<Value<'gc>>,
    raised: Option<Value<'gc>>,
    awaiting: bool,
    reason: Reason,
    #[collect(require_static)]
    outcome: Result<After, Error>,
}
impl<'gc> Vm<'gc> {
    pub(super) fn track_stream(&mut self, value: Value<'gc>) {
        if let Value::Stream(token) = value {
            self.streams.push(token);
            self.prune_retired();
        }
    }

    pub(super) fn prune_retired(&mut self) {
        if self.streams.len() + self.producers.len() < self.next_registry_sweep {
            return;
        }
        compact(
            &mut self.streams,
            self.frames.iter_mut().map(|frame| &mut frame.stream_base),
            |token| token.borrow().source.is_some(),
        );
        compact(
            &mut self.producers,
            self.frames.iter_mut().map(|frame| &mut frame.producer_base),
            |producer| !matches!(producer.borrow().phase, Phase::Closed),
        );
        self.next_registry_sweep =
            ((self.streams.len() + self.producers.len()) * 2).max(MIN_REGISTRY_SWEEP);
    }

    pub(super) fn owner(&self) -> u64 {
        self.frames.last().map_or(0, |frame| frame.owner)
    }
    pub(super) fn producer(
        &mut self,
        mc: &Mutation<'gc>,
        protocol: Protocol<'gc>,
    ) -> Result<Value<'gc>, Error> {
        let scope =
            self.next_scope.get().checked_add(1).ok_or_else(|| {
                Error::new("LimitExceeded", "resource scope identities exhausted")
            })?;
        self.next_scope.set(scope);
        let option = self.bundled("std:core")?.field("Option")?;
        let producer = Gc::new(
            mc,
            RefLock::new(Producer::new(protocol, self.owner(), scope, option)),
        );
        self.producers.push(producer);
        Ok(crate::stream::token(
            mc,
            self.owner(),
            crate::stream::Source::Producer(producer),
        ))
    }
    pub(super) fn scoped_call(&mut self, owner: u64, function: Value<'gc>, argument: Value<'gc>) {
        let mut frame = self.continuation(
            [Instruction::Call { tail: false }, Instruction::Return],
            false,
        );
        frame.owner = owner;
        self.frames.push(frame);
        self.stack.extend([function, argument]);
    }
    pub(super) fn start_cleanup(
        &mut self,
        producers: Vec<Handle<'gc>>,
        keys: Vec<SourceId>,
        reason: Reason,
        outcome: Result<After, Error>,
    ) {
        let mut actions = vec![Action::Close(keys)];
        actions.extend(producers.into_iter().rev().map(Action::Producer));
        actions.extend(self.pending_callbacks.drain(..).rev().map(Action::Callback));
        if !self.cancel_operations.is_empty() {
            actions.push(Action::Close(std::mem::take(&mut self.cancel_operations)));
        }
        let mut frame = self.continuation([Instruction::DriveCleanup, Instruction::Jump(0)], false);
        frame.finalizer = Some(Finalizer {
            actions,
            reply: None,
            raised: self.raised.take(),
            awaiting: false,
            reason,
            outcome,
        });
        self.frames.push(frame);
    }
    pub(super) fn finalize_boundary(&mut self) -> bool {
        let base = self.frames.last().expect("boundary frame").producer_base;
        let producers: Vec<_> = self.producers[base..]
            .iter()
            .copied()
            .filter(|producer| active(*producer))
            .collect();
        if producers.is_empty() {
            self.producers.truncate(base);
            return false;
        }
        self.frames.last_mut().expect("boundary frame").ip -= 1;
        self.start_cleanup(producers, Vec::new(), Reason::Closed, Ok(After::Boundary));
        true
    }
    pub(super) fn drive_cleanup(
        &mut self,
        mc: &Mutation<'gc>,
        fuel: &mut usize,
    ) -> Result<(), Error> {
        let mut cleanup = self
            .frames
            .last_mut()
            .expect("cleanup frame")
            .finalizer
            .take()
            .expect("finalizer");
        if cleanup.awaiting {
            cleanup.reply = Some(self.pop());
            cleanup.awaiting = false;
        }
        let result = self.cleanup_action(mc, &mut cleanup);
        self.frames.last_mut().expect("cleanup frame").finalizer = Some(cleanup);
        match result? {
            Step::Continue => {}
            Step::ResumeCallback(handle) => self.callback(mc, handle, None, fuel)?,
            Step::Call(owner, function, argument) => self.scoped_call(owner, function, argument),
            Step::Close(keys) => self.suspend(host::Request::Close(keys)),
            Step::Done => return self.finish_cleanup(mc),
        }
        Ok(())
    }
    fn cleanup_action(
        &self,
        mc: &Mutation<'gc>,
        cleanup: &mut Finalizer<'gc>,
    ) -> Result<Step<'gc>, Error> {
        let Some(action) = cleanup.actions.pop() else {
            return Ok(Step::Done);
        };
        match action {
            Action::Callback(handle) => return Ok(cleanup.callback(mc, handle)),
            Action::CallbackDone(handle) => cleanup.callback_done(mc, handle)?,
            Action::Producer(producer) => {
                if !active(producer) {
                    return Ok(Step::Continue);
                }
                let mut state = producer.borrow_mut(mc);
                let scope = state.scope;
                cleanup
                    .actions
                    .extend([Action::Finish(producer), Action::Scope(scope)]);
                if let Some((release, value)) = state.begin_close() {
                    let reason = self.close_reason(mc, &cleanup.reason)?;
                    cleanup
                        .actions
                        .extend([Action::CheckUnit, Action::SecondCall(scope, reason)]);
                    cleanup.awaiting = true;
                    return Ok(Step::Call(scope, release, value));
                }
            }
            Action::SecondCall(scope, reason) => {
                let function = cleanup.reply.take().expect("curried release");
                cleanup.awaiting = true;
                return Ok(Step::Call(scope, function, reason));
            }
            Action::CheckUnit => {
                if !matches!(cleanup.reply.take(), Some(Value::Unit)) {
                    return Err(Error::type_error("produce release must return Unit"));
                }
            }
            Action::Scope(scope) => {
                let keys = self
                    .resources
                    .iter()
                    .copied()
                    .filter(|key| self.resource_scopes.get(key) == Some(&scope))
                    .collect();
                cleanup
                    .actions
                    .extend([Action::Invalidate(scope), Action::Close(keys)]);
                cleanup.actions.extend(
                    self.producers
                        .iter()
                        .rev()
                        .copied()
                        .filter(|producer| producer.borrow().parent == scope && active(*producer))
                        .map(Action::Producer),
                );
            }
            Action::Invalidate(scope) => {
                for token in &self.streams {
                    if token.borrow().owner == scope {
                        token.borrow_mut(mc).source.take();
                    }
                }
            }
            Action::Finish(producer) => producer.borrow_mut(mc).finish(),
            Action::Close(keys) if !keys.is_empty() => {
                cleanup.actions.push(Action::Discard);
                cleanup.awaiting = true;
                return Ok(Step::Close(keys));
            }
            Action::Discard => {
                cleanup.reply.take();
            }
            Action::Close(_) => {}
        }
        Ok(Step::Continue)
    }
    fn close_reason(&self, mc: &Mutation<'gc>, reason: &Reason) -> Result<Value<'gc>, Error> {
        let namespace = self.bundled("std:seq")?.field("CloseReason")?;
        Ok(match reason {
            Reason::Exhausted => namespace.field("Exhausted")?,
            Reason::Closed => namespace.field("Closed")?,
            Reason::Cutoff => namespace.field("Cutoff")?,
            Reason::Cancelled => namespace.field("Cancelled")?,
            Reason::Failed(error) => nominal(
                mc,
                descriptor(namespace.field("Failed")?)?,
                [("error", error_value(mc, self.descriptors()?.error, error))],
            ),
        })
    }
    fn finish_cleanup(&mut self, mc: &Mutation<'gc>) -> Result<(), Error> {
        let frame = self.frames.pop().expect("cleanup frame");
        self.stack.truncate(frame.stack_base);
        let cleanup = frame.finalizer.expect("finalizer");
        match cleanup.outcome {
            Ok(After::Resume) => self.stack.push(Value::Unit),
            Ok(After::Boundary) => {}
            Err(error) => {
                self.raised = cleanup.raised;
                return self.fail(mc, error);
            }
        }
        Ok(())
    }
    fn defer_error(
        &mut self,
        mc: &Mutation<'gc>,
        checkpoint: usize,
        error: Error,
    ) -> Result<(), Error> {
        self.discard_callbacks(mc, self.callbacks(checkpoint));
        if self
            .frames
            .get(checkpoint)
            .is_some_and(|frame| frame.finalizer.is_some())
        {
            self.finished_contexts.extend(
                self.frames
                    .drain(checkpoint + 1..)
                    .filter_map(|frame| frame.code.context),
            );
            let frame = &mut self.frames[checkpoint];
            self.stack.truncate(frame.stack_base);
            frame.ip = 0;
            let cleanup = frame.finalizer.as_mut().expect("cleanup boundary");
            cleanup.awaiting = false;
            cleanup.reply = None;
            // A failed first application must not attempt to apply its missing result.
            while matches!(
                cleanup.actions.last(),
                Some(Action::SecondCall(..) | Action::CheckUnit | Action::Discard)
            ) {
                cleanup.actions.pop();
            }
            if !self.cancel_operations.is_empty() {
                cleanup
                    .actions
                    .push(Action::Close(std::mem::take(&mut self.cancel_operations)));
            }
            let raised = self.raised.take();
            if let Err(primary) = &mut cleanup.outcome
                && !primary.is_exit()
            {
                primary.attach(error);
            } else {
                cleanup.outcome = Err(error);
                cleanup.raised = raised;
            }
            return Ok(());
        }
        let Some(frame) = self.frames.get(checkpoint) else {
            return Err(error);
        };
        let (base, producer_base) = (frame.resource_base, frame.producer_base);
        let mut keys = Vec::new();
        let mut producers = Vec::new();
        for frame in &self.frames[checkpoint..] {
            if let Some(task) = &frame.stream {
                task.collect_cleanup(&mut keys, &mut producers);
            }
        }
        keys.extend(self.resources[base..].iter().copied());
        producers.extend(self.producers[producer_base..].iter().copied());
        let mut seen = HashSet::new();
        keys.retain(|key| self.resource_scopes.contains_key(key) && seen.insert(*key));
        let mut seen = HashSet::new();
        producers.retain(|producer| active(*producer) && seen.insert(Gc::as_ptr(*producer)));
        if keys.is_empty()
            && producers.is_empty()
            && self.pending_callbacks.is_empty()
            && self.cancel_operations.is_empty()
        {
            return Err(error);
        }
        let reason = if error.is_cancelled() {
            Reason::Cancelled
        } else if error.is_exit() {
            Reason::Closed
        } else {
            Reason::Failed(error.clone())
        };
        self.start_cleanup(producers, keys, reason, Err(error));
        Ok(())
    }
    fn error_checkpoint(&self) -> Option<usize> {
        // During shutdown only attempts inside an active release can catch a failure.
        let base = if self.aborting {
            self.frames
                .iter()
                .rposition(|frame| frame.finalizer.is_some())?
        } else {
            0
        };
        self.frames[base..]
            .iter()
            .rposition(|frame| frame.finalizer.is_some() || frame.attempt.is_some())
            .map(|index| base + index)
    }
    pub fn fail(&mut self, mc: &Mutation<'gc>, error: Error) -> Result<(), Error> {
        self.aborting |= error.is_cancelled() || error.is_exit();
        let checkpoint = self.error_checkpoint();
        let Err(error) = self.defer_error(mc, checkpoint.unwrap_or(0), error) else {
            return Ok(());
        };
        if let Some(index) = checkpoint {
            self.catch_error(mc, index, &error);
            return Ok(());
        }
        self.abort();
        Err(error)
    }
    pub fn interrupt(&mut self, mc: &Mutation<'gc>) -> Result<(), Error> {
        self.stop(mc, true)
    }
    pub fn stop(&mut self, mc: &Mutation<'gc>, cancelled: bool) -> Result<(), Error> {
        self.aborting = true;
        let error = if cancelled {
            Error::cancelled("evaluation cancelled")
        } else {
            Error::session_exit()
        };
        if let Some(cleanup) = self
            .frames
            .iter_mut()
            .find_map(|frame| frame.finalizer.as_mut())
        {
            match &mut cleanup.outcome {
                Ok(_) => cleanup.outcome = Err(error),
                Err(primary) if cancelled && !primary.is_cancelled() => {
                    let previous = std::mem::replace(primary, error);
                    primary.attach(previous);
                }
                Err(_) => return Ok(()),
            }
            cleanup.raised = None;
            return Ok(());
        }
        let callbacks: Vec<_> = self
            .callbacks(0)
            .into_iter()
            .filter(|handle| {
                handle
                    .borrow()
                    .vm
                    .as_ref()
                    .is_some_and(|child| child.cleaning())
            })
            .collect();
        if !callbacks.is_empty() {
            for handle in callbacks {
                let mut state = handle.borrow_mut(mc);
                if let Some(child) = state.vm.as_mut()
                    && let Err(error) = child.stop(mc, cancelled)
                {
                    state.error = Some(error);
                    state.vm = None;
                }
            }
            return Ok(());
        }
        self.callback_reply = None;
        self.callback_start = None;
        self.host_request = None;
        self.host_origin = None;
        self.request = None;
        self.fail(mc, error)
    }
    pub(super) fn primary_error(&self) -> Option<Error> {
        self.frames
            .iter()
            .find_map(|frame| {
                frame
                    .finalizer
                    .as_ref()
                    .and_then(|cleanup| cleanup.outcome.as_ref().err().cloned())
            })
            .filter(|error| !error.is_exit() && !error.is_cancelled())
    }
    pub fn cleaning(&self) -> bool {
        self.frames.iter().any(|frame| {
            frame.finalizer.is_some() || frame.stream.as_ref().is_some_and(|task| task.cleaning())
        })
    }
}
fn active(producer: Handle<'_>) -> bool {
    !matches!(producer.borrow().phase, Phase::Closing | Phase::Closed)
}

/// Rebase nested frame checkpoints as retired entries disappear. Keep one entry per
/// nonempty segment so statement escape checks also see already-consumed stream aliases.
fn compact<'a, T: Copy>(
    entries: &mut Vec<T>,
    checkpoints: impl Iterator<Item = &'a mut usize>,
    live: impl Fn(T) -> bool,
) {
    let len = entries.len();
    let mut start = 0;
    let mut kept = 0;
    let mut compact_to = |end| {
        for index in start..end {
            let entry = entries[index];
            if index == start || live(entry) {
                entries[kept] = entry;
                kept += 1;
            }
        }
        start = end;
        kept
    };
    for checkpoint in checkpoints {
        *checkpoint = compact_to(*checkpoint);
    }
    let kept = compact_to(len);
    entries.truncate(kept);
}

impl<'gc> Finalizer<'gc> {
    fn callback(&mut self, mc: &Mutation<'gc>, handle: super::callback::Handle<'gc>) -> Step<'gc> {
        let mut state = handle.borrow_mut(mc);
        if !state.closing {
            state.closing = true;
            state.retained_error = state.vm.as_ref().and_then(|child| child.primary_error());
            if let Some(child) = state.vm.as_mut()
                && let Err(error) = child.stop(mc, false)
            {
                state.error = Some(error);
                state.vm = None;
            }
        }
        self.actions.push(Action::CallbackDone(handle));
        if state.vm.is_some() {
            self.awaiting = true;
            Step::ResumeCallback(handle)
        } else {
            Step::Continue
        }
    }
    fn callback_done(
        &mut self,
        mc: &Mutation<'gc>,
        handle: super::callback::Handle<'gc>,
    ) -> Result<(), Error> {
        self.reply.take();
        let mut state = handle.borrow_mut(mc);
        if state.vm.is_some() {
            self.actions.push(Action::Callback(handle));
        } else {
            let error = state.error.take().filter(|error| !error.is_exit());
            if let Some(mut primary) = state.retained_error.take() {
                if let Some(error) = error {
                    primary.attach(error);
                }
                return Err(primary);
            }
            if let Some(error) = error {
                return Err(error);
            }
        }
        Ok(())
    }
}
