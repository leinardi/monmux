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

//! The real runner: the only code in monmux that starts a process.

use std::io;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::thread;

use monmux::backend::exec::{
    Execution, Exit, NO_EXEC_ENV, NotStarted, Runner, Started, execution_disabled,
};

/// Runs programs for real. It refuses to run anything in a test build or while `MONMUX_NO_EXEC`
/// is set, and checks that on every run rather than at construction, so no code path can hold a
/// runner built before the check.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, program: &Path, args: &[String]) -> Execution {
        if let Some(reason) =
            execution_disabled(cfg!(test), std::env::var_os(NO_EXEC_ENV).as_deref())
        {
            return Execution::NotStarted(NotStarted::Disabled(reason));
        }
        spawn(program, args)
    }
}

/// Starts `program` with `args`, no standard input, and waits for it, collecting its output.
///
/// Nothing after a successful spawn can panic or return "not started": a failed read of either
/// pipe, a reader thread that cannot start, and a failed wait all end as `Started` with the error
/// kept, because the program ran and may have written. (`Child::wait_with_output` is not used:
/// it panics on a failed pipe read.)
fn spawn(program: &Path, args: &[String]) -> Execution {
    if !program.is_absolute() {
        return Execution::NotStarted(NotStarted::NotAbsolute {
            program: program.to_path_buf(),
        });
    }
    #[expect(
        clippy::disallowed_methods,
        reason = "the one spawn site: the guard in SystemRunner::run is checked just before it"
    )]
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return Execution::NotStarted(NotStarted::SpawnFailed {
                program: program.to_path_buf(),
                message: error.to_string(),
            });
        }
    };
    // From here on the process ran: any failure leaves the write status unknown, never "nothing
    // was written".
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let (stdout, stderr) = thread::scope(|scope| {
        // stderr on its own thread, so a child filling one pipe while monmux blocks on the other
        // cannot deadlock.
        let stderr_reader = thread::Builder::new()
            .name("stderr".to_owned())
            .spawn_scoped(scope, move || read_all(stderr));
        let stdout = read_all(stdout);
        let stderr = match stderr_reader {
            Ok(reader) => reader
                .join()
                .unwrap_or_else(|_| PipeOutput::failed("the stderr reader panicked")),
            Err(error) => {
                PipeOutput::failed(&format!("the stderr reader could not start: {error}"))
            }
        };
        (stdout, stderr)
    });
    let (exit, wait_error) = match child.wait() {
        Ok(status) => (exit_of(status), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let io_error = [stdout.error, stderr.error, wait_error]
        .into_iter()
        .flatten()
        .reduce(|first, next| format!("{first}; {next}"));
    Execution::Started(Started {
        exit,
        io_error,
        stdout: String::from_utf8_lossy(&stdout.bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr.bytes).into_owned(),
    })
}

/// What was read from one pipe: every byte that arrived, and the error that stopped the read.
struct PipeOutput {
    bytes: Vec<u8>,
    error: Option<String>,
}

impl PipeOutput {
    /// Nothing read, because of `error`.
    fn failed(error: &str) -> Self {
        Self {
            bytes: Vec::new(),
            error: Some(error.to_owned()),
        }
    }
}

/// Reads `pipe` to its end; a missing pipe (never the case with `Stdio::piped`) reads as empty.
fn read_all(pipe: Option<impl io::Read>) -> PipeOutput {
    let mut bytes = Vec::new();
    let error = pipe.and_then(|mut pipe| {
        io::Read::read_to_end(&mut pipe, &mut bytes)
            .err()
            .map(|error| format!("reading the output: {error}"))
    });
    PipeOutput { bytes, error }
}

/// How a process ended: its exit code, or the signal that terminated it. `None` only for a status
/// that is neither, which Unix does not produce.
fn exit_of(status: ExitStatus) -> Option<Exit> {
    status
        .code()
        .map(Exit::Code)
        .or_else(|| status.signal().map(Exit::Signal))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use monmux::backend::exec::{Disabled, Execution, Exit, NotStarted, Runner};

    use super::{ExitStatus, ExitStatusExt, SystemRunner, exit_of, read_all};

    /// The guard is why a test can never switch a monitor by accident: asked to run something
    /// harmless, the real runner refuses because this is a test build. The test build is checked
    /// before the environment, so the refusal does not depend on `MONMUX_NO_EXEC`, set or unset.
    ///
    /// Go: `TestTheRealRunnerRefusesToRunInsideATest`
    #[test]
    fn the_real_runner_refuses_to_run_in_a_test_build() {
        assert_eq!(
            SystemRunner.run(Path::new("/bin/true"), &[]),
            Execution::NotStarted(NotStarted::Disabled(Disabled::TestBuild))
        );
    }

    /// A pipe that fails mid-read keeps what arrived and the error, and never panics.
    #[test]
    fn a_failed_read_is_kept_not_raised() {
        struct Broken(bool);
        impl std::io::Read for Broken {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                if self.0 {
                    return Err(std::io::Error::other("broken pipe"));
                }
                self.0 = true;
                buffer[..2].copy_from_slice(b"ok");
                Ok(2)
            }
        }
        let read = read_all(Some(Broken(false)));
        assert_eq!(read.bytes, b"ok");
        assert_eq!(
            read.error.as_deref(),
            Some("reading the output: broken pipe")
        );
        let missing = read_all(None::<Broken>);
        assert!(missing.bytes.is_empty() && missing.error.is_none());
    }

    /// A signal is a started run's end, never "did not start".
    #[test]
    fn a_signal_is_an_exit() {
        assert_eq!(exit_of(ExitStatus::from_raw(0)), Some(Exit::Code(0)));
        assert_eq!(exit_of(ExitStatus::from_raw(1 << 8)), Some(Exit::Code(1)));
        assert_eq!(exit_of(ExitStatus::from_raw(9)), Some(Exit::Signal(9)));
    }
}
