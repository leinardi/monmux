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
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;

use crate::error::Error;
use crate::{Document, first_difference, generate, generate_document, parse, relnotes};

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

/// `catalog-gen`: renders the catalog file into the Rust source monmux compiles and, with
/// `--doc`, into the generated region of the compatibility document.
#[derive(Debug, Parser)]
#[command(name = "catalog-gen", about, long_about = None)]
struct GenerateArgs {
    /// The catalog file to read.
    #[arg(long, value_name = "PATH", default_value = "catalog/models.yaml")]
    input: PathBuf,
    /// The Rust file to write.
    #[arg(long, value_name = "PATH", default_value = "src/catalog/models_gen.rs")]
    output: PathBuf,
    /// The Markdown document whose generated region to rewrite (docs/compatibility.md); everything
    /// outside its markers is kept byte for byte.
    #[arg(long, value_name = "PATH")]
    doc: Option<PathBuf>,
    /// Write nothing: fail when a file differs from a fresh rendering.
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
/// A [`Failure`] for bad arguments, a file that cannot be read or written, a catalog or a document
/// that does not render, and, under `--check`, a committed file that is stale. Every rendering is
/// made before anything is written, so a failure to render one file writes neither.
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
    let mut outputs = vec![(args.output, rendered)];
    if let Some(doc) = args.doc {
        let spliced =
            generate_document(&source, &read(&doc)?).map_err(|source| Failure::Render {
                path: doc.clone(),
                source,
            })?;
        outputs.push((doc, spliced));
    }
    for (path, contents) in outputs {
        if args.check {
            let committed = read(&path)?;
            if committed != contents {
                return Err(Failure::Stale {
                    difference: first_difference(&committed, &contents),
                    path,
                });
            }
        } else {
            publish(&path, &contents).map_err(|source| Failure::Write {
                what: path.display().to_string(),
                source,
            })?;
        }
    }
    Ok(())
}

/// Writes `contents` to a temporary file of this run's own beside `output` and renames it over
/// `output`, so an interrupted run leaves the committed file whole rather than truncated, and two
/// runs writing the same output never share a temporary file: each publishes a complete rendering.
/// The temporary file is removed when anything fails.
fn publish(output: &Path, contents: &str) -> io::Result<()> {
    let (temporary, mut file) = create_temporary(output)?;
    let published = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            drop(file);
            fs::rename(&temporary, output)
        });
    if published.is_err() {
        // Best effort: the error returned says what failed, and the file is this run's alone.
        fs::remove_file(&temporary).ok();
    }
    published
}

/// Creates a file that did not exist, in `output`'s directory, named after `output`, the clock
/// and a counter. `create_new` is what makes it this run's own: it fails rather than open a file
/// another run made, and the next name is tried.
fn create_temporary(output: &Path) -> io::Result<(PathBuf, fs::File)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let directory = match output.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        Some(_) | None => Path::new("."),
    };
    let base = output.file_name().unwrap_or(output.as_os_str());
    let mut attempts = 0_u32;
    loop {
        let mut name = OsString::from(".");
        name.push(base);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.subsec_nanos());
        name.push(format!(
            ".{nanos}.{}.tmp",
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && attempts < 100 => {
                attempts += 1;
            }
            Err(error) => return Err(error),
        }
    }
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
