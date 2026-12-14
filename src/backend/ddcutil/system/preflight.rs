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

//! The checks of the tool itself: where it is, whether it can be trusted, its version and its
//! options.

use std::path::{Path, PathBuf};

use super::Ddcutil;
use crate::backend::ddcutil::NAME;
use crate::backend::ddcutil::arguments::NO_VERIFY_OPTION;
use crate::backend::{resolve_tool, run_failure};
use crate::refusal::{Reason, Refusal};

/// The oldest ddcutil monmux uses, as major and minor. 2.2 is a concrete floor rather than a guess:
/// it is the series the LG side channel was verified against, and `--i2c-source-addr` is not in
/// older releases.
const MINIMUM: (u64, u64) = (2, 2);

/// The options the plan depends on. Their presence in `--help` is a read-only capability probe:
/// it costs nothing and it fails early rather than in the middle of a write.
const REQUIRED_OPTIONS: [&str; 3] = ["--edid", "--i2c-source-addr", NO_VERIFY_OPTION];

/// What doctor says about a version that passed.
pub(super) const VERSION_DETAIL: &str = "at least 2.2";

/// What doctor says about options that are all there.
pub(super) const OPTIONS_DETAIL: &str = "--edid, --i2c-source-addr, --noverify";

impl Ddcutil<'_> {
    /// Checks the tool: that it is where it should be, that nobody else can rewrite it, that it is
    /// recent enough, and that it understands the options the plan uses. It remembers the absolute
    /// path every later call runs directly.
    pub(super) fn check_tool(&self) -> Result<(), Refusal> {
        let path = self.resolve_path()?;
        self.check_version(&path)?;
        self.check_options(&path)?;
        self.state().path = Some(path);
        Ok(())
    }

    /// Finds the ddcutil binary and checks that it can be trusted, with the check both backends
    /// share.
    pub(super) fn resolve_path(&self) -> Result<PathBuf, Refusal> {
        resolve_tool(
            NAME,
            self.configured.as_deref(),
            "ddcutil_path",
            self.search_path.as_deref(),
        )
    }

    /// Runs `ddcutil --version`, a read-only call, and refuses anything older than the floor.
    pub(super) fn check_version(&self, path: &Path) -> Result<(), Refusal> {
        let output = self.probe(path, "--version")?;
        let (major, minor) = parse_version(&output)?;
        if (major, minor) < MINIMUM {
            return Err(not_ready(format!(
                "ddcutil {major}.{minor} is older than the required {}.{}.",
                MINIMUM.0, MINIMUM.1
            )));
        }
        Ok(())
    }

    /// Confirms this build of ddcutil understands the options the plan uses, by reading `--help`.
    /// Nothing is written and no monitor is touched.
    pub(super) fn check_options(&self, path: &Path) -> Result<(), Refusal> {
        let help = self.probe(path, "--help")?;
        let missing: Vec<&str> = REQUIRED_OPTIONS
            .into_iter()
            .filter(|option| !help.contains(option))
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        Err(not_ready(format!(
            "This ddcutil does not support {}.",
            missing.join(", ")
        )))
    }

    /// Runs one read-only probe and returns its standard output and error together.
    fn probe(&self, path: &Path, option: &str) -> Result<String, Refusal> {
        let execution = self.runner.run(path, &[option.to_owned()]);
        match execution.succeeded() {
            Some(started) => Ok(format!("{}{}", started.stdout, started.stderr)),
            None => Err(not_ready(format!(
                "{} {option} failed: {}",
                path.display(),
                run_failure(&execution)
            ))),
        }
    }
}

/// The first version number in ddcutil's `--version` output: two or three dot-separated numbers,
/// of which the first two are read.
fn parse_version(output: &str) -> Result<(u64, u64), Refusal> {
    let bytes = output.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        let major_end = digits_end(bytes, start);
        if major_end > start
            && bytes.get(major_end) == Some(&b'.')
            && digits_end(bytes, major_end + 1) > major_end + 1
        {
            let minor_end = digits_end(bytes, major_end + 1);
            let number = |text: &str| {
                text.parse::<u64>().map_err(|_| {
                    not_ready(format!(
                        "Unreadable ddcutil version: {}",
                        &output[start..minor_end]
                    ))
                })
            };
            return Ok((
                number(&output[start..major_end])?,
                number(&output[major_end + 1..minor_end])?,
            ));
        }
        start = major_end.max(start + 1);
    }
    Err(not_ready(
        "Could not read a version number from ddcutil --version.".to_owned(),
    ))
}

/// The index just past the run of ASCII digits starting at `start`.
fn digits_end(bytes: &[u8], start: usize) -> usize {
    bytes.get(start..).map_or(0, |rest| {
        rest.iter().take_while(|byte| byte.is_ascii_digit()).count()
    }) + start
}

/// A backend-not-ready refusal with `detail`.
fn not_ready(detail: String) -> Refusal {
    Refusal::new(Reason::BackendNotReady).with_detail(detail)
}

#[cfg(test)]
mod tests {
    use super::parse_version;

    /// The version is the first dotted number, whatever surrounds it.
    #[test]
    fn the_first_dotted_number_is_the_version() {
        for (output, want) in [
            (
                "ddcutil 2.2.5\nCopyright (C) 2015-2026 Sanford Rockowitz\n",
                (2, 2),
            ),
            ("ddcutil 3.0\n", (3, 0)),
            ("v12.34.56", (12, 34)),
            ("build 7 of ddcutil 2.1.4", (2, 1)),
        ] {
            assert_eq!(parse_version(output).ok(), Some(want), "{output}");
        }
        for output in ["ddcutil\n", "ddcutil 2.\n", ".5", ""] {
            assert!(parse_version(output).is_err(), "{output}");
        }
        assert!(parse_version("99999999999999999999.1").is_err());
    }
}
