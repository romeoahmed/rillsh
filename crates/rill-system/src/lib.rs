//! Unix process, file and terminal services for the Rill session.
//!
//! A [`plan::Plan`] describes a pipeline. [`job::Job::prepare`] starts its gated
//! helpers using a [`job::Snapshot`], and [`job::Job::commit`] releases them.
//! The caller owns terminal handoff, cancellation and reaping. A scoped stream
//! can transfer its job to [`resources::Sources`] for reading and cleanup.

pub mod helper;
pub mod job;
pub mod plan;
pub mod report;
pub mod resources;
pub mod source;
pub mod terminal;
pub mod writer;

mod input;
mod output;
mod process_source;
mod sys;

pub use sys::glob;

/// Block size for descriptor reads, pipe writes to a `through` job and writer IPC.
/// One language Bytes value or output frame can span many blocks.
pub const IO_CHUNK_BYTES: usize = 16 * 1024;
