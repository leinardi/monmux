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

use crate::backend::{Check, display_count, first_line};
use crate::edid::Identity;
use crate::refusal::{Reason, Refusal};

/// A plain error, the kind a check reports when nothing refused.
#[derive(Debug, thiserror::Error)]
#[error("reading /usr/bin/ddcutil\nsecond line")]
struct ReadError;

/// A refusal renders with the headline "Refusing to switch input.": true, but useless in a
/// diagnostic list, and it carries identities monmux redacts. What doctor shows is the reason and
/// the first line of the detail, and nothing else.
///
/// Go: `TestCheckFailedShowsTheReasonAndNoIdentity`
#[test]
fn a_failed_check_shows_the_reason_and_no_identity() {
    let refused = Refusal::new(Reason::TargetNotReady)
        .with_detail("/dev/i2c-5 cannot be opened.\nAdd yourself to the i2c group.")
        .with_detected(vec![Identity {
            manufacturer: "GSM".to_owned(),
            product_code: 0x77D4,
            serial_number: NonZeroU32::new(0x0102_0304),
            serial_string: Some("TESTSERIAL01".to_owned()),
            model_name: None,
        }]);
    let check = Check::failed("card1-DP-1", &refused);
    assert!(!check.ok);
    assert_eq!(
        check.detail,
        "target-not-ready: /dev/i2c-5 cannot be opened."
    );
}

/// Go: `TestCheckFailedUsesAPlainErrorAsItIs`
#[test]
fn a_plain_error_is_shown_by_its_first_line() {
    let check = Check::failed("ddcutil sha256", &ReadError);
    assert!(!check.ok);
    assert_eq!(check.detail, "reading /usr/bin/ddcutil");
}

/// Go: `TestCheckResultKeepsTheDetailWhenItPasses`
#[test]
fn a_result_keeps_the_detail_when_it_passes() {
    let passed = Check::result("ddcutil version", &Ok::<(), Refusal>(()), "at least 2.2");
    assert!(passed.ok);
    assert_eq!(passed.detail, "at least 2.2");
    let failed = Check::result(
        "ddcutil version",
        &Err::<(), _>(Refusal::new(Reason::BackendNotReady).with_detail("too old")),
        "at least 2.2",
    );
    assert!(!failed.ok);
    assert_eq!(failed.detail, "backend-not-ready: too old");
}

/// Go: `TestDisplayCountReadsAsEnglish`
#[test]
fn the_display_count_reads_as_english() {
    assert_eq!(display_count(0), "0 connected displays");
    assert_eq!(display_count(1), "1 connected display");
    assert_eq!(display_count(2), "2 connected displays");
}

/// Go: `TestFirstLine`
#[test]
fn the_first_line_of_a_message() {
    for (message, want) in [
        ("", ""),
        ("one line", "one line"),
        ("first\nsecond", "first"),
        ("first\n\nthird", "first"),
        ("\nleading newline", ""),
    ] {
        assert_eq!(first_line(message), want, "{message:?}");
    }
}
