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

use super::{BUILT_IN_H16G, BUILT_IN_T600X};
use crate::backend::Status;
use crate::backend::m1ddc::decide::{displays, lookup, writable};
use crate::backend::m1ddc::parse::{Block, FIELD_LOCATION, Record, parse_display_list};
use crate::catalog;
use crate::policy::{self, Request};
use crate::refusal::Reason;

/// The synthetic UUID the captures give the built-in panel.
const PANEL_UUID: &str = "00000000-0000-4000-8000-000000000002";

/// One of the built-in captures, parsed: the panel's record and the external display's, whichever
/// order m1ddc listed them in.
fn capture(listing: &str) -> (Record, Record) {
    let mut records = parse_display_list(listing).expect("a display list");
    assert_eq!(records.len(), 2);
    let second = records.remove(1);
    let first = records.remove(0);
    if first.uuid.as_deref() == Some(PANEL_UUID) {
        (first, second)
    } else {
        (second, first)
    }
}

/// The `--unsafe-model` request the captures are decided with.
fn assumed() -> Request<'static> {
    Request {
        input: "dp".parse().expect("a well-formed input name"),
        serial: None,
        assume_model: catalog::find("Samsung/G95NC"),
    }
}

/// m1ddc lists the Mac's own panel with a system UUID, so it looked writable. It is reported,
/// keeps its handle so a refusal can name its status, and is never writable.
///
/// Go: `TestTheBuiltInPanelIsReportedAndNotWritable`
#[test]
fn the_built_in_panel_is_reported_and_not_writable() {
    for listing in [BUILT_IN_H16G, BUILT_IN_T600X] {
        let (panel, external) = capture(listing);
        assert!(!panel.display.writable);
        assert_eq!(panel.display.status, Status::BuiltIn);
        assert_eq!(panel.display.handle, PANEL_UUID);
        assert_eq!(panel.display.identity.manufacturer, "APP");
        assert!(external.display.writable);
        assert_eq!(external.display.status, Status::Ok);
    }
}

/// Only a path segment that starts with `disp0@` is the panel. `dispext0@` is the first
/// external display, and is the near miss that matters.
///
/// Go: `TestOnlyADisp0SegmentIsTheBuiltInPanel`
#[test]
fn only_a_disp0_segment_is_the_built_in_panel() {
    for (location, want) in [
        (
            "IOService:/AppleARMPE/arm-io/AppleT600xIO/disp0@8A000000/AppleCLCD2",
            true,
        ),
        (
            "IOService:/AppleARMPE/arm-io@10F00000/AppleH16GFamilyIO/disp0@0/IOMobileFramebufferShim",
            true,
        ),
        (
            "IOService:/AppleARMPE/arm-io/AppleT600xIO/dispext0@8B000000/AppleCLCD2",
            false,
        ),
        ("IOService:/AppleARMPE/arm-io/AppleT8103IO/dispext0", false),
        (
            "IOService:/AppleARMPE/arm-io/AppleT600xIO/xdisp0@8A000000/AppleCLCD2",
            false,
        ),
        (
            "IOService:/AppleARMPE/arm-io/AppleT600xIO/disp1@8A000000/AppleCLCD2",
            false,
        ),
        ("", false),
        ("(null)", false),
    ] {
        let block = Block {
            fields: HashMap::from([(FIELD_LOCATION.to_owned(), location.to_owned())]),
            ..Block::default()
        };
        assert_eq!(block.built_in(), want, "{location}");
    }
}

/// On the M4 Max, m1ddc 1.2.0 also names the panel "Unknown Display" rather than "(null)" (seen on
/// the phase 6 Mac checkpoint). The panel is found by its IORegistry path, never by its name, so it
/// stays built-in and unwritable, and the name is kept as the model name rather than dropped.
#[test]
fn a_built_in_panel_named_unknown_display_is_still_built_in() {
    let listing = BUILT_IN_H16G
        .replace("[2] (null) (", "[2] Unknown Display (")
        .replace(
            " - Product name:  (null)",
            " - Product name:  Unknown Display",
        );
    assert_ne!(
        listing, BUILT_IN_H16G,
        "the capture no longer has the lines this test renames"
    );
    let (panel, external) = capture(&listing);
    assert!(!panel.display.writable);
    assert_eq!(panel.display.status, Status::BuiltIn);
    assert_eq!(
        panel.display.identity.model_name.as_deref(),
        Some("Unknown Display")
    );
    assert!(external.display.writable);
    let decision =
        policy::resolve(&displays(&[panel, external.clone()]), &assumed()).expect("a decision");
    assert_eq!(Some(&decision.display().handle), external.uuid.as_ref());
}

/// A panel macOS gave no UUID is still a panel, and says so.
///
/// Go: `TestABuiltInPanelWithoutAUUIDSaysItIsBuiltIn`
#[test]
fn a_built_in_panel_without_a_uuid_says_it_is_built_in() {
    let records =
        parse_display_list(&BUILT_IN_T600X.replace(PANEL_UUID, "")).expect("a display list");
    assert!(!records[0].display.writable);
    assert_eq!(records[0].display.status, Status::BuiltIn);
}

/// The reason for the check: with the panel counted, a laptop with one external monitor had two
/// writable displays, and `--unsafe-model` refused with multiple-candidates. Without it, the
/// external one is the only target.
///
/// Go: `TestUnsafeModelPicksTheExternalDisplayOverTheBuiltInPanel`
#[test]
fn unsafe_model_picks_the_external_display_over_the_built_in_panel() {
    for listing in [BUILT_IN_H16G, BUILT_IN_T600X] {
        let (panel, external) = capture(listing);
        let decision =
            policy::resolve(&displays(&[panel, external.clone()]), &assumed()).expect("a decision");
        assert_eq!(Some(&decision.display().handle), external.uuid.as_ref());
        assert!(decision.assumed());
    }
}

/// m1ddc 1.2.0 does not list the panel on its own (with no external display it aborts instead),
/// but if a version ever does, there is nothing to write to, and the refusal says which display
/// was seen and why it cannot be written to.
///
/// Go: `TestUnsafeModelRefusesTheBuiltInPanelAlone`
#[test]
fn unsafe_model_refuses_the_built_in_panel_alone() {
    let (panel, _) = capture(BUILT_IN_H16G);
    let refused = policy::resolve(&displays(&[panel]), &assumed()).expect_err("no target");
    assert_eq!(refused.reason, Reason::DisplayNotWritable);
    assert!(refused.to_string().contains("built-in"), "{refused}");
}

/// Asked to plan for the panel anyway, the backend refuses and names its status, rather than
/// handing m1ddc a UUID it found.
///
/// Go: `TestThePanelIsNeverAPlanTarget`
#[test]
fn the_panel_is_never_a_plan_target() {
    let (panel, external) = capture(BUILT_IN_T600X);
    let (known, statuses) = writable(&[panel.clone(), external]);
    let refused = lookup(&known, &statuses, &panel.display).expect_err("the panel");
    assert_eq!(refused.reason, Reason::TargetNotReady);
    assert!(refused.to_string().contains("built-in"), "{refused}");
}
