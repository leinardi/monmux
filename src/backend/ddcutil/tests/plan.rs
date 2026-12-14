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

use std::fs;

use super::world::{BUS, CONNECTOR, World, checksum, ready};
use crate::backend::tests::{LG_EDID, hex, lg_operation, mkdir, write};
use crate::backend::{Backend, Display, ExecuteError, Status};
use crate::refusal::Reason;

/// The refusal reason of an execute that refused.
fn refused(result: Result<(), ExecuteError>) -> Reason {
    match result {
        Err(ExecuteError::Refused(refusal)) => refusal.reason,
        other => panic!("want a refusal, got {other:?}"),
    }
}

/// The golden test: these are the exact bytes monmux sends to the tested LG 38WR85QC-W. If a
/// refactor changes them, it changes what reaches a monitor, and that must never happen quietly.
///
/// Go: `TestGoldenCommandForTheTestedModel`
#[test]
fn the_golden_command_for_the_tested_model() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    let command = backend.plan(&displays[0], lg_operation()).expect("a plan");
    assert_eq!(command.path, world.binary);
    assert_eq!(
        command.args,
        [
            "--edid",
            &hex(LG_EDID),
            "setvcp",
            "0xF4",
            "0xD1",
            "--i2c-source-addr=0x50",
            "--noverify",
        ]
    );
    // The EDID hex identifies the physical unit.
    assert_eq!(command.redact, [1]);
    assert!(
        !command.to_string().contains("00ffffffffffff00"),
        "{command}"
    );
}

/// Plan has no side effects: seeing what would happen must not make it happen.
///
/// Go: `TestPlanRunsNothing`
#[test]
fn plan_runs_nothing() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    let before = world.runner.calls().len();
    backend.plan(&displays[0], lg_operation()).expect("a plan");
    assert_eq!(world.runner.calls().len(), before);
}

/// Go: `TestPlanRefusesBeforePreflight`
#[test]
fn plan_refuses_before_preflight() {
    let world = World::new();
    let display = Display {
        handle: CONNECTOR.to_owned(),
        label: CONNECTOR.to_owned(),
        ..unwritable_stranger()
    };
    let refused = world
        .backend()
        .plan(&display, lg_operation())
        .expect_err("no preflight");
    assert_eq!(refused.reason, Reason::BackendNotReady);
}

/// A display nobody enumerated.
fn unwritable_stranger() -> Display {
    Display {
        identity: crate::edid::Identity::default(),
        handle: "card9-DP-9".to_owned(),
        handle_private: false,
        label: "card9-DP-9".to_owned(),
        writable: true,
        status: Status::Ok,
    }
}

/// Go: `TestPlanRefusesADisplayItNeverEnumerated`
#[test]
fn plan_refuses_a_display_it_never_enumerated() {
    let world = World::new();
    let backend = world.backend();
    ready(&backend);
    let refused = backend
        .plan(&unwritable_stranger(), lg_operation())
        .expect_err("a stranger");
    assert_eq!(refused.reason, Reason::TargetNotReady);
    assert!(
        refused
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("was not enumerated"),
        "{refused:?}"
    );
}

/// The whole point of plan and execute sharing a planner: what is shown is what is run.
///
/// Go: `TestExecuteRunsExactlyWhatPlanShowed`
#[test]
fn execute_runs_exactly_what_plan_showed() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    let command = backend.plan(&displays[0], lg_operation()).expect("a plan");
    backend
        .execute(&displays[0], lg_operation())
        .expect("a switch");
    assert_eq!(world.runner.lines().last(), Some(&command.render(true)));
}

/// Go: `TestExecuteRunsOnceAndNeverRetries`
#[test]
fn execute_runs_once_and_never_retries() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    backend
        .execute(&displays[0], lg_operation())
        .expect("a switch");
    let writes = world
        .runner
        .lines()
        .iter()
        .filter(|line| line.contains("setvcp"))
        .count();
    assert_eq!(writes, 1, "{:?}", world.runner.lines());
}

/// A display that moved, or that was swapped for another monitor, must not be written to, and the
/// check happens before anything is sent.
///
/// Go: `TestExecuteRefusesWhenTheEDIDChanged`
#[test]
fn execute_refuses_when_the_edid_changed() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    let mut swapped = LG_EDID.to_vec();
    swapped[11] = swapped[11].wrapping_add(1); // a different product code
    swapped[127] = checksum(&swapped);
    write(&world.sysfs.join(CONNECTOR).join("edid"), &swapped, 0o644);
    assert_eq!(
        refused(backend.execute(&displays[0], lg_operation())),
        Reason::IdentityChanged
    );
    assert!(!world.wrote());
}

/// A `Display` kept across a second enumeration that found another monitor on its connector is
/// refused, by plan and by execute, before anything is sent: the cached record is the new
/// monitor's, and re-verifying against it alone would pass. The display the second enumeration
/// returned is the new monitor and is written to.
///
/// Rust only: Go looks the record up by connector name alone.
#[test]
fn a_display_from_an_earlier_enumeration_is_refused_after_the_monitor_changed() {
    let world = World::new();
    let backend = world.backend();
    let stale = ready(&backend).remove(0);
    let mut swapped = LG_EDID.to_vec();
    swapped[11] = swapped[11].wrapping_add(1); // a different product code
    swapped[127] = checksum(&swapped);
    write(&world.sysfs.join(CONNECTOR).join("edid"), &swapped, 0o644);
    let fresh = backend.enumerate().expect("enumeration succeeds").remove(0);
    assert_ne!(fresh.identity, stale.identity);
    let refusal = backend
        .plan(&stale, lg_operation())
        .expect_err("the stale display is not planned for");
    assert_eq!(refusal.reason, Reason::IdentityChanged);
    assert_eq!(
        refused(backend.execute(&stale, lg_operation())),
        Reason::IdentityChanged
    );
    assert!(!world.wrote());
    backend
        .execute(&fresh, lg_operation())
        .expect("the display the second enumeration found");
    assert!(world.wrote());
}

/// Go: `TestDisplayPortPrefersItsConnectorLocalAUXBus`
#[test]
fn display_port_prefers_its_connector_local_aux_bus() {
    let world = World::new();
    let aux = world.sysfs.join(CONNECTOR).join("i2c-7");
    mkdir(&aux);
    world.add_bus("i2c-7");
    fs::remove_file(world.dev.join(BUS)).expect("the ddc link's bus removed");
    let backend = world.backend();
    let display = ready(&backend).remove(0);
    backend.ready(&display).expect("the AUX bus is reachable");
    fs::rename(&aux, world.sysfs.join(CONNECTOR).join("i2c-8")).expect("the adapter renamed");
    assert_eq!(
        refused(backend.execute(&display, lg_operation())),
        Reason::IdentityChanged
    );
    assert!(!world.wrote());
}

/// Go: `TestAmbiguousConnectorLocalBusesDoNotUseTheDDCLink`
#[test]
fn ambiguous_connector_local_buses_do_not_use_the_ddc_link() {
    let world = World::new();
    mkdir(&world.sysfs.join(CONNECTOR).join("i2c-7"));
    mkdir(&world.sysfs.join(CONNECTOR).join("i2c-8"));
    let display = ready(&world.backend()).remove(0);
    assert!(!display.writable);
    assert_eq!(display.status, Status::NoDdcChannel);
}

/// Go: `TestExecuteRefusesWhenTheDisplayMovedBus`
#[test]
fn execute_refuses_when_the_display_moved_bus() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    let link = world.sysfs.join(CONNECTOR).join("ddc");
    fs::remove_file(&link).expect("the ddc link removed");
    std::os::unix::fs::symlink("../../../i2c-9", &link).expect("the ddc link relinked");
    let result = backend.execute(&displays[0], lg_operation());
    let Err(ExecuteError::Refused(refusal)) = result else {
        panic!("want a refusal, got {result:?}");
    };
    assert_eq!(refusal.reason, Reason::IdentityChanged);
    assert!(
        refusal
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("moved from i2c-5 to i2c-9"),
        "{refusal:?}"
    );
    assert!(!world.wrote());
}

/// Go: `TestExecuteRefusesWhenTheDDCChannelDisappeared`
#[test]
fn execute_refuses_when_the_ddc_channel_disappeared() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    fs::remove_file(world.sysfs.join(CONNECTOR).join("ddc")).expect("the ddc link removed");
    assert_eq!(
        refused(backend.execute(&displays[0], lg_operation())),
        Reason::IdentityChanged
    );
    assert!(!world.wrote());
}

/// An EDID that can no longer be read is a display that cannot be confirmed: nothing is sent.
#[test]
fn execute_refuses_when_the_edid_can_no_longer_be_read() {
    let world = World::new();
    let backend = world.backend();
    let displays = ready(&backend);
    write(&world.sysfs.join(CONNECTOR).join("edid"), b"short", 0o644);
    assert_eq!(
        refused(backend.execute(&displays[0], lg_operation())),
        Reason::IdentityChanged
    );
    assert!(!world.wrote());
}
