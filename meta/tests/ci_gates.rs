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

//! The CI gates are required: every job of ci.yaml that is a gate rather than an annotation is
//! needed by `ci-result`, the one required check and the job the release's require-ci-green waits
//! for, and `pre-commit-all` skips only hooks that a needed job runs instead.

use repo_meta::ci::CiGates;
use repo_meta::yaml::{jobs, parse, pre_commit_hooks};
use repo_meta::{Problem, report, strings};

const CI_WORKFLOW: &str = ".github/workflows/ci.yaml";
const PRE_COMMIT: &str = ".pre-commit-config.yaml";

const GATES: CiGates<'static> = CiGates {
    result_job: "ci-result",
    pre_commit_job: "pre-commit-all",
    // The reviewdog jobs only comment on a pull request's diff; pre-commit-all runs their hooks.
    annotate_only: &[
        "actionlint",
        "pre-commit-hooks",
        "markdownlint",
        "shellcheck",
        "yamllint",
    ],
    skipped_hook_runners: &[
        ("go-test-repo-mod", "test"),
        ("audit-deps-go", "govulncheck"),
        ("cargo-fmt", "rust-linux"),
        ("cargo-clippy", "rust-linux"),
        ("cargo-doc", "rust-linux"),
        ("cargo-test", "rust-linux"),
        ("cargo-deny", "rust-linux"),
    ],
};

/// The gate problems of the given workflow and pre-commit configuration texts.
fn problems(workflow: &str, config: &str) -> Vec<Problem> {
    let document = match parse(CI_WORKFLOW, workflow) {
        Ok(document) => document,
        Err(problem) => return vec![problem],
    };
    let hooks =
        match parse(PRE_COMMIT, config).and_then(|value| pre_commit_hooks(PRE_COMMIT, &value)) {
            Ok(hooks) => hooks,
            Err(problem) => return vec![problem],
        };
    let jobs = jobs(&document);
    let mut problems = GATES.result_problems(&jobs);
    problems.extend(GATES.skip_problems(&jobs, &hooks));
    problems
}

#[test]
fn ci_result_needs_every_gate() {
    let repo = meta::repo();
    let problems = problems(&repo.read(CI_WORKFLOW), &repo.read(PRE_COMMIT));
    assert!(problems.is_empty(), "{}", report(&problems));
}

#[test]
fn ci_gate_rules_refuse_each_edit() {
    let repo = meta::repo();
    let (workflow, config) = (repo.read(CI_WORKFLOW), repo.read(PRE_COMMIT));
    for (name, workflow, want) in [
        (
            "rust-macos not needed",
            meta::edited(&workflow, "      - rust-macos\n", ""),
            "ci-result does not need the rust-macos job",
        ),
        (
            "rust-linux not needed",
            meta::edited(&workflow, "      - rust-linux\n", ""),
            "does not need",
        ),
    ] {
        let found = strings(&problems(&workflow, &config));
        assert!(
            found.iter().any(|problem| problem.contains(want)),
            "{name}: want a problem containing {want:?}, got {found:?}"
        );
    }
}
