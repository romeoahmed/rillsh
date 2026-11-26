//! An explicit pull stack suspends through the ordinary VM callback and host protocols.
use super::{
    Node, Source,
    producer::{self, Callback, Handle, Reason},
};
use crate::{Error, host::Request, native::budget::Budget, operations::list, value::Value};
use gc_arena::{Collect, Gc, Mutation, RefLock};

#[derive(Collect)]
#[collect(no_drop)]
pub enum Consumer<'gc> {
    One,
    Through(#[collect(require_static)] Option<rill_system::plan::Plan>),
    Collect {
        values: Vec<Value<'gc>>,
        max_items: usize,
        #[collect(require_static)]
        budget: Budget,
    },
    Bytes {
        bytes: Vec<u8>,
        limit: usize,
    },
    Fold {
        step: Value<'gc>,
        accumulator: Value<'gc>,
        until: bool,
    },
    Each(Value<'gc>),
    Write {
        stderr: bool,
    },
    File {
        #[collect(require_static)]
        path: Option<std::path::PathBuf>,
        append: bool,
        #[collect(require_static)]
        sink: Option<rill_system::resources::SourceId>,
    },
    Display,
    Close,
}
#[derive(Clone, Copy, Collect)]
#[collect(no_drop)]
enum Action<'gc> {
    Pull(Node<'gc>),
    Produced(Handle<'gc>, Callback),
    External(Node<'gc>),
    Lined(Gc<'gc, RefLock<super::lines::Lines<'gc>>>),
    Zipped(Gc<'gc, RefLock<super::Zip<'gc>>>),
    Merged(Gc<'gc, RefLock<super::merge::Merge<'gc>>>),
    Opened,
    FileOpened,
    WaitWrite(#[collect(require_static)] rill_system::resources::SourceId),
    FeedInput(Node<'gc>),
    FeedWritten(Node<'gc>),
    Map(Value<'gc>),
    Mapped,
    FlatInput(Node<'gc>),
    FlatMapped(Node<'gc>),
    FlatItem(Node<'gc>),
    FlatClose(Node<'gc>),
    FlatRelease(Node<'gc>),
    FlatRetired(Node<'gc>),
    Filter {
        source: Node<'gc>,
        predicate: Value<'gc>,
    },
    Filtered {
        source: Node<'gc>,
        item: Value<'gc>,
    },
    Dropped(Node<'gc>),
    Unfolded {
        source: Node<'gc>,
        step: Value<'gc>,
    },
    Folded,
    Discard,
}
#[derive(Collect)]
#[collect(no_drop)]
pub struct Task<'gc> {
    pub(super) source: Node<'gc>,
    consumer: Consumer<'gc>,
    actions: Vec<Action<'gc>>,
    item: Option<Value<'gc>>,
    reply: Option<Value<'gc>>,
    #[collect(require_static)]
    pub(super) error: Option<Box<Error>>,
    pub awaiting: bool,
    finished: Option<Value<'gc>>,
    #[collect(require_static)]
    owned: Vec<rill_system::resources::SourceId>,
    producers: Vec<Handle<'gc>>,
    merges: Vec<Gc<'gc, RefLock<super::merge::Merge<'gc>>>>,
    settled: bool,
}
pub enum Step<'gc> {
    Yield,
    Callback(
        crate::vm::callback::Handle<'gc>,
        Option<(Option<u64>, Value<'gc>, Value<'gc>)>,
    ),
    DiscardCallbacks(Vec<crate::vm::callback::Handle<'gc>>),
    Call(Value<'gc>, Value<'gc>),
    ScopedCall(u64, Value<'gc>, Value<'gc>),
    Finalize(Vec<Handle<'gc>>, Reason),
    Host(Request),
    Done(Value<'gc>),
}
impl<'gc> Task<'gc> {
    pub fn new(source: Node<'gc>, consumer: Consumer<'gc>) -> Self {
        let actions = if matches!(consumer, Consumer::Close | Consumer::Through(_)) {
            Vec::new()
        } else {
            vec![Action::Pull(source)]
        };
        let mut owned = Vec::new();
        let mut producers = Vec::new();
        let mut merges = Vec::new();
        // Merge branches borrow their graph from the enclosing consumer. Scanning it
        // on every single-item pull adds work without transferring any ownership.
        if !matches!(consumer, Consumer::One) {
            walk(source, |source| match source {
                Source::External(key) | Source::Feed { sink: key, .. } => owned.push(key),
                Source::Producer(producer) => producers.push(producer),
                Source::Merge(merge) => merges.push(merge),
                _ => {}
            });
        }
        Self {
            source,
            consumer,
            actions,
            item: None,
            reply: None,
            error: None,
            awaiting: false,
            finished: None,
            owned,
            producers,
            merges,
            settled: false,
        }
    }
    pub(super) fn pull_one(source: Node<'gc>) -> Self {
        Self::new(source, Consumer::One)
    }
    pub const fn resume(&mut self, value: Value<'gc>) {
        self.reply = Some(value);
        self.awaiting = false;
    }
    pub fn resume_operation(
        &mut self,
        mc: &Mutation<'gc>,
        index: usize,
        result: Result<crate::host::Response, Error>,
    ) -> Result<(), Error> {
        let merge = self.resume_merge().ok_or_else(|| {
            Error::new("RuntimeError", "callback reply has no merge continuation")
        })?;
        merge.borrow_mut(mc).resume_operation(mc, index, result);
        Ok(())
    }
    pub fn resume_read_error(&mut self, mc: &Mutation<'gc>, index: usize, error: Error) {
        if let Some(merge) = self.resume_merge() {
            merge.borrow_mut(mc).resume_error(mc, index, error);
        } else {
            self.error = Some(Box::new(error));
        }
    }
    fn resume_merge(&mut self) -> Option<Gc<'gc, RefLock<super::merge::Merge<'gc>>>> {
        self.awaiting = false;
        let Action::Merged(merge) = *self.actions.last()? else {
            return None;
        };
        self.actions.pop();
        Some(merge)
    }
    pub fn advance(&mut self, mc: &Mutation<'gc>) -> Result<Step<'gc>, Error> {
        if let Some(error) = self.error.take() {
            return Err(*error);
        }
        if let Consumer::Through(plan) = &mut self.consumer
            && let Some(plan) = plan.take()
        {
            self.actions.push(Action::Opened);
            self.awaiting = true;
            return Ok(Step::Host(Request::Through(plan)));
        }
        if let Consumer::File { path, append, .. } = &mut self.consumer
            && let Some(path) = path.take()
        {
            self.actions.push(Action::FileOpened);
            self.awaiting = true;
            return Ok(Step::Host(Request::OpenFile {
                path,
                append: Some(*append),
            }));
        }
        for _ in 0..64 {
            if let Some(action) = self.actions.pop() {
                if let Some(step) = self.action(mc, action)? {
                    self.awaiting = true;
                    return Ok(step);
                }
            } else if let Some(item) = self.item.take() {
                if let Some(step) = self.consume(mc, item)? {
                    self.awaiting = true;
                    return Ok(step);
                }
            } else {
                if !self.settled && !matches!(self.consumer, Consumer::One | Consumer::Through(_)) {
                    self.settle_graph();
                }
                let value = self.finished.take().unwrap_or_else(|| self.finish(mc));
                if !self.merges.is_empty() {
                    self.finished = Some(value);
                    self.actions.push(Action::Discard);
                    self.awaiting = true;
                    let callbacks = self.callbacks();
                    self.merges.clear();
                    return Ok(Step::DiscardCallbacks(callbacks));
                }
                if !self.producers.is_empty() {
                    self.finished = Some(value);
                    self.actions.push(Action::Discard);
                    self.awaiting = true;
                    let reason = if matches!(self.consumer, Consumer::Close) {
                        Reason::Closed
                    } else {
                        Reason::Cutoff
                    };
                    return Ok(Step::Finalize(std::mem::take(&mut self.producers), reason));
                }
                if !self.owned.is_empty() {
                    self.finished = Some(value);
                    self.actions.push(Action::Discard);
                    self.awaiting = true;
                    return Ok(Step::Host(Request::Close(std::mem::take(&mut self.owned))));
                }
                return Ok(Step::Done(value));
            }
        }
        Ok(Step::Yield)
    }
    /// Retain the live graph through cleanup, including dynamically opened flat-map children.
    fn settle_graph(&mut self) {
        walk(self.source, |source| match source {
            Source::External(key) | Source::Feed { sink: key, .. }
                if !self.owned.contains(&key) =>
            {
                self.owned.push(key);
            }
            Source::Producer(producer)
                if !self.producers.iter().any(|p| Gc::ptr_eq(*p, producer)) =>
            {
                self.producers.push(producer);
            }
            Source::Merge(merge) if !self.merges.iter().any(|m| Gc::ptr_eq(*m, merge)) => {
                self.merges.push(merge);
            }
            _ => {}
        });
        self.settled = true;
    }
    fn action(
        &mut self,
        mc: &Mutation<'gc>,
        action: Action<'gc>,
    ) -> Result<Option<Step<'gc>>, Error> {
        match action {
            Action::Produced(producer, callback) => return self.produced(mc, producer, callback),
            Action::FileOpened => {
                let Some(Value::Stream(token)) = self.reply.take() else {
                    unreachable!("file sink response")
                };
                let Some(Source::External(key)) = token.borrow_mut(mc).source.take() else {
                    unreachable!("file sink identity")
                };
                let Consumer::File { sink, .. } = &mut self.consumer else {
                    unreachable!("file consumer")
                };
                *sink = Some(key);
                self.owned.push(key);
            }
            Action::Opened => {
                self.finished = Some(super::feed::opened(
                    mc,
                    self.source,
                    self.reply.take().expect("through launch"),
                ));
                self.owned.clear();
                self.producers.clear();
            }
            Action::FeedInput(source) => {
                if let Some(key) = super::feed::received(mc, source, self.item.take())? {
                    self.settle_graph();
                    self.actions.push(Action::Discard);
                    return Ok(Some(Step::Host(Request::Send { key, bytes: None })));
                }
                self.actions.push(Action::Pull(source));
            }
            Action::WaitWrite(key) => {
                self.reply.take();
                return Ok(Some(Step::Host(Request::ReadSources {
                    keys: vec![key],
                    wait: true,
                })));
            }
            Action::FeedWritten(source) => self.feed_written(source)?,
            Action::External(source) => {
                let reply = self.reply.take().expect("source response");
                let (_, values) = super::merge::ready(reply)?;
                let Value::List(values) = values else {
                    return Err(Error::type_error("invalid source response"));
                };
                self.item = values.as_slice().first().copied();
                if self.item.is_none() {
                    *source.borrow_mut(mc) = Source::Empty;
                }
            }
            Action::Lined(buffer) => buffer.borrow_mut(mc).received(self.item.take())?,
            Action::Pull(source) => return self.pull(mc, source),
            Action::Zipped(zip) => self.zipped(mc, zip),
            Action::Merged(merge) => {
                merge
                    .borrow_mut(mc)
                    .resume(mc, self.reply.take().expect("merge response"))?;
            }
            Action::Map(transform) => {
                if let Some(item) = self.item.take() {
                    self.actions.push(Action::Mapped);
                    return Ok(Some(Step::Call(transform, item)));
                }
            }
            Action::Mapped => self.item = self.reply.take(),
            action @ (Action::FlatInput(_)
            | Action::FlatMapped(_)
            | Action::FlatItem(_)
            | Action::FlatClose(_)
            | Action::FlatRelease(_)
            | Action::FlatRetired(_)) => return self.flat_action(mc, action),
            Action::Filter { source, predicate } => {
                if let Some(item) = self.item.take() {
                    self.actions.push(Action::Filtered { source, item });
                    return Ok(Some(Step::Call(predicate, item)));
                }
            }
            Action::Filtered { source, item } => match self.reply.take() {
                Some(Value::Bool(true)) => self.item = Some(item),
                Some(Value::Bool(false)) => self.actions.push(Action::Pull(source)),
                _ => return Err(Error::type_error("filter predicate must return Bool")),
            },
            Action::Dropped(source) => {
                let mut data = source.borrow_mut(mc);
                let Source::Drop { remaining, .. } = &mut *data else {
                    unreachable!("drop continuation")
                };
                if self.item.take().is_some() {
                    *remaining -= 1;
                    self.actions.push(Action::Pull(source));
                }
            }
            Action::Unfolded { source, step } => self.unfolded(mc, source, step)?,
            Action::Folded => self.folded(mc)?,
            Action::Discard => {
                self.reply.take();
            }
        }
        Ok(None)
    }
    fn flat_action(
        &mut self,
        mc: &Mutation<'gc>,
        action: Action<'gc>,
    ) -> Result<Option<Step<'gc>>, Error> {
        match action {
            Action::FlatInput(source) => {
                if let Some(item) = self.item.take() {
                    let Source::FlatMap { transform, .. } = *source.borrow() else {
                        unreachable!("flat_map source")
                    };
                    self.actions.push(Action::FlatMapped(source));
                    return Ok(Some(Step::Call(transform, item)));
                }
            }
            Action::FlatMapped(source) => {
                let Source::FlatMap { owner, .. } = *source.borrow() else {
                    unreachable!("flat_map source")
                };
                let inner = match self.reply.take().expect("flat_map callback") {
                    Value::List(values) => super::node(mc, Source::Items(values)),
                    value @ Value::Stream(_) => super::consume(mc, value, owner)?,
                    _ => {
                        return Err(Error::type_error(
                            "flat_map callback requires List or Stream",
                        ));
                    }
                };
                walk(inner, |source| {
                    if let Source::Merge(merge) = source {
                        self.merges.push(merge);
                    }
                });
                let mut data = source.borrow_mut(mc);
                let Source::FlatMap { inner: current, .. } = &mut *data else {
                    unreachable!("flat_map source")
                };
                *current = Some(inner);
                self.actions.push(Action::Pull(source));
            }
            Action::FlatItem(source) => {
                if self.item.is_none() {
                    self.actions.push(Action::FlatClose(source));
                    let mut callbacks = Vec::new();
                    if let Some(inner) = flat_inner(source) {
                        walk(inner, |source| {
                            if let Source::Merge(merge) = source {
                                callbacks.extend(merge.borrow().callbacks());
                            }
                        });
                    }
                    if !callbacks.is_empty() {
                        return Ok(Some(Step::DiscardCallbacks(callbacks)));
                    }
                }
            }
            Action::FlatClose(source) => {
                self.actions.push(Action::FlatRelease(source));
                let keys = flat_inner(source).map_or_else(Vec::new, resources);
                if !keys.is_empty() {
                    return Ok(Some(Step::Host(Request::Close(keys))));
                }
            }
            Action::FlatRelease(source) => {
                self.reply.take();
                self.actions.push(Action::FlatRetired(source));
                let producers = flat_inner(source).map_or_else(Vec::new, producer::handles);
                if !producers.is_empty() {
                    return Ok(Some(Step::Finalize(producers, Reason::Cutoff)));
                }
            }
            Action::FlatRetired(source) => {
                self.reply.take();
                let mut data = source.borrow_mut(mc);
                let Source::FlatMap { inner, .. } = &mut *data else {
                    unreachable!("flat_map source")
                };
                if let Some(inner) = inner.take() {
                    walk(inner, |source| {
                        if let Source::Merge(merge) = source {
                            self.merges.retain(|entry| !Gc::ptr_eq(*entry, merge));
                        }
                    });
                }
                self.actions.push(Action::Pull(source));
            }
            _ => unreachable!("flat_map continuation"),
        }
        Ok(None)
    }
    fn produced(
        &mut self,
        mc: &Mutation<'gc>,
        producer: Handle<'gc>,
        callback: Callback,
    ) -> Result<Option<Step<'gc>>, Error> {
        let reply = self.reply.take().expect("producer callback result");
        match callback {
            Callback::Acquire => {
                producer.borrow_mut(mc).acquired(reply)?;
                self.actions
                    .push(Action::Pull(super::node(mc, Source::Producer(producer))));
            }
            Callback::Step => {
                self.item = producer.borrow_mut(mc).stepped(reply)?;
                if self.item.is_none() {
                    self.actions.push(Action::Discard);
                    return Ok(Some(Step::Finalize(vec![producer], Reason::Exhausted)));
                }
            }
        }
        Ok(None)
    }
    fn feed_written(&mut self, source: Node<'gc>) -> Result<(), Error> {
        let (_, response) = super::merge::ready(self.reply.take().expect("write response"))?;
        let Value::List(values) = response else {
            unreachable!("write response list")
        };
        let [Value::Bool(open)] = values.as_slice() else {
            unreachable!("write acknowledgment")
        };
        if *open {
            self.actions.push(Action::Pull(source));
        } else {
            self.settle_graph();
        }
        Ok(())
    }
    fn folded(&mut self, mc: &Mutation<'gc>) -> Result<(), Error> {
        let reply = self.reply.take().expect("fold callback result");
        let Consumer::Fold {
            accumulator, until, ..
        } = &mut self.consumer
        else {
            unreachable!("fold continuation")
        };
        let (stop, value) = if *until {
            let Value::List(values) = reply else {
                return Err(Error::type_error("fold_until requires Control"));
            };
            let [Value::Bool(stop), value] = values.as_slice() else {
                return Err(Error::type_error("fold_until requires Control"));
            };
            (*stop, *value)
        } else {
            (false, reply)
        };
        *accumulator = value;
        if stop {
            self.actions.clear();
            *self.source.borrow_mut(mc) = Source::Empty;
        }
        Ok(())
    }
    fn zipped(&mut self, mc: &Mutation<'gc>, handle: Gc<'gc, RefLock<super::Zip<'gc>>>) {
        let mut zip = handle.borrow_mut(mc);
        if let Some(item) = self.item.take() {
            zip.tuple.push(item);
            if zip.tuple.len() == zip.inputs.len() {
                self.item = Some(list(mc, std::mem::take(&mut zip.tuple)));
            } else {
                self.actions.extend([
                    Action::Zipped(handle),
                    Action::Pull(zip.inputs[zip.tuple.len()]),
                ]);
            }
        } else {
            zip.tuple.clear();
            zip.ended = true;
        }
    }
    fn unfolded(
        &mut self,
        mc: &Mutation<'gc>,
        source: Node<'gc>,
        step: Value<'gc>,
    ) -> Result<(), Error> {
        let reply = self.reply.take().expect("unfold callback result");
        let Value::List(values) = reply else {
            return Err(Error::type_error(
                "unfold step requires Option of [item, next_state]",
            ));
        };
        match values.as_slice() {
            [] => *source.borrow_mut(mc) = Source::Empty,
            [item, state] => {
                *source.borrow_mut(mc) = Source::Unfold {
                    step,
                    state: *state,
                };
                self.item = Some(*item);
            }
            _ => {
                return Err(Error::type_error(
                    "unfold step requires Option of [item, next_state]",
                ));
            }
        }
        Ok(())
    }
    fn pull(&mut self, mc: &Mutation<'gc>, source: Node<'gc>) -> Result<Option<Step<'gc>>, Error> {
        let data = *source.borrow();
        match data {
            Source::FlatMap { input, inner, .. } => {
                self.actions.extend(
                    inner.map_or([Action::FlatInput(source), Action::Pull(input)], |inner| {
                        [Action::FlatItem(source), Action::Pull(inner)]
                    }),
                );
            }
            Source::Producer(producer) => return self.pull_producer(mc, producer),
            Source::Feed { .. } => match super::feed::pull(mc, source) {
                super::feed::Pull::Input(input) => self
                    .actions
                    .extend([Action::FeedInput(source), Action::Pull(input)]),
                super::feed::Pull::Send(key, bytes) => {
                    self.actions
                        .extend([Action::FeedWritten(source), Action::WaitWrite(key)]);
                    return Ok(Some(Step::Host(Request::Send {
                        key,
                        bytes: Some(bytes),
                    })));
                }
            },
            Source::External(key) => return Ok(Some(self.external(source, key))),
            Source::Lines { input, buffer } => match buffer.borrow_mut(mc).poll(mc)? {
                super::lines::Poll::Item(value) => self.item = Some(value),
                super::lines::Poll::End => self.item = None,
                super::lines::Poll::Continue => self.actions.push(Action::Pull(source)),
                super::lines::Poll::NeedInput => self.actions.extend([
                    Action::Pull(source),
                    Action::Lined(buffer),
                    Action::Pull(input),
                ]),
            },
            Source::Merge(merge) => match merge.borrow_mut(mc).advance(mc)? {
                Step::Done(value) => {
                    let Value::List(values) = value else {
                        unreachable!("merge item")
                    };
                    self.item = values.as_slice().first().copied();
                }
                Step::Yield => self.actions.push(Action::Pull(source)),
                step => {
                    self.actions
                        .extend([Action::Pull(source), Action::Merged(merge)]);
                    return Ok(Some(step));
                }
            },
            Source::Zip(zip) if zip.borrow().ended => self.item = None,
            Source::Zip(zip) => {
                let input = zip.borrow().inputs[0];
                self.actions
                    .extend([Action::Zipped(zip), Action::Pull(input)]);
            }
            Source::Empty => self.item = None,
            Source::Items(values) => {
                self.item = values.as_slice().first().copied();
                *source.borrow_mut(mc) = values.suffix(1).map_or(Source::Empty, Source::Items);
            }
            Source::Chunks(bytes) => {
                self.item = (!bytes.0.is_empty()).then_some(Value::Bytes(bytes));
                *source.borrow_mut(mc) = Source::Empty;
            }
            Source::Unfold { step, state } => {
                self.actions.push(Action::Unfolded { source, step });
                return Ok(Some(Step::Call(step, state)));
            }
            Source::Map { input, transform } => {
                self.actions
                    .extend([Action::Map(transform), Action::Pull(input)]);
            }
            Source::Filter { input, predicate } => {
                self.actions
                    .extend([Action::Filter { source, predicate }, Action::Pull(input)]);
            }
            Source::Take { input, remaining } => {
                if remaining == 0 {
                    self.item = None;
                } else {
                    *source.borrow_mut(mc) = Source::Take {
                        input,
                        remaining: remaining - 1,
                    };
                    self.actions.push(Action::Pull(input));
                }
            }
            Source::Drop { input, remaining } => {
                if remaining != 0 {
                    self.actions.push(Action::Dropped(source));
                }
                self.actions.push(Action::Pull(input));
            }
        }
        Ok(None)
    }
    fn external(&mut self, source: Node<'gc>, key: rill_system::resources::SourceId) -> Step<'gc> {
        self.actions.push(Action::External(source));
        Step::Host(Request::ReadSources {
            keys: vec![key],
            wait: true,
        })
    }
    fn pull_producer(
        &mut self,
        mc: &Mutation<'gc>,
        producer: Handle<'gc>,
    ) -> Result<Option<Step<'gc>>, Error> {
        let mut state = producer.borrow_mut(mc);
        if let Some((callback, function, argument)) = state.pull()? {
            self.actions.push(Action::Produced(producer, callback));
            return Ok(Some(Step::ScopedCall(state.scope, function, argument)));
        }
        self.item = None;
        Ok(None)
    }
    fn consume(
        &mut self,
        mc: &Mutation<'gc>,
        item: Value<'gc>,
    ) -> Result<Option<Step<'gc>>, Error> {
        self.actions.push(Action::Pull(self.source));
        match &mut self.consumer {
            Consumer::One => {
                self.actions.clear();
                self.finished = Some(list(mc, vec![item]));
            }
            Consumer::Collect {
                values,
                max_items,
                budget,
            } => {
                if values.len() == *max_items {
                    return Err(Error::new("LimitExceeded", "stream exceeds the item limit"));
                }
                budget.value(item)?;
                values.push(item);
            }
            Consumer::Bytes { bytes, limit } => {
                let Value::Bytes(chunk) = item else {
                    return Err(Error::type_error("collect_bytes requires Bytes chunks"));
                };
                if chunk.0.len() > limit.saturating_sub(bytes.len()) {
                    return Err(Error::new("LimitExceeded", "stream exceeds the byte limit"));
                }
                bytes.extend_from_slice(&chunk.0);
            }
            Consumer::Fold {
                step, accumulator, ..
            } => {
                self.actions.push(Action::Folded);
                return Ok(Some(Step::Call(*step, list(mc, vec![*accumulator, item]))));
            }
            Consumer::Each(effect) => {
                self.actions.push(Action::Discard);
                return Ok(Some(Step::Call(*effect, item)));
            }
            Consumer::Close | Consumer::Through(_) => {
                unreachable!("control consumer does not pull")
            }
            Consumer::File {
                sink: Some(key), ..
            } => {
                let Value::Bytes(chunk) = item else {
                    return Err(Error::type_error("file sink requires Bytes chunks"));
                };
                self.actions
                    .extend([Action::Discard, Action::WaitWrite(*key)]);
                return Ok(Some(Step::Host(Request::Send {
                    key: *key,
                    bytes: Some(chunk.0.clone()),
                })));
            }
            Consumer::File { sink: None, .. } => unreachable!("file opens before consuming input"),
            Consumer::Write { stderr } => {
                let Value::Bytes(chunk) = item else {
                    return Err(Error::type_error("byte output requires Bytes chunks"));
                };
                self.actions.push(Action::Discard);
                return Ok(Some(Step::Host(if *stderr {
                    Request::WriteError(chunk.0.clone())
                } else {
                    Request::Write(chunk.0.clone())
                })));
            }
            Consumer::Display => {
                item.persistent()?;
                if let Some(text) = crate::value::summary(item) {
                    self.actions.push(Action::Discard);
                    return Ok(Some(Step::Host(Request::Display(text))));
                }
            }
        }
        Ok(None)
    }
    pub fn cleaning(&self) -> bool {
        self.merges.iter().any(|merge| merge.borrow().cleaning())
    }
    pub fn callbacks(&self) -> Vec<crate::vm::callback::Handle<'gc>> {
        let mut callbacks = Vec::new();
        for merge in &self.merges {
            callbacks.extend(merge.borrow().callbacks());
        }
        callbacks
    }
    pub fn collect_cleanup(
        &self,
        keys: &mut Vec<rill_system::resources::SourceId>,
        producers: &mut Vec<Handle<'gc>>,
    ) {
        keys.extend_from_slice(&self.owned);
        producers.extend_from_slice(&self.producers);
        walk(self.source, |source| match source {
            Source::External(key) | Source::Feed { sink: key, .. } => keys.push(key),
            Source::Producer(producer) => producers.push(producer),
            _ => {}
        });
    }
    fn finish(&mut self, mc: &Mutation<'gc>) -> Value<'gc> {
        match &mut self.consumer {
            Consumer::One => list(mc, Vec::new()),
            Consumer::Through(_) => unreachable!("through returns its connected stream"),
            Consumer::Collect { values, .. } => list(mc, std::mem::take(values)),
            Consumer::Bytes { bytes, .. } => Value::bytes(mc, std::mem::take(bytes)),
            Consumer::Fold { accumulator, .. } => *accumulator,
            Consumer::Each(_)
            | Consumer::File { .. }
            | Consumer::Write { .. }
            | Consumer::Display
            | Consumer::Close => Value::Unit,
        }
    }
}

pub fn resources(root: Node<'_>) -> Vec<rill_system::resources::SourceId> {
    let mut keys = Vec::new();
    walk(root, |source| match source {
        Source::External(key) | Source::Feed { sink: key, .. } => keys.push(key),
        _ => {}
    });
    keys
}

pub(super) fn walk<'gc>(root: Node<'gc>, mut visit: impl FnMut(Source<'gc>)) {
    let mut nodes = vec![root];
    while let Some(node) = nodes.pop() {
        let source = *node.borrow();
        visit(source);
        match source {
            Source::FlatMap { input, inner, .. } => {
                nodes.push(input);
                nodes.extend(inner);
            }
            Source::Merge(merge) => nodes.extend(merge.borrow().inputs().rev()),
            Source::Zip(zip) => nodes.extend(zip.borrow().inputs.iter().rev().copied()),
            Source::Lines { input, .. }
            | Source::Map { input, .. }
            | Source::Filter { input, .. }
            | Source::Take { input, .. }
            | Source::Drop { input, .. }
            | Source::Feed { input, .. } => nodes.push(input),
            _ => {}
        }
    }
}

fn flat_inner(source: Node<'_>) -> Option<Node<'_>> {
    let Source::FlatMap { inner, .. } = *source.borrow() else {
        unreachable!("flat_map source")
    };
    inner
}
