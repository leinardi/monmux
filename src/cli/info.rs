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

//! `monmux info` and `monmux doctor`: what monmux can see. Neither writes anything.
//!
//! The report is printed even when something failed, because it is the diagnostic for exactly those
//! failures: a missing ddcutil does not stop Linux from listing the monitors, and seeing them next
//! to the check that explains why none of them can be switched is the point. What stopped it then
//! follows as one line on stderr, worded as a diagnostic rather than as a refused write.

use std::io::Write;

use super::render::{json, text};
use super::{Exit, Open, OpenError, error_line, report_write_failure};
use crate::app::{self, Report};

/// `monmux info`.
pub(super) fn info(
    open: &Open<'_>,
    as_json: bool,
    show_serial: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Exit {
    let report = match report(open, stderr) {
        Ok(report) => report,
        Err(exit) => return exit,
    };
    let written = if as_json {
        json::write(stdout, &json::report(&report, show_serial))
    } else {
        stdout.write_all(text::report(&report, show_serial).as_bytes())
    };
    if let Err(error) = written {
        return report_write_failure(stderr, "the report", &error);
    }
    // The document carries the problem itself: it is not printed a second time as prose.
    if as_json {
        return if report.problem.is_some() {
            Exit::Refused
        } else {
            Exit::Success
        };
    }
    finish(&report, stderr)
}

/// `monmux doctor`: the backend's checks, from the same report.
pub(super) fn doctor(open: &Open<'_>, stdout: &mut dyn Write, stderr: &mut dyn Write) -> Exit {
    let report = match report(open, stderr) {
        Ok(report) => report,
        Err(exit) => return exit,
    };
    if let Err(error) = stdout.write_all(text::doctor(&report).as_bytes()) {
        return report_write_failure(stderr, "the checks", &error);
    }
    finish(&report, stderr)
}

/// Opens the backend and asks it what it can see.
///
/// # Errors
///
/// The exit, already reported on stderr: 1 when the configuration cannot be used, 2 when the
/// backend refused.
fn report(open: &Open<'_>, stderr: &mut dyn Write) -> Result<Report, Exit> {
    match open.open() {
        Ok((_, backend)) => Ok(app::info(backend.as_ref())),
        Err(OpenError::Config(error)) => {
            error_line(stderr, &error.to_string());
            Err(Exit::Failed)
        }
        Err(OpenError::Refused(refusal)) => {
            let _ = writeln!(stderr, "{}", text::not_ready(&refusal));
            Err(Exit::Refused)
        }
    }
}

/// The exit of a report that was printed: 0, or 2 with the one line naming the refusal that kept it
/// from being complete.
fn finish(report: &Report, stderr: &mut dyn Write) -> Exit {
    match &report.problem {
        Some(problem) => {
            let _ = writeln!(stderr, "{}", text::not_ready(problem));
            Exit::Refused
        }
        None => Exit::Success,
    }
}
