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

//! The JSON 1.0 contract: the documents `--json` prints. They are their own types, kept apart from
//! the internal ones on purpose, so a field renamed inside monmux cannot silently rename itself in
//! somebody's script.
//!
//! Every document carries `schemaVersion`. An absent optional value is omitted, never written as an
//! empty string or a zero; an array is always present. A serial is omitted when the display has
//! none or when it is withheld, and an identity whose serials were withheld says so with
//! `"redacted": true`. The closed sets are kebab-case enums.

use std::io::{self, Write};

use serde::Serialize;

use super::handle;
use crate::app::{DisplayReport, Effect, Outcome, Report};
use crate::backend::{Check, Status};
use crate::catalog::{Grade, Match, Mechanism, Model};
use crate::cli::version::Version;
use crate::edid::Identity;
use crate::refusal::{Reason, Refusal};

/// The version of the contract every document states.
const SCHEMA_VERSION: u32 = 1;

/// Writes one document, pretty-printed, and a final newline.
///
/// # Errors
///
/// The write's I/O error.
pub(in crate::cli) fn write(out: &mut dyn Write, document: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut *out, document)?;
    out.write_all(b"\n")
}

/// Whether a flag is off, for `skip_serializing_if`.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes the field by reference"
)]
const fn is_false(flag: &bool) -> bool {
    !*flag
}

/// What a switch came to. Each is paired with exactly one write status and one exit code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::cli) enum SwitchOutcome {
    /// The command was sent (exit 0). The switch is not independently confirmed.
    Sent,
    /// Nothing was executed (exit 0).
    DryRun,
    /// monmux declined; nothing was written (exit 2).
    Refused,
    /// The request was malformed or named something that does not exist, and nothing was touched
    /// (exit 64).
    InvalidRequest,
    /// The request could not be made, or the tool ran and failed (exit 1).
    Failed,
}

/// What monmux knows about the write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::cli) enum WriteStatus {
    /// The command was sent.
    Sent,
    /// Nothing left the process: a promise, made only for a dry run, a refusal and an invalid
    /// request.
    None,
    /// The write status is unknown: no promise either way.
    Unknown,
}

/// The kind of an `error` object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::cli) enum ErrorKind {
    /// The command line did not parse: an unknown flag, a missing or extra argument, a bad value
    /// (exit 64).
    Usage,
    /// The command line parsed and an argument names nothing: an input that is not a connector
    /// name, a catalog entry that does not exist (exit 64).
    Argument,
    /// The configuration file cannot be used (exit 1).
    Config,
    /// The tool ran and did not succeed; the write status is unknown (exit 1).
    Execution,
    /// The `--unsafe-model` warning could not be printed, so the switch stopped (exit 1).
    Warning,
}

/// An error: its kind, and the message, which is prose and not to be parsed.
#[derive(Debug, Serialize)]
pub(in crate::cli) struct ErrorObject {
    kind: ErrorKind,
    message: String,
}

/// The document of a command other than `switch` whose request was refused before it ran.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::cli) struct ErrorDocument {
    schema_version: u32,
    error: ErrorObject,
}

/// The error document.
pub(in crate::cli) fn error(kind: ErrorKind, message: String) -> ErrorDocument {
    ErrorDocument {
        schema_version: SCHEMA_VERSION,
        error: ErrorObject { kind, message },
    }
}

/// An identity as the contract writes it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct IdentityObject {
    manufacturer: String,
    product_code: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    serial_number: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    serial_string: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model_name: Option<String>,
    /// Whether serials the display exposes were withheld; omitted when nothing was.
    #[serde(skip_serializing_if = "is_false")]
    redacted: bool,
}

/// An identity, its serials withheld unless `show_serial`.
fn identity(identity: &Identity, show_serial: bool) -> IdentityObject {
    let shown = show_serial || !identity.has_serial();
    IdentityObject {
        manufacturer: identity.manufacturer.clone(),
        product_code: identity.product_code,
        serial_number: identity
            .serial_number
            .filter(|_| shown)
            .map(std::num::NonZeroU32::get),
        serial_string: identity.serial_string.clone().filter(|_| shown),
        model_name: identity.model_name.clone(),
        redacted: !shown,
    }
}

/// How an identity matched the catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum MatchKind {
    /// No entry claims it.
    None,
    /// Exactly one entry claims it.
    Exact,
    /// More than one entry claims it.
    Ambiguous,
}

/// The whole of `monmux info --json`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::cli) struct ReportDocument {
    schema_version: u32,
    backend: String,
    displays: Vec<DisplayObject>,
    checks: Vec<CheckObject>,
    /// What kept the report from being complete; the exit code is 2 when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<ProblemObject>,
}

/// One attached display, writable or not.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DisplayObject {
    label: String,
    handle: String,
    handle_private: bool,
    writable: bool,
    status: Status,
    identity: IdentityObject,
    #[serde(rename = "match")]
    matched: MatchKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    enabled_inputs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refused: Option<&'static str>,
}

/// One line of the backend's diagnostics.
#[derive(Debug, Serialize)]
struct CheckObject {
    name: String,
    ok: bool,
    detail: String,
}

/// The refusal that stopped a read-only report from being complete.
#[derive(Debug, Serialize)]
struct ProblemObject {
    reason: Reason,
    explanation: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

/// `monmux info --json`.
pub(in crate::cli) fn report(report: &Report, show_serial: bool) -> ReportDocument {
    ReportDocument {
        schema_version: SCHEMA_VERSION,
        backend: report.backend.clone(),
        displays: report
            .displays
            .iter()
            .map(|display| display_object(display, show_serial))
            .collect(),
        checks: report.checks.iter().map(check_object).collect(),
        problem: report.problem.as_ref().map(|problem| ProblemObject {
            reason: problem.reason,
            explanation: problem.reason.explanation(),
            detail: problem.detail.clone(),
        }),
    }
}

/// One display of the report.
fn display_object(reported: &DisplayReport, show_serial: bool) -> DisplayObject {
    let display = &reported.display;
    let (matched, model) = match reported.matched {
        Match::None => (MatchKind::None, None),
        Match::Exact(model) => (MatchKind::Exact, Some(model.full_name())),
        Match::Ambiguous => (MatchKind::Ambiguous, None),
    };
    DisplayObject {
        label: display.label.clone(),
        handle: handle(display, show_serial),
        handle_private: display.handle_private,
        writable: display.writable,
        status: display.status,
        identity: identity(&display.identity, show_serial),
        matched,
        model,
        enabled_inputs: reported
            .enabled_inputs
            .iter()
            .map(ToString::to_string)
            .collect(),
        refused: reported.refusal,
    }
}

/// One check.
fn check_object(check: &Check) -> CheckObject {
    CheckObject {
        name: check.name.clone(),
        ok: check.ok,
        detail: check.detail.clone(),
    }
}

/// The whole of one `monmux switch --json` run: exactly one is printed for every outcome.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::cli) struct SwitchDocument {
    schema_version: u32,
    outcome: SwitchOutcome,
    write_status: WriteStatus,
    /// The backend that handled the request; absent when none was opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    backend: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    display: Option<SwitchDisplay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    input: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    input_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    operation: Option<OperationObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    caveat: Option<&'static str>,
    /// Whether identification was bypassed with `--unsafe-model`: what happened, not what was
    /// asked for.
    assumed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    refusal: Option<RefusalObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<ErrorObject>,
}

/// The display that was written to, or would have been.
#[derive(Debug, Serialize)]
struct SwitchDisplay {
    label: String,
    handle: String,
}

/// The mechanism and the value the catalog records.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct OperationObject {
    mechanism: Mechanism,
    value: u16,
    value_hex: String,
}

/// Why monmux declined, with the identities it saw.
#[derive(Debug, Serialize)]
struct RefusalObject {
    reason: Reason,
    explanation: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    detected: Vec<IdentityObject>,
}

impl SwitchDocument {
    /// A document with only the pair, the backend and `assumed` filled in.
    const fn bare(
        outcome: SwitchOutcome,
        write_status: WriteStatus,
        backend: Option<String>,
        assumed: bool,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            outcome,
            write_status,
            backend,
            display: None,
            model: None,
            input: None,
            input_label: None,
            operation: None,
            command: None,
            caveat: None,
            assumed,
            refusal: None,
            error: None,
        }
    }
}

/// A switch that was sent or dry-run: the decision in full.
pub(in crate::cli) fn switch_decided(outcome: &Outcome<'_>, show_serial: bool) -> SwitchDocument {
    let (kind, write_status) = match outcome.effect {
        Effect::Sent => (SwitchOutcome::Sent, WriteStatus::Sent),
        Effect::DryRun => (SwitchOutcome::DryRun, WriteStatus::None),
    };
    let value = outcome.operation.value();
    SwitchDocument {
        display: Some(SwitchDisplay {
            label: outcome.display.label.clone(),
            handle: handle(&outcome.display, show_serial),
        }),
        model: Some(outcome.model.full_name()),
        input: Some(outcome.input.to_string()),
        input_label: Some(outcome.input.label()),
        operation: Some(OperationObject {
            mechanism: outcome.operation.mechanism(),
            value,
            value_hex: format!("0x{value:02X}"),
        }),
        command: Some(outcome.command.render(show_serial)),
        caveat: outcome.model.input_caveat(outcome.input),
        ..SwitchDocument::bare(
            kind,
            write_status,
            Some(outcome.backend.clone()),
            outcome.assumed,
        )
    }
}

/// A refused switch. It never carries a decision, even for a refusal raised after a target was
/// chosen: what monmux saw is in `detected` and `detail`.
pub(in crate::cli) fn switch_refused(
    backend: Option<String>,
    refusal: &Refusal,
    assumed: bool,
    show_serial: bool,
) -> SwitchDocument {
    SwitchDocument {
        refusal: Some(RefusalObject {
            reason: refusal.reason,
            explanation: refusal.reason.explanation(),
            detail: refusal.detail.clone(),
            detected: refusal
                .detected
                .iter()
                .map(|detected| identity(detected, show_serial))
                .collect(),
        }),
        ..SwitchDocument::bare(SwitchOutcome::Refused, WriteStatus::None, backend, assumed)
    }
}

/// A switch that failed: the request could not be made, or the tool ran and failed.
pub(in crate::cli) fn switch_failed(
    backend: Option<String>,
    kind: ErrorKind,
    message: String,
    assumed: bool,
) -> SwitchDocument {
    SwitchDocument {
        error: Some(ErrorObject { kind, message }),
        ..SwitchDocument::bare(
            SwitchOutcome::Failed,
            WriteStatus::Unknown,
            backend,
            assumed,
        )
    }
}

/// A switch whose request was refused before anything was touched: nothing was parsed into a
/// request, so nothing was bypassed and no backend was opened.
pub(in crate::cli) fn switch_invalid(kind: ErrorKind, message: String) -> SwitchDocument {
    SwitchDocument {
        error: Some(ErrorObject { kind, message }),
        ..SwitchDocument::bare(
            SwitchOutcome::InvalidRequest,
            WriteStatus::None,
            None,
            false,
        )
    }
}

/// The whole of `monmux catalog list --json`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::cli) struct CatalogDocument {
    schema_version: u32,
    models: Vec<ModelObject>,
    /// How many entries are listed, after any filter.
    count: usize,
    /// How many of those monmux may write to.
    write_enabled: usize,
}

/// The whole of `monmux catalog show --json`: one entry.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::cli) struct ModelDocument {
    schema_version: u32,
    #[serde(flatten)]
    model: ModelObject,
}

/// One catalog entry.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelObject {
    vendor: &'static str,
    name: &'static str,
    full_name: String,
    write_enabled: bool,
    identities: Vec<String>,
    refused_identities: Vec<RefusedIdentityObject>,
    mechanisms: Vec<Mechanism>,
    inputs: Vec<InputObject>,
    notes: &'static [&'static str],
    sources: &'static [&'static str],
}

/// One identity an entry recognises and refuses, with the reason.
#[derive(Debug, Serialize)]
struct RefusedIdentityObject {
    identity: String,
    reason: &'static str,
}

/// One recorded input of an entry, with its evidence.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InputObject {
    name: String,
    label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    mechanism: Option<Mechanism>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value_hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grade: Option<Grade>,
    #[serde(skip_serializing_if = "Option::is_none")]
    evidence: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    caveat: Option<&'static str>,
}

/// `monmux catalog list --json`.
pub(in crate::cli) fn catalog_list(found: &[&Model]) -> CatalogDocument {
    CatalogDocument {
        schema_version: SCHEMA_VERSION,
        models: found.iter().map(|model| model_object(model)).collect(),
        count: found.len(),
        write_enabled: found.iter().filter(|model| model.write_enabled()).count(),
    }
}

/// `monmux catalog show --json`.
pub(in crate::cli) fn catalog_model(model: &Model) -> ModelDocument {
    ModelDocument {
        schema_version: SCHEMA_VERSION,
        model: model_object(model),
    }
}

/// One entry as the contract writes it.
fn model_object(model: &Model) -> ModelObject {
    ModelObject {
        vendor: model.vendor(),
        name: model.name(),
        full_name: model.full_name(),
        write_enabled: model.write_enabled(),
        identities: model.identities().iter().map(ToString::to_string).collect(),
        refused_identities: model
            .refused_identities()
            .iter()
            .map(|refused| RefusedIdentityObject {
                identity: refused.identity().to_string(),
                reason: refused.reason(),
            })
            .collect(),
        mechanisms: super::text::mechanisms(model),
        inputs: model
            .recorded_inputs()
            .map(|input| {
                let value = model.input_value(input);
                InputObject {
                    name: input.to_string(),
                    label: input.label(),
                    mechanism: model.input_mechanism(input),
                    value,
                    value_hex: value.map(|value| format!("0x{value:02X}")),
                    grade: model.input_grade(input),
                    evidence: model.input_evidence(input),
                    caveat: model.input_caveat(input),
                }
            })
            .collect(),
        notes: model.notes(),
        sources: model.sources(),
    }
}

/// The whole of `monmux version --json`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::cli) struct VersionDocument {
    schema_version: u32,
    /// The version without a leading `v` and without `-dirty`, such as `1.0.0`, or `dev`.
    version: String,
    commit: &'static str,
    date: &'static str,
    /// Whether the build was made from a tree with uncommitted changes.
    dirty: bool,
    /// The architecture and operating system the binary was built for, such as `x86_64-linux`.
    target: String,
}

/// `monmux version --json`.
pub(in crate::cli) fn version(version: &Version) -> VersionDocument {
    VersionDocument {
        schema_version: SCHEMA_VERSION,
        version: version.plain.clone(),
        commit: version.commit,
        date: version.date,
        dirty: version.dirty,
        target: version.target.clone(),
    }
}
