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

use std::collections::HashMap;
use std::num::NonZeroU32;

use super::{EMPTY_FIXTURE, LIST_FIXTURE, TESTED_UUID, listed};
use crate::backend::m1ddc::parse::{
    Block, FIELD_MANUFACTURER, FIELD_UUID, FIELD_VENDOR, NO_DISPLAY_MESSAGE, Unparsable,
    no_displays_reported, parse_display_list,
};
use crate::backend::{Display, Status};
use crate::catalog::{self, Match};
use crate::edid::Identity;

/// Go: `TestTheCapturedListYieldsTheSupportedDisplay`
#[test]
fn the_captured_list_yields_the_supported_display() {
    let first = listed().remove(0);
    assert_eq!(
        first.display,
        Display {
            identity: Identity {
                manufacturer: "GSM".to_owned(),
                product_code: 0x77D4,
                serial_number: NonZeroU32::new(0x0102_0304),
                serial_string: Some("TESTSERIAL01".to_owned()),
                model_name: Some("LG ULTRAWIDE".to_owned()),
            },
            handle: TESTED_UUID.to_owned(),
            handle_private: true,
            label: "display 1".to_owned(),
            writable: true,
            status: Status::Ok,
        }
    );
    assert_eq!(first.uuid.as_deref(), Some(TESTED_UUID));
}

/// The model name is the one identity field the two backends read from different places: EDID
/// descriptor 0xFC on Linux, m1ddc's "Product name" here. A catalog entry that pins a name compares
/// against whatever this produces, so the two must agree for the same unit, trimmed.
///
/// Go: `TestTheCapturedListYieldsTheSameModelNameAsTheEDID`
#[test]
fn the_captured_list_yields_the_same_model_name_as_the_edid() {
    assert_eq!(
        listed()[0].display.identity.model_name.as_deref(),
        Some("LG ULTRAWIDE")
    );
}

/// m1ddc prints "Product name" from the IORegistry, which does not always supply it. The header
/// name is the fallback, and when neither is there the identity carries no model name at all,
/// which matches no pinned catalog entry and so refuses rather than guessing.
///
/// Go: `TestTheModelNameFallsBackToTheHeaderAndThenToNothing`
#[test]
fn the_model_name_falls_back_to_the_header_and_then_to_nothing() {
    let detail = " - Manufacturer:  GSM
 - AN Serial:     TESTSERIAL01
 - Vendor:        7789 (0x1e6d)
 - Model:         30676 (0x77d4)
 - Serial:        16909060 (0x01020304)
 - Display ID:    1
 - System UUID:   00000000-0000-4000-8000-000000000001
 - EDID UUID:     00000000-0000-4000-8000-000000000001
";
    let header = "[1] LG ULTRAWIDE (00000000-0000-4000-8000-000000000001)\n";
    for (name, output, want) in [
        (
            "the product name is used when m1ddc prints it",
            format!("{header} - Product name:  LG ULTRAWIDE\n{detail}"),
            Some("LG ULTRAWIDE"),
        ),
        (
            "the header name is used when it is missing",
            format!("{header}{detail}"),
            Some("LG ULTRAWIDE"),
        ),
        (
            "the header name is used when the IORegistry supplied nothing",
            format!("{header} - Product name:  (null)\n{detail}"),
            Some("LG ULTRAWIDE"),
        ),
        (
            "neither leaves the identity with no model name",
            format!("[1]  (00000000-0000-4000-8000-000000000001)\n{detail}"),
            None,
        ),
    ] {
        let records = parse_display_list(&output).expect("a display list");
        assert_eq!(records.len(), 1, "{name}");
        assert_eq!(
            records[0].display.identity.model_name.as_deref(),
            want,
            "{name}"
        );
        // Whatever the name, the display is still writable: an absent model string is not a
        // broken display, it just cannot satisfy a pinned identity.
        assert!(records[0].display.writable, "{name}");
    }
}

/// The catalog is matched on the same three EDID fields on both operating systems. If m1ddc's
/// numbers were mapped onto the wrong ones, this is where it shows.
///
/// Go: `TestTheCapturedDisplayMatchesTheCatalog`
#[test]
fn the_captured_display_matches_the_catalog() {
    let Match::Exact(model) = catalog::match_identity(&listed()[0].display.identity) else {
        panic!("the captured display no longer matches");
    };
    assert_eq!(model.full_name(), "LG 38WR85QC-W");
}

/// A display macOS gave no UUID cannot be addressed at all: the list position would address it,
/// but it changes when a monitor is plugged in.
///
/// Go: `TestADisplayWithoutAUUIDIsReportedAndNotWritable`
#[test]
fn a_display_without_a_uuid_is_reported_and_not_writable() {
    let second = listed().remove(1);
    assert_eq!(second.uuid, None);
    assert_eq!(second.display.handle, "");
    assert!(!second.display.writable);
    assert_eq!(second.display.status, Status::NoUuid);
    assert_eq!(second.display.label, "display 2");
}

/// The handle becomes m1ddc's selector, and m1ddc accepts a list index in the same position.
/// Anything that is not a UUID must therefore leave the display unwritable rather than be passed
/// through.
///
/// Go: `TestOnlyAUUIDShapedHandleIsAccepted`
#[test]
fn only_a_uuid_shaped_handle_is_accepted() {
    let extra = format!("{TESTED_UUID}extra");
    for candidate in ["1", "2", "(null)", "", "not-a-uuid", &extra] {
        let parsed = Block {
            number: 1,
            uuid: candidate.to_owned(),
            fields: HashMap::from([(FIELD_UUID.to_owned(), candidate.to_owned())]),
            ..Block::default()
        };
        let record = parsed.record();
        assert_eq!(record.uuid, None, "{candidate:?}");
        assert_eq!(record.display.handle, "", "{candidate:?}");
        assert!(!record.display.writable, "{candidate:?}");
        assert_eq!(record.display.status, Status::NoUuid, "{candidate:?}");
    }
    let accepted = Block {
        number: 1,
        uuid: TESTED_UUID.to_owned(),
        ..Block::default()
    };
    assert_eq!(accepted.record().uuid.as_deref(), Some(TESTED_UUID));
}

/// (null) is m1ddc's marker for a field the IORegistry did not supply, and it is an absent value
/// rather than a serial reading "(null)". The alphanumeric serial is the only one a pin matches
/// on, so a display without one is a display that cannot be pinned, which the policy can only say
/// if the field is absent here.
///
/// Go: `TestAbsentFieldsStayAbsent`
#[test]
fn absent_fields_stay_absent() {
    let second = listed().remove(1).display.identity;
    assert_eq!(second.serial_string, None);
    assert_eq!(second.manufacturer, "XXX");
}

/// The manufacturer string comes from the IORegistry and is sometimes missing. The packed vendor
/// number is the same value EDID carries, so it is what the catalog match falls back to.
///
/// Go: `TestManufacturerFallsBackToTheVendorNumber`
#[test]
fn the_manufacturer_falls_back_to_the_vendor_number() {
    for (name, manufacturer, vendor, want) in [
        (
            "the reported identifier is used",
            "GSM",
            "7789 (0x1e6d)",
            "GSM",
        ),
        (
            "absent falls back to the number",
            "(null)",
            "7789 (0x1e6d)",
            "GSM",
        ),
        ("empty falls back to the number", "", "7789 (0x1e6d)", "GSM"),
        (
            "a non-PNP string is decoded",
            "LG Electronics",
            "7789 (0x1e6d)",
            "GSM",
        ),
        ("neither yields nothing", "(null)", "0 (0x0000)", ""),
        (
            "an undecodable number yields nothing",
            "(null)",
            "65535 (0xffff)",
            "",
        ),
        (
            "a number wider than 16 bits yields nothing",
            "(null)",
            "73325 (0x11e6d)",
            "",
        ),
    ] {
        let parsed = Block {
            fields: HashMap::from([
                (FIELD_MANUFACTURER.to_owned(), manufacturer.to_owned()),
                (FIELD_VENDOR.to_owned(), vendor.to_owned()),
            ]),
            ..Block::default()
        };
        assert_eq!(parsed.manufacturer(), want, "{name}");
    }
}

/// A product code wider than the 16-bit EDID field matches nothing, rather than being cut down to
/// one that might.
#[test]
fn a_product_code_that_does_not_fit_matches_nothing() {
    let output = LIST_FIXTURE.replacen("30676 (0x77d4)", "96212 (0x177d4)", 1);
    let records = parse_display_list(&output).expect("a display list");
    assert_eq!(records[0].display.identity.product_code, 0);
}

/// Go: `TestOutputWithNoDisplayBlockIsAnError`
#[test]
fn output_with_no_display_block_is_an_error() {
    for output in [
        "",
        "usage: m1ddc ...\n",
        " - Product name:  orphan\n",
        "[1] (uuid)\n",
    ] {
        assert_eq!(parse_display_list(output), Err(Unparsable), "{output:?}");
    }
}

/// The exact message is pinned in a constant, and the capture is what pins the constant to the
/// tool.
///
/// Go: `TestTheNoDisplayMessageMatchesTheCapture`
#[test]
fn the_no_display_message_matches_the_capture() {
    assert!(
        no_displays_reported(EMPTY_FIXTURE),
        "{NO_DISPLAY_MESSAGE:?} no longer recognizes the capture"
    );
    assert!(!no_displays_reported(LIST_FIXTURE));
}
