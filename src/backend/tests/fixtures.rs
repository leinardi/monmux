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
    for path in &fixtures {
        let contents = fs::read(path).expect("a readable fixture");
        let extension = path.extension().and_then(|extension| extension.to_str());
        if extension == Some("edid") {
            problems.extend(edid_problems(path, &contents));
        } else if extension == Some("json") {
            problems.extend(json_problems(path, &String::from_utf8_lossy(&contents)));
        } else {
            problems.extend(text_problems(path, &String::from_utf8_lossy(&contents)));
        }
    }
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
/// synthetic value.
fn text_problems(path: &Path, contents: &str) -> Vec<String> {
    let mut problems: Vec<String> = uuid_like(contents)
        .into_iter()
        .filter(|uuid| !allowed_uuid(uuid))
        .map(|uuid| format!("{} carries the UUID {uuid}", path.display()))
        .collect();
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
