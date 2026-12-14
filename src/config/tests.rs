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

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use config_layer::yaml::{self, Booleans};

use super::{Config, ConfigError, FILE_NAME, from_map, load_from, path};

fn parse(text: &str) -> Result<Config, Vec<String>> {
    from_map(&yaml::parse(text, Booleans::AnyCase).unwrap_or_else(|error| panic!("{error}")))
}

/// Go: `TestParseReadsEveryKey`
#[test]
fn every_key_is_read() {
    let parsed = parse(
        "serial: TESTSERIAL01\nddcutil_path: /usr/local/bin/ddcutil\nm1ddc_path: /opt/homebrew/bin/m1ddc\n",
    );
    assert_eq!(
        parsed,
        Ok(Config {
            serial: Some("TESTSERIAL01".to_owned()),
            ddcutil_path: Some("/usr/local/bin/ddcutil".into()),
            m1ddc_path: Some("/opt/homebrew/bin/m1ddc".into()),
        })
    );
}

/// A key silently ignored would leave the user believing a pin is in effect when it is not.
///
/// Go: `TestParseRefusesAnUnknownKey`
#[test]
fn an_unknown_key_is_refused_by_name_and_place() {
    assert_eq!(
        parse("serial: TESTSERIAL01\nserail: TESTSERIAL01\n"),
        Err(vec![
            "serail (line 2, column 9): unknown key; the keys are serial, ddcutil_path and \
             m1ddc_path"
                .to_owned()
        ])
    );
}

/// Go: `TestParseAcceptsAnEmptyDocument`
#[test]
fn an_empty_document_is_no_configuration() {
    for document in [
        "",
        "\n",
        "# nothing but a comment\n",
        "serial:\n",
        "serial: \"\"\n",
    ] {
        assert_eq!(parse(document), Ok(Config::default()), "{document:?}");
    }
}

/// A number is not a serial: unquoted, `0123` would lose its leading zero.
#[test]
fn a_value_that_is_not_text_is_refused() {
    let problems = parse("serial: 0123\nddcutil_path: [a, b]\nm1ddc_path: true\n")
        .err()
        .unwrap_or_default();
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].contains("quote it"), "{problems:?}");
    assert!(
        problems[1].starts_with("ddcutil_path (line 2"),
        "{problems:?}"
    );
    assert!(
        problems[2].starts_with("m1ddc_path (line 3"),
        "{problems:?}"
    );
    assert_eq!(
        parse("serial: \"0123\"\n").map(|config| config.serial),
        Ok(Some("0123".to_owned()))
    );
}

/// A duplicate key is refused by the YAML reader itself, so a second, contradicting pin cannot
/// silently win.
#[test]
fn a_duplicate_key_is_refused() {
    assert!(yaml::parse("serial: A\nserial: B\n", Booleans::AnyCase).is_err());
}

/// monmux works without a configuration file.
///
/// Go: `TestLoadFromTreatsAMissingFileAsNoConfiguration`
#[test]
fn a_missing_file_is_no_configuration() {
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(
        load_from(&directory.path().join(FILE_NAME)).ok(),
        Some(Config::default())
    );
}

/// Go: `TestLoadFromNamesTheFileItCouldNotUse`
#[test]
fn an_unusable_file_is_named() {
    let directory = tempfile::tempdir().unwrap();
    for (text, invalid) in [("serial: [not, a, string]\n", true), ("serial: [\n", false)] {
        let file = directory.path().join(FILE_NAME);
        std::fs::write(&file, text).unwrap();
        let error = load_from(&file).unwrap_err();
        assert_eq!(
            matches!(error, ConfigError::Invalid { .. }),
            invalid,
            "{error}"
        );
        assert!(
            error.to_string().contains(&file.display().to_string()),
            "{error}"
        );
    }
}

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    let pairs: Vec<(String, OsString)> = pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), OsString::from(value)))
        .collect();
    move |name| {
        pairs
            .iter()
            .find(|(candidate, _)| candidate == name)
            .map(|(_, value)| value.clone())
    }
}

/// The location is the same on Linux and macOS, `$HOME/.config` included, where macOS conventions
/// would say `~/Library/Application Support`.
///
/// Go: `TestPathFollowsTheConfigurationHome`
#[test]
fn the_path_follows_the_configuration_home() {
    let want = |home: &str| Some(Path::new(home).join("monmux/config.yaml"));
    let found = |pairs: &[(&str, &str)]| path(env(pairs)).ok();
    assert_eq!(
        found(&[("XDG_CONFIG_HOME", "/xdg"), ("HOME", "/home/user")]),
        want("/xdg")
    );
    assert_eq!(
        found(&[("HOME", "/Users/user")]),
        want("/Users/user/.config")
    );
    assert_eq!(
        found(&[("XDG_CONFIG_HOME", ""), ("HOME", "/home/user")]),
        want("/home/user/.config")
    );
    assert_eq!(
        found(&[("XDG_CONFIG_HOME", "relative"), ("HOME", "/home/user")]),
        want("/home/user/.config")
    );
    assert!(matches!(path(env(&[])), Err(ConfigError::NoHome)));
    assert!(matches!(
        path(env(&[("HOME", "")])),
        Err(ConfigError::NoHome)
    ));
}

/// Go: `TestLoadReadsTheFileFromTheConfigurationHome`
#[test]
fn the_file_is_read_from_the_configuration_home() {
    let home = tempfile::tempdir().unwrap();
    let home_text = home.path().to_string_lossy().into_owned();
    let file: PathBuf = path(env(&[("XDG_CONFIG_HOME", &home_text)])).unwrap();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "serial: TESTSERIAL01\n").unwrap();
    assert_eq!(
        load_from(&file).unwrap().serial.as_deref(),
        Some("TESTSERIAL01")
    );
}
