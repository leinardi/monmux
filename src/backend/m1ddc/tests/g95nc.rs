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

use std::path::{Path, PathBuf};

use super::TESTED_UUID;
use crate::backend::m1ddc::decide::{displays, plan_for};
use crate::backend::m1ddc::parse::{Record, parse_display_list};
use crate::policy::{self, Request};

/// Stands in for the path preflight resolved; nothing runs it.
const BINARY: &str = "/opt/homebrew/bin/m1ddc";

/// A `display list detailed` entry shaped like ema987's capture of the Samsung G95NC, with the
/// synthetic UUID and serial in place of the real ones, reporting `product_code` in decimal and in
/// hex as m1ddc does.
fn g95nc_listing(product_code: u16) -> String {
    [
        format!("[1] Odyssey G95NC ({TESTED_UUID})"),
        " - Product name:  Odyssey G95NC".to_owned(),
        " - Manufacturer:  SAM".to_owned(),
        " - AN Serial:     TESTSERIAL01".to_owned(),
        " - Vendor:        19501 (0x4c2d)".to_owned(),
        format!(" - Model:         {product_code} (0x{product_code:04x})"),
        " - Serial:        16909060 (0x01020304)".to_owned(),
        " - Display ID:    4".to_owned(),
        format!(" - System UUID:   {TESTED_UUID}"),
        format!(" - EDID UUID:     {TESTED_UUID}"),
        " - IO Location:   IOService:/AppleARMPE/arm-io/AppleT600xIO/dispext1@8B000000/AppleCLCD2"
            .to_owned(),
        " - Adapter:       14595".to_owned(),
        String::new(),
    ]
    .join("\n")
}

/// That listing, parsed.
fn g95nc_records(product_code: u16) -> Vec<Record> {
    let records = parse_display_list(&g95nc_listing(product_code)).expect("a display list");
    assert_eq!(records.len(), 1);
    records
}

/// The end-to-end golden test for vcp-input-source through m1ddc, the path the G95NC was verified
/// on: parse the listing, identify, decide and plan, and pin the exact arguments. m1ddc takes the
/// value in decimal: 15, 17, 18 and 50 are 0x0F, 0x11, 0x12 and 0x32.
///
/// Go: `TestGoldenCommandForTheG95NC`
#[test]
fn the_golden_command_for_the_g95nc() {
    for product_code in [0x7476, 0x73D0, 0x747A, 0x73D3, 0x747D, 0x741E] {
        for (input, value) in [
            ("dp", "15"),
            ("hdmi1", "17"),
            ("hdmi2", "18"),
            ("hdmi3", "50"),
        ] {
            let case = format!("0x{product_code:04X}/{input}");
            let records = g95nc_records(product_code);
            let request = Request {
                input: input.parse().expect("a well-formed input name"),
                serial: None,
                assume_model: None,
            };
            let decision = policy::resolve(&displays(&records), &request).expect("a decision");
            assert_eq!(decision.model().full_name(), "Samsung G95NC", "{case}");
            assert!(!decision.assumed(), "{case}");
            let command =
                plan_for(Path::new(BINARY), &records[0], decision.operation()).expect("a plan");
            assert_eq!(command.path, PathBuf::from(BINARY), "{case}");
            assert_eq!(
                command.args,
                ["display", TESTED_UUID, "set", "input", value],
                "{case}"
            );
            assert!(!command.to_string().contains(TESTED_UUID), "{case}");
        }
    }
}
