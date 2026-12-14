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

//! The catalog section of the release notes.

use std::path::{Path, PathBuf};

use super::replaced;
use crate::cli::{self, Failure};
use crate::relnotes::{compare, render_inputs};
use crate::{Document, Error, parse};

/// One write-enabled model with two identities and one input: the starting point of every case
/// that takes something away again.
const ENABLED_ENTRY: &str = "models:
  - name: MX100
    vendor: Testco
    identities:
      - manufacturer: TST
        product_code: 0x1000
      - manufacturer: TST
        product_code: 0x1001
    write_enabled: true
    inputs:
      dp:
        mechanism: lg-alt-input
        value: 0xD0
        evidence:
          grade: verified
          date: \"2026-01-02\"
          tool: \"ddcutil 2.2.5\"
          note: \"switched on the unit\"
    notes:
      - \"A note.\"
    sources:
      - https://example.invalid/mx100
";

/// The same model with the flag and one identity taken away and nothing added.
const DISABLED_ENTRY: &str = "models:
  - name: MX100
    vendor: Testco
    identities:
      - manufacturer: TST
        product_code: 0x1000
    write_enabled: false
    inputs:
      dp:
        mechanism: lg-alt-input
        value: 0xD0
        evidence:
          grade: verified
          date: \"2026-01-02\"
          tool: \"ddcutil 2.2.5\"
          note: \"switched on the unit\"
    notes:
      - \"A note.\"
    sources:
      - https://example.invalid/mx100
";

/// An `hdmi` input recorded on reported evidence, inserted before the notes.
const HDMI_INPUT: &str = "      hdmi:
        mechanism: vcp-input-source
        value: 0x11
        evidence:
          grade: reported
          by: \"somebody\"
          tool: \"ddcutil\"
          url: https://example.invalid/mx100
    notes:";

/// One of the fixtures: the same synthetic catalog one release apart.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/testdata/relnotes")
        .join(name)
}

fn document(source: &str) -> Document {
    parse(source).expect("the catalog parses")
}

/// Runs the tool over two catalog files the way the workflow does: the Markdown, and the status
/// line it appended.
fn release(previous: &Path, current: &Path) -> (String, String) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let status = directory.path().join("status");
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    cli::relnotes(
        [
            "relnotes".as_ref(),
            "--previous".as_ref(),
            "v0.1.0".as_ref(),
            "--status".as_ref(),
            status.as_os_str(),
            previous.as_os_str(),
            current.as_os_str(),
        ],
        &mut stdout,
        &mut stderr,
    )
    .expect("relnotes runs");
    assert!(stderr.is_empty(), "{}", String::from_utf8_lossy(&stderr));
    (
        String::from_utf8(stdout).expect("UTF-8 notes"),
        std::fs::read_to_string(status).expect("the status file"),
    )
}

fn assert_holds(rendered: &str, wanted: &[&str]) {
    for line in wanted {
        assert!(rendered.contains(line), "no {line:?} in:\n{rendered}");
    }
}

/// Go: `TestReleaseNotesNameEveryEnablingChange`
#[test]
fn every_enabling_change_is_named() {
    let (rendered, status) = release(&fixture("previous.yaml"), &fixture("current.yaml"));
    assert_eq!(status, "enabled=true\n");
    assert_holds(
        &rendered,
        &[
            "## Catalog",
            "**This release changes which bytes monmux can send to a monitor.**",
            "### Models newly write-enabled",
            "- `Testco/RX200` — write-enabled on `hdmi` (`0x11` via `vcp-input-source`)",
            "### Inputs newly enabled",
            "- `Testco/MX100` — `usb-c` (`0xD2` via `lg-alt-input`)",
            "### Values changed on an enabled input",
            "- `Testco/MX100` — `dp` changed from `0xD0` via `lg-alt-input` to `0xD1` via \
             `lg-alt-input`",
            "### Identities added",
            "- `Testco/MX100` — matches `TST/0x1001` \"MX100 REV B\"",
            "- `Testco/RX200` — matches `TST/0x2000`",
            "### Models newly recorded, reachable with `--unsafe-model`",
            "- `Newco/AB10` — recorded on `hdmi2` (`0x12` via `vcp-input-source`)",
            "### Models removed from the catalog",
            "- `Otherco/ZZ900` — removed from the catalog",
            // RX200 kept its value and changed only its grade, so the move is reported where it
            // belongs and not as a changed value.
            "### Evidence, notes and sources",
            "- `Testco/RX200` — changed: the evidence for `hdmi`",
        ],
    );
}

/// Go: `TestAnUnchangedCatalogSaysSo`
#[test]
fn an_unchanged_catalog_says_so() {
    let (rendered, status) = release(&fixture("current.yaml"), &fixture("current.yaml"));
    assert_eq!(status, "enabled=false\n");
    assert_holds(
        &rendered,
        &["No catalog change: this release writes exactly what v0.1.0 wrote."],
    );
}

/// Go: `TestTheFirstReleaseComparesAgainstAnEmptyCatalog`
#[test]
fn the_first_release_compares_against_an_empty_catalog() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let empty = directory.path().join("empty.yaml");
    std::fs::write(&empty, "").expect("the empty catalog");
    let (rendered, status) = release(&empty, &fixture("current.yaml"));
    assert_eq!(status, "enabled=true\n");
    assert_holds(
        &rendered,
        &[
            "- `Testco/MX100` — new entry, write-enabled on `dp` (`0xD1` via `lg-alt-input`), \
             `usb-c` (`0xD2` via `lg-alt-input`)",
            "- `Newco/AB10` — recorded on `hdmi2` (`0x12` via `vcp-input-source`)",
        ],
    );
}

/// Two entries whose vendor and name join to the same `VENDOR/MODEL` text are two entries: a
/// catalog compared with itself changes nothing, whatever their values. Indexed by the joined name,
/// the second overwrote the first and the comparison reported a value change.
///
/// Rust only: Go's relnotes indexes by the joined name.
#[test]
fn entries_whose_joined_names_collide_are_kept_apart() {
    let first = replaced(
        DISABLED_ENTRY,
        "name: MX100\n    vendor: Testco",
        "name: B/C\n    vendor: A",
    );
    let second = replaced(
        &replaced(
            DISABLED_ENTRY,
            "name: MX100\n    vendor: Testco",
            "name: C\n    vendor: A/B",
        ),
        "value: 0xD0",
        "value: 0xD3",
    );
    let second = replaced(&second, "models:\n", "");
    let second = replaced(&second, "product_code: 0x1000", "product_code: 0x1002");
    let catalog = document(&format!("{first}{second}"));
    let comparison = compare(&catalog, &catalog);
    assert!(!comparison.enabling(), "{}", comparison.markdown("v0.1.0"));
    assert_holds(
        &comparison.markdown("v0.1.0"),
        &["No catalog change: this release writes exactly what v0.1.0 wrote."],
    );
}

/// Go: `TestTakingSomethingAwayIsNotAnEnablingChange`
#[test]
fn taking_something_away_is_not_an_enabling_change() {
    let comparison = compare(&document(ENABLED_ENTRY), &document(DISABLED_ENTRY));
    assert!(!comparison.enabling());
    assert_holds(
        &comparison.markdown("v0.1.0"),
        &[
            "Nothing became sendable in this release.",
            "### Identities removed",
            "- `Testco/MX100` — no longer matches `TST/0x1001`",
            "### Models no longer write-enabled",
            "- `Testco/MX100` — no longer write-enabled",
        ],
    );
}

/// Recording an input on a model that is not write-enabled adds a value the previous binary could
/// not send at all: `--unsafe-model` sends exactly this.
///
/// Go: `TestARecordedInputIsEnablingBecauseOfTheOverride`
#[test]
fn a_recorded_input_is_enabling_because_of_the_override() {
    let after = replaced(DISABLED_ENTRY, "    notes:", HDMI_INPUT);
    let comparison = compare(&document(DISABLED_ENTRY), &document(&after));
    assert!(comparison.enabling());
    assert_holds(
        &comparison.markdown("v0.1.0"),
        &[
            "### Inputs newly recorded, reachable with `--unsafe-model`",
            "- `Testco/MX100` — `hdmi` (`0x11` via `vcp-input-source`)",
        ],
    );
}

/// Go: `TestAnInputAddedWhileTheModelWasDisabledIsStillReported`
#[test]
fn an_input_added_while_the_model_was_disabled_is_still_reported() {
    let after = replaced(DISABLED_ENTRY, "    notes:", HDMI_INPUT);
    let comparison = compare(&document(ENABLED_ENTRY), &document(&after));
    assert!(comparison.enabling());
    assert_holds(
        &comparison.markdown("v0.1.0"),
        &[
            "### Inputs newly recorded, reachable with `--unsafe-model`",
            "- `Testco/MX100` — `hdmi` (`0x11` via `vcp-input-source`)",
            "### Models no longer write-enabled",
        ],
    );
}

/// Go: `TestAValueChangedOnARecordedInputIsEnabling`
#[test]
fn a_value_changed_on_a_recorded_input_is_enabling() {
    let after = replaced(DISABLED_ENTRY, "value: 0xD0", "value: 0xD3");
    let comparison = compare(&document(DISABLED_ENTRY), &document(&after));
    assert!(comparison.enabling());
    assert_holds(
        &comparison.markdown("v0.1.0"),
        &[
            "### Values changed on a recorded input",
            "- `Testco/MX100` — `dp` changed from `0xD0` via `lg-alt-input` to `0xD3` via \
             `lg-alt-input`",
        ],
    );
}

/// `ENABLED_ENTRY` with a caveat on its dp input.
fn with_caveat(caveat: &str) -> String {
    replaced(
        ENABLED_ENTRY,
        "          note: \"switched on the unit\"",
        &format!("          note: \"switched on the unit\"\n        caveat: \"{caveat}\""),
    )
}

/// Evidence, notes and sources never reach a monitor, so moving one enables nothing, but the notes
/// still say the catalog changed.
///
/// Go: `TestRecordKeepingChangesAreReportedWithoutEnablingAnything`
#[test]
fn record_keeping_changes_are_reported_without_enabling_anything() {
    for (name, before, after, wanted) in [
        (
            "evidence",
            ENABLED_ENTRY.to_owned(),
            replaced(
                ENABLED_ENTRY,
                "\"switched on the unit\"",
                "\"switched it twice\"",
            ),
            "- `Testco/MX100` — changed: the evidence for `dp`",
        ),
        (
            "notes",
            ENABLED_ENTRY.to_owned(),
            replaced(ENABLED_ENTRY, "\"A note.\"", "\"A different note.\""),
            "- `Testco/MX100` — changed: the notes",
        ),
        (
            "sources",
            ENABLED_ENTRY.to_owned(),
            replaced(
                ENABLED_ENTRY,
                "https://example.invalid/mx100",
                "https://example.invalid/other",
            ),
            "- `Testco/MX100` — changed: the sources",
        ),
        (
            "a caveat added",
            ENABLED_ENTRY.to_owned(),
            with_caveat("Check the firmware."),
            "- `Testco/MX100` — changed: the caveat for `dp`",
        ),
        (
            "a caveat reworded",
            with_caveat("Check the firmware."),
            with_caveat("Check the firmware version in the OSD."),
            "- `Testco/MX100` — changed: the caveat for `dp`",
        ),
        (
            "a caveat removed",
            with_caveat("Check the firmware."),
            ENABLED_ENTRY.to_owned(),
            "- `Testco/MX100` — changed: the caveat for `dp`",
        ),
    ] {
        let comparison = compare(&document(&before), &document(&after));
        assert!(!comparison.enabling(), "{name} was reported as enabling");
        assert_holds(
            &comparison.markdown("v0.1.0"),
            &["### Evidence, notes and sources", wanted],
        );
    }
}

/// Go: `TestInputsAreListedInCatalogOrder`
#[test]
fn inputs_are_listed_in_catalog_order() {
    let quoted = "evidence: {grade: quoted, by: \"somebody\", tool: \"ddcutil\", url: \
                  https://example.invalid/mx100}";
    let source = format!(
        "models:\n  - name: MX100\n    vendor: Testco\n    identities: []\n    write_enabled: false\n    \
         inputs:\n      hdmi2:\n        mechanism: vcp-input-source\n        value: 0x12\n        \
         {quoted}\n      dp:\n        mechanism: vcp-input-source\n        value: 0x0F\n        \
         {quoted}\n      hdmi1:\n        mechanism: vcp-input-source\n        value: 0x11\n        \
         {quoted}\n    sources:\n      - https://example.invalid/mx100\n"
    );
    assert_eq!(
        render_inputs(&document(&source).models[0]),
        "`dp` (`0x0F` via `vcp-input-source`), `hdmi1` (`0x11` via `vcp-input-source`), \
         `hdmi2` (`0x12` via `vcp-input-source`)"
    );
}

/// Go: `TestRunNeedsTwoCatalogFiles`
#[test]
fn two_catalog_files_are_needed() {
    let previous = fixture("previous.yaml");
    let current = fixture("current.yaml");
    for (name, paths) in [
        ("none", vec![]),
        ("one", vec![current.clone()]),
        ("three", vec![previous, current.clone(), current]),
    ] {
        let args = std::iter::once(PathBuf::from("relnotes")).chain(paths);
        let failure = cli::relnotes(args, &mut Vec::new(), &mut Vec::new()).expect_err(name);
        assert!(
            matches!(failure, Failure::Usage(_)),
            "{name} gave {failure}"
        );
    }
}

/// Go: `TestRunReportsAMalformedCatalog`
#[test]
fn a_malformed_catalog_is_reported() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let broken = directory.path().join("broken.yaml");
    std::fs::write(&broken, "models:\n  - unknown_key: 1\n").expect("the broken catalog");
    let failure = cli::relnotes(
        [PathBuf::from("relnotes"), fixture("previous.yaml"), broken],
        &mut Vec::new(),
        &mut Vec::new(),
    )
    .expect_err("a malformed catalog");
    assert!(
        matches!(
            failure,
            Failure::Parse {
                source: Error::Malformed(_),
                ..
            }
        ),
        "{failure}"
    );
}

/// Without `--status`, the status line goes to stderr.
#[test]
fn the_status_goes_to_stderr_without_a_file() {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    cli::relnotes(
        [
            PathBuf::from("relnotes"),
            fixture("current.yaml"),
            fixture("current.yaml"),
        ],
        &mut stdout,
        &mut stderr,
    )
    .expect("relnotes runs");
    assert_eq!(String::from_utf8(stderr).expect("UTF-8"), "enabled=false\n");
    assert!(
        String::from_utf8(stdout)
            .expect("UTF-8")
            .contains("exactly what the previous release wrote.")
    );
}

/// `ENABLED_ENTRY` matching only its first product code.
fn without_second_identity() -> String {
    replaced(
        ENABLED_ENTRY,
        "      - manufacturer: TST\n        product_code: 0x1001\n",
        "",
    )
}

/// One refused identity added to a catalog built from `ENABLED_ENTRY`.
fn with_refused(source: &str, product_code: &str, reason: &str) -> String {
    replaced(
        source,
        "    write_enabled: true\n",
        &format!(
            "    refused_identities:\n      - manufacturer: TST\n        product_code: \
             {product_code}\n        reason: \"{reason}\"\n    write_enabled: true\n"
        ),
    )
}

/// An identity allowed now and not before is the one transition that makes monmux write to a
/// display it used to refuse; every other move into, out of or within the refused list leaves
/// that display refused.
///
/// Go: `TestIdentityTransitionsAreEnablingOnlyWhenTheyAllowAWrite`
#[test]
fn identity_transitions_are_enabling_only_when_they_allow_a_write() {
    const PBP: &str = "Picture-by-picture is on.";
    const REWORDED: &str = "Picture-by-picture is on. Turn it off in the OSD.";
    for (name, before, after, section, wanted, enabling) in [
        (
            "a new allowed identity",
            without_second_identity(),
            ENABLED_ENTRY.to_owned(),
            "### Identities added",
            "- `Testco/MX100` — matches `TST/0x1001`",
            true,
        ),
        (
            "a refused identity allowed",
            with_refused(&without_second_identity(), "0x1001", PBP),
            ENABLED_ENTRY.to_owned(),
            "### Identities added",
            "- `Testco/MX100` — matches `TST/0x1001`, which it used to refuse",
            true,
        ),
        (
            "an allowed identity refused",
            ENABLED_ENTRY.to_owned(),
            with_refused(&without_second_identity(), "0x1001", PBP),
            "### Identities now refused",
            "- `Testco/MX100` — refuses `TST/0x1001`, which it used to match",
            false,
        ),
        (
            "a new refused identity",
            ENABLED_ENTRY.to_owned(),
            with_refused(ENABLED_ENTRY, "0x1002", PBP),
            "### Identities now refused",
            "- `Testco/MX100` — recognizes and refuses `TST/0x1002`",
            false,
        ),
        (
            "a refused identity removed",
            with_refused(ENABLED_ENTRY, "0x1002", PBP),
            ENABLED_ENTRY.to_owned(),
            "### Identities removed",
            "- `Testco/MX100` — no longer recognizes `TST/0x1002`, which it refused",
            false,
        ),
        (
            "a refusal reason reworded",
            with_refused(ENABLED_ENTRY, "0x1002", PBP),
            with_refused(ENABLED_ENTRY, "0x1002", REWORDED),
            "### Evidence, notes and sources",
            "- `Testco/MX100` — changed: the refusal reason for `TST/0x1002`",
            false,
        ),
    ] {
        let comparison = compare(&document(&before), &document(&after));
        assert_eq!(comparison.enabling(), enabling, "{name}");
        let rendered = comparison.markdown("v0.1.0");
        let at = rendered
            .find(&format!("{section}\n"))
            .unwrap_or_else(|| panic!("{name}: no {section:?} in:\n{rendered}"));
        assert!(
            rendered[at..].contains(wanted),
            "{name}: no {wanted:?} in:\n{rendered}"
        );
        // Exactly one line moved, so nothing else may have been reported.
        assert_eq!(rendered.matches("\n- ").count(), 1, "{name}:\n{rendered}");
    }
}
