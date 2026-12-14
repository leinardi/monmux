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

//! `monmux version`: the build's stamps, as prose or as JSON.
//!
//! The stamps come from the binary's build ([`BuildInfo`]); the library reads none itself, so a
//! test hands in the stamps it expects. The JSON version is plain: no leading `v`, and a
//! `-dirty` suffix becomes `"dirty": true`.

use std::io::Write;

use service_kit::BuildInfo;

use super::render::json;
use super::{Exit, report_write_failure};

/// The build, as `monmux version` reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Version {
    /// The version without a leading `v` and without `-dirty`: `1.0.0`, `1.0.0-4-gabc123`, `dev`.
    pub plain: String,
    /// Whether the build came from a tree with uncommitted changes.
    pub dirty: bool,
    /// The source commit.
    pub commit: &'static str,
    /// The build date.
    pub date: &'static str,
    /// The architecture and operating system the binary was built for.
    pub target: String,
}

impl Version {
    /// The stamps of `build`, made plain.
    pub(crate) fn of(build: BuildInfo) -> Self {
        let (base, dirty) = build
            .version
            .strip_suffix("-dirty")
            .map_or((build.version, false), |base| (base, true));
        // A tag's `v` goes; a version that is not a number after it (`dev`) stays as it is.
        let plain = base
            .strip_prefix('v')
            .filter(|rest| rest.starts_with(|character: char| character.is_ascii_digit()))
            .unwrap_or(base);
        Self {
            plain: plain.to_owned(),
            dirty,
            commit: build.commit,
            date: build.date,
            target: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
        }
    }
}

/// `monmux version`.
pub(super) fn version(
    build: BuildInfo,
    as_json: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Exit {
    let version = Version::of(build);
    let written = if as_json {
        json::write(stdout, &json::version(&version))
    } else {
        writeln!(
            stdout,
            "monmux {}{} (commit {}, built {}, {})",
            version.plain,
            if version.dirty { "-dirty" } else { "" },
            version.commit,
            version.date,
            version.target
        )
    };
    match written {
        Ok(()) => Exit::Success,
        Err(error) => report_write_failure(stderr, "the version", &error),
    }
}
