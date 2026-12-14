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

//! No gate passes on nothing: the Makefile and its fragments, the pre-commit configuration and every
//! YAML file under `.github` carry none of the flags that turn a gate with nothing to check, or a
//! failing one, into a pass, the Rust ones included (a test run that only compiles, allowed lints,
//! tests skipped by name, a member excluded, a clippy run without `-D warnings`). A reviewed
//! exception is one exact fragment in one file.

use repo_meta::vacuous::{AllowedFragment, VacuousFlags};
use repo_meta::{report, strings};

const ALLOWED: &[AllowedFragment<'static>] = &[AllowedFragment {
    file: ".github/workflows/release.yaml",
    fragment: "| { grep -E \"$RELEASE_TAG_REGEX\" || true; } \\",
    reason: "grep exits 1 when no tag matches; a remote with no release tag yet is a valid answer, \
             checked right after",
}];

/// The gate files and their contents.
fn gate_files() -> Vec<(String, String)> {
    let repo = meta::repo();
    let mut paths = vec!["Makefile".to_owned(), ".pre-commit-config.yaml".to_owned()];
    paths.extend(repo.files_under(".mk", &[".mk"]));
    paths.extend(repo.files_under(".github", &[".yml", ".yaml"]));
    repo.read_all(&paths)
}

#[test]
fn no_gate_carries_a_vacuous_flag() {
    let problems = VacuousFlags::core()
        .with_rust()
        .problems(&gate_files(), ALLOWED);
    assert!(problems.is_empty(), "{}", report(&problems));
}

#[test]
fn each_vacuous_flag_is_caught() {
    let flags = VacuousFlags::core().with_rust();
    for sample in [
        "\tcargo test --workspace --no-run",
        "\tcargo clippy --workspace",
        "        run: make verify || true",
        "    continue-on-error: true",
        "\tcargo test --workspace --exclude meta",
    ] {
        let files = [("Makefile".to_owned(), sample.to_owned())];
        let found = strings(&flags.problems(&files, &[]));
        assert!(!found.is_empty(), "no vacuous flag found in {sample:?}");
    }
}
