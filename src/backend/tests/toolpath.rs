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

//! The tool-path trust check is the one thing both backends share and neither owns, and the
//! backends themselves are built for one OS each, so it is tested here, on every host.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::{chmod, hex, mkdir, write};
use crate::backend::{fingerprint, resolve_tool};
use crate::refusal::{Reason, Refusal};

/// The binary the checks are applied to. It is never run.
const TOOL: &str = "pretend-ddcutil";

/// Writes an executable file inside a directory nobody else can write to, and returns the path
/// with its symlinks resolved: the form `resolve_tool` reports.
fn place(directory: &Path) -> PathBuf {
    mkdir(directory);
    chmod(directory, 0o755);
    let path = directory.join(TOOL);
    // Executable, and writable by nobody but its owner: what a package manager leaves behind.
    write(&path, b"#!/bin/false\n", 0o755);
    fs::canonicalize(&path).expect("a resolvable path")
}

/// The reason a resolution was refused for.
fn reason(result: Result<PathBuf, Refusal>) -> Reason {
    result.expect_err("a refusal").reason
}

/// Go: `TestResolveToolAcceptsATrustedBinary`
#[test]
fn a_trusted_binary_is_accepted() {
    let root = tempfile::tempdir().expect("a scratch directory");
    let want = place(&root.path().join("bin"));
    assert_eq!(
        resolve_tool(TOOL, Some(&want), "ddcutil_path", None),
        Ok(want)
    );
}

/// A configured path is cleaned lexically before its symlinks are followed, as 0.x's
/// `filepath.Abs` cleaned it: `<x>/link/../bin/tool` is `<x>/bin/tool`, whatever `link` points
/// at, so 1.0 runs the executable 0.x ran. The same holds for a PATH entry.
#[cfg(unix)]
#[test]
fn a_path_is_cleaned_before_its_symlinks_are_followed() {
    let root = tempfile::tempdir().expect("a scratch directory");
    chmod(root.path(), 0o755);
    let want = place(&root.path().join("x/bin"));
    chmod(&root.path().join("x"), 0o755);
    // What following the link first would run instead: a trusted tool too, so only the cleaning
    // tells the two apart.
    let elsewhere = place(&root.path().join("elsewhere/bin"));
    chmod(&root.path().join("elsewhere"), 0o755);
    mkdir(&root.path().join("elsewhere/deep"));
    chmod(&root.path().join("elsewhere/deep"), 0o755);
    std::os::unix::fs::symlink(
        root.path().join("elsewhere/deep"),
        root.path().join("x/link"),
    )
    .expect("a symbolic link");
    assert_ne!(want, elsewhere);
    let configured = root.path().join("x/link/../bin").join(TOOL);
    assert_eq!(
        resolve_tool(TOOL, Some(&configured), "ddcutil_path", None),
        Ok(want.clone())
    );
    let search_path = root.path().join("x/link/../bin").into_os_string();
    assert_eq!(
        resolve_tool(TOOL, None, "ddcutil_path", Some(&search_path)),
        Ok(want)
    );
}

/// Each PATH candidate is cleaned before it is tested, as 0.x's `exec.LookPath` joined (and so
/// cleaned) it: `<x>/link/../bin` holds no tool lexically, even though the filesystem, following
/// `link`, finds one, so the later entry wins, as it did for 0.x.
#[cfg(unix)]
#[test]
fn a_path_entry_is_cleaned_before_it_is_tested() {
    let root = tempfile::tempdir().expect("a scratch directory");
    chmod(root.path(), 0o755);
    mkdir(&root.path().join("x"));
    chmod(&root.path().join("x"), 0o755);
    // Through the link, <x>/link/../bin is <elsewhere>/bin, which holds a tool; <x>/bin does not.
    place(&root.path().join("elsewhere/bin"));
    chmod(&root.path().join("elsewhere"), 0o755);
    mkdir(&root.path().join("elsewhere/deep"));
    chmod(&root.path().join("elsewhere/deep"), 0o755);
    std::os::unix::fs::symlink(
        root.path().join("elsewhere/deep"),
        root.path().join("x/link"),
    )
    .expect("a symbolic link");
    let want = place(&root.path().join("y/bin"));
    chmod(&root.path().join("y"), 0o755);
    let search_path =
        std::env::join_paths([root.path().join("x/link/../bin"), root.path().join("y/bin")])
            .expect("a PATH value");
    assert_eq!(
        resolve_tool(TOOL, None, "ddcutil_path", Some(&search_path)),
        Ok(want)
    );
}

/// A configured path is the only way to override PATH, and it must be absolute: a relative one
/// would depend on where monmux happened to be started from.
///
/// Go: `TestResolveToolRequiresAnAbsoluteConfiguredPath`
#[test]
fn a_configured_path_must_be_absolute() {
    let refused = resolve_tool(
        TOOL,
        Some(Path::new("bin/pretend-ddcutil")),
        "ddcutil_path",
        None,
    )
    .expect_err("a relative path");
    assert_eq!(refused.reason, Reason::BackendNotReady);
    assert!(
        refused
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("ddcutil_path"),
        "{refused:?}"
    );
}

/// How a case builds the path to check, inside a scratch directory.
type Build = fn(&Path) -> PathBuf;

/// Go: `TestResolveToolRefusesAnUntrustedBinary`
#[test]
fn an_untrusted_binary_is_refused() {
    let cases: [(&str, Build); 6] = [
        ("the file does not exist", |root| root.join(TOOL)),
        ("the path is a directory", Path::to_path_buf),
        ("the file is group-writable", |root| {
            let path = place(&root.join("bin"));
            chmod(&path, 0o775);
            path
        }),
        ("the file is world-writable", |root| {
            let path = place(&root.join("bin"));
            chmod(&path, 0o757);
            path
        }),
        ("the directory is group-writable", |root| {
            let path = place(&root.join("bin"));
            chmod(path.parent().expect("a directory"), 0o775);
            path
        }),
        // The case the symlink resolution exists for: the path itself looks safe, and it points
        // into a directory anyone can rewrite.
        ("a safe path links into a writable directory", |root| {
            let target = place(&root.join("writable"));
            chmod(target.parent().expect("a directory"), 0o777);
            let link = root.join(TOOL);
            std::os::unix::fs::symlink(&target, &link).expect("a symlink");
            link
        }),
    ];
    for (name, build) in cases {
        let root = tempfile::tempdir().expect("a scratch directory");
        let path = build(root.path());
        assert_eq!(
            reason(resolve_tool(TOOL, Some(&path), "ddcutil_path", None)),
            Reason::BackendNotReady,
            "{name}"
        );
    }
}

/// With nothing configured the binary comes from PATH, and the same trust checks apply to whatever
/// is found there.
///
/// Go: `TestResolveToolFindsTheBinaryOnPath`
#[test]
fn the_binary_is_found_on_path() {
    let root = tempfile::tempdir().expect("a scratch directory");
    let directory = root.path().join("bin");
    let want = place(&directory);
    let search =
        std::env::join_paths([root.path().join("empty"), directory]).expect("a joinable PATH");
    assert_eq!(
        resolve_tool(TOOL, None, "ddcutil_path", Some(&search)),
        Ok(want.clone())
    );
    chmod(&want, 0o777);
    assert_eq!(
        reason(resolve_tool(TOOL, None, "ddcutil_path", Some(&search))),
        Reason::BackendNotReady
    );
}

/// Go: `TestResolveToolRefusesABinaryThatIsNotOnPath`
#[test]
fn a_binary_that_is_not_on_path_is_refused() {
    let root = tempfile::tempdir().expect("a scratch directory");
    let search = root.path().join("empty");
    assert_eq!(
        reason(resolve_tool(
            TOOL,
            None,
            "ddcutil_path",
            Some(search.as_os_str())
        )),
        Reason::BackendNotReady
    );
    assert_eq!(
        reason(resolve_tool(TOOL, None, "ddcutil_path", None)),
        Reason::BackendNotReady
    );
}

/// A program found through a relative PATH entry is refused, not run: it would depend on where
/// monmux was started from. The entry really resolves to the tool, through `..` steps from the
/// current directory up to the root and down into the scratch directory, so only the
/// relative-path guard can refuse it.
#[test]
fn a_binary_found_through_a_relative_path_entry_is_refused() {
    let root = tempfile::tempdir().expect("a scratch directory");
    let tool = place(&root.path().join("bin"));
    let current = std::env::current_dir().expect("the current directory");
    let mut relative = PathBuf::new();
    for _ in current.components().skip(1) {
        relative.push("..");
    }
    relative.push(
        tool.parent()
            .expect("the tool's directory")
            .strip_prefix("/")
            .expect("an absolute scratch directory"),
    );
    assert!(
        relative.is_relative() && relative.join(TOOL).is_file(),
        "{relative:?}"
    );
    let refused = resolve_tool(TOOL, None, "ddcutil_path", Some(relative.as_os_str()))
        .expect_err("a tool found through a relative entry");
    assert_eq!(refused.reason, Reason::BackendNotReady);
    let detail = refused.detail.unwrap_or_default();
    assert!(
        detail.contains("relative to the current directory"),
        "{detail}"
    );
}

/// Go: `TestFingerprintIdentifiesTheFile`
#[test]
fn the_fingerprint_identifies_the_file() {
    let root = tempfile::tempdir().expect("a scratch directory");
    let path = place(&root.path().join("bin"));
    let want = hex(&Sha256::digest(fs::read(&path).expect("the file")));
    assert_eq!(fingerprint(&path).expect("a fingerprint"), want);
    assert_eq!(want.len(), 64);
    assert!(fingerprint(&root.path().join("absent")).is_err());
}
