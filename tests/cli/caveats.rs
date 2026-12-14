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

//! Caveats, and the Samsung G95NC in every captured layout, end to end.

use monmux::catalog::Mechanism;
use monmux::cli::Exit;

use crate::world::{World, caveat_of, g95nc, strange};

/// The caveat is what to check when the monitor did not follow, so it comes right after the line
/// saying the command was sent, on stdout.
///
/// Go: `TestASwitchPrintsTheCaveatAfterTheSentLine`
#[test]
fn a_switch_prints_the_caveat_after_the_sent_line() {
    let world = World::new(vec![strange()]);
    let ran = world.run(&["switch", "hdmi1", "--unsafe-model", "Samsung/G95NC"]);
    assert_eq!(ran.exit, Exit::Success, "{}", ran.stderr);
    assert_eq!(
        ran.stdout,
        format!(
            "Input-switch command sent (HDMI 1, 0x11) to Samsung G95NC via ddcutil \
             (identification bypassed). Switch not independently confirmed.\nCaveat: {}\n",
            caveat_of("hdmi1")
        )
    );
    assert!(!ran.stderr.contains("Caveat"), "{}", ran.stderr);
    let executed = world.fake.executed();
    assert_eq!(executed.len(), 1);
    assert_eq!(executed[0].value(), 0x11);
}

/// Go: `TestADryRunPrintsTheCaveat`
#[test]
fn a_dry_run_prints_the_caveat() {
    let world = World::new(vec![strange()]);
    let ran = world.run(&[
        "switch",
        "hdmi3",
        "--unsafe-model",
        "Samsung/G95NC",
        "--dry-run",
    ]);
    assert_eq!(ran.exit, Exit::Success, "{}", ran.stderr);
    assert!(
        ran.stdout.ends_with(&format!(
            "  Caveat:  {}\nNo DDC write was performed.\n",
            caveat_of("hdmi3")
        )),
        "{}",
        ran.stdout
    );
    assert!(!world.wrote(), "a dry run wrote to a monitor");
}

/// An input with no caveat prints exactly what it printed before caveats existed.
///
/// Go: `TestASwitchWithNoCaveatPrintsNone`
#[test]
fn a_switch_with_no_caveat_prints_none() {
    let ran = World::new(vec![strange()]).run(&["switch", "dp", "--unsafe-model", "Samsung/G95NC"]);
    assert_eq!(ran.exit, Exit::Success, "{}", ran.stderr);
    assert!(!ran.stdout.contains("Caveat"), "{}", ran.stdout);
    let ran = World::new(vec![strange()]).run(&[
        "switch",
        "dp",
        "--unsafe-model",
        "Samsung/G95NC",
        "--json",
    ]);
    assert!(!ran.stdout.contains(r#""caveat""#), "{}", ran.stdout);
}

/// Go: `TestSwitchJSONCarriesTheCaveat`
#[test]
fn switch_json_carries_the_caveat() {
    for dry_run in [false, true] {
        let mut args = vec![
            "switch",
            "hdmi2",
            "--unsafe-model",
            "Samsung/G95NC",
            "--json",
        ];
        if dry_run {
            args.push("--dry-run");
        }
        let ran = World::new(vec![strange()]).run(&args);
        assert_eq!(ran.exit, Exit::Success, "{args:?}");
        assert_eq!(ran.json()["caveat"], caveat_of("hdmi2"), "{args:?}");
    }
}

/// With Picture-by-Picture or Picture-in-Picture on, the monitor reports a product code of its own
/// and is still identified: the switch changes the pane fed by this cable, with the same value.
///
/// Go: `TestSwitchIdentifiesTheG95NCInPictureByPictureAndInPicture`
#[test]
fn the_g95nc_is_identified_in_picture_by_picture_and_in_picture() {
    for product_code in [0x747A, 0x73D3, 0x747D, 0x741E] {
        let world = World::new(vec![g95nc(product_code)]);
        let ran = world.run(&["switch", "hdmi1"]);
        assert_eq!(
            (ran.exit, ran.stderr.as_str()),
            (Exit::Success, ""),
            "0x{product_code:04X}"
        );
        assert!(
            ran.stdout
                .starts_with("Input-switch command sent (HDMI 1, 0x11) to Samsung G95NC"),
            "0x{product_code:04X}: {}",
            ran.stdout
        );
        let executed = world.fake.executed();
        assert_eq!(executed.len(), 1, "0x{product_code:04X}");
        assert_eq!(executed[0].value(), 0x11, "0x{product_code:04X}");
    }
}

/// Identified rather than assumed: the caveat follows the sent line, the bytes are the catalog's,
/// and nothing says identification was bypassed.
///
/// Go: `TestAnIdentifiedG95NCSwitchPrintsTheCaveat`
#[test]
fn an_identified_g95nc_switch_prints_the_caveat() {
    let world = World::new(vec![g95nc(0x73D0)]);
    let ran = world.run(&["switch", "hdmi1"]);
    assert_eq!((ran.exit, ran.stderr.as_str()), (Exit::Success, ""));
    assert_eq!(
        ran.stdout,
        format!(
            "Input-switch command sent (HDMI 1, 0x11) to Samsung G95NC via ddcutil. Switch not \
             independently confirmed.\nCaveat: {}\n",
            caveat_of("hdmi1")
        )
    );
    let executed = world.fake.executed();
    assert_eq!(executed.len(), 1);
    assert_eq!(
        (executed[0].value(), executed[0].mechanism()),
        (0x11, Mechanism::InputSource)
    );
    let dry = World::new(vec![g95nc(0x73D0)]).run(&["switch", "hdmi1", "--dry-run"]);
    assert!(
        dry.stdout
            .contains(&format!("  Caveat:  {}\n", caveat_of("hdmi1"))),
        "{}",
        dry.stdout
    );
    let plain = World::new(vec![g95nc(0x7476)]).run(&["switch", "dp"]);
    assert!(!plain.stdout.contains("Caveat"), "{}", plain.stdout);
}
