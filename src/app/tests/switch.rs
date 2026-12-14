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

//! [`switch`]: the order of the steps, the refusals, and the line between "nothing was written"
//! and "the write status is unknown".

use std::io;

use super::{assumed, fake, name, request, supported, unsupported, unwritable};
use crate::app::{Effect, ExecutionError, Options, SwitchError, UNKNOWN_WRITE_STATUS, switch};
use crate::backend::exec::Exit;
use crate::backend::{Display, ExecuteError, Failure, Fake, FakeCall};
use crate::catalog::{Mechanism, Model};
use crate::policy::Request;
use crate::refusal::{Reason, Refusal};

/// A real run: no dry run, no hook.
fn plain() -> Options<'static> {
    Options {
        dry_run: false,
        on_assumed: None,
    }
}

/// The reason of a refusal, or a panic naming what came back instead.
fn refused(result: Result<impl std::fmt::Debug, SwitchError>) -> Refusal {
    match result {
        Err(SwitchError::Refused(refusal)) => refusal,
        other => panic!("want a refusal, got {other:?}"),
    }
}

/// Go: `TestSwitchRunsEveryStepInOrderAndSendsOnce`
#[test]
fn a_switch_runs_every_step_in_order_and_sends_once() {
    let driver = fake(vec![supported(), unsupported()]);
    let outcome = switch(&driver, &request(), plain()).expect("a supported display is switched");
    assert_eq!(
        driver.calls(),
        [
            FakeCall::Preflight,
            FakeCall::Enumerate,
            FakeCall::Ready,
            FakeCall::Plan,
            FakeCall::Execute,
        ]
    );
    assert_eq!(outcome.effect, Effect::Sent);
    // Everything the CLI needs to say what happened, without asking again.
    assert_eq!(outcome.backend, "ddcutil");
    assert_eq!(outcome.input, name("usb-c"));
    assert_eq!(outcome.model.full_name(), "LG 38WR85QC-W");
    assert_eq!(outcome.display.handle, supported().handle);
    assert_eq!(outcome.operation.value(), 0xD1);
    assert!(!outcome.assumed);
    assert_eq!(driver.executed(), [outcome.operation]);
    // What was written to matters as much as what was written: the unsupported display was
    // enumerated alongside the supported one.
    assert_eq!(driver.targets(), [supported()]);
    assert!(
        !outcome.command.path.as_os_str().is_empty(),
        "the outcome carries no command, so nothing can be printed"
    );
}

/// A dry run reaches the point where the command exists, and stops there.
///
/// Go: `TestDryRunBuildsTheCommandAndWritesNothing`
#[test]
fn a_dry_run_builds_the_command_and_writes_nothing() {
    let driver = fake(vec![supported()]);
    let options = Options {
        dry_run: true,
        on_assumed: None,
    };
    let outcome = switch(&driver, &request(), options).expect("a dry run");
    assert_eq!(
        driver.calls(),
        [
            FakeCall::Preflight,
            FakeCall::Enumerate,
            FakeCall::Ready,
            FakeCall::Plan,
        ]
    );
    assert_eq!(outcome.effect, Effect::DryRun);
    assert!(!outcome.command.path.as_os_str().is_empty());
    assert!(driver.executed().is_empty());
}

/// The fake backend reporting the supported display, scripted by `script`.
fn scripted(script: fn(&mut Fake)) -> Fake {
    let mut driver = fake(vec![supported()]);
    script(&mut driver);
    driver
}

/// Every layer's refusal: the case, the backend, the request and the reason it must refuse with.
fn refusal_cases() -> [(&'static str, Fake, Request<'static>, Reason); 11] {
    [
        (
            "the tool is not usable",
            scripted(|driver| {
                driver.preflight_error =
                    Some(Refusal::new(Reason::BackendNotReady).with_detail("no ddcutil"));
            }),
            request(),
            Reason::BackendNotReady,
        ),
        (
            "the displays cannot be listed",
            scripted(|driver| {
                driver.enumerate_error =
                    Some(Refusal::new(Reason::EnumerationFailed).with_detail("no sysfs"));
            }),
            request(),
            Reason::EnumerationFailed,
        ),
        (
            "nothing is attached",
            fake(Vec::new()),
            request(),
            Reason::NoDisplays,
        ),
        (
            "the monitor is not in the catalog",
            fake(vec![unsupported()]),
            request(),
            Reason::UnknownMonitor,
        ),
        (
            "the only supported display cannot be written to",
            fake(vec![unwritable()]),
            request(),
            Reason::DisplayNotWritable,
        ),
        (
            "two supported displays and no pin",
            fake(vec![supported(), supported()]),
            request(),
            Reason::MultipleCandidates,
        ),
        (
            "the serial pin matches nothing",
            fake(vec![supported()]),
            Request {
                serial: Some("OTHERSERIAL".to_owned()),
                ..request()
            },
            Reason::SerialMismatch,
        ),
        (
            "the input was never verified on this model",
            fake(vec![supported()]),
            Request {
                input: name("hdmi3"),
                ..request()
            },
            Reason::InputNotEnabled,
        ),
        (
            "the target cannot be reached",
            scripted(|driver| {
                driver.ready_error =
                    Some(Refusal::new(Reason::TargetNotReady).with_detail("/dev/i2c-5"));
            }),
            request(),
            Reason::TargetNotReady,
        ),
        (
            "the command cannot be built",
            scripted(|driver| {
                driver.plan_error =
                    Some(Refusal::new(Reason::InvalidOperation).with_detail("unknown mechanism"));
            }),
            request(),
            Reason::InvalidOperation,
        ),
        // The identity changed between enumeration and the write. The backend refuses inside
        // execute, and that refusal reaches the caller unchanged.
        (
            "the display is no longer the one that was identified",
            scripted(|driver| {
                driver.execute_error = Some(
                    Refusal::new(Reason::IdentityChanged)
                        .with_detail("the EDID changed")
                        .into(),
                );
            }),
            request(),
            Reason::IdentityChanged,
        ),
    ]
}

/// Every way a switch can be refused, and the one thing they all have in common: it is a refusal,
/// never a failure with an unknown write status.
///
/// Go: `TestSwitchRefusesWithTheReasonOfTheLayerThatRefused`
#[test]
fn a_switch_refuses_with_the_reason_of_the_layer_that_refused() {
    for (case, driver, request, want) in refusal_cases() {
        let refusal = refused(switch(&driver, &request, plain()));
        assert_eq!(refusal.reason, want, "{case}");
    }
}

/// A refusal means nothing was written, so no refused path reaches the tool, except the identity
/// check, which the backend performs inside execute.
///
/// Go: `TestARefusedSwitchNeverWrites`
#[test]
fn a_refused_switch_never_writes() {
    let mut not_ready = fake(Vec::new());
    not_ready.preflight_error = Some(Refusal::new(Reason::BackendNotReady));
    let mut unreachable = fake(vec![supported()]);
    unreachable.ready_error = Some(Refusal::new(Reason::TargetNotReady));
    for driver in [
        not_ready,
        fake(Vec::new()),
        fake(vec![unsupported()]),
        fake(vec![unwritable()]),
        unreachable,
    ] {
        refused(switch(&driver, &request(), plain()));
        assert!(
            !driver.calls().contains(&FakeCall::Execute),
            "a refused switch still called execute: {:?}",
            driver.calls()
        );
    }
}

/// The distinction the exit codes rest on: a tool that ran and failed leaves the write status
/// unknown, and says so; it is never a refusal.
///
/// Go: `TestAToolThatRanAndFailedIsNotARefusal`
#[test]
fn a_tool_that_ran_and_failed_is_not_a_refusal() {
    let failure = Failure {
        tool: "ddcutil",
        exit: Some(Exit::Code(1)),
        io_error: None,
    };
    let mut driver = fake(vec![supported()]);
    driver.execute_error = Some(ExecuteError::Failed(failure.clone()));
    let error = match switch(&driver, &request(), plain()) {
        Err(SwitchError::Failed(error)) => error,
        other => panic!("want an execution failure, got {other:?}"),
    };
    assert_eq!(
        error,
        ExecutionError {
            backend: "ddcutil".to_owned(),
            failure,
        },
        "the backend's failure was not preserved"
    );
    let message = error.to_string();
    assert_eq!(
        message,
        format!("ddcutil failed: ddcutil exited with status 1. {UNKNOWN_WRITE_STATUS}")
    );
    assert!(
        !message.contains("No DDC write was performed"),
        "the message claims no write was performed: {message}"
    );
}

/// A tool that never started is a refusal, because nothing can have been written.
///
/// Go: `TestAToolThatNeverStartedStaysARefusal`
#[test]
fn a_tool_that_never_started_stays_a_refusal() {
    let mut driver = fake(vec![supported()]);
    driver.execute_error = Some(
        Refusal::new(Reason::BackendNotReady)
            .with_detail("ddcutil did not start")
            .into(),
    );
    let refusal = refused(switch(&driver, &request(), plain()));
    assert_eq!(refusal.reason, Reason::BackendNotReady);
    assert!(
        refusal.to_string().contains("No DDC write was performed"),
        "the refusal does not say that nothing was written:\n{refusal}"
    );
}

/// A serial pin selects one physical unit out of several identical ones, and the assertion is about
/// what execute was handed, not about what the outcome says was decided.
///
/// Go: `TestASerialPinSelectsTheUnitItNames`
#[test]
fn a_serial_pin_selects_the_unit_it_names() {
    let mut other = supported();
    other.handle = "card1-DP-3".to_owned();
    other.label = "card1-DP-3".to_owned();
    other.identity.serial_string = Some("TESTSERIAL02".to_owned());
    let driver = fake(vec![supported(), other.clone()]);
    let pinned = Request {
        serial: Some("TESTSERIAL02".to_owned()),
        ..request()
    };
    let outcome = switch(&driver, &pinned, plain()).expect("a pinned display is switched");
    assert_eq!(outcome.display.handle, other.handle);
    assert_eq!(driver.targets(), [other]);
}

/// Go: `TestSwitchWarnsBeforeItWritesWithoutIdentification`
#[test]
fn a_switch_warns_before_it_writes_without_identification() {
    let driver = fake(vec![unsupported()]);
    let mut warned = Vec::new();
    let mut hook = |display: &Display, model: &Model, input| {
        warned.push(format!("{} {} {input}", display.label, model.full_name()));
        // Nothing may have been checked, planned or sent by the time the user is warned.
        assert_eq!(driver.calls(), [FakeCall::Preflight, FakeCall::Enumerate]);
        Ok(())
    };
    let options = Options {
        dry_run: false,
        on_assumed: Some(&mut hook),
    };
    let outcome = switch(&driver, &assumed(), options).expect("an assumed model is switched");
    assert!(
        outcome.assumed,
        "the outcome does not say identification was bypassed"
    );
    assert_eq!(outcome.operation.mechanism(), Mechanism::InputSource);
    assert_eq!(warned, ["card1-HDMI-A-1 AOC Q27P1B hdmi"]);
}

/// The warning is the only guard this path has, so a switch whose warning could not be printed
/// does not happen.
///
/// Go: `TestSwitchStopsWhenTheWarningCannotBePrinted`
#[test]
fn a_switch_stops_when_the_warning_cannot_be_printed() {
    let driver = fake(vec![unsupported()]);
    let mut hook = |_: &Display, _: &Model, _| Err(io::Error::from(io::ErrorKind::StorageFull));
    let options = Options {
        dry_run: false,
        on_assumed: Some(&mut hook),
    };
    match switch(&driver, &assumed(), options) {
        Err(SwitchError::Warning(error)) => assert_eq!(error.kind(), io::ErrorKind::StorageFull),
        other => panic!("want the warning's error, got {other:?}"),
    }
    assert_eq!(driver.calls(), [FakeCall::Preflight, FakeCall::Enumerate]);
    assert!(driver.executed().is_empty());
}

/// An identified switch never calls the hook: there is nothing to warn about.
///
/// Go: `TestSwitchDoesNotWarnWhenTheDisplayWasIdentified`
#[test]
fn a_switch_does_not_warn_when_the_display_was_identified() {
    let driver = fake(vec![supported()]);
    let mut called = false;
    let mut hook = |_: &Display, _: &Model, _| {
        called = true;
        Ok(())
    };
    let options = Options {
        dry_run: false,
        on_assumed: Some(&mut hook),
    };
    switch(&driver, &request(), options).expect("a supported display is switched");
    assert!(!called, "an identified switch printed the bypass warning");
}

/// The hook is handed shared references, so it cannot alter what is written; what is written is
/// the display the warning named.
///
/// Go: `TestTheWarningCallbackCannotRedirectTheWrite`
#[test]
fn the_warning_hook_cannot_redirect_the_write() {
    let driver = fake(vec![unsupported()]);
    let mut shown = Vec::new();
    let mut hook = |display: &Display, _: &Model, _| {
        shown.push(display.clone());
        Ok(())
    };
    let options = Options {
        dry_run: false,
        on_assumed: Some(&mut hook),
    };
    switch(&driver, &assumed(), options).expect("an assumed model is switched");
    assert_eq!(shown, [unsupported()]);
    assert_eq!(driver.targets(), shown);
}
