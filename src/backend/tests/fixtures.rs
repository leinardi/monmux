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

//! Fixtures are captures of real hardware, so they arrive carrying somebody's serial number. The
//! rule is written down in tests/testdata/backend/README.md; this is what enforces it. Only these
//! values may appear.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use super::TESTDATA;
use crate::edid;

const SYNTHETIC_SERIAL_NUMBER: u32 = 0x0102_0304;
const SYNTHETIC_SERIAL_STRING: &str = "TESTSERIAL01";
const SYNTHETIC_BINARY_SERIAL: &str = "16909060";
/// m1ddc prints a numeric field twice, as "16909060 (0x01020304)". Both halves are checked rather
/// than one of them ignored.
const SYNTHETIC_HEX_SERIAL: &str = "(0x01020304)";
/// What m1ddc prints for a value the IORegistry did not supply: the absence of a serial, so it is
/// allowed wherever one is.
const ABSENT_FIELD: &str = "(null)";
/// The length of a UUID: 8-4-4-4-12 hex digits.
const UUID_LENGTH: usize = 36;

/// Every file under `directory`, at any depth.
fn files(directory: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).expect("a readable directory") {
        let path = entry.expect("a readable entry").path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

/// Go: `TestFixturesCarryOnlySyntheticSerials`
#[test]
fn fixtures_carry_only_synthetic_serials() {
    let fixtures: Vec<PathBuf> = files(Path::new(TESTDATA))
        .into_iter()
        .filter(|path| path.file_name().is_some_and(|name| name != "README.md"))
        .collect();
    assert!(
        fixtures.len() >= 8,
        "inspected only {} fixtures; this guard proves nothing",
        fixtures.len()
    );
    let mut problems = Vec::new();
    let mut text_edids = 0;
    for path in &fixtures {
        let contents = fs::read(path).expect("a readable fixture");
        let extension = path.extension().and_then(|extension| extension.to_str());
        if extension == Some("edid") {
            problems.extend(edid_problems(path, &contents));
        } else if extension == Some("json") {
            problems.extend(json_problems(path, &String::from_utf8_lossy(&contents)));
        } else {
            let text = String::from_utf8_lossy(&contents);
            text_edids += dumped_edids(&text).len() + hex_edids(&text).len();
            problems.extend(text_problems(path, &text));
        }
    }
    // The two detect captures dump an EDID each and the argv golden passes them as --edid.
    assert!(
        text_edids >= 3,
        "decoded only {text_edids} EDIDs in the text captures; the EDID check proves nothing"
    );
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The problems of a binary EDID fixture: both of its serials must be the synthetic ones.
fn edid_problems(path: &Path, contents: &[u8]) -> Vec<String> {
    let identity = match edid::parse(contents) {
        Ok(identity) => identity,
        Err(error) => {
            return vec![format!(
                "{} does not parse as an EDID: {error}",
                path.display()
            )];
        }
    };
    let mut problems = Vec::new();
    if identity.serial_number != NonZeroU32::new(SYNTHETIC_SERIAL_NUMBER) {
        problems.push(format!(
            "{} carries the numeric serial {:?}",
            path.display(),
            identity.serial_number
        ));
    }
    if identity.serial_string.as_deref() != Some(SYNTHETIC_SERIAL_STRING) {
        problems.push(format!(
            "{} carries the serial string {:?}",
            path.display(),
            identity.serial_string
        ));
    }
    problems
}

/// The problems of a text fixture: every serial and every UUID in it must be a documented
/// synthetic value, and so must the serials of every EDID it holds as hex, a dump's rows or one
/// unbroken string: a capture whose labelled serial lines were sanitized can still carry the real
/// serial in its EDID bytes.
fn text_problems(path: &Path, contents: &str) -> Vec<String> {
    let mut problems: Vec<String> = uuid_like(contents)
        .into_iter()
        .filter(|uuid| !allowed_uuid(uuid))
        .map(|uuid| format!("{} carries the UUID {uuid}", path.display()))
        .collect();
    for (line, block) in dumped_edids(contents)
        .into_iter()
        .chain(hex_edids(contents))
    {
        match block {
            Some(block) => problems.extend(edid_problems(
                &PathBuf::from(format!("{}:{line}", path.display())),
                &block,
            )),
            None => problems.push(format!(
                "{}:{line} holds an EDID cut short; a fixture's EDID must be whole to be checked",
                path.display()
            )),
        }
    }
    for line in contents.split('\n') {
        let Some(value) = serial_value(line) else {
            continue;
        };
        let value = match value.split_once(' ') {
            Some((decimal, hex)) if hex == SYNTHETIC_HEX_SERIAL => decimal,
            Some(_) => {
                problems.push(format!("{} reports the serial {value:?}", path.display()));
                continue;
            }
            None => value,
        };
        if ![
            SYNTHETIC_SERIAL_STRING,
            SYNTHETIC_BINARY_SERIAL,
            ABSENT_FIELD,
        ]
        .contains(&value)
        {
            problems.push(format!("{} reports the serial {value:?}", path.display()));
        }
    }
    problems
}

/// The length of an EDID block.
const EDID_BLOCK: usize = 128;
/// How every EDID starts.
const EDID_HEADER: &str = "00ffffffffffff00";

/// The EDID blocks of a hex dump, as `ddcutil detect --verbose` prints one: rows of an offset
/// (`+0000`) and sixteen bytes. A dump starts at offset 0 and its first 128 bytes are the block,
/// by the line it starts on; `None` for a dump that stops before the block is whole.
fn dumped_edids(contents: &str) -> Vec<(usize, Option<Vec<u8>>)> {
    let mut found = Vec::new();
    let mut current: Option<(usize, Vec<u8>)> = None;
    for (index, line) in contents.lines().enumerate() {
        let Some((offset, bytes)) = dump_row(line) else {
            if let Some((start, _)) = current.take() {
                found.push((start, None));
            }
            continue;
        };
        if offset == 0 {
            if let Some((start, _)) = current.take() {
                found.push((start, None));
            }
            current = Some((index + 1, Vec::with_capacity(EDID_BLOCK)));
        }
        let Some((start, block)) = current.as_mut() else {
            continue;
        };
        let short = bytes.len() < 16;
        if offset != block.len() {
            found.push((*start, None));
            current = None;
            continue;
        }
        block.extend(bytes);
        if short && block.len() < EDID_BLOCK {
            found.push((*start, None));
            current = None;
            continue;
        }
        if block.len() >= EDID_BLOCK {
            block.truncate(EDID_BLOCK);
            if let Some((start, block)) = current.take() {
                found.push((start, Some(block)));
            }
        }
    }
    if let Some((start, _)) = current {
        found.push((start, None));
    }
    found
}

/// One row of a hex dump: its offset and its bytes, at most sixteen; fewer when the dump was cut
/// short inside the row. `None` for any other line, the dump's column header (`+0  +4 ...`)
/// included: its tokens carry a sign, and a byte is two hex digits and nothing else.
fn dump_row(line: &str) -> Option<(usize, Vec<u8>)> {
    let mut tokens = line.split_whitespace();
    let offset = usize::from_str_radix(tokens.next()?.strip_prefix('+')?, 16).ok()?;
    let bytes = tokens
        .take(16)
        .map_while(|token| {
            (token.len() == 2 && token.chars().all(|digit| digit.is_ascii_hexdigit()))
                .then(|| u8::from_str_radix(token, 16).ok())
                .flatten()
        })
        .collect::<Vec<u8>>();
    (!bytes.is_empty()).then_some((offset, bytes))
}

/// The EDID blocks written as one unbroken hex string (ddcutil's `--edid` argument), found by their
/// header, by the line they are on; `None` for one cut short.
fn hex_edids(contents: &str) -> Vec<(usize, Option<Vec<u8>>)> {
    let mut found = Vec::new();
    for (index, line) in contents.lines().enumerate() {
        let lower = line.to_ascii_lowercase();
        let mut rest = lower.as_str();
        while let Some(at) = rest.find(EDID_HEADER) {
            let digits: String = rest[at..]
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .take(EDID_BLOCK * 2)
                .collect();
            let block = (digits.len() == EDID_BLOCK * 2).then(|| {
                digits
                    .as_bytes()
                    .chunks(2)
                    .filter_map(|pair| {
                        std::str::from_utf8(pair)
                            .ok()
                            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                    })
                    .collect::<Vec<u8>>()
            });
            found.push((index + 1, block));
            rest = &rest[at + digits.len().max(EDID_HEADER.len())..];
        }
    }
    found
}

/// The problems of a JSON golden (tests/testdata/json/): every UUID must be the synthetic one, and
/// every field whose name says "serial" must carry a synthetic value. Its lines are JSON rather
/// than a tool's capture, so they are read as a document, not line by line.
fn json_problems(path: &Path, contents: &str) -> Vec<String> {
    let mut problems: Vec<String> = uuid_like(contents)
        .into_iter()
        .filter(|uuid| !allowed_uuid(uuid))
        .map(|uuid| format!("{} carries the UUID {uuid}", path.display()))
        .collect();
    match serde_json::from_str::<serde_json::Value>(contents) {
        Ok(document) => serial_fields(path, &document, &mut problems),
        Err(error) => problems.push(format!("{} is not JSON: {error}", path.display())),
    }
    problems
}

/// Every field of `value`, at any depth, whose name contains "serial" in any case: only the two
/// identity fields may, each with its synthetic value.
fn serial_fields(path: &Path, value: &serde_json::Value, problems: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(fields) => {
            for (name, field) in fields {
                let allowed = match name.as_str() {
                    "serialNumber" => *field == serde_json::json!(SYNTHETIC_SERIAL_NUMBER),
                    "serialString" => *field == serde_json::json!(SYNTHETIC_SERIAL_STRING),
                    _ => !name.to_ascii_lowercase().contains("serial"),
                };
                if !allowed {
                    problems.push(format!("{} reports {name} {field}", path.display()));
                }
                serial_fields(path, field, problems);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                serial_fields(path, item, problems);
            }
        }
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => {}
    }
}

/// The value of a line that reports a serial: the first "serial" in any case, then the text after
/// the next colon, trimmed. `None` for a line that reports none.
fn serial_value(line: &str) -> Option<&str> {
    let at = line.to_ascii_lowercase().find("serial")?;
    let (_, value) = line[at..].split_once(':')?;
    (!value.is_empty()).then(|| value.trim())
}

/// Everything shaped like a UUID, left to right, so a real one cannot hide in a fixture.
fn uuid_like(contents: &str) -> Vec<&str> {
    let bytes = contents.as_bytes();
    let mut found = Vec::new();
    let mut start = 0;
    while start + UUID_LENGTH <= bytes.len() {
        let candidate = &bytes[start..start + UUID_LENGTH];
        if uuid_shaped(candidate) {
            found.push(&contents[start..start + UUID_LENGTH]);
            start += UUID_LENGTH;
        } else {
            start += 1;
        }
    }
    found
}

/// Whether 36 bytes are 8-4-4-4-12 hex digits.
fn uuid_shaped(candidate: &[u8]) -> bool {
    candidate.iter().enumerate().all(|(index, byte)| {
        if [8, 13, 18, 23].contains(&index) {
            *byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    })
}

/// Whether a UUID is the documented synthetic one, differing only in its final digit.
fn allowed_uuid(uuid: &str) -> bool {
    uuid.strip_prefix("00000000-0000-4000-8000-00000000000")
        .is_some_and(|last| last.len() == 1 && last.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The scan itself is what enforces the rule, so it is tested against values it must refuse.
#[test]
fn the_scan_refuses_a_real_looking_serial_or_uuid() {
    let fixture = Path::new("capture.txt");
    for contents in [
        " - AN Serial:     ABC123456\n",
        " - Serial:        12345678 (0x00BC614E)\n",
        "[1] X (12345678-1234-1234-1234-123456789ABC)\n",
        "Serial:  \n",
    ] {
        assert!(!text_problems(fixture, contents).is_empty(), "{contents:?}");
    }
    for contents in [
        " - AN Serial:     TESTSERIAL01\n",
        " - Serial:        16909060 (0x01020304)\n",
        " - AN Serial:     (null)\n",
        "[1] X (00000000-0000-4000-8000-000000000003)\n",
        "Serial\n",
    ] {
        assert!(text_problems(fixture, contents).is_empty(), "{contents:?}");
    }
}
/// `block` as `ddcutil detect --verbose` dumps it: a column header and rows of sixteen bytes.
fn dump(block: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = "   EDID hex dump:\n        +0          +4          +8          +c\n".to_owned();
    for (row, bytes) in block.chunks(16).enumerate() {
        let bytes: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        writeln!(
            text,
            "+{:04x}   {}   ................",
            row * 16,
            bytes.join(" ")
        )
        .expect("writing to a string");
    }
    text
}

/// The synthetic EDID with another numeric serial, its checksum kept valid: an EDID that parses
/// and carries a serial the allowlist does not hold.
fn reserialized() -> Vec<u8> {
    let mut block = super::LG_EDID[..EDID_BLOCK].to_vec();
    block[12] = block[12].wrapping_add(1);
    block[127] = block[127].wrapping_sub(1);
    block
}

/// An EDID inside a text capture is decoded and held to the allowlist, whether dumped in rows or
/// written as one hex string, and one cut short is refused rather than skipped; the synthetic EDID
/// passes either way.
#[test]
fn the_scan_decodes_the_edids_of_a_text_capture() {
    let fixture = Path::new("capture.txt");
    let synthetic = &super::LG_EDID[..EDID_BLOCK];
    let other = reserialized();
    assert!(edid::parse(&other).is_ok(), "the altered EDID still parses");
    for contents in [
        dump(&other),
        format!("--edid {} setvcp 0x60 0x12\n", super::hex(&other)),
        dump(&synthetic[..96]),
        dump(&synthetic[..15]),
        dump(&synthetic[..16]),
        dump(&synthetic[..120]),
        format!("--edid {}\n", &super::hex(synthetic)[..200]),
    ] {
        assert!(!text_problems(fixture, &contents).is_empty(), "{contents}");
    }
    for contents in [
        dump(synthetic),
        format!("--edid {} setvcp 0x60 0x12\n", super::hex(synthetic)),
    ] {
        assert!(
            text_problems(fixture, &contents).is_empty(),
            "{:?}",
            text_problems(fixture, &contents)
        );
    }
}

/// The JSON scan refuses a real-looking serial in either identity field, and any other field that
/// names a serial.
#[test]
fn the_json_scan_refuses_a_real_looking_serial() {
    let golden = Path::new("document.json");
    for contents in [
        r#"{"identity": {"serialNumber": 12345678}}"#,
        r#"{"identity": {"serialString": "ABC123456"}}"#,
        r#"{"detected": [{"pinnedSerial": "TESTSERIAL01"}]}"#,
        r#"{"handle": "12345678-1234-1234-1234-123456789ABC"}"#,
        "not json",
    ] {
        assert!(!json_problems(golden, contents).is_empty(), "{contents:?}");
    }
    assert!(
        json_problems(
            golden,
            r#"{"identity": {"serialNumber": 16909060, "serialString": "TESTSERIAL01"}, "handle": "00000000-0000-4000-8000-000000000001"}"#
        )
        .is_empty()
    );
}
