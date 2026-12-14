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

//! The release's tooling pins are one value each: the Makefile is the one record of the zig,
//! cargo-zigbuild and `rust-std` pins and their archive digests (make-common's `rust-release.mk`
//! reads them), and the setup-zigbuild steps of CI's release-dist job and the release workflow's
//! build-linux job write out the versions and the `x86_64` archive digests (the ones a runner
//! downloads), each checked against it. The `rust-std` release is the toolchain's. Every
//! `RUST_RELEASE_*` setting of the Makefile is `:=`, so an environment variable of the same name
//! cannot change the shipped bytes. File reads only: nothing here runs make.

use meta::edited;
use repo_meta::toolchain::{PinSource, one_value};
use repo_meta::{Problem, pattern, report, strings};

const MAKEFILE: &str = "Makefile";
const CI_WORKFLOW: &str = ".github/workflows/ci.yaml";
const RELEASE_WORKFLOW: &str = ".github/workflows/release.yaml";
const RUST_TOOLCHAIN: &str = "rust-toolchain.toml";

/// Each pin: what it is, the Makefile variable that records it, and the setup-zigbuild input that
/// copies it (`None`: the Makefile is its only writer besides the toolchain).
const PINS: [(&str, &str, Option<&str>); 4] = [
    (
        "the zig release",
        "RUST_RELEASE_ZIG_VERSION",
        Some("zig-version"),
    ),
    (
        "the cargo-zigbuild release",
        "RUST_RELEASE_CARGO_ZIGBUILD_VERSION",
        Some("cargo-zigbuild-version"),
    ),
    (
        "the x86_64 zig archive digest",
        "RUST_RELEASE_ZIG_SHA256_x86_64",
        Some("zig-sha256"),
    ),
    (
        "the x86_64 cargo-zigbuild archive digest",
        "RUST_RELEASE_CARGO_ZIGBUILD_SHA256_x86_64-unknown-linux-musl",
        Some("cargo-zigbuild-sha256"),
    ),
];

/// The pin problems of the given Makefile, workflow and toolchain texts.
fn problems(makefile: &str, ci: &str, release: &str, toolchain: &str) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (what, variable, input) in PINS {
        let mut sources = vec![PinSource::new(
            MAKEFILE,
            makefile,
            &format!(r"(?m)^{}[ \t]*:=[ \t]*(\S+)[ \t]*$", regex_escape(variable)),
        )];
        if let Some(input) = input {
            let input = format!(r"(?m)^[ \t]+{input}:[ \t]*(\S+)[ \t]*$");
            sources.push(PinSource::new(CI_WORKFLOW, ci, &input));
            sources.push(PinSource::new(RELEASE_WORKFLOW, release, &input));
        }
        problems.extend(one_value(what, &sources, &[]));
    }
    problems.extend(one_value(
        "the rust-std release",
        &[
            PinSource::new(
                MAKEFILE,
                makefile,
                r"(?m)^RUST_RELEASE_RUST_STD_VERSION[ \t]*:=[ \t]*(\S+)[ \t]*$",
            ),
            PinSource::rust_channel(RUST_TOOLCHAIN, toolchain),
        ],
        &[],
    ));
    problems.extend(operator_problems(makefile));
    problems
}

/// Each `RUST_RELEASE_*` assignment of the Makefile not made with `:=`, which an environment
/// variable of the same name could change; and none at all, which would check nothing.
fn operator_problems(makefile: &str) -> Vec<Problem> {
    let assignment = pattern(
        r"(?m)^(?:(?:export|override)[ \t]+)*(RUST_RELEASE_[A-Za-z0-9_.\-]+)[ \t]*(:::=|::=|:=|\?=|\+=|!=|=)",
    );
    let settings: Vec<(String, String)> = assignment
        .captures_iter(makefile)
        .map(|captures| (captures[1].to_owned(), captures[2].to_owned()))
        .collect();
    if settings.is_empty() {
        return vec![Problem::at(MAKEFILE, "sets no RUST_RELEASE_* setting")];
    }
    settings
        .into_iter()
        .filter(|(_, operator)| operator != ":=")
        .map(|(name, operator)| {
            Problem::at(MAKEFILE, format!("{name} is set with {operator}, want :="))
        })
        .collect()
}

/// `text` with the regex metacharacters a make variable name can hold escaped.
fn regex_escape(text: &str) -> String {
    text.replace('.', r"\.").replace('-', r"\-")
}

/// The four files, as the repository holds them.
fn files() -> (String, String, String, String) {
    let repo = meta::repo();
    (
        repo.read(MAKEFILE),
        repo.read(CI_WORKFLOW),
        repo.read(RELEASE_WORKFLOW),
        repo.read(RUST_TOOLCHAIN),
    )
}

#[test]
fn every_release_pin_is_one_value() {
    let (makefile, ci, release, toolchain) = files();
    let problems = problems(&makefile, &ci, &release, &toolchain);
    assert!(problems.is_empty(), "{}", report(&problems));
}

#[test]
fn release_pin_rules_refuse_each_edit() {
    let (makefile, ci, release, toolchain) = files();
    let zig_in_release = edited(&release, "zig-version: 0.17.0", "zig-version: 0.16.0");
    let digest_in_ci = edited(
        &ci,
        "zig-sha256: 1cbe9df9f27e6b78d14ccbca43b6703a404ef79ef1c463de901d7f088d4e2026",
        "zig-sha256: 0000000000000000000000000000000000000000000000000000000000000000",
    );
    let std_in_makefile = edited(
        &makefile,
        "RUST_RELEASE_RUST_STD_VERSION := 1.98.1",
        "RUST_RELEASE_RUST_STD_VERSION := 1.98.0",
    );
    let soft_assignment = edited(
        &makefile,
        "RUST_RELEASE_ZIG_VERSION := ",
        "RUST_RELEASE_ZIG_VERSION ?= ",
    );
    let no_zigbuild_in_ci = edited(&ci, "cargo-zigbuild-version: 0.24.0", "");
    for (name, makefile, ci, release, want) in [
        (
            "another zig in the release",
            makefile.as_str(),
            ci.as_str(),
            zig_in_release.as_str(),
            "the zig release is not one value",
        ),
        (
            "another zig digest in CI",
            &makefile,
            &digest_in_ci,
            &release,
            "the x86_64 zig archive digest is not one value",
        ),
        (
            "another rust-std",
            &std_in_makefile,
            &ci,
            &release,
            "the rust-std release is not one value",
        ),
        (
            "a setting the environment could change",
            &soft_assignment,
            &ci,
            &release,
            "RUST_RELEASE_ZIG_VERSION is set with ?=, want :=",
        ),
        (
            "CI does not write the cargo-zigbuild release",
            &makefile,
            &no_zigbuild_in_ci,
            &release,
            "does not write it",
        ),
    ] {
        let found = strings(&problems(makefile, ci, release, &toolchain));
        assert!(
            found.iter().any(|problem| problem.contains(want)),
            "{name}: want a problem containing {want:?}, got {found:?}"
        );
    }
}
