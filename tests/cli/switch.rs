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

//! `monmux switch`: what is sent, what is refused, and what each says, in prose and as JSON.

use monmux::backend::Display;
use monmux::catalog::Mechanism;
use monmux::cli::Exit;
use monmux::config::{Config, ConfigError};
use monmux::refusal::REDACTION_MASK;
use serde_json::Value;

use crate::world::{
    FOOTER, World, relative_home_config, supported, tool_failure, unapplied_fallback_config,
    unknown,
};

/// The tested LG under another connector, with another serial.
fn other() -> Display {
    let mut other = supported();
    "card1-DP-2".clone_into(&mut other.handle);
    "card1-DP-2".clone_into(&mut other.label);
    other.identity.serial_string = Some("TESTSERIAL02".to_owned());
    other
}

/// The one thing the contract rests on: outcome, write status and exit code agree.
fn pair(document: &Value, exit: Exit, outcome: &str, write_status: &str, want: Exit) {
    assert_eq!(
        (
            document["outcome"].as_str(),
            document["writeStatus"].as_str(),
            exit
        ),
        (Some(outcome), Some(write_status), want),
        "{document}"
    );
    assert_eq!(document["schemaVersion"], 1, "{document}");
}

/// The fields a document carries once a display, a model and an operation were settled on: the
/// same for a send and for a dry run of the same request.
fn decision(document: &Value) {
    assert_eq!(document["backend"], "ddcutil");
    assert_eq!(document["model"], "LG 38WR85QC-W");
    assert_eq!(document["input"], "usb-c");
    assert_eq!(document["inputLabel"], "USB-C");
    assert_eq!(document["display"]["label"], "card1-DP-1");
    assert_eq!(document["operation"]["value"], 0xD1);
    assert_eq!(document["operation"]["valueHex"], "0xD1");
    assert_eq!(
        document["operation"]["mechanism"],
        Mechanism::LgAltInput.as_str()
    );
}

/// Go: `TestSwitchReportsSentAndNotConfirmed`
#[test]
fn a_switch_reports_sent_and_not_confirmed() {
    let world = World::lg();
    let ran = world.run(&["switch", "usb-c"]);
    assert_eq!((ran.exit, ran.stderr.as_str()), (Exit::Success, ""));
    assert_eq!(
        ran.stdout,
        "Input-switch command sent (USB-C, 0xD1) to LG 38WR85QC-W via ddcutil. Switch not \
         independently confirmed.\n"
    );
    assert!(world.wrote(), "nothing was sent");
}

/// Go: `TestDryRunRedactsPrivateArgumentsByDefault`
#[test]
fn a_dry_run_redacts_private_arguments_by_default() {
    let world = World::lg();
    let ran = world.run(&["switch", "usb-c", "--dry-run"]);
    assert_eq!(ran.exit, Exit::Success);
    assert_eq!(
        ran.stdout,
        format!(
            "Dry run: nothing was sent.
  Display: card1-DP-1 (LG 38WR85QC-W)
  Input:   USB-C (0xD1)
  Command: /usr/bin/ddcutil --edid {REDACTION_MASK} setvcp 0xF4 0xD1 --i2c-source-addr=0x50 --noverify
No DDC write was performed.
"
        )
    );
    assert!(!world.wrote(), "a dry run wrote to a monitor");
}

/// Go: `TestDryRunPrintsTheCommandVerbatimWhenAsked`
#[test]
fn a_dry_run_prints_the_command_verbatim_when_asked() {
    let world = World::lg();
    let ran = world.run(&["switch", "usb-c", "--dry-run", "--show-serial"]);
    assert_eq!(ran.exit, Exit::Success);
    assert_eq!(
        ran.stdout,
        "Dry run: nothing was sent.
  Display: card1-DP-1 (LG 38WR85QC-W)
  Input:   USB-C (0xD1)
  Command: /usr/bin/ddcutil --edid 00ffffffffffff001e6dd4770102030401230103 setvcp 0xF4 0xD1 --i2c-source-addr=0x50 --noverify
No DDC write was performed.
"
    );
    assert!(!world.wrote(), "a dry run wrote to a monitor");
}

/// Go: `TestARefusalIsPrintedInFullAndExitsTwo`
#[test]
fn a_refusal_is_printed_in_full_and_exits_two() {
    let world = World::new(vec![unknown()]);
    let ran = world.run(&["switch", "usb-c"]);
    assert_eq!((ran.exit, ran.stdout.as_str()), (Exit::Refused, ""));
    assert!(
        ran.stderr.starts_with("Refusing to switch input."),
        "{}",
        ran.stderr
    );
    assert!(
        ran.stderr.ends_with(&format!("{FOOTER}\n")),
        "{}",
        ran.stderr
    );
    assert!(!world.wrote(), "a refused switch wrote to a monitor");
}

/// Go: `TestARefusalRedactsSerialsUnlessAsked`
#[test]
fn a_refusal_redacts_serials_unless_asked() {
    let world = World::new(vec![unknown(), supported(), supported()]);
    let ran = world.run(&["switch", "usb-c"]);
    assert!(!ran.stderr.contains("TESTSERIAL01"), "{}", ran.stderr);
    let ran = world.run(&["switch", "usb-c", "--show-serial"]);
    assert!(ran.stderr.contains("TESTSERIAL01"), "{}", ran.stderr);
}

/// The one failure that is not a refusal: the tool ran, so what reached the monitor is unknown,
/// and the exit code must not say nothing was written.
///
/// Go: `TestAToolThatRanAndFailedExitsOne`
#[test]
fn a_tool_that_ran_and_failed_exits_one() {
    let mut world = World::lg();
    world.fake.execute_error = Some(tool_failure());
    let ran = world.run(&["switch", "usb-c"]);
    assert_eq!(ran.exit, Exit::Failed);
    assert!(ran.stderr.contains("unknown"), "{}", ran.stderr);
    assert!(!ran.stderr.contains(FOOTER), "{}", ran.stderr);
}

/// A name that is well formed but not enabled for the matched model is a refusal, not a usage
/// error, and it promises that nothing was written.
///
/// Go: `TestAParseableInputTheModelDoesNotEnableIsRefused`
#[test]
fn a_parseable_input_the_model_does_not_enable_is_refused() {
    for name in ["hdmi", "hdmi3", "dp2"] {
        let world = World::lg();
        let ran = world.run(&["switch", name]);
        assert_eq!(ran.exit, Exit::Refused, "{name}");
        assert!(
            ran.stderr
                .contains("The requested input is not enabled for this model."),
            "{name}: {}",
            ran.stderr
        );
        assert!(
            ran.stderr
                .contains(&format!("Requested {name} on LG 38WR85QC-W")),
            "{name}: {}",
            ran.stderr
        );
        assert!(
            ran.stderr.ends_with(&format!("{FOOTER}\n")),
            "{}",
            ran.stderr
        );
        assert!(
            !world.wrote(),
            "{name}: a refused switch wrote to a monitor"
        );
    }
}

/// Go: `TestTheSerialFlagWinsOverTheConfiguredPin`
#[test]
fn the_serial_flag_wins_over_the_configured_pin() {
    let mut world = World::new(vec![supported(), other()]);
    world.config = Config {
        serial: Some("TESTSERIAL01".to_owned()),
        ..Config::default()
    };
    let ran = world.run(&["switch", "usb-c", "--serial", "TESTSERIAL02"]);
    assert_eq!(ran.exit, Exit::Success, "{}", ran.stderr);
    assert_eq!(world.fake.targets(), vec![other()]);
}

/// Go: `TestTheConfiguredPinIsUsedWhenNoFlagIsGiven`
#[test]
fn the_configured_pin_is_used_when_no_flag_is_given() {
    let mut world = World::new(vec![supported(), other()]);
    world.config = Config {
        serial: Some("TESTSERIAL02".to_owned()),
        ..Config::default()
    };
    let ran = world.run(&["switch", "usb-c"]);
    assert_eq!(ran.exit, Exit::Success, "{}", ran.stderr);
    assert_eq!(world.fake.targets(), vec![other()]);
}

/// Go: `TestABrokenConfigurationStartsNothing`
#[test]
fn a_broken_configuration_starts_nothing() {
    let mut world = World::lg();
    world.config_broken = true;
    let ran = world.run(&["switch", "usb-c"]);
    assert_eq!(ran.exit, Exit::Failed);
    assert!(ran.stderr.contains("color"), "{}", ran.stderr);
    assert!(world.fake.calls().is_empty(), "{:?}", world.fake.calls());
}

/// A pin left where 0.x read it, through a relative `XDG_CONFIG_HOME` 1.0 ignores, is a
/// configuration error, never a silent fallback that drops the pin: exit 1, nothing started, and
/// `error.kind` `config` in JSON.
#[test]
fn a_pin_left_under_a_relative_configuration_home_starts_nothing() {
    for broken_with in [relative_home_config, unapplied_fallback_config] {
        a_relative_configuration_home_starts_nothing(broken_with);
    }
}

/// A HOME fallback 0.x never applied is refused the same way: exit 1, nothing started, `config`.
fn a_relative_configuration_home_starts_nothing(broken_with: fn() -> ConfigError) {
    let mut world = World::lg();
    world.config_broken = true;
    world.broken_with = broken_with;
    let ran = world.run(&["switch", "usb-c"]);
    assert_eq!(ran.exit, Exit::Failed);
    assert!(
        ran.stderr.starts_with(
            "Error: XDG_CONFIG_HOME is the relative path xdg, which monmux 1.0 ignores"
        ),
        "{}",
        ran.stderr
    );
    let ran = world.run(&["switch", "usb-c", "--json"]);
    assert_eq!(ran.exit, Exit::Failed);
    let document = ran.json();
    assert_eq!(document["error"]["kind"], "config", "{document}");
    assert_eq!(document["outcome"], "failed", "{document}");
    assert!(world.fake.calls().is_empty(), "{:?}", world.fake.calls());
}

/// The override is a flag, every invocation: the configuration has exactly its three keys, and
/// none of them can arm it. The pattern below stops compiling if a field is added.
///
/// Go: `TestTheConfigurationFileCannotArmTheOverride`
#[test]
fn the_configuration_file_cannot_arm_the_override() {
    let Config {
        serial: _,
        ddcutil_path: _,
        m1ddc_path: _,
    } = Config::default();
}

/// Go: `TestSwitchJSONReportsSent`
#[test]
fn switch_json_reports_sent() {
    let world = World::lg();
    let ran = world.run(&["switch", "usb-c", "--json"]);
    assert_eq!(ran.stderr, "");
    let document = ran.json();
    pair(&document, ran.exit, "sent", "sent", Exit::Success);
    decision(&document);
    assert_eq!(document["assumed"], false);
    assert!(document.get("refusal").is_none() && document.get("error").is_none());
    assert!(world.wrote(), "nothing was sent");
}

/// The document is the only thing that can tell a dry run from a send: both exit 0, and only one
/// of them promises that nothing was written.
///
/// Go: `TestSwitchJSONDryRunIsNeverReportedAsSent`
#[test]
fn switch_json_dry_run_is_never_reported_as_sent() {
    let world = World::lg();
    let ran = world.run(&["switch", "usb-c", "--dry-run", "--json"]);
    let document = ran.json();
    pair(&document, ran.exit, "dry-run", "none", Exit::Success);
    decision(&document);
    let command = document["command"].as_str().unwrap_or_default();
    assert!(command.contains(REDACTION_MASK), "{command}");
    assert!(!command.contains("00ffffffffffff"), "{command}");
    assert!(!world.wrote(), "a dry run wrote to a monitor");
}

/// Go: `TestSwitchJSONDryRunPrintsTheCommandVerbatimWhenAsked`
#[test]
fn switch_json_dry_run_prints_the_command_verbatim_when_asked() {
    let ran = World::lg().run(&["switch", "usb-c", "--dry-run", "--json", "--show-serial"]);
    let document = ran.json();
    pair(&document, ran.exit, "dry-run", "none", Exit::Success);
    assert_eq!(
        document["command"],
        "/usr/bin/ddcutil --edid 00ffffffffffff001e6dd4770102030401230103 setvcp 0xF4 0xD1 \
         --i2c-source-addr=0x50 --noverify"
    );
}

/// Go: `TestSwitchJSONRefusalCarriesTheReasonAndExitsTwo`
#[test]
fn switch_json_refusal_carries_the_reason_and_exits_two() {
    let world = World::new(vec![unknown()]);
    let ran = world.run(&["switch", "usb-c", "--json"]);
    let document = ran.json();
    pair(&document, ran.exit, "refused", "none", Exit::Refused);
    // The document is the whole report: the prose refusal is not printed a second time.
    assert_eq!(ran.stderr, "");
    let refusal = &document["refusal"];
    assert_eq!(refusal["reason"], "unknown-monitor");
    assert!(
        refusal["explanation"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    assert_eq!(refusal["detected"].as_array().map(Vec::len), Some(1));
    // No decision was reached, so nothing claims one was.
    for field in ["display", "operation", "model"] {
        assert!(document.get(field).is_none(), "{field}: {document}");
    }
    assert!(!world.wrote(), "a refused switch wrote to a monitor");
}

/// Go: `TestSwitchJSONRefusalRedactsSerialsUnlessAsked`
#[test]
fn switch_json_refusal_redacts_serials_unless_asked() {
    let world = World::new(vec![supported(), supported()]);
    let ran = world.run(&["switch", "usb-c", "--json"]);
    assert!(!ran.stdout.contains("TESTSERIAL01"), "{}", ran.stdout);
    assert_eq!(ran.json()["refusal"]["detected"][0]["redacted"], true);
    let ran = world.run(&["switch", "usb-c", "--json", "--show-serial"]);
    assert!(ran.stdout.contains("TESTSERIAL01"), "{}", ran.stdout);
}

/// The tool ran, so what reached the monitor is unknown: the document says exactly that, without
/// the promise a refusal makes.
///
/// Go: `TestSwitchJSONToolFailureIsUnknown`
#[test]
fn switch_json_tool_failure_is_unknown() {
    let mut world = World::lg();
    world.fake.execute_error = Some(tool_failure());
    let ran = world.run(&["switch", "usb-c", "--json"]);
    let document = ran.json();
    pair(&document, ran.exit, "failed", "unknown", Exit::Failed);
    assert_eq!(ran.stderr, "");
    assert_eq!(document["error"]["kind"], "execution");
    assert!(
        document["error"]["message"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    assert!(document.get("refusal").is_none(), "{document}");
    assert!(!ran.stdout.contains(FOOTER), "{}", ran.stdout);
}
