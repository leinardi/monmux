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

use std::collections::HashSet;
use std::num::NonZeroU32;

use monmux_input::{Kind, Name, check_numbering};

use super::*;

/// An EDID identity as a backend reports it, without serials.
fn display(manufacturer: &str, product_code: u16, model_name: Option<&str>) -> edid::Identity {
    edid::Identity {
        manufacturer: manufacturer.to_owned(),
        product_code,
        serial_number: None,
        serial_string: None,
        model_name: model_name.map(str::to_owned),
    }
}

fn name(text: &str) -> Name {
    text.parse().expect("a well-formed input name")
}

/// The model the identity matches exactly.
fn exact(identity: &edid::Identity) -> &'static Model {
    match match_identity(identity) {
        Match::Exact(model) => model,
        other @ (Match::None | Match::Ambiguous) => {
            panic!("{identity:?} matched {other}, want exact")
        }
    }
}

fn found(text: &str) -> &'static Model {
    find(text).unwrap_or_else(|| panic!("{text} is not in the catalog"))
}

/// Every fingerprint a model is matched by, the refused ones included.
fn recognized(model: &Model) -> impl Iterator<Item = &'static Identity> + use<> {
    model.identities().iter().chain(
        model
            .refused_identities()
            .iter()
            .map(RefusedIdentity::identity),
    )
}

const DP: Name = Name::new(Kind::Dp, None);

/// A hand-built entry: a write-enabled model with one input and the given fingerprints.
const fn entry(
    name: &'static str,
    identities: &'static [Identity],
    refused_identities: &'static [RefusedIdentity],
    inputs: &'static [InputOp],
) -> Model {
    Model {
        name,
        vendor: "ACME",
        identities,
        refused_identities,
        write_enabled: true,
        inputs,
        notes: &[],
        sources: &[],
    }
}

const fn identity(
    manufacturer: &'static str,
    product_code: u16,
    model_name: Option<&'static str>,
) -> Identity {
    Identity {
        manufacturer,
        product_code,
        model_name,
    }
}

const DP_D0: &[InputOp] = &[InputOp {
    input: DP,
    mechanism: Mechanism::LgAltInput,
    value: 0xD0,
    grade: Grade::Verified,
    evidence: "test",
    caveat: None,
}];

// --- invariants: these guard the catalog itself, not the lookup code ---

/// Go: `TestWriteEnabledModelsHaveAtLeastOneIdentity`
#[test]
fn write_enabled_models_have_at_least_one_identity() {
    for model in models().iter().filter(|model| model.write_enabled()) {
        assert!(!model.identities().is_empty(), "{}", model.full_name());
    }
}

/// The pairwise rule the generator enforces, checked against what compiled: two fingerprints
/// collide unless both pin a model name and the names differ.
///
/// Go: `TestIdentitiesAreUniqueAcrossModels`
#[test]
fn identities_are_unique_across_models() {
    let mut claimed: Vec<(&Identity, String)> = Vec::new();
    for model in models() {
        for identity in recognized(model) {
            for (previous, owner) in &claimed {
                let same = previous.manufacturer() == identity.manufacturer()
                    && previous.product_code() == identity.product_code();
                let distinct = matches!(
                    (previous.model_name(), identity.model_name()),
                    (Some(first), Some(second)) if first != second
                );
                assert!(
                    !same || distinct,
                    "{previous} and {identity} could both match one display, for {owner} and {}",
                    model.full_name()
                );
            }
            claimed.push((identity, model.full_name()));
        }
    }
}

/// Go: `TestEveryInputOfAWriteEnabledModelHasEvidence`
#[test]
fn every_input_of_a_write_enabled_model_has_evidence() {
    for model in models().iter().filter(|model| model.write_enabled()) {
        for input in model.recorded_inputs() {
            let evidence = model.input_evidence(input).unwrap_or_default();
            assert!(!evidence.trim().is_empty(), "{} {input}", model.full_name());
        }
    }
}

/// Monmux writes only what somebody ran on that unit, checked against what compiled.
///
/// Go: `TestEveryInputOfAWriteEnabledModelIsVerified`
#[test]
fn every_input_of_a_write_enabled_model_is_verified() {
    let enabled: Vec<&Model> = models()
        .iter()
        .filter(|model| model.write_enabled())
        .collect();
    assert!(
        !enabled.is_empty(),
        "no model is write-enabled, so this proves nothing"
    );
    for model in enabled {
        for input in model.recorded_inputs() {
            assert_eq!(
                model.input_grade(input),
                Some(Grade::Verified),
                "{} {input}",
                model.full_name()
            );
        }
    }
}

/// Go: `TestEveryModelCarriesANote`
#[test]
fn every_model_carries_a_note() {
    for model in models() {
        assert!(
            !model.notes().is_empty(),
            "{} records no note",
            model.full_name()
        );
        for note in model.notes() {
            assert!(
                !note.trim().is_empty(),
                "{} records a blank note",
                model.full_name()
            );
        }
    }
}

/// Go: `TestEveryRefusedIdentityGivesAReason`
#[test]
fn every_refused_identity_gives_a_reason() {
    for model in models() {
        for refused in model.refused_identities() {
            assert!(!refused.reason().trim().is_empty(), "{}", model.full_name());
            let probe = display(
                refused.identity().manufacturer(),
                refused.identity().product_code(),
                refused.identity().model_name(),
            );
            assert_eq!(
                model.identity_refusal(&probe),
                Some(refused.reason()),
                "{} does not refuse its own {}",
                model.full_name(),
                refused.identity()
            );
        }
    }
}

/// Go: `TestDisabledModelsNeverMatch`
#[test]
fn disabled_models_never_match() {
    for model in models().iter().filter(|model| !model.write_enabled()) {
        for identity in recognized(model) {
            let probe = display(identity.manufacturer(), identity.product_code(), None);
            assert_eq!(match_identity(&probe), Match::None, "{}", model.full_name());
        }
    }
}

/// Go: `TestDisabledModelsEnableNoInput`
#[test]
fn disabled_models_enable_no_input() {
    for model in models().iter().filter(|model| !model.write_enabled()) {
        assert!(model.enabled_inputs().is_empty(), "{}", model.full_name());
        for input in model.recorded_inputs() {
            assert_eq!(
                model.operation(input),
                None,
                "{} {input}",
                model.full_name()
            );
        }
    }
}

/// Go: `TestEveryRecordedInputParses`
#[test]
fn every_recorded_input_prints_back_as_itself() {
    for model in models() {
        for input in model.recorded_inputs() {
            assert_eq!(name(&input.to_string()), input, "{}", model.full_name());
        }
    }
}

/// Go: `TestNoModelMixesBareAndNumberedPorts`
#[test]
fn no_model_mixes_bare_and_numbered_ports() {
    for model in models() {
        let inputs: Vec<Name> = model.recorded_inputs().collect();
        assert_eq!(check_numbering(&inputs), Ok(()), "{}", model.full_name());
    }
}

/// The order inputs are listed in is the order they are compared and printed in: the generator
/// sorts each model's table, and this holds it to that.
///
/// Go: `TestRecordedInputsSortByKindThenPort`
#[test]
fn recorded_inputs_are_in_listing_order() {
    for model in models() {
        let inputs: Vec<Name> = model.recorded_inputs().collect();
        assert!(inputs.is_sorted(), "{}: {inputs:?}", model.full_name());
    }
}

/// What completion offers: the union of what the entries record, once each, in listing order.
///
/// Go: `TestKnownInputsIsTheOrderedUnion`
#[test]
fn known_inputs_is_the_ordered_union() {
    let mut want: Vec<Name> = Vec::new();
    for input in models().iter().flat_map(Model::recorded_inputs) {
        if !want.contains(&input) {
            want.push(input);
        }
    }
    want.sort();
    let known = known_inputs();
    assert_eq!(known, want);
    assert!(known.is_sorted());
}

// --- the tested units: the values here are what actually reaches the monitor ---

/// Go: `TestTestedModelIsWriteEnabledForItsVerifiedInputs`
#[test]
fn the_tested_model_is_write_enabled_for_its_verified_inputs() {
    let model = exact(&display("GSM", 0x77D3, None));
    assert_eq!(model.full_name(), "LG 38WR85QC-W");
    for (input, value) in [
        ("dp", 0xD0),
        ("usb-c", 0xD1),
        ("hdmi1", 0x90),
        ("hdmi2", 0x91),
    ] {
        let operation = model
            .operation(name(input))
            .unwrap_or_else(|| panic!("{input} is not enabled"));
        assert_eq!(operation.value(), value, "{input}");
        assert_eq!(operation.mechanism(), Mechanism::LgAltInput, "{input}");
    }
}

/// Go: `TestBothIdentitiesOfTheTestedModelMatchIt`
#[test]
fn both_identities_of_the_tested_model_match_it() {
    for code in [0x77D3, 0x77D4] {
        assert_eq!(exact(&display("GSM", code, None)).name(), "38WR85QC-W");
    }
}

/// Go: `TestTheG95NCIsEnabledInEveryCapturedLayout`
#[test]
fn the_g95nc_is_enabled_in_every_captured_layout() {
    let values = [
        ("dp", 0x0F),
        ("hdmi1", 0x11),
        ("hdmi2", 0x12),
        ("hdmi3", 0x32),
    ];
    for code in [0x7476, 0x73D0, 0x747A, 0x73D3, 0x747D, 0x741E] {
        let identity = display("SAM", code, None);
        let model = exact(&identity);
        assert_eq!(model.full_name(), "Samsung G95NC", "SAM/0x{code:04X}");
        assert_eq!(model.identity_refusal(&identity), None, "SAM/0x{code:04X}");
        for (input, value) in values {
            let operation = model.operation(name(input));
            assert_eq!(
                operation.map(|operation| (operation.mechanism(), operation.value())),
                Some((Mechanism::InputSource, value)),
                "{input}"
            );
        }
    }
}

// --- lookup ---

/// Go: `TestMatchReportsUnknownMonitors`
#[test]
fn unknown_monitors_match_nothing() {
    for identity in [
        display("GSM", 0x0001, None),
        display("DEL", 0x77D3, None),
        display("", 0, None),
    ] {
        assert_eq!(match_identity(&identity), Match::None, "{identity:?}");
    }
}

/// Go: `TestMatchIgnoresSerials`
#[test]
fn matching_ignores_serials() {
    let identity = edid::Identity {
        serial_number: NonZeroU32::new(0x0102_0304),
        serial_string: Some("TESTSERIAL01".to_owned()),
        ..display("GSM", 0x77D3, Some("LG ULTRAWIDE"))
    };
    assert_eq!(
        match_identity(&identity),
        match_identity(&identity.redacted())
    );
    assert!(matches!(match_identity(&identity), Match::Exact(_)));
}

/// Go: `TestMatchIgnoresTheModelNameWhereNoIdentityPinsOne`
#[test]
fn matching_ignores_the_model_name_where_no_identity_pins_one() {
    for model_name in [Some("LG ULTRAWIDE"), Some("LG HDR 4K"), None] {
        assert_eq!(
            exact(&display("GSM", 0x77D3, model_name)).name(),
            "38WR85QC-W"
        );
    }
}

/// The real catalog cannot hold a duplicated identity, so the ambiguous branch is exercised
/// against a deliberately colliding set of entries.
///
/// Go: `TestMatchInRefusesAnAmbiguousCatalog`
#[test]
fn an_ambiguous_catalog_names_no_model() {
    static COLLIDING: [Model; 2] = [
        entry("first", &[identity("GSM", 0x77D3, None)], &[], DP_D0),
        entry("second", &[identity("GSM", 0x77D3, None)], &[], DP_D0),
    ];
    assert_eq!(
        match_in(&display("GSM", 0x77D3, None), &COLLIDING),
        Match::Ambiguous
    );
}

/// Go: `TestMatchInStillResolvesAUniqueIdentity`
#[test]
fn a_unique_identity_still_resolves() {
    static ENTRIES: [Model; 2] = [
        entry("first", &[identity("GSM", 0x77D3, None)], &[], DP_D0),
        entry("second", &[identity("GSM", 0x77D4, None)], &[], &[]),
    ];
    assert_eq!(
        match_in(&display("GSM", 0x77D3, None), &ENTRIES),
        Match::Exact(&ENTRIES[0])
    );
}

/// A vendor reusing one product code: the pinned name tells the models apart, and a display that
/// reports no name, or another one, matches neither.
///
/// Go: `TestSharedProductCodeIsDisambiguatedByModelName`
#[test]
fn a_shared_product_code_is_told_apart_by_the_model_name() {
    static ENTRIES: [Model; 2] = [
        entry(
            "first",
            &[identity("GSM", 0x7707, Some("LG HDR 4K"))],
            &[],
            DP_D0,
        ),
        entry(
            "second",
            &[identity("GSM", 0x7707, Some("LG ULTRAFINE"))],
            &[],
            DP_D0,
        ),
    ];
    for (model_name, want) in [("LG HDR 4K", &ENTRIES[0]), ("LG ULTRAFINE", &ENTRIES[1])] {
        assert_eq!(
            match_in(&display("GSM", 0x7707, Some(model_name)), &ENTRIES),
            Match::Exact(want)
        );
    }
    for model_name in [None, Some(""), Some("LG SOMETHING ELSE")] {
        assert_eq!(
            match_in(&display("GSM", 0x7707, model_name), &ENTRIES),
            Match::None,
            "{model_name:?}"
        );
    }
}

/// Linux fills the model name from EDID descriptor 0xFC and macOS from m1ddc's product name; the
/// same string matches whatever else the two backends fill differently.
///
/// Go: `TestAPinnedNameMatchesTheSameStringFromEitherBackend`
#[test]
fn a_pinned_name_matches_the_same_string_from_either_backend() {
    static ENTRIES: [Model; 1] = [entry(
        "pinned",
        &[identity("GSM", 0x77D3, Some("LG ULTRAWIDE"))],
        &[],
        DP_D0,
    )];
    let from_linux = edid::Identity {
        serial_number: NonZeroU32::new(0x0102_0304),
        serial_string: Some("TESTSERIAL01".to_owned()),
        ..display("GSM", 0x77D3, Some("LG ULTRAWIDE"))
    };
    let from_macos = edid::Identity {
        serial_number: NonZeroU32::new(0x0102_0304),
        ..display("GSM", 0x77D3, Some("LG ULTRAWIDE"))
    };
    for identity in [from_linux, from_macos] {
        assert_eq!(match_in(&identity, &ENTRIES), Match::Exact(&ENTRIES[0]));
    }
}

static REFUSING: [Model; 2] = [
    entry(
        "first",
        &[identity("ACM", 0x0001, None)],
        &[RefusedIdentity {
            identity: identity("ACM", 0x0002, Some("ACME PBP")),
            reason: "Picture-by-picture is on.",
        }],
        DP_D0,
    ),
    entry("second", &[], &[], &[]),
];

/// A refused identity is recognised (the model is named) and refused, under the same comparison
/// as an allowed one, the pinned model name included.
///
/// Go: `TestARefusedIdentityMatchesAndIsRefused`
#[test]
fn a_refused_identity_matches_and_is_refused() {
    let refused = display("ACM", 0x0002, Some("ACME PBP"));
    let Match::Exact(model) = match_in(&refused, &REFUSING) else {
        panic!("the refused identity matched no single model");
    };
    assert_eq!(model.name(), "first");
    assert_eq!(
        model.identity_refusal(&refused),
        Some("Picture-by-picture is on.")
    );
    assert_eq!(model.identity_refusal(&display("ACM", 0x0001, None)), None);
    assert_eq!(
        match_in(&display("ACM", 0x0002, None), &REFUSING),
        Match::None
    );
}

/// Go: `TestARefusedIdentityClaimedTwiceIsAmbiguous`
#[test]
fn a_refused_identity_claimed_twice_is_ambiguous() {
    static ENTRIES: [Model; 2] = [
        REFUSING[0],
        entry("second", &[identity("ACM", 0x0002, None)], &[], &[]),
    ];
    assert_eq!(
        match_in(&display("ACM", 0x0002, Some("ACME PBP")), &ENTRIES),
        Match::Ambiguous
    );
}

/// The test-only constructors other modules' tests build hand-made entries with: they build exactly
/// what the table holds, and grafting refused fingerprints changes nothing else about an entry.
#[test]
fn the_test_constructors_build_what_the_table_holds() {
    static REFUSED: [RefusedIdentity; 1] = [RefusedIdentity::new(
        Identity::new("ACM", 0x0002, Some("ACME PBP")),
        "Picture-by-picture is on.",
    )];
    assert_eq!(
        Identity::new("GSM", 0x77D3, Some("LG ULTRAWIDE")),
        identity("GSM", 0x77D3, Some("LG ULTRAWIDE"))
    );
    assert_eq!(REFUSED[..], *REFUSING[0].refused_identities());
    let grafted = REFUSING[1].with_refused_identities(&REFUSED);
    assert_eq!(grafted.refused_identities(), &REFUSED[..]);
    assert_eq!(
        grafted,
        Model {
            refused_identities: &REFUSED,
            ..REFUSING[1]
        }
    );
    assert_eq!(
        grafted.identity_refusal(&display("ACM", 0x0002, Some("ACME PBP"))),
        Some("Picture-by-picture is on.")
    );
}

// --- Find and unsafe_operation: the two lookups --unsafe-model reaches for ---

/// A model name can itself contain a space, so `Vendor Name` matches on the whole string.
///
/// Go: `TestFindAcceptsBothSeparatorsInAnyCase`
#[test]
fn find_accepts_both_separators_in_any_case() {
    for (text, want) in [
        ("LG/38WR85QC-W", "LG 38WR85QC-W"),
        ("lg/38wr85qc-w", "LG 38WR85QC-W"),
        ("LG 38WR85QC-W", "LG 38WR85QC-W"),
        ("  lg 38WR85QC-w  ", "LG 38WR85QC-W"),
        ("AOC/Q27P1B", "AOC Q27P1B"),
        ("aoc q27p1b", "AOC Q27P1B"),
        ("hp/Z27n G2", "HP Z27n G2"),
        ("HP z27N g2", "HP Z27n G2"),
    ] {
        assert_eq!(found(text).full_name(), want, "{text}");
    }
}

/// Case is ignored the way Go's `strings.EqualFold` ignores it, simple Unicode case folding rather
/// than lowercasing: the long s (U+017F) is an s, which lowercasing leaves alone.
#[test]
fn find_folds_case_as_go_does() {
    for (text, want) in [
        ("\u{17F}amsung/G95NC", "Samsung G95NC"),
        ("SAMSUNG/g95nc", "Samsung G95NC"),
        ("\u{17F}AM\u{17F}UNG G95NC", "Samsung G95NC"),
    ] {
        assert_eq!(found(text).full_name(), want, "{text}");
    }
}

/// The character pairs the fold must and must not equate, the cases where it differs from
/// lowercasing both sides: the long s and the Kelvin sign are in an orbit with s and k, the
/// sharp s with its capital, the final sigma with sigma; the dotted capital I and the dotless i
/// fold only under Turkic rules, so neither is an i, and a two-character case mapping (ß, SS)
/// is not an equality.
#[test]
fn equal_fold_is_go_s_simple_folding() {
    for (first, second) in [
        ("\u{17F}", "s"),
        ("\u{17F}", "S"),
        ("\u{212A}", "k"),
        ("\u{212A}", "K"),
        ("\u{1E9E}", "\u{DF}"),
        ("\u{3C2}", "\u{3A3}"),
        ("\u{3C2}", "\u{3C3}"),
        ("\u{1C5}", "\u{1C4}"),
        ("\u{1C5}", "\u{1C6}"),
        ("\u{3D1}", "\u{398}"),
        ("Hello", "hELLO"),
    ] {
        assert!(equal_fold(first, second), "{first:?} {second:?}");
        assert!(equal_fold(second, first), "{second:?} {first:?}");
    }
    for (first, second) in [
        ("\u{131}", "i"),
        ("\u{131}", "I"),
        ("\u{130}", "i"),
        ("\u{130}", "I"),
        ("\u{DF}", "SS"),
        ("\u{DF}", "ss"),
        ("s", "ss"),
        ("a", "b"),
    ] {
        assert!(!equal_fold(first, second), "{first:?} {second:?}");
        assert!(!equal_fold(second, first), "{second:?} {first:?}");
    }
}

/// Go: `TestFindRefusesWhatIsNotAModelName`
#[test]
fn find_refuses_what_is_not_a_model_name() {
    for text in [
        "",
        "   ",
        "LG",
        "38WR85QC-W",
        "LG/",
        "LG/38WR85QC-W ULTRA",
        "LG-38WR85QC-W",
    ] {
        assert_eq!(find(text), None, "{text:?}");
    }
}

/// Go: `TestModelNamesAreUniqueAcrossTheCatalog`
#[test]
fn model_names_are_unique_across_the_catalog() {
    let mut seen = HashSet::new();
    for model in models() {
        let key = format!("{}/{}", model.vendor(), model.name()).to_lowercase();
        assert!(
            seen.insert(key),
            "{} is in the catalog twice",
            model.full_name()
        );
    }
}

/// Go: `TestUnsafeOperationAnswersWhereOperationRefuses`
#[test]
fn unsafe_operation_answers_where_operation_refuses() {
    let model = found("AOC/Q27P1B");
    assert!(
        !model.write_enabled(),
        "this test needs an entry that is not write-enabled"
    );
    assert_eq!(model.operation(name("hdmi")), None);
    let operation = model
        .unsafe_operation(name("hdmi"))
        .expect("a recorded input");
    assert_eq!(
        (operation.mechanism(), operation.value()),
        (Mechanism::InputSource, 0x11)
    );
    assert_eq!(operation.to_string(), "vcp-input-source 0x11");
}

/// Go: `TestUnsafeOperationRefusesAnInputTheModelDoesNotRecord`
#[test]
fn unsafe_operation_refuses_an_input_the_model_does_not_record() {
    let model = found("AOC/Q27P1B");
    assert!(!model.recorded_inputs().any(|input| input == name("usb-c")));
    assert_eq!(model.unsafe_operation(name("usb-c")), None);
}

/// Go: `TestUnsafeOperationMatchesOperationOnAWriteEnabledModel`
#[test]
fn unsafe_operation_matches_operation_on_a_write_enabled_model() {
    let model = found("LG/38WR85QC-W");
    for input in model.recorded_inputs() {
        let enabled = model.operation(input).expect("enabled");
        assert_eq!(model.unsafe_operation(input), Some(enabled), "{input}");
    }
}

// --- input names ---

/// Parsing decides whether a name is well formed, not whether a monitor enables it.
///
/// Go: `TestParseInput`
#[test]
fn input_names_parse_by_the_grammar() {
    for text in [
        "dp",
        "usb-c",
        "hdmi",
        "hdmi1",
        "hdmi2",
        "hdmi3",
        "hdmi10",
        "usb-c2",
        "dvi",
        "vga",
        "thunderbolt",
    ] {
        assert_eq!(name(text).to_string(), text);
    }
    for text in [
        "",
        "DP",
        "displayport",
        "usbc",
        "0xD0",
        "hdmi0",
        "hdmi01",
        "hdmi-1",
        "scart",
    ] {
        assert!(text.parse::<Name>().is_err(), "{text:?} parsed");
    }
}

// --- the generator's copies ---

/// The generator does not depend on monmux, so that a broken generated file can still be
/// regenerated; it mirrors the grades instead, and this is where the copies are compared.
///
/// Go: `TestGeneratorKnowsEveryGrade`
#[test]
fn the_generator_knows_every_grade() {
    assert_eq!(
        Grade::ALL.map(Grade::as_str),
        catalog_gen::Grade::ALL.map(catalog_gen::Grade::as_str)
    );
}

/// Go: `TestGeneratorKnowsEveryMechanism`
#[test]
fn the_generator_knows_every_mechanism() {
    assert_eq!(
        Mechanism::ALL.map(Mechanism::as_str),
        catalog_gen::Mechanism::ALL.map(catalog_gen::Mechanism::as_str)
    );
}

#[test]
fn the_displays_are_the_documented_spellings() {
    let operation = found("LG/38WR85QC-W").operation(DP).expect("dp is enabled");
    assert_eq!(operation.to_string(), "lg-alt-input 0xD0");
    assert_eq!(identity("GSM", 0x77D3, None).to_string(), "GSM/0x77D3");
    assert_eq!(
        identity("GSM", 0x7707, Some("LG HDR 4K")).to_string(),
        "GSM/0x7707 \"LG HDR 4K\""
    );
}

mod compatibility;
