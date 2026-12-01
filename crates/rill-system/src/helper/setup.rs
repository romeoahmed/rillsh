//! Ordered redirects are encoded once, then applied from borrowed helper arguments.
use crate::plan::{Output, Redirect, Stage};
use rustix::{
    fs::{Mode, OFlags, open},
    process::fchdir,
    stdio::{dup2_stderr, dup2_stdin, dup2_stdout, stdout},
};
use std::{
    ffi::CString,
    io,
    os::{fd::AsFd, unix::ffi::OsStrExt},
};

pub fn append_arguments(arguments: &mut Vec<CString>, stage: &Stage) -> io::Result<()> {
    if let Some(cwd) = &stage.cwd {
        arguments.extend([c"cwd".into(), CString::new(cwd.as_os_str().as_bytes())?]);
    }
    for redirect in &stage.redirects {
        let (tag, path) = match redirect {
            Redirect::Read(path) => (c"<", path),
            Redirect::Write {
                stream,
                path,
                append,
            } => (
                match (stream, append) {
                    (Output::Stdout, false) => c">",
                    (Output::Stdout, true) => c">>",
                    (Output::Stderr, false) => c"2>",
                    (Output::Stderr, true) => c"2>>",
                },
                path,
            ),
            Redirect::ErrorToOutput => {
                arguments.push(c"2>&1".into());
                continue;
            }
        };
        arguments.extend([tag.into(), CString::new(path.as_os_str().as_bytes())?]);
    }
    arguments.push(c"--".into());
    arguments.extend(stage.argv.iter().cloned());
    Ok(())
}
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid launch setup protocol")
}

// Open redirects in the helper so a blocking open can be cancelled before exec.
pub(super) fn apply(arguments: &[CString], cwd: impl AsFd) -> io::Result<&[CString]> {
    fchdir(cwd)?;
    let mut arguments = arguments.iter();
    while let Some(tag) = arguments.next() {
        let rest = arguments.as_slice();
        let mut path = || arguments.next().map(CString::as_c_str).ok_or_else(invalid);
        match tag.as_bytes() {
            b"--" if !rest.is_empty() => return Ok(rest),
            b"2>&1" => dup2_stderr(stdout())?,
            b"cwd" => fchdir(open(
                path()?,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
            )?)?,
            b"<" => dup2_stdin(open(
                path()?,
                OFlags::RDONLY | OFlags::NOCTTY | OFlags::CLOEXEC,
                Mode::empty(),
            )?)?,
            tag @ (b">" | b">>" | b"2>" | b"2>>") => {
                let mode = if tag.ends_with(b">>") {
                    OFlags::APPEND
                } else {
                    OFlags::TRUNC
                };
                let output = open(
                    path()?,
                    OFlags::WRONLY | OFlags::NOCTTY | OFlags::CREATE | OFlags::CLOEXEC | mode,
                    Mode::from_raw_mode(0o666),
                )?;
                if tag.starts_with(b"2") {
                    dup2_stderr(output)?;
                } else {
                    dup2_stdout(output)?;
                }
            }
            _ => return Err(invalid()),
        }
    }
    Err(invalid())
}
