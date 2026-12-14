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

//! The m1ddc backend proper: the macOS-only glue that runs the tool and keeps what it learned
//! between calls. Every decision it acts on is taken in the untagged `decide` and `parse` modules.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::NAME;
use super::decide::{
    LIST_ARGS, TRUSTED_PREFIXES, displays, installed_where_expected, interpret_list, lookup,
    outcome, plan_for, validate, verify, writable,
};
use super::parse::Record;
use crate::backend::exec::Runner;
use crate::backend::{
    Backend, Check, Command, Display, ExecuteError, Status, display_count, resolve_tool,
};
use crate::catalog::Operation;
use crate::refusal::{Reason, Refusal};

/// How the backend is set up. [`Options::default`] looks m1ddc up in no PATH at all; the caller
/// passes the one it read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The m1ddc binary, from the `m1ddc_path` configuration key, instead of a PATH lookup.
    pub path: Option<PathBuf>,
    /// The value of PATH that `m1ddc` is looked up in when no path is configured.
    pub search_path: Option<OsString>,
}

/// What the backend learned between calls.
#[derive(Debug, Default)]
struct State {
    /// The tool path preflight resolved.
    path: Option<PathBuf>,
    /// The writable displays, by handle.
    known: HashMap<String, Record>,
    /// The status of every display enumeration saw, by handle.
    statuses: HashMap<String, Status>,
}

/// The m1ddc backend.
pub struct M1ddc<'runner> {
    runner: &'runner dyn Runner,
    configured: Option<PathBuf>,
    search_path: Option<OsString>,
    state: Mutex<State>,
}

impl<'runner> M1ddc<'runner> {
    /// An m1ddc backend running its tool through `runner`. It performs no I/O: preflight does.
    #[must_use]
    pub fn new(runner: &'runner dyn Runner, options: Options) -> Self {
        Self {
            runner,
            configured: options.path,
            search_path: options.search_path,
            state: Mutex::new(State::default()),
        }
    }

    /// The state; a panic while holding it left nothing half-written worth refusing over.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Finds the m1ddc binary and checks that it can be trusted, with the check both backends
    /// share.
    fn resolve_path(&self) -> Result<PathBuf, Refusal> {
        resolve_tool(
            NAME,
            self.configured.as_deref(),
            "m1ddc_path",
            self.search_path.as_deref(),
        )
    }

    /// The path preflight resolved.
    fn tool_path(&self) -> Result<PathBuf, Refusal> {
        self.state().path.clone().ok_or_else(|| {
            Refusal::new(Reason::BackendNotReady).with_detail(format!(
                "{NAME} has not been checked yet; preflight must run first."
            ))
        })
    }

    /// What enumeration learned about a display.
    fn record_for(&self, display: &Display) -> Result<Record, Refusal> {
        let state = self.state();
        lookup(&state.known, &state.statuses, display)
    }

    /// Runs `m1ddc display list detailed` and reads the answer, refusing with `reason`.
    fn list(&self, reason: Reason, path: &Path) -> Result<Vec<Record>, Refusal> {
        let args = LIST_ARGS.map(str::to_owned);
        interpret_list(reason, &self.runner.run(path, &args))
    }
}

impl Backend for M1ddc<'_> {
    fn name(&self) -> &str {
        NAME
    }

    /// Checks the tool: that it is where it should be, that nobody else can rewrite it, and that it
    /// answers `display list detailed` in a way this backend understands.
    ///
    /// m1ddc has no `--version` and no `--help` worth reading, so the display list is the probe.
    /// It is read-only, and it is also the command everything else here depends on parsing, so a
    /// tool whose output changed is caught before a switch rather than during one. A Mac with
    /// nothing attached passes: enumeration then reports no displays, and the policy refuses with
    /// no-displays, which is the accurate reason.
    fn preflight(&self) -> Result<(), Refusal> {
        let path = self.resolve_path()?;
        self.list(Reason::BackendNotReady, &path)?;
        self.state().path = Some(path);
        Ok(())
    }

    /// Lists the attached displays in m1ddc's own order, the unwritable ones included.
    fn enumerate(&self) -> Result<Vec<Display>, Refusal> {
        let path = self.tool_path()?;
        let records = self.list(Reason::EnumerationFailed, &path)?;
        let (known, statuses) = writable(&records);
        let mut state = self.state();
        state.known = known;
        state.statuses = statuses;
        Ok(displays(&records))
    }

    /// On macOS a display can always be reached: there is no per-target permission model to check,
    /// no device node to open and no group to belong to. Whether the display can be written to at
    /// all was decided during enumeration.
    fn ready(&self, _display: &Display) -> Result<(), Refusal> {
        Ok(())
    }

    fn plan(&self, display: &Display, operation: Operation) -> Result<Command, Refusal> {
        validate(operation)?;
        let path = self.tool_path()?;
        let record = self.record_for(display)?;
        plan_for(&path, &record, operation)
    }

    /// Re-asks m1ddc what is attached, confirms the UUID still names the display that was
    /// identified, rebuilds the invocation through the planner [`Backend::plan`] uses, and runs
    /// m1ddc once.
    fn execute(&self, display: &Display, operation: Operation) -> Result<(), ExecuteError> {
        validate(operation)?;
        let path = self.tool_path()?;
        let record = self.record_for(display)?;
        let command = plan_for(&path, &record, operation)?;
        let current = self.list(Reason::IdentityChanged, &path)?;
        verify(&current, display)?;
        outcome(display, self.runner.run(&command.path, &command.args))
    }

    /// Resolves the binary, fingerprints it and asks it once what is attached. It writes nothing,
    /// and it never asks a monitor what its current input is.
    fn doctor(&self) -> Vec<Check> {
        let binary = format!("{NAME} binary");
        let path = match self.resolve_path() {
            Ok(path) => path,
            // Without the binary there is nothing left to report: unlike on Linux, everything
            // monmux knows about a display on macOS comes from the tool itself.
            Err(refusal) => return vec![Check::failed(binary, &refusal)],
        };
        let mut checks = vec![
            Check::passed(binary, path.display().to_string()),
            Check::fingerprint(format!("{NAME} sha256"), &path),
            location(&path),
        ];
        let records = match self.list(Reason::BackendNotReady, &path) {
            Ok(records) => records,
            Err(refusal) => {
                checks.push(Check::failed("displays", &refusal));
                return checks;
            }
        };
        checks.push(Check {
            name: "displays".to_owned(),
            ok: !records.is_empty(),
            detail: display_count(records.len()),
        });
        checks.extend(records.iter().map(|record| Check {
            name: record.display.label.clone(),
            // The Mac's own panel is never a target, and that is not a fault: failing its check
            // would put a FAIL on every MacBook's report.
            ok: record.display.writable || record.display.status == Status::BuiltIn,
            detail: record.display.status.to_string(),
        }));
        checks
    }
}

/// Whether m1ddc is installed where a package manager puts it.
///
/// This is a note, not a verdict. A binary somewhere else may well be a deliberate local build, so
/// monmux still runs it; but an unexpected location is the first thing worth knowing when the tool
/// behaves strangely, and monmux cannot tell a genuine m1ddc from a correctly-permissioned
/// replacement.
fn location(path: &Path) -> Check {
    let name = format!("{NAME} location");
    let prefixes = TRUSTED_PREFIXES.join(" or ");
    if installed_where_expected(path) {
        Check::passed(name, format!("under {prefixes}"))
    } else {
        Check {
            name,
            ok: false,
            detail: format!("not under {prefixes}; monmux will still run it"),
        }
    }
}
