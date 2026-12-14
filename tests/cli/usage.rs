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

//! Exit 64: a command line clap rejects, and arguments that name nothing. Nothing is opened, read
//! or written, and nothing the user typed as a value is echoed.

use monmux::cli::Exit;

use crate::world::{Closed, World};

/// The tokens these tests type that must never be echoed back.
const SECRETS: [&str; 3] = ["TESTSERIAL01", "extra", "stray"];

/// Asserts that nothing typed as a value was echoed, on either stream.
fn echoes_nothing(args: &[&str], stdout: &str, stderr: &str) {
    for secret in SECRETS {
        assert!(
            !stdout.contains(secret) && !stderr.contains(secret),
            "{args:?} echoed {secret}:\n{stdout}\n{stderr}"
        );
    }
}

/// An argument that is not a well-formed connector name is a mistake in the request, and nothing
/// is started for it.
///
/// Go: `TestAnUnknownInputStartsNothing`
#[test]
fn an_unknown_input_starts_nothing() {
    for name in ["hdmi01", "scart"] {
        let world = World::lg();
        let ran = world.run(&["switch", name]);
        assert_eq!(ran.exit, Exit::Usage, "{name}");
        assert!(ran.stderr.contains("monmux info"), "{name}: {}", ran.stderr);
        assert!(
            world.fake.calls().is_empty(),
            "{name}: {:?}",
            world.fake.calls()
        );
    }
}

/// An argument the switch itself rejects gets the document, as an invalid request: nothing was
/// identified and nothing bypassed.
///
/// Go: `TestSwitchJSONHandlerArgumentErrorsAreFailedDocuments`
#[test]
fn switch_json_argument_errors_are_invalid_requests() {
    for args in [
        &["switch", "scart", "--json"][..],
        &[
            "switch",
            "usb-c",
            "--json",
            "--unsafe-model",
            "nothing-like-a-model",
        ][..],
    ] {
        let world = World::lg();
        let ran = world.run(args);
        let document = ran.json();
        assert_eq!(ran.exit, Exit::Usage, "{args:?}");
        assert_eq!(document["outcome"], "invalid-request", "{args:?}");
        assert_eq!(document["writeStatus"], "none", "{args:?}");
        assert_eq!(document["error"]["kind"], "argument", "{args:?}");
        assert_eq!(document["assumed"], false, "{args:?}");
        assert_eq!(ran.stderr, "", "{args:?}");
        assert!(world.fake.calls().is_empty() && !world.wrote(), "{args:?}");
    }
}

/// A command line clap rejects is an invalid request too: with `--json` the document, on stdout
/// and alone, and exit 64.
///
/// Go: `TestSwitchJSONDoesNotCoverCobraErrors`
#[test]
fn switch_json_covers_command_line_errors() {
    for args in [
        &["switch", "--json"][..],
        &["switch", "usb-c", "hdmi", "--json"][..],
        &["switch", "usb-c", "--json", "--nonesuch"][..],
    ] {
        let world = World::lg();
        let ran = world.run(args);
        assert_eq!(
            (ran.exit, ran.stderr.as_str()),
            (Exit::Usage, ""),
            "{args:?}"
        );
        let document = ran.json();
        assert_eq!(document["outcome"], "invalid-request", "{args:?}");
        assert_eq!(document["error"]["kind"], "usage", "{args:?}");
        assert!(world.fake.calls().is_empty(), "{args:?}");
    }
}

/// Without `--json` an invalid request is one line of prose, and where the help is.
#[test]
fn a_usage_error_is_prose_without_json() {
    let ran = World::lg().run(&["switch", "usb-c", "--nonesuch"]);
    assert_eq!(
        (ran.exit, ran.stdout.as_str(), ran.stderr.as_str()),
        (
            Exit::Usage,
            "",
            "Error: unexpected argument --nonesuch\nRun \"monmux switch --help\" for usage.\n"
        )
    );
    let ran = World::lg().run(&["nonesuch"]);
    assert_eq!(ran.exit, Exit::Usage);
    assert!(ran.stderr.contains("monmux --help"), "{}", ran.stderr);
    assert!(!ran.stderr.contains("nonesuch"), "{}", ran.stderr);
}

/// `--json` counts only on its own, before `--` and outside a flag's value: anywhere else the
/// error is prose.
#[test]
fn json_counts_only_as_a_standalone_flag() {
    for args in [
        &["switch", "usb-c", "--serial", "--json"][..],
        &["switch", "usb-c", "--unsafe-model", "--json"][..],
        &["switch", "--", "usb-c", "--json"][..],
        &["switch", "usb-c", "hdmi", "--json=yes"][..],
        &["doctor", "--json"][..],
        &["catalog", "--json"][..],
    ] {
        let ran = World::lg().run(args);
        assert_eq!(
            (ran.exit, ran.stdout.as_str()),
            (Exit::Usage, ""),
            "{args:?}"
        );
        assert!(
            ran.stderr.starts_with("Error: "),
            "{args:?}: {}",
            ran.stderr
        );
    }
}

/// Malformed arguments carrying a serial never show it, whatever the error, and whatever stands
/// after `--`: `--show-serial` there is data, not the flag.
#[test]
fn a_rejected_command_line_echoes_no_value() {
    for args in [
        &[
            "switch",
            "usb-c",
            "--serial",
            "TESTSERIAL01",
            "--json",
            "--nonesuch",
        ][..],
        &[
            "switch",
            "--serial",
            "TESTSERIAL01",
            "--json",
            "--",
            "--show-serial",
            "extra",
        ][..],
        &[
            "switch",
            "usb-c",
            "--serial",
            "TESTSERIAL01",
            "--serial",
            "TESTSERIAL01",
        ][..],
        &[
            "switch",
            "usb-c",
            "--serial=TESTSERIAL01",
            "stray",
            "--show-serial",
        ][..],
        &["switch", "usb-c", "TESTSERIAL01", "--show-serial"][..],
        &["switch", "usb-c", "--json", "--", "TESTSERIAL01"][..],
        &["TESTSERIAL01", "--json"][..],
        &["catalog", "list", "stray", "extra", "--json"][..],
    ] {
        let world = World::lg();
        let ran = world.run(args);
        assert_eq!(ran.exit, Exit::Usage, "{args:?}");
        echoes_nothing(args, &ran.stdout, &ran.stderr);
        assert!(world.fake.calls().is_empty(), "{args:?}");
    }
}

/// An unknown flag is named only when it was typed as a flag before `--`; a value that looks like
/// one is not.
#[test]
fn an_unknown_flag_is_named_only_where_it_is_a_flag() {
    let ran = World::lg().run(&["switch", "usb-c", "--json", "--nonesuch=TESTSERIAL01"]);
    assert_eq!(
        ran.json()["error"]["message"],
        "unexpected argument --nonesuch"
    );
    echoes_nothing(&[], &ran.stdout, &ran.stderr);
    let ran = World::lg().run(&["switch", "usb-c", "--json", "--", "--show-serial"]);
    assert_eq!(ran.json()["error"]["message"], "unexpected argument");
}

/// Help asked for goes to stdout and exits 0; help shown because a command is missing goes to
/// stderr and exits 64.
#[test]
fn help_is_not_an_error_unless_a_command_is_missing() {
    let ran = World::lg().run(&["switch", "--help"]);
    assert_eq!((ran.exit, ran.stderr.as_str()), (Exit::Success, ""));
    assert!(ran.stdout.contains("--unsafe-model"), "{}", ran.stdout);
    assert!(ran.stdout.contains("--show-serial"), "{}", ran.stdout);
    let ran = World::lg().run(&[]);
    assert_eq!((ran.exit, ran.stdout.as_str()), (Exit::Usage, ""));
    assert!(ran.stderr.contains("Usage: monmux"), "{}", ran.stderr);
}

/// Help that could not be written is an output failure (exit 1), not the usage exit 64 a written
/// one gets, whichever stream failed: the missing-command help goes to stderr, asked-for help to
/// stdout.
#[test]
fn help_that_cannot_be_written_is_a_failure() {
    let world = World::lg();
    let mut stdout = Vec::new();
    assert_eq!(world.run_into(&[], &mut stdout, &mut Closed), Exit::Failed);
    assert!(stdout.is_empty());
    let mut stderr = Vec::new();
    assert_eq!(
        world.run_into(&["switch", "--help"], &mut Closed, &mut stderr),
        Exit::Failed
    );
    let stderr = String::from_utf8(stderr).expect("UTF-8");
    assert!(stderr.contains("writing the help"), "{stderr}");
}

/// The other commands with `--json` report an invalid request as the bare error document.
#[test]
fn other_commands_report_the_error_document() {
    for (args, kind) in [
        (&["catalog", "list", "--json", "--nonesuch"][..], "usage"),
        (
            &["catalog", "show", "Acme/Nothing", "--json"][..],
            "argument",
        ),
        (&["info", "--json", "extra"][..], "usage"),
        (&["version", "--json", "--nonesuch"][..], "usage"),
    ] {
        let ran = World::lg().run(args);
        assert_eq!(
            (ran.exit, ran.stderr.as_str()),
            (Exit::Usage, ""),
            "{args:?}"
        );
        let document = ran.json();
        assert_eq!(document["schemaVersion"], 1, "{args:?}");
        assert_eq!(document["error"]["kind"], kind, "{args:?}");
        assert!(document.get("outcome").is_none(), "{args:?}");
    }
}
