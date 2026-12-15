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
//! captured displays is frozen in tests/testdata/argv/m1ddc.txt, and this plans the same ones here.

use std::path::Path;
use std::slice;

use super::{BUILT_IN_H16G, BUILT_IN_T600X, LIST_FIXTURE};
use crate::backend::m1ddc::decide::plan_for;
use crate::backend::m1ddc::parse::parse_display_list;
use crate::backend::tests::{argv_line, golden_argv};
use crate::catalog::{self, Mechanism};
use crate::policy::{self, Request};

/// What the 0.x Go backend planned, as its `TestPlannedArgvMatchesTheGolden` wrote it.
const GOLDEN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/testdata/argv/m1ddc.txt"
));

/// Stands in for the path preflight resolved; nothing runs it, and the golden file leaves it out.
const BINARY: &str = "/opt/homebrew/bin/m1ddc";

/// Parses one capture and plans every input the catalog enables for each display it identifies,
/// one line per planned command.
fn planned(fixture: &str, listing: &str) -> Vec<String> {
    let records = parse_display_list(listing).expect("a display list");
    let mut lines = Vec::new();
    for record in &records {
        let catalog::Match::Exact(model) = catalog::match_identity(&record.display.identity) else {
            continue;
        };
        for input in model.enabled_inputs() {
            let request = Request {
                input,
                serial: None,
                assume_model: None,
            };
            let Ok(decision) = policy::resolve(slice::from_ref(&record.display), &request) else {
                continue;
            };
            let command =
                plan_for(Path::new(BINARY), record, decision.operation()).expect("a plan");
            lines.push(argv_line(
                fixture,
                &record.display.label,
                input,
                &command.args,
            ));
        }
    }
    lines
}

/// The Rust backend plans, byte for byte, what the Go backend planned for every captured display
/// and every enabled input, both mechanisms included. The capture with nothing attached lists no
/// display, so it plans nothing and is left out on both sides.
///
/// Go: `TestPlannedArgvMatchesTheGolden`
#[test]
fn the_planned_argv_matches_the_go_golden() {
    let planned: Vec<String> = [
        ("display-list-detailed.txt", LIST_FIXTURE),
        ("display-list-built-in-h16g.txt", BUILT_IN_H16G),
        ("display-list-built-in-t600x.txt", BUILT_IN_T600X),
    ]
    .iter()
    .flat_map(|(fixture, listing)| planned(fixture, listing))
    .collect();
    let golden = golden_argv(GOLDEN);
    assert_eq!(planned, golden);
    for mechanism in Mechanism::ALL {
        let verb = match mechanism {
            Mechanism::LgAltInput => "\tset\tinput-alt\t",
            Mechanism::InputSource => "\tset\tinput\t",
        };
        assert!(
            golden.iter().any(|line| line.contains(verb)),
            "the golden file plans nothing through {mechanism}; this parity proves little"
        );
    }
}
