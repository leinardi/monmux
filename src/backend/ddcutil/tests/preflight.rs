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

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use super::world::{BUS, CONNECTOR, HELP_OUTPUT, VERSION_OUTPUT, World, printed, ready};
use crate::backend::exec::{RecordingRunner, Rule};
use crate::backend::tests::{LG_EDID, chmod, lg_operation, mkdir, write};
use crate::backend::{Backend, Check, Status};
use crate::refusal::{Reason, Refusal};

/// The checks doctor reported, by name.
fn by_name(checks: Vec<Check>) -> HashMap<String, Check> {
    checks
        .into_iter()
        .map(|check| (check.name.clone(), check))
        .collect()
}

/// Go: `TestPreflightAcceptsATrustedRecentDdcutil`
#[test]
fn preflight_accepts_a_trusted_recent_ddcutil() {
    let world = World::new();
    world.backend().preflight().expect("a good system");
    // Both probes are read-only.
    let lines = world.runner.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].ends_with(" --version") && lines[1].ends_with(" --help"));
    assert!(!world.wrote());
}

/// The refusal preflight gives with the runner and path a case arranges.
fn preflight_refusal(runner: &RecordingRunner, world: &World, path: Option<PathBuf>) -> Refusal {
    world
        .backend_with(runner, path)
        .preflight()
        .expect_err("a refusal")
}

/// A runner whose ddcutil reports `version` and `help`.
fn probes(version: &str, help: &str) -> RecordingRunner {
    RecordingRunner::new(vec![
        Rule::new("--version", printed(version)),
        Rule::new("--help", printed(help)),
    ])
}

/// How a refusal case arranges the system: the runner and the configured path to preflight with.
type Arrange = fn(&World) -> (RecordingRunner, Option<PathBuf>);

/// Go: `TestPreflightRefusals`
#[test]
fn preflight_refusals() {
    let cases: [(&str, Arrange, &str); 9] = [
        (
            "version below the floor",
            |world| {
                (
                    probes("ddcutil 2.1.4\n", HELP_OUTPUT),
                    Some(world.binary.clone()),
                )
            },
            "older than the required 2.2",
        ),
        (
            "unreadable version",
            |world| (probes("ddcutil\n", HELP_OUTPUT), Some(world.binary.clone())),
            "version number",
        ),
        (
            "missing capability",
            |world| {
                (
                    probes(VERSION_OUTPUT, "  --noverify\n"),
                    Some(world.binary.clone()),
                )
            },
            "--i2c-source-addr",
        ),
        (
            "binary anyone can rewrite",
            |world| {
                chmod(&world.binary, 0o777);
                (good(), Some(world.binary.clone()))
            },
            "group- or world-writable",
        ),
        (
            "binary in a directory anyone can rewrite",
            |world| {
                chmod(world.binary.parent().expect("a directory"), 0o777);
                (good(), Some(world.binary.clone()))
            },
            "group- or world-writable",
        ),
        (
            "symlink into a directory anyone can rewrite",
            |world| {
                let exposed = world.sysfs.with_file_name("exposed");
                mkdir(&exposed);
                let target = exposed.join("ddcutil");
                write(&target, b"#!/bin/false\n", 0o755);
                chmod(&exposed, 0o777);
                let link = world.binary.with_file_name("linked-ddcutil");
                std::os::unix::fs::symlink(&target, &link).expect("a symlink");
                (good(), Some(link))
            },
            "group- or world-writable",
        ),
        (
            "configured path is not absolute",
            |_| (good(), Some(PathBuf::from("bin/ddcutil"))),
            "must be an absolute path",
        ),
        (
            "configured path is a directory",
            |world| (good(), world.binary.parent().map(PathBuf::from)),
            "not a regular file",
        ),
        (
            "configured path does not exist",
            |world| (good(), Some(world.sysfs.join("nowhere").join("ddcutil"))),
            "cannot be inspected",
        ),
    ];
    for (name, arrange, detail) in cases {
        let world = World::new();
        let (runner, path) = arrange(&world);
        let refused = preflight_refusal(&runner, &world, path);
        assert_eq!(refused.reason, Reason::BackendNotReady, "{name}");
        assert!(
            refused
                .detail
                .as_deref()
                .unwrap_or_default()
                .contains(detail),
            "{name}: {refused:?}"
        );
    }
}

/// A runner for a good ddcutil.
fn good() -> RecordingRunner {
    probes(VERSION_OUTPUT, HELP_OUTPUT)
}

/// A probe that does not complete is a tool that is not ready, never one that is.
#[test]
fn a_probe_that_fails_is_a_refusal() {
    let world = World::new();
    let runner = RecordingRunner::new(vec![Rule::new(
        "--version",
        crate::backend::exec::Execution::exited(1, "", "boom"),
    )]);
    let refused = preflight_refusal(&runner, &world, Some(world.binary.clone()));
    assert_eq!(refused.reason, Reason::BackendNotReady);
    assert!(
        refused
            .detail
            .as_deref()
            .unwrap_or_default()
            .ends_with("--version failed: exited with status 1"),
        "{refused:?}"
    );
}

/// Go: `TestEnumerateReportsWhatItCannotWriteTo`
#[test]
fn enumerate_reports_what_it_cannot_write_to() {
    let world = World::new();
    // A connector with no ddc link, one whose EDID will not parse, and a disconnected one that
    // must not appear at all.
    world.add_display("card1-DP-2", None, LG_EDID);
    world.add_display("card1-HDMI-A-1", Some(BUS), b"not an edid");
    world.add_disconnected("card1-DP-3");
    let displays = ready(&world.backend());
    let seen: Vec<(&str, bool, Status, bool)> = displays
        .iter()
        .map(|display| {
            (
                display.handle.as_str(),
                display.writable,
                display.status,
                display.handle_private,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (CONNECTOR, true, Status::Ok, false),
            ("card1-DP-2", false, Status::NoDdcChannel, false),
            ("card1-HDMI-A-1", false, Status::EdidUnreadable, false),
        ]
    );
}

/// Go: `TestEnumerateFailsLoudlyWhenSysfsIsMissing`
#[test]
fn enumerate_fails_loudly_when_sysfs_is_missing() {
    let world = World::new();
    let backend = crate::backend::ddcutil::Ddcutil::new(
        &world.runner,
        crate::backend::ddcutil::Options {
            path: Some(world.binary.clone()),
            search_path: None,
            sysfs_root: world.sysfs.join("nowhere"),
            dev_root: world.dev.clone(),
        },
    );
    assert_eq!(
        backend.enumerate().map_err(|refusal| refusal.reason),
        Err(Reason::EnumerationFailed)
    );
}

/// Go: `TestReadyRefusesWhenTheBusIsMissing`
#[test]
fn ready_refuses_when_the_bus_is_missing() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    fs::remove_file(world.dev.join(BUS)).expect("the bus removed");
    assert_eq!(
        backend
            .ready(&displays[0])
            .map_err(|refusal| refusal.reason),
        Err(Reason::TargetNotReady)
    );
}

/// Go: `TestReadyRefusesWhenTheBusCannotBeOpened`
#[test]
fn ready_refuses_when_the_bus_cannot_be_opened() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    let bus = world.dev.join(BUS);
    chmod(&bus, 0o000);
    if fs::File::open(&bus).is_ok() {
        // Root can open anything, so this check proves nothing here.
        return;
    }
    let refused = backend.ready(&displays[0]).expect_err("an unopenable bus");
    assert_eq!(refused.reason, Reason::TargetNotReady);
    assert!(
        refused
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("i2c group"),
        "{refused:?}"
    );
}

/// Go: `TestReadyAcceptsAnOpenableBus`
#[test]
fn ready_accepts_an_openable_bus() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    assert_eq!(backend.ready(&displays[0]), Ok(()));
}

/// Go: `TestDoctorReportsThePathAndFingerprintWithoutWriting`
#[test]
fn doctor_reports_the_path_and_fingerprint_without_writing() {
    let world = World::new();
    let checks = by_name(world.backend().doctor());
    let binary = &checks["ddcutil binary"];
    assert!(binary.ok);
    assert_eq!(binary.detail, world.binary.display().to_string());
    assert_eq!(checks["ddcutil sha256"].detail.len(), 64);
    assert!(checks["ddcutil version"].ok && checks["ddcutil options"].ok);
    assert!(checks[CONNECTOR].ok, "{:?}", checks[CONNECTOR]);
    assert!(!world.wrote());
}

/// The most likely diagnostic scenario is a missing or unusable ddcutil, and the user needs to be
/// told which. A doctor that only says "refused" is useless.
///
/// Go: `TestDoctorNamesWhatFailedAndKeepsGoing`
#[test]
fn doctor_names_what_failed_and_keeps_going() {
    let world = World::new();
    let backend = world.backend_with(
        &world.runner,
        Some(world.sysfs.join("nowhere").join("ddcutil")),
    );
    let checks = by_name(backend.doctor());
    let binary = &checks["ddcutil binary"];
    assert!(!binary.ok);
    assert!(
        !binary.detail.contains("Refusing to switch input"),
        "{binary:?}"
    );
    assert!(
        binary.detail.starts_with("backend-not-ready: ")
            && binary.detail.contains("cannot be inspected"),
        "{binary:?}"
    );
    // The displays do not depend on the tool, and are exactly what the user needs to see next.
    assert!(checks[CONNECTOR].ok, "{checks:?}");
}

/// A failing target check must point at the target, with the hint that fixes it.
///
/// Go: `TestDoctorReportsAnUnreachableBus`
#[test]
fn doctor_reports_an_unreachable_bus() {
    let world = World::new();
    let backend = world.backend();
    ready(&backend);
    fs::remove_file(world.dev.join(BUS)).expect("the bus removed");
    let checks = by_name(backend.doctor());
    let display = &checks[CONNECTOR];
    assert!(!display.ok);
    assert!(
        display.detail.starts_with("target-not-ready: "),
        "{display:?}"
    );
}

/// An enumerated display monmux cannot write to is a different fact from a display it never saw,
/// and the refusal has to say which.
///
/// Go: `TestUnwritableDisplaysAreRefusedAsSuch`
#[test]
fn unwritable_displays_are_refused_as_such() {
    let world = World::new();
    world.add_display("card1-DP-2", None, LG_EDID);
    let backend = world.backend();
    let displays = ready(&backend);
    let unwritable = displays
        .iter()
        .find(|display| display.handle == "card1-DP-2")
        .expect("the unwritable display is enumerated");
    let refused = backend
        .ready(unwritable)
        .expect_err("an unwritable display");
    assert_eq!(refused.reason, Reason::TargetNotReady);
    let detail = refused.detail.as_deref().unwrap_or_default();
    assert!(
        detail.contains("was enumerated but cannot be written to"),
        "{detail}"
    );
    assert!(detail.contains("no-ddc-channel"), "{detail}");
    assert_eq!(
        backend
            .plan(unwritable, lg_operation())
            .map_err(|refusal| refusal.reason),
        Err(Reason::TargetNotReady)
    );
}
