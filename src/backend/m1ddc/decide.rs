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

//! Every decision the m1ddc backend takes: what to run, whether the tool answered acceptably,
//! whether the display is still the one that was identified, and what a finished write means. None
//! of it needs macOS, so none of it carries a `cfg` and all of it is tested on the Linux development
//! host; the macOS-only glue performs the I/O.

use std::collections::HashMap;
use std::path::Path;

use super::NAME;
use super::parse::{Record, no_displays_reported, parse_display_list};
use crate::backend::exec::Execution;
use crate::backend::{
    Command, Display, ExecuteError, Status, execution_outcome, run_failure, validate_operation,
};
use crate::catalog::{Mechanism, Operation};
use crate::refusal::{Reason, Refusal};

/// Asks m1ddc what is attached. It is the only command monmux runs that is not a switch, and it
/// reads nothing from the monitor over DDC: the display list comes from the IORegistry and
/// CoreGraphics.
///
/// `get input` and `get input-alt` do talk to the monitor, and monmux never runs them: no decision
/// here depends on what the display says its current input is.
pub(super) const LIST_ARGS: [&str; 3] = [DISPLAY_SUBCOMMAND, "list", "detailed"];

/// m1ddc's verb for everything that names a display.
const DISPLAY_SUBCOMMAND: &str = "display";

/// Where a package manager puts m1ddc on macOS. A binary found elsewhere still runs (it may be a
/// deliberate build), but doctor says so.
pub(super) const TRUSTED_PREFIXES: [&str; 2] = ["/opt/homebrew/", "/usr/local/"];

/// Every mechanism this backend performs. A model whose mechanism is not here is refused with
/// invalid-operation; there is no fallback to another mechanism, another VCP code or another value.
const IMPLEMENTED: [Mechanism; 2] = [Mechanism::LgAltInput, Mechanism::InputSource];

/// The invocation for a display selected by its UUID.
///
/// m1ddc's default identification method is uuid, and the parser only ever produces a UUID-shaped
/// handle, so the value here can never be taken for the list index m1ddc also accepts in that
/// position: that index moves when a monitor is plugged in.
pub(super) fn plan(path: &Path, uuid: &str, operation: Operation) -> Command {
    let mut args = vec![DISPLAY_SUBCOMMAND.to_owned(), uuid.to_owned()];
    args.extend(arguments(operation.mechanism(), operation.value()));
    Command {
        path: path.to_path_buf(),
        args,
        // The UUID identifies the physical unit.
        redact: vec![1],
    }
}

/// The `set` invocation for one mechanism and one value. It is split out of [`plan`] so a test can
/// pin the exact argv for a value the catalog does not hold: rendering argv is not the same power
/// as making a backend run it, and only the catalog can build an [`Operation`].
///
/// m1ddc takes the value in decimal (the catalog records 0xD1, and m1ddc is handed 209) and sends
/// both halves of the SH/SL pair itself, so a value wider than a byte needs nothing special.
pub(super) fn arguments(mechanism: Mechanism, value: u16) -> Vec<String> {
    let feature = match mechanism {
        // The LG side channel.
        Mechanism::LgAltInput => "input-alt",
        // The standard Input Source feature, VCP 0x60. m1ddc does not read the monitor back, which
        // is what monmux wants: a read of 0x60 is unreliable, and monmux never confirms a switch.
        Mechanism::InputSource => "input",
    };
    vec!["set".to_owned(), feature.to_owned(), value.to_string()]
}

/// The check both plan and execute perform before anything else, so an operation this backend
/// cannot perform is refused as invalid-operation whatever else is wrong: the same reason, in the
/// same order, as the Linux backend gives for the same inputs.
pub(super) fn validate(operation: Operation) -> Result<(), Refusal> {
    validate_operation(operation, &IMPLEMENTED)
}

/// The invocation for a display the backend enumerated. It is the only place a command is built, so
/// plan cannot show one thing and execute run another, and it validates the operation again rather
/// than trusting its caller to have done so.
pub(super) fn plan_for(
    path: &Path,
    record: &Record,
    operation: Operation,
) -> Result<Command, Refusal> {
    validate(operation)?;
    let Some(uuid) = &record.uuid else {
        return Err(Refusal::new(Reason::TargetNotReady)
            .with_detail(format!(
                "Display {} has no UUID to address it by.",
                record.display.label
            ))
            .with_detected(vec![record.display.identity.clone()]));
    };
    Ok(plan(path, uuid, operation))
}

/// Reads one `display list detailed` run. Preflight, enumeration and the pre-write
/// re-verification all go through it, so they cannot disagree about what the tool's answer meant;
/// they differ only in the refusal `reason` a failure carries.
///
/// An empty list is a legitimate answer. m1ddc reports "No external display found" with a non-zero
/// exit status, and that is not a broken tool: it is a Mac with nothing plugged in, which the
/// policy reports as no-displays rather than as a backend that cannot run.
pub(super) fn interpret_list(
    reason: Reason,
    execution: &Execution,
) -> Result<Vec<Record>, Refusal> {
    let started = match execution {
        // A tool that never started says nothing about the displays, and it is always the same
        // problem: the backend is not usable at all.
        Execution::NotStarted(why) => {
            return Err(Refusal::new(Reason::BackendNotReady)
                .with_detail(format!("{NAME} did not start: {why}")));
        }
        Execution::Started(started) => started,
    };
    let output = format!("{}{}", started.stdout, started.stderr);
    let command = format!("{NAME} {}", LIST_ARGS.join(" "));
    if !started.succeeded() {
        if no_displays_reported(&output) {
            return Ok(Vec::new());
        }
        return Err(Refusal::new(reason)
            .with_detail(format!("{command} failed: {}", run_failure(execution))));
    }
    parse_display_list(&output).map_err(|_| {
        Refusal::new(reason).with_detail(format!(
            "{command} produced output monmux does not recognize."
        ))
    })
}

/// What enumeration reports for a set of records, in m1ddc's own order: the label "display 2" is
/// only true while the list is in the order m1ddc printed it.
pub(super) fn displays(records: &[Record]) -> Vec<Display> {
    records
        .iter()
        .map(|record| record.display.clone())
        .collect()
}

/// The writable records by handle, and the status of every record seen. Keeping both is what lets a
/// later refusal tell "monmux never saw this display" from "monmux saw it and cannot write to it".
pub(super) fn writable(records: &[Record]) -> (HashMap<String, Record>, HashMap<String, Status>) {
    let mut known = HashMap::new();
    let mut statuses = HashMap::new();
    for record in records {
        statuses.insert(record.display.handle.clone(), record.display.status);
        if record.display.writable {
            known.insert(record.display.handle.clone(), record.clone());
        }
    }
    (known, statuses)
}

/// What enumeration learned about a display, refusing for one that cannot be written to or was
/// never seen.
pub(super) fn lookup(
    known: &HashMap<String, Record>,
    statuses: &HashMap<String, Status>,
    display: &Display,
) -> Result<Record, Refusal> {
    if let Some(record) = known.get(&display.handle) {
        return Ok(record.clone());
    }
    let detail = match statuses.get(&display.handle) {
        Some(status) => format!(
            "Display {} was enumerated but cannot be written to (status: {status}).",
            display.label
        ),
        None => format!(
            "Display {} was not enumerated by this backend.",
            display.label
        ),
    };
    Err(Refusal::new(Reason::TargetNotReady)
        .with_detail(detail)
        .with_detected(vec![display.identity.clone()]))
}

/// Re-checks, immediately before a write, that the UUID still names the display it named when it
/// was identified.
///
/// The UUID is stable for a given panel, so a UUID that now reports a different identity means the
/// displays moved underneath monmux, and the input switch would land on the wrong monitor. Nothing
/// is sent.
pub(super) fn verify(records: &[Record], display: &Display) -> Result<(), Refusal> {
    let changed = |detail: String| {
        Refusal::new(Reason::IdentityChanged)
            .with_detail(detail)
            .with_detected(vec![display.identity.clone()])
    };
    let current = records
        .iter()
        .find(|record| record.uuid.as_deref() == Some(display.handle.as_str()));
    match current {
        Some(record) if record.display.identity == display.identity => Ok(()),
        Some(_) => Err(changed(format!(
            "The display behind {} is no longer the one that was identified.",
            display.label
        ))),
        None => Err(changed(format!(
            "Display {} is no longer attached under the UUID it was identified by.",
            display.label
        ))),
    }
}

/// What a finished m1ddc write means: nothing written when it never started, the write status
/// unknown when it started and did not succeed.
pub(super) fn outcome(display: &Display, execution: Execution) -> Result<(), ExecuteError> {
    execution_outcome(NAME, display, execution)
}

/// Whether the binary sits where a package manager would have put it.
pub(super) fn installed_where_expected(path: &Path) -> bool {
    path.to_str().is_some_and(|path| {
        TRUSTED_PREFIXES
            .iter()
            .any(|prefix| path.starts_with(prefix))
    })
}
