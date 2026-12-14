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

//! The command line: `monmux info`, `switch`, `catalog list`, `catalog show`, `doctor`,
//! `version` and `completions`. It owns the flags, the configuration precedence, the output in
//! both renderings, and the exit codes.
//!
//! [`run`] is the whole program. It reaches nothing outside itself except through [`Deps`], which
//! has no default: the binary passes the real configuration file, the real backend with the real
//! runner, and the process's streams; a test passes fakes. The library therefore holds no way to
//! start a process, and no test can reach one through this module.

mod args;
mod catalog;
mod info;
mod render;
mod switch;
mod usage;
pub(crate) mod version;

use std::ffi::OsString;
use std::io::{self, Write};

use clap::{CommandFactory as _, Parser as _};
use service_kit::BuildInfo;

use crate::backend::Backend;
use crate::config::{Config, ConfigError};
use crate::refusal::Refusal;
use args::{Action, CatalogAction, Cli};

/// The configuration source: reads the configuration file, or says why it cannot be used.
pub type ConfigSource<'deps> = dyn Fn() -> Result<Config, ConfigError> + 'deps;

/// The backend factory: the backend for this operating system, built from the configuration. It
/// performs no I/O; the backend runs its tool through whatever runner the factory gave it.
pub type BackendFactory<'deps> =
    dyn Fn(&Config) -> Result<Box<dyn Backend + 'deps>, Refusal> + 'deps;

/// Everything [`run`] reaches outside itself for. There is no default and no production
/// constructor in the library: the binary's wiring builds the real one, and a test builds one from
/// fakes.
pub struct Deps<'deps> {
    /// Reads the configuration file. Only the commands that open a backend call it.
    pub config: &'deps ConfigSource<'deps>,
    /// Builds the backend from the configuration.
    pub backend: &'deps BackendFactory<'deps>,
    /// The build's version stamps, for `monmux version`.
    pub build: BuildInfo,
    /// Where reports go.
    pub stdout: &'deps mut dyn Write,
    /// Where errors, refusals and the `--unsafe-model` warning go.
    pub stderr: &'deps mut dyn Write,
}

/// How a run ended. The codes are part of the interface: a script tells "sent" from "declined"
/// from "failed" from "asked wrongly", and only [`Exit::Failed`] may leave the write status
/// unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// 0: the command was sent, a dry run printed its command, or a read-only command succeeded.
    Success,
    /// 1: the tool ran and failed, or the request could not be made (the configuration, an output
    /// that could not be written). Whether a write happened is stated in the message.
    Failed,
    /// 2: monmux refused. No DDC write was performed.
    Refused,
    /// 64 (`EX_USAGE`): the command line did not parse, or an argument names nothing. Nothing was
    /// opened, read or written.
    Usage,
}

impl Exit {
    /// The process exit code.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Success => 0,
            Self::Failed => 1,
            Self::Refused => 2,
            Self::Usage => 64,
        }
    }
}

/// Runs one invocation. `args` are the arguments without the program name.
pub fn run<I, T>(args: I, deps: Deps<'_>) -> Exit
where
    I: IntoIterator<Item = T>,
    T: Into<OsString>,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let typed: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let Deps {
        config,
        backend,
        build,
        stdout,
        stderr,
    } = deps;
    let cli = match Cli::try_parse_from(std::iter::once(OsString::from("monmux")).chain(args)) {
        Ok(cli) => cli,
        Err(error) => return usage::reject(&error, &typed, stdout, stderr),
    };
    let show_serial = cli.show_serial;
    let open = Open { config, backend };
    match cli.action {
        Action::Info(flags) => info::info(&open, flags.json, show_serial, stdout, stderr),
        Action::Doctor => info::doctor(&open, stdout, stderr),
        Action::Switch(request) => switch::switch(&open, &request, show_serial, stdout, stderr),
        Action::Catalog(CatalogAction::List(list)) => catalog::list(&list, stdout, stderr),
        Action::Catalog(CatalogAction::Show(show)) => catalog::show(&show, stdout, stderr),
        Action::Version(flags) => version::version(build, flags.json, stdout, stderr),
        Action::Completions(completions) => {
            let mut script = Vec::new();
            clap_complete::generate(
                completions.shell,
                &mut Cli::command(),
                "monmux",
                &mut script,
            );
            match stdout.write_all(&script) {
                Ok(()) => Exit::Success,
                Err(error) => report_write_failure(stderr, "the completion script", &error),
            }
        }
    }
}

/// The two factories, for the commands that open a backend.
struct Open<'deps> {
    config: &'deps ConfigSource<'deps>,
    backend: &'deps BackendFactory<'deps>,
}

/// Why a backend could not be opened.
enum OpenError {
    /// The configuration file cannot be used.
    Config(ConfigError),
    /// The backend refused: this operating system has none.
    Refused(Refusal),
}

impl<'deps> Open<'deps> {
    /// The configuration and the backend it selects.
    fn open(&self) -> Result<(Config, Box<dyn Backend + 'deps>), OpenError> {
        let config = (self.config)().map_err(OpenError::Config)?;
        let backend = (self.backend)(&config).map_err(OpenError::Refused)?;
        Ok((config, backend))
    }
}

/// Writes `Error: <message>` on stderr. A failure to write it has nowhere left to be reported.
fn error_line(stderr: &mut dyn Write, message: &str) {
    let _ = writeln!(stderr, "Error: {message}");
}

/// Reports that `what` could not be written to stdout: exit 1, because the request could not be
/// made in full.
fn report_write_failure(stderr: &mut dyn Write, what: &str, error: &io::Error) -> Exit {
    error_line(stderr, &format!("writing {what}: {error}"));
    Exit::Failed
}
