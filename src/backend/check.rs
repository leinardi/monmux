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

//! The shapes of a [`Check`]. Every backend's doctor produces the same report, so the helpers live
//! here rather than once per backend: doctor output is what a user pastes into a bug report, and
//! two backends whose diagnostics disagree in wording are two backends nobody can compare.

use std::error::Error;
use std::path::Path;

use super::{Check, fingerprint};
use crate::refusal::Refusal;

impl Check {
    /// A check that passed.
    #[must_use]
    pub fn passed(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ok: true,
            detail: detail.into(),
        }
    }

    /// A check that did not pass.
    ///
    /// Almost every error here is a [`Refusal`], whose rendering opens with "Refusing to switch
    /// input.": true, but useless as a diagnostic. The reason and the first line of the detail are
    /// what the user needs, so they are what doctor shows, and identities are never printed here
    /// at all. Any other error is shown by its first line.
    #[must_use]
    pub fn failed(name: impl Into<String>, error: &(dyn Error + 'static)) -> Self {
        let detail = match error.downcast_ref::<Refusal>() {
            Some(refusal) => match &refusal.detail {
                Some(detail) => format!("{}: {}", refusal.reason, first_line(detail)),
                None => refusal.reason.to_string(),
            },
            None => first_line(&error.to_string()).to_owned(),
        };
        Self {
            name: name.into(),
            ok: false,
            detail,
        }
    }

    /// The check for `result`: passed with `detail`, or failed with the error.
    #[must_use]
    pub fn result<E: Error + 'static>(
        name: impl Into<String>,
        result: &Result<(), E>,
        detail: impl Into<String>,
    ) -> Self {
        match result {
            Ok(()) => Self::passed(name, detail),
            Err(error) => Self::failed(name, error),
        }
    }

    /// The SHA-256 of the binary a backend would run, so a bug report says which build was
    /// involved.
    #[must_use]
    pub fn fingerprint(name: impl Into<String>, path: &Path) -> Self {
        match fingerprint(path) {
            Ok(sum) => Self::passed(name, sum),
            Err(error) => Self::failed(name, &error),
        }
    }
}

/// How many displays were found, as doctor words it: `1 connected display`, `2 connected
/// displays`.
#[must_use]
pub fn display_count(count: usize) -> String {
    if count == 1 {
        "1 connected display".to_owned()
    } else {
        format!("{count} connected displays")
    }
}

/// The first line of a message, for the one-line shape doctor output has.
#[must_use]
pub fn first_line(message: &str) -> &str {
    message.split_once('\n').map_or(message, |(first, _)| first)
}
