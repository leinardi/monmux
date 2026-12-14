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

//! [`info`]: every display reported, nothing written, and a broken system still reported.

use super::{checks, fake, name, supported, unsupported, unwritable};
use crate::app::info;
use crate::backend::{FakeCall, Status};
use crate::catalog::Match;
use crate::refusal::{Reason, Refusal};

/// Go: `TestInfoReportsEveryDisplay`
#[test]
fn info_reports_every_display() {
    let mut driver = fake(vec![supported(), unsupported(), unwritable()]);
    driver.checks = checks();
    let report = info(&driver);
    assert_eq!(report.problem, None);
    assert_eq!(report.backend, "ddcutil");
    assert_eq!(report.checks, checks());
    assert_eq!(report.displays.len(), 3);
    let identified = &report.displays[0];
    let Match::Exact(model) = identified.matched else {
        panic!("the supported display was not identified: {identified:?}");
    };
    assert_eq!(model.full_name(), "LG 38WR85QC-W");
    assert_eq!(
        identified.enabled_inputs,
        ["dp", "hdmi1", "hdmi2", "usb-c"].map(name)
    );
    let unknown = &report.displays[1];
    assert_eq!(unknown.matched, Match::None);
    assert!(
        unknown.enabled_inputs.is_empty(),
        "an unknown monitor was reported as switchable: {unknown:?}"
    );
}

/// A display monmux will not write to is still reported, with the status saying why; leaving it out
/// would look like the monitor was not attached at all.
///
/// Go: `TestInfoReportsUnwritableDisplaysWithTheirStatus`
#[test]
fn info_reports_unwritable_displays_with_their_status() {
    let mut driver = fake(vec![unwritable()]);
    driver.checks = checks();
    let report = info(&driver);
    assert_eq!(report.problem, None);
    let [reported] = report.displays.as_slice() else {
        panic!("reported {} displays, want 1", report.displays.len());
    };
    assert!(!reported.display.writable);
    assert_eq!(reported.display.status, Status::NoDdcChannel);
    // The model is recognised, which is worth showing, but nothing is offered for a display
    // monmux would refuse to write to.
    assert!(matches!(reported.matched, Match::Exact(_)));
    assert!(reported.enabled_inputs.is_empty());
}

/// Go: `TestInfoNeverWrites`
#[test]
fn info_never_writes() {
    let mut driver = fake(vec![supported()]);
    driver.checks = checks();
    info(&driver);
    assert_eq!(
        driver.calls(),
        [FakeCall::Preflight, FakeCall::Doctor, FakeCall::Enumerate]
    );
    assert!(driver.executed().is_empty());
}

/// A report with a problem still carries everything that could be collected: the state a user most
/// needs `info` for is the broken one.
///
/// Go: `TestInfoReportsWhatItCanWhenSomethingFailed`
#[test]
fn info_reports_what_it_can_when_something_failed() {
    // On Linux the displays come from sysfs, and a missing or too-old ddcutil stops no
    // enumeration, so the monitors are listed next to the check that explains why none of them
    // can be switched yet.
    let mut tool_missing = fake(vec![supported()]);
    tool_missing.preflight_error =
        Some(Refusal::new(Reason::BackendNotReady).with_detail("no ddcutil"));
    let mut no_sysfs = fake(Vec::new());
    no_sysfs.enumerate_error =
        Some(Refusal::new(Reason::EnumerationFailed).with_detail("no sysfs"));
    // When both failed, the tool is the root cause, so it is the one reported.
    let mut both = fake(Vec::new());
    both.preflight_error = Some(Refusal::new(Reason::BackendNotReady));
    both.enumerate_error = Some(Refusal::new(Reason::EnumerationFailed));
    for (case, mut driver, want, displays) in [
        (
            "the tool is not usable",
            tool_missing,
            Reason::BackendNotReady,
            1,
        ),
        (
            "the displays cannot be listed",
            no_sysfs,
            Reason::EnumerationFailed,
            0,
        ),
        ("both failed", both, Reason::BackendNotReady, 0),
    ] {
        driver.checks = checks();
        let report = info(&driver);
        assert_eq!(
            report.problem.as_ref().map(|problem| problem.reason),
            Some(want),
            "{case}"
        );
        assert_eq!(report.checks, checks(), "{case}: the checks were dropped");
        assert_eq!(report.displays.len(), displays, "{case}");
        assert!(
            driver.calls().contains(&FakeCall::Doctor),
            "{case}: no doctor"
        );
        assert!(
            driver.calls().contains(&FakeCall::Enumerate),
            "{case}: enumeration was skipped"
        );
    }
}
