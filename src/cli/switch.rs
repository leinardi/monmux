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

//! `monmux switch`, the only command that writes.
//!
//! With `--json` exactly one document is printed on stdout for every outcome and the exit code is
//! unchanged: the code is the authority for "the write status is unknown", and the document for
//! telling a dry run from a send, which the code cannot. Nothing is printed twice: a failure
//! reported as a document is not also written as prose. stderr carries only the `--unsafe-model`
//! warning then, which belongs to that flag and stays prose.

use std::io::Write;

use monmux_input::{Name, ParseError};

use super::args::{SwitchArgs, kind_names};
use super::catalog::unknown_model;
use super::render::{json, text};
use super::usage::{self, Target};
use super::{Exit, Open, OpenError, error_line};
use crate::app::{self, Options, Outcome, SwitchError};
use crate::catalog;
use crate::policy::Request;
use crate::refusal::Refusal;

/// What became of a switch request, before it is rendered: the text and JSON renderings are made
/// from this one value, so they cannot disagree about what happened.
enum Switched<'catalog> {
    /// Sent, or dry-run.
    Done(Outcome<'catalog>),
    /// Refused; nothing was written.
    Refused {
        backend: Option<String>,
        refusal: Refusal,
        assumed: bool,
    },
    /// The request could not be made, or the tool ran and failed.
    Failed {
        backend: Option<String>,
        kind: json::ErrorKind,
        message: String,
        assumed: bool,
    },
}

/// `monmux switch`.
pub(super) fn switch(
    open: &Open<'_>,
    request: &SwitchArgs,
    show_serial: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Exit {
    // The arguments are checked before anything is opened: an input that is not a connector name
    // and an override naming no entry are mistakes in the request, and nothing is started for them.
    let validated = request
        .input
        .parse::<Name>()
        .map_err(|error| invalid_input(&error))
        .and_then(|input| {
            request
                .unsafe_model
                .as_deref()
                .map(|name| catalog::find(name).ok_or_else(|| unknown_model(name)))
                .transpose()
                .map(|model| (input, model))
        });
    let (input, assume_model) = match validated {
        Ok(validated) => validated,
        Err(message) => {
            return usage::invalid_request(
                stdout,
                stderr,
                json::ErrorKind::Argument,
                message,
                request.json.then_some(Target::Switch),
                None,
            );
        }
    };
    let result = perform(open, request, input, assume_model, stderr);
    if request.json {
        report_json(&result, show_serial, stdout, stderr)
    } else {
        report_text(&result, show_serial, stdout, stderr)
    }
}

/// The message for an input that is not a connector name. The text itself is not echoed: it may
/// have come from after `--`, where anything can stand.
fn invalid_input(error: &ParseError) -> String {
    let problem = match error {
        ParseError::UnknownKind(_) => "its connector kind is not one monmux knows",
        ParseError::MalformedNumber(_) => "its port number is malformed",
    };
    format!(
        "the input is not an input name: {problem} (a connector kind - {} - optionally \
         followed by a port number, e.g. hdmi2; run \"monmux info\" to see the inputs of the \
         attached monitor)",
        kind_names()
    )
}

/// Opens the backend and switches, printing nothing but the `--unsafe-model` warning.
fn perform<'catalog>(
    open: &Open<'_>,
    request: &SwitchArgs,
    input: Name,
    assume_model: Option<&'catalog catalog::Model>,
    stderr: &mut dyn Write,
) -> Switched<'catalog> {
    let (config, backend) = match open.open() {
        Ok(opened) => opened,
        Err(OpenError::Config(error)) => {
            return Switched::Failed {
                backend: None,
                kind: json::ErrorKind::Config,
                message: error.to_string(),
                assumed: false,
            };
        }
        Err(OpenError::Refused(refusal)) => {
            return Switched::Refused {
                backend: None,
                refusal,
                assumed: false,
            };
        }
    };
    let name = Some(backend.name().to_owned());
    // The flag wins over the file: the file is a standing preference, the flag is what the user
    // is asking for right now. The file has no key for the override, so only this invocation's
    // flag can arm it.
    let pinned = request.serial.clone().or(config.serial);
    let plan = Request {
        input,
        serial: pinned,
        assume_model,
    };
    // Whether the policy actually assumed a model, which is what the hook firing means: a request
    // that failed before that bypassed nothing, and one that got past it did, including when the
    // write then failed, the one outcome where an unverified value may have reached a monitor.
    let mut bypassed = false;
    let mut warn = |display: &crate::backend::Display, model: &catalog::Model, input: Name| {
        bypassed = true;
        stderr.write_all(text::unsafe_warning(display, model, input).as_bytes())
    };
    let options = Options {
        dry_run: request.dry_run,
        on_assumed: assume_model
            .is_some()
            .then_some(&mut warn as app::OnAssumed<'_>),
    };
    let outcome = app::switch(backend.as_ref(), &plan, options);
    match outcome {
        Ok(outcome) => Switched::Done(outcome),
        Err(SwitchError::Refused(refusal)) => Switched::Refused {
            backend: name,
            refusal,
            assumed: bypassed,
        },
        Err(SwitchError::Failed(failure)) => Switched::Failed {
            backend: name,
            kind: json::ErrorKind::Execution,
            message: failure.to_string(),
            assumed: bypassed,
        },
        Err(error @ SwitchError::Warning(_)) => Switched::Failed {
            backend: name,
            kind: json::ErrorKind::Warning,
            message: error.to_string(),
            assumed: bypassed,
        },
    }
}

/// Reports a switch as prose: the outcome on stdout, a refusal or a failure on stderr.
fn report_text(
    result: &Switched<'_>,
    show_serial: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Exit {
    match result {
        Switched::Done(outcome) => {
            match stdout.write_all(text::outcome(outcome, show_serial).as_bytes()) {
                Ok(()) => Exit::Success,
                Err(error) => super::report_write_failure(stderr, "the outcome", &error),
            }
        }
        Switched::Refused { refusal, .. } => {
            let _ = writeln!(stderr, "{}", refusal.render(show_serial));
            Exit::Refused
        }
        Switched::Failed { message, .. } => {
            error_line(stderr, message);
            Exit::Failed
        }
    }
}

/// Reports a switch as its one JSON document, with the exit code the prose would have had.
fn report_json(
    result: &Switched<'_>,
    show_serial: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Exit {
    let (document, exit) = match result {
        Switched::Done(outcome) => (json::switch_decided(outcome, show_serial), Exit::Success),
        Switched::Refused {
            backend,
            refusal,
            assumed,
        } => (
            json::switch_refused(backend.clone(), refusal, *assumed, show_serial),
            Exit::Refused,
        ),
        Switched::Failed {
            backend,
            kind,
            message,
            assumed,
        } => (
            json::switch_failed(backend.clone(), *kind, message.clone(), *assumed),
            Exit::Failed,
        ),
    };
    match json::write(stdout, &document) {
        Ok(()) => exit,
        Err(error) => super::report_write_failure(stderr, "the outcome as JSON", &error),
    }
}
