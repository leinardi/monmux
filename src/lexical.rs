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

//! Lexical path cleaning, as Go's `filepath.Clean` does it on Unix. monmux 0.x cleaned every path
//! it built or was given (`filepath.Join`, `filepath.Abs`) before looking at the filesystem, so a
//! `..` after a symbolic link cancelled the name rather than following the link; 1.0 cleans the
//! same paths the same way, so it reads the same configuration file and runs the same tool.

use std::path::{Component, Path, PathBuf};

/// `path` cleaned lexically, as Go's `filepath.Clean` does on Unix: repeated separators and `.`
/// segments go, a `..` removes the segment before it, a `..` right after the root is dropped, and
/// a relative path keeps its leading `..`s. Nothing is looked up on the filesystem, so a symbolic
/// link is never followed. An empty result is `.`.
pub(crate) fn clean(path: &Path) -> PathBuf {
    let mut cleaned = PathBuf::new();
    // The segments after the root, each a name or, in a relative path only, a leading `..`.
    let mut segments: Vec<Component<'_>> = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => cleaned.push(component),
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(segments.last(), Some(Component::Normal(_))) {
                    segments.pop();
                } else if !cleaned.has_root() {
                    segments.push(component);
                }
            }
            Component::Normal(_) => segments.push(component),
        }
    }
    cleaned.extend(segments);
    if cleaned.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests;
