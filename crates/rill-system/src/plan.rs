//! Evaluated launch descriptions contain owned bytes, never syntax or language values.
use std::{collections::BTreeMap, ffi::CString, path::PathBuf};

#[derive(Clone, Debug)]
pub struct Plan {
    pub stages: Vec<Stage>,
}

impl Plan {
    /// Include stderr when it inherited the pipe through an earlier `2>&1`.
    /// For the last stage, the caller supplies the downstream reader.
    pub(crate) fn output_connected(&self, index: usize) -> bool {
        let (stdout, stderr) = self.stages[index].output_connections();
        (stdout || stderr) && self.stages.get(index + 1).is_none_or(Stage::uses_input)
    }
}

#[derive(Clone, Debug)]
pub struct Stage {
    /// The executable is `argv[0]`; every argument has already passed NUL validation.
    pub argv: Vec<CString>,
    pub redirects: Vec<Redirect>,
    pub cwd: Option<PathBuf>,
    pub environment: BTreeMap<CString, Option<CString>>,
    pub accepted_codes: Vec<u8>,
}
impl Stage {
    /// Whether stdin still reads from the endpoint supplied at launch.
    #[must_use]
    pub fn uses_input(&self) -> bool {
        !self
            .redirects
            .iter()
            .any(|r| matches!(r, Redirect::Read(_)))
    }

    /// Whether stdout still writes to the endpoint supplied at launch.
    #[must_use]
    pub fn uses_output(&self) -> bool {
        self.output_connections().0
    }

    fn output_connections(&self) -> (bool, bool) {
        let (mut stdout, mut stderr) = (true, false);
        for redirect in &self.redirects {
            match redirect {
                Redirect::Read(_) => {}
                Redirect::Write {
                    stream: Output::Stdout,
                    ..
                } => stdout = false,
                Redirect::Write {
                    stream: Output::Stderr,
                    ..
                } => stderr = false,
                Redirect::ErrorToOutput => stderr = stdout,
            }
        }
        (stdout, stderr)
    }
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            argv: Vec::new(),
            redirects: Vec::new(),
            cwd: None,
            environment: BTreeMap::new(),
            accepted_codes: vec![0],
        }
    }
}

#[derive(Clone, Debug)]
pub enum Redirect {
    Read(PathBuf),
    Write {
        stream: Output,
        path: PathBuf,
        append: bool,
    },
    ErrorToOutput,
}

/// The two output streams supported by Rill redirection syntax.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Stdout,
    Stderr,
}
