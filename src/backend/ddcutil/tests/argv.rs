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

//! The byte parity of the Go and Rust planners: every command the 0.x Go backend planned for the
//! fixture displays is frozen in tests/testdata/argv/ddcutil.txt, and this plans the same ones here.

use std::slice;

use super::g95nc::{G95NC_CODES, g95nc_edid};
use super::world::{CONNECTOR, World, ready};
use crate::backend::Backend;
use crate::backend::tests::{LG_EDID, argv_line, golden_argv, write};
use crate::catalog::{self, Mechanism};
use crate::policy::{self, Request};

/// What the 0.x Go backend planned, as its `TestPlannedArgvMatchesTheGolden` wrote it.
const GOLDEN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/testdata/argv/ddcutil.txt"
));

/// The fixtures, in the Go test's order: the LG's EDID, then a G95NC stand-in per product code.
fn fixtures() -> Vec<(String, Vec<u8>)> {
    let mut fixtures = vec![("lg-38wr85qc-w.edid".to_owned(), LG_EDID.to_vec())];
    fixtures.extend(
        G95NC_CODES
            .iter()
            .map(|code| (format!("g95nc-0x{code:04X}"), g95nc_edid(*code))),
    );
    fixtures
}

/// Enumerates one fixture through the backend and plans every input the catalog enables for what
/// it identifies, one line per planned command.
fn planned(fixture: &str, edid: &[u8]) -> Vec<String> {
    let world = World::new();
    write(&world.sysfs.join(CONNECTOR).join("edid"), edid, 0o644);
    let backend = world.backend();
    let mut lines = Vec::new();
    for display in ready(&backend) {
        let catalog::Match::Exact(model) = catalog::match_identity(&display.identity) else {
            continue;
        };
        for input in model.enabled_inputs() {
            let request = Request {
                input,
                serial: None,
                assume_model: None,
            };
            let Ok(decision) = policy::resolve(slice::from_ref(&display), &request) else {
                continue;
            };
            let command = backend
                .plan(decision.display(), decision.operation())
                .expect("a plan");
            lines.push(argv_line(fixture, &display.label, input, &command.args));
        }
    }
    lines
}

/// The Rust backend plans, byte for byte, what the Go backend planned for every fixture display and
/// every enabled input, both mechanisms included.
///
/// Go: `TestPlannedArgvMatchesTheGolden`
#[test]
fn the_planned_argv_matches_the_go_golden() {
    let planned: Vec<String> = fixtures()
        .iter()
        .flat_map(|(fixture, edid)| planned(fixture, edid))
        .collect();
    let golden = golden_argv(GOLDEN);
    assert_eq!(planned, golden);
    for mechanism in Mechanism::ALL {
        let vcp = match mechanism {
            Mechanism::LgAltInput => "\tsetvcp\t0xF4\t",
            Mechanism::InputSource => "\tsetvcp\t0x60\t",
        };
        assert!(
            golden.iter().any(|line| line.contains(vcp)),
            "the golden file plans nothing through {mechanism}; this parity proves little"
        );
    }
}
