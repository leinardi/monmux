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

//! The Rust release is one value: `rust-toolchain.toml` pins the exact release, and Cargo's
//! `rust-version` names its `X.Y` line, so a bump in one file cannot leave the other behind. The
//! toolchain installs every release target, macOS included: monmux ships for Linux and macOS.

use meta::edited;
use repo_meta::toolchain::{PinSource, one_value, rust_release, toolchain_targets};
use repo_meta::{Problem, report, strings};

const RUST_TOOLCHAIN: &str = "rust-toolchain.toml";

/// The targets the release builds: static Linux binaries for both architectures and the native
/// Apple-silicon macOS binary.
const RELEASE_TARGETS: &[&str] = &[
    "x86_64-unknown-linux-musl",
    "aarch64-unknown-linux-musl",
    "aarch64-apple-darwin",
];

/// The problems of the given `rust-toolchain.toml` and root `Cargo.toml` texts.
fn problems(toolchain: &str, manifest: &str) -> Vec<Problem> {
    let mut problems = one_value(
        "the Rust line",
        &[
            PinSource::rust_channel_line(RUST_TOOLCHAIN, toolchain),
            PinSource::rust_version_line("Cargo.toml", manifest),
        ],
        &[],
    );
    if let Err(problem) = rust_release(RUST_TOOLCHAIN, toolchain) {
        problems.push(problem);
    }
    let targets = toolchain_targets(toolchain);
    for target in RELEASE_TARGETS {
        if !targets.iter().any(|installed| installed == target) {
            problems.push(Problem::at(
                RUST_TOOLCHAIN,
                format!("does not install the release target {target}"),
            ));
        }
    }
    problems
}

#[test]
fn the_rust_release_is_one_value_and_installs_every_release_target() {
    let repo = meta::repo();
    let problems = problems(&repo.read(RUST_TOOLCHAIN), &repo.read("Cargo.toml"));
    assert!(problems.is_empty(), "{}", report(&problems));
}

#[test]
fn toolchain_rules_refuse_each_edit() {
    let repo = meta::repo();
    let (toolchain, manifest) = (repo.read(RUST_TOOLCHAIN), repo.read("Cargo.toml"));
    for (name, toolchain, manifest, want) in [
        (
            "another line in rust-version",
            toolchain.clone(),
            edited(
                &manifest,
                "rust-version = \"1.98\"",
                "rust-version = \"1.97\"",
            ),
            "the Rust line",
        ),
        (
            "a channel that is not an exact release",
            edited(&toolchain, "channel = \"1.98.1\"", "channel = \"1.98\""),
            manifest.clone(),
            "not an exact X.Y.Z release",
        ),
        (
            "no macOS target",
            edited(&toolchain, ", \"aarch64-apple-darwin\"", ""),
            manifest.clone(),
            "aarch64-apple-darwin",
        ),
    ] {
        let found = strings(&problems(&toolchain, &manifest));
        assert!(
            found.iter().any(|problem| problem.contains(want)),
            "{name}: want a problem containing {want:?}, got {found:?}"
        );
    }
}
