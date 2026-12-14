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

//! The Rust source of `src/catalog/models_gen.rs`: one static table of the catalog's entries, in
//! file order, built from monmux's catalog types. It is a child module of `catalog`, so it may
//! construct the types whose fields nothing else can reach.
//!
//! The table carries `#[rustfmt::skip]`: its layout is this renderer's, one field per line and
//! one fingerprint per line, so it depends on the catalog alone and not on rustfmt's width
//! heuristics. Everything outside the table is already rustfmt-clean.

use monmux_input::{Kind, Name};

use crate::catalog::{Catalog, Entry, Fingerprint, Recorded};

/// The block every Rust file in this repository starts with.
const LICENSE_HEADER: &str = "/*
 * Copyright 2026 Roberto Leinardi.
 *
 * Licensed under the Apache License, Version 2.0 (the \"License\");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     https://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an \"AS IS\" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */";

/// The lines that say the file is not written by hand, and what regenerates it. Until the Rust
/// cutover the Go generator owns `models_gen.go` and the generated region of
/// `docs/compatibility.md`, so a YAML edit needs both generators.
pub(crate) const GENERATED_MARKER: &str =
    "//! Generated - do not edit; edit internal/catalog/models.yaml, then run both
//! `make go-generate` (`models_gen.go`, `docs/compatibility.md`) and `make catalog-generate`
//! (this file), and commit everything they change.";

/// Renders a validated catalog into the Rust source of the table. The output depends only on the
/// catalog, so regenerating an unchanged file produces an unchanged file.
#[must_use]
pub fn render(catalog: &Catalog) -> String {
    let refused = catalog.models.iter().any(|model| !model.refused.is_empty());
    let numbered = catalog
        .models
        .iter()
        .flat_map(|model| &model.inputs)
        .any(|input| input.name.port().is_some());
    let identified = catalog
        .models
        .iter()
        .any(|model| !model.identities.is_empty() || !model.refused.is_empty());
    let mut types = vec!["Grade"];
    if identified {
        types.push("Identity");
    }
    types.extend(["InputOp", "Mechanism", "Model"]);
    if refused {
        types.push("RefusedIdentity");
    }
    let mut lines = vec![
        LICENSE_HEADER.to_owned(),
        String::new(),
        GENERATED_MARKER.to_owned(),
        "//!".to_owned(),
        "//! The supported-monitor catalog, rendered by catalog-gen: the one place the bytes monmux"
            .to_owned(),
        "//! sends are decided. A test fails the build if this file and models.yaml disagree."
            .to_owned(),
        String::new(),
    ];
    if numbered {
        lines.extend(["use std::num::NonZeroU32;".to_owned(), String::new()]);
    }
    lines.extend([
        "use monmux_input::{Kind, Name};".to_owned(),
        String::new(),
        format!("use super::{{{}}};", types.join(", ")),
        String::new(),
        "/// Every catalog entry, in catalog order: the write-enabled models first, then by vendor and"
            .to_owned(),
        "/// by model name.".to_owned(),
        "#[rustfmt::skip]".to_owned(),
        "pub(super) static MODELS: &[Model] = &[".to_owned(),
    ]);
    for model in &catalog.models {
        model_lines(model, &mut lines);
    }
    lines.extend(["];".to_owned(), String::new()]);
    lines.join("\n")
}

/// One entry of the table.
fn model_lines(model: &Entry, lines: &mut Vec<String>) {
    lines.push("    Model {".to_owned());
    lines.push(format!("        name: {:?},", model.name));
    lines.push(format!("        vendor: {:?},", model.vendor));
    list(
        lines,
        "identities",
        model
            .identities
            .iter()
            .map(|identity| format!("{},", identity_literal(identity))),
    );
    list(
        lines,
        "refused_identities",
        model.refused.iter().flat_map(|refused| {
            [
                "RefusedIdentity {".to_owned(),
                format!("    identity: {},", identity_literal(&refused.fingerprint)),
                format!("    reason: {:?},", refused.reason),
                "},".to_owned(),
            ]
        }),
    );
    lines.push(format!("        write_enabled: {},", model.write_enabled));
    list(lines, "inputs", model.inputs.iter().flat_map(input_lines));
    list(
        lines,
        "notes",
        model.notes.iter().map(|note| format!("{note:?},")),
    );
    list(
        lines,
        "sources",
        model.sources.iter().map(|source| format!("{source:?},")),
    );
    lines.push("    },".to_owned());
}

/// A slice field of a model: `&[]` when empty, else one item line per line, indented under it.
fn list(lines: &mut Vec<String>, field: &str, items: impl Iterator<Item = String>) {
    let items: Vec<String> = items.collect();
    if items.is_empty() {
        lines.push(format!("        {field}: &[],"));
        return;
    }
    lines.push(format!("        {field}: &["));
    lines.extend(items.into_iter().map(|item| format!("            {item}")));
    lines.push("        ],".to_owned());
}

/// One fingerprint, on one line. An unpinned name is `None`: "this identity matches on the code
/// alone" is what the Rust says.
fn identity_literal(identity: &Fingerprint) -> String {
    let model_name = identity
        .model_name
        .as_ref()
        .map_or_else(|| "None".to_owned(), |name| format!("Some({name:?})"));
    format!(
        "Identity {{ manufacturer: {:?}, product_code: 0x{:04X}, model_name: {model_name} }}",
        identity.manufacturer, identity.product_code
    )
}

/// One input. One with no caveat is `None`: "nothing to warn about" is what the Rust says, not an
/// empty string.
fn input_lines(input: &Recorded) -> [String; 8] {
    let caveat = input
        .caveat
        .as_ref()
        .map_or_else(|| "None".to_owned(), |caveat| format!("Some({caveat:?})"));
    [
        "InputOp {".to_owned(),
        format!("    input: {},", name_literal(input.name)),
        format!("    mechanism: Mechanism::{},", input.mechanism.variant()),
        format!("    value: 0x{:02X},", input.value),
        format!("    grade: Grade::{},", input.grade.variant()),
        format!("    evidence: {:?},", input.evidence),
        format!("    caveat: {caveat},"),
        "},".to_owned(),
    ]
}

/// An input name as a constant expression.
fn name_literal(name: Name) -> String {
    let kind = match name.kind() {
        Kind::Dp => "Dp",
        Kind::Hdmi => "Hdmi",
        Kind::UsbC => "UsbC",
        Kind::Dvi => "Dvi",
        Kind::Vga => "Vga",
        Kind::Thunderbolt => "Thunderbolt",
    };
    match name.port() {
        None => format!("Name::new(Kind::{kind}, None)"),
        Some(port) => format!("Name::new(Kind::{kind}, NonZeroU32::new({port}))"),
    }
}
