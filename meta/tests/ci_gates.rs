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

//! The CI gates hold together: `ci-result`, the one required check and the job the release's
//! require-ci-green waits for, needs every gating job and accepts only the skips the workflow asks
//! for, every hook `pre-commit-all` skips exists and is run by a job `ci-result` needs, the
//! advisories are read by the audit job alone, the caches have one writer each, and the rules that
//! skip the audit (`.github/ci-changes.rules`) know every file. The checks are `repo_meta::ci`'s,
//! which holds their negative controls; those here show that this repository's own files reach them.

use std::fs;

use repo_meta::ci::{
    AuditSplit, ChangeRules, CiGates, CiWiring, JobSkip, Output, cache_problems, python_problems,
};
use repo_meta::yaml::{self, Value};
use repo_meta::{Problem, report, strings};

const CI: &str = ".github/workflows/ci.yaml";
const WARM_UP: &str = ".github/workflows/pre-commit-warmup.yaml";
const RULES: &str = ".github/ci-changes.rules";
const HOOKS: &str = ".pre-commit-config.yaml";

/// The reviewdog jobs only comment on a pull request's diff; pre-commit-all runs their hooks.
const ANNOTATE_ONLY: &[&str] = &[
    "actionlint",
    "pre-commit-hooks",
    "markdownlint",
    "shellcheck",
    "yamllint",
];

const GATES: CiGates<'static> = CiGates {
    result_job: "ci-result",
    pre_commit_job: "pre-commit-all",
    annotate_only: ANNOTATE_ONLY,
    skipped_hook_runners: &[
        ("cargo-fmt", "rust-linux"),
        ("cargo-clippy", "rust-linux"),
        ("cargo-doc", "rust-linux"),
        ("cargo-test", "rust-linux"),
        ("cargo-deny", "rust-linux"),
    ],
};

/// The audit is the only job a change can skip: the tests read `docs/compatibility.md` and every
/// link, so a documentation change runs them all.
const WIRING: CiWiring<'static> = CiWiring {
    file: CI,
    result_job: "ci-result",
    changes_job: "changes",
    annotate_only: ANNOTATE_ONLY,
    skips: &[
        JobSkip::unneeded("audit", Output::Deps),
        JobSkip::non_pr("conventional-commits"),
    ],
};

const AUDIT: AuditSplit<'static> = AuditSplit {
    file: CI,
    offline_job: "rust-linux",
    audit_job: "audit",
    audit_command: "make audit-deps",
};

/// What a checkout can hold at its root that git does not track: git's own data, what `.gitignore`
/// or a tool's own exclude names, and `.claude`, whose tracked part is [`CLAUDE`].
const UNTRACKED: &[&str] = &[
    ".git",
    ".arl",
    ".claude",
    ".cache",
    ".vscode",
    ".DS_Store",
    "Thumbs.db",
    "desktop.ini",
    "dist",
    "dist-notes",
    "target",
];
/// All that is tracked under `.claude`; the rest is local settings and session state, whole worktrees
/// included.
const CLAUDE: &[&str] = &[".claude/settings.json", ".claude/skills"];
const UNTRACKED_SUFFIXES: &[&str] = &[".iml", ".code-workspace", ".swp", "~"];

fn parse(file: &str, content: &str) -> Value {
    yaml::parse(file, content).unwrap_or_else(|problem| panic!("{problem}"))
}

/// The problems of a CI workflow, with this repository's other files.
fn problems(ci: &str) -> Vec<Problem> {
    let repo = meta::repo();
    let ci = parse(CI, ci);
    let warm_up = parse(WARM_UP, &repo.read(WARM_UP));
    let hooks = yaml::pre_commit_hooks(HOOKS, &parse(HOOKS, &repo.read(HOOKS)))
        .unwrap_or_else(|problem| panic!("{problem}"));
    let mut problems = WIRING.problems(&ci);
    problems.extend(GATES.skip_problems(&yaml::jobs(&ci), &hooks));
    problems.extend(AUDIT.problems(&ci));
    problems.extend(cache_problems(&[(CI, &ci)]));
    problems.extend(python_problems(&[(CI, &ci), (WARM_UP, &warm_up)]));
    problems
}

/// Every file of the checkout, read from the disk because no test here starts git: the tracked files
/// and any new one, which needs a rule as well once it is committed.
fn files() -> Vec<String> {
    let repo = meta::repo();
    let mut files: Vec<String> = CLAUDE.iter().map(|path| (*path).to_owned()).collect();
    for entry in fs::read_dir(repo.root()).unwrap_or_else(|error| panic!("list the root: {error}"))
    {
        let entry = entry.unwrap_or_else(|error| panic!("list the root: {error}"));
        let name = entry.file_name().to_string_lossy().into_owned();
        if UNTRACKED.contains(&name.as_str())
            || UNTRACKED_SUFFIXES
                .iter()
                .any(|suffix| name.ends_with(suffix))
        {
            continue;
        }
        if entry.path().is_dir() {
            files.extend(repo.files_under(&name, &[""]));
        } else {
            files.push(name);
        }
    }
    files
}

#[test]
fn the_workflow_skips_only_on_the_decision() {
    let problems = problems(&meta::repo().read(CI));
    assert!(problems.is_empty(), "{}", report(&problems));
}

#[test]
fn every_file_has_a_rule() {
    let rules = ChangeRules::parse(RULES, &meta::repo().read(RULES))
        .unwrap_or_else(|problem| panic!("{problem}"));
    let files = files();
    let problems = rules.problems(&files, &[CI]);
    assert!(problems.is_empty(), "{}", report(&problems));
    let (none, deps): (&[Output], &[Output]) = (&[], &[Output::Deps]);
    for (path, needed) in [
        ("README.md", none),
        ("docs/compatibility.md", none),
        ("src/main.rs", none),
        (".mk/audit-deps.mk", deps),
        ("crates/catalog-gen/Cargo.toml", deps),
        (CI, deps),
        (".claude/skills", none),
    ] {
        assert!(files.iter().any(|file| file == path), "no {path} listed");
        assert_eq!(rules.outputs(path), Some(needed), "{path}");
    }
}

/// Negative control: one alteration of the real workflow per check, each found for its own reason.
#[test]
fn the_checks_read_the_real_workflow() {
    let ci = meta::repo().read(CI);
    for (from, to, want) in [
        (
            "      - rust-macos\n",
            "",
            "ci-result does not need the rust-macos job",
        ),
        (
            "audit:deps",
            "audit,rust-macos:deps",
            "ci-result accepts the skips",
        ),
        (
            "SKIP: cargo-fmt,",
            "SKIP: cargo-nothing,cargo-fmt,",
            "pre-commit-all skips cargo-nothing, which is no hook",
        ),
        (
            "run: make rust-deny-offline",
            "run: make rust-deny",
            "rust-linux reads the advisories, which only audit may",
        ),
        (
            "shared-key: release-dist",
            "shared-key: ci-macos",
            "the Rust cache ci-macos has more than one writer",
        ),
        (
            "with:\n          python-version: \"",
            "with:\n          python-version: \"9",
            "Python is not one value",
        ),
    ] {
        let problems = strings(&problems(&meta::edited(&ci, from, to)));
        assert!(
            problems.iter().any(|problem| problem.contains(want)),
            "{from:?} -> {to:?}: {problems:#?}"
        );
    }
}
