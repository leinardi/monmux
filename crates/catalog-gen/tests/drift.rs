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

//! The committed outputs of the catalog agree with `catalog/models.yaml`. If they
//! disagree, the bytes a reviewer read in the pull request are not the bytes the binary would
//! send, or the document is a lie about what the program does to somebody's hardware. Both tests
//! read files only.

use std::path::{Path, PathBuf};

use catalog_gen::{first_difference, generate, generate_document};

/// The catalog file both renderings come from.
const MODELS_YAML: &str = "catalog/models.yaml";

/// The file read relative to the repository root.
fn read(relative: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
}

/// Go: `TestGeneratedCatalogMatchesTheYAML`
#[test]
fn the_generated_catalog_matches_the_yaml() {
    let committed = read("src/catalog/models_gen.rs");
    let rendered = generate(&read(MODELS_YAML)).expect("models.yaml renders");
    assert!(
        committed == rendered,
        "src/catalog/models_gen.rs is stale: run `make catalog-generate` and commit the result.\n{}",
        first_difference(&committed, &rendered)
    );
}

/// `make catalog-generate` writes the generated region of the compatibility document; the
/// committed document must be what it writes, byte for byte, prose outside the markers included.
///
/// Go: `TestCompatibilityDocumentMatchesTheGenerator`
#[test]
fn the_compatibility_document_matches_the_renderer() {
    let committed = read("docs/compatibility.md");
    let rendered =
        generate_document(&read(MODELS_YAML), &committed).expect("docs/compatibility.md renders");
    assert!(
        committed == rendered,
        "docs/compatibility.md is stale: run `make catalog-generate` and commit the result.\n{}",
        first_difference(&committed, &rendered)
    );
}
