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

//! Repository meta-tests: checks on the repository itself rather than on monmux. The tests live
//! under `tests/` and run the file-reading checks of rust-common's `repo-meta` crate on this
//! repository, with this repository's parameters. None of them starts a process: AGENTS.md's rule
//! that tests never execute an external binary covers the meta-tests too, so they read files and
//! nothing else.

use repo_meta::Repo;

/// This repository: the meta crate sits one level below its root.
#[must_use]
pub fn repo() -> Repo {
    Repo::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
}

/// `content` with `from` replaced by `to`; `from` must be there exactly once, so an edit made by a
/// negative control cannot silently change nothing.
///
/// # Panics
///
/// `from` is not in `content` exactly once.
#[must_use]
pub fn edited(content: &str, from: &str, to: &str) -> String {
    assert_eq!(content.matches(from).count(), 1, "{from:?}");
    content.replacen(from, to, 1)
}
