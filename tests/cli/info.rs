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

//! `monmux info` and `monmux doctor`: what monmux can see, in prose and as JSON, and never a write.

use monmux::cli::Exit;
use monmux::refusal::{REDACTION_MASK, Reason, Refusal};
use serde_json::json;

use crate::world::{World, g95nc, hidden, supported, unknown};

/// Go: `TestInfoJSONIsRedactedByDefault`
#[test]
fn info_json_is_redacted_by_default() {
    let world = World::new(vec![hidden(), unknown()]);
    let ran = world.run(&["info", "--json"]);
    assert_eq!((ran.exit, ran.stderr.as_str()), (Exit::Success, ""));
    let document = ran.json();
    assert_eq!(document["schemaVersion"], 1);
    let display = &document["displays"][0];
    assert_eq!(display["handle"], REDACTION_MASK);
    assert_eq!(
        display["identity"],
        json!({
            "manufacturer": "GSM",
            "productCode": 0x77D4,
            "modelName": "LG ULTRAWIDE",
            "redacted": true,
        })
    );
    assert_eq!(display["model"], "LG 38WR85QC-W");
    assert_eq!(
        display["enabledInputs"],
        json!(["dp", "hdmi1", "hdmi2", "usb-c"])
    );
    // A display with no serial has nothing withheld, and no model is omitted, not blank.
    let other = &document["displays"][1];
    assert_eq!(
        other["identity"],
        json!({"manufacturer": "XXX", "productCode": 0x1234})
    );
    assert_eq!(other["match"], "none");
    assert!(other.get("model").is_none(), "{other}");
    assert_eq!(other["enabledInputs"], json!([]));
    assert!(!ran.stdout.contains("TESTSERIAL01"), "{}", ran.stdout);
    assert!(!world.wrote(), "info wrote to a monitor");
}

/// Go: `TestInfoJSONPrintsPrivateDataOnlyWhenAsked`
#[test]
fn info_json_prints_private_data_only_when_asked() {
    let ran = World::new(vec![hidden()]).run(&["info", "--json", "--show-serial"]);
    assert_eq!(ran.exit, Exit::Success);
    let display = &ran.json()["displays"][0];
    assert_eq!(display["handle"], "00000000-0000-4000-8000-000000000001");
    assert_eq!(display["identity"]["serialNumber"], 16_909_060);
    assert_eq!(display["identity"]["serialString"], "TESTSERIAL01");
    assert!(display["identity"].get("redacted").is_none(), "{display}");
}

/// Go: `TestInfoTextListsEveryDisplay`
#[test]
fn info_text_lists_every_display() {
    let ran = World::new(vec![supported(), unknown()]).run(&["info"]);
    assert_eq!(ran.exit, Exit::Success);
    assert_eq!(
        ran.stdout,
        format!(
            "Backend: ddcutil

Display card1-DP-1
  Handle:  card1-DP-1
  Monitor: GSM 0x77D4 (LG ULTRAWIDE)
  Serial:  {REDACTION_MASK}
  Status:  ok (writable)
  Model:   LG 38WR85QC-W
  Inputs:  dp, hdmi1, hdmi2, usb-c

Display card1-HDMI-A-1
  Handle:  card1-HDMI-A-1
  Monitor: XXX 0x1234
  Serial:  none
  Status:  no-ddc-channel (not writable)
  Model:   not in the catalog (none)
  Inputs:  none

Checks:
  ok   ddcutil binary: /usr/bin/ddcutil
  FAIL card1-HDMI-A-1: no-ddc-channel
"
        )
    );
}

/// A read-only command is not answered with the wording of a refused write.
///
/// Go: `TestInfoReportsWhatItCanWhenTheToolIsUnusable`
#[test]
fn info_reports_what_it_can_when_the_tool_is_unusable() {
    let mut world = World::lg();
    world.fake.preflight_error =
        Some(Refusal::new(Reason::BackendNotReady).with_detail("ddcutil was not found on PATH"));
    let ran = world.run(&["info"]);
    assert_eq!(ran.exit, Exit::Refused);
    assert!(ran.stdout.contains("Display card1-DP-1"), "{}", ran.stdout);
    assert_eq!(
        ran.stderr,
        "Not ready: backend-not-ready: ddcutil was not found on PATH\n"
    );
    // The JSON report says the same, as its problem.
    let ran = world.run(&["info", "--json"]);
    assert_eq!(ran.exit, Exit::Refused);
    assert_eq!(ran.json()["problem"]["reason"], "backend-not-ready");
}

/// A backend that cannot be opened at all is a diagnostic too, and a broken configuration an error,
/// both before anything is listed.
#[test]
fn info_without_a_backend_says_why() {
    let mut world = World::lg();
    world.open_refusal = Some(Refusal::new(Reason::BackendUnavailable).with_detail("no backend"));
    let ran = world.run(&["info"]);
    assert_eq!(
        (ran.exit, ran.stdout.as_str(), ran.stderr.as_str()),
        (
            Exit::Refused,
            "",
            "Not ready: backend-unavailable: no backend\n"
        )
    );
    let mut world = World::lg();
    world.config_broken = true;
    let ran = world.run(&["doctor"]);
    assert_eq!(ran.exit, Exit::Failed);
    assert!(
        ran.stderr.starts_with("Error: the configuration file"),
        "{}",
        ran.stderr
    );
    assert!(world.fake.calls().is_empty(), "{:?}", world.fake.calls());
}

/// Go: `TestDoctorPrintsTheChecksAndWritesNothing`
#[test]
fn doctor_prints_the_checks_and_writes_nothing() {
    let world = World::lg();
    let ran = world.run(&["doctor"]);
    assert_eq!(ran.exit, Exit::Success);
    assert_eq!(
        ran.stdout,
        "Backend: ddcutil

Checks:
  ok   ddcutil binary: /usr/bin/ddcutil
  FAIL card1-HDMI-A-1: no-ddc-channel
"
    );
    assert!(!world.wrote(), "doctor wrote to a monitor");
}

/// An identity the model allows reports no refusal, and the full set of inputs.
///
/// Go: `TestInfoReportsTheG95NCOverHDMIAsSwitchable`
#[test]
fn info_reports_the_g95nc_over_hdmi_as_switchable() {
    let ran = World::new(vec![g95nc(0x73D0)]).run(&["info", "--json"]);
    let display = &ran.json()["displays"][0];
    assert!(display.get("refused").is_none(), "{display}");
    assert_eq!(
        display["enabledInputs"],
        json!(["dp", "hdmi1", "hdmi2", "hdmi3"])
    );
}
