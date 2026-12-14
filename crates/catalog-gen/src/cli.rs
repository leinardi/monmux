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

//! The two binaries' logic, as functions of their arguments and output handles, so the tests call
//! them directly instead of starting a process. A binary's `main` only wires the real arguments
//! and handles; a [`Failure`] it returns ends the process with status 1 and its message.

use std::ffi::OsString;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::Parser;

use crate::error::Error;
use crate::{Document, first_difference, generate, parse, relnotes};

/// Why a binary stopped. Its `Debug` is its message, because that is what a `main` returning
/// `Err` prints.
#[derive(thiserror::Error)]
pub enum Failure {
    /// The arguments, with clap's explanation.
    #[error("{0}")]
    Usage(String),
    /// A file that could not be read.
    #[error("reading {}: {source}", path.display())]
    Read {
        /// The file.
        path: PathBuf,
        /// Why.
        source: io::Error,
    },
    /// A catalog file that could not be parsed or rendered.
    #[error("rendering {}: {source}", path.display())]
    Render {
        /// The catalog file.
        path: PathBuf,
        /// Why.
        source: Error,
    },
    /// A catalog file `relnotes` could not parse.
    #[error("parsing {}: {source}", path.display())]
    Parse {
        /// The catalog file.
        path: PathBuf,
        /// Why.
        source: Error,
    },
    /// A file or a handle that could not be written.
    #[error("writing {what}: {source}")]
    Write {
        /// The file or the output.
        what: String,
        /// Why.
        source: io::Error,
    },
    /// `catalog-gen --check` found the committed file differs from a fresh rendering.
    #[error("{} is stale: run `make catalog-generate` and commit the result.\n{difference}", path.display())]
    Stale {
        /// The committed file.
        path: PathBuf,
        /// The first line that differs.
        difference: String,
    },
}

impl fmt::Debug for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

/// `catalog-gen`: renders the catalog file into the Rust source monmux compiles. It writes only
/// that file: the Go generator owns the generated region of docs/compatibility.md until the
/// cutover.
#[derive(Debug, Parser)]
#[command(name = "catalog-gen", about, long_about = None)]
struct GenerateArgs {
    /// The catalog file to read.
    #[arg(
        long,
        value_name = "PATH",
        default_value = "internal/catalog/models.yaml"
    )]
    input: PathBuf,
    /// The Rust file to write.
    #[arg(long, value_name = "PATH", default_value = "src/catalog/models_gen.rs")]
    output: PathBuf,
    /// Write nothing: fail when the file differs from a fresh rendering.
    #[arg(long)]
    check: bool,
}

/// `relnotes`: the catalog section of the release notes. An empty previous file is an empty
/// catalog, which is what the first release compares against.
#[derive(Debug, Parser)]
#[command(name = "relnotes", about, long_about = None)]
struct RelnotesArgs {
    /// How the notes name the release compared against.
    #[arg(long, value_name = "NAME", default_value = "the previous release")]
    previous: String,
    /// The file to append the enabled=true or enabled=false line to; stderr when absent.
    #[arg(long, value_name = "PATH")]
    status: Option<PathBuf>,
    /// The previous release's models.yaml.
    #[arg(value_name = "PREVIOUS")]
    previous_catalog: PathBuf,
    /// This release's models.yaml.
    #[arg(value_name = "CURRENT")]
    current_catalog: PathBuf,
}

/// Parses arguments; help is written to `stdout` and ends the run successfully.
fn arguments<T: Parser>(
    args: impl IntoIterator<Item = impl Into<OsString> + Clone>,
    stdout: &mut dyn Write,
) -> Result<Option<T>, Failure> {
    match T::try_parse_from(args) {
        Ok(parsed) => Ok(Some(parsed)),
        Err(error) if error.use_stderr() => Err(Failure::Usage(error.render().to_string())),
        Err(error) => {
            write!(stdout, "{}", error.render()).map_err(|source| Failure::Write {
                what: "the help".to_owned(),
                source,
            })?;
            Ok(None)
        }
    }
}

/// Runs `catalog-gen` with `args` (the program name first).
///
/// # Errors
///
/// A [`Failure`] for bad arguments, a file that cannot be read or written, a catalog that does not
/// render, and, under `--check`, a committed file that is stale.
pub fn catalog_gen(
    args: impl IntoIterator<Item = impl Into<OsString> + Clone>,
    stdout: &mut dyn Write,
) -> Result<(), Failure> {
    let Some(args) = arguments::<GenerateArgs>(args, stdout)? else {
        return Ok(());
    };
    let source = read(&args.input)?;
    let rendered = generate(&source).map_err(|source| Failure::Render {
        path: args.input.clone(),
        source,
    })?;
    if args.check {
        let committed = read(&args.output)?;
        if committed == rendered {
            return Ok(());
        }
        return Err(Failure::Stale {
            difference: first_difference(&committed, &rendered),
            path: args.output,
        });
    }
    // Written beside the target and renamed over it, so an interrupted run leaves the committed
    // file whole rather than truncated.
    let mut temporary = args.output.clone().into_os_string();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    fs::write(&temporary, rendered)
        .and_then(|()| fs::rename(&temporary, &args.output))
        .map_err(|source| {
            // Best effort: a leftover temporary file is harmless and the error says what failed.
            fs::remove_file(&temporary).ok();
            Failure::Write {
                what: args.output.display().to_string(),
                source,
            }
        })
}

/// Runs `relnotes` with `args` (the program name first): the Markdown goes to `stdout`, and the
/// `enabled=` line is appended to the `--status` file, or written to `stderr` without one.
///
/// # Errors
///
/// A [`Failure`] for bad arguments, a catalog file that cannot be read or parsed, and output that
/// cannot be written.
pub fn relnotes(
    args: impl IntoIterator<Item = impl Into<OsString> + Clone>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), Failure> {
    let Some(args) = arguments::<RelnotesArgs>(args, stdout)? else {
        return Ok(());
    };
    let before = load(&args.previous_catalog)?;
    let after = load(&args.current_catalog)?;
    let comparison = relnotes::compare(&before, &after);
    stdout
        .write_all(comparison.markdown(&args.previous).as_bytes())
        .map_err(|source| Failure::Write {
            what: "the release notes".to_owned(),
            source,
        })?;
    let line = format!("enabled={}\n", comparison.enabling());
    match &args.status {
        None => stderr
            .write_all(line.as_bytes())
            .map_err(|source| Failure::Write {
                what: "the status".to_owned(),
                source,
            }),
        // Appended, not written over: the workflow names $GITHUB_OUTPUT, which every step shares.
        Some(path) => OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .map_err(|source| Failure::Write {
                what: path.display().to_string(),
                source,
            }),
    }
}

/// Reads a file as text.
fn read(path: &Path) -> Result<String, Failure> {
    fs::read_to_string(path).map_err(|source| Failure::Read {
        path: path.to_owned(),
        source,
    })
}

/// Reads and decodes one catalog file. A file with nothing in it is an empty catalog: the first
/// release has no previous tag to read a models.yaml from, and the workflow hands an empty file
/// over for it.
fn load(path: &Path) -> Result<Document, Failure> {
    let source = read(path)?;
    if source.trim().is_empty() {
        return Ok(Document::default());
    }
    parse(&source).map_err(|source| Failure::Parse {
        path: path.to_owned(),
        source,
    })
}
