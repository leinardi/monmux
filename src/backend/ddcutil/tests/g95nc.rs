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

use super::world::{CONNECTOR, World, checksum, ready};
use crate::backend::Backend;
use crate::backend::tests::{LG_EDID, hex, write};
use crate::catalog;
use crate::policy::{self, Request};

/// The start of block 0's descriptors, and their length.
const DESCRIPTOR_START: usize = 54;
const DESCRIPTOR_LENGTH: usize = 18;
/// The descriptor tag of the model name.
const MODEL_NAME_TAG: u8 = 0xFC;

/// The Samsung G95NC's product codes, as ema987 captured them: DisplayPort and HDMI in the normal
/// layout, then with Picture-by-Picture and with Picture-in-Picture on.
pub(super) const G95NC_CODES: [u16; 6] = [0x7476, 0x73D0, 0x747A, 0x73D3, 0x747D, 0x741E];

/// The tested LG's EDID rewritten to identify as a Samsung G95NC reporting `product_code`: the
/// manufacturer, the product code and the model name changed and the checksum recomputed. Nobody
/// has published a G95NC EDID, and the serials stay the fixture's synthetic ones.
pub(super) fn g95nc_edid(product_code: u16) -> Vec<u8> {
    let mut raw = LG_EDID.to_vec();
    // "SAM" packed as three 5-bit letters.
    raw[8] = 0x4C;
    raw[9] = 0x2D;
    raw[10..12].copy_from_slice(&product_code.to_le_bytes());
    for offset in (DESCRIPTOR_START..127).step_by(DESCRIPTOR_LENGTH) {
        if raw[offset] == 0 && raw[offset + 1] == 0 && raw[offset + 3] == MODEL_NAME_TAG {
            let name = b"Odyssey G95NC";
            raw[offset + 5..offset + 5 + name.len()].copy_from_slice(name);
        }
    }
    raw[127] = checksum(&raw);
    raw
}

/// The end-to-end golden test for vcp-input-source: enumerate a G95NC, identify it, decide, plan
/// and execute, and pin the exact arguments at the end. It runs for every identity the model is
/// matched by, because the input a machine sits on and the layout decide which one the monitor
/// reports.
///
/// Go: `TestGoldenCommandForTheG95NC`
#[test]
fn the_golden_command_for_the_g95nc() {
    for product_code in G95NC_CODES {
        for (input, value) in [
            ("dp", "0x0F"),
            ("hdmi1", "0x11"),
            ("hdmi2", "0x12"),
            ("hdmi3", "0x32"),
        ] {
            let case = format!("0x{product_code:04X}/{input}");
            let raw = g95nc_edid(product_code);
            let world = World::new();
            write(&world.sysfs.join(CONNECTOR).join("edid"), &raw, 0o644);
            let backend = world.backend();
            let displays = ready(&backend);
            let request = Request {
                input: input.parse().expect("a well-formed input name"),
                serial: None,
                assume_model: None,
            };
            let decision = policy::resolve(&displays, &request).expect("a decision");
            assert_eq!(decision.model().full_name(), "Samsung G95NC", "{case}");
            assert!(!decision.assumed(), "{case}");
            assert_eq!(
                decision.operation().mechanism(),
                catalog::Mechanism::InputSource,
                "{case}"
            );
            let command = backend
                .plan(decision.display(), decision.operation())
                .expect("a plan");
            let edid = hex(&raw);
            assert_eq!(command.path, world.binary, "{case}");
            assert_eq!(
                command.args,
                ["--edid", &edid, "setvcp", "0x60", value, "--noverify"],
                "{case}"
            );
            assert_eq!(command.redact, [1], "{case}");
            backend
                .execute(decision.display(), decision.operation())
                .expect("a switch");
            assert_eq!(
                world.runner.lines().last(),
                Some(&command.render(true)),
                "{case}"
            );
        }
    }
}
