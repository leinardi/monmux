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

//! docs/compatibility.md read back and compared with the compiled catalog. A user deciding whether
//! to run monmux on their monitor reads the document; the binary reads the catalog. If they
//! disagree, the document is a lie about what the program will do to somebody's hardware.

use std::collections::HashMap;

use super::super::{Model, models};

const DOCUMENT: &str = "docs/compatibility.md";

/// The columns of a catalog row: model, identities, input, value, mechanism, enabled, grade,
/// evidence.
const COLUMNS: usize = 8;

fn contents() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(DOCUMENT);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("reading {DOCUMENT}: {error}"))
}

/// The text with every autolinked URL (`<https://...>`) unwrapped: the brackets are presentation,
/// and the catalog's strings carry none.
fn unlinked(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let candidate = &rest[at + 1..];
        // As Go's `<(https?://[^>]+)>`: at least one character after the scheme, so a literal
        // `<https://>` in prose is text, not a link.
        let scheme = ["https://", "http://"]
            .into_iter()
            .find(|scheme| candidate.starts_with(scheme))
            .map(str::len);
        match (candidate.find('>'), scheme) {
            (Some(end), Some(scheme)) if end > scheme => {
                out.push_str(&candidate[..end]);
                rest = &candidate[end + 1..];
            }
            (Some(_) | None, _) => {
                out.push('<');
                rest = candidate;
            }
        }
    }
    out.push_str(rest);
    out
}

/// What the catalog says one row must hold.
fn describe(model: &Model, input: monmux_input::Name) -> [String; COLUMNS] {
    let identities = if model.identities().is_empty() && model.refused_identities().is_empty() {
        "none".to_owned()
    } else {
        model
            .identities()
            .iter()
            .map(ToString::to_string)
            .chain(
                model
                    .refused_identities()
                    .iter()
                    .map(|refused| format!("{} (refused)", refused.identity())),
            )
            .collect::<Vec<_>>()
            .join(", ")
    };
    [
        model.full_name(),
        identities,
        format!("`{input}`"),
        format!("`0x{:02X}`", model.input_value(input).expect("a value")),
        format!("`{}`", model.input_mechanism(input).expect("a mechanism")),
        if model.write_enabled() { "yes" } else { "no" }.to_owned(),
        model.input_grade(input).expect("a grade").to_string(),
        model.input_evidence(input).expect("evidence").to_owned(),
    ]
}

/// The catalog table, by `model/input`.
fn table() -> HashMap<String, [String; COLUMNS]> {
    let mut rows = HashMap::new();
    for line in contents().lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        let cells: Vec<String> = trimmed
            .trim_matches('|')
            .split('|')
            .map(|cell| unlinked(cell.trim()))
            .collect();
        let Ok(cells) = <[String; COLUMNS]>::try_from(cells) else {
            continue;
        };
        if cells[0] == "Model" || cells[0].starts_with("---") {
            continue;
        }
        let key = format!("{}/{}", cells[0], cells[2]);
        assert!(
            rows.insert(key.clone(), cells).is_none(),
            "{DOCUMENT} lists {key} twice"
        );
    }
    assert!(!rows.is_empty(), "{DOCUMENT} has no catalog table");
    rows
}

/// Go: `TestCompatibilityDocumentMatchesTheCatalog`
#[test]
fn the_compatibility_document_matches_the_catalog() {
    let mut documented = table();
    for model in models() {
        for input in model.recorded_inputs() {
            let expected = describe(model, input);
            let key = format!("{}/{}", expected[0], expected[2]);
            let actual = documented
                .remove(&key)
                .unwrap_or_else(|| panic!("{DOCUMENT} does not document {key}"));
            assert_eq!(actual, expected, "{DOCUMENT} documents {key} differently");
        }
    }
    assert!(
        documented.is_empty(),
        "{DOCUMENT} documents rows the catalog does not record: {:?}",
        documented.keys()
    );
}

/// What the document says about one model outside the table.
#[derive(Debug, Default, PartialEq, Eq)]
struct Section {
    notes: Vec<String>,
    refused: Vec<String>,
    caveats: Vec<String>,
    sources: Vec<String>,
}

/// The parts of a section, in the order the document writes them.
#[derive(Clone, Copy)]
enum Part {
    Notes,
    Refused,
    Caveats,
    Sources,
}

/// The per-model prose: a section runs from its `### ` heading to the next heading; the bullets
/// before the first of "Refused identities:", "Caveats:" or "Sources:" are its notes. A bullet may
/// be wrapped over several lines, joined by a single space.
fn sections() -> HashMap<String, Section> {
    let mut sections = HashMap::new();
    let mut current: Option<(String, Section)> = None;
    let mut part = Part::Notes;
    let mut bullet: Vec<String> = Vec::new();
    let mut in_notes = false;
    let flush = |bullet: &mut Vec<String>, part: Part, current: &mut Option<(String, Section)>| {
        if bullet.is_empty() {
            return;
        }
        let text = unlinked(&bullet.join(" "));
        bullet.clear();
        let Some((_, section)) = current else {
            return;
        };
        match part {
            Part::Notes => section.notes.push(text),
            Part::Refused => section.refused.push(text),
            Part::Caveats => section.caveats.push(text),
            Part::Sources => section.sources.push(text),
        }
    };
    let mut end = |current: &mut Option<(String, Section)>| {
        if let Some((name, section)) = current.take() {
            assert!(
                sections.insert(name.clone(), section).is_none(),
                "{DOCUMENT} has two `### {name}` sections"
            );
        }
    };
    for line in contents().lines() {
        let trimmed = line.trim();
        if trimmed == "## Notes on the entries" {
            in_notes = true;
            continue;
        }
        if !in_notes {
            continue;
        }
        if let Some(name) = trimmed.strip_prefix("### ") {
            flush(&mut bullet, part, &mut current);
            end(&mut current);
            current = Some((name.to_owned(), Section::default()));
            part = Part::Notes;
        } else if trimmed.starts_with("## ") {
            flush(&mut bullet, part, &mut current);
            end(&mut current);
            in_notes = false;
        } else if let Some(next) = match trimmed {
            "Refused identities:" => Some(Part::Refused),
            "Caveats:" => Some(Part::Caveats),
            "Sources:" => Some(Part::Sources),
            _ => None,
        } {
            flush(&mut bullet, part, &mut current);
            part = next;
        } else if let Some(text) = trimmed.strip_prefix("- ") {
            flush(&mut bullet, part, &mut current);
            bullet.push(text.to_owned());
        } else if trimmed.is_empty() {
            flush(&mut bullet, part, &mut current);
        } else if !bullet.is_empty() {
            bullet.push(trimmed.to_owned());
        }
    }
    flush(&mut bullet, part, &mut current);
    end(&mut current);
    assert!(!sections.is_empty(), "{DOCUMENT} has no per-model sections");
    sections
}

/// An autolink is unwrapped only with something after its scheme, as Go's pattern requires: a
/// literal scheme placeholder in a note stays as written.
#[test]
fn only_an_autolink_with_an_address_is_unwrapped() {
    for (text, want) in [
        (
            "see <https://example.com> here",
            "see https://example.com here",
        ),
        ("<http://a>", "http://a"),
        (
            "See `<https://>` in the manual.",
            "See `<https://>` in the manual.",
        ),
        ("<http://>", "<http://>"),
        ("<https://> and <https://x>", "<https://> and https://x"),
        ("a <b> c", "a <b> c"),
        ("<https://unclosed", "<https://unclosed"),
    ] {
        assert_eq!(unlinked(text), want, "{text}");
    }
}

/// The notes, refused identities, caveats and sources are catalog data like the values are, so the
/// document carries them verbatim.
///
/// Go: `TestCompatibilityDocumentCarriesEveryNoteAndSource`
#[test]
fn the_compatibility_document_carries_every_note_and_source() {
    let mut documented = sections();
    for model in models() {
        let name = model.full_name();
        let written = documented
            .remove(&name)
            .unwrap_or_else(|| panic!("{DOCUMENT} has no `### {name}` section"));
        let expected = Section {
            notes: model
                .notes()
                .iter()
                .map(|note| (*note).to_owned())
                .collect(),
            refused: model
                .refused_identities()
                .iter()
                .map(|refused| format!("`{}`: {}", refused.identity(), refused.reason()))
                .collect(),
            caveats: model
                .recorded_inputs()
                .filter_map(|input| Some(format!("`{input}`: {}", model.input_caveat(input)?)))
                .collect(),
            sources: model
                .sources()
                .iter()
                .map(|source| (*source).to_owned())
                .collect(),
        };
        assert_eq!(written, expected, "{DOCUMENT} describes {name} differently");
    }
    assert!(
        documented.is_empty(),
        "{DOCUMENT} has sections the catalog does not record: {:?}",
        documented.keys()
    );
}
