//! Parse and validate Rill source for execution or editing.
//!
//! [`parse`] accepts a complete entry and returns an [`ast::Module`] with byte
//! ranges into its original UTF-8 source. An editor can use the same diagnostics
//! to decide whether to prompt for a continuation line.
//!
//! ```
//! let errors = rill_syntax::parse("prompt", "let total =").unwrap_err();
//! assert!(errors.iter().all(|error| error.incomplete));
//! assert!(rill_syntax::parse("prompt", "let total =\n  40 + 2").is_ok());
//! ```
//!
//! [`completion`] identifies the text to replace at a cursor position.
//! [`format::format`] indents validated source. Neither operation evaluates code.

pub mod ast;
pub mod completion;
pub mod format;
mod parser;
pub mod token;
pub use parser::{Diagnostic, parse};
mod validate;
