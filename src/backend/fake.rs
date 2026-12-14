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

//! The fake backend: the only backend the orchestration and CLI tests drive. It records what it was
//! asked to do and answers from a script; it touches no monitor and runs no program at all.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{Backend, Check, Command, Display, ExecuteError, validate_operation};
use crate::catalog::{Mechanism, Operation};
use crate::refusal::Refusal;

/// A call the [`Fake`] recorded, in the order a switch makes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FakeCall {
    /// [`Backend::preflight`].
    Preflight,
    /// [`Backend::enumerate`].
    Enumerate,
    /// [`Backend::ready`].
    Ready,
    /// [`Backend::plan`].
    Plan,
    /// [`Backend::execute`].
    Execute,
    /// [`Backend::doctor`].
    Doctor,
}

/// A [`Backend`] that records what it was asked and answers from its fields. It runs nothing, so it
/// needs no runner.
#[derive(Debug)]
pub struct Fake {
    /// What [`Backend::name`] reports.
    pub name: String,
    /// What [`Backend::enumerate`] reports.
    pub displays: Vec<Display>,
    /// What [`Backend::doctor`] reports.
    pub checks: Vec<Check>,
    /// What [`Backend::plan`] returns; `None` builds a command from the display and the operation.
    pub planned: Option<Command>,
    /// What [`Backend::preflight`] refuses with, if anything.
    pub preflight_error: Option<Refusal>,
    /// What [`Backend::enumerate`] refuses with, if anything.
    pub enumerate_error: Option<Refusal>,
    /// What [`Backend::ready`] refuses with, if anything.
    pub ready_error: Option<Refusal>,
    /// What [`Backend::plan`] refuses with, if anything.
    pub plan_error: Option<Refusal>,
    /// What [`Backend::execute`] fails with, if anything.
    pub execute_error: Option<ExecuteError>,
    record: Mutex<Record>,
}

/// What a [`Fake`] has been asked.
#[derive(Debug, Default)]
struct Record {
    calls: Vec<FakeCall>,
    executed: Vec<Operation>,
    targets: Vec<Display>,
}

impl Fake {
    /// A fake named `fake`, with no displays, no checks and nothing scripted to fail.
    #[must_use]
    pub fn new() -> Self {
        Self {
            name: "fake".to_owned(),
            displays: Vec::new(),
            checks: Vec::new(),
            planned: None,
            preflight_error: None,
            enumerate_error: None,
            ready_error: None,
            plan_error: None,
            execute_error: None,
            record: Mutex::new(Record::default()),
        }
    }

    /// The methods that were called, in order.
    #[must_use]
    pub fn calls(&self) -> Vec<FakeCall> {
        self.record().calls.clone()
    }

    /// The operations [`Backend::execute`] was given. Empty means no write was even attempted,
    /// which is what most tests that use the fake are about.
    #[must_use]
    pub fn executed(&self) -> Vec<Operation> {
        self.record().executed.clone()
    }

    /// The displays [`Backend::execute`] was asked to write to.
    #[must_use]
    pub fn targets(&self) -> Vec<Display> {
        self.record().targets.clone()
    }

    /// Notes one call.
    fn note(&self, call: FakeCall) {
        self.record().calls.push(call);
    }

    /// The record; a test that panicked while holding it left nothing half-written worth refusing.
    fn record(&self) -> MutexGuard<'_, Record> {
        self.record.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for Fake {
    fn default() -> Self {
        Self::new()
    }
}

/// The result `error` scripts: its clone, or success.
fn scripted<E: Clone>(error: Option<&E>) -> Result<(), E> {
    error.cloned().map_or(Ok(()), Err)
}

impl Backend for Fake {
    fn name(&self) -> &str {
        &self.name
    }

    fn preflight(&self) -> Result<(), Refusal> {
        self.note(FakeCall::Preflight);
        scripted(self.preflight_error.as_ref())
    }

    fn enumerate(&self) -> Result<Vec<Display>, Refusal> {
        self.note(FakeCall::Enumerate);
        scripted(self.enumerate_error.as_ref())?;
        Ok(self.displays.clone())
    }

    fn ready(&self, _display: &Display) -> Result<(), Refusal> {
        self.note(FakeCall::Ready);
        scripted(self.ready_error.as_ref())
    }

    /// Validates the operation as a real backend does, against every mechanism: the fake stands in
    /// for a backend that implements them all, so adding one needs no edit here.
    fn plan(&self, display: &Display, operation: Operation) -> Result<Command, Refusal> {
        self.note(FakeCall::Plan);
        validate_operation(operation, &Mechanism::ALL)?;
        scripted(self.plan_error.as_ref())?;
        Ok(self.planned.clone().unwrap_or_else(|| Command {
            path: PathBuf::from(format!("/usr/bin/{}", self.name)),
            args: vec![display.handle.clone(), operation.to_string()],
            redact: vec![0],
        }))
    }

    fn execute(&self, display: &Display, operation: Operation) -> Result<(), ExecuteError> {
        let mut record = self.record();
        record.calls.push(FakeCall::Execute);
        validate_operation(operation, &Mechanism::ALL)?;
        record.executed.push(operation);
        record.targets.push(display.clone());
        drop(record);
        scripted(self.execute_error.as_ref())
    }

    fn doctor(&self) -> Vec<Check> {
        self.note(FakeCall::Doctor);
        self.checks.clone()
    }
}
