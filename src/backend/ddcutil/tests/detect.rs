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

use super::{DETECT_AMD, DETECT_NVIDIA};
use crate::backend::ddcutil::detect::{DETECT_ARGS, EDID_BLOCK_SIZE, bus_by_edid, parse_detect};
use crate::backend::tests::LG_EDID;

/// The synthetic EDID's block 0, which both captures carry.
fn block_zero() -> &'static [u8] {
    &LG_EDID[..EDID_BLOCK_SIZE]
}

/// The fallback runs one read-only command, and only that one.
///
/// Go: `TestDetectRunsOnlyTheReadOnlyListing`
#[test]
fn detect_runs_only_the_read_only_listing() {
    assert_eq!(DETECT_ARGS, ["detect", "--verbose"]);
}

/// Both versions' output yields the bus, the connector and the whole of block 0, whatever the
/// indent.
///
/// Go: `TestParseDetectReadsBothCaptures`
#[test]
fn both_captures_are_read() {
    for (capture, bus, connector) in [
        (DETECT_AMD, "i2c-10", "card1-DP-1"),
        (DETECT_NVIDIA, "i2c-9", "card2-HDMI-A-2"),
    ] {
        let blocks = parse_detect(capture);
        assert_eq!(blocks.len(), 1, "{connector}");
        let block = &blocks[0];
        assert!(block.valid, "{connector}");
        assert_eq!(block.bus.as_deref(), Some(bus));
        assert_eq!(block.connector.as_deref(), Some(connector));
        assert_eq!(block.edid.as_deref(), Some(block_zero()), "{connector}");
    }
}

/// A dump that is short, out of order or not hex is no EDID at all: half an EDID compared with a
/// whole one would prove nothing.
///
/// Go: `TestParseDetectDropsAnUntrustworthyDump`
#[test]
fn an_untrustworthy_dump_is_dropped() {
    let row = DETECT_NVIDIA
        .lines()
        .find(|line| line.starts_with("+0010"))
        .expect("the second row of the dump");
    for (name, output) in [
        (
            "a row missing",
            DETECT_NVIDIA.replacen(&format!("{row}\n"), "", 1),
        ),
        ("rows swapped", DETECT_NVIDIA.replacen("+0000", "+0010", 1)),
        (
            "a row cut short",
            DETECT_NVIDIA.replacen(row, &row[..20], 1),
        ),
    ] {
        let blocks = parse_detect(&output);
        assert_eq!(blocks.len(), 1, "{name}");
        assert_eq!(blocks[0].edid, None, "{name}");
    }
}

/// A bus ddcutil cannot talk DDC on is parsed, so it still counts when the same EDID appears
/// twice, but is never a bus to write on.
///
/// Go: `TestParseDetectMarksAnInvalidDisplay`
#[test]
fn an_invalid_display_is_marked() {
    let blocks = parse_detect(&DETECT_NVIDIA.replacen("Display 1", "Invalid display", 1));
    assert_eq!(blocks.len(), 1);
    assert!(!blocks[0].valid);
    assert!(blocks[0].edid.is_some());
}

/// Go: `TestBusByEDIDAcceptsOnlyOneUnambiguousMatch`
#[test]
fn only_one_unambiguous_match_is_accepted() {
    let twice = format!(
        "{DETECT_NVIDIA}{}",
        DETECT_NVIDIA.replacen("/dev/i2c-9", "/dev/i2c-8", 1)
    );
    let invalid = DETECT_NVIDIA.replacen("Display 1", "Invalid display", 1);
    for (name, output, connector, want) in [
        (
            "the matching bus",
            DETECT_NVIDIA,
            "card2-HDMI-A-2",
            Some("i2c-9"),
        ),
        (
            "ddcutil names another connector",
            DETECT_NVIDIA,
            "card2-HDMI-A-1",
            None,
        ),
        ("the EDID on two buses", &twice, "card2-HDMI-A-2", None),
        (
            "the EDID only on a bus ddcutil cannot talk on",
            &invalid,
            "card2-HDMI-A-2",
            None,
        ),
        (
            "nothing at all",
            "No displays found.\n",
            "card2-HDMI-A-2",
            None,
        ),
    ] {
        assert_eq!(
            bus_by_edid(&parse_detect(output), block_zero(), connector),
            want,
            "{name}"
        );
    }
    let mut other = block_zero().to_vec();
    other[12] ^= 0xFF;
    assert_eq!(
        bus_by_edid(&parse_detect(DETECT_NVIDIA), &other, "card2-HDMI-A-2"),
        None
    );
}
