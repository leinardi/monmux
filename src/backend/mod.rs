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

//! What a monitor-control backend is, and the two that exist: ddcutil on Linux and m1ddc on macOS.
//!
//! The [`Backend`] trait is the vocabulary the orchestration speaks; [`select::select`] picks the
//! implementation for the operating system. Every backend runs its tool through a [`exec::Runner`]
//! the caller injects, never one it builds, so a test drives a backend with the recording runner and
//! nothing else.
//!
//! The split between [`Backend::plan`] and [`Backend::execute`] is the safety property of this
//! module. A [`Command`] is an output, never an input: `plan` returns one so the CLI can show what a
//! switch would do, and no method accepts one. `execute` is given the catalog [`Operation`] and
//! rebuilds the invocation through the same private planner `plan` uses, so no caller can hand a
//! backend an executable or arguments of its choosing, and what `--dry-run` prints is what a real
//! run executes.

use std::fmt;
use std::path::PathBuf;

use crate::catalog::{Mechanism, Operation};
use crate::refusal::{REDACTION_MASK, Reason, Refusal};

mod check;
pub mod ddcutil;
mod display;
pub mod exec;
mod fake;
pub mod m1ddc;
pub mod select;
mod toolpath;

pub use check::{display_count, first_line};
pub use display::{Display, Status};
pub use fake::{Fake, FakeCall};
pub use toolpath::{FingerprintError, fingerprint, resolve_tool};

use exec::{Execution, Exit};

/// One external tool invocation, exactly as it would be run.
///
/// It is for display only: [`Backend::plan`] returns one so a user can see the exact invocation
/// before anything happens, and nothing in this crate accepts one as input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// The absolute path of the tool, resolved during preflight. It is run directly: there is no
    /// PATH lookup at execution time.
    pub path: PathBuf,
    /// The arguments, without the program name.
    pub args: Vec<String>,
    /// The indexes into [`Command::args`] that carry private data, such as the raw EDID hex on Linux
    /// or the display UUID on macOS. Those arguments are masked unless `--show-serial` was given.
    pub redact: Vec<usize>,
}

impl Command {
    /// The command as one line. Arguments listed in [`Command::redact`] are masked unless
    /// `show_serial` is true.
    #[must_use]
    pub fn render(&self, show_serial: bool) -> String {
        let mut line = self.path.display().to_string();
        for (index, arg) in self.args.iter().enumerate() {
            line.push(' ');
            if !show_serial && self.redact.contains(&index) {
                line.push_str(REDACTION_MASK);
            } else {
                line.push_str(arg);
            }
        }
        line
    }
}

impl fmt::Display for Command {
    /// The command with its private arguments masked.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.render(false))
    }
}

/// One diagnostic result [`Backend::doctor`] reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// What was checked, such as `ddcutil version`.
    pub name: String,
    /// Whether the check passed.
    pub ok: bool,
    /// What the result means; always safe to print.
    pub detail: String,
}

/// Why [`Backend::execute`] did not switch the input. The two variants are the two promises monmux
/// can make afterwards, and the caller maps them to exit codes without reading any text: a refusal
/// sent nothing (exit 2), a failure may have sent something (exit 1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExecuteError {
    /// Nothing was written: the request was refused before the tool ran, or the tool never started.
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// The tool started and did not succeed, so the write status is unknown.
    #[error(transparent)]
    Failed(#[from] Failure),
}

/// A tool that started and did not succeed: it exited non-zero, a signal ended it, or its output
/// could not be read. It ran, so it may have written; the message says so.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{tool} {}; the write status is unknown", describe(*.exit, .io_error.as_deref()))]
pub struct Failure {
    /// The tool's name, such as `ddcutil`.
    pub tool: &'static str,
    /// How it ended; `None` when that is not known.
    pub exit: Option<Exit>,
    /// The I/O error that interrupted reading its output or waiting for it, if any.
    pub io_error: Option<String>,
}

impl Failure {
    /// How the run ended, as a clause, without the tool's name: `exited with status 3`.
    #[must_use]
    pub fn ending(&self) -> String {
        describe(self.exit, self.io_error.as_deref())
    }
}

/// How a started run ended, as a clause: `exited with status 3`.
fn describe(exit: Option<Exit>, io_error: Option<&str>) -> String {
    let ended = match exit {
        Some(Exit::Code(code)) => format!("exited with status {code}"),
        Some(Exit::Signal(signal)) => format!("was terminated by signal {signal}"),
        None => "ended in a way that is not known".to_owned(),
    };
    match io_error {
        Some(error) => format!("{ended} ({error})"),
        None => ended,
    }
}

/// Why a run did not succeed, in one clause, for a refusal of a read-only probe to quote: the
/// reason a run never started, or how a started one ended.
pub(crate) fn run_failure(execution: &Execution) -> String {
    match execution {
        Execution::NotStarted(reason) => reason.to_string(),
        Execution::Started(started) => describe(started.exit, started.io_error.as_deref()),
    }
}

/// What a finished write means: success; a refusal when the tool never started, because a program
/// that never ran cannot have written; and a failure with the write status unknown for anything
/// that started, whatever ended it. A non-zero exit, a signal and a failed read of the output all
/// count as started: claiming nothing was written when something may have been is the one mistake
/// monmux must not make.
pub(crate) fn execution_outcome(
    tool: &'static str,
    display: &Display,
    execution: Execution,
) -> Result<(), ExecuteError> {
    match execution {
        Execution::NotStarted(reason) => Err(Refusal::new(Reason::BackendNotReady)
            .with_detail(format!("{tool} did not start: {reason}"))
            .with_detected(vec![display.identity.clone()])
            .into()),
        Execution::Started(started) if started.succeeded() => Ok(()),
        Execution::Started(started) => Err(Failure {
            tool,
            exit: started.exit,
            io_error: started.io_error,
        }
        .into()),
    }
}

/// A monitor-control backend: a wrapper around one external tool.
///
/// `plan` has no side effect and exists so a user can see the exact invocation before anything
/// happens. `execute` takes the operation rather than the plan, re-verifies that the display is
/// still the one that was identified, and runs the tool exactly once. No method accepts a
/// [`Command`].
pub trait Backend {
    /// The backend's name, such as `ddcutil`.
    fn name(&self) -> &str;

    /// Checks the tool itself: that the binary is present, trusted, recent enough, and supports the
    /// options monmux needs. It resolves the absolute path every later call runs.
    ///
    /// # Errors
    ///
    /// A [`Refusal`] with reason backend-not-ready.
    fn preflight(&self) -> Result<(), Refusal>;

    /// Lists the attached displays, the ones that cannot be written to included: those come back
    /// with `writable` false and a status saying why.
    ///
    /// # Errors
    ///
    /// A [`Refusal`] when the displays could not be listed.
    fn enumerate(&self) -> Result<Vec<Display>, Refusal>;

    /// Checks the target rather than the tool: whether this display can be reached right now, such
    /// as whether the user may open its `/dev/i2c-N`.
    ///
    /// # Errors
    ///
    /// A [`Refusal`] with reason target-not-ready.
    fn ready(&self, display: &Display) -> Result<(), Refusal>;

    /// The invocation [`Backend::execute`] would run, without running it and without any other side
    /// effect.
    ///
    /// # Errors
    ///
    /// A [`Refusal`]: invalid-operation for a mechanism this backend does not implement, or the
    /// reason the display cannot be planned for.
    fn plan(&self, display: &Display, operation: Operation) -> Result<Command, Refusal>;

    /// Performs the switch: validates the operation, re-verifies the display's identity, rebuilds
    /// the invocation through the same planner [`Backend::plan`] uses, and runs it once. It never
    /// retries and never falls back.
    ///
    /// # Errors
    ///
    /// [`ExecuteError::Refused`] when nothing was written, [`ExecuteError::Failed`] when the tool
    /// ran and did not succeed.
    fn execute(&self, display: &Display, operation: Operation) -> Result<(), ExecuteError>;

    /// What the backend can see, read-only.
    fn doctor(&self) -> Vec<Check>;
}

/// A shared reference to a backend is the backend: the CLI is handed a boxed one by its caller, who
/// may keep the backend itself, as the tests keep the fake whose record they then read.
impl<B: Backend + ?Sized> Backend for &B {
    fn name(&self) -> &str {
        (**self).name()
    }

    fn preflight(&self) -> Result<(), Refusal> {
        (**self).preflight()
    }

    fn enumerate(&self) -> Result<Vec<Display>, Refusal> {
        (**self).enumerate()
    }

    fn ready(&self, display: &Display) -> Result<(), Refusal> {
        (**self).ready(display)
    }

    fn plan(&self, display: &Display, operation: Operation) -> Result<Command, Refusal> {
        (**self).plan(display, operation)
    }

    fn execute(&self, display: &Display, operation: Operation) -> Result<(), ExecuteError> {
        (**self).execute(display, operation)
    }

    fn doctor(&self) -> Vec<Check> {
        (**self).doctor()
    }
}

/// The check every backend performs before planning or executing: the operation's mechanism must be
/// one this backend implements. There is no fallback to another mechanism, another VCP code or
/// another value.
///
/// # Errors
///
/// A [`Refusal`] with reason invalid-operation.
pub fn validate_operation(operation: Operation, implemented: &[Mechanism]) -> Result<(), Refusal> {
    if implemented.contains(&operation.mechanism()) {
        return Ok(());
    }
    Err(Refusal::new(Reason::InvalidOperation).with_detail(format!(
        "Mechanism {} is not implemented by this backend.",
        operation.mechanism()
    )))
}

#[cfg(test)]
mod tests;
