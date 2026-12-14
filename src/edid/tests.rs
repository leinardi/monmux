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

use std::num::NonZeroU32;

use super::{EdidError, Identity, parse};

/// A real LG 38WR85QC-W EDID with both serials replaced by allowlisted synthetic values and the
/// checksum recomputed.
const FIXTURE: &[u8] = include_bytes!("../../tests/testdata/edid/lg-38wr85qc-w.edid");

fn fixture_identity() -> Identity {
    Identity {
        manufacturer: "GSM".to_owned(),
        product_code: 0x77D3,
        serial_number: NonZeroU32::new(0x0102_0304),
        serial_string: Some("TESTSERIAL01".to_owned()),
        model_name: Some("LG ULTRAWIDE".to_owned()),
    }
}

/// The model name is compared exactly, not by "contains": descriptor 0xFC pads with spaces and ends
/// with a line feed, and a catalog entry that pins a model name compares it with what the macOS
/// backend reports for the same unit, so a stray space would match on one OS and not the other.
///
/// Go: `TestParseFixture`
#[test]
fn the_fixture_parses_to_its_identity() {
    assert_eq!(parse(FIXTURE), Ok(fixture_identity()));
}

/// Go: `TestParseIgnoresExtensionBlocks`
#[test]
fn extension_blocks_are_ignored() {
    let mut extended = FIXTURE.to_vec();
    extended.extend([0xA5; 128]);
    assert_eq!(parse(&extended), Ok(fixture_identity()));
}

/// The byte that makes block 0 sum to zero.
fn checksum_for(block: &[u8]) -> u8 {
    0_u8.wrapping_sub(
        block[..127]
            .iter()
            .fold(0_u8, |sum, byte| sum.wrapping_add(*byte)),
    )
}

/// Go: `TestParseRejectsMalformed`
#[test]
fn malformed_blocks_are_refused() {
    let edited = |edit: &dyn Fn(&mut Vec<u8>)| {
        let mut block = FIXTURE.to_vec();
        edit(&mut block);
        block
    };
    let bad_header = edited(&|block| block[1] = 0x00);
    let bad_checksum = edited(&|block| block[127] = block[127].wrapping_add(1));
    let bad_manufacturer = edited(&|block| {
        block[8] = 0;
        block[9] = 0;
        block[127] = checksum_for(block);
    });
    assert_eq!(parse(&FIXTURE[..64]), Err(EdidError::TooShort(64)));
    assert_eq!(parse(&bad_header), Err(EdidError::Header));
    assert_eq!(parse(&bad_checksum), Err(EdidError::Checksum(1)));
    assert_eq!(parse(&bad_manufacturer), Err(EdidError::Manufacturer(0)));
}

/// Go: `TestRedactedZeroesBothSerials`
#[test]
fn redacted_drops_both_serials_and_nothing_else() {
    let identity = fixture_identity();
    let redacted = identity.redacted();
    assert_eq!(
        redacted,
        Identity {
            serial_number: None,
            serial_string: None,
            ..identity.clone()
        }
    );
    assert!(identity.has_serial());
    assert!(!redacted.has_serial());
}

/// A descriptor with nothing before its line feed is no text at all.
#[test]
fn an_empty_descriptor_is_absent() {
    let mut block = FIXTURE.to_vec();
    let model = [54, 72, 90, 108]
        .into_iter()
        .find(|offset| block[offset + 3] == 0xFC)
        .unwrap_or_else(|| panic!("the fixture has no model-name descriptor"));
    block[model + 5] = b'\n';
    block[127] = checksum_for(&block);
    assert_eq!(parse(&block).map(|identity| identity.model_name), Ok(None));
}
