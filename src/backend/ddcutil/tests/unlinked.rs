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

//! The connector with no ddc link: the layout ema987 reported from an RTX 5080 on the NVIDIA
//! proprietary driver. Its card and its I²C buses belong to the same PCI device, and an AMD iGPU's
//! buses sit under another one.

use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::DETECT_NVIDIA;
use super::world::{HELP_OUTPUT, VERSION_OUTPUT, World, printed};
use crate::backend::ddcutil::{Ddcutil, Options};
use crate::backend::exec::{Execution, RecordingRunner, Rule};
use crate::backend::tests::{LG_EDID, lg_operation, mkdir, write};
use crate::backend::{Backend, Display, ExecuteError, Status};
use crate::refusal::Reason;

const NVIDIA_DEVICE: &str = "devices/pci0000:00/0000:00:01.1/0000:01:00.0";
const AMD_DEVICE: &str = "devices/pci0000:00/0000:00:08.1/0000:79:00.0";
const NVIDIA_CONNECTOR: &str = "card2-HDMI-A-2";
const NVIDIA_BUS: &str = "i2c-9";
const DETECT_COMMAND: &str = "detect --verbose";
const DETECTED_DETAIL: &str = "ok (bus i2c-9 found by ddcutil detect)";

/// A system with one NVIDIA connector and no ddc link.
struct Unlinked {
    /// Kept so the tree outlives the test.
    _root: TempDir,
    base: PathBuf,
    runner: RecordingRunner,
}

impl Unlinked {
    /// That system, its bus under `bus_device`. `detects` are what successive `ddcutil detect
    /// --verbose` runs print, in order, the last one answering every later run; with none, detect
    /// fails.
    fn new(bus_device: &str, detects: &[String]) -> Self {
        let root = tempfile::tempdir().expect("a scratch directory");
        let base = std::fs::canonicalize(root.path()).expect("a resolvable scratch directory");
        let connector = base
            .join(NVIDIA_DEVICE)
            .join("drm/card2")
            .join(NVIDIA_CONNECTOR);
        mkdir(&connector);
        write(&connector.join("status"), b"connected\n", 0o644);
        write(&connector.join("edid"), LG_EDID, 0o644);
        link(&connector, &base.join("class/drm").join(NVIDIA_CONNECTOR));
        let bus = base.join(bus_device).join(NVIDIA_BUS);
        mkdir(&bus);
        link(&bus, &base.join("bus/i2c/devices").join(NVIDIA_BUS));
        mkdir(&base.join("dev"));
        write(&base.join("dev").join(NVIDIA_BUS), b"", 0o600);
        mkdir(&base.join("bin"));
        write(&base.join("bin/ddcutil"), b"#!/bin/false\n", 0o755);
        let mut rules = vec![
            Rule::new("--version", printed(VERSION_OUTPUT)),
            Rule::new("--help", printed(HELP_OUTPUT)),
        ];
        match detects.split_last() {
            None => rules.push(Rule::new(DETECT_COMMAND, Execution::exited(1, "", "boom"))),
            Some((last, earlier)) => {
                rules.extend(
                    earlier
                        .iter()
                        .map(|output| Rule::new(DETECT_COMMAND, printed(output)).times(1)),
                );
                rules.push(Rule::new(DETECT_COMMAND, printed(last)));
            }
        }
        rules.push(Rule::new("setvcp", printed("")));
        Self {
            _root: root,
            base,
            runner: RecordingRunner::new(rules),
        }
    }

    /// The NVIDIA connector's directory.
    fn connector(&self) -> PathBuf {
        self.base
            .join(NVIDIA_DEVICE)
            .join("drm/card2")
            .join(NVIDIA_CONNECTOR)
    }

    /// The backend over this system.
    fn backend(&self) -> Ddcutil<'_> {
        Ddcutil::new(
            &self.runner,
            Options {
                path: Some(self.base.join("bin/ddcutil")),
                search_path: None,
                sysfs_root: self.base.join("class/drm"),
                dev_root: self.base.join("dev"),
            },
        )
    }

    /// Another bus under the NVIDIA device, as a second adapter of the same card shows it.
    fn add_bus(&self, name: &str) {
        let bus = self.base.join(NVIDIA_DEVICE).join(name);
        mkdir(&bus);
        link(&bus, &self.base.join("bus/i2c/devices").join(name));
        write(&self.base.join("dev").join(name), b"", 0o600);
    }

    /// Whether anything that could switch an input was run.
    fn wrote(&self) -> bool {
        self.runner
            .lines()
            .iter()
            .any(|line| line.contains("setvcp"))
    }
}

/// Makes a symlink, creating its directory.
fn link(target: &Path, name: &Path) {
    mkdir(name.parent().expect("a directory"));
    std::os::unix::fs::symlink(target, name).expect("a symlink");
}

/// Runs preflight and enumeration.
fn enumerate(backend: &Ddcutil<'_>) -> Display {
    backend.preflight().expect("preflight accepts the system");
    let mut displays = backend.enumerate().expect("enumeration succeeds");
    assert_eq!(displays.len(), 1);
    displays.remove(0)
}

/// The capture, as the only detect answer.
fn capture() -> Vec<String> {
    vec![DETECT_NVIDIA.to_owned()]
}

/// A connector with no ddc link is placed on the one bus ddcutil reports with exactly its EDID,
/// and switched like any other: selected by that EDID, after the bus is looked up again.
///
/// Go: `TestAConnectorWithoutADDCLinkIsPlacedByItsEDID`
#[test]
fn a_connector_without_a_ddc_link_is_placed_by_its_edid() {
    let world = Unlinked::new(NVIDIA_DEVICE, &capture());
    let backend = world.backend();
    let display = enumerate(&backend);
    assert!(display.writable);
    assert_eq!(display.status, Status::Ok);
    backend.ready(&display).expect("the bus is reachable");
    let command = backend.plan(&display, lg_operation()).expect("a plan");
    assert_eq!(
        &command.args[2..],
        [
            "setvcp",
            "0xF4",
            "0xD1",
            "--i2c-source-addr=0x50",
            "--noverify"
        ]
    );
    let before = world.runner.lines().len();
    backend.execute(&display, lg_operation()).expect("a switch");
    let ran = &world.runner.lines()[before..];
    assert_eq!(ran.len(), 2, "{ran:?}");
    assert!(ran[0].contains(DETECT_COMMAND), "{ran:?}");
    assert_eq!(ran[1], command.render(true));
}

/// A connector with more than one I²C adapter of its own names no single bus in sysfs, so it is
/// placed by its EDID through ddcutil, never by its ddc link.
///
/// Go: `TestAmbiguousConnectorLocalBusesArePlacedByDetect`
#[test]
fn ambiguous_connector_local_buses_are_placed_by_detect() {
    let world = Unlinked::new(NVIDIA_DEVICE, &capture());
    mkdir(&world.connector().join("i2c-3"));
    mkdir(&world.connector().join("i2c-4"));
    let backend = world.backend();
    let display = enumerate(&backend);
    assert!(display.writable);
    assert_eq!(display.status, Status::Ok);
    backend.ready(&display).expect("the bus is reachable");
    assert!(
        backend
            .doctor()
            .iter()
            .any(|check| check.detail == DETECTED_DETAIL)
    );
}

/// Doctor says where the bus came from, because that is the first thing to know if a switch then
/// misbehaves.
///
/// Go: `TestDoctorSaysTheBusCameFromDDCUtil`
#[test]
fn doctor_says_the_bus_came_from_ddcutil() {
    let world = Unlinked::new(NVIDIA_DEVICE, &capture());
    let backend = world.backend();
    enumerate(&backend);
    let check = backend
        .doctor()
        .into_iter()
        .find(|check| check.name == NVIDIA_CONNECTOR)
        .expect("doctor reports the connector");
    assert!(check.ok);
    assert_eq!(check.detail, DETECTED_DETAIL);
}

/// Doctor on a backend preflight never ran looks the bus up with the path its own checks resolved,
/// so it reports what it reports after preflight; the path stays doctor's, and a write still needs
/// preflight.
///
/// Rust only: Go's doctor looks the bus up only after preflight.
#[test]
fn doctor_without_preflight_looks_the_bus_up_with_its_own_checked_path() {
    let world = Unlinked::new(NVIDIA_DEVICE, &capture());
    let backend = world.backend();
    let check = backend
        .doctor()
        .into_iter()
        .find(|check| check.name == NVIDIA_CONNECTOR)
        .expect("doctor reports the connector");
    assert!(check.ok, "{check:?}");
    assert_eq!(check.detail, DETECTED_DETAIL);
    assert!(
        world
            .runner
            .lines()
            .iter()
            .any(|line| line.contains(DETECT_COMMAND)),
        "{:?}",
        world.runner.lines()
    );
    let display = backend.enumerate().expect("enumeration succeeds").remove(0);
    let refusal = backend
        .plan(&display, lg_operation())
        .expect_err("no write path before preflight");
    assert_eq!(refusal.reason, Reason::BackendNotReady);
    assert!(!world.wrote());
}

/// Every way the lookup can fail leaves the connector as it was before the fallback existed:
/// listed, unwritable, no-ddc-channel.
///
/// Go: `TestAnUnplacedConnectorStaysUnwritable`
#[test]
fn an_unplaced_connector_stays_unwritable() {
    let twice = format!(
        "{DETECT_NVIDIA}{}",
        DETECT_NVIDIA.replacen("/dev/i2c-9", "/dev/i2c-8", 1)
    );
    let cases = [
        ("ddcutil cannot run detect", NVIDIA_DEVICE, Vec::new()),
        (
            "the EDID is on no bus",
            NVIDIA_DEVICE,
            vec![DETECT_NVIDIA.replacen("+0010   0c", "+0010   0d", 1)],
        ),
        ("the EDID is on two buses", NVIDIA_DEVICE, vec![twice]),
        (
            "ddcutil names another connector",
            NVIDIA_DEVICE,
            vec![DETECT_NVIDIA.replace(NVIDIA_CONNECTOR, "card2-HDMI-A-1")],
        ),
        ("the bus belongs to another device", AMD_DEVICE, capture()),
    ];
    for (name, device, detects) in cases {
        let world = Unlinked::new(device, &detects);
        let display = enumerate(&world.backend());
        assert!(!display.writable, "{name}");
        assert_eq!(display.status, Status::NoDdcChannel, "{name}");
    }
}

/// The bus is looked up again just before the write. A display ddcutil no longer places, or
/// places on another bus, is refused with nothing sent.
///
/// Go: `TestExecuteRefusesWhenTheLookupChanged`
#[test]
fn execute_refuses_when_the_lookup_changed() {
    for (name, later, want) in [
        (
            "the display moved to another bus",
            DETECT_NVIDIA.replacen("/dev/i2c-9", "/dev/i2c-8", 1),
            "moved from i2c-9 to i2c-8",
        ),
        (
            "the display is gone",
            "No displays found.\n".to_owned(),
            "disappeared",
        ),
    ] {
        let world = Unlinked::new(NVIDIA_DEVICE, &[DETECT_NVIDIA.to_owned(), later]);
        // The bus it moved to exists under the same card, so only the bus comparison refuses.
        world.add_bus("i2c-8");
        let backend = world.backend();
        let display = enumerate(&backend);
        let result = backend.execute(&display, lg_operation());
        let Err(ExecuteError::Refused(refusal)) = result else {
            panic!("{name}: want a refusal, got {result:?}");
        };
        assert_eq!(refusal.reason, Reason::IdentityChanged, "{name}");
        let detail = refusal.detail.unwrap_or_default();
        assert!(detail.contains(want), "{name}: {detail}");
        assert!(!world.wrote(), "{name}");
    }
}

/// A connector with its ddc link never runs detect: the fallback costs nothing on a system that
/// does not need it.
///
/// Go: `TestALinkedConnectorNeverRunsDetect`
#[test]
fn a_linked_connector_never_runs_detect() {
    let world = World::new();
    super::world::ready(&world.backend());
    assert!(
        !world
            .runner
            .lines()
            .iter()
            .any(|line| line.contains(DETECT_COMMAND))
    );
}
