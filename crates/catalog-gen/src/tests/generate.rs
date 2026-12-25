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

//! The rules of the catalog file and the Rust they render to.

use super::{ENTRY, replaced, valid};
use crate::schema::{Document, Evidence, Identity, Input, Model, Written};
use crate::{Error, Rule, generate, parse, validate};

/// [`ENTRY`] under another model name, with a product code of its own so the two entries do not
/// also collide on their identity.
fn renamed(name: &str, product_code: u16) -> String {
    replaced(
        &replaced(ENTRY, "name: TEST-1", &format!("name: {name}")),
        "product_code: 0x0001",
        &format!("product_code: 0x{product_code:04X}"),
    )
}

/// [`ENTRY`] as a model monmux will not write to: the flag cleared and no identity at all.
fn disabled_entry(name: &str) -> String {
    let body = replaced(ENTRY, "name: TEST-1", &format!("name: {name}"));
    let body = replaced(&body, "write_enabled: true", "write_enabled: false");
    replaced(
        &body,
        "    identities:\n      - manufacturer: ACM\n        product_code: 0x0001\n",
        "    identities: []\n",
    )
}

/// A one-model catalog whose identity pins a model name.
fn pinned(name: &str, model_name: &str) -> String {
    replaced(
        &replaced(ENTRY, "name: TEST-1", &format!("name: {name}")),
        "        product_code: 0x0001",
        &format!("        product_code: 0x0001\n        model_name: \"{model_name}\""),
    )
}

/// [`valid`] with a caveat written on its one input, exactly as given.
fn caveated(written: &str) -> String {
    replaced(
        &valid(),
        "          note: switched from HDMI 1 to DisplayPort\n",
        &format!(
            "          note: switched from HDMI 1 to DisplayPort\n        caveat: {written}\n"
        ),
    )
}

/// [`valid`] with one refused identity, its reason written exactly as given; an empty reason
/// leaves the key out.
fn refusing(product_code: &str, reason: &str) -> String {
    let mut item = format!(
        "    refused_identities:\n      - manufacturer: ACM\n        product_code: {product_code}\n"
    );
    if !reason.is_empty() {
        item.push_str("        reason: ");
        item.push_str(reason);
        item.push('\n');
    }
    replaced(
        &valid(),
        "    write_enabled: true\n",
        &format!("{item}    write_enabled: true\n"),
    )
}

/// What a rejected file must be rejected with.
#[derive(Clone, Copy, Debug)]
enum Expect {
    Malformed,
    Breaks(Rule),
}

/// Asserts each case is rejected the way it says.
fn assert_rejected(cases: &[(&str, String, Expect)]) {
    for (name, document, expect) in cases {
        let error = generate(document).expect_err(name);
        let matched = match expect {
            Expect::Malformed => matches!(error, Error::Malformed(_)),
            Expect::Breaks(rule) => error.breaks(*rule),
        };
        assert!(matched, "{name} gave {error}, want {expect:?}");
    }
}

/// The write-enabled models first, then by vendor, then by model name: a file that keeps the order
/// is accepted whatever the names look like.
///
/// Go: `TestModelsInCatalogOrderAreAccepted`
#[test]
fn models_in_catalog_order_are_accepted() {
    let source = format!(
        "models:\n{ENTRY}{}{}",
        disabled_entry("TEST-0"),
        replaced(&disabled_entry("ZULU"), "vendor: ACME", "vendor: ZENITH")
    );
    generate(&source).expect("a catalog in order");
}

/// Go: `TestTheSmallestValidCatalogRenders`
#[test]
fn the_smallest_valid_catalog_renders() {
    let rendered = generate(&valid()).expect("a valid catalog");
    for want in [
        "//! Generated - do not edit; edit catalog/models.yaml, then run `make catalog-generate`, which\n",
        "the generated region of `docs/compatibility.md`, and commit both.",
        "pub(super) static MODELS: &[Model] = &[",
        "        name: \"TEST-1\",",
        "Identity { manufacturer: \"ACM\", product_code: 0x0001, model_name: None },",
        "        write_enabled: true,",
        "                input: Name::new(Kind::Dp, None),",
        "                mechanism: Mechanism::LgAltInput,",
        "                value: 0xD0,",
        "                grade: Grade::Verified,",
        "                evidence: \"Direct test on the unit, 2026-09-07, ddcutil: switched from HDMI 1 to DisplayPort\",",
        "        notes: &[",
        "            \"a note about this entry\",",
    ] {
        assert!(rendered.contains(want), "no {want:?} in:\n{rendered}");
    }
}

/// Every rule about an entry being well formed, and the file that breaks it.
///
/// Go: `TestInvalidCatalogsAreRejected`
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one row per rule: the table is the test"
)]
fn invalid_catalogs_are_rejected() {
    let valid = valid();
    let swap = |from: &str, to: &str| replaced(&valid, from, to);
    assert_rejected(&[
        (
            "unknown key",
            swap("    vendor: ACME", "    vendor: ACME\n    color: black"),
            Expect::Malformed,
        ),
        (
            "a value wider than the SH/SL pair",
            swap("value: 0xD0", "value: 0x10000"),
            Expect::Malformed,
        ),
        (
            "a product code wider than two bytes",
            swap("product_code: 0x0001", "product_code: 0x10000"),
            Expect::Malformed,
        ),
        (
            "a negative value",
            swap("value: 0xD0", "value: -1"),
            Expect::Malformed,
        ),
        (
            "a duplicate key",
            swap("    vendor: ACME", "    vendor: ACME\n    vendor: ACME"),
            Expect::Malformed,
        ),
        (
            "a duplicate input name",
            swap(
                "    notes:\n",
                "      dp:\n        mechanism: lg-alt-input\n        value: 0xD1\n    notes:\n",
            ),
            Expect::Malformed,
        ),
        (
            "a tagged input key that decodes to a name already read",
            swap(
                "    notes:\n",
                "      !foo dp:\n        mechanism: lg-alt-input\n        value: 0xD1\n    notes:\n",
            ),
            Expect::Malformed,
        ),
        (
            "a boolean spelled yes",
            swap("write_enabled: true", "write_enabled: yes"),
            Expect::Malformed,
        ),
        (
            "a boolean in another case",
            swap("write_enabled: true", "write_enabled: tRuE"),
            Expect::Malformed,
        ),
        (
            "no models at all",
            "models: []\n".to_owned(),
            Expect::Breaks(Rule::EmptyCatalog),
        ),
        (
            "an empty name",
            swap("name: TEST-1", "name: \"\""),
            Expect::Breaks(Rule::Blank),
        ),
        (
            "a whitespace-only name",
            swap("name: TEST-1", "name: \"   \""),
            Expect::Breaks(Rule::Blank),
        ),
        (
            "an empty vendor",
            swap("vendor: ACME", "vendor: \"\""),
            Expect::Breaks(Rule::Blank),
        ),
        (
            "a whitespace-only vendor",
            swap("vendor: ACME", "vendor: \"  \""),
            Expect::Breaks(Rule::Blank),
        ),
        (
            "an empty source",
            swap("- a named source", "- \"\""),
            Expect::Breaks(Rule::Blank),
        ),
        (
            "a whitespace-only source",
            swap("- a named source", "- \"  \""),
            Expect::Breaks(Rule::Blank),
        ),
        (
            "write-enabled with no identity",
            swap(
                "    identities:\n      - manufacturer: ACM\n        product_code: 0x0001",
                "    identities: []",
            ),
            Expect::Breaks(Rule::IdentityRequired),
        ),
        (
            "not write-enabled but carrying an identity",
            swap("write_enabled: true", "write_enabled: false"),
            Expect::Breaks(Rule::IdentityForbidden),
        ),
        (
            "no inputs",
            swap(
                "    inputs:\n      dp:\n        mechanism: lg-alt-input\n        value: 0xD0\n        \
                 evidence:\n          grade: verified\n          date: \"2026-09-07\"\n          \
                 tool: ddcutil\n          note: switched from HDMI 1 to DisplayPort",
                "    inputs: {}",
            ),
            Expect::Breaks(Rule::NoInputs),
        ),
        (
            "no sources",
            swap("    sources:\n      - a named source", "    sources: []"),
            Expect::Breaks(Rule::NoSources),
        ),
        (
            "an input of an unknown kind",
            swap("      dp:", "      scart:"),
            Expect::Breaks(Rule::UnknownInput),
        ),
        (
            "a port number with a leading zero",
            swap("      dp:", "      hdmi01:"),
            Expect::Breaks(Rule::UnknownInput),
        ),
        (
            "a port number of zero",
            swap("      dp:", "      hdmi0:"),
            Expect::Breaks(Rule::UnknownInput),
        ),
        (
            "a bare and a numbered port of one kind",
            swap(
                "      dp:\n",
                "      usb-c:\n        mechanism: lg-alt-input\n        value: 0xD1\n        \
                 evidence:\n          grade: verified\n          date: \"2026-09-07\"\n          \
                 tool: ddcutil\n          note: switched from DisplayPort to USB-C\n      usb-c2:\n",
            ),
            Expect::Breaks(Rule::MixedNumbering),
        ),
        (
            "a mechanism no backend implements",
            swap("mechanism: lg-alt-input", "mechanism: vcp-60"),
            Expect::Breaks(Rule::UnknownMechanism),
        ),
        (
            "a lowercase manufacturer",
            swap("manufacturer: ACM", "manufacturer: acm"),
            Expect::Breaks(Rule::Manufacturer),
        ),
        (
            "a manufacturer of the wrong length",
            swap("manufacturer: ACM", "manufacturer: ACME"),
            Expect::Breaks(Rule::Manufacturer),
        ),
        (
            "two models with the same name",
            format!(
                "{valid}{}",
                replaced(ENTRY, "product_code: 0x0001", "product_code: 0x0002")
            ),
            Expect::Breaks(Rule::DuplicateModel),
        ),
        (
            "two models of one vendor written out of name order",
            format!("{valid}{}", renamed("TEST-0", 0x0002)),
            Expect::Breaks(Rule::OutOfOrder),
        ),
        (
            "two vendors written out of order",
            format!(
                "{valid}{}",
                replaced(&renamed("TEST-2", 0x0002), "vendor: ACME", "vendor: ABCO")
            ),
            Expect::Breaks(Rule::OutOfOrder),
        ),
        (
            // TEST-0 sorts before TEST-1 by name, so the only rule this pair breaks is that the
            // write-enabled models come first.
            "a write-enabled model written after one that is not",
            format!("models:\n{}{ENTRY}", disabled_entry("TEST-0")),
            Expect::Breaks(Rule::OutOfOrder),
        ),
        (
            "a product code that was never written",
            swap("        product_code: 0x0001\n", ""),
            Expect::Breaks(Rule::Missing),
        ),
        (
            "a null product code",
            swap("product_code: 0x0001", "product_code: null"),
            Expect::Breaks(Rule::Missing),
        ),
        (
            "a value that was never written",
            swap("        value: 0xD0\n", ""),
            Expect::Breaks(Rule::Missing),
        ),
        (
            "a null value",
            swap("value: 0xD0", "value: null"),
            Expect::Breaks(Rule::Missing),
        ),
        (
            "a second YAML document",
            format!("{valid}---\n{ENTRY}"),
            Expect::Malformed,
        ),
        (
            "a second YAML document hidden behind an empty one",
            format!("{valid}---\n---\nmodels:\n{ENTRY}"),
            Expect::Malformed,
        ),
        (
            "a malformed second YAML document",
            format!("{valid}---\nmodels: [oh dear\n"),
            Expect::Malformed,
        ),
        (
            "two models claiming one identity",
            format!("{valid}{}", replaced(ENTRY, "name: TEST-1", "name: TEST-2")),
            Expect::Breaks(Rule::DuplicateIdentity),
        ),
    ]);
}

/// A `SetVCP` carries a 16-bit value, and one recorded entry needs the high byte: truncating it
/// would write something else entirely. Hex scalars read as integers, as yaml.v3 reads them.
///
/// Go: `TestAValueWiderThanAByteRendersInFull`
#[test]
fn a_value_wider_than_a_byte_renders_in_full() {
    let rendered = generate(&replaced(&valid(), "value: 0xD0", "value: 0x1D1")).expect("renders");
    assert!(
        rendered.contains("                value: 0x1D1,"),
        "{rendered}"
    );
    let document = parse(&replaced(
        &valid(),
        "product_code: 0x0001",
        "product_code: 0x77D3",
    ))
    .expect("parses");
    assert_eq!(document.models[0].identities[0].product_code, Some(0x77D3));
    let octal = parse(&replaced(&valid(), "value: 0xD0", "value: 010")).expect("parses");
    assert_eq!(octal.models[0].inputs["dp"].value, Some(8));
    let quoted = parse(&replaced(&valid(), "value: 0xD0", "value: \"0xD0\"")).expect("parses");
    assert_eq!(quoted.models[0].inputs["dp"].value, Some(0xD0));
}

/// What an entry claims, and whether the claim is strong enough to be written to a monitor.
///
/// Go: `TestInvalidEvidenceIsRejected`
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one row per rule: the table is the test"
)]
fn invalid_evidence_is_rejected() {
    let valid = valid();
    let swap = |from: &str, to: &str| replaced(&valid, from, to);
    let verified = "          grade: verified\n          date: \"2026-09-07\"\n          tool: \
                    ddcutil\n          note: switched from HDMI 1 to DisplayPort\n";
    assert_rejected(&[
        (
            "an evidence with no grade",
            swap("          grade: verified\n", ""),
            Expect::Breaks(Rule::UnknownGrade),
        ),
        (
            "an evidence with a grade nobody defined",
            swap("grade: verified", "grade: hearsay"),
            Expect::Breaks(Rule::UnknownGrade),
        ),
        (
            "a verified row with no date",
            swap("          date: \"2026-09-07\"\n", ""),
            Expect::Breaks(Rule::Blank),
        ),
        (
            "a verified row with a blank tool",
            swap("tool: ddcutil", "tool: \"  \""),
            Expect::Breaks(Rule::Blank),
        ),
        (
            "a verified row with no note",
            swap("          note: switched from HDMI 1 to DisplayPort\n", ""),
            Expect::Breaks(Rule::Blank),
        ),
        (
            "a write-enabled model on reported evidence",
            swap(
                verified,
                "          grade: reported\n          by: a tester\n          tool: ddcutil\n          \
                 url: https://example.com/report\n",
            ),
            Expect::Breaks(Rule::UnverifiedEnabled),
        ),
        (
            "a reported row with no reporter",
            swap(
                verified,
                "          grade: reported\n          tool: ddcutil\n          url: \
                 https://example.com/report\n",
            ),
            Expect::Breaks(Rule::Blank),
        ),
        (
            "a reference that is not https",
            swap(
                verified,
                "          grade: reported\n          by: a tester\n          tool: ddcutil\n          \
                 url: http://example.com/report\n",
            ),
            Expect::Breaks(Rule::BadUrl),
        ),
        (
            "an evidence field holding a table separator",
            swap("tool: ddcutil", "tool: \"ddcutil | 2.2.0\""),
            Expect::Breaks(Rule::BadText),
        ),
        (
            "an evidence field holding a line break",
            swap("tool: ddcutil", "tool: \"ddcutil\\n2.2.0\""),
            Expect::Breaks(Rule::BadText),
        ),
        (
            "a blank note",
            swap("- a note about this entry", "- \"  \""),
            Expect::Breaks(Rule::BadNote),
        ),
        (
            "a note holding a table separator",
            swap(
                "- a note about this entry",
                "- \"a note | with a cell separator\"",
            ),
            Expect::Breaks(Rule::BadText),
        ),
        (
            "a source holding a table separator",
            swap("- a named source", "- \"a | source\""),
            Expect::Breaks(Rule::BadText),
        ),
        (
            "a model name holding a table separator",
            swap("name: TEST-1", "name: \"TEST | 1\""),
            Expect::Breaks(Rule::BadText),
        ),
        (
            "a vendor holding a table separator",
            swap("vendor: ACME", "vendor: \"AC | ME\""),
            Expect::Breaks(Rule::BadText),
        ),
        (
            "a vendor holding a line break",
            swap("vendor: ACME", "vendor: \"AC\\nME\""),
            Expect::Breaks(Rule::BadText),
        ),
        (
            // A bare identity matches every display with that code, the pinned entry's included.
            "a bare identity beside a pinned one",
            format!(
                "{valid}{}",
                replaced(
                    &replaced(ENTRY, "name: TEST-1", "name: TEST-2"),
                    "        product_code: 0x0001",
                    "        product_code: 0x0001\n        model_name: ACME 4K",
                )
            ),
            Expect::Breaks(Rule::DuplicateIdentity),
        ),
        (
            "two identities pinning the same name",
            format!(
                "models:\n{}{}",
                pinned("TEST-1", "ACME 4K"),
                pinned("TEST-2", "ACME 4K")
            ),
            Expect::Breaks(Rule::DuplicateIdentity),
        ),
        (
            "a pinned name longer than an EDID descriptor",
            format!("models:\n{}", pinned("TEST-1", "ACME 4K ULTRAWIDE")),
            Expect::Breaks(Rule::ModelName),
        ),
        (
            "a pinned name with untrimmed whitespace",
            format!("models:\n{}", pinned("TEST-1", " ACME 4K")),
            Expect::Breaks(Rule::ModelName),
        ),
        (
            "a pinned name holding a table separator",
            format!("models:\n{}", pinned("TEST-1", "ACME | 4K")),
            Expect::Breaks(Rule::BadText),
        ),
        (
            "a pinned name outside printable ASCII",
            format!("models:\n{}", pinned("TEST-1", "ACME\\t4K")),
            Expect::Breaks(Rule::ModelName),
        ),
    ]);
}

/// A vendor reusing one product code is the case pinning exists for; distinct pinned names are the
/// only shape of it the generator accepts.
///
/// Go: `TestPinnedModelNamesMayShareAProductCode`
#[test]
fn pinned_model_names_may_share_a_product_code() {
    let document = format!(
        "models:\n{}{}",
        pinned("TEST-1", "ACME 4K"),
        pinned("TEST-2", "ACME 5K")
    );
    let rendered = generate(&document).expect("two distinct pinned names");
    for want in [
        "Identity { manufacturer: \"ACM\", product_code: 0x0001, model_name: Some(\"ACME 4K\") },",
        "Identity { manufacturer: \"ACM\", product_code: 0x0001, model_name: Some(\"ACME 5K\") },",
    ] {
        assert!(rendered.contains(want), "no {want:?} in:\n{rendered}");
    }
}

/// Go: `TestAnUnpinnedIdentityRendersNoModelName`
#[test]
fn an_unpinned_identity_renders_no_model_name() {
    let rendered = generate(&valid()).expect("renders");
    assert!(!rendered.contains("model_name: Some("), "{rendered}");
}

/// A stream may open and close with a document marker; only a second document with content is
/// refused.
///
/// Go: `TestDocumentMarkersAroundOneDocumentAreFine`
#[test]
fn document_markers_around_one_document_are_fine() {
    let valid = valid();
    for (name, document) in [
        ("a leading marker", format!("---\n{valid}")),
        ("a trailing marker", format!("{valid}---\n")),
        ("both", format!("---\n{valid}---\n")),
        (
            "an empty document in the middle",
            format!("{valid}---\n---\n"),
        ),
    ] {
        generate(&document).unwrap_or_else(|error| panic!("{name} was rejected: {error}"));
    }
}

/// A document missing a product code and a value comes back as an error, never as a rendered zero
/// byte: the renderers only ever see a validated catalog, in which nothing is missing.
///
/// Go: `TestRenderRefusesADocumentItCannotTrust`
#[test]
fn validation_refuses_a_document_it_cannot_trust() {
    let document = Document {
        models: vec![Model {
            name: "TEST-1".to_owned(),
            vendor: "ACME".to_owned(),
            identities: vec![Identity {
                manufacturer: "ACM".to_owned(),
                product_code: None,
                model_name: String::new(),
            }],
            write_enabled: true,
            inputs: [(
                "dp".to_owned(),
                Input {
                    mechanism: "lg-alt-input".to_owned(),
                    value: None,
                    evidence: Evidence {
                        grade: "verified".to_owned(),
                        date: "2026-09-07".to_owned(),
                        tool: "ddcutil".to_owned(),
                        note: "switched from HDMI 1 to DisplayPort".to_owned(),
                        ..Evidence::default()
                    },
                    caveat: None,
                },
            )]
            .into(),
            notes: vec!["a note about this entry".to_owned()],
            sources: vec!["a named source".to_owned()],
            ..Model::default()
        }],
    };
    let error = validate(&document).expect_err("nothing to render");
    assert!(error.breaks(Rule::Missing), "{error}");
}

/// The rendered file must not depend on the order of the keys in the catalog file, or an unrelated
/// edit would show up as a diff of the bytes sent to a monitor.
///
/// Go: `TestInputsRenderInCatalogOrderWhateverTheFileSays`
#[test]
fn inputs_render_in_catalog_order_whatever_the_file_says() {
    let input = |name: &str, value: &str| {
        format!(
            "      {name}:\n        mechanism: lg-alt-input\n        value: {value}\n        \
             evidence:\n          grade: verified\n          date: \"2026-09-07\"\n          \
             tool: ddcutil\n          note: switched to this input\n"
        )
    };
    let document = format!(
        "models:\n  - name: TEST-1\n    vendor: ACME\n    identities:\n      - manufacturer: ACM\n        \
         product_code: 0x0001\n    write_enabled: true\n    inputs:\n{}{}{}{}{}    sources:\n      \
         - a named source\n",
        input("hdmi2", "0x91"),
        input("dp", "0xD0"),
        input("hdmi1", "0x90"),
        input("hdmi10", "0x99"),
        input("usb-c", "0xD1"),
    );
    let rendered = generate(&document).expect("renders");
    let mut previous = 0;
    for name in [
        "Name::new(Kind::Dp, None)",
        "Name::new(Kind::Hdmi, NonZeroU32::new(1))",
        "Name::new(Kind::Hdmi, NonZeroU32::new(2))",
        "Name::new(Kind::Hdmi, NonZeroU32::new(10))",
        "Name::new(Kind::UsbC, None)",
    ] {
        let at = rendered
            .find(name)
            .unwrap_or_else(|| panic!("{name} is missing"));
        assert!(at > previous, "{name} is rendered out of catalog order");
        previous = at;
    }
}

/// An entry that can never match renders an empty identity list.
///
/// Go: `TestAnUnmatchableModelRendersNilIdentities`
#[test]
fn an_unmatchable_model_renders_no_identity() {
    let document = "models:
  - name: TEST-1
    vendor: ACME
    identities: []
    write_enabled: false
    inputs:
      dp:
        mechanism: lg-alt-input
        value: 0xD0
        evidence:
          grade: reported
          by: a tester
          tool: ddcutil
          url: https://example.com/report
    sources:
      - a named source
";
    let rendered = generate(document).expect("renders");
    assert!(rendered.contains("        identities: &[],"), "{rendered}");
    assert!(
        !rendered.contains("Identity"),
        "an unused import: {rendered}"
    );
}

/// The generated file is committed, and `cargo fmt --check` runs over it: the table opts out of
/// rustfmt, so its layout is the renderer's alone, and everything around it is already formatted.
///
/// Go: `TestTheRenderedCatalogIsAlreadyFormatted`
#[test]
fn the_rendered_table_is_exempt_from_rustfmt() {
    let rendered = generate(&valid()).expect("renders");
    assert!(
        rendered.contains("#[rustfmt::skip]\npub(super) static MODELS: &[Model] = &["),
        "{rendered}"
    );
    assert!(rendered.ends_with("];\n"), "{rendered}");
}

/// An input says it has no caveat by leaving the key out, and that renders `None`; a caveat it
/// does write reaches the generated catalog verbatim.
///
/// Go: `TestACaveatIsRenderedOnlyWhereItIsWritten`
#[test]
fn a_caveat_is_rendered_only_where_it_is_written() {
    let plain = generate(&valid()).expect("renders");
    assert!(
        plain.contains("caveat: None,") && !plain.contains("caveat: Some("),
        "{plain}"
    );
    let rendered = generate(&caveated("\"Check the firmware version.\"")).expect("renders");
    assert!(
        rendered.contains("caveat: Some(\"Check the firmware version.\"),"),
        "{rendered}"
    );
}

/// `caveat:`, `caveat: null` and `caveat: ~` are mistakes, not the absence they look like, and a
/// value that is not text breaks the caveat rule rather than the decoding.
///
/// Go: `TestABadCaveatIsRejected`
#[test]
fn a_bad_caveat_is_rejected() {
    for (name, written) in [
        ("an empty value", String::new()),
        ("null", "null".to_owned()),
        ("a tilde", "~".to_owned()),
        ("an empty string", "\"\"".to_owned()),
        ("a blank string", "\"   \"".to_owned()),
        ("leading whitespace", "\" Check the firmware.\"".to_owned()),
        ("trailing whitespace", "\"Check the firmware. \"".to_owned()),
        ("a number", "123".to_owned()),
        ("a boolean", "true".to_owned()),
        ("a map", "{text: Check the firmware.}".to_owned()),
        ("a list", "[Check the firmware.]".to_owned()),
        ("a pipe", "\"Check | the firmware.\"".to_owned()),
        ("a line break", "\"Check the\\nfirmware.\"".to_owned()),
        (
            "one byte over the length",
            format!("\"{}\"", "x".repeat(201)),
        ),
    ] {
        let error = generate(&caveated(&written)).expect_err(name);
        assert!(error.breaks(Rule::BadCaveat), "{name} gave {error}");
    }
}

/// The limit is inclusive, and a string that merely spells a null is a string.
///
/// Go: `TestACaveatAtTheLimitIsAccepted`
#[test]
fn a_caveat_at_the_limit_is_accepted() {
    for written in [format!("\"{}\"", "x".repeat(200)), "\"null\"".to_owned()] {
        generate(&caveated(&written))
            .unwrap_or_else(|error| panic!("caveat: {written} was rejected: {error}"));
    }
}

/// Go: `TestARefusedIdentityRendersWithItsReason`
#[test]
fn a_refused_identity_renders_with_its_reason() {
    let rendered = generate(&refusing("0x0002", "\"Turn PBP off.\"")).expect("renders");
    for want in [
        "        refused_identities: &[\n            RefusedIdentity {",
        "identity: Identity { manufacturer: \"ACM\", product_code: 0x0002, model_name: None },",
        "reason: \"Turn PBP off.\",",
        "Identity { manufacturer: \"ACM\", product_code: 0x0001, model_name: None },",
        "use super::{Grade, Identity, InputOp, Mechanism, Model, RefusedIdentity};",
    ] {
        assert!(rendered.contains(want), "no {want:?} in:\n{rendered}");
    }
    let plain = generate(&valid()).expect("renders");
    assert!(
        plain.contains("        refused_identities: &[],") && !plain.contains("RefusedIdentity"),
        "{plain}"
    );
}

/// Refusal is membership of the list: the decoder puts a refused identity there whatever its
/// reason says, and the validation rejects the reason.
///
/// Go: `TestARefusedIdentityIsRefusedByWhereItIsWritten`
#[test]
fn a_refused_identity_is_refused_by_where_it_is_written() {
    for reason in ["", "null", "\"\""] {
        let document = parse(&refusing("0x0002", reason)).expect("parses");
        let model = &document.models[0];
        assert_eq!(model.refused_identities.len(), 1, "reason {reason:?}");
        assert_eq!(model.identities.len(), 1, "reason {reason:?}");
        assert_eq!(model.refused_identities[0].product_code, Some(0x0002));
        assert_eq!(model.identities[0].product_code, Some(0x0001));
        let expected_reason = match reason {
            "" => None,
            "null" => Some(Written::NotText),
            _ => Some(Written::Text(String::new())),
        };
        assert_eq!(model.refused_identities[0].reason, expected_reason);
        let error = validate(&document).expect_err(reason);
        assert!(
            error.breaks(Rule::BadRefusal),
            "reason {reason:?} gave {error}"
        );
    }
}

/// Go: `TestABadRefusedIdentityIsRejected`
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one row per rule: the table is the test"
)]
fn a_bad_refused_identity_is_rejected() {
    let good = || refusing("0x0002", "\"Turn PBP off.\"");
    let without_allowed = |text: &str| {
        replaced(
            text,
            "    identities:\n      - manufacturer: ACM\n        product_code: 0x0001\n",
            "    identities: []\n",
        )
    };
    assert_rejected(&[
        (
            "no reason",
            refusing("0x0002", ""),
            Expect::Breaks(Rule::BadRefusal),
        ),
        (
            "an empty reason",
            refusing("0x0002", "''"),
            Expect::Breaks(Rule::BadRefusal),
        ),
        (
            "a null reason",
            refusing("0x0002", "null"),
            Expect::Breaks(Rule::BadRefusal),
        ),
        (
            "a tilde reason",
            refusing("0x0002", "~"),
            Expect::Breaks(Rule::BadRefusal),
        ),
        (
            "a blank reason",
            refusing("0x0002", "\"  \""),
            Expect::Breaks(Rule::BadRefusal),
        ),
        (
            "an untrimmed reason",
            refusing("0x0002", "\"Turn PBP off. \""),
            Expect::Breaks(Rule::BadRefusal),
        ),
        (
            "a numeric reason",
            refusing("0x0002", "42"),
            Expect::Breaks(Rule::BadRefusal),
        ),
        (
            "a map for a reason",
            refusing("0x0002", "{why: PBP}"),
            Expect::Breaks(Rule::BadRefusal),
        ),
        (
            "a reason holding a pipe",
            refusing("0x0002", "\"PBP | PIP\""),
            Expect::Breaks(Rule::BadRefusal),
        ),
        (
            "a reason one byte too long",
            refusing("0x0002", &format!("\"{}\"", "x".repeat(201))),
            Expect::Breaks(Rule::BadRefusal),
        ),
        (
            "an unknown key",
            replaced(
                &good(),
                "        reason:",
                "        color: black\n        reason:",
            ),
            Expect::Malformed,
        ),
        (
            "a lowercase manufacturer",
            replaced(
                &good(),
                "      - manufacturer: ACM\n        product_code: 0x0002",
                "      - manufacturer: acm\n        product_code: 0x0002",
            ),
            Expect::Breaks(Rule::Manufacturer),
        ),
        (
            "no product code",
            replaced(&good(), "        product_code: 0x0002\n", ""),
            Expect::Breaks(Rule::Missing),
        ),
        (
            "the same fingerprint allowed and refused",
            refusing("0x0001", "\"Turn PBP off.\""),
            Expect::Breaks(Rule::DuplicateIdentity),
        ),
        (
            "a refused fingerprint another model allows",
            format!("{}{}", good(), renamed("TEST-2", 0x0002)),
            Expect::Breaks(Rule::DuplicateIdentity),
        ),
        (
            "only refused identities on a write-enabled model",
            without_allowed(&good()),
            Expect::Breaks(Rule::IdentityRequired),
        ),
        (
            "a refused identity on a model that is not write-enabled",
            replaced(
                &without_allowed(&good()),
                "write_enabled: true",
                "write_enabled: false",
            ),
            Expect::Breaks(Rule::IdentityForbidden),
        ),
    ]);
}

/// Go: `TestARefusalReasonAtTheLimitIsAccepted`
#[test]
fn a_refusal_reason_at_the_limit_is_accepted() {
    generate(&refusing("0x0002", &format!("\"{}\"", "x".repeat(200))))
        .expect("a reason of 200 bytes");
}

/// Every rule a file breaks is reported at once, so a contributor sees the whole list.
#[test]
fn every_broken_rule_is_reported_at_once() {
    let document = replaced(
        &replaced(&valid(), "manufacturer: ACM", "manufacturer: acm"),
        "- a named source",
        "- \"a | source\"",
    );
    let error = generate(&document).expect_err("two rules broken");
    assert!(
        error.breaks(Rule::Manufacturer) && error.breaks(Rule::BadText),
        "{error}"
    );
}

/// The evidence sentence is what a reader of the compatibility page judges a row by, so every
/// grade reads the same way whoever wrote the entry.
///
/// Go: `TestRenderEvidenceComposesOneSentencePerGrade`
#[test]
fn the_evidence_composes_one_sentence_per_grade() {
    use crate::catalog::{Grade, Mechanism, sentence};
    let evidence = |by: &str, tool: &str, date: &str, url: &str, note: &str| Evidence {
        grade: String::new(),
        by: by.to_owned(),
        tool: tool.to_owned(),
        date: date.to_owned(),
        url: url.to_owned(),
        note: note.to_owned(),
    };
    for (name, grade, input, fields, want) in [
        (
            "verified",
            Grade::Verified,
            "dp",
            evidence(
                "",
                "Linux (ddcutil) and macOS (m1ddc)",
                "2026-09-07",
                "",
                "switched from USB-C to DisplayPort",
            ),
            "Direct test on the unit, 2026-09-07, Linux (ddcutil) and macOS (m1ddc): switched \
             from USB-C to DisplayPort",
        ),
        (
            "documented",
            Grade::Documented,
            "hdmi1",
            evidence("LG", "", "", "https://example.com/manual.pdf", ""),
            "Documented by LG for the exact TEST-1: HDMI 1 is 0xD0 over the LG side channel \
             (source address 0x50, VCP 0xF4); no field report; not verified here: \
             https://example.com/manual.pdf",
        ),
        (
            "reported",
            Grade::Reported,
            "usb-c",
            evidence("a tester", "ddcutil", "", "https://example.com/report", ""),
            "Reported working on the exact TEST-1 by a tester (ddcutil): switching to USB-C with \
             0xD0 over the LG side channel (source address 0x50, VCP 0xF4) succeeded; not \
             verified here: https://example.com/report",
        ),
        (
            "quoted",
            Grade::Quoted,
            "thunderbolt",
            evidence("a tester", "ddcutil", "", "https://example.com/report", ""),
            "Weaker report on the exact TEST-1 by a tester (ddcutil): the report quotes 0xD0 for \
             Thunderbolt and says it works, without saying which inputs were tried individually; \
             not verified here: https://example.com/report",
        ),
        (
            "a note is folded in before the reference",
            Grade::Reported,
            "dp",
            evidence(
                "a tester",
                "ddcutil",
                "",
                "https://example.com/report",
                "found by looping over candidate values",
            ),
            "Reported working on the exact TEST-1 by a tester (ddcutil): switching to \
             DisplayPort with 0xD0 over the LG side channel (source address 0x50, VCP 0xF4) \
             succeeded; found by looping over candidate values; not verified here: \
             https://example.com/report",
        ),
    ] {
        let input = input.parse().expect("a well-formed name");
        assert_eq!(
            sentence("TEST-1", input, Mechanism::LgAltInput, 0xD0, grade, &fields),
            want,
            "{name}"
        );
    }
}
