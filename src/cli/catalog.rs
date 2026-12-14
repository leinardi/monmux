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

//! `monmux catalog list` and `monmux catalog show`. They answer from the binary alone: the catalog
//! is compiled in, so nothing here opens a backend, reads the configuration file or touches a
//! monitor.

use std::io::Write;

use super::args::{EXAMPLE_MODEL_NAME, ListArgs, ShowArgs};
use super::render::{json, text};
use super::usage::{self, Target};
use super::{Exit, report_write_failure};
use crate::catalog::{self, Model};

/// How many names a "did you mean" lists before it sends the reader to the listing instead.
const SUGGESTION_LIMIT: usize = 3;

/// `monmux catalog list`.
pub(super) fn list(args: &ListArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> Exit {
    let found = filter(args.filter.as_deref().unwrap_or_default());
    let written = if args.json {
        json::write(stdout, &json::catalog_list(&found))
    } else {
        stdout.write_all(text::catalog_list(&found, args.verbose).as_bytes())
    };
    match written {
        Ok(()) => Exit::Success,
        Err(error) => report_write_failure(stderr, "the catalog", &error),
    }
}

/// `monmux catalog show`. A name no entry carries is a mistake in the request, not a refused
/// write: exit 64, and nothing said about monitors.
pub(super) fn show(args: &ShowArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> Exit {
    let Some(model) = catalog::find(&args.name) else {
        return usage::invalid_request(
            stdout,
            stderr,
            json::ErrorKind::Argument,
            unknown_model(&args.name),
            args.json.then_some(Target::Other),
            None,
        );
    };
    let written = if args.json {
        json::write(stdout, &json::catalog_model(model))
    } else {
        stdout.write_all(text::catalog_model(model).as_bytes())
    };
    match written {
        Ok(()) => Exit::Success,
        Err(error) => report_write_failure(stderr, "the catalog entry", &error),
    }
}

/// The entries whose vendor, name or `vendor/name` contains `filter`, in any case; every entry for
/// an empty filter.
fn filter(filter: &str) -> Vec<&'static Model> {
    let wanted = filter.to_lowercase();
    catalog::models()
        .iter()
        .filter(|model| {
            let vendor = model.vendor().to_lowercase();
            let name = model.name().to_lowercase();
            vendor.contains(&wanted)
                || name.contains(&wanted)
                || format!("{vendor}/{name}").contains(&wanted)
        })
        .collect()
}

/// The message for a name no entry carries. It does the teaching the flag and the argument cannot:
/// the model name alone is the obvious thing to type and is not a name, so when it matches an entry
/// the message says which name to type instead.
pub(super) fn unknown_model(name: &str) -> String {
    match did_you_mean(name) {
        Some(meant) => format!(
            "no catalog entry is named {name:?}; did you mean {meant}? (a name is VENDOR/MODEL, \
             the first two columns of \"monmux catalog list\" joined with a slash)"
        ),
        None => format!(
            "no catalog entry is named {name:?} (a name is VENDOR/MODEL, as printed by \"monmux \
             catalog list\", e.g. {EXAMPLE_MODEL_NAME}; the model name alone is not a name)"
        ),
    }
}

/// The quoted names of the entries a mistyped name plausibly meant: an exact match on the model
/// name alone first, which is the mistake worth catching, then a substring of VENDOR/MODEL. None
/// when nothing, or too much, matches.
fn did_you_mean(name: &str) -> Option<String> {
    let wanted = name.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let names = |keep: &dyn Fn(&Model) -> bool| -> Vec<String> {
        catalog::models()
            .iter()
            .filter(|model| keep(model))
            .map(|model| format!("{:?}", format!("{}/{}", model.vendor(), model.name())))
            .collect()
    };
    let mut found = names(&|model| catalog::equal_fold(model.name(), name.trim()));
    if found.is_empty() {
        found = names(&|model| {
            format!("{}/{}", model.vendor(), model.name())
                .to_lowercase()
                .contains(&wanted)
        });
    }
    (!found.is_empty() && found.len() <= SUGGESTION_LIMIT).then(|| found.join(" or "))
}
