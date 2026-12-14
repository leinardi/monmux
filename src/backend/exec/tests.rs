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

use std::ffi::OsStr;
use std::path::Path;

use super::{
    Call, Disabled, Execution, Exit, NotStarted, RecordingRunner, Rule, Runner, Started,
    execution_disabled,
};

fn args(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

/// A test build refuses whatever the environment says, so the guard holds even where
/// `MONMUX_NO_EXEC` is unset; the variable disables execution when present at all.
///
/// Go: `TestExecutionDisabledExplainsItself`
#[test]
fn execution_is_disabled_in_a_test_build_or_by_the_variable() {
    assert_eq!(execution_disabled(true, None), Some(Disabled::TestBuild));
    assert_eq!(
        execution_disabled(true, Some(OsStr::new("1"))),
        Some(Disabled::TestBuild)
    );
    for value in ["1", "0", ""] {
        assert_eq!(
            execution_disabled(false, Some(OsStr::new(value))),
            Some(Disabled::NoExecEnv),
            "{value:?}"
        );
    }
    assert_eq!(execution_disabled(false, None), None);
    assert_eq!(
        NotStarted::Disabled(Disabled::TestBuild).to_string(),
        "execution is disabled: running in a test build"
    );
    assert_eq!(
        NotStarted::Disabled(Disabled::NoExecEnv).to_string(),
        "execution is disabled: MONMUX_NO_EXEC is set"
    );
}

/// Started is recognised from the variant alone: whatever happened after the spawn (a non-zero
/// exit, a signal, a failed read, an unknown status), the process ran and may have written.
///
/// Go: `TestStartedDistinguishesNeverRanFromExitedNonZero`
#[test]
fn only_a_refusal_or_a_failed_spawn_is_not_started() {
    let started = |exit, io_error: Option<&str>| {
        Execution::Started(Started {
            exit,
            io_error: io_error.map(str::to_owned),
            stdout: String::new(),
            stderr: String::new(),
        })
    };
    for (name, execution, want_started, want_success) in [
        ("clean run", Execution::exited(0, "", ""), true, true),
        ("exited non-zero", Execution::exited(2, "", ""), true, false),
        (
            "killed by a signal",
            started(Some(Exit::Signal(9)), None),
            true,
            false,
        ),
        (
            "output read failed after a clean exit",
            started(Some(Exit::Code(0)), Some("broken pipe")),
            true,
            false,
        ),
        (
            "waiting failed",
            started(None, Some("interrupted")),
            true,
            false,
        ),
        (
            "execution refused",
            Execution::NotStarted(NotStarted::Disabled(Disabled::NoExecEnv)),
            false,
            false,
        ),
        (
            "spawn failed",
            Execution::NotStarted(NotStarted::SpawnFailed {
                program: "/usr/bin/ddcutil".into(),
                message: "No such file or directory".to_owned(),
            }),
            false,
            false,
        ),
        (
            "relative program",
            Execution::NotStarted(NotStarted::NotAbsolute {
                program: "ddcutil".into(),
            }),
            false,
            false,
        ),
    ] {
        assert_eq!(execution.started(), want_started, "{name}");
        assert_eq!(execution.succeeded().is_some(), want_success, "{name}");
    }
}

/// Go: `TestFakeRecordsAndAnswers`
#[test]
fn the_recording_runner_records_and_answers() {
    let refused = Execution::NotStarted(NotStarted::Disabled(Disabled::NoExecEnv));
    let runner = RecordingRunner::new(vec![
        Rule::new("--version", Execution::exited(0, "ddcutil 2.2.5", "")),
        Rule::new("detect", refused.clone()),
    ]);
    let ddcutil = Path::new("/usr/bin/ddcutil");
    let version = runner.run(ddcutil, &args(&["--version"]));
    assert_eq!(
        version.succeeded().map(|run| run.stdout.as_str()),
        Some("ddcutil 2.2.5")
    );
    assert_eq!(runner.run(ddcutil, &args(&["detect"])), refused);
    assert_eq!(
        runner.lines(),
        ["/usr/bin/ddcutil --version", "/usr/bin/ddcutil detect"]
    );
}

/// An unscripted call is a test bug, and fails the test rather than answering.
///
/// Go: `TestFakeRecordsAndAnswers` (the unscripted command)
#[test]
#[should_panic(expected = "no rule for \"/usr/bin/ddcutil setvcp\"")]
fn an_unscripted_call_panics() {
    let runner = RecordingRunner::new(vec![Rule::new("detect", Execution::exited(0, "", ""))]);
    runner.run(Path::new("/usr/bin/ddcutil"), &args(&["setvcp"]));
}

/// Go: `TestFakeCopiesTheArgumentsItRecords`
#[test]
fn the_recording_runner_keeps_its_own_copy_of_the_arguments() {
    let runner = RecordingRunner::new(vec![Rule::new("", Execution::exited(0, "", ""))]);
    let mut arguments = args(&["setvcp", "0xF4"]);
    runner.run(Path::new("/usr/bin/ddcutil"), &arguments);
    arguments[1] = "0x60".to_owned();
    assert_eq!(
        runner.calls(),
        [Call {
            program: "/usr/bin/ddcutil".into(),
            args: args(&["setvcp", "0xF4"]),
        }]
    );
}

/// A backend re-reads a display's identity at the last moment, and a test needs that second read
/// to disagree with the first.
///
/// Go: `TestFakeCanAnswerTheSameCommandTwiceDifferently`
#[test]
fn the_same_command_can_answer_differently_the_second_time() {
    let runner = RecordingRunner::new(vec![
        Rule::new("display list", Execution::exited(0, "first", "")).times(1),
        Rule::new("display list", Execution::exited(0, "second", "")),
    ]);
    let m1ddc = Path::new("/opt/homebrew/bin/m1ddc");
    let outputs: Vec<String> = (0..3)
        .map(|_| match runner.run(m1ddc, &args(&["display", "list"])) {
            Execution::Started(started) => started.stdout,
            Execution::NotStarted(not_started) => not_started.to_string(),
        })
        .collect();
    assert_eq!(outputs, ["first", "second", "second"]);
}

/// Go: `TestFakeFuncAnswersEveryCall`
#[test]
fn an_answer_function_answers_every_call() {
    let runner = RecordingRunner::answering(|call| Execution::exited(0, &call.line(), ""));
    let answer = runner.run(Path::new("/usr/bin/ddcutil"), &args(&["detect"]));
    assert_eq!(
        answer.succeeded().map(|run| run.stdout.as_str()),
        Some("/usr/bin/ddcutil detect")
    );
}
