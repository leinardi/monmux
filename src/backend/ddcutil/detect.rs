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

//! Reads `ddcutil detect --verbose`, which is how monmux finds the I²C bus of a connector sysfs
//! names no single bus for: every connector of the NVIDIA proprietary driver, for one.
//!
//! The output was pinned from ddcutil 2.2.5 and 3.0.2, which print the same lines with a different
//! indent. One block per bus that carries an EDID:
//!
//! ```text
//! Display 1
//!    I2C bus:  /dev/i2c-9
//!       DRM_connector:                             card2-HDMI-A-2
//!       ...
//!    EDID hex dump:
//!         +0          +4          +8          +c            0   4   8   c
//! +0000   00 ff 00 4c 2d d0 73 04 03 02 01   ........L-.s....
//! ...
//! ```
//!
//! A block opens with an unindented header: "Display N" for a bus ddcutil can talk DDC on, and
//! "Invalid display" or another phrase for one it cannot.

/// The read-only invocation that lists every bus with an EDID.
pub(super) const DETECT_ARGS: [&str; 2] = ["detect", "--verbose"];

/// The length of the EDID block monmux reads and compares.
pub(super) const EDID_BLOCK_SIZE: usize = 128;

/// How many bytes one row of the hex dump carries.
const DUMP_ROW_SIZE: usize = 16;

/// One block of `ddcutil detect --verbose`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct DetectedBus {
    /// A "Display N" block: a bus ddcutil can talk DDC on.
    pub(super) valid: bool,
    /// The I²C bus, such as `i2c-9`.
    pub(super) bus: Option<String>,
    /// The DRM connector ddcutil names for the bus.
    pub(super) connector: Option<String>,
    /// EDID block 0; `None` when the dump was missing, out of order or short: half an EDID compared
    /// with a whole one would prove nothing.
    pub(super) edid: Option<Vec<u8>>,
}

/// A block while it is read: the dump so far, and whether it already cannot be trusted.
#[derive(Default)]
struct Reading {
    block: DetectedBus,
    dump: Vec<u8>,
    broken: bool,
}

impl Reading {
    /// Appends one row of the hex dump. Rows have to arrive in order, from offset zero; anything
    /// else marks the dump broken. Rows past block 0 are not kept, because block 0 is what monmux
    /// compares.
    fn add_row(&mut self, offset: usize, row: [u8; DUMP_ROW_SIZE]) {
        if offset >= EDID_BLOCK_SIZE {
            return;
        }
        if offset != self.dump.len() {
            self.broken = true;
            return;
        }
        self.dump.extend_from_slice(&row);
    }

    /// The block, with its EDID only if the dump was whole and in order.
    fn finish(self) -> DetectedBus {
        let whole = !self.broken && self.dump.len() == EDID_BLOCK_SIZE;
        DetectedBus {
            edid: whole.then_some(self.dump),
            ..self.block
        }
    }
}

/// Reads `ddcutil detect --verbose` into one entry per block. Lines before the first header, and
/// lines it does not know, are ignored.
pub(super) fn parse_detect(output: &str) -> Vec<DetectedBus> {
    let mut blocks: Vec<Reading> = Vec::new();
    for line in output.split('\n') {
        let line = line.trim_end_matches('\r');
        if let Some((offset, row)) = dump_row(line) {
            if let Some(current) = blocks.last_mut() {
                current.add_row(offset, row);
            }
            continue;
        }
        // A row of the dump that does not read as one is a broken dump, not the header of a new
        // block.
        if line.starts_with('+') {
            if let Some(current) = blocks.last_mut() {
                current.broken = true;
            }
            continue;
        }
        if line
            .chars()
            .next()
            .is_some_and(|first| !first.is_ascii_whitespace())
        {
            blocks.push(Reading {
                block: DetectedBus {
                    valid: valid_header(line),
                    ..DetectedBus::default()
                },
                ..Reading::default()
            });
            continue;
        }
        let Some(current) = blocks.last_mut() else {
            continue;
        };
        if let Some(bus) = bus_line(line) {
            current.block.bus = Some(bus.to_owned());
        }
        if let Some(connector) = connector_line(line) {
            current.block.connector = Some(connector.to_owned());
        }
    }
    blocks.into_iter().map(Reading::finish).collect()
}

/// The bus whose EDID block 0 is exactly the connector's.
///
/// Every condition fails closed. The EDID has to appear on exactly one bus, because two buses
/// carrying it (a mirrored or MST setup) leave no way to tell which one the connector is. That bus
/// has to be one ddcutil can talk DDC on. And ddcutil has to name the same connector for it:
/// ddcutil makes its own association, and the two agreeing is a second opinion rather than a guess.
pub(super) fn bus_by_edid<'blocks>(
    blocks: &'blocks [DetectedBus],
    edid: &[u8],
    name: &str,
) -> Option<&'blocks str> {
    let mut carrying = blocks
        .iter()
        .filter(|block| block.edid.as_deref() == Some(edid));
    let found = carrying.next()?;
    if carrying.next().is_some() || !found.valid || found.connector.as_deref() != Some(name) {
        return None;
    }
    found.bus.as_deref()
}

/// Whether `name` is an I²C bus name, such as `i2c-5`: an adapter under a connector, or the
/// target of its ddc link.
pub(super) fn is_bus(name: &str) -> bool {
    name.strip_prefix("i2c-").is_some_and(all_digits)
}

/// Whether `text` is one or more ASCII digits.
fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// `text` without the leading ASCII whitespace it must start with; `None` when it has none.
fn after_space(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(|letter: char| letter.is_ascii_whitespace());
    (rest.len() < text.len()).then_some(rest)
}

/// Whether `text` is nothing but ASCII whitespace, or empty.
fn blank(text: &str) -> bool {
    text.chars().all(|letter| letter.is_ascii_whitespace())
}

/// One row of the EDID hex dump: `+` and a four-digit lowercase hex offset, whitespace, and sixteen
/// lowercase hex bytes separated by single spaces; the ASCII rendering after them is ignored.
fn dump_row(line: &str) -> Option<(usize, [u8; DUMP_ROW_SIZE])> {
    let rest = line.strip_prefix('+')?;
    let offset = rest
        .get(..4)
        .filter(|digits| digits.bytes().all(lower_hex))?;
    let values = after_space(rest.get(4..)?)?.as_bytes();
    let mut row = [0_u8; DUMP_ROW_SIZE];
    for (index, byte) in row.iter_mut().enumerate() {
        let pair = values.get(index * 3..index * 3 + 2)?;
        if !pair.iter().copied().all(lower_hex) {
            return None;
        }
        if index + 1 < DUMP_ROW_SIZE && values.get(index * 3 + 2) != Some(&b' ') {
            return None;
        }
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some((usize::from_str_radix(offset, 16).ok()?, row))
}

/// Whether `byte` is a lowercase hex digit, the only case ddcutil prints.
const fn lower_hex(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

/// Whether a header is "Display N": a bus ddcutil can talk DDC on.
fn valid_header(line: &str) -> bool {
    line.strip_prefix("Display ").is_some_and(|rest| {
        let digits = rest.trim_end_matches(|letter: char| letter.is_ascii_whitespace());
        all_digits(digits)
    })
}

/// The bus an indented `I2C bus:  /dev/i2c-N` line names.
fn bus_line(line: &str) -> Option<&str> {
    let rest = after_space(line)?.strip_prefix("I2C bus:")?;
    let path = after_space(rest)?.strip_prefix("/dev/")?;
    let end = path
        .find(|letter: char| letter.is_ascii_whitespace())
        .unwrap_or(path.len());
    let (bus, tail) = path.split_at(end);
    (is_bus(bus) && blank(tail)).then_some(bus)
}

/// The connector an indented `DRM_connector:  card1-DP-1` line names.
fn connector_line(line: &str) -> Option<&str> {
    let rest = after_space(line)?.strip_prefix("DRM_connector:")?;
    let value = after_space(rest)?;
    let end = value
        .find(|letter: char| letter.is_ascii_whitespace())
        .unwrap_or(value.len());
    let (connector, tail) = value.split_at(end);
    (!connector.is_empty() && blank(tail)).then_some(connector)
}
