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

//! The development-time half of monmux's supported-monitor catalog: `models.yaml` in, the Rust
//! the binary compiles and the generated region of `docs/compatibility.md` out, and the catalog
//! section of the release notes from two versions of the file. Nothing here ships in the binary,
//! and nothing here touches a monitor: the finished monmux carries no catalog parser and reads no
//! catalog file at run time.
//!
//! The crate deliberately does not depend on monmux, which holds the file it writes: if it did, a
//! deleted or corrupt `models_gen.rs` would stop the generator compiling and there would be no
//! way back. The mechanisms and grades are therefore its own, and a test in monmux compares them
//! with the enums they mirror. Input names are not mirrored: their grammar lives in
//! `monmux-input`, which both sides use.
//!
//! The pipeline is parse, validate, render. [`parse`] reads the file as written, absent values
//! included, so a rule can name what is missing; [`validate`] applies every catalog rule at
//! once and turns the document into a catalog in which nothing is missing, so the renderers have
//! no failure left to report.

mod catalog;
pub mod cli;
mod error;
mod markdown;
mod quote;
pub mod relnotes;
mod render;
mod schema;

#[cfg(test)]
mod tests;

pub use catalog::{Grade, Mechanism, validate};
pub use error::{Error, Problem, Rule};
pub use markdown::{BEGIN_MARKER, END_MARKER, generate_document, render_document};
pub use render::render;
pub use schema::{Document, Evidence, Identity, Input, Model, RefusedIdentity, Written, parse};

/// Parses, validates and renders a catalog file into the Rust source of `src/catalog/models_gen.rs`
/// in one step: the entry point of `catalog-gen` and of the drift test. Validation happens
/// before rendering, so there is no order of calls that renders an entry the rules reject.
///
/// # Errors
///
/// [`Error::Malformed`] for a file that does not decode into the schema, [`Error::Invalid`] for
/// one that breaks a catalog rule.
pub fn generate(source: &str) -> Result<String, Error> {
    Ok(render(&validate(&parse(source)?)?))
}

/// The first line where two renderings of a file diverge, for a stale-file report: enough to see
/// what was edited by hand.
#[must_use]
pub fn first_difference(committed: &str, rendered: &str) -> String {
    let have: Vec<&str> = committed.split('\n').collect();
    let want: Vec<&str> = rendered.split('\n').collect();
    let line = |lines: &[&str], index: usize| -> String {
        lines
            .get(index)
            .map_or_else(|| "<end of file>".to_owned(), |line| (*line).to_owned())
    };
    (0..have.len().max(want.len()))
        .find(|&index| have.get(index) != want.get(index))
        .map_or_else(
            || "the files differ only in trailing bytes".to_owned(),
            |index| {
                format!(
                    "line {}:\n  committed: {}\n  rendered:  {}",
                    index + 1,
                    line(&have, index),
                    line(&want, index)
                )
            },
        )
}
