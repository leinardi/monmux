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

use config_layer::yaml;

use super::{Config, ConfigError, FILE_NAME, from_map, load, load_from, path};

fn parse(text: &str) -> Result<Config, Vec<String>> {
    from_map(&yaml::parse(text).unwrap_or_else(|error| panic!("{error}")))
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

/// A leading zero before an 8 or a 9 is no octal number, and a boolean in another case is no
/// boolean: both are text, kept as written.
#[test]
fn an_unquoted_value_that_is_no_number_or_boolean_is_text() {
    for value in ["0899", "tRuE"] {
        assert_eq!(
            parse(&format!("serial: {value}\n")).map(|config| config.serial),
            Ok(Some(value.to_owned()))
        );
    }
}

/// A duplicate key is refused by the YAML reader itself, so a second, contradicting pin cannot
/// silently win.
#[test]
fn a_duplicate_key_is_refused() {
    assert!(yaml::parse("serial: A\nserial: B\n").is_err());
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

/// Writes a configuration with a serial pin at `file`, creating its directories.
fn pinned(file: &Path) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, "serial: TESTSERIAL01\n").unwrap();
}

/// 0.x read `$XDG_CONFIG_HOME/monmux/config.yaml` with a relative value as given, from the working
/// directory. 1.0 ignores that value; a pin left there must stop the run, not be silently dropped.
#[test]
fn a_file_left_under_a_relative_xdg_config_home_is_refused() {
    let working = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let home_text = home.path().to_string_lossy().into_owned();
    pinned(&working.path().join("xdg/monmux/config.yaml"));
    let error = load(
        env(&[("XDG_CONFIG_HOME", "xdg"), ("HOME", &home_text)]),
        working.path(),
    )
    .unwrap_err();
    let ConfigError::RelativeHome {
        variable, moved_to, ..
    } = &error
    else {
        panic!("{error}");
    };
    assert_eq!(*variable, "XDG_CONFIG_HOME");
    assert_eq!(
        moved_to.as_deref(),
        Some(home.path().join(".config/monmux/config.yaml").as_path())
    );
    let message = error.to_string();
    for part in [
        "XDG_CONFIG_HOME is the relative path xdg",
        "monmux 1.0 ignores",
        &working
            .path()
            .join("xdg/monmux/config.yaml")
            .display()
            .to_string(),
        &format!(
            "Set XDG_CONFIG_HOME to {}, the absolute form of its value",
            working.path().join("xdg").display()
        ),
        "leave the file where it is",
    ] {
        assert!(message.contains(part), "{part:?} not in {message}");
    }
    // Moving the file would leave 0.x, started with the variable unchanged, reading nothing.
    assert!(!message.contains("move"), "{message}");
}

/// The advice works: the variable set to the absolute form the message prints reads the very file
/// 0.x read, pin included. An unrelated absolute path would read another, absent file.
#[test]
fn the_absolute_form_the_message_prints_reads_the_pin() {
    let working = tempfile::tempdir().unwrap();
    pinned(&working.path().join("cfg/monmux/config.yaml"));
    for (variable, value) in [("XDG_CONFIG_HOME", "./a/../cfg"), ("HOME", "x/..")] {
        if variable == "HOME" {
            pinned(&working.path().join(".config/monmux/config.yaml"));
        }
        let error = load(env(&[(variable, value)]), working.path()).unwrap_err();
        let ConfigError::RelativeHome { absolute, .. } = &error else {
            panic!("{error}");
        };
        assert!(
            error.to_string().contains(&absolute.display().to_string()),
            "{error}"
        );
        let absolute_text = absolute.to_string_lossy().into_owned();
        let loaded = load(env(&[(variable, &absolute_text)]), working.path());
        assert_eq!(
            loaded.unwrap().serial.as_deref(),
            Some("TESTSERIAL01"),
            "{variable}={absolute_text}"
        );
    }
}

/// With nothing at the 0.x location and nothing at the `HOME` fallback, a relative
/// `XDG_CONFIG_HOME` is ignored as the XDG specification says: 1.0, like 0.x, reads no
/// configuration. With `HOME` unset or relative, 1.0 has no absolute home: it reads no
/// configuration either, as 0.x did, rather than stopping, and adopts nothing, not even a file under
/// the relative `HOME`, which 0.x never read.
#[test]
fn a_relative_xdg_config_home_with_no_file_anywhere_is_ignored() {
    let working = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let home_text = home.path().to_string_lossy().into_owned();
    let loaded = load(
        env(&[("XDG_CONFIG_HOME", "xdg"), ("HOME", &home_text)]),
        working.path(),
    );
    assert_eq!(loaded.ok(), Some(Config::default()));
    assert_eq!(
        load(env(&[("XDG_CONFIG_HOME", "xdg")]), working.path()).ok(),
        Some(Config::default())
    );
    pinned(&working.path().join("home/.config/monmux/config.yaml"));
    assert_eq!(
        load(
            env(&[("XDG_CONFIG_HOME", "xdg"), ("HOME", "home")]),
            working.path()
        )
        .ok(),
        Some(Config::default())
    );
}

/// With neither variable set at all, there is no configuration home, and the message says what
/// would fix it: an absolute value, not merely a set one.
#[test]
fn no_home_asks_for_an_absolute_path() {
    let working = tempfile::tempdir().unwrap();
    let error = load(
        env(&[("XDG_CONFIG_HOME", ""), ("HOME", "")]),
        working.path(),
    )
    .unwrap_err();
    assert!(matches!(error, ConfigError::NoHome), "{error}");
    assert!(
        error
            .to_string()
            .ends_with("neither XDG_CONFIG_HOME nor HOME is set to an absolute path"),
        "{error}"
    );
}

/// 0.x read no configuration through a relative `XDG_CONFIG_HOME` with nothing under it; 1.0
/// would fall back to `$HOME/.config` and adopt a file 0.x never applied, whose tool paths choose
/// which executable runs. That takes an explicit choice, and the two the message prints both read
/// the file.
#[test]
fn a_home_fallback_0x_never_read_is_refused() {
    let working = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let home_text = home.path().to_string_lossy().into_owned();
    let fallback = home.path().join(".config/monmux/config.yaml");
    pinned(&fallback);
    let error = load(
        env(&[("XDG_CONFIG_HOME", "./xdg/"), ("HOME", &home_text)]),
        working.path(),
    )
    .unwrap_err();
    let ConfigError::UnappliedFallback {
        file,
        fallback: found,
        fallback_home,
        absolute,
        ..
    } = &error
    else {
        panic!("{error}");
    };
    assert_eq!(file, &working.path().join("xdg/monmux/config.yaml"));
    assert_eq!(found, &fallback);
    assert_eq!(fallback_home, &home.path().join(".config"));
    assert_eq!(absolute, &working.path().join("xdg"));
    let message = error.to_string();
    for part in [
        "XDG_CONFIG_HOME is the relative path ./xdg/, which monmux 1.0 ignores".to_owned(),
        format!("because {} does not exist", file.display()),
        format!("but 1.0 would read {} instead", fallback.display()),
        format!(
            "set XDG_CONFIG_HOME to {} or unset it",
            home.path().join(".config").display()
        ),
        format!(
            "To keep reading no configuration, as 0.x did, set XDG_CONFIG_HOME to {}, the \
             absolute form of its value",
            working.path().join("xdg").display()
        ),
    ] {
        assert!(message.contains(&part), "{part:?} not in {message}");
    }
    // Moving the fallback away would take it from 0.x started without the relative value.
    assert!(!message.contains("move"), "{message}");
    // The advice keeps 0.x's behaviour: the absolute form reads no configuration, as 0.x did.
    let absolute_text = absolute.to_string_lossy().into_owned();
    assert_eq!(
        load(
            env(&[("XDG_CONFIG_HOME", &absolute_text), ("HOME", &home_text)]),
            working.path()
        )
        .ok(),
        Some(Config::default())
    );
    let home_config = fallback_home.to_string_lossy().into_owned();
    for pairs in [
        vec![
            ("XDG_CONFIG_HOME", home_config.as_str()),
            ("HOME", home_text.as_str()),
        ],
        vec![("HOME", home_text.as_str())],
    ] {
        let loaded = load(env(&pairs), working.path());
        assert_eq!(
            loaded.unwrap().serial.as_deref(),
            Some("TESTSERIAL01"),
            "{pairs:?}"
        );
    }
}

/// 0.x fell back to `$HOME/.config` with a relative `HOME` as given too.
#[test]
fn a_file_left_under_a_relative_home_is_refused() {
    let working = tempfile::tempdir().unwrap();
    pinned(&working.path().join("home/.config/monmux/config.yaml"));
    let error = load(env(&[("HOME", "home")]), working.path()).unwrap_err();
    let message = error.to_string();
    assert!(
        matches!(
            &error,
            ConfigError::RelativeHome {
                variable: "HOME",
                moved_to: None,
                ..
            }
        ),
        "{message}"
    );
    for part in [
        "HOME is the relative path home",
        &format!(
            "Set HOME to {}, the absolute form",
            working.path().join("home").display()
        ),
        "leave the file where it is",
    ] {
        assert!(message.contains(part), "{part:?} not in {message}");
    }
    assert!(!message.contains("move"), "{message}");
}

/// With nothing at the 0.x location, a relative `HOME` is ignored: no configuration, as 0.x read
/// none there, rather than a missing home. An absolute `XDG_CONFIG_HOME` wins over a relative `HOME` in 0.x as in 1.0, so a
/// file under the relative `HOME` was never read and is not looked at.
#[test]
fn a_relative_home_with_no_file_there_is_ignored() {
    let working = tempfile::tempdir().unwrap();
    assert_eq!(
        load(env(&[("HOME", "home")]), working.path()).ok(),
        Some(Config::default())
    );
    let xdg = tempfile::tempdir().unwrap();
    let xdg_text = xdg.path().to_string_lossy().into_owned();
    pinned(&working.path().join("home/.config/monmux/config.yaml"));
    assert_eq!(
        load(
            env(&[("XDG_CONFIG_HOME", &xdg_text), ("HOME", "home")]),
            working.path()
        )
        .ok(),
        Some(Config::default())
    );
}

/// A relative value that reaches the very file 1.0 reads is no file left behind.
#[test]
fn a_relative_xdg_config_home_naming_the_same_file_is_read() {
    let home = tempfile::tempdir().unwrap();
    let home_text = home.path().to_string_lossy().into_owned();
    pinned(&home.path().join(".config/monmux/config.yaml"));
    let loaded = load(
        env(&[("XDG_CONFIG_HOME", ".config"), ("HOME", &home_text)]),
        home.path(),
    );
    assert_eq!(loaded.unwrap().serial.as_deref(), Some("TESTSERIAL01"));
}

/// The 0.x path is cleaned before it is looked for, as Go's `filepath.Join` cleaned it: through
/// `missing/../cfg` 0.x read `cfg/monmux/config.yaml` even with no `missing` directory, which
/// the filesystem would refuse to walk through.
#[test]
fn a_file_left_under_a_relative_value_with_dot_dot_is_refused() {
    let working = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let home_text = home.path().to_string_lossy().into_owned();
    pinned(&working.path().join("cfg/monmux/config.yaml"));
    pinned(&working.path().join("home/.config/monmux/config.yaml"));
    let up = format!(
        "../{}/cfg",
        working.path().file_name().unwrap().to_string_lossy()
    );
    for (pairs, file, absolute) in [
        (
            vec![
                ("XDG_CONFIG_HOME", up.as_str()),
                ("HOME", home_text.as_str()),
            ],
            "cfg/monmux/config.yaml",
            "cfg",
        ),
        (
            vec![
                ("XDG_CONFIG_HOME", "missing/../cfg"),
                ("HOME", home_text.as_str()),
            ],
            "cfg/monmux/config.yaml",
            "cfg",
        ),
        (
            vec![("HOME", "missing/./../home/")],
            "home/.config/monmux/config.yaml",
            "home",
        ),
    ] {
        let error = load(env(&pairs), working.path()).unwrap_err();
        let ConfigError::RelativeHome {
            file: found,
            absolute: printed,
            ..
        } = &error
        else {
            panic!("{pairs:?}: {error}");
        };
        assert_eq!(found, &working.path().join(file), "{pairs:?}");
        assert_eq!(printed, &working.path().join(absolute), "{pairs:?}");
    }
}

/// An absolute home is cleaned lexically too, so 1.0 reads the file 0.x read.
#[test]
fn an_absolute_home_is_cleaned_lexically() {
    let want = |file: &str| Some(PathBuf::from(file));
    assert_eq!(
        path(env(&[("XDG_CONFIG_HOME", "/xdg/a/../b/./")])).ok(),
        want("/xdg/b/monmux/config.yaml")
    );
    assert_eq!(
        path(env(&[("HOME", "//home/user/../other")])).ok(),
        want("/home/other/.config/monmux/config.yaml")
    );
}

/// Lexically, not through the filesystem: `<x>/link/../y` is `<x>/y`, where the filesystem would
/// follow `link` and look under its target's parent instead.
#[cfg(unix)]
#[test]
fn a_symbolic_link_before_dot_dot_is_not_followed() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("x")).unwrap();
    std::fs::create_dir_all(root.path().join("elsewhere/deep")).unwrap();
    std::os::unix::fs::symlink(
        root.path().join("elsewhere/deep"),
        root.path().join("x/link"),
    )
    .unwrap();
    pinned(&root.path().join("x/y/monmux/config.yaml"));
    let xdg = root.path().join("x/link/../y");
    let xdg_text = xdg.to_string_lossy().into_owned();
    let working = tempfile::tempdir().unwrap();
    let loaded = load(env(&[("XDG_CONFIG_HOME", &xdg_text)]), working.path());
    assert_eq!(loaded.unwrap().serial.as_deref(), Some("TESTSERIAL01"));
}
