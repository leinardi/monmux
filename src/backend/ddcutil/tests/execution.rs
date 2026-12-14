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

//! What a finished write means, for every way a run can end. The one distinction monmux must never
//! get wrong: a tool that never started wrote nothing, and a tool that started may have written,
//! whatever happened to it next.

use std::path::PathBuf;

use super::world::{HELP_OUTPUT, VERSION_OUTPUT, World, printed, ready};
use crate::backend::exec::{Disabled, Execution, Exit, NotStarted, Rule, Started};
use crate::backend::tests::lg_operation;
use crate::backend::{Backend, ExecuteError, Failure};
use crate::refusal::Reason;

/// What execute returns when the switch itself ends as `ending`.
fn execute_ending(ending: Execution) -> (Result<(), ExecuteError>, World) {
    let world = World::with_rules(vec![
        Rule::new("--version", printed(VERSION_OUTPUT)),
        Rule::new("--help", printed(HELP_OUTPUT)),
        Rule::new("setvcp", ending),
    ]);
    let backend = world.backend();
    let displays = ready(&backend);
    let result = backend.execute(&displays[0], lg_operation());
    drop(backend);
    (result, world)
}

/// A started run that ended as `exit`, with `io_error`.
fn started(exit: Option<Exit>, io_error: Option<&str>) -> Execution {
    Execution::Started(Started {
        exit,
        io_error: io_error.map(str::to_owned),
        stdout: String::new(),
        stderr: String::new(),
    })
}

/// A run that never started is a refusal, and says nothing was written.
#[test]
fn a_switch_that_never_started_is_a_refusal() {
    for ending in [
        Execution::NotStarted(NotStarted::SpawnFailed {
            program: PathBuf::from("/usr/bin/ddcutil"),
            message: "No such file or directory".to_owned(),
        }),
        Execution::NotStarted(NotStarted::Disabled(Disabled::TestBuild)),
    ] {
        let (result, world) = execute_ending(ending.clone());
        let Err(ExecuteError::Refused(refusal)) = result else {
            panic!("{ending:?}: want a refusal, got {result:?}");
        };
        assert_eq!(refusal.reason, Reason::BackendNotReady, "{ending:?}");
        assert!(
            refusal
                .render(false)
                .ends_with("No DDC write was performed."),
            "{ending:?}"
        );
        assert!(
            refusal
                .detail
                .as_deref()
                .unwrap_or_default()
                .starts_with("ddcutil did not start: "),
            "{refusal:?}"
        );
        assert_eq!(world.runner.lines().len(), 3, "the switch ran once");
    }
}

/// A run that started and did not succeed is a failure with the write status unknown, never a
/// refusal: a signal, a non-zero exit and a failed read of the output alike.
#[test]
fn a_switch_that_started_and_failed_leaves_the_write_status_unknown() {
    for (ending, exit, io_error) in [
        (
            started(Some(Exit::Signal(9)), None),
            Some(Exit::Signal(9)),
            None,
        ),
        (
            started(Some(Exit::Code(0)), Some("reading the output: broken pipe")),
            Some(Exit::Code(0)),
            Some("reading the output: broken pipe"),
        ),
        (Execution::exited(3, "", "boom"), Some(Exit::Code(3)), None),
        (
            started(None, Some("interrupted")),
            None,
            Some("interrupted"),
        ),
    ] {
        let (result, _) = execute_ending(ending.clone());
        let want = Failure {
            tool: "ddcutil",
            exit,
            io_error: io_error.map(str::to_owned),
        };
        assert_eq!(result, Err(ExecuteError::Failed(want)), "{ending:?}");
    }
    let (result, _) = execute_ending(Execution::exited(3, "", "boom"));
    let message = result.expect_err("a failure").to_string();
    assert_eq!(
        message,
        "ddcutil exited with status 3; the write status is unknown"
    );
}

/// A clean run is a switch sent.
#[test]
fn a_switch_that_succeeded_is_sent() {
    let (result, _) = execute_ending(printed(""));
    assert_eq!(result, Ok(()));
}
