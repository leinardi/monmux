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

//! `monmux version` and `monmux completions`.

use monmux::catalog;
use monmux::cli::Exit;
use service_kit::BuildInfo;

use crate::world::World;

/// Go: `TestVersionPrintsTheBuildMetadata`
#[test]
fn version_prints_the_build_metadata() {
    let ran = World::lg().run(&["version"]);
    assert_eq!(ran.exit, Exit::Success);
    assert_eq!(
        ran.stdout,
        format!(
            "monmux 1.2.3 (commit 0123456789ab, built 2026-12-01T00:00:00Z, {}-{})\n",
            std::env::consts::ARCH,
            std::env::consts::OS
        )
    );
}

/// The version is plain semver: the tag's `v` goes, and `-dirty` is a field of its own.
///
/// Go: `TestVersionJSONDecodes`
#[test]
fn version_json_decodes() {
    let ran = World::lg().run(&["version", "--json"]);
    assert_eq!(ran.exit, Exit::Success, "{}", ran.stderr);
    let document = ran.json();
    assert_eq!(document["schemaVersion"], 1);
    assert_eq!(document["version"], "1.2.3");
    assert_eq!(document["commit"], "0123456789ab");
    assert_eq!(document["date"], "2026-12-01T00:00:00Z");
    assert_eq!(document["dirty"], false);
    assert_eq!(
        document["target"],
        format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS)
    );
}

/// A development build and a dirty one: `dev` stays as it is, `v` goes only before a number, and
/// `-dirty` moves to its own field.
#[test]
fn version_json_is_plain_semver() {
    for (stamped, plain, dirty) in [
        ("dev", "dev", false),
        (
            "v0.5.0-4-gabc123def456-dirty",
            "0.5.0-4-gabc123def456",
            true,
        ),
        ("1.0.0", "1.0.0", false),
        ("very-dirty", "very", true),
    ] {
        let mut world = World::lg();
        world.build = BuildInfo {
            version: stamped,
            ..world.build
        };
        let document = world.run(&["version", "--json"]).json();
        assert_eq!(
            (&document["version"], &document["dirty"]),
            (&plain.into(), &dirty.into()),
            "{stamped}"
        );
    }
}

/// Go: `TestVersionJSONReplacesTheProseOutput`
#[test]
fn version_json_replaces_the_prose_output() {
    let ran = World::lg().run(&["version", "--json"]);
    assert_eq!(ran.exit, Exit::Success);
    assert!(!ran.stdout.contains("monmux "), "{}", ran.stdout);
}

/// Go: `TestCompletionIsAvailable`
#[test]
fn completions_are_available_for_every_shell() {
    for shell in ["bash", "elvish", "fish", "powershell", "zsh"] {
        let ran = World::lg().run(&["completions", shell]);
        assert_eq!(
            (ran.exit, ran.stderr.as_str()),
            (Exit::Success, ""),
            "{shell}"
        );
        assert!(ran.stdout.contains("monmux"), "{shell}");
    }
    let ran = World::lg().run(&["completions", "tcsh"]);
    assert_eq!((ran.exit, ran.stdout.as_str()), (Exit::Usage, ""));
    assert!(!ran.stderr.contains("tcsh"), "{}", ran.stderr);
}

/// Completion offers every input the catalog records, and every catalog entry for
/// `--unsafe-model`; both lists are built from the catalog, so a new port or entry needs no edit
/// here.
///
/// Go: `TestCompletionOffersEveryRecordedInput`
#[test]
fn completion_offers_every_recorded_input_and_every_entry() {
    let bash = World::lg().run(&["completions", "bash"]).stdout;
    let switch_line = bash
        .lines()
        .find(|line| line.contains("--unsafe-model") && line.trim_start().starts_with("opts="))
        .expect("the switch completion");
    let offered: Vec<&str> = switch_line
        .trim()
        .trim_start_matches("opts=\"")
        .trim_end_matches('"')
        .split(' ')
        .filter(|word| !word.starts_with('-'))
        .collect();
    let inputs: Vec<String> = catalog::known_inputs()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(offered, inputs);
    // fish lists each --unsafe-model candidate as `name\t'help'`, with a literal backslash-t.
    let script = World::lg().run(&["completions", "fish"]).stdout;
    for model in catalog::models() {
        let name = format!("{}/{}", model.vendor(), model.name());
        assert!(script.contains(&name), "{name} is not offered");
    }
}
