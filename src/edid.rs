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

//! The EDID block-0 parser: the small identity monmux matches against its catalog. It does no I/O;
//! a backend reads the bytes and hands them over.
//!
//! The parsed [`Identity`] never carries the raw bytes: they are the backend's business, and they
//! contain the monitor's serial number.

use std::num::NonZeroU32;

/// The length of block 0, the only block monmux reads.
const BLOCK_SIZE: usize = 128;
/// The fixed header every block 0 starts with.
const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
/// The starting offsets of the four block-0 descriptors.
const DESCRIPTORS: [usize; 4] = [54, 72, 90, 108];
/// The length of one descriptor.
const DESCRIPTOR_LEN: usize = 18;
/// The descriptor tag of the monitor's model name.
const TAG_MODEL_NAME: u8 = 0xFC;
/// The descriptor tag of the alphanumeric serial.
const TAG_SERIAL_STRING: u8 = 0xFF;

/// What monmux matches against its catalog, plus the two fields that identify a physical unit
/// rather than a model. Fields the EDID does not carry are `None`; the default is an identity with
/// nothing in it, what a backend reports for a display whose EDID could not be read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Identity {
    /// The three-letter PNP manufacturer ID, such as `GSM` for LG.
    pub manufacturer: String,
    /// The vendor's model code, such as `0x77D3`.
    pub product_code: u16,
    /// The numeric serial; never used for pinning. `None` when the EDID writes 0.
    pub serial_number: Option<NonZeroU32>,
    /// The alphanumeric serial from descriptor 0xFF, the only field `--serial` pins against.
    pub serial_string: Option<String>,
    /// The human-readable model name from descriptor 0xFC.
    pub model_name: Option<String>,
}

impl Identity {
    /// A copy without either serial: what every output shows unless `--show-serial` was given.
    #[must_use]
    pub fn redacted(&self) -> Self {
        Self {
            serial_number: None,
            serial_string: None,
            ..self.clone()
        }
    }

    /// Whether the display exposes either serial, so output can say "redacted" rather than
    /// "absent".
    #[must_use]
    pub fn has_serial(&self) -> bool {
        self.serial_number.is_some() || self.serial_string.is_some()
    }
}

/// Why bytes are not an EDID block 0 monmux can use.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EdidError {
    /// Fewer bytes than one 128-byte block.
    #[error("the EDID is shorter than one 128-byte block: got {0} bytes")]
    TooShort(usize),
    /// The fixed header is missing or corrupt.
    #[error("the EDID block 0 header is invalid")]
    Header,
    /// The block's bytes do not sum to zero.
    #[error("the EDID block 0 checksum is invalid: the bytes sum to {0:#04X}, want 0x00")]
    Checksum(u8),
    /// The PNP manufacturer ID is not three letters.
    #[error("the EDID PNP manufacturer ID is invalid: {0:#06X}")]
    Manufacturer(u16),
}

/// Reads block 0 of an EDID; trailing extension blocks are ignored. The header and the checksum are
/// checked, so a truncated or garbled read is reported rather than matched.
///
/// # Errors
///
/// An [`EdidError`] for bytes that are not a valid block 0.
pub fn parse(raw: &[u8]) -> Result<Identity, EdidError> {
    let block: &[u8; BLOCK_SIZE] = raw
        .get(..BLOCK_SIZE)
        .and_then(|block| block.try_into().ok())
        .ok_or(EdidError::TooShort(raw.len()))?;
    if block[..HEADER.len()] != HEADER {
        return Err(EdidError::Header);
    }
    let sum = block.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte));
    if sum != 0 {
        return Err(EdidError::Checksum(sum));
    }
    Ok(Identity {
        manufacturer: manufacturer(u16::from_be_bytes([block[8], block[9]]))?,
        product_code: u16::from_le_bytes([block[10], block[11]]),
        serial_number: NonZeroU32::new(u32::from_le_bytes([
            block[12], block[13], block[14], block[15],
        ])),
        serial_string: descriptor_text(block, TAG_SERIAL_STRING),
        model_name: descriptor_text(block, TAG_MODEL_NAME),
    })
}

/// The three five-bit letters packed big-endian into bytes 8 and 9, 1 to 26 for A to Z.
fn manufacturer(packed: u16) -> Result<String, EdidError> {
    [10_u16, 5, 0]
        .into_iter()
        .map(|shift| {
            let value = (packed >> shift) & 0x1F;
            u8::try_from(value)
                .ok()
                .filter(|letter| (1..=26).contains(letter))
                .map(|letter| char::from(b'A' + letter - 1))
                .ok_or(EdidError::Manufacturer(packed))
        })
        .collect()
}

/// The text of the first display descriptor with `tag`: up to its line feed, trailing spaces
/// removed. `None` when block 0 has no such descriptor, or its text is empty.
fn descriptor_text(block: &[u8; BLOCK_SIZE], tag: u8) -> Option<String> {
    DESCRIPTORS
        .iter()
        .map(|offset| &block[*offset..offset + DESCRIPTOR_LEN])
        // A display descriptor rather than a detailed timing: bytes 0-2 and 4 are zero, byte 3
        // is the tag.
        .find(|descriptor| {
            descriptor[..3] == [0, 0, 0] && descriptor[3] == tag && descriptor[4] == 0
        })
        .map(|descriptor| {
            let text = &descriptor[5..];
            let end = text
                .iter()
                .position(|byte| *byte == b'\n')
                .unwrap_or(text.len());
            String::from_utf8_lossy(&text[..end])
                .trim_end_matches(' ')
                .to_owned()
        })
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests;
