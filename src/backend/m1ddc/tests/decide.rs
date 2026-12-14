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

use std::path::{Path, PathBuf};

use super::{EMPTY_FIXTURE, LIST_FIXTURE, TESTED_UUID, listed};
use crate::backend::exec::{Disabled, Execution, Exit, NotStarted, Started};
use crate::backend::m1ddc::decide::{
    LIST_ARGS, displays, installed_where_expected, interpret_list, lookup, outcome, plan_for,
    verify, writable,
};
use crate::backend::m1ddc::parse::parse_display_list;
use crate::backend::tests::operation_for;
use crate::backend::{Display, ExecuteError, Failure, Status};
use crate::catalog::Operation;
use crate::refusal::Reason;

/// Stands in for the path preflight resolved. Nothing runs it: these tests only build and inspect
/// commands.
const BINARY: &str = "/opt/homebrew/bin/m1ddc";

/// The catalog's USB-C operation for the captured LG.
fn operation() -> Operation {
    operation_for(&listed()[0].display.identity, "usb-c")
}

/// A started run that ended as `exit`, with `io_error`.
fn started(exit: Option<Exit>, io_error: Option<&str>, stdout: &str) -> Execution {
    Execution::Started(Started {
        exit,
        io_error: io_error.map(str::to_owned),
        stdout: stdout.to_owned(),
        stderr: String::new(),
    })
}

/// The listing is the only read m1ddc is asked for, and it asks the monitor nothing.
#[test]
fn the_listing_is_the_only_read() {
    assert_eq!(LIST_ARGS, ["display", "list", "detailed"]);
}

/// The golden test: these are the exact arguments monmux hands m1ddc for the tested LG
/// 38WR85QC-W. If a refactor changes them, it changes what reaches a monitor, and that must never
/// happen quietly.
///
/// Go: `TestGoldenCommandForTheTestedModel`
#[test]
fn the_golden_command_for_the_tested_model() {
    let records = listed();
    let command = plan_for(Path::new(BINARY), &records[0], operation()).expect("a plan");
    assert_eq!(command.path, PathBuf::from(BINARY));
    // 209 is 0xD1: the catalog records the VCP value in hex and m1ddc takes it in decimal.
    assert_eq!(
        command.args,
        ["display", TESTED_UUID, "set", "input-alt", "209"]
    );
    // The UUID identifies the physical unit.
    assert_eq!(command.redact, [1]);
    assert!(!command.to_string().contains(TESTED_UUID), "{command}");
    assert_eq!(
        command.render(true),
        format!("{BINARY} display {TESTED_UUID} set input-alt 209")
    );
}

/// A record with no UUID is never planned for, whatever the caller asks.
#[test]
fn a_record_without_a_uuid_is_never_planned_for() {
    let records = listed();
    assert_eq!(
        plan_for(Path::new(BINARY), &records[1], operation()).map_err(|refusal| refusal.reason),
        Err(Reason::TargetNotReady)
    );
}

/// A Mac with nothing attached is not a broken tool. m1ddc says so with a non-zero exit status,
/// and both preflight and enumeration read that as an empty list, so the policy refuses with
/// no-displays rather than backend-not-ready.
///
/// Go: `TestTheNoDisplayAnswerIsAnEmptyList`
#[test]
fn the_no_display_answer_is_an_empty_list() {
    let answer = Execution::exited(1, EMPTY_FIXTURE, "");
    for reason in [Reason::BackendNotReady, Reason::EnumerationFailed] {
        assert_eq!(interpret_list(reason, &answer), Ok(Vec::new()), "{reason}");
    }
}

/// Go: `TestInterpretListRefusesWithTheCallersReason`
#[test]
fn a_listing_refuses_with_the_callers_reason() {
    let failed = Execution::exited(2, "", "boom");
    for (name, execution, reason, want) in [
        (
            "a failed run during preflight",
            failed.clone(),
            Reason::BackendNotReady,
            Reason::BackendNotReady,
        ),
        (
            "a failed run during enumeration",
            failed.clone(),
            Reason::EnumerationFailed,
            Reason::EnumerationFailed,
        ),
        (
            "a failed run before a write",
            failed,
            Reason::IdentityChanged,
            Reason::IdentityChanged,
        ),
        (
            "a run killed by a signal",
            started(Some(Exit::Signal(9)), None, LIST_FIXTURE),
            Reason::IdentityChanged,
            Reason::IdentityChanged,
        ),
        (
            "unrecognized output",
            Execution::exited(0, "m1ddc 2.0 says hello\n", ""),
            Reason::BackendNotReady,
            Reason::BackendNotReady,
        ),
        // A tool that never started says nothing about the displays, and it is always the same
        // problem whoever asked.
        (
            "a tool that never started",
            Execution::NotStarted(NotStarted::Disabled(Disabled::TestBuild)),
            Reason::EnumerationFailed,
            Reason::BackendNotReady,
        ),
    ] {
        assert_eq!(
            interpret_list(reason, &execution).map_err(|refusal| refusal.reason),
            Err(want),
            "{name}"
        );
    }
}

/// m1ddc's numbering is only true while the list is in the order it printed, so what enumeration
/// reports keeps that order rather than sorting it.
///
/// Go: `TestDisplaysKeepTheOrderTheToolPrinted`
#[test]
fn displays_keep_the_order_the_tool_printed() {
    let records = listed();
    let listed_displays = displays(&records);
    assert_eq!(listed_displays.len(), records.len());
    for (index, display) in listed_displays.iter().enumerate() {
        assert_eq!(display, &records[index].display);
        assert_eq!(display.label, format!("display {}", index + 1));
    }
}

/// Go: `TestLookupRefusesDisplaysThatCannotBeWrittenTo`
#[test]
fn lookup_refuses_displays_that_cannot_be_written_to() {
    let records = listed();
    let (known, statuses) = writable(&records);
    assert_eq!(known.len(), 1);
    let found = lookup(&known, &statuses, &records[0].display).expect("the writable display");
    assert_eq!(found.uuid.as_deref(), Some(TESTED_UUID));
    // Enumerated, but with no UUID to address it by.
    let refused = lookup(&known, &statuses, &records[1].display).expect_err("no UUID");
    assert_eq!(refused.reason, Reason::TargetNotReady);
    assert!(
        refused
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("(status: no-uuid)"),
        "{refused:?}"
    );
    // Never enumerated at all.
    let stranger = Display {
        handle: "00000000-0000-4000-8000-000000000009".to_owned(),
        label: "display 9".to_owned(),
        ..records[0].display.clone()
    };
    let refused = lookup(&known, &statuses, &stranger).expect_err("a stranger");
    assert_eq!(refused.reason, Reason::TargetNotReady);
    assert!(
        refused
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("was not enumerated"),
        "{refused:?}"
    );
}

/// The check that runs immediately before the write: the UUID must still name the display it
/// named when it was identified.
///
/// Go: `TestVerifyRefusesADisplayThatIsNoLongerTheSameOne`
#[test]
fn verify_refuses_a_display_that_is_no_longer_the_same_one() {
    let records = listed();
    let target = &records[0].display;
    assert_eq!(verify(&records, target), Ok(()));
    let changed = parse_display_list(&LIST_FIXTURE.replacen("30676 (0x77d4)", "4660 (0x1234)", 1))
        .expect("the altered capture parses");
    for current in [&changed[..], &changed[1..], &[]] {
        assert_eq!(
            verify(current, target).map_err(|refusal| refusal.reason),
            Err(Reason::IdentityChanged)
        );
    }
}

/// A display with no UUID must not be matched by an empty handle: that would re-verify one monitor
/// and switch another.
///
/// Go: `TestVerifyNeverMatchesAnEmptyUUID`
#[test]
fn verify_never_matches_an_empty_uuid() {
    let records = listed();
    assert_eq!(
        verify(&records, &records[1].display).map_err(|refusal| refusal.reason),
        Err(Reason::IdentityChanged)
    );
}

/// The one distinction monmux must never get wrong: a tool that never started wrote nothing, and a
/// tool that started may have written, whatever happened to it next.
///
/// Go: `TestExecutionOutcomeSeparatesNotStartedFromFailed`
#[test]
fn the_outcome_separates_not_started_from_failed() {
    let target = listed().remove(0).display;
    assert_eq!(outcome(&target, Execution::exited(0, "", "")), Ok(()));
    for never in [
        Execution::NotStarted(NotStarted::Disabled(Disabled::NoExecEnv)),
        Execution::NotStarted(NotStarted::SpawnFailed {
            program: PathBuf::from(BINARY),
            message: "No such file or directory".to_owned(),
        }),
    ] {
        let result = outcome(&target, never.clone());
        let Err(ExecuteError::Refused(refusal)) = result else {
            panic!("{never:?}: want a refusal, got {result:?}");
        };
        assert_eq!(refusal.reason, Reason::BackendNotReady);
        assert!(
            refusal
                .detail
                .as_deref()
                .unwrap_or_default()
                .starts_with("m1ddc did not start: "),
            "{refusal:?}"
        );
    }
    for (ran, exit, io_error) in [
        (Execution::exited(3, "", ""), Some(Exit::Code(3)), None),
        (
            started(Some(Exit::Signal(9)), None, ""),
            Some(Exit::Signal(9)),
            None,
        ),
        (
            started(
                Some(Exit::Code(0)),
                Some("reading the output: broken pipe"),
                "",
            ),
            Some(Exit::Code(0)),
            Some("reading the output: broken pipe"),
        ),
    ] {
        assert_eq!(
            outcome(&target, ran.clone()),
            Err(ExecuteError::Failed(Failure {
                tool: "m1ddc",
                exit,
                io_error: io_error.map(str::to_owned),
            })),
            "{ran:?}"
        );
    }
    let message = outcome(&target, Execution::exited(3, "", ""))
        .expect_err("a failure")
        .to_string();
    assert!(message.contains("status 3"), "{message}");
}

/// Go: `TestInstalledWhereExpected`
#[test]
fn installed_where_expected_is_a_package_managers_location() {
    for path in ["/opt/homebrew/bin/m1ddc", "/usr/local/bin/m1ddc"] {
        assert!(installed_where_expected(Path::new(path)), "{path}");
    }
    for path in [
        "/tmp/m1ddc",
        "/home/someone/bin/m1ddc",
        "/opt/homebrewery/m1ddc",
    ] {
        assert!(!installed_where_expected(Path::new(path)), "{path}");
    }
}

/// The status is what a refusal names, and the built-in panel's is never "ok".
#[test]
fn every_record_keeps_its_status() {
    let (_, statuses) = writable(&listed());
    assert_eq!(statuses.get(TESTED_UUID), Some(&Status::Ok));
    assert_eq!(statuses.get(""), Some(&Status::NoUuid));
}
