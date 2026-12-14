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

//! The generated region of docs/compatibility.md.

use super::replaced;
use crate::{BEGIN_MARKER, END_MARKER, Error, Rule, generate_document, parse, render_document};

/// The smallest catalog that renders: one disabled model, one input, one note, one source.
const ONE_MODEL: &str = "models:
  - name: TESTER-1
    vendor: Acme
    identities: []
    write_enabled: false
    inputs:
      hdmi2:
        mechanism: vcp-input-source
        value: 0x11
        evidence:
          grade: reported
          by: \"somebody\"
          tool: \"ddcutil\"
          url: https://example.invalid/report
    notes:
      - \"A note that links [testing.md](testing.md) and nothing else.\"
    sources:
      - https://example.invalid/source
";

/// The markers, repeated rather than imported, so a test fails if somebody changes the strings the
/// committed document already carries.
const BEGIN: &str =
    "<!-- BEGIN GENERATED: edit internal/catalog/models.yaml, then run make go-generate -->";
const END: &str = "<!-- END GENERATED -->";

/// A rendered region inside the prose a real document has around it, including prose that looks
/// like the things the splice looks for.
fn surround(body: &str) -> String {
    [
        "# Compatibility",
        "",
        "## What the columns mean",
        "",
        "- **Model** — a | pipe | in hand-written prose.",
        "",
        BEGIN,
        body,
        END,
        "",
        "## What is deliberately not here",
        "",
        "Prose the generator must not touch.",
        "",
    ]
    .join("\n")
}

/// The whole pipeline, for a test that only cares about the output.
fn render(source: &str, existing: &str) -> String {
    generate_document(source, existing).expect("the document renders")
}

/// Where the first line starting with `prefix` is.
fn index_of_prefix(lines: &[&str], prefix: &str) -> Option<usize> {
    lines.iter().position(|line| line.starts_with(prefix))
}

#[test]
fn the_markers_are_the_committed_ones() {
    assert_eq!((BEGIN_MARKER, END_MARKER), (BEGIN, END));
}

/// Go: `TestGenerateDocumentKeepsEveryByteOutsideTheMarkers`
#[test]
fn every_byte_outside_the_markers_is_kept() {
    let existing = surround("stale content the generator replaces");
    let spliced = render(ONE_MODEL, &existing);
    let (before, _) = existing.split_once(BEGIN).expect("a begin marker");
    assert!(
        spliced.starts_with(&format!("{before}{BEGIN}")),
        "{spliced}"
    );
    let (_, after) = existing.split_once(END).expect("an end marker");
    assert!(spliced.ends_with(&format!("{END}{after}")), "{spliced}");
    assert!(!spliced.contains("stale content"), "{spliced}");
}

/// Go: `TestGenerateDocumentIsIdempotent`
#[test]
fn a_second_run_changes_nothing() {
    let once = render(ONE_MODEL, &surround("stale"));
    assert_eq!(render(ONE_MODEL, &once), once);
}

/// Go: `TestGenerateDocumentAutolinksBareURLsOnly`
#[test]
fn bare_urls_only_are_autolinked() {
    let spliced = render(ONE_MODEL, &surround(""));
    for want in [
        "- <https://example.invalid/source>",
        "not verified here: <https://example.invalid/report>",
        "links [testing.md](testing.md) and",
    ] {
        assert!(spliced.contains(want), "no {want:?} in:\n{spliced}");
    }
}

/// Go: `TestGenerateDocumentAutolinksAURLFollowedByProse`
#[test]
fn a_url_followed_by_prose_is_autolinked() {
    let source = replaced(
        ONE_MODEL,
        "      - https://example.invalid/source\n",
        "      - \"https://example.invalid/source - what it says\"\n",
    );
    let spliced = render(&source, &surround(""));
    assert!(
        spliced.contains("- <https://example.invalid/source> - what it says"),
        "{spliced}"
    );
}

/// Models keep the file order (vendor order here, which puts SECOND before FIRST), and inputs are
/// sorted by kind and then by port.
///
/// Go: `TestRenderDocumentOrdersModelsAndInputs`
#[test]
fn models_and_inputs_are_in_catalog_order() {
    let reported =
        "evidence: {grade: reported, by: \"x\", tool: \"y\", url: https://example.invalid/a}";
    let input = |name: &str, value: &str| {
        format!(
            "      {name}:\n        mechanism: lg-alt-input\n        value: {value}\n        {reported}\n"
        )
    };
    let source = format!(
        "models:\n  - name: SECOND\n    vendor: Acme\n    identities: []\n    write_enabled: false\n    \
         inputs:\n{}{}{}{}    notes: [\"second\"]\n    sources: [https://example.invalid/a]\n  - name: \
         FIRST\n    vendor: Bravo\n    identities: []\n    write_enabled: false\n    inputs:\n{}    \
         notes: [\"first\"]\n    sources: [https://example.invalid/a]\n",
        input("usb-c", "0xD1"),
        input("hdmi2", "0x91"),
        input("dp", "0xD0"),
        input("hdmi1", "0x90"),
        input("dp", "0xD0"),
    );
    let lines = render_document(&parse(&source).expect("parses")).expect("renders");
    let inputs: Vec<&str> = lines
        .iter()
        .filter(|line| line.starts_with("| Acme SECOND |"))
        .filter_map(|line| line.split(" | ").nth(2))
        .collect();
    assert_eq!(inputs, ["`dp`", "`hdmi1`", "`hdmi2`", "`usb-c`"]);
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let second = index_of_prefix(&lines, "### Acme SECOND").expect("a SECOND section");
    let first = index_of_prefix(&lines, "### Bravo FIRST").expect("a FIRST section");
    assert!(second < first, "the notes sections are in the wrong order");
}

/// Go: `TestRenderDocumentNamesTheAbsenceOfAnIdentity`
#[test]
fn the_absence_of_an_identity_is_named() {
    let spliced = render(ONE_MODEL, &surround(""));
    assert!(
        spliced.contains("| Acme TESTER-1 | none | `hdmi2` | `0x11` |"),
        "{spliced}"
    );
}

/// Go: `TestGenerateDocumentRefusesADocumentItCannotSplice`
#[test]
fn a_document_without_one_region_is_left_alone() {
    for (name, existing) in [
        ("no begin marker", format!("# Doc\n\n{END}\n")),
        ("no end marker", format!("# Doc\n\n{BEGIN}\n")),
        (
            "neither marker",
            "# Doc\n\nnothing to splice into\n".to_owned(),
        ),
        ("two begin", format!("{BEGIN}\nbody\n{BEGIN}\n{END}\n")),
        ("two end", format!("{BEGIN}\nbody\n{END}\n{END}\n")),
        ("reversed markers", format!("{END}\nbody\n{BEGIN}\n")),
    ] {
        let error = generate_document(ONE_MODEL, &existing).expect_err(name);
        assert!(matches!(error, Error::Markers(_)), "{name} gave {error}");
    }
}

/// Every field that reaches the document is covered by the one marker check.
///
/// Go: `TestRenderDocumentRefusesAMarkerInCatalogText`
#[test]
fn a_marker_in_catalog_text_is_refused() {
    for (name, from, to) in [
        (
            "a note",
            "A note that links",
            format!("{END} A note that links"),
        ),
        (
            "a source",
            "https://example.invalid/source",
            format!("see {END}"),
        ),
        ("a model name", "name: TESTER-1", format!("name: {END}")),
        ("a vendor", "vendor: Acme", format!("vendor: {END}")),
        ("evidence", "by: \"somebody\"", format!("by: \"{BEGIN}\"")),
    ] {
        let error =
            generate_document(&replaced(ONE_MODEL, from, &to), &surround("")).expect_err(name);
        assert!(
            matches!(error, Error::MarkerInContent(_)),
            "{name} gave {error}"
        );
    }
}

/// Go: `TestRenderDocumentValidatesBeforeItRenders`
#[test]
fn the_document_is_validated_before_it_renders() {
    let source = replaced(ONE_MODEL, "        value: 0x11\n", "");
    let error = generate_document(&source, &surround("")).expect_err("no value");
    assert!(error.breaks(Rule::Missing), "{error}");
}

/// Go: `TestRenderDocumentListsCaveatsBetweenNotesAndSources`
#[test]
fn caveats_are_listed_between_notes_and_sources() {
    assert!(!render(ONE_MODEL, &surround("")).contains("Caveats:"));
    let source = replaced(
        ONE_MODEL,
        "          url: https://example.invalid/report\n",
        "          url: https://example.invalid/report\n        caveat: \"Second, see \
         https://example.invalid/firmware for why.\"\n      hdmi1:\n        mechanism: \
         vcp-input-source\n        value: 0x12\n        caveat: \"First.\"\n        evidence:\n          \
         grade: reported\n          by: \"somebody\"\n          tool: \"ddcutil\"\n          url: \
         https://example.invalid/report\n",
    );
    let spliced = render(&source, &surround(""));
    let lines: Vec<&str> = spliced.split('\n').collect();
    let at = |prefix: &str| {
        index_of_prefix(&lines, prefix).unwrap_or_else(|| panic!("no {prefix:?} in:\n{spliced}"))
    };
    let order = [
        at("- A note that links"),
        at("Caveats:"),
        at("- `hdmi1`: First."),
        at("- `hdmi2`: Second, see <https://example.invalid/firmware> for why."),
        at("Sources:"),
    ];
    assert!(order.is_sorted(), "out of place {order:?}:\n{spliced}");
}

/// Go: `TestRenderDocumentMarksAndExplainsARefusedIdentity`
#[test]
fn a_refused_identity_is_marked_and_explained() {
    let source = replaced(
        &replaced(
            &replaced(
                ONE_MODEL,
                "    identities: []\n",
                "    identities:\n      - manufacturer: ACM\n        product_code: 0x0001\n    \
                 refused_identities:\n      - manufacturer: ACM\n        product_code: 0x0002\n        \
                 reason: \"Picture-by-picture is on. Turn it off in the OSD.\"\n",
            ),
            "write_enabled: false",
            "write_enabled: true",
        ),
        "          grade: reported\n          by: \"somebody\"\n          tool: \"ddcutil\"\n          \
         url: https://example.invalid/report\n",
        "          grade: verified\n          date: \"2026-10-21\"\n          tool: \"ddcutil\"\n          \
         note: \"switched\"\n        caveat: \"Check the firmware.\"\n",
    );
    let spliced = render(&source, &surround(""));
    assert!(
        spliced.contains("| Acme TESTER-1 | ACM/0x0001, ACM/0x0002 (refused) | `hdmi2` |"),
        "{spliced}"
    );
    let lines: Vec<&str> = spliced.split('\n').collect();
    let at = |prefix: &str| {
        index_of_prefix(&lines, prefix).unwrap_or_else(|| panic!("no {prefix:?} in:\n{spliced}"))
    };
    let order = [
        at("- A note that links"),
        at("Refused identities:"),
        at("- `ACM/0x0002`: Picture-by-picture is on. Turn it off in the OSD."),
        at("Caveats:"),
    ];
    assert!(order.is_sorted(), "out of place {order:?}:\n{spliced}");
    assert!(!render(ONE_MODEL, &surround("")).contains("Refused identities:"));
}
