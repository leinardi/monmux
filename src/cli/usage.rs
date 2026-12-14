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

//! A command line clap rejected, or one whose arguments name nothing: exit 64, and either the
//! `invalid-request` JSON envelope or one line of prose on stderr.
//!
//! When clap rejects the arguments, nothing it parsed is trusted. The message is monmux's, built
//! from the error's kind and the offending argument's *name* as the command defines it, never from
//! clap's rendered text and never from what the user typed in a value: a `--serial` value, a token
//! after `--` and a token in a flag's value position are never echoed. Whether the envelope is
//! printed is decided by a scan of the raw arguments that honours the same boundaries: `--json`
//! counts only as a standalone token before `--` and outside a flag's value. Serials cannot be
//! disclosed on this path at all, because nothing on it prints an identity.

use std::io::Write;

use clap::error::{ContextKind, ContextValue, ErrorKind};

use super::render::json;
use super::{Exit, report_write_failure};

/// The longest list of possible values an error message spells out.
const SHORT_LIST: usize = 10;

/// The flags that take their value as the next token.
const VALUE_FLAGS: [&str; 2] = ["--serial", "--unsafe-model"];

/// The subcommands as far as the scan recognises them: only the ones it can name safely.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Named {
    /// `info`.
    Info,
    /// `switch`.
    Switch,
    /// `catalog`, with no recognised subcommand.
    Catalog,
    /// `catalog list`.
    CatalogList,
    /// `catalog show`.
    CatalogShow,
    /// `doctor`.
    Doctor,
    /// `version`.
    Version,
    /// `completions`.
    Completions,
}

impl Named {
    /// The command as typed, for the "run --help" hint.
    const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Switch => "switch",
            Self::Catalog => "catalog",
            Self::CatalogList => "catalog list",
            Self::CatalogShow => "catalog show",
            Self::Doctor => "doctor",
            Self::Version => "version",
            Self::Completions => "completions",
        }
    }

    /// Whether the command has `--json`.
    const fn has_json(self) -> bool {
        match self {
            Self::Info | Self::Switch | Self::CatalogList | Self::CatalogShow | Self::Version => {
                true
            }
            Self::Catalog | Self::Doctor | Self::Completions => false,
        }
    }
}

/// What the scan of a rejected command line found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Scan {
    /// The subcommand, when the first positional tokens name one.
    pub command: Option<Named>,
    /// Whether `--json` stands on its own before `--` and outside a flag's value.
    pub json: bool,
}

impl Scan {
    /// The scan of `args`, the program name excluded.
    pub(super) fn of(args: &[String]) -> Self {
        let mut positionals = Vec::new();
        let mut json = false;
        for (token, value_position) in tokens(args) {
            if value_position {
                continue;
            }
            if token == "--json" {
                json = true;
            } else if !token.starts_with('-') || token == "-" {
                positionals.push(token);
            }
        }
        let command = match positionals.first().map(|token| token.as_str()) {
            Some("info") => Some(Named::Info),
            Some("switch") => Some(Named::Switch),
            Some("doctor") => Some(Named::Doctor),
            Some("version") => Some(Named::Version),
            Some("completions") => Some(Named::Completions),
            Some("catalog") => Some(match positionals.get(1).map(|token| token.as_str()) {
                Some("list") => Named::CatalogList,
                Some("show") => Named::CatalogShow,
                _ => Named::Catalog,
            }),
            _ => None,
        };
        Self { command, json }
    }

    /// Where a JSON document goes for this command line, if anywhere.
    pub(super) fn target(self) -> Option<Target> {
        match self.command {
            Some(Named::Switch) if self.json => Some(Target::Switch),
            Some(command) if self.json && command.has_json() => Some(Target::Other),
            Some(_) | None => None,
        }
    }
}

/// The tokens before `--`, each with whether it sits in a value-taking flag's value position.
fn tokens(args: &[String]) -> Vec<(&String, bool)> {
    let mut found = Vec::new();
    let mut value_next = false;
    for token in args {
        // `--` ends the options even where a value was expected: everything after it is the
        // user's data, whatever it looks like.
        if token == "--" {
            break;
        }
        found.push((token, value_next));
        value_next = !value_next && VALUE_FLAGS.contains(&token.as_str());
    }
    found
}

/// Which document an invalid request is reported as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// The `switch` document, `outcome: invalid-request`.
    Switch,
    /// The bare error document.
    Other,
}

/// Reports an invalid request: the document when `target` asks for one, else one line on stderr
/// (and, for a usage error, where the help is). Always exit 64.
pub(super) fn invalid_request(
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    kind: json::ErrorKind,
    message: String,
    target: Option<Target>,
    command: Option<Named>,
) -> Exit {
    let written = match target {
        Some(Target::Switch) => json::write(stdout, &json::switch_invalid(kind, message)),
        Some(Target::Other) => json::write(stdout, &json::error(kind, message)),
        None => {
            let mut text = format!("Error: {message}\n");
            if kind == json::ErrorKind::Usage {
                let help = command.map_or_else(
                    || "monmux --help".to_owned(),
                    |named| format!("monmux {} --help", named.as_str()),
                );
                text.push_str("Run \"");
                text.push_str(&help);
                text.push_str("\" for usage.\n");
            }
            stderr.write_all(text.as_bytes())
        }
    };
    match written {
        Ok(()) => Exit::Usage,
        Err(error) => report_write_failure(stderr, "the error", &error),
    }
}

/// Handles a command line clap rejected, `args` being the arguments without the program name.
/// Help asked for is printed on stdout and exits 0; help shown because a subcommand is missing
/// goes to stderr and exits 64; everything else is an invalid request.
pub(super) fn reject(
    error: &clap::Error,
    args: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Exit {
    match error.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            match stdout.write_all(error.render().to_string().as_bytes()) {
                Ok(()) => Exit::Success,
                Err(failure) => report_write_failure(stderr, "the help", &failure),
            }
        }
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            // The help is clap's rendering of monmux's own definitions: it echoes nothing typed.
            match stderr.write_all(error.render().to_string().as_bytes()) {
                Ok(()) => Exit::Usage,
                Err(failure) => report_write_failure(stderr, "the help", &failure),
            }
        }
        ErrorKind::InvalidValue
        | ErrorKind::UnknownArgument
        | ErrorKind::InvalidSubcommand
        | ErrorKind::NoEquals
        | ErrorKind::ValueValidation
        | ErrorKind::TooManyValues
        | ErrorKind::TooFewValues
        | ErrorKind::WrongNumberOfValues
        | ErrorKind::ArgumentConflict
        | ErrorKind::MissingRequiredArgument
        | ErrorKind::MissingSubcommand
        | ErrorKind::Io
        | ErrorKind::Format
        | _ => {
            let scan = Scan::of(args);
            invalid_request(
                stdout,
                stderr,
                json::ErrorKind::Usage,
                describe(error, args),
                scan.target(),
                scan.command,
            )
        }
    }
}

/// The message for a rejected command line, from the error's kind and the names the command
/// defines.
pub(super) fn describe(error: &clap::Error, args: &[String]) -> String {
    let defined = || defined_name(error, ContextKind::InvalidArg);
    match error.kind() {
        ErrorKind::UnknownArgument => match typed_flag(error, args) {
            Some(flag) => format!("unexpected argument {flag}"),
            None => "unexpected argument".to_owned(),
        },
        ErrorKind::InvalidSubcommand | ErrorKind::MissingSubcommand => {
            "unrecognized or missing command; the commands are info, switch, catalog, doctor, \
             version and completions"
                .to_owned()
        }
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
            // An empty value is how clap reports a flag whose value is missing, as when the next
            // token is another flag.
            if let Some(ContextValue::String(value)) = error.get(ContextKind::InvalidValue)
                && value.is_empty()
            {
                return named("a value is required for", defined());
            }
            let mut message = named("invalid value for", defined());
            // A short closed list, such as the shells, is worth printing; the catalog is not.
            if let Some(ContextValue::Strings(valid)) = error.get(ContextKind::ValidValue)
                && valid.len() <= SHORT_LIST
            {
                message.push_str("; possible values: ");
                message.push_str(&valid.join(", "));
            }
            message
        }
        ErrorKind::NoEquals => named("a value with an equals sign is required for", defined()),
        ErrorKind::TooManyValues | ErrorKind::TooFewValues | ErrorKind::WrongNumberOfValues => {
            named("wrong number of values for", defined())
        }
        ErrorKind::ArgumentConflict => {
            let prior = defined_name(error, ContextKind::PriorArg);
            match (defined(), prior) {
                (Some(name), Some(other)) if name == other => {
                    format!("{name} was given more than once")
                }
                (Some(name), Some(other)) => format!("{name} cannot be used with {other}"),
                (Some(name), None) => format!("{name} cannot be used here"),
                (None, _) => "conflicting arguments".to_owned(),
            }
        }
        ErrorKind::MissingRequiredArgument => named("missing required argument", defined()),
        ErrorKind::DisplayHelp
        | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
        | ErrorKind::DisplayVersion
        | ErrorKind::Io
        | ErrorKind::Format
        | _ => "the arguments could not be read".to_owned(),
    }
}

/// `what` followed by the name, or `what` an argument.
fn named(what: &str, name: Option<String>) -> String {
    match name {
        Some(name) => format!("{what} {name}"),
        None => format!("{what} an argument"),
    }
}

/// The argument a context names, as the command defines it: `--serial` for `--serial <SERIAL>`,
/// `<INPUT>` for a positional. Only for the error kinds whose context comes from the definitions.
fn defined_name(error: &clap::Error, kind: ContextKind) -> Option<String> {
    let first = match error.get(kind)? {
        ContextValue::String(text) => text.clone(),
        ContextValue::Strings(texts) => texts.join(", "),
        ContextValue::None
        | ContextValue::Bool(_)
        | ContextValue::StyledStr(_)
        | ContextValue::StyledStrs(_)
        | ContextValue::Number(_)
        | _ => return None,
    };
    // A flag's definition reads "--serial <SERIAL>"; its name is the first word.
    if first.starts_with('-') {
        first.split_whitespace().next().map(str::to_owned)
    } else {
        Some(first)
    }
}

/// The unknown flag's name, when it is safe to echo: a flag-shaped token, cut at `=`, that the user
/// typed as a flag before `--` and outside any flag's value. A stray positional (which may well be
/// a serial typed without `--serial`) is never echoed.
fn typed_flag(error: &clap::Error, args: &[String]) -> Option<String> {
    let ContextValue::String(token) = error.get(ContextKind::InvalidArg)? else {
        return None;
    };
    let name = token.split('=').next()?;
    let flag_shaped = name.starts_with('-')
        && name.len() <= 40
        && name
            .bytes()
            .all(|byte| byte == b'-' || byte.is_ascii_alphanumeric());
    let typed_as_flag = tokens(args).into_iter().any(|(typed, value_position)| {
        !value_position
            && (typed == name
                || typed
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with('=')))
    });
    (flag_shaped && typed_as_flag).then(|| name.to_owned())
}
