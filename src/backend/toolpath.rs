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

//! The trust check both backends apply to the binary they wrap. It is shared because it is a
//! security check, and two copies of a security check drift.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::lexical::clean;
use crate::refusal::{Reason, Refusal};

/// The write bits for group and other. A tool anyone can rewrite is not a tool monmux is willing to
/// run.
const WRITABLE_BY_OTHERS: u32 = 0o022;

/// The execute bits for anyone: what makes a file on PATH a program.
const EXECUTABLE: u32 = 0o111;

/// Finds the binary a backend wraps and decides whether it can be trusted enough to run.
///
/// It takes `configured`, the absolute path from the configuration key `config_key`, or else looks
/// `binary` up in `search_path`, the value of PATH the caller read; it then cleans the path
/// lexically, as 0.x did, follows symlinks and
/// refuses anything that is not a plain file, or that either it or its directory lets somebody other
/// than its owner rewrite. The path it returns is the resolved one, and every later call runs it
/// directly.
///
/// What it does not do is tell you the binary is genuine. PATH and a configured path are a trust
/// boundary rather than a threat monmux mitigates: a ddcutil replaced with correct ownership and
/// permissions passes every check here.
///
/// # Errors
///
/// A [`Refusal`] with reason backend-not-ready.
pub fn resolve_tool(
    binary: &str,
    configured: Option<&Path>,
    config_key: &str,
    search_path: Option<&OsStr>,
) -> Result<PathBuf, Refusal> {
    let candidate = match configured {
        Some(path) if path.is_absolute() => path.to_path_buf(),
        Some(path) => {
            return Err(not_ready(format!(
                "{config_key} must be an absolute path, and {} is not.",
                path.display()
            )));
        }
        None => look_up(binary, search_path)?,
    };
    // Cleaned lexically first, as Go's filepath.Abs and exec.LookPath's filepath.Join cleaned it:
    // `/opt/x/link/../bin/ddcutil` is `/opt/x/bin/ddcutil`, the executable 0.x ran, where the
    // filesystem would follow `link` and take its target's parent instead.
    let candidate = clean(&candidate);
    // A symlink from a safe directory into a writable one is exactly the case these checks exist
    // for, so judge the file the link actually resolves to.
    let resolved = fs::canonicalize(&candidate).map_err(|error| {
        not_ready(format!(
            "{} cannot be inspected: {error}",
            candidate.display()
        ))
    })?;
    trusted(&resolved)?;
    Ok(resolved)
}

/// The first executable file named `binary` in `search_path`, which must be in an absolute
/// directory: a program found relative to wherever monmux was started from is refused, not run.
fn look_up(binary: &str, search_path: Option<&OsStr>) -> Result<PathBuf, Refusal> {
    let found = search_path
        .into_iter()
        .flat_map(std::env::split_paths)
        // Cleaned before it is tested, as exec.LookPath's filepath.Join cleaned it: the path that
        // passes the test is the path that wins, and an entry whose cleaned path holds no program
        // is passed over for a later one, as 0.x did.
        .map(|directory| {
            if directory.as_os_str().is_empty() {
                clean(&PathBuf::from(".").join(binary))
            } else {
                clean(&directory.join(binary))
            }
        })
        .find(|path| executable(path));
    match found {
        Some(path) if path.is_absolute() => Ok(path),
        Some(path) => Err(not_ready(format!(
            "{binary} was found on PATH at {}, relative to the current directory; monmux runs no \
             program found that way.",
            path.display()
        ))),
        None => Err(not_ready(format!("{binary} was not found on PATH."))),
    }
}

/// Whether `path` is a file anyone may execute: what a PATH lookup accepts.
fn executable(path: &Path) -> bool {
    fs::metadata(path)
        .is_ok_and(|metadata| !metadata.is_dir() && metadata.permissions().mode() & EXECUTABLE != 0)
}

/// Refuses a binary that is not a plain file, or that either it or its directory allows anyone but
/// its owner to rewrite.
fn trusted(path: &Path) -> Result<(), Refusal> {
    let metadata = fs::metadata(path)
        .map_err(|error| not_ready(format!("{} cannot be inspected: {error}", path.display())))?;
    if !metadata.is_file() {
        return Err(not_ready(format!(
            "{} is not a regular file.",
            path.display()
        )));
    }
    if metadata.permissions().mode() & WRITABLE_BY_OTHERS != 0 {
        return Err(not_ready(format!(
            "{} is group- or world-writable.",
            path.display()
        )));
    }
    let directory = path.parent().unwrap_or(path);
    let parent = fs::metadata(directory).map_err(|error| {
        not_ready(format!(
            "{} cannot be inspected: {error}",
            directory.display()
        ))
    })?;
    if parent.permissions().mode() & WRITABLE_BY_OTHERS != 0 {
        return Err(not_ready(format!(
            "{} is group- or world-writable.",
            directory.display()
        )));
    }
    Ok(())
}

/// A backend-not-ready refusal with `detail`.
fn not_ready(detail: String) -> Refusal {
    Refusal::new(Reason::BackendNotReady).with_detail(detail)
}

/// Why a file could not be fingerprinted.
#[derive(Debug, thiserror::Error)]
#[error("reading {}: {source}", path.display())]
pub struct FingerprintError {
    /// The file.
    pub path: PathBuf,
    /// The error reading it.
    #[source]
    pub source: io::Error,
}

/// The SHA-256 of a file, in lowercase hex, so doctor can show which binary it is about to run.
///
/// # Errors
///
/// A [`FingerprintError`] when the file cannot be read.
pub fn fingerprint(path: &Path) -> Result<String, FingerprintError> {
    let contents = fs::read(path).map_err(|source| FingerprintError {
        path: path.to_path_buf(),
        source,
    })?;
    let sum = Sha256::digest(&contents);
    Ok(sum
        .iter()
        .fold(String::with_capacity(sum.len() * 2), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        }))
}
