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

//! The generated region of `docs/compatibility.md`: the catalog table, then one notes section per
//! model. Everything outside the markers is prose a human writes, copied through byte for byte.
//!
//! Until the cutover the Go generator writes this region and `catalog-gen` never does; this
//! renderer is checked against the committed region by a parity test, byte for byte
//! (docs/internal/rust-port.md, "Catalog ownership during coexistence").

use crate::catalog::{Catalog, Entry, Fingerprint, validate};
use crate::error::Error;
use crate::quote::backquoted;
use crate::schema::{Document, parse};

/// The line that opens the generated region.
pub const BEGIN_MARKER: &str =
    "<!-- BEGIN GENERATED: edit internal/catalog/models.yaml, then run make go-generate -->";

/// The line that closes the generated region.
pub const END_MARKER: &str = "<!-- END GENERATED -->";

/// The table, as Markdown. The column meanings are explained in the hand-written part.
const TABLE_HEADER: &str =
    "| Model | Identities | Input | Value | Mechanism | Enabled | Grade | Evidence |";
const TABLE_SEPARATOR: &str = "| --- | --- | --- | --- | --- | --- | --- | --- |";

/// The schemes of a bare URL, which the document wraps in an autolink.
const URL_SCHEMES: [&str; 2] = ["https://", "http://"];

/// Parses a catalog file, renders the generated region and splices it into `existing`, returning
/// the whole new document. It returns an error and no output rather than a partial document: a
/// splice that cannot find its region must leave the file alone.
///
/// # Errors
///
/// What [`render_document`] reports, and [`Error::Markers`] for a document without exactly one
/// begin marker followed by exactly one end marker.
pub fn generate_document(source: &str, existing: &str) -> Result<String, Error> {
    let section = render_document(&parse(source)?)?;
    splice(existing, &section)
}

/// Renders the lines that go between the markers, exclusive of both: the catalog table, then one
/// notes-and-sources section per model. Validates first, like [`crate::render`].
///
/// # Errors
///
/// [`Error::Invalid`] for a document that breaks a catalog rule, and
/// [`Error::MarkerInContent`] for catalog text that holds a marker.
pub fn render_document(document: &Document) -> Result<Vec<String>, Error> {
    let catalog = validate(document)?;
    // A leading blank keeps a blank line between the begin marker and the first heading.
    let mut lines = vec![String::new()];
    table(&catalog, &mut lines);
    notes(&catalog, &mut lines);
    match lines
        .iter()
        .find(|line| line.contains(BEGIN_MARKER) || line.contains(END_MARKER))
    {
        Some(line) => Err(Error::MarkerInContent(line.clone())),
        None => Ok(lines),
    }
}

/// The catalog table: one row per model per recorded input, models in file order and inputs in
/// catalog order. Every cell comes from the fields the generated Rust comes from, so the table
/// cannot describe a value the binary does not carry.
fn table(catalog: &Catalog, lines: &mut Vec<String>) {
    lines.extend(
        ["## Catalog", "", TABLE_HEADER, TABLE_SEPARATOR]
            .into_iter()
            .map(str::to_owned),
    );
    for model in &catalog.models {
        let enabled = if model.write_enabled { "yes" } else { "no" };
        let identities = identity_list(model);
        for input in &model.inputs {
            lines.push(format!(
                "| {} | {identities} | {} | `0x{:02X}` | {} | {enabled} | {} | {} |",
                model.full_name(),
                backquoted(&input.name.to_string()),
                input.value,
                backquoted(input.mechanism.as_str()),
                input.grade.as_str(),
                autolink(&input.evidence),
            ));
        }
    }
    lines.push(String::new());
}

/// The Identities column: the allowed fingerprints, then the refused ones marked as such, or
/// `none` in a word for an entry that can never match.
fn identity_list(model: &Entry) -> String {
    if model.identities.is_empty() && model.refused.is_empty() {
        return "none".to_owned();
    }
    model
        .identities
        .iter()
        .map(Fingerprint::to_string)
        .chain(
            model
                .refused
                .iter()
                .map(|refused| format!("{} (refused)", refused.fingerprint)),
        )
        .collect::<Vec<_>>()
        .join(", ")
}

/// One section per model: its notes, its refused identities, its caveats and its sources.
fn notes(catalog: &Catalog, lines: &mut Vec<String>) {
    lines.extend(["## Notes on the entries".to_owned(), String::new()]);
    for model in &catalog.models {
        lines.extend([format!("### {}", model.full_name()), String::new()]);
        lines.extend(
            model
                .notes
                .iter()
                .map(|note| format!("- {}", autolink(note))),
        );
        if !model.refused.is_empty() {
            lines.extend(
                ["", "Refused identities:", ""]
                    .into_iter()
                    .map(str::to_owned),
            );
            lines.extend(model.refused.iter().map(|refused| {
                format!(
                    "- {}: {}",
                    backquoted(&refused.fingerprint.to_string()),
                    autolink(&refused.reason)
                )
            }));
        }
        let caveats: Vec<String> = model
            .inputs
            .iter()
            .filter_map(|input| {
                let caveat = input.caveat.as_ref()?;
                Some(format!(
                    "- {}: {}",
                    backquoted(&input.name.to_string()),
                    autolink(caveat)
                ))
            })
            .collect();
        if !caveats.is_empty() {
            lines.extend(["", "Caveats:", ""].into_iter().map(str::to_owned));
            lines.extend(caveats);
        }
        lines.extend(["", "Sources:", ""].into_iter().map(str::to_owned));
        lines.extend(
            model
                .sources
                .iter()
                .map(|source| format!("- {}", autolink(source))),
        );
        // Separates this section from the next one, and the last one from the end marker.
        lines.push(String::new());
    }
}

/// Wraps every bare URL in autolink brackets, as markdownlint's MD034 fix does, so the generated
/// document is a fixed point of the hooks that run after the generator. It works on tokens split
/// on single spaces, so a bracketed URL or a link target is left alone and any other whitespace
/// stays as written.
fn autolink(line: &str) -> String {
    line.split(' ')
        .map(|token| {
            if URL_SCHEMES.iter().any(|scheme| token.starts_with(scheme)) {
                format!("<{token}>")
            } else {
                token.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Replaces the lines between the markers with `section`, keeping both markers and every byte
/// outside them.
fn splice(existing: &str, section: &[String]) -> Result<String, Error> {
    let lines: Vec<&str> = existing.split('\n').collect();
    let begin = locate(&lines, BEGIN_MARKER)?;
    let end = locate(&lines, END_MARKER)?;
    if end < begin {
        return Err(Error::Markers(
            "the end marker comes before the begin marker".to_owned(),
        ));
    }
    let spliced: Vec<&str> = lines[..=begin]
        .iter()
        .copied()
        .chain(section.iter().map(String::as_str))
        .chain(lines[end..].iter().copied())
        .collect();
    Ok(spliced.join("\n"))
}

/// The one line that is `marker`: neither none nor two is a document this will write to.
fn locate(lines: &[&str], marker: &str) -> Result<usize, Error> {
    let mut found = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.trim() == marker)
        .map(|(index, _)| index);
    match (found.next(), found.next()) {
        (Some(index), None) => Ok(index),
        (None, _) => Err(Error::Markers(format!("{marker:?} is missing"))),
        (Some(_), Some(_)) => Err(Error::Markers(format!("{marker:?} appears more than once"))),
    }
}
