/*
 * Copyright 2026 Roberto Leinardi.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     https://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

//! The one boundary between monmux and the programs it runs.
//!
//! Everything a backend runs goes through a [`Runner`], so that tests can observe invocations
//! without performing them. The library holds the trait, what a run produced ([`Execution`]) and
//! the recording fake ([`RecordingRunner`]); the real runner is not here. It lives in the binary
//! target only (`src/bin_support/system_runner.rs`), so nothing that links this library (an
//! integration test, another crate) can reach a process at all; and it refuses to run anything in
//! a test build or when [`NO_EXEC_ENV`] is set ([`execution_disabled`]).
//!
//! An [`Execution`] keeps apart the two answers that decide what monmux may promise afterwards: a
//! program that never started wrote nothing, so a refusal can still say "No DDC write was
//! performed."; a program that started, whatever happened to it next (a non-zero exit, a signal,
//! a failed read of its output), may have written, so the write status is unknown.

use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};

mod fake;

pub use fake::{Call, RecordingRunner, Rule};

/// The environment variable that disables execution when set, to any value. The test-build check
/// inside the real runner is the protection; this is the belt for scripts, `make verify` and CI.
pub const NO_EXEC_ENV: &str = "MONMUX_NO_EXEC";

/// Runs an external program and reports what came of it.
pub trait Runner {
    /// Runs `program` with `args`. `program` is an absolute, already resolved path: a runner
    /// performs no PATH lookup of its own, and the real one refuses a relative path.
    fn run(&self, program: &Path, args: &[String]) -> Execution;
}

/// What became of a request to run a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Execution {
    /// No process was started, so nothing was written. Recognised positively: only a refusal to
    /// run or a failed spawn produce it, never a missing exit status.
    NotStarted(NotStarted),
    /// A process was started. Whatever its exit, it may have written.
    Started(Started),
}

impl Execution {
    /// A process that exited with `code` after printing `stdout` and `stderr`, with nothing
    /// lost in between: what a fake answers for a run that completed.
    #[must_use]
    pub fn exited(code: i32, stdout: &str, stderr: &str) -> Self {
        Self::Started(Started {
            exit: Some(Exit::Code(code)),
            io_error: None,
            stdout: stdout.to_owned(),
            stderr: stderr.to_owned(),
        })
    }

    /// Whether a process was started: the difference between "nothing was written" and "the write
    /// status is unknown".
    #[must_use]
    pub fn started(&self) -> bool {
        match self {
            Self::Started(_) => true,
            Self::NotStarted(_) => false,
        }
    }

    /// The run, when the process started, exited 0 and its output was read in full.
    #[must_use]
    pub fn succeeded(&self) -> Option<&Started> {
        match self {
            Self::Started(started) if started.succeeded() => Some(started),
            Self::Started(_) | Self::NotStarted(_) => None,
        }
    }
}

/// Why no process was started.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotStarted {
    /// Execution is disabled in this process ([`execution_disabled`]).
    #[error("execution is disabled: {0}")]
    Disabled(Disabled),
    /// The program was not given as an absolute path.
    #[error("{} is not an absolute path; monmux runs no program found through PATH", program.display())]
    NotAbsolute {
        /// The program as given.
        program: PathBuf,
    },
    /// The operating system could not start the program (missing, not executable, ...).
    #[error("{} could not be started: {message}", program.display())]
    SpawnFailed {
        /// The program.
        program: PathBuf,
        /// The operating system's error.
        message: String,
    },
}

/// Why execution is disabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disabled {
    /// The process is a test build (`cfg!(test)` in the binary's own unit tests).
    TestBuild,
    /// [`NO_EXEC_ENV`] is set.
    NoExecEnv,
}

impl fmt::Display for Disabled {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TestBuild => formatter.write_str("running in a test build"),
            Self::NoExecEnv => write!(formatter, "{NO_EXEC_ENV} is set"),
        }
    }
}

/// A process that was started, and what is known of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    /// How it ended; `None` when waiting for it failed, so how it ended is unknown.
    pub exit: Option<Exit>,
    /// The I/O error that interrupted reading its output or waiting for it, if any.
    pub io_error: Option<String>,
    /// Its standard output, decoded lossily as UTF-8.
    pub stdout: String,
    /// Its standard error, decoded lossily as UTF-8.
    pub stderr: String,
}

impl Started {
    /// Whether it exited 0 and its output was read without an error.
    #[must_use]
    pub fn succeeded(&self) -> bool {
        self.io_error.is_none() && self.exit == Some(Exit::Code(0))
    }
}

/// How a started process ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// It exited with this status code.
    Code(i32),
    /// A signal terminated it. It ran, so it may have written.
    Signal(i32),
}

/// Whether this process may execute external programs, and why not when it may not. A test build
/// is checked first, so a test build refuses whatever the environment says; then `no_exec`, the
/// value of [`NO_EXEC_ENV`], which disables execution when present at all, even empty or `0`: the
/// belt errs on the side of refusing.
#[must_use]
pub fn execution_disabled(test_build: bool, no_exec: Option<&OsStr>) -> Option<Disabled> {
    if test_build {
        Some(Disabled::TestBuild)
    } else if no_exec.is_some() {
        Some(Disabled::NoExecEnv)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
