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

use super::{REDACTION_MASK, Reason, Refusal};
use crate::edid::Identity;

const SERIAL_STRING: &str = "TESTSERIAL01";
const SERIAL_NUMBER: &str = "0x01020304";

fn detected() -> Identity {
    Identity {
        manufacturer: "GSM".to_owned(),
        product_code: 0x77D3,
        serial_number: NonZeroU32::new(0x0102_0304),
        serial_string: Some(SERIAL_STRING.to_owned()),
        model_name: Some("LG ULTRAWIDE".to_owned()),
    }
}

/// Go: `TestEveryReasonHasItsOwnExplanation`
#[test]
fn every_reason_has_its_own_explanation() {
    let mut seen: Vec<&str> = Vec::new();
    for reason in Reason::ALL {
        let explanation = reason.explanation();
        assert!(
            !seen.contains(&explanation),
            "{reason} shares {explanation:?}"
        );
        seen.push(explanation);
        let rendered = Refusal::new(reason).to_string();
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines[lines.len() - 2], explanation, "{reason}");
    }
}

/// Go: `TestEveryRefusalStatesNoWriteHappened`
#[test]
fn every_refusal_states_no_write_happened() {
    for reason in Reason::ALL {
        let refusal = Refusal::new(reason)
            .with_detail("some detail")
            .with_detected(vec![detected()]);
        for rendered in [
            refusal.to_string(),
            refusal.render(true),
            refusal.render(false),
        ] {
            assert!(
                rendered.starts_with("Refusing to switch input."),
                "{rendered}"
            );
            assert!(
                rendered.ends_with("No DDC write was performed."),
                "{rendered}"
            );
        }
    }
}

/// Go: `TestErrorRedactsBothSerials`
#[test]
fn display_redacts_both_serials() {
    let rendered = Refusal::new(Reason::UnknownMonitor)
        .with_detected(vec![detected()])
        .to_string();
    assert!(!rendered.contains(SERIAL_STRING), "{rendered}");
    assert!(!rendered.contains(SERIAL_NUMBER), "{rendered}");
    assert!(rendered.contains(REDACTION_MASK), "{rendered}");
    assert!(
        rendered.contains("GSM") && rendered.contains("0x77D3"),
        "{rendered}"
    );
}

/// Go: `TestRenderWithShowSerialPrintsBothSerials`
#[test]
fn render_with_show_serial_prints_both_serials() {
    let rendered = Refusal::new(Reason::SerialMismatch)
        .with_detected(vec![detected()])
        .render(true);
    assert!(
        rendered.contains(&format!("{SERIAL_STRING} ({SERIAL_NUMBER})")),
        "{rendered}"
    );
    assert!(!rendered.contains(REDACTION_MASK), "{rendered}");
}

/// Go: `TestRenderSaysWhenThereIsNoSerialToShow`
#[test]
fn a_display_without_serials_says_none() {
    let rendered = Refusal::new(Reason::SerialMismatch)
        .with_detected(vec![detected().redacted()])
        .render(false);
    assert!(rendered.contains("  Serial:       (none)"), "{rendered}");
    assert!(!rendered.contains(REDACTION_MASK), "{rendered}");
}

/// Go: `TestRenderTemplateShape`
#[test]
fn the_template_shape() {
    let rendered = Refusal::new(Reason::UnknownMonitor)
        .with_detail("Requested input: usb-c.")
        .with_detected(vec![detected()])
        .to_string();
    let want = [
        "Refusing to switch input.",
        "",
        "Detected monitor:",
        "  Manufacturer: GSM",
        "  Product ID:   0x77D3",
        "  Model name:   LG ULTRAWIDE",
        &format!("  Serial:       {REDACTION_MASK}"),
        "",
        "No supported-model catalog entry matches this identity.",
        "Requested input: usb-c.",
        "No DDC write was performed.",
    ]
    .join("\n");
    assert_eq!(rendered, want);
}

/// Go: `TestRenderWithoutIdentitiesOmitsTheBlock`
#[test]
fn no_identity_no_block() {
    let rendered = Refusal::new(Reason::NoDisplays).to_string();
    assert_eq!(
        rendered,
        "Refusing to switch input.\n\nNo display was detected.\nNo DDC write was performed."
    );
}

/// Go: `TestRenderListsEveryDetectedMonitor`
#[test]
fn every_detected_monitor_is_listed() {
    let second = Identity {
        product_code: 0x77D4,
        model_name: None,
        ..detected()
    };
    let rendered = Refusal::new(Reason::MultipleCandidates)
        .with_detected(vec![detected(), second])
        .to_string();
    assert!(rendered.contains("Detected monitors:"), "{rendered}");
    assert!(
        rendered.contains("0x77D3") && rendered.contains("0x77D4"),
        "{rendered}"
    );
    assert_eq!(rendered.matches("Model name:").count(), 1, "{rendered}");
}

/// The machine-readable codes are the 0.x ones.
#[test]
fn the_codes_are_kebab_case() {
    let codes: Vec<&str> = Reason::ALL.iter().map(|reason| reason.as_str()).collect();
    assert_eq!(
        codes,
        [
            "backend-unavailable",
            "backend-not-ready",
            "enumeration-failed",
            "no-displays",
            "display-not-writable",
            "unknown-monitor",
            "ambiguous-catalog",
            "unsupported-mode",
            "multiple-candidates",
            "input-not-enabled",
            "serial-mismatch",
            "target-not-ready",
            "identity-changed",
            "invalid-operation",
        ]
    );
}
