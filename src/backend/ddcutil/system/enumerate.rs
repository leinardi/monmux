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

//! Enumeration through sysfs, the bus lookup through `ddcutil detect`, the target check, and the
//! re-verification before a write.

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path};

use rustix::fs::{Access, access};

use super::{Connector, Ddcutil};
use crate::backend::ddcutil::detect::{
    DETECT_ARGS, DetectedBus, EDID_BLOCK_SIZE, bus_by_edid, is_bus, parse_detect,
};
use crate::backend::{Display, Status};
use crate::edid::{self, Identity};
use crate::refusal::{Reason, Refusal};

/// What a connector's status file says when a monitor is attached to it.
const CONNECTED: &str = "connected";

/// How the user gets access to the bus.
const I2C_GROUP_HINT: &str =
    "Add yourself to the i2c group (or install a udev rule granting access) and log in again.";

/// One connector as sysfs describes it.
struct Inspected {
    display: Display,
    /// The EDID block 0, when it parsed; and the bus, when sysfs names exactly one.
    connector: Option<Connector>,
}

impl Ddcutil<'_> {
    /// Lists the connected displays, the unwritable ones included, sorted by connector name, and
    /// remembers what a write to each would need. A connector sysfs names no bus for is looked up
    /// with the tool preflight resolved.
    pub(super) fn list(&self) -> Result<Vec<Display>, Refusal> {
        let tool = self.tool_path().ok();
        self.list_detecting(tool.as_deref())
    }

    /// [`Self::list`], looking a connector sysfs names no bus for up with `tool`, and leaving it
    /// unplaced without one. Doctor passes the path its own checks resolved, so its report does not
    /// depend on whether preflight ran; that path is used for this read-only lookup only, and a
    /// write still needs preflight's.
    pub(super) fn list_detecting(&self, tool: Option<&Path>) -> Result<Vec<Display>, Refusal> {
        let entries = fs::read_dir(&self.sysfs_root).map_err(|error| {
            Refusal::new(Reason::EnumerationFailed).with_detail(format!(
                "Could not read {}: {error}",
                self.sysfs_root.display()
            ))
        })?;
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort_unstable();
        let mut displays = Vec::with_capacity(names.len());
        let mut found = HashMap::new();
        let mut unlinked = Vec::new();
        for name in names {
            let directory = self.sysfs_root.join(&name);
            if !connected(&directory) {
                continue;
            }
            let inspected = inspect(&directory, &name);
            match inspected.connector {
                Some(connector) if inspected.display.writable => {
                    found.insert(name, connector);
                }
                Some(connector) => unlinked.push((displays.len(), connector)),
                None => {}
            }
            displays.push(inspected.display);
        }
        self.resolve_unlinked(tool, &mut displays, unlinked, &mut found);
        let statuses = displays
            .iter()
            .map(|display| (display.handle.clone(), display.status))
            .collect();
        displays.sort_by(|left, right| left.handle.cmp(&right.handle));
        let mut state = self.state();
        state.connectors = found;
        state.statuses = statuses;
        Ok(displays)
    }

    /// Asks ddcutil which bus carries a connector's exact EDID, for the connectors sysfs names no
    /// single bus for. A connector it cannot place stays unwritable, with status no-ddc-channel.
    fn resolve_unlinked(
        &self,
        tool: Option<&Path>,
        displays: &mut [Display],
        unlinked: Vec<(usize, Connector)>,
        found: &mut HashMap<String, Connector>,
    ) {
        if unlinked.is_empty() {
            return;
        }
        let Some(blocks) = tool.and_then(|path| self.detect_with(path)) else {
            return;
        };
        for (index, connector) in unlinked {
            let Some(display) = displays.get_mut(index) else {
                continue;
            };
            let Some(bus) = self.place_bus(&blocks, &connector.edid, &display.handle) else {
                continue;
            };
            display.writable = true;
            display.status = Status::Ok;
            found.insert(
                display.handle.clone(),
                Connector {
                    edid: connector.edid,
                    bus,
                    detected: true,
                },
            );
        }
    }

    /// Runs `ddcutil detect --verbose` and parses it. Nothing is concluded from a run that failed,
    /// or before preflight resolved the tool: the connectors it would have placed stay unwritable.
    fn detect(&self) -> Option<Vec<DetectedBus>> {
        self.detect_with(&self.tool_path().ok()?)
    }

    /// Runs `ddcutil detect --verbose` with the binary at `path` and parses it; `None` for a run
    /// that failed.
    fn detect_with(&self, path: &Path) -> Option<Vec<DetectedBus>> {
        let args = DETECT_ARGS.map(str::to_owned);
        let execution = self.runner.run(path, &args);
        execution
            .succeeded()
            .map(|started| parse_detect(&started.stdout))
    }

    /// The bus ddcutil reports for an EDID, once it has also been checked against sysfs: the bus has
    /// to belong to the same PCI device as the connector's card. ddcutil's own association is a
    /// second opinion; this one is the kernel's, and either disagreeing leaves the connector
    /// unplaced.
    fn place_bus(&self, blocks: &[DetectedBus], edid: &[u8], name: &str) -> Option<String> {
        let bus = bus_by_edid(blocks, edid, name).filter(|bus| is_bus(bus))?;
        let connector = fs::canonicalize(self.sysfs_root.join(name)).ok()?;
        let connector = connector.to_str()?;
        let (device, _) = connector.split_once("/drm/")?;
        let bus_path = fs::canonicalize(self.i2c_root.join(bus)).ok()?;
        let device = Path::new(device);
        (bus_path.starts_with(device) && bus_path != device).then(|| bus.to_owned())
    }

    /// Whether this display's I²C bus can be opened for reading and writing right now. It is about
    /// the target rather than the tool: ddcutil can be perfectly installed and still be unable to
    /// reach this monitor. access(2) answers without opening anything.
    pub(super) fn reachable(&self, display: &Display) -> Result<(), Refusal> {
        let connector = self.connector_for(display)?;
        let device = self.dev_root.join(&connector.bus);
        let refuse = |detail: String| {
            Refusal::new(Reason::TargetNotReady)
                .with_detail(detail)
                .with_detected(vec![display.identity.clone()])
        };
        fs::metadata(&device)
            .map_err(|error| refuse(format!("{} is not available: {error}", device.display())))?;
        access(&device, Access::READ_OK | Access::WRITE_OK).map_err(|_| {
            refuse(format!(
                "{} cannot be opened for reading and writing. {I2C_GROUP_HINT}",
                device.display()
            ))
        })
    }

    /// Re-reads the connector immediately before a write. If its EDID or its bus differs by a single
    /// byte from what enumeration saw, the display is not the one that was identified and nothing
    /// is sent. A bus that came from ddcutil is looked up again the same way, rather than trusted
    /// from the earlier run.
    pub(super) fn reverify(&self, display: &Display, known: &Connector) -> Result<(), Refusal> {
        let changed = |detail: String| {
            Refusal::new(Reason::IdentityChanged)
                .with_detail(detail)
                .with_detected(vec![display.identity.clone()])
        };
        let directory = self.sysfs_root.join(&display.handle);
        let Some(block) = block_zero(&directory) else {
            return Err(changed(format!(
                "The EDID of {} could no longer be read.",
                display.label
            )));
        };
        if block != known.edid {
            return Err(changed(format!(
                "The EDID of {} changed since it was identified.",
                display.label
            )));
        }
        let Some(bus) = self.current_bus(&directory, &display.handle, known) else {
            return Err(changed(format!(
                "The DDC channel of {} disappeared since it was identified.",
                display.label
            )));
        };
        if bus != known.bus {
            return Err(changed(format!(
                "Display {} moved from {} to {bus}.",
                display.label, known.bus
            )));
        }
        Ok(())
    }

    /// The bus a connector is on now, found the way enumeration found it: through sysfs, or through
    /// ddcutil when sysfs did not name the bus.
    fn current_bus(&self, directory: &Path, name: &str, known: &Connector) -> Option<String> {
        if !known.detected {
            return read_bus(directory);
        }
        let blocks = self.detect()?;
        self.place_bus(&blocks, &known.edid, name)
    }
}

/// Whether a sysfs entry is a DRM connector with a monitor attached. Anything without a readable
/// status file is not one.
fn connected(directory: &Path) -> bool {
    fs::read_to_string(directory.join("status")).is_ok_and(|status| status.trim() == CONNECTED)
}

/// The EDID block 0 of a connector; `None` when it cannot be read or is shorter than a block.
fn block_zero(directory: &Path) -> Option<Vec<u8>> {
    let mut raw = fs::read(directory.join("edid")).ok()?;
    if raw.len() < EDID_BLOCK_SIZE {
        return None;
    }
    raw.truncate(EDID_BLOCK_SIZE);
    Some(raw)
}

/// Reads one connector. A display whose EDID will not parse, or which exposes no DDC channel, comes
/// back unwritable with the reason in its status. One with a good EDID but no single sysfs bus also
/// keeps that EDID, so the caller can look its bus up with ddcutil instead.
fn inspect(directory: &Path, name: &str) -> Inspected {
    let mut display = Display {
        identity: Identity::default(),
        handle: name.to_owned(),
        handle_private: false,
        label: name.to_owned(),
        writable: false,
        status: Status::EdidUnreadable,
    };
    let Some(identity) = block_zero(directory)
        .and_then(|block| edid::parse(&block).ok().map(|identity| (identity, block)))
    else {
        return Inspected {
            display,
            connector: None,
        };
    };
    let (identity, edid) = identity;
    display.identity = identity;
    let bus = read_bus(directory);
    display.writable = bus.is_some();
    display.status = if bus.is_some() {
        Status::Ok
    } else {
        Status::NoDdcChannel
    };
    Inspected {
        display,
        connector: Some(Connector {
            edid,
            bus: bus.unwrap_or_default(),
            detected: false,
        }),
    }
}

/// The connector's I²C bus, preferring its own adapter: on amdgpu DisplayPort the ddc link can
/// point to the GPU's hardware I²C bus while DDC travels through the AUX adapter registered directly
/// under the connector. More than one adapter of its own names no single bus; with none, the ddc
/// link is read, and it has to point at an I²C bus.
fn read_bus(directory: &Path) -> Option<String> {
    let mut adapters = fs::read_dir(directory)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_bus(name));
    match (adapters.next(), adapters.next()) {
        (Some(_), Some(_)) => return None,
        (Some(adapter), None) => return Some(adapter),
        (None, _) => {}
    }
    let target = fs::read_link(directory.join("ddc")).ok()?;
    last_name(&target).filter(|bus| is_bus(bus))
}

/// The last component of a link target, as the kernel's `ddc` link names its bus.
fn last_name(target: &Path) -> Option<String> {
    match target.components().next_back()? {
        Component::Normal(name) => name.to_str().map(str::to_owned),
        Component::RootDir | Component::CurDir | Component::ParentDir | Component::Prefix(_) => {
            None
        }
    }
}
