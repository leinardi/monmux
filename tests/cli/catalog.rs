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

//! `monmux catalog list` and `monmux catalog show`: the compiled-in catalog, and no monitor.

use monmux::catalog::{self, Model};
use monmux::cli::Exit;
use serde_json::{Value, json};

use crate::world::{FOOTER, World, caveat_of};

/// The model rows of `catalog list`, without the header, the blank line and the summary; and the
/// summary.
fn rows(stdout: &str) -> (Vec<&str>, &str) {
    let lines: Vec<&str> = stdout.trim_end_matches('\n').split('\n').collect();
    assert!(lines.len() >= 3, "catalog list printed only:\n{stdout}");
    assert!(lines[0].starts_with("VENDOR"), "{}", lines[0]);
    assert_eq!(
        lines[lines.len() - 2],
        "",
        "no blank line before the summary"
    );
    (lines[1..lines.len() - 2].to_vec(), lines[lines.len() - 1])
}

/// How many entries monmux may write to.
fn write_enabled(models: &[Model]) -> usize {
    models.iter().filter(|model| model.write_enabled()).count()
}

/// Go: `TestCatalogListIsInCatalogOrder`
#[test]
fn catalog_list_is_in_catalog_order() {
    let world = World::lg();
    let ran = world.run(&["catalog", "list"]);
    assert_eq!((ran.exit, ran.stderr.as_str()), (Exit::Success, ""));
    let models = catalog::models();
    let (rows, summary) = rows(&ran.stdout);
    assert_eq!(rows.len(), models.len());
    for (row, model) in rows.iter().zip(models) {
        assert!(
            row.starts_with(model.vendor()) && row.contains(model.name()),
            "{row:?} is not {}",
            model.full_name()
        );
    }
    assert_eq!(
        summary,
        format!(
            "{} models, {} write-enabled.",
            models.len(),
            write_enabled(models)
        )
    );
    assert!(world.fake.calls().is_empty() && !world.wrote());
}

/// Go: `TestCatalogListFiltersCaseInsensitively`
#[test]
fn catalog_list_filters_case_insensitively() {
    let ran = World::lg().run(&["catalog", "list", "aOc"]);
    assert_eq!(ran.exit, Exit::Success);
    let wanted = catalog::models()
        .iter()
        .filter(|model| model.vendor().eq_ignore_ascii_case("AOC"))
        .count();
    let (rows, _) = rows(&ran.stdout);
    assert_eq!(rows.len(), wanted, "{}", ran.stdout);
    assert!(rows.iter().all(|row| row.starts_with("AOC")), "{rows:?}");
}

/// Go: `TestCatalogListVerboseCarriesValueAndGrade`
#[test]
fn catalog_list_verbose_carries_value_and_grade() {
    let ran = World::lg().run(&["catalog", "list", "Q27P1B", "--verbose"]);
    assert_eq!(ran.exit, Exit::Success);
    let (rows, _) = rows(&ran.stdout);
    assert_eq!(rows.len(), 1, "{}", ran.stdout);
    assert!(
        rows[0].contains("dp 0x0F reported") && rows[0].contains("vga 0x01 reported"),
        "{}",
        rows[0]
    );
}

/// Go: `TestCatalogListJSONDecodes`
#[test]
fn catalog_list_json_decodes() {
    let ran = World::lg().run(&["catalog", "list", "--json"]);
    assert_eq!(ran.exit, Exit::Success);
    let document = ran.json();
    let models = catalog::models();
    assert_eq!(document["schemaVersion"], 1);
    assert_eq!(document["count"], models.len());
    assert_eq!(
        document["models"].as_array().map(Vec::len),
        Some(models.len())
    );
    assert_eq!(document["writeEnabled"], write_enabled(models));
    let first = &document["models"][0];
    assert_eq!(first["vendor"], models[0].vendor());
    assert_eq!(first["name"], models[0].name());
    assert_eq!(first["fullName"], models[0].full_name());
    assert_eq!(first["writeEnabled"], true);
    let input = &first["inputs"][0];
    assert_eq!(
        (&input["valueHex"], &input["grade"], &input["label"]),
        (&json!("0xD0"), &json!("verified"), &json!("DisplayPort"))
    );
}

/// The label is the one human string a client may show without inventing a spelling of its own,
/// so it is exactly what monmux prints itself.
///
/// Go: `TestCatalogJSONCarriesTheInputLabelMonmuxPrints`
#[test]
fn catalog_json_carries_the_input_label_monmux_prints() {
    for args in [
        &["catalog", "list", "--json"][..],
        &["catalog", "show", "lg/38WR85QC-W", "--json"][..],
    ] {
        let ran = World::lg().run(args);
        assert_eq!(ran.exit, Exit::Success, "{args:?}");
        let document = ran.json();
        let entries: Vec<&Value> = match document["models"].as_array() {
            Some(models) => models.iter().collect(),
            None => vec![&document],
        };
        let mut counted = 0;
        for input in entries
            .iter()
            .filter_map(|entry| entry["inputs"].as_array())
            .flatten()
        {
            let name: monmux_input::Name = input["name"]
                .as_str()
                .and_then(|name| name.parse().ok())
                .unwrap_or_else(|| panic!("{args:?} printed the input {input}"));
            assert_eq!(input["label"], name.label(), "{args:?}");
            counted += 1;
        }
        assert!(counted > 0, "{args:?} recorded no inputs at all");
    }
}

/// Go: `TestCatalogShowPrintsAWriteEnabledEntry`
#[test]
fn catalog_show_prints_a_write_enabled_entry() {
    let world = World::lg();
    let ran = world.run(&["catalog", "show", "lg/38WR85QC-W"]);
    assert_eq!((ran.exit, ran.stderr.as_str()), (Exit::Success, ""));
    for wanted in [
        "LG 38WR85QC-W\n",
        "  Write-enabled: yes\n",
        "  Identities:    GSM/0x77D3, GSM/0x77D4\n",
        "    dp     lg-alt-input  0xD0  verified  Direct test on the unit",
        "    usb-c  lg-alt-input  0xD1  verified  Direct test on the unit",
        "  Notes:\n",
        "  Sources:\n",
    ] {
        assert!(ran.stdout.contains(wanted), "{wanted:?}:\n{}", ran.stdout);
    }
    assert!(!ran.stdout.contains("--unsafe-model"), "{}", ran.stdout);
    assert!(world.fake.calls().is_empty() && !world.wrote());
}

/// Go: `TestCatalogShowPointsARecordedOnlyEntryAtTheOverride`
#[test]
fn catalog_show_points_a_recorded_only_entry_at_the_override() {
    let ran = World::lg().run(&["catalog", "show", "AOC Q27P1B"]);
    assert_eq!(ran.exit, Exit::Success);
    for wanted in [
        "AOC Q27P1B\n",
        "  Write-enabled: no\n",
        "  Identities:    none (can never match a display)\n",
        "    vga   vcp-input-source  0x01  reported  Reported working",
        "--unsafe-model AOC/Q27P1B",
        "docs/adding-a-monitor.md",
    ] {
        assert!(ran.stdout.contains(wanted), "{wanted:?}:\n{}", ran.stdout);
    }
}

/// An unknown name is a mistake in the request, not a refused write: exit 64, and nothing about
/// monitors.
///
/// Go: `TestCatalogShowOfAnUnknownNameIsAnError`
#[test]
fn catalog_show_of_an_unknown_name_is_an_argument_error() {
    let ran = World::lg().run(&["catalog", "show", "Acme/Nothing"]);
    assert_eq!((ran.exit, ran.stdout.as_str()), (Exit::Usage, ""));
    assert!(ran.stderr.contains("monmux catalog list"), "{}", ran.stderr);
    assert!(ran.stderr.contains("VENDOR/MODEL"), "{}", ran.stderr);
    assert!(!ran.stderr.contains(FOOTER), "{}", ran.stderr);
}

/// The model name alone is the obvious thing to type and is not a name, so the error says which
/// name to type instead.
///
/// Go: `TestCatalogShowOfAModelNameSuggestsTheFullName`
#[test]
fn catalog_show_of_a_model_name_suggests_the_full_name() {
    let ran = World::lg().run(&["catalog", "show", "38WR85QC-W"]);
    assert_eq!(ran.exit, Exit::Usage);
    for wanted in [
        r#"no catalog entry is named "38WR85QC-W""#,
        r#"did you mean "LG/38WR85QC-W"?"#,
    ] {
        assert!(ran.stderr.contains(wanted), "{wanted:?}: {}", ran.stderr);
    }
}

/// A name that resembles nothing gets the rule and an example instead of a guess.
///
/// Go: `TestCatalogShowOfANameLikeNothingExplainsTheForm`
#[test]
fn catalog_show_of_a_name_like_nothing_explains_the_form() {
    let ran = World::lg().run(&["catalog", "show", "nothing-like-a-model"]);
    assert_eq!(ran.exit, Exit::Usage);
    assert!(!ran.stderr.contains("did you mean"), "{}", ran.stderr);
    for wanted in ["VENDOR/MODEL", "LG/38WR85QC-W", "monmux catalog list"] {
        assert!(ran.stderr.contains(wanted), "{wanted:?}: {}", ran.stderr);
    }
}

/// Go: `TestCatalogShowListsTheCaveats`
#[test]
fn catalog_show_lists_the_caveats() {
    let ran = World::lg().run(&["catalog", "show", "Samsung/G95NC"]);
    assert_eq!(ran.exit, Exit::Success);
    let wanted = format!(
        "  Caveats:\n    - hdmi1: {}\n    - hdmi2: {}\n    - hdmi3: {}\n  Notes:\n",
        caveat_of("hdmi1"),
        caveat_of("hdmi2"),
        caveat_of("hdmi3")
    );
    assert!(ran.stdout.contains(&wanted), "{}", ran.stdout);
    let document = World::lg()
        .run(&["catalog", "show", "Samsung/G95NC", "--json"])
        .json();
    let model = catalog::find("Samsung/G95NC").expect("the G95NC is in the catalog");
    for input in document["inputs"].as_array().into_iter().flatten() {
        let name = input["name"].as_str().unwrap_or_default();
        let caveat = model.input_caveat(name.parse().expect("an input name"));
        assert_eq!(
            input.get("caveat").and_then(Value::as_str),
            caveat,
            "{name}"
        );
    }
    let shown = World::lg().run(&["catalog", "show", "LG/38WR85QC-W"]);
    assert!(!shown.stdout.contains("Caveats"), "{}", shown.stdout);
}

/// Go: `TestCatalogShowListsEveryG95NCIdentity`
#[test]
fn catalog_show_lists_every_g95nc_identity() {
    let identities = [
        "SAM/0x7476",
        "SAM/0x73D0",
        "SAM/0x747A",
        "SAM/0x747D",
        "SAM/0x73D3",
        "SAM/0x741E",
    ];
    let ran = World::lg().run(&["catalog", "show", "Samsung/G95NC"]);
    for wanted in [
        "  Write-enabled: yes\n".to_owned(),
        format!("  Identities:    {}\n", identities.join(", ")),
    ] {
        assert!(ran.stdout.contains(&wanted), "{wanted:?}:\n{}", ran.stdout);
    }
    assert!(
        !ran.stdout.contains("Refused identities") && !ran.stdout.contains("Not write-enabled"),
        "{}",
        ran.stdout
    );
    let ran = World::lg().run(&["catalog", "show", "Samsung/G95NC", "--json"]);
    let document = ran.json();
    assert_eq!(document["identities"], json!(identities));
    assert_eq!(document["refusedIdentities"], json!([]));
    assert!(
        ran.stdout.contains(r#""refusedIdentities": []"#),
        "{}",
        ran.stdout
    );
}
