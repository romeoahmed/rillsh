//! One bounded transport chunk, advanced without blocking the reactor or losing partial writes.
use bytes::{Buf, Bytes};
use std::{io, os::fd::OwnedFd};
use tokio::io::{Interest, unix::AsyncFd};

pub struct Output {
    fd: Option<AsyncFd<OwnedFd>>,
    bytes: Bytes,
}
impl Output {
    pub const fn new(fd: AsyncFd<OwnedFd>) -> Self {
        Self {
            fd: Some(fd),
            bytes: Bytes::new(),
        }
    }
    pub fn enqueue(&mut self, bytes: impl Into<Bytes>) -> io::Result<()> {
        let bytes = bytes.into();
        if !self.bytes.is_empty() {
            return Err(io::Error::other(
                "previous transport chunk is still pending",
            ));
        }
        if bytes.len() > crate::IO_CHUNK_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "transport chunk is too large",
            ));
        }
        self.bytes = bytes;
        Ok(())
    }
    pub async fn flush(&mut self) -> io::Result<bool> {
        let Some(fd) = self.fd.as_ref() else {
            return Ok(false);
        };
        while !self.bytes.is_empty() {
            match fd
                .async_io(Interest::WRITABLE, |fd| {
                    Ok(rustix::io::write(fd, &self.bytes)?)
                })
                .await
            {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(count) => self.bytes.advance(count),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                    self.fd.take();
                    self.bytes = Bytes::new();
                    return Ok(false);
                }
                Err(error) => return Err(error),
            }
        }
        self.bytes = Bytes::new();
        Ok(true)
    }
}
