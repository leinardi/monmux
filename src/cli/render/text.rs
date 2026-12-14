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

//! The prose output: what a person reads in a terminal. Every renderer builds the whole text first
//! and the caller writes it at once, so a failed write cannot leave half a report on the screen.

use std::fmt::Write as _;

use monmux_input::Name;

use super::{handle, monitor, serial};
use crate::app::{DisplayReport, Effect, Outcome, Report};
use crate::backend::{Check, Display};
use crate::catalog::{self, Grade, Match, Model};
use crate::refusal::Refusal;

/// What is printed where a list would be, when it is empty.
const NONE_LISTED: &str = "none";
/// The column titles of `monmux catalog list`.
const CATALOG_COLUMNS: [&str; 5] = ["VENDOR", "MODEL", "WRITE", "MECHANISM", "INPUTS"];
/// What separates two columns of a table.
const COLUMN_GAP: &str = "  ";

/// Lines of text, each ending in a newline.
#[derive(Default)]
struct Page(String);

impl Page {
    /// Adds one line.
    fn line(&mut self, text: impl AsRef<str>) {
        self.0.push_str(text.as_ref());
        self.0.push('\n');
    }

    /// The text.
    fn finish(self) -> String {
        self.0
    }
}

/// What `monmux info` prints: the backend, every display, the checks.
pub(in crate::cli) fn report(report: &Report, show_serial: bool) -> String {
    let mut page = Page::default();
    page.line(format!("Backend: {}", report.backend));
    for display in &report.displays {
        page.line("");
        display_block(&mut page, display, show_serial);
    }
    page.line("");
    checks(&mut page, &report.checks);
    page.finish()
}

/// What `monmux doctor` prints: the backend and the checks.
pub(in crate::cli) fn doctor(report: &Report) -> String {
    let mut page = Page::default();
    page.line(format!("Backend: {}", report.backend));
    page.line("");
    checks(&mut page, &report.checks);
    page.finish()
}

/// One display, whether or not monmux would write to it.
fn display_block(page: &mut Page, reported: &DisplayReport, show_serial: bool) {
    let display = &reported.display;
    page.line(format!("Display {}", display.label));
    page.line(format!("  Handle:  {}", handle(display, show_serial)));
    page.line(format!("  Monitor: {}", monitor(&display.identity)));
    page.line(format!(
        "  Serial:  {}",
        serial(&display.identity, show_serial).unwrap_or(NONE_LISTED.to_owned())
    ));
    page.line(format!(
        "  Status:  {} ({})",
        display.status,
        if display.writable {
            "writable"
        } else {
            "not writable"
        }
    ));
    page.line(format!("  Model:   {}", matched(reported.matched)));
    page.line(format!("  Inputs:  {}", inputs(&reported.enabled_inputs)));
    if let Some(reason) = reported.refusal {
        page.line(format!("  Refused: {reason}"));
    }
}

/// The catalog entry a display matched, or why there is none.
fn matched(matched: Match<'_>) -> String {
    match matched {
        Match::Exact(model) => model.full_name(),
        Match::None | Match::Ambiguous => format!("not in the catalog ({matched})"),
    }
}

/// Input names as a comma-separated list, or `none`.
fn inputs(names: &[Name]) -> String {
    if names.is_empty() {
        return NONE_LISTED.to_owned();
    }
    names
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The backend's diagnostics.
fn checks(page: &mut Page, checks: &[Check]) {
    page.line("Checks:");
    if checks.is_empty() {
        page.line("  (none reported)");
        return;
    }
    for check in checks {
        let verdict = if check.ok { "ok" } else { "FAIL" };
        page.line(format!("  {verdict:<4} {}: {}", check.name, check.detail));
    }
}

/// What a switch did, or would have done.
///
/// The sent sentence says the command was sent and, in the same breath, that the switch was not
/// confirmed: monmux never reads back what a monitor is doing, and the wording must not let a
/// reader believe otherwise.
pub(in crate::cli) fn outcome(outcome: &Outcome<'_>, show_serial: bool) -> String {
    let mut page = Page::default();
    let value = outcome.operation.value();
    let caveat = outcome.model.input_caveat(outcome.input);
    match outcome.effect {
        Effect::Sent => {
            page.line(format!(
                "Input-switch command sent ({}, 0x{value:02X}) to {} via {}{}. Switch not \
                 independently confirmed.",
                outcome.input.label(),
                outcome.model.full_name(),
                outcome.backend,
                bypassed(outcome.assumed),
            ));
            // After the sent line: the caveat is what to check if the monitor did not follow,
            // which is only a question once the command was sent.
            if let Some(caveat) = caveat {
                page.line(format!("Caveat: {caveat}"));
            }
        }
        Effect::DryRun => {
            page.line("Dry run: nothing was sent.");
            page.line(format!(
                "  Display: {} ({}){}",
                outcome.display.label,
                outcome.model.full_name(),
                bypassed(outcome.assumed)
            ));
            page.line(format!(
                "  Input:   {} (0x{value:02X})",
                outcome.input.label()
            ));
            page.line(format!(
                "  Command: {}",
                outcome.command.render(show_serial)
            ));
            if let Some(caveat) = caveat {
                page.line(format!("  Caveat:  {caveat}"));
            }
            page.line("No DDC write was performed.");
        }
    }
    page.finish()
}

/// What an outcome line adds when the display was never identified, so the scrollback shows this
/// was not an ordinary switch.
const fn bypassed(assumed: bool) -> &'static str {
    if assumed {
        " (identification bypassed)"
    } else {
        ""
    }
}

/// The banner of a switch that bypasses identification. It goes to stderr once the display has
/// been selected and before anything is planned or written, a dry run included, so the user is
/// told which monitor is about to receive an unverified value. There is no prompt: the flag's name
/// and this banner are the guard, and a prompt would break the scripting the flag is for.
pub(in crate::cli) fn unsafe_warning(display: &Display, assumed: &Model, input: Name) -> String {
    let mut page = Page::default();
    let grade = assumed.input_grade(input);
    page.line("WARNING: identification bypassed by --unsafe-model.");
    page.line(format!(
        "  Display: {} ({})",
        display.label,
        monitor(&display.identity)
    ));
    page.line(format!(
        "  Assumed: {} (write-enabled: {}, evidence: {})",
        assumed.full_name(),
        yes_no(assumed.write_enabled()),
        grade.map_or(NONE_LISTED, Grade::as_str)
    ));
    page.line(format!("  Input:   {}", assumed_input(assumed, input)));
    for line in assumed_identification(display, assumed) {
        page.line(line);
    }
    // The evidence sentence follows the grade, so it never contradicts the line above and teaches
    // the reader to skip the banner.
    if grade == Some(Grade::Verified) {
        page.line("The value was verified on the assumed model.");
    } else {
        page.line("The value was never verified on the assumed model by this project.");
    }
    page.line("A wrong value can leave the monitor on an input with no signal; recover with");
    page.line("the monitor's own OSD or by unplugging the other inputs.");
    page.finish()
}

/// The input with the value and mechanism the assumed model records for it. An input it does not
/// record has no value to print, and the switch is refused with input-not-enabled a moment later.
fn assumed_input(assumed: &Model, input: Name) -> String {
    match (assumed.input_value(input), assumed.input_mechanism(input)) {
        (Some(value), Some(mechanism)) => {
            format!("{} (0x{value:02X}, {mechanism})", input.label())
        }
        (None, _) | (_, None) => format!("{} (not recorded for this model)", input.label()),
    }
}

/// What the catalog makes of the display the override is about to write to. The override decides
/// nothing from it, but the user is owed what it says: a display that matches another entry is the
/// clearest sign the wrong name was typed.
fn assumed_identification(display: &Display, assumed: &Model) -> Vec<String> {
    match catalog::match_identity(&display.identity) {
        Match::Exact(model) if model.full_name() == assumed.full_name() => {
            match model.identity_refusal(&display.identity) {
                Some(reason) => vec![
                    "The display above is identified as the assumed model, in a state monmux"
                        .to_owned(),
                    format!("refuses to switch without the override: {reason}"),
                ],
                None => vec![
                    "The display above is identified as the assumed model: monmux would switch"
                        .to_owned(),
                    "it without --unsafe-model too.".to_owned(),
                ],
            }
        }
        Match::Exact(model) => vec![
            format!(
                "The display above is identified as {}, not as the assumed",
                model.full_name()
            ),
            "model. Check that the name you gave is the monitor you meant.".to_owned(),
        ],
        Match::Ambiguous => vec![
            "The display above matches more than one catalog entry, so it was not identified."
                .to_owned(),
        ],
        Match::None => vec!["The display above was not identified.".to_owned()],
    }
}

/// A refusal of a read-only command, in one line. What is wrong has already been printed in full
/// by the report above it; this says which check stopped the command, and claims nothing about a
/// write.
pub(in crate::cli) fn not_ready(refusal: &Refusal) -> String {
    match &refusal.detail {
        Some(detail) => format!(
            "Not ready: {}: {}",
            refusal.reason,
            crate::backend::first_line(detail)
        ),
        None => format!("Not ready: {}", refusal.reason),
    }
}

/// `monmux catalog list`: the table, and the summary underneath it.
pub(in crate::cli) fn catalog_list(found: &[&Model], verbose: bool) -> String {
    let mut page = Page::default();
    if found.is_empty() {
        page.line("No catalog entry matches that filter.");
        return page.finish();
    }
    let mut rows = vec![CATALOG_COLUMNS.map(str::to_owned).to_vec()];
    for model in found {
        rows.push(vec![
            model.vendor().to_owned(),
            model.name().to_owned(),
            yes_no(model.write_enabled()).to_owned(),
            mechanisms(model)
                .iter()
                .map(|mechanism| mechanism.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            model_inputs(model, verbose),
        ]);
    }
    let widths = column_widths(&rows);
    for row in &rows {
        page.line(render_row(row, &widths));
    }
    let write_enabled = found.iter().filter(|model| model.write_enabled()).count();
    page.line("");
    page.line(format!(
        "{}, {write_enabled} write-enabled.",
        plural(found.len(), "model")
    ));
    page.finish()
}

/// `monmux catalog show`: one entry in full.
pub(in crate::cli) fn catalog_model(model: &Model) -> String {
    let mut page = Page::default();
    page.line(model.full_name());
    page.line(format!(
        "  Write-enabled: {}",
        yes_no(model.write_enabled())
    ));
    page.line(format!("  Identities:    {}", identities(model)));
    let refused: Vec<String> = model
        .refused_identities()
        .iter()
        .map(|refused| format!("{}: {}", refused.identity(), refused.reason()))
        .collect();
    titled_list(&mut page, "Refused identities", &refused);
    model_input_rows(&mut page, model);
    let caveats: Vec<String> = model
        .recorded_inputs()
        .filter_map(|input| {
            model
                .input_caveat(input)
                .map(|caveat| format!("{input}: {caveat}"))
        })
        .collect();
    titled_list(&mut page, "Caveats", &caveats);
    titled_list(&mut page, "Notes", model.notes());
    titled_list(&mut page, "Sources", model.sources());
    if !model.write_enabled() {
        page.line("");
        page.line("Not write-enabled: \"monmux switch\" refuses this model until every input");
        page.line("is verified on the unit and the entry is enabled. To send a recorded value");
        page.line(format!(
            "anyway, add --unsafe-model {}/{} (with --dry-run first).",
            model.vendor(),
            model.name()
        ));
        page.line("See docs/adding-a-monitor.md for what it takes to write-enable an entry.");
    }
    page.finish()
}

/// The recorded inputs, one per line, with the evidence behind each.
fn model_input_rows(page: &mut Page, model: &Model) {
    let rows: Vec<Vec<String>> = model
        .recorded_inputs()
        .map(|input| {
            vec![
                input.to_string(),
                model
                    .input_mechanism(input)
                    .map(|mechanism| mechanism.to_string())
                    .unwrap_or_default(),
                model
                    .input_value(input)
                    .map(|value| format!("0x{value:02X}"))
                    .unwrap_or_default(),
                model
                    .input_grade(input)
                    .map(|grade| grade.to_string())
                    .unwrap_or_default(),
                model.input_evidence(input).unwrap_or_default().to_owned(),
            ]
        })
        .collect();
    if rows.is_empty() {
        page.line(format!("  Inputs:        {NONE_LISTED}"));
        return;
    }
    page.line("  Inputs:");
    let widths = column_widths(&rows);
    for row in &rows {
        page.line(format!("    {}", render_row(row, &widths)));
    }
}

/// A titled list of prose lines, and nothing at all when there are none.
fn titled_list(page: &mut Page, title: &str, lines: &[impl AsRef<str>]) {
    if lines.is_empty() {
        return;
    }
    page.line(format!("  {title}:"));
    for line in lines {
        page.line(format!("    - {}", line.as_ref()));
    }
}

/// The EDID fingerprints an entry is recognised by.
fn identities(model: &Model) -> String {
    if model.identities().is_empty() {
        return "none (can never match a display)".to_owned();
    }
    model
        .identities()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The distinct mechanisms across an entry's recorded inputs, in listing order.
pub(in crate::cli) fn mechanisms(model: &Model) -> Vec<catalog::Mechanism> {
    let mut found = Vec::new();
    for mechanism in model
        .recorded_inputs()
        .filter_map(|input| model.input_mechanism(input))
    {
        if !found.contains(&mechanism) {
            found.push(mechanism);
        }
    }
    found
}

/// An entry's recorded inputs, not its enabled ones: a recorded input that is refused is still
/// worth seeing. With `verbose`, each carries its value and evidence grade.
fn model_inputs(model: &Model, verbose: bool) -> String {
    let names: Vec<String> = model
        .recorded_inputs()
        .map(|input| {
            if !verbose {
                return input.to_string();
            }
            let mut name = input.to_string();
            if let Some(value) = model.input_value(input) {
                let _ = write!(name, " 0x{value:02X}");
            }
            if let Some(grade) = model.input_grade(input) {
                let _ = write!(name, " {grade}");
            }
            name
        })
        .collect();
    if names.is_empty() {
        return NONE_LISTED.to_owned();
    }
    names.join(", ")
}

/// The width of every column but the last, which needs none.
fn column_widths(rows: &[Vec<String>]) -> Vec<usize> {
    let columns = rows.first().map_or(0, Vec::len);
    (0..columns)
        .map(|column| {
            rows.iter()
                .filter_map(|row| row.get(column))
                .map(|cell| cell.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect()
}

/// One row padded to the column widths. The last column is never padded, so no line ends in
/// spaces.
fn render_row(row: &[String], widths: &[usize]) -> String {
    let last = row.len().saturating_sub(1);
    let cells: Vec<String> = row
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            if index == last {
                cell.clone()
            } else {
                let width = widths.get(index).copied().unwrap_or(0);
                format!("{cell:<width$}")
            }
        })
        .collect();
    cells.join(COLUMN_GAP).trim_end().to_owned()
}

/// A flag the way the table prints it.
const fn yes_no(enabled: bool) -> &'static str {
    if enabled { "yes" } else { "no" }
}

/// A count with its noun: `1 model`, `71 models`.
fn plural(total: usize, noun: &str) -> String {
    if total == 1 {
        format!("1 {noun}")
    } else {
        format!("{total} {noun}s")
    }
}
