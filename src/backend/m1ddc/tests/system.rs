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

//! The macOS-only glue: the order the backend does things in, and what it keeps between calls.
//! Everything it acts on is decided by the untagged code, tested on every host.

use std::fs;
use std::path::PathBuf;

use tempfile::TempDir;

use super::{BUILT_IN_H16G, EMPTY_FIXTURE, LIST_FIXTURE, TESTED_UUID};
use crate::backend::exec::{Disabled, Execution, Exit, NotStarted, RecordingRunner, Rule, Started};
use crate::backend::m1ddc::{M1ddc, Options};
use crate::backend::tests::{chmod, lg_operation, mkdir, operation_for, write};
use crate::backend::{Backend, Check, Display, ExecuteError, Failure};
use crate::refusal::Reason;

const LIST_COMMAND: &str = "display list detailed";
const SET_COMMAND: &str = "set input-alt";

/// A clean run with `stdout`.
fn printed(stdout: &str) -> Execution {
    Execution::exited(0, stdout, "")
}

/// A fake system: an m1ddc binary that is never run, and a runner answering from captures.
struct World {
    /// Kept so the binary outlives the test.
    _root: TempDir,
    /// The stand-in, its symlinks resolved: on macOS a temporary directory lives under /var, a
    /// link to /private/var, and preflight reports the resolved path.
    binary: PathBuf,
    runner: RecordingRunner,
}

impl World {
    /// The system whose m1ddc lists the capture and switches.
    fn new() -> Self {
        Self::with_rules(vec![
            Rule::new(LIST_COMMAND, printed(LIST_FIXTURE)),
            Rule::new(SET_COMMAND, printed("")),
        ])
    }

    /// The system whose m1ddc answers from `rules`.
    fn with_rules(rules: Vec<Rule>) -> Self {
        let root = tempfile::tempdir().expect("a scratch directory");
        let directory = root.path().join("bin");
        mkdir(&directory);
        chmod(&directory, 0o755);
        let binary = directory.join("m1ddc");
        write(&binary, b"#!/bin/false\n", 0o755);
        let binary = fs::canonicalize(binary).expect("a resolvable binary");
        Self {
            _root: root,
            binary,
            runner: RecordingRunner::new(rules),
        }
    }

    /// The backend over this system.
    fn backend(&self) -> M1ddc<'_> {
        M1ddc::new(
            &self.runner,
            Options {
                path: Some(self.binary.clone()),
                search_path: None,
            },
        )
    }

    /// Whether a switch was sent.
    fn wrote(&self) -> bool {
        self.runner
            .lines()
            .iter()
            .any(|line| line.contains(SET_COMMAND))
    }
}

/// Runs preflight and enumeration, which every write path depends on.
fn ready(backend: &M1ddc<'_>) -> Vec<Display> {
    backend
        .preflight()
        .expect("preflight accepts a good system");
    backend.enumerate().expect("enumeration succeeds")
}

/// Go: `TestEnumerateReportsBothDisplays`
#[test]
fn enumerate_reports_both_displays() {
    let world = World::new();
    let displays = ready(&world.backend());
    assert_eq!(displays.len(), 2);
    assert!(displays[0].writable && !displays[1].writable);
    assert_eq!(displays[0].handle, TESTED_UUID);
}

/// Everything a write path needs comes from the tool, so nothing may be planned or executed before
/// preflight has resolved and probed it.
///
/// Go: `TestNothingWorksBeforePreflight`
#[test]
fn nothing_works_before_preflight() {
    let world = World::new();
    let backend = world.backend();
    assert_eq!(
        backend.enumerate().map_err(|refusal| refusal.reason),
        Err(Reason::BackendNotReady)
    );
    let display = Display {
        handle: TESTED_UUID.to_owned(),
        ..crate::backend::m1ddc::tests::listed().remove(0).display
    };
    assert_eq!(
        backend
            .plan(&display, lg_operation())
            .map_err(|refusal| refusal.reason),
        Err(Reason::BackendNotReady)
    );
    assert!(world.runner.calls().is_empty());
}

/// Plan has no side effects: seeing what would happen must not make it happen.
///
/// Go: `TestPlanRunsNothing`
#[test]
fn plan_runs_nothing() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    let before = world.runner.calls().len();
    let command = backend
        .plan(&displays[0], operation_for(&displays[0].identity, "usb-c"))
        .expect("a plan");
    assert_eq!(world.runner.calls().len(), before);
    assert_eq!(command.path, world.binary);
}

/// The happy path: the display is re-checked, and then exactly one switch is sent, the same
/// invocation plan showed.
///
/// Go: `TestExecuteReverifiesAndSendsOneSwitch`
#[test]
fn execute_reverifies_and_sends_one_switch() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    let operation = operation_for(&displays[0].identity, "usb-c");
    let planned = backend.plan(&displays[0], operation).expect("a plan");
    let before = world.runner.calls().len();
    backend.execute(&displays[0], operation).expect("a switch");
    let ran = &world.runner.lines()[before..];
    assert_eq!(ran.len(), 2, "{ran:?}");
    assert!(ran[0].contains(LIST_COMMAND), "{ran:?}");
    assert_eq!(ran[1], planned.render(true));
}

/// The display behind the UUID changed between enumeration and the write. Nothing is sent.
///
/// Go: `TestExecuteRefusesWhenTheIdentityChanged`
#[test]
fn execute_refuses_when_the_identity_changed() {
    let changed = LIST_FIXTURE.replacen("30676 (0x77d4)", "4660 (0x1234)", 1);
    let world = World::with_rules(vec![
        // Preflight and enumeration see the display; the re-verification does not.
        Rule::new(LIST_COMMAND, printed(LIST_FIXTURE)).times(2),
        Rule::new(LIST_COMMAND, printed(&changed)),
        Rule::new(SET_COMMAND, printed("")),
    ]);
    let backend = world.backend();
    let displays = ready(&backend);
    let result = backend.execute(&displays[0], operation_for(&displays[0].identity, "usb-c"));
    let Err(ExecuteError::Refused(refusal)) = result else {
        panic!("want a refusal, got {result:?}");
    };
    assert_eq!(refusal.reason, Reason::IdentityChanged);
    assert!(!world.wrote());
}

/// A display that was enumerated but cannot be addressed is refused before anything runs.
///
/// Go: `TestExecuteRefusesAnUnwritableDisplay`
#[test]
fn execute_refuses_an_unwritable_display() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    let before = world.runner.calls().len();
    let result = backend.execute(&displays[1], operation_for(&displays[0].identity, "usb-c"));
    let Err(ExecuteError::Refused(refusal)) = result else {
        panic!("want a refusal, got {result:?}");
    };
    assert_eq!(refusal.reason, Reason::TargetNotReady);
    assert_eq!(world.runner.calls().len(), before);
}

/// A Mac with nothing attached is a working backend with no displays, not a backend that cannot
/// run.
///
/// Go: `TestPreflightAcceptsAMacWithNoDisplays`
#[test]
fn preflight_accepts_a_mac_with_no_displays() {
    let world = World::with_rules(vec![Rule::new(
        LIST_COMMAND,
        Execution::exited(1, EMPTY_FIXTURE, ""),
    )]);
    assert_eq!(ready(&world.backend()), Vec::new());
}

/// Go: `TestPreflightRefusesAToolItCannotTrust`
#[test]
fn preflight_refuses_a_tool_it_cannot_trust() {
    let world = World::new();
    let backend = world.backend();
    chmod(&world.binary, 0o777);
    assert_eq!(
        backend.preflight().map_err(|refusal| refusal.reason),
        Err(Reason::BackendNotReady)
    );
    fs::remove_file(&world.binary).expect("the binary removed");
    assert_eq!(
        backend.preflight().map_err(|refusal| refusal.reason),
        Err(Reason::BackendNotReady)
    );
}

/// Go: `TestPreflightRefusesOutputItDoesNotUnderstand`
#[test]
fn preflight_refuses_output_it_does_not_understand() {
    let world = World::with_rules(vec![Rule::new(
        LIST_COMMAND,
        printed("m1ddc 2.0 says hello\n"),
    )]);
    assert_eq!(
        world
            .backend()
            .preflight()
            .map_err(|refusal| refusal.reason),
        Err(Reason::BackendNotReady)
    );
}

/// The checks doctor reported, by name.
fn check(checks: &[Check], name: &str) -> Check {
    checks
        .iter()
        .find(|check| check.name == name)
        .cloned()
        .unwrap_or_else(|| panic!("doctor did not report {name}: {checks:?}"))
}

/// Go: `TestDoctorReportsTheBinaryAndTheDisplays`
#[test]
fn doctor_reports_the_binary_and_the_displays() {
    let world = World::new();
    let checks = world.backend().doctor();
    assert_eq!(
        check(&checks, "m1ddc binary").detail,
        world.binary.display().to_string()
    );
    assert_eq!(check(&checks, "m1ddc sha256").detail.len(), 64);
    // The stand-in is in a temporary directory, exactly the case the location note exists for.
    assert!(!check(&checks, "m1ddc location").ok);
    assert_eq!(check(&checks, "displays").detail, "2 connected displays");
}

/// Doctor is read-only: it may ask what is attached, but it never switches anything.
///
/// Go: `TestDoctorWritesNothing`
#[test]
fn doctor_writes_nothing() {
    let world = World::new();
    world.backend().doctor();
    assert!(!world.wrote());
}

/// The Mac's own panel is listed and passes: it is never a target, and a FAIL for it would be on
/// every Mac laptop's report.
///
/// Go: `TestDoctorPassesTheBuiltInPanel`
#[test]
fn doctor_passes_the_built_in_panel() {
    let world = World::with_rules(vec![Rule::new(LIST_COMMAND, printed(BUILT_IN_H16G))]);
    let panel = check(&world.backend().doctor(), "display 2");
    assert!(panel.ok);
    assert_eq!(panel.detail, "built-in");
}

/// What execute returns when the switch itself ends as `ending`.
fn execute_ending(ending: Execution) -> Result<(), ExecuteError> {
    let world = World::with_rules(vec![
        Rule::new(LIST_COMMAND, printed(LIST_FIXTURE)),
        Rule::new(SET_COMMAND, ending),
    ]);
    let backend = world.backend();
    let displays = ready(&backend);
    backend.execute(&displays[0], operation_for(&displays[0].identity, "usb-c"))
}

/// A switch that never started is a refusal: nothing was written.
#[test]
fn a_switch_that_never_started_is_a_refusal() {
    for ending in [
        Execution::NotStarted(NotStarted::SpawnFailed {
            program: PathBuf::from("/opt/homebrew/bin/m1ddc"),
            message: "No such file or directory".to_owned(),
        }),
        Execution::NotStarted(NotStarted::Disabled(Disabled::TestBuild)),
    ] {
        let result = execute_ending(ending.clone());
        let Err(ExecuteError::Refused(refusal)) = result else {
            panic!("{ending:?}: want a refusal, got {result:?}");
        };
        assert_eq!(refusal.reason, Reason::BackendNotReady, "{ending:?}");
    }
}

/// A switch that started and did not succeed leaves the write status unknown: a signal and a failed
/// read of the output alike.
#[test]
fn a_switch_that_started_and_failed_leaves_the_write_status_unknown() {
    for (exit, io_error) in [
        (Some(Exit::Signal(9)), None),
        (Some(Exit::Code(0)), Some("reading the output: broken pipe")),
        (Some(Exit::Code(1)), None),
    ] {
        let ending = Execution::Started(Started {
            exit,
            io_error: io_error.map(str::to_owned),
            stdout: String::new(),
            stderr: String::new(),
        });
        assert_eq!(
            execute_ending(ending),
            Err(ExecuteError::Failed(Failure {
                tool: "m1ddc",
                exit,
                io_error: io_error.map(str::to_owned),
            }))
        );
    }
}
