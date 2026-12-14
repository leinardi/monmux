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

//! Reads `m1ddc display list detailed`.
//!
//! The labels below are the ones m1ddc prints. They were confirmed on 2026-09-07 against
//! waydabber/m1ddc: first the README, for the command and the selector syntax, and then the source
//! it is generated from (`sources/m1ddc.m`: `printDisplayInfos` and the no-display path;
//! `sources/ioregistry.m`: `selectDisplay`, `getDisplayIdentifier`), because the README documents
//! the commands rather than the exact output. What is pinned here is what the code prints:
//!
//! ```text
//! [1] LG ULTRAWIDE (00000000-0000-4000-8000-000000000001)
//!  - Product name:  LG ULTRAWIDE
//!  - Manufacturer:  GSM
//!  - AN Serial:     TESTSERIAL01
//!  - Vendor:        7789 (0x1e6d)
//!  - Model:         30676 (0x77d4)
//!  - Serial:        16909060 (0x01020304)
//!  - Display ID:    1
//!  - System UUID:   00000000-0000-4000-8000-000000000001
//!  - EDID UUID:     00000000-0000-4000-8000-000000000001
//!  - IO Location:   IOService:/AppleARMPE/arm-io/dispext0
//!  - Adapter:       4294967295
//! ```
//!
//! Vendor, Model and Serial come from `CGDisplayVendorNumber`, `CGDisplayModelNumber` and
//! `CGDisplaySerialNumber`, the same three EDID fields the Linux backend reads out of sysfs. That is
//! what lets one catalog serve both.

use std::collections::HashMap;
use std::num::NonZeroU32;

use crate::backend::{Display, Status};
use crate::edid::Identity;

pub(super) const FIELD_PRODUCT_NAME: &str = "Product name";
pub(super) const FIELD_MANUFACTURER: &str = "Manufacturer";
pub(super) const FIELD_SERIAL_STRING: &str = "AN Serial";
pub(super) const FIELD_VENDOR: &str = "Vendor";
pub(super) const FIELD_MODEL: &str = "Model";
pub(super) const FIELD_SERIAL_NUMBER: &str = "Serial";
pub(super) const FIELD_UUID: &str = "System UUID";
pub(super) const FIELD_LOCATION: &str = "IO Location";

/// The start of the IORegistry path segment of an Apple Silicon Mac's own panel. m1ddc 1.2.0
/// lists that panel next to the external displays, with a system UUID, so without this check it
/// would look writable. The externals sit under `dispext0@`, `dispext1@` and so on; the built-in
/// one is always `disp0@`. It was seen in two layouts, whose parent nodes, addresses and leaves all
/// differ:
///
/// ```text
/// .../AppleT600xIO/disp0@8A000000/AppleCLCD2
/// .../AppleH16GFamilyIO/disp0@0/IOMobileFramebufferShim
/// ```
///
/// Neither the vendor nor the model can stand in for it: the panel reports Apple's vendor number,
/// which Apple's external displays report too, and its model number differs from one Mac to the
/// next.
const BUILT_IN_SEGMENT: &str = "disp0@";

/// What m1ddc writes, with a non-zero exit status, when the Mac has no external display attached.
/// It is pinned from `sources/m1ddc.m`, where the string is "No external display found, aborting"
/// followed by `EXIT_FAILURE`; only the stable part of it is matched.
///
/// That combination is not a malfunction: it is the honest answer to "what is attached", so
/// preflight accepts it and enumeration reports no displays, rather than the backend declaring
/// itself broken.
pub(super) const NO_DISPLAY_MESSAGE: &str = "No external display found";

/// What m1ddc prints, through `%@`, for a value the IORegistry did not supply.
const ABSENT_FIELD: &str = "(null)";

/// The width of one packed letter in a PNP identifier.
const LETTER_BITS: u16 = 5;
/// The mask of one packed letter.
const LETTER_MASK: u16 = 0x1F;

/// Output that does not look like m1ddc's display list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("m1ddc: unrecognized display list output: no display block found")]
pub(super) struct Unparsable;

/// One display as m1ddc described it, with the [`Display`] the rest of monmux sees. The record is
/// what a write re-verifies against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Record {
    /// What enumeration reports for this entry.
    pub(super) display: Display,
    /// The display's system UUID, the only selector monmux gives m1ddc; `None` for a display macOS
    /// gave no usable UUID, which is why such a display cannot be written to.
    pub(super) uuid: Option<String>,
}

/// The raw text of one display: its header and its detail fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Block {
    pub(super) number: u64,
    pub(super) name: String,
    pub(super) uuid: String,
    pub(super) fields: HashMap<String, String>,
}

/// Turns `m1ddc display list detailed` output into records, in the order m1ddc printed them.
///
/// Output with no display block at all is an error rather than an empty list: the caller has
/// already separated out m1ddc's "nothing is attached" answer, so reaching here with nothing
/// recognizable means the output was not what this parser was written against, and guessing would
/// be worse than refusing.
pub(super) fn parse_display_list(output: &str) -> Result<Vec<Record>, Unparsable> {
    let blocks = split(output);
    if blocks.is_empty() {
        return Err(Unparsable);
    }
    Ok(blocks.iter().map(Block::record).collect())
}

/// Cuts the output into one block per display. A detail line before any header, or a header that
/// does not parse, is ignored rather than guessed at.
fn split(output: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for line in output.split('\n') {
        if let Some((number, name, uuid)) = header(line) {
            // A number too large to read leaves the line ignored, not the block guessed at.
            if let Ok(number) = number.parse() {
                blocks.push(Block {
                    number,
                    name: name.to_owned(),
                    uuid: uuid.to_owned(),
                    fields: HashMap::new(),
                });
            }
            continue;
        }
        let Some(current) = blocks.last_mut() else {
            continue;
        };
        if let Some((label, value)) = field(line) {
            current.fields.insert(label.to_owned(), value.to_owned());
        }
    }
    blocks
}

/// A `[1] Product name (uuid)` header: its number, its name and its UUID, trimmed.
fn header(line: &str) -> Option<(&str, &str, &str)> {
    let rest = line.strip_prefix('[')?;
    let close = rest.find(']')?;
    let number = &rest[..close];
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let body = rest[close + 1..]
        .trim_end_matches(is_space)
        .strip_suffix(')')?;
    // The UUID is the text inside the last parenthesis whose contents hold no ')', preceded by
    // whitespace; the name is what lies between the number and that whitespace.
    let mut search = body;
    loop {
        let open = search.rfind('(')?;
        if body[open + 1..].contains(')') {
            return None;
        }
        let before = &body[..open];
        if before.len() >= 2 && before.starts_with(is_space) && before.ends_with(is_space) {
            return Some((number, before.trim(), body[open + 1..].trim()));
        }
        search = &body[..open];
    }
}

/// A " - Label:  value" detail line, its label and value trimmed.
fn field(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_start_matches(is_space).strip_prefix('-')?;
    if !rest.starts_with(is_space) {
        return None;
    }
    let (label, value) = rest.split_once(':')?;
    if label.chars().count() < 2 {
        return None;
    }
    Some((label.trim(), value.trim()))
}

/// Whether `letter` is ASCII whitespace, what m1ddc pads with.
const fn is_space(letter: char) -> bool {
    letter.is_ascii_whitespace()
}

impl Block {
    /// The field named `label`, or the empty string.
    fn field(&self, label: &str) -> &str {
        self.fields.get(label).map_or("", String::as_str)
    }

    /// The record for this block.
    ///
    /// A display with no usable UUID is reported and never written to. The UUID is the only
    /// selector monmux gives m1ddc: the list position would also address a display, but it changes
    /// when a monitor is plugged in or wakes up, so using it would mean sending an input switch to
    /// whichever display happened to be second.
    pub(super) fn record(&self) -> Record {
        let detailed = self.field(FIELD_UUID);
        let candidate = if detailed.is_empty() {
            self.uuid.as_str()
        } else {
            detailed
        };
        // Anything that is not a UUID (m1ddc's "(null)", an empty field, or a value from some
        // future version of the tool) leaves the display with no handle, and so unwritable.
        let uuid = is_uuid(candidate).then(|| candidate.to_owned());
        // The built-in panel is checked first, because it is the answer that stays true: a panel
        // with no UUID is still a panel, and "no-uuid" would send the user looking for a fault
        // that is not there.
        let (writable, status) = if self.built_in() {
            (false, Status::BuiltIn)
        } else if uuid.is_none() {
            (false, Status::NoUuid)
        } else {
            (true, Status::Ok)
        };
        Record {
            display: Display {
                identity: self.identity(),
                handle: uuid.clone().unwrap_or_default(),
                handle_private: true,
                label: format!("display {}", self.number),
                writable,
                status,
            },
            uuid,
        }
    }

    /// Whether the block is the Mac's own panel, from the segments of its IORegistry path. Each
    /// segment is checked from its start, so an external display's `dispext0@` is never mistaken
    /// for it. A false positive is the safe direction (an external display refused, never written
    /// to), and a missed panel is no worse than before the check existed: a normal switch never
    /// matches it, and only `--unsafe-model` could count it.
    pub(super) fn built_in(&self) -> bool {
        self.field(FIELD_LOCATION)
            .split('/')
            .any(|segment| segment.starts_with(BUILT_IN_SEGMENT))
    }

    /// m1ddc's fields as the identity the catalog is matched on.
    fn identity(&self) -> Identity {
        let name = present(self.field(FIELD_PRODUCT_NAME))
            .or_else(|| present(&self.name))
            .map(str::to_owned);
        Identity {
            manufacturer: self.manufacturer(),
            // A number that does not fit the EDID field it stands for matches nothing, rather than
            // being cut down to one that might.
            product_code: u16::try_from(decimal(self.field(FIELD_MODEL))).unwrap_or(0),
            serial_number: NonZeroU32::new(
                u32::try_from(decimal(self.field(FIELD_SERIAL_NUMBER))).unwrap_or(0),
            ),
            serial_string: present(self.field(FIELD_SERIAL_STRING)).map(str::to_owned),
            model_name: name,
        }
    }

    /// The three-letter PNP identifier the catalog matches on.
    ///
    /// m1ddc prints a Manufacturer string, but it is the IORegistry's `ManufacturerID` and is
    /// sometimes absent. Vendor is the same packed number EDID carries, so it is decoded whenever
    /// the string is not a plain three-letter code: a wrong value here would mean matching the
    /// catalog entry of a different vendor's monitor.
    pub(super) fn manufacturer(&self) -> String {
        let reported = present(self.field(FIELD_MANUFACTURER)).unwrap_or_default();
        if reported.len() == 3 && reported.bytes().all(|byte| byte.is_ascii_uppercase()) {
            return reported.to_owned();
        }
        u16::try_from(decimal(self.field(FIELD_VENDOR)))
            .map(decode_vendor)
            .unwrap_or_default()
    }
}

/// The packed EDID vendor number as its three letters, or nothing at all for a number that does not
/// decode to three letters: half a manufacturer identifier is worse than none.
fn decode_vendor(packed: u16) -> String {
    [2, 1, 0]
        .into_iter()
        .map(|position| {
            let value = (packed >> (LETTER_BITS * position)) & LETTER_MASK;
            u8::try_from(value)
                .ok()
                .filter(|letter| (1..=26).contains(letter))
                .map(|letter| char::from(b'A' + letter - 1))
        })
        .collect::<Option<String>>()
        .unwrap_or_default()
}

/// The decimal half of a field m1ddc prints as "30676 (0x77d4)"; 0 when there is none or it does
/// not fit 64 bits.
fn decimal(field: &str) -> u64 {
    let field = field.trim();
    let end = field
        .find(|letter: char| !letter.is_ascii_digit())
        .unwrap_or(field.len());
    field[..end].parse().unwrap_or(0)
}

/// A field's value, or `None` when it is empty or m1ddc printed its marker for a value the
/// IORegistry did not supply: an absent field stays absent instead of becoming the text "(null)".
fn present(value: &str) -> Option<&str> {
    (!value.is_empty() && value != ABSENT_FIELD).then_some(value)
}

/// Whether `text` is shaped as a UUID: 8-4-4-4-12 hex digits.
///
/// It is enforced rather than assumed, because this string becomes m1ddc's display selector and
/// m1ddc accepts a list index in the same position. A value that is not UUID-shaped is not used at
/// all: addressing a monitor by its position in a list that changes when something is plugged in
/// is the failure the UUID-only rule exists to prevent.
pub(super) fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(group, length)| {
            group.len() == length && group.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

/// Whether `output` is m1ddc's "nothing is attached" answer rather than a failure.
pub(super) fn no_displays_reported(output: &str) -> bool {
    output.contains(NO_DISPLAY_MESSAGE)
}
