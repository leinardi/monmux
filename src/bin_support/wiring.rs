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

//! The production wiring: the one place the real configuration file, the real backend with the
//! real runner, the process's environment and its streams are put together and handed to
//! [`monmux::cli::run`]. Binary-only, like the runner: the library has no production dependency
//! factory, so nothing that links it can reach a process.

use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::PathBuf;

use monmux::backend::select::{self, Options};
use monmux::cli::{self, Deps, Exit};
use monmux::config::{self, Config};
use service_kit::{BuildInfo, Defaults, EmptyStamp, buildinfo};

use super::system_runner::SystemRunner;

/// The build's stamps, read at compile time from `MONMUX_VERSION`, `MONMUX_COMMIT` and
/// `MONMUX_DATE` (make-common's `RUST_STAMP_PREFIX`); `dev`, `none` and `unknown` when the build
/// set none, as the Go binary reported.
const BUILD: BuildInfo = buildinfo!(
    "MONMUX",
    Defaults {
        version: "dev",
        commit: "none",
        date: "unknown",
        empty: EmptyStamp::Kept,
    },
);

/// Runs monmux for real with `args`, the arguments without the program name.
pub fn run(args: impl IntoIterator<Item = OsString>) -> Exit {
    let runner = SystemRunner;
    let env = |name: &str| std::env::var_os(name);
    // What a relative XDG_CONFIG_HOME or HOME resolves against, as 0.x resolved it: only to find a
    // file 0.x read there. Without a current directory, "." leaves that to the operating system.
    let working_directory = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let load = || config::load(env, &working_directory);
    let open = |configured: &Config| {
        select::select(
            &runner,
            Options {
                ddcutil_path: configured.ddcutil_path.clone(),
                m1ddc_path: configured.m1ddc_path.clone(),
                search_path: env("PATH"),
            },
        )
    };
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    let exit = cli::run(
        args,
        Deps {
            config: &load,
            backend: &open,
            build: BUILD,
            stdout: &mut stdout,
            stderr: &mut stderr,
        },
    );
    // What could not be flushed was not printed: the run did not do all it was asked to.
    match stdout.flush() {
        Ok(()) => exit,
        Err(error) => {
            let _ = writeln!(stderr, "Error: writing the output: {error}");
            Exit::Failed
        }
    }
}
