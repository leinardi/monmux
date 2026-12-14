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

//! The m1ddc backend's tests. The parser and every decision taken from it run on any host; the
//! macOS-only glue, driven by the recording runner, on macOS only. No test runs m1ddc.

use super::parse::{Record, parse_display_list};

mod arguments;
mod argv;
mod built_in;
mod decide;
mod g95nc;
mod parse;
#[cfg(target_os = "macos")]
mod system;

/// A sanitized capture of `m1ddc display list detailed`: the LG and a display with no UUID.
const LIST_FIXTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/testdata/m1ddc/display-list-detailed.txt"
));

/// What m1ddc says with nothing attached.
const EMPTY_FIXTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/testdata/m1ddc/no-external-display.txt"
));

/// An M4 Max with the LG: the built-in panel listed second.
const BUILT_IN_H16G: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/testdata/m1ddc/display-list-built-in-h16g.txt"
));

/// An earlier Pro/Max-class chip with the Samsung G95NC: the built-in panel listed first.
const BUILT_IN_T600X: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/testdata/m1ddc/display-list-built-in-t600x.txt"
));

/// The synthetic UUID of the supported display in the captures.
const TESTED_UUID: &str = "00000000-0000-4000-8000-000000000001";

/// The capture, parsed: almost every test starts from it.
fn listed() -> Vec<Record> {
    let records = parse_display_list(LIST_FIXTURE).expect("the captured display list parses");
    assert_eq!(records.len(), 2);
    records
}
