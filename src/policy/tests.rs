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

use monmux_input::Name;

use super::*;
use crate::backend::Status;
use crate::catalog::{Mechanism, RefusedIdentity};

const SERIAL_A: &str = "TESTSERIAL01";
const SERIAL_B: &str = "TESTSERIAL02";
const FOOTER: &str = "No DDC write was performed.";

/// The tested LG 38WR85QC-W as it appears over DisplayPort.
fn supported() -> Display {
    Display {
        identity: Identity {
            manufacturer: "GSM".to_owned(),
            product_code: 0x77D3,
            serial_number: NonZeroU32::new(0x0102_0304),
            serial_string: Some(SERIAL_A.to_owned()),
            model_name: Some("LG ULTRAWIDE".to_owned()),
        },
        handle: "card1-DP-1".to_owned(),
        handle_private: false,
        label: "card1-DP-1".to_owned(),
        writable: true,
        status: Status::Ok,
    }
}

/// A monitor no catalog entry claims.
fn unknown() -> Display {
    Display {
        identity: Identity {
            manufacturer: "DEL".to_owned(),
            product_code: 0x1234,
            serial_number: None,
            serial_string: Some(SERIAL_B.to_owned()),
            model_name: None,
        },
        handle: "card1-DP-2".to_owned(),
        handle_private: false,
        label: "card1-DP-2".to_owned(),
        writable: true,
        status: Status::Ok,
    }
}

/// A second unit of the tested LG, over USB-C, on another connector.
fn second() -> Display {
    let mut display = supported();
    display.handle = "card1-DP-3".to_owned();
    display.label = "card1-DP-3".to_owned();
    display.identity.product_code = 0x77D4;
    display.identity.serial_string = Some(SERIAL_B.to_owned());
    display
}

/// The tested LG, unreachable over DDC.
fn unwritable(mut display: Display) -> Display {
    display.writable = false;
    display.status = Status::NoDdcChannel;
    display
}

fn name(text: &str) -> Name {
    text.parse().expect("a well-formed input name")
}

fn found(text: &str) -> &'static Model {
    catalog::find(text).unwrap_or_else(|| panic!("{text} is not in the catalog"))
}

/// A request for `input`, unpinned and identified.
fn request(input: &str) -> Request<'static> {
    Request {
        input: name(input),
        serial: None,
        assume_model: None,
    }
}

/// A request for `input` pinned to `serial`.
fn pinned(input: &str, serial: &str) -> Request<'static> {
    Request {
        serial: Some(serial.to_owned()),
        ..request(input)
    }
}

/// A request for `input` that assumes the AOC Q27P1B, a recorded model that is not write-enabled.
fn assumed(input: &str) -> Request<'static> {
    Request {
        assume_model: Some(found("AOC/Q27P1B")),
        ..request(input)
    }
}

fn refused(result: Result<Decision<'_>, Refusal>) -> Refusal {
    result.expect_err("resolve allowed a write it should have refused")
}

/// Go: `TestResolveSwitchesASupportedDisplay`
#[test]
fn a_supported_display_is_switched() {
    let decision = resolve(&[supported()], &request("usb-c")).expect("a supported display");
    assert_eq!(decision.operation().value(), 0xD1);
    assert_eq!(decision.operation().mechanism(), Mechanism::LgAltInput);
    assert_eq!(decision.display().handle, "card1-DP-1");
    assert_eq!(decision.model().name(), "38WR85QC-W");
}

/// Go: `TestResolveIgnoresUnrelatedDisplays`
#[test]
fn unrelated_displays_are_ignored() {
    let decision = resolve(&[unknown(), supported()], &request("dp")).expect("one supported");
    assert_eq!(decision.display().handle, "card1-DP-1");
    assert_eq!(decision.operation().value(), 0xD0);
}

/// One refusal case: the displays, the request, the reason and a fragment of the message.
struct Case {
    name: &'static str,
    displays: Vec<Display>,
    request: Request<'static>,
    want: Reason,
    detail: &'static str,
}

/// Go: `TestResolveRefusals`
#[test]
fn refusals() {
    let mut no_serial = supported();
    no_serial.identity.serial_string = None;
    let cases = [
        Case {
            name: "no displays at all",
            displays: Vec::new(),
            request: request("dp"),
            want: Reason::NoDisplays,
            detail: "",
        },
        Case {
            name: "unknown monitor",
            displays: vec![unknown()],
            request: request("dp"),
            want: Reason::UnknownMonitor,
            detail: "",
        },
        Case {
            name: "supported but not writable",
            displays: vec![unwritable(supported())],
            request: request("dp"),
            want: Reason::DisplayNotWritable,
            detail: "no-ddc-channel",
        },
        Case {
            name: "two supported displays",
            displays: vec![supported(), second()],
            request: request("dp"),
            want: Reason::MultipleCandidates,
            detail: "card1-DP-1 (LG 38WR85QC-W), card1-DP-3 (LG 38WR85QC-W)",
        },
        Case {
            name: "input without evidence",
            displays: vec![supported()],
            request: request("hdmi3"),
            want: Reason::InputNotEnabled,
            detail: "Requested hdmi3 on LG 38WR85QC-W; enabled inputs: ",
        },
        Case {
            name: "a kind the model has no port of",
            displays: vec![supported()],
            request: request("vga"),
            want: Reason::InputNotEnabled,
            detail: "vga",
        },
        Case {
            name: "serial not attached",
            displays: vec![supported()],
            request: pinned("dp", "NOTHERE"),
            want: Reason::SerialMismatch,
            detail: "",
        },
        Case {
            name: "pinning a display with no serial",
            displays: vec![no_serial.clone()],
            request: pinned("dp", SERIAL_A),
            want: Reason::SerialMismatch,
            detail: NO_SERIAL_DETAIL,
        },
        // The supported monitor exposes no alphanumeric serial while an unrelated one does.
        // Saying only "not attached" would send the user chasing a typo instead of telling them
        // that pinning is unavailable for that unit.
        Case {
            name: "one display cannot be pinned, another can",
            displays: vec![no_serial, unknown()],
            request: pinned("dp", SERIAL_A),
            want: Reason::SerialMismatch,
            detail: "card1-DP-1: display exposes no alphanumeric serial",
        },
        Case {
            name: "every display exposes a serial, none is the pinned one",
            displays: vec![supported(), unknown()],
            request: pinned("dp", "NOTHERE"),
            want: Reason::SerialMismatch,
            detail: "No attached display carries the requested serial.",
        },
        Case {
            name: "a blank pin is an unusable pin, not an absent one",
            displays: vec![supported()],
            request: pinned("dp", "   "),
            want: Reason::SerialMismatch,
            detail: "The requested serial is blank.",
        },
        Case {
            name: "an empty pin is a blank pin, not an absent one",
            displays: vec![supported()],
            request: pinned("dp", ""),
            want: Reason::SerialMismatch,
            detail: "The requested serial is blank.",
        },
    ];
    for case in cases {
        let refusal = refused(resolve(&case.displays, &case.request));
        assert_eq!(refusal.reason, case.want, "{}", case.name);
        let message = refusal.to_string();
        assert!(
            message.contains(case.detail),
            "{}: the message does not mention {:?}:\n{message}",
            case.name,
            case.detail
        );
        assert!(message.ends_with(FOOTER), "{}:\n{message}", case.name);
    }
}

/// Go: `TestSerialPinSelectsTheRequestedUnit`
#[test]
fn a_serial_pin_selects_the_requested_unit() {
    let decision =
        resolve(&[supported(), second()], &pinned("dp", SERIAL_B)).expect("a pinned display");
    assert_eq!(decision.display().handle, "card1-DP-3");
}

/// Go: `TestSerialPinTrimsSurroundingWhitespaceOnBothSides`
#[test]
fn a_serial_pin_trims_surrounding_whitespace_on_both_sides() {
    let mut padded = supported();
    padded.identity.serial_string = Some(format!("  {SERIAL_A}\n"));
    let pin = pinned("dp", &format!("\t{SERIAL_A} "));
    resolve(&[padded], &pin).expect("a serial that differs only by padding");
}

/// Go: `TestSerialPinIsCaseSensitive`
#[test]
fn a_serial_pin_is_case_sensitive() {
    let refusal = refused(resolve(
        &[supported()],
        &pinned("dp", &SERIAL_A.to_lowercase()),
    ));
    assert_eq!(refusal.reason, Reason::SerialMismatch);
}

/// Go: `TestSerialPinNeverUsesTheNumericSerial`
#[test]
fn a_serial_pin_never_uses_the_numeric_serial() {
    // 0x01020304 in decimal.
    let refusal = refused(resolve(&[supported()], &pinned("dp", "16909060")));
    assert_eq!(refusal.reason, Reason::SerialMismatch);
}

/// Go: `TestUnwritableDisplaysAreNeverSelected`
#[test]
fn unwritable_displays_are_never_selected() {
    let mut other = second();
    other.writable = false;
    other.status = Status::EdidUnreadable;
    let decision = resolve(&[other, supported()], &request("dp")).expect("a writable display");
    assert_eq!(decision.display().handle, "card1-DP-1");
}

/// Go: `TestRefusalsRedactSerialsByDefault`
#[test]
fn refusals_redact_serials_by_default() {
    let refusal = refused(resolve(&[supported()], &request("hdmi3")));
    assert!(!refusal.to_string().contains(SERIAL_A), "{refusal}");
}

// --- the --unsafe-model assume path ---

/// Go: `TestAssumeWritesToAnUnidentifiedDisplay`
#[test]
fn an_assumed_model_writes_to_an_unidentified_display() {
    let decision = resolve(&[unknown()], &assumed("hdmi")).expect("an assumed model");
    assert!(
        decision.assumed(),
        "the decision hides that identification was bypassed"
    );
    assert_eq!(decision.operation().value(), 0x11);
    assert_eq!(decision.operation().mechanism(), Mechanism::InputSource);
    assert_eq!(decision.model().full_name(), "AOC Q27P1B");
    assert_eq!(decision.display().handle, "card1-DP-2");
}

/// The normal path says nothing about identification, and must keep saying nothing: `assumed` is
/// set on the assume path only.
///
/// Go: `TestAnIdentifiedSwitchIsNotMarkedAssumed`
#[test]
fn an_identified_switch_is_not_marked_assumed() {
    let decision = resolve(&[supported()], &request("dp")).expect("a supported display");
    assert!(!decision.assumed());
}

/// An override that silently picked the first display would write an unverified value to
/// whichever monitor happened to be listed first.
///
/// Go: `TestAssumeRefusesMoreThanOneWritableDisplay`
#[test]
fn an_assumed_model_refuses_more_than_one_writable_display() {
    let refusal = refused(resolve(&[unknown(), supported()], &assumed("hdmi")));
    assert_eq!(refusal.reason, Reason::MultipleCandidates);
    let detail = refusal.detail.unwrap_or_default();
    for wanted in ["card1-DP-1", "card1-DP-2", "--serial"] {
        assert!(
            detail.contains(wanted),
            "{wanted:?} missing from {detail:?}"
        );
    }
    assert_eq!(refusal.detected.len(), 2);
}

/// Go: `TestAssumeWritesToTheDisplayThePinSelected`
#[test]
fn an_assumed_model_writes_to_the_display_the_pin_selected() {
    let pin = Request {
        serial: Some(SERIAL_B.to_owned()),
        ..assumed("hdmi")
    };
    let decision = resolve(&[unknown(), supported()], &pin).expect("a pinned assumed model");
    assert_eq!(decision.display().handle, "card1-DP-2");
    assert_eq!(decision.operation().value(), 0x11);
}

/// The override skips the write-enabled gate, not the catalog: an input the assumed entry never
/// recorded has no value, and none is invented for it.
///
/// Go: `TestAssumeRefusesAnInputTheModelDoesNotRecord`
#[test]
fn an_assumed_model_refuses_an_input_it_does_not_record() {
    let refusal = refused(resolve(&[unknown()], &assumed("usb-c")));
    assert_eq!(refusal.reason, Reason::InputNotEnabled);
    // The message lists what the entry records, not what it enables, which for a model that is
    // not write-enabled would be nothing at all.
    assert_eq!(
        refusal.detail.as_deref(),
        Some("Requested usb-c on AOC Q27P1B; recorded inputs: dp, hdmi, dvi, vga.")
    );
}

/// The override reaches a display monmux would not have identified; it does not reach one it
/// cannot write to at all.
///
/// Go: `TestAssumeStillRefusesAnUnwritableDisplay`
#[test]
fn an_assumed_model_still_refuses_an_unwritable_display() {
    let refusal = refused(resolve(&[unwritable(supported())], &assumed("hdmi")));
    assert_eq!(refusal.reason, Reason::DisplayNotWritable);

    // Identification is what the override bypassed, so an unmatched display is refused for the
    // reason that is actually true of it: monmux cannot write to it. Telling the user no catalog
    // entry matches would send them back to the flag they already used.
    let refusal = refused(resolve(&[unwritable(unknown())], &assumed("hdmi")));
    assert_eq!(refusal.reason, Reason::DisplayNotWritable);
    assert_eq!(
        refusal.detail.as_deref(),
        Some("Not writable: card1-DP-2 (status: no-ddc-channel).")
    );
}

/// Go: `TestAssumeRefusesWithNoDisplaysAtAll`
#[test]
fn an_assumed_model_refuses_with_no_displays_at_all() {
    let refusal = refused(resolve(&[], &assumed("hdmi")));
    assert_eq!(refusal.reason, Reason::NoDisplays);
}

// --- hand-made catalogs: the branches the real catalog must never reach ---

/// The tested LG, identified only by its product code, as the ambiguous tests read it.
fn writable_display() -> Display {
    let mut display = supported();
    display.identity.serial_number = None;
    display.identity.model_name = None;
    display
}

/// A catalog in which the tested LG is claimed twice.
fn lg_twice() -> [Model; 2] {
    let lg = *found("LG/38WR85QC-W");
    [lg, lg]
}

/// A catalog whose entries disagree about who owns an identity is a bug in the catalog, not a
/// choice for policy to make. It must refuse rather than pick.
///
/// Go: `TestResolveRefusesAnAmbiguousCatalogMatch`
#[test]
fn an_ambiguous_catalog_match_is_refused() {
    let entries = lg_twice();
    let refusal = refused(resolve_in(&[writable_display()], &request("dp"), &entries));
    assert_eq!(refusal.reason, Reason::AmbiguousCatalog);
    assert_eq!(refusal.detail.as_deref(), Some("Display: card1-DP-1."));
}

/// An ambiguous match must not be rescued by another display that happens to match cleanly,
/// listed before it or after it: the catalog is untrustworthy until a human fixes it.
///
/// Go: `TestAnAmbiguousMatchStopsTheWholeResolution`
#[test]
fn an_ambiguous_match_stops_the_whole_resolution() {
    let samsung = *found("Samsung/G95NC");
    let entries = [samsung, samsung, *found("LG/38WR85QC-W")];
    let mut colliding = writable_display();
    colliding.handle = "card1-DP-2".to_owned();
    colliding.label = "card1-DP-2".to_owned();
    colliding.identity.manufacturer = "SAM".to_owned();
    colliding.identity.product_code = 0x7476;
    for displays in [
        [colliding.clone(), writable_display()],
        [writable_display(), colliding.clone()],
    ] {
        let refusal = refused(resolve_in(&displays, &request("dp"), &entries));
        assert_eq!(refusal.reason, Reason::AmbiguousCatalog);
        assert_eq!(refusal.detected, vec![colliding.identity.clone()]);
    }
}

/// An unwritable display is still a display the catalog can disagree about, and a catalog
/// collision must not be reported as an unknown monitor.
///
/// Go: `TestAnAmbiguousMatchOnAnUnwritableDisplayIsStillAmbiguous`
#[test]
fn an_ambiguous_match_on_an_unwritable_display_is_still_ambiguous() {
    let entries = lg_twice();
    let refusal = refused(resolve_in(
        &[unwritable(writable_display())],
        &request("dp"),
        &entries,
    ));
    assert_eq!(refusal.reason, Reason::AmbiguousCatalog);
}

/// A product code the tested LG does not report, used as a mode of it that the catalog refuses.
const REFUSED_CODE: u16 = 0x77FF;

/// What that mode is refused with.
const REFUSED_REASON: &str = "Picture-by-picture is on. Turn it off in the OSD.";

static REFUSED_MODE: [RefusedIdentity; 1] = [RefusedIdentity::new(
    catalog::Identity::new("GSM", REFUSED_CODE, None),
    REFUSED_REASON,
)];

/// The real write-enabled LG with one refused identity grafted onto a copy of it, so the refusal
/// is tested against an entry that would otherwise switch.
fn with_refused_mode() -> [Model; 1] {
    let lg = found("LG/38WR85QC-W");
    assert!(
        lg.refused_identities().is_empty(),
        "the graft would drop a refused identity"
    );
    [lg.with_refused_identities(&REFUSED_MODE)]
}

/// The LG reporting the refused product code.
fn refused_display() -> Display {
    let mut display = writable_display();
    display.identity.product_code = REFUSED_CODE;
    display
}

/// A refused identity names its model and is refused for its mode, with the catalog's reason as
/// the detail, whatever input was asked for: one the model enables included.
///
/// Go: `TestARefusedIdentityIsRefusedForItsMode`
#[test]
fn a_refused_identity_is_refused_for_its_mode() {
    let entries = with_refused_mode();
    for input in ["dp", "usb-c", "hdmi1"] {
        let refusal = refused(resolve_in(&[refused_display()], &request(input), &entries));
        assert_eq!(refusal.reason, Reason::UnsupportedMode, "{input}");
        assert_eq!(refusal.detail.as_deref(), Some(REFUSED_REASON), "{input}");
        assert_eq!(
            refusal.detected,
            vec![refused_display().identity],
            "{input}"
        );
    }
}

/// The refusal belongs to the identity, not to the model: the same entry reached through an
/// identity it allows still switches.
///
/// Go: `TestAnAllowedIdentityOfAModelWithARefusedOneStillDecides`
#[test]
fn an_allowed_identity_of_a_model_with_a_refused_one_still_decides() {
    let entries = with_refused_mode();
    let decision =
        resolve_in(&[writable_display()], &request("dp"), &entries).expect("an allowed identity");
    assert_eq!(decision.operation().value(), 0xD0);
    assert!(!decision.assumed());
}

/// A recognised monitor is still one the user may have meant, so a refused display next to an
/// allowed one is two candidates rather than a quiet pick of the other.
///
/// Go: `TestARefusedDisplayStillCountsAsACandidate`
#[test]
fn a_refused_display_still_counts_as_a_candidate() {
    let entries = with_refused_mode();
    let mut other = writable_display();
    other.handle = "card1-DP-2".to_owned();
    other.label = "card1-DP-2".to_owned();
    other.identity.serial_string = Some(SERIAL_B.to_owned());
    let displays = [refused_display(), other];

    let refusal = refused(resolve_in(&displays, &request("dp"), &entries));
    assert_eq!(refusal.reason, Reason::MultipleCandidates);

    // Pinning the allowed one switches it; pinning the refused one refuses.
    resolve_in(&displays, &pinned("dp", SERIAL_B), &entries).expect("the allowed display");
    let refusal = refused(resolve_in(&displays, &pinned("dp", SERIAL_A), &entries));
    assert_eq!(refusal.reason, Reason::UnsupportedMode);
}
