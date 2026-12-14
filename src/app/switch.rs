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

//! A switch: preflight, enumerate, resolve, ready, plan, and execute unless it is a dry run.

use std::io;

use monmux_input::Name;

use crate::backend::{Backend, Command, Display, ExecuteError, Failure};
use crate::catalog::{Model, Operation};
use crate::policy::{self, Request};
use crate::refusal::Refusal;

/// The sentence every [`ExecutionError`] ends with. It is the counterpart of a refusal's "No DDC
/// write was performed.", and deliberately not that sentence: the tool ran, so monmux does not know
/// what reached the monitor, and claiming otherwise would be the one lie this project must not
/// tell.
pub const UNKNOWN_WRITE_STATUS: &str =
    "Whether the input-switch command reached the monitor is unknown.";

/// The hook [`Options::on_assumed`] holds: handed the display about to be written to without being
/// identified, the catalog entry the user asserted, and the input. It is handed shared references,
/// so what it is shown can never become what is written.
pub type OnAssumed<'hook> = &'hook mut dyn FnMut(&Display, &Model, Name) -> io::Result<()>;

/// The choices the caller makes about how a switch is performed.
pub struct Options<'hook> {
    /// Stops once the command has been built and returns it unexecuted: nothing is written, and
    /// the backend's `execute` is never reached.
    pub dry_run: bool,
    /// Called once the policy has selected a display without identifying it (the
    /// `--unsafe-model` path) and before anything is checked, planned or written, so the CLI can
    /// print its warning naming the display about to be written to, which is knowable only here.
    /// A dry run calls it too.
    ///
    /// The error it returns stops the switch where it stands, with nothing planned and nothing
    /// sent: the warning is the only guard that path has, and a switch whose warning could not be
    /// printed must not happen.
    pub on_assumed: Option<OnAssumed<'hook>>,
}

/// What a successful [`switch`] did with the command it built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing was executed: the command was built to be shown.
    DryRun,
    /// The command was executed and the tool succeeded. It means the input-switch command was
    /// sent, not that the monitor switched: nothing reads back what the display is doing.
    Sent,
}

/// What a successful [`switch`] did: everything the CLI needs to report it without asking the
/// backend or the catalog anything further.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome<'catalog> {
    /// The name of the backend that handled the request.
    pub backend: String,
    /// The display that was selected.
    pub display: Display,
    /// The catalog entry the display was identified as, or assumed to be.
    pub model: &'catalog Model,
    /// The input that was requested.
    pub input: Name,
    /// The mechanism and value the catalog records for it.
    pub operation: Operation,
    /// The invocation that was built: what a dry run prints, and what a real run performed.
    pub command: Command,
    /// Whether the command was sent or only built.
    pub effect: Effect,
    /// Whether the display was never identified: the model is the one the user asserted with
    /// `--unsafe-model`, so the report must not read as an ordinary switch.
    pub assumed: bool,
}

/// The backend's tool was executed and did not succeed, so the write status is unknown.
///
/// This is the one failure of a switch that is not a refusal: monmux started a program that talks
/// to the monitor and it failed, so the write may or may not have gone out. The CLI maps it to its
/// own exit code, and its message ends with [`UNKNOWN_WRITE_STATUS`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{backend} failed: {} {}. {UNKNOWN_WRITE_STATUS}", .failure.tool, .failure.ending())]
pub struct ExecutionError {
    /// The name of the backend whose tool failed.
    pub backend: String,
    /// What the backend reported.
    #[source]
    pub failure: Failure,
}

/// Why a [`switch`] did not send anything, or may have.
#[derive(Debug, thiserror::Error)]
pub enum SwitchError {
    /// Refused before the tool ran, or the tool never started: nothing was written (exit 2).
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// The tool ran and did not succeed: the write status is unknown (exit 1).
    #[error(transparent)]
    Failed(#[from] ExecutionError),
    /// The warning of an unidentified switch could not be printed, so the switch stopped before
    /// anything was planned. Nothing was written, but this is not a refusal: the request could not
    /// be made at all, and the CLI exits 1 rather than promise anything.
    #[error("the warning that the display was not identified could not be printed: {0}")]
    Warning(#[source] io::Error),
}

/// Performs an input switch, or explains why it will not.
///
/// Every failure up to the moment the tool is executed is a [`SwitchError::Refused`], and for all
/// of them nothing was written. [`Backend::execute`] re-verifies the display's identity right
/// before running the tool, so a display that changed since enumeration is refused there with
/// identity-changed. Once the tool has run, a failure is a [`SwitchError::Failed`] instead.
///
/// # Errors
///
/// A [`SwitchError`]: a refusal, a tool that ran and failed, or a warning that could not be
/// printed.
pub fn switch<'catalog, B: Backend + ?Sized>(
    backend: &B,
    request: &Request<'catalog>,
    options: Options<'_>,
) -> Result<Outcome<'catalog>, SwitchError> {
    let Options {
        dry_run,
        on_assumed,
    } = options;
    backend.preflight()?;
    let displays = backend.enumerate()?;
    let decision = policy::resolve(&displays, request)?;
    // The warning comes before the target is even checked for reachability, so nothing has been
    // built and nothing sent when the user reads it, nor when it could not be shown to them, which
    // stops the switch here.
    if decision.assumed()
        && let Some(warn) = on_assumed
    {
        warn(decision.display(), decision.model(), request.input).map_err(SwitchError::Warning)?;
    }
    // Whether the target can be reached is a question about this monitor rather than about the
    // tool, so it is asked once the display has been chosen and before anything is built for it.
    backend.ready(decision.display())?;
    let command = backend.plan(decision.display(), decision.operation())?;
    let effect = if dry_run {
        Effect::DryRun
    } else {
        // `execute` is handed the operation rather than the command just shown: the backend
        // rebuilds the invocation through the same planner and re-verifies the identity first.
        backend
            .execute(decision.display(), decision.operation())
            .map_err(|error| match error {
                ExecuteError::Refused(refusal) => SwitchError::Refused(refusal),
                ExecuteError::Failed(failure) => SwitchError::Failed(ExecutionError {
                    backend: backend.name().to_owned(),
                    failure,
                }),
            })?;
        Effect::Sent
    };
    Ok(Outcome {
        backend: backend.name().to_owned(),
        display: decision.display().clone(),
        model: decision.model(),
        input: request.input,
        operation: decision.operation(),
        command,
        effect,
        assumed: decision.assumed(),
    })
}
