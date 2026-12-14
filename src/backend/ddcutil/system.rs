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

//! The ddcutil backend proper: the state it keeps between calls, the planner and the write.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::NAME;
use super::arguments::arguments;
use crate::backend::exec::Runner;
use crate::backend::{
    Backend, Check, Command, Display, ExecuteError, Status, execution_outcome, validate_operation,
};
use crate::catalog::{Mechanism, Operation};
use crate::edid;
use crate::refusal::{Reason, Refusal};

mod doctor;
mod enumerate;
mod preflight;

/// Every mechanism this backend performs. A model whose mechanism is not here is refused with
/// invalid-operation; there is no fallback to another mechanism, another VCP code or another value.
const IMPLEMENTED: [Mechanism; 2] = [Mechanism::LgAltInput, Mechanism::InputSource];

/// Where the kernel exposes DRM connectors.
const SYSFS_ROOT: &str = "/sys/class/drm";
/// Where the I²C device nodes live.
const DEV_ROOT: &str = "/dev";

/// How the backend is set up. [`Options::default`] talks to the real system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The ddcutil binary, from the `ddcutil_path` configuration key, instead of a PATH lookup.
    pub path: Option<PathBuf>,
    /// The value of PATH that `ddcutil` is looked up in when no path is configured.
    pub search_path: Option<OsString>,
    /// The DRM connectors, `/sys/class/drm`. Tests point it at a tree of their own.
    pub sysfs_root: PathBuf,
    /// The I²C device nodes, `/dev`. Tests point it at a tree of their own.
    pub dev_root: PathBuf,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            path: None,
            search_path: None,
            sysfs_root: PathBuf::from(SYSFS_ROOT),
            dev_root: PathBuf::from(DEV_ROOT),
        }
    }
}

/// What enumeration learned about one display and kept to itself: the EDID block 0 and the I²C bus.
/// The EDID is private data, and the bus is only meaningful together with it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Connector {
    edid: Vec<u8>,
    bus: String,
    /// The bus came from `ddcutil detect` because sysfs named none, so the re-check before a write
    /// looks it up the same way.
    detected: bool,
}

/// What the backend learned between calls.
#[derive(Debug, Default)]
struct State {
    /// The tool path preflight resolved.
    path: Option<PathBuf>,
    /// The writable connectors, by handle.
    connectors: HashMap<String, Connector>,
    /// The status of every connector enumeration saw, by handle, so a refusal can tell "never
    /// seen" from "seen and not writable".
    statuses: HashMap<String, Status>,
}

/// The ddcutil backend.
pub struct Ddcutil<'runner> {
    runner: &'runner dyn Runner,
    configured: Option<PathBuf>,
    search_path: Option<OsString>,
    sysfs_root: PathBuf,
    dev_root: PathBuf,
    /// Where the kernel lists the I²C buses, each a link into the device tree saying which device
    /// the bus belongs to: `/sys/bus/i2c/devices`, derived from the sysfs root so a test's fake
    /// sysfs stays one tree.
    i2c_root: PathBuf,
    state: Mutex<State>,
}

impl<'runner> Ddcutil<'runner> {
    /// A ddcutil backend running its tool through `runner`. It performs no I/O: preflight does.
    #[must_use]
    pub fn new(runner: &'runner dyn Runner, options: Options) -> Self {
        let i2c_root = options
            .sysfs_root
            .parent()
            .and_then(Path::parent)
            .map_or_else(|| options.sysfs_root.join("../.."), Path::to_path_buf)
            .join("bus/i2c/devices");
        Self {
            runner,
            configured: options.path,
            search_path: options.search_path,
            sysfs_root: options.sysfs_root,
            dev_root: options.dev_root,
            i2c_root,
            state: Mutex::new(State::default()),
        }
    }

    /// The state; a panic while holding it left nothing half-written worth refusing over.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The tool path and what enumeration learned about the display, refusing if either is missing:
    /// what the write paths need.
    fn known(&self, display: &Display) -> Result<(Connector, PathBuf), Refusal> {
        let path = self.tool_path()?;
        let connector = self.connector_for(display)?;
        Ok((connector, path))
    }

    /// The path preflight resolved.
    fn tool_path(&self) -> Result<PathBuf, Refusal> {
        self.state().path.clone().ok_or_else(|| {
            Refusal::new(Reason::BackendNotReady)
                .with_detail("ddcutil has not been checked yet; preflight must run first.")
        })
    }

    /// What enumeration learned about a display. The record is kept by handle and replaced by
    /// every enumeration, so a `Display` from an earlier listing can find a record of another
    /// monitor on its connector: the record's EDID must parse to the identity the display carries,
    /// or the display is not the one the record describes and is refused as identity-changed.
    fn connector_for(&self, display: &Display) -> Result<Connector, Refusal> {
        let state = self.state();
        if let Some(connector) = state.connectors.get(&display.handle) {
            if edid::parse(&connector.edid).ok().as_ref() != Some(&display.identity) {
                return Err(Refusal::new(Reason::IdentityChanged)
                    .with_detail(format!(
                        "Display {} is not the monitor the last enumeration found on it.",
                        display.label
                    ))
                    .with_detected(vec![display.identity.clone()]));
            }
            return Ok(connector.clone());
        }
        let detail = match state.statuses.get(&display.handle) {
            Some(status) => format!(
                "Display {} was enumerated but cannot be written to (status: {status}).",
                display.label
            ),
            None => format!(
                "Display {} was not enumerated by this backend.",
                display.label
            ),
        };
        Err(Refusal::new(Reason::TargetNotReady)
            .with_detail(detail)
            .with_detected(vec![display.identity.clone()]))
    }
}

impl Backend for Ddcutil<'_> {
    fn name(&self) -> &str {
        NAME
    }

    fn preflight(&self) -> Result<(), Refusal> {
        self.check_tool()
    }

    fn enumerate(&self) -> Result<Vec<Display>, Refusal> {
        self.list()
    }

    fn ready(&self, display: &Display) -> Result<(), Refusal> {
        self.reachable(display)
    }

    fn plan(&self, display: &Display, operation: Operation) -> Result<Command, Refusal> {
        validate_operation(operation, &IMPLEMENTED)?;
        let (connector, path) = self.known(display)?;
        Ok(plan(&path, &connector, operation))
    }

    fn execute(&self, display: &Display, operation: Operation) -> Result<(), ExecuteError> {
        validate_operation(operation, &IMPLEMENTED)?;
        let (connector, path) = self.known(display)?;
        self.reverify(display, &connector)?;
        let command = plan(&path, &connector, operation);
        execution_outcome(NAME, display, self.runner.run(&command.path, &command.args))
    }

    fn doctor(&self) -> Vec<Check> {
        self.diagnose()
    }
}

/// The invocation, built in one place: [`Backend::plan`] and [`Backend::execute`] both go through
/// it, which is what makes `--dry-run`'s output the same thing a real run performs.
///
/// The display is selected by its full EDID rather than by its bus: ddcutil then refuses on its
/// own if the monitor on that bus is no longer this one.
fn plan(path: &Path, connector: &Connector, operation: Operation) -> Command {
    let mut args = vec!["--edid".to_owned(), hex(&connector.edid)];
    args.extend(arguments(operation.mechanism(), operation.value()));
    Command {
        path: path.to_path_buf(),
        args,
        // The EDID hex identifies the physical unit, serial included.
        redact: vec![1],
    }
}

/// Bytes as lowercase hex, the form `--edid` takes.
fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}
