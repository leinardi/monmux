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

//! `monmux switch --unsafe-model`: the one way past identification, and the warning that guards it.

use monmux::backend::Display;
use monmux::catalog::Mechanism;
use monmux::cli::Exit;

use crate::world::{FOOTER, World, g95nc, strange, supported, tool_failure};

/// The same setup without the flag is the control: identification is what the override bypasses,
/// and it refuses on its own.
///
/// Go: `TestSwitchRefusesAnUnidentifiedDisplayWithoutTheOverride`
#[test]
fn a_switch_refuses_an_unidentified_display_without_the_override() {
    let world = World::new(vec![strange()]);
    let ran = world.run(&["switch", "hdmi", "--dry-run"]);
    assert_eq!(ran.exit, Exit::Refused);
    assert!(
        ran.stderr
            .contains("No supported-model catalog entry matches this identity."),
        "{}",
        ran.stderr
    );
    assert!(ran.stderr.contains(FOOTER), "{}", ran.stderr);
    assert!(!world.wrote(), "a refused switch wrote to a monitor");
}

/// Go: `TestSwitchWithUnsafeModelWarnsOnStderrAndDryRuns`
#[test]
fn unsafe_model_warns_on_stderr_and_dry_runs() {
    let world = World::new(vec![strange()]);
    let ran = world.run(&[
        "switch",
        "hdmi",
        "--unsafe-model",
        "AOC/Q27P1B",
        "--dry-run",
    ]);
    assert_eq!(ran.exit, Exit::Success, "{}", ran.stderr);
    for wanted in [
        "WARNING: identification bypassed by --unsafe-model.",
        "Display: card1-HDMI-A-1 (XXX 0x2701)",
        "Assumed: AOC Q27P1B (write-enabled: no, evidence: reported)",
        "Input:   HDMI (0x11, vcp-input-source)",
        "never verified",
        "OSD",
    ] {
        assert!(ran.stderr.contains(wanted), "{wanted:?}:\n{}", ran.stderr);
    }
    for wanted in [
        "Input:   HDMI (0x11)",
        "Display: card1-HDMI-A-1 (AOC Q27P1B) (identification bypassed)",
        FOOTER,
    ] {
        assert!(ran.stdout.contains(wanted), "{wanted:?}:\n{}", ran.stdout);
    }
    assert!(!world.wrote(), "a dry run wrote to a monitor");
}

/// Go: `TestSwitchWithUnsafeModelSaysSoOnTheSuccessLine`
#[test]
fn unsafe_model_says_so_on_the_success_line() {
    let world = World::new(vec![strange()]);
    let ran = world.run(&["switch", "hdmi", "--unsafe-model", "aoc q27p1b"]);
    assert_eq!(ran.exit, Exit::Success, "{}", ran.stderr);
    assert!(
        ran.stderr.contains("WARNING: identification bypassed"),
        "{}",
        ran.stderr
    );
    // The banner names the monitor about to be written to: a real run has no dry-run block to.
    assert!(
        ran.stderr.contains("Display: card1-HDMI-A-1 (XXX 0x2701)"),
        "{}",
        ran.stderr
    );
    assert_eq!(
        ran.stdout,
        "Input-switch command sent (HDMI, 0x11) to AOC Q27P1B via ddcutil (identification \
         bypassed). Switch not independently confirmed.\n"
    );
    let executed = world.fake.executed();
    assert_eq!(executed.len(), 1);
    assert_eq!(executed[0].value(), 0x11);
    assert_eq!(executed[0].mechanism(), Mechanism::InputSource);
}

/// A normal switch keeps reading as one: the note belongs to the override.
///
/// Go: `TestAnIdentifiedSwitchSaysNothingAboutBypassing`
#[test]
fn an_identified_switch_says_nothing_about_bypassing() {
    let ran = World::lg().run(&["switch", "usb-c"]);
    assert_eq!(ran.exit, Exit::Success, "{}", ran.stderr);
    assert!(
        !ran.stdout.contains("identification bypassed"),
        "{}",
        ran.stdout
    );
    assert_eq!(ran.stderr, "");
}

/// An override naming no entry is an argument error: exit 64, nothing opened, no warning.
///
/// Go: `TestSwitchWithAnUnknownUnsafeModelIsAnArgumentError`
#[test]
fn an_unknown_unsafe_model_is_an_argument_error() {
    let world = World::new(vec![strange()]);
    let ran = world.run(&[
        "switch",
        "hdmi",
        "--unsafe-model",
        "Acme/Nothing",
        "--dry-run",
    ]);
    assert_eq!((ran.exit, ran.stdout.as_str()), (Exit::Usage, ""));
    assert!(ran.stderr.contains("monmux catalog list"), "{}", ran.stderr);
    assert!(
        !ran.stderr.contains("WARNING: identification bypassed"),
        "{}",
        ran.stderr
    );
    assert!(world.fake.calls().is_empty(), "{:?}", world.fake.calls());
    assert!(!world.wrote(), "an argument error wrote to a monitor");
}

/// The override takes the same names as `catalog show`, and mistyping one gets the same
/// suggestion.
///
/// Go: `TestSwitchWithAModelNameSuggestsTheFullName`
#[test]
fn a_model_name_alone_suggests_the_full_name() {
    let world = World::new(vec![strange()]);
    let ran = world.run(&["switch", "hdmi", "--unsafe-model", "Q27P1B", "--dry-run"]);
    assert_eq!(ran.exit, Exit::Usage);
    assert!(
        ran.stderr.contains(r#"did you mean "AOC/Q27P1B"?"#),
        "{}",
        ran.stderr
    );
    assert!(!world.wrote(), "an argument error wrote to a monitor");
}

/// The unknown write status and the bypass together are the worst case: an unverified value may
/// have reached a monitor nobody identified. The document says both.
///
/// Go: `TestSwitchJSONSaysBypassedWhenTheToolThenFailed`
#[test]
fn switch_json_says_bypassed_when_the_tool_then_failed() {
    let mut world = World::new(vec![strange()]);
    world.fake.execute_error = Some(tool_failure());
    let ran = world.run(&["switch", "hdmi", "--json", "--unsafe-model", "aoc q27p1b"]);
    let document = ran.json();
    assert_eq!(
        (&document["outcome"], &document["writeStatus"], ran.exit),
        (&"failed".into(), &"unknown".into(), Exit::Failed)
    );
    assert_eq!(document["assumed"], true, "{document}");
}

/// Go: `TestSwitchJSONSaysWhenIdentificationWasBypassed`
#[test]
fn switch_json_says_when_identification_was_bypassed() {
    let ran = World::new(vec![strange()]).run(&[
        "switch",
        "hdmi",
        "--dry-run",
        "--json",
        "--unsafe-model",
        "aoc q27p1b",
    ]);
    let document = ran.json();
    assert_eq!(
        (&document["outcome"], ran.exit),
        (&"dry-run".into(), Exit::Success)
    );
    assert_eq!(document["assumed"], true, "{document}");
    // The warning is the guard on this path, whatever the output format.
    assert!(
        ran.stderr.contains("WARNING: identification bypassed"),
        "{}",
        ran.stderr
    );
}

/// The banner names the risk that is true of the run: a verified value was run on that model, so
/// what is unproven is only that this display is one.
///
/// Go: `TestTheUnsafeBannerDoesNotCallAVerifiedValueUnverified`
#[test]
fn the_banner_does_not_call_a_verified_value_unverified() {
    let ran = World::new(vec![strange()]).run(&[
        "switch",
        "dp",
        "--unsafe-model",
        "LG/38WR85QC-W",
        "--dry-run",
    ]);
    assert_eq!(ran.exit, Exit::Success, "{}", ran.stderr);
    for wanted in [
        "evidence: verified",
        "The display above was not identified.\nThe value was verified on the assumed model.",
        "OSD",
    ] {
        assert!(ran.stderr.contains(wanted), "{wanted:?}:\n{}", ran.stderr);
    }
    assert!(!ran.stderr.contains("never verified"), "{}", ran.stderr);
}

/// The banner says what the catalog makes of the display, though the override decides nothing
/// from it: the assumed model, another one, or nothing the catalog knows.
///
/// Go: `TestTheUnsafeBannerSaysWhatTheDisplayIs`
#[test]
fn the_banner_says_what_the_display_is() {
    let cases: [(&str, Display, &str); 3] = [
        (
            "the assumed model",
            g95nc(0x7476),
            "The display above is identified as the assumed model: monmux would switch\nit \
             without --unsafe-model too.",
        ),
        (
            "another model",
            supported(),
            "The display above is identified as LG 38WR85QC-W, not as the assumed\nmodel.",
        ),
        (
            "nothing the catalog knows",
            strange(),
            "The display above was not identified.",
        ),
    ];
    for (name, display, wanted) in cases {
        let ran = World::new(vec![display]).run(&[
            "switch",
            "hdmi1",
            "--unsafe-model",
            "Samsung/G95NC",
            "--dry-run",
        ]);
        assert_eq!(ran.exit, Exit::Success, "{name}: {}", ran.stderr);
        assert!(ran.stderr.contains(wanted), "{name}: {}", ran.stderr);
        assert_eq!(
            ran.stderr.contains("not identified"),
            name == "nothing the catalog knows",
            "{name}: {}",
            ran.stderr
        );
    }
}
