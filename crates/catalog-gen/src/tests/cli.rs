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

//! `catalog-gen`'s arguments, its write and its check.

use std::path::Path;

use super::valid;
use crate::cli::{Failure, catalog_gen};

/// Runs `catalog-gen` with `args` after the program name.
fn run(args: &[&Path]) -> Result<String, Failure> {
    let mut stdout = Vec::new();
    let args = std::iter::once(Path::new("catalog-gen"))
        .chain(args.iter().copied())
        .map(Path::as_os_str);
    catalog_gen(args, &mut stdout).map(|()| String::from_utf8(stdout).expect("UTF-8"))
}

#[test]
fn the_catalog_is_written_and_then_checked() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let input = directory.path().join("models.yaml");
    let output = directory.path().join("models_gen.rs");
    std::fs::write(&input, valid()).expect("the catalog");
    let (input_flag, output_flag, check) = (
        Path::new("--input"),
        Path::new("--output"),
        Path::new("--check"),
    );
    run(&[input_flag, &input, output_flag, &output]).expect("written");
    let written = std::fs::read_to_string(&output).expect("the rendered file");
    assert_eq!(written, crate::generate(&valid()).expect("renders"));
    run(&[input_flag, &input, output_flag, &output, check]).expect("fresh");
    std::fs::write(&output, written.replace("0xD0", "0xD1")).expect("a hand edit");
    let failure = run(&[input_flag, &input, output_flag, &output, check]).expect_err("stale");
    assert!(matches!(failure, Failure::Stale { .. }), "{failure}");
    assert!(failure.to_string().contains("value: 0xD1,"), "{failure}");
}

/// With `--doc`, the document's generated region is rewritten from the same catalog, and a hand
/// edit inside it makes `--check` fail on the document.
#[test]
fn the_document_region_is_written_and_then_checked() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let input = directory.path().join("models.yaml");
    let output = directory.path().join("models_gen.rs");
    let doc = directory.path().join("compatibility.md");
    std::fs::write(&input, valid()).expect("the catalog");
    let prose = format!(
        "# Prose\n\n{}\nstale\n{}\n\nMore prose.\n",
        crate::BEGIN_MARKER,
        crate::END_MARKER
    );
    std::fs::write(&doc, &prose).expect("the document");
    let (input_flag, output_flag, doc_flag, check) = (
        Path::new("--input"),
        Path::new("--output"),
        Path::new("--doc"),
        Path::new("--check"),
    );
    let stale = run(&[
        input_flag,
        &input,
        output_flag,
        &output,
        doc_flag,
        &doc,
        check,
    ]);
    assert!(
        matches!(stale, Err(Failure::Read { .. })),
        "no output yet: {stale:?}"
    );
    run(&[input_flag, &input, output_flag, &output, doc_flag, &doc]).expect("written");
    let written = std::fs::read_to_string(&doc).expect("the rendered document");
    assert_eq!(
        written,
        crate::generate_document(&valid(), &prose).expect("renders")
    );
    assert!(
        written.starts_with("# Prose\n") && written.ends_with("More prose.\n"),
        "{written}"
    );
    run(&[
        input_flag,
        &input,
        output_flag,
        &output,
        doc_flag,
        &doc,
        check,
    ])
    .expect("fresh");
    std::fs::write(&doc, written.replace("| yes |", "| no |")).expect("a hand edit");
    let failure = run(&[
        input_flag,
        &input,
        output_flag,
        &output,
        doc_flag,
        &doc,
        check,
    ])
    .expect_err("stale");
    assert!(
        matches!(&failure, Failure::Stale { path, .. } if path == &doc),
        "{failure}"
    );
}

/// A document without the markers is a render failure, and neither file is written.
#[test]
fn a_document_without_markers_writes_nothing() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let input = directory.path().join("models.yaml");
    let output = directory.path().join("models_gen.rs");
    let doc = directory.path().join("compatibility.md");
    std::fs::write(&input, valid()).expect("the catalog");
    std::fs::write(&doc, "# No markers\n").expect("the document");
    let failure = run(&[
        Path::new("--input"),
        &input,
        Path::new("--output"),
        &output,
        Path::new("--doc"),
        &doc,
    ])
    .expect_err("no region");
    assert!(matches!(failure, Failure::Render { .. }), "{failure}");
    assert!(!output.exists());
    assert_eq!(
        std::fs::read_to_string(&doc).expect("kept"),
        "# No markers\n"
    );
}

/// The names in `directory`, sorted.
fn listing(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .expect("the directory")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// Each run writes a temporary file of its own: a file at the old shared name (`<output>.tmp`),
/// as another run would have left it mid-write, is neither used nor removed, and the run leaves no
/// temporary file behind.
#[test]
fn the_write_goes_through_a_temporary_file_of_its_own() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let input = directory.path().join("models.yaml");
    let output = directory.path().join("models_gen.rs");
    let shared = directory.path().join("models_gen.rs.tmp");
    std::fs::write(&input, valid()).expect("the catalog");
    std::fs::write(&shared, "another run's half").expect("the other run's file");
    run(&[Path::new("--input"), &input, Path::new("--output"), &output]).expect("written");
    assert_eq!(
        std::fs::read_to_string(&output).expect("the rendered file"),
        crate::generate(&valid()).expect("renders")
    );
    assert_eq!(
        std::fs::read_to_string(&shared).expect("untouched"),
        "another run's half"
    );
    assert_eq!(
        listing(directory.path()),
        ["models.yaml", "models_gen.rs", "models_gen.rs.tmp"]
    );
}

/// A rename that fails (the output is a directory) is a write failure, and the run's temporary
/// file is removed.
#[test]
fn a_failed_write_removes_its_temporary_file() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let input = directory.path().join("models.yaml");
    let output = directory.path().join("models_gen.rs");
    std::fs::write(&input, valid()).expect("the catalog");
    std::fs::create_dir(&output).expect("a directory where the output goes");
    let failure = run(&[Path::new("--input"), &input, Path::new("--output"), &output])
        .expect_err("a directory cannot be renamed over");
    assert!(matches!(failure, Failure::Write { .. }), "{failure}");
    assert_eq!(listing(directory.path()), ["models.yaml", "models_gen.rs"]);
}

#[test]
fn a_broken_catalog_writes_nothing() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let input = directory.path().join("models.yaml");
    let output = directory.path().join("models_gen.rs");
    std::fs::write(&input, "models: []\n").expect("the catalog");
    let failure = run(&[Path::new("--input"), &input, Path::new("--output"), &output])
        .expect_err("an empty catalog");
    assert!(matches!(failure, Failure::Render { .. }), "{failure}");
    assert!(!output.exists());
}

#[test]
fn help_is_written_to_stdout_and_an_unknown_flag_is_a_usage_error() {
    let help = run(&[Path::new("--help")]).expect("help");
    assert!(help.contains("--check"), "{help}");
    let failure = run(&[Path::new("--frobnicate")]).expect_err("an unknown flag");
    assert!(matches!(failure, Failure::Usage(_)), "{failure}");
}
