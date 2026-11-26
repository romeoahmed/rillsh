//! Delimited Bytes decoding retains one partial record and the current shared chunk.
use crate::{
    Error,
    value::{Blob, Value},
};
use gc_arena::{Collect, Gc, Mutation};

#[derive(Collect)]
#[collect(no_drop)]
pub struct Lines<'gc> {
    chunk: Option<Gc<'gc, Blob>>,
    ended: bool,
    cursor: usize,
    pending: Vec<u8>,
    limit: usize,
    binary: bool,
}
pub enum Poll<'gc> {
    Item(Value<'gc>),
    NeedInput,
    End,
    Continue,
}
impl<'gc> Lines<'gc> {
    pub fn new(options: Value<'_>, binary: bool) -> Result<Self, Error> {
        let Value::Record(options) = options else {
            return Err(Error::type_error("decoder options require Record"));
        };
        let mut limit = 8 * 1024 * 1024;
        for (name, value) in options.iter() {
            if name
                != if binary {
                    "max_record_bytes"
                } else {
                    "max_line_bytes"
                }
            {
                return Err(Error::type_error(format!(
                    "unknown decoder option '{name}'"
                )));
            }
            let Value::Int(count) = value else {
                return Err(Error::type_error("record limit requires Int"));
            };
            limit = usize::try_from(*count)
                .map_err(|_| Error::type_error("record limit must be nonnegative"))?;
        }
        Ok(Self {
            chunk: None,
            ended: false,
            cursor: 0,
            pending: Vec::new(),
            limit,
            binary,
        })
    }
    pub fn received(&mut self, item: Option<Value<'gc>>) -> Result<(), Error> {
        match item {
            Some(Value::Bytes(bytes)) => self.chunk = Some(bytes),
            Some(_) => return Err(Error::type_error("lines requires Bytes chunks")),
            None => self.ended = true,
        }
        Ok(())
    }

    pub fn poll(&mut self, mc: &Mutation<'gc>) -> Result<Poll<'gc>, Error> {
        if let Some(chunk) = self.chunk {
            let available = &chunk.0[self.cursor..];
            let quantum = available.len().min(16 * 1024);
            let newline = available[..quantum]
                .iter()
                .position(|byte| *byte == if self.binary { 0 } else { b'\n' });
            let count = newline.unwrap_or(quantum);
            if count > self.limit.saturating_sub(self.pending.len()) {
                return Err(Error::new("LimitExceeded", "record exceeds the byte limit"));
            }
            self.pending.extend_from_slice(&available[..count]);
            self.cursor += count + usize::from(newline.is_some());
            if self.cursor == chunk.0.len() {
                self.chunk = None;
                self.cursor = 0;
            }
            if newline.is_some() {
                if !self.binary && self.pending.last() == Some(&b'\r') {
                    self.pending.pop();
                }
                return self.line(mc).map(Poll::Item);
            }
            return Ok(Poll::Continue);
        }
        if self.ended {
            if self.pending.is_empty() {
                Ok(Poll::End)
            } else {
                self.line(mc).map(Poll::Item)
            }
        } else {
            Ok(Poll::NeedInput)
        }
    }
    fn line(&mut self, mc: &Mutation<'gc>) -> Result<Value<'gc>, Error> {
        if self.binary {
            return Ok(Value::bytes(mc, std::mem::take(&mut self.pending)));
        }
        String::from_utf8(std::mem::take(&mut self.pending))
            .map(|text| Value::string(mc, text))
            .map_err(|error| Error::new("DecodeError", error.to_string()))
    }
}
