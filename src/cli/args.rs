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

//! The command line as clap reads it: the subcommands, their flags and their help text.
//!
//! Nothing here acts on what was parsed, and nothing here prints: [`super::run`] does both. The
//! catalog names and the input names are offered as completion candidates through [`Candidates`],
//! which accepts any text, because an unknown name is monmux's own argument error (exit 64 with
//! monmux's wording), not clap's.

use std::ffi::OsStr;
use std::sync::OnceLock;

use clap::builder::{PossibleValue, TypedValueParser};
use clap::error::ErrorKind;
use clap::{Args, Parser, Subcommand};
use clap_complete::Shell;
use monmux_input::Kind;

use crate::catalog;

/// An entry as `--unsafe-model` and `catalog show` take it. It names a write-enabled model, so an
/// example a reader copies is an entry that exists.
pub(super) const EXAMPLE_MODEL_NAME: &str = "LG/38WR85QC-W";
/// The same entry by its full name, with a space.
const EXAMPLE_FULL_NAME: &str = "LG 38WR85QC-W";
/// The same entry's model name alone, which is not a name.
const EXAMPLE_SHORT_NAME: &str = "38WR85QC-W";

/// The whole command line.
#[derive(Debug, Parser)]
#[command(
    name = "monmux",
    bin_name = "monmux",
    about = "Switch supported monitors between video inputs",
    long_about = "monmux switches supported monitors between video inputs.\n\n\
                  It writes only when the attached monitor is positively identified as a model in\n\
                  the built-in supported-monitor catalog and the requested input is explicitly\n\
                  enabled for that model. Everything else is refused without a write.",
    disable_version_flag = true
)]
pub(super) struct Cli {
    /// Whether private data is printed: serials, display UUIDs and raw EDID hex.
    #[arg(
        long,
        global = true,
        help = "Print serials, UUIDs and raw EDID hex instead of redacting them"
    )]
    pub show_serial: bool,
    /// What to do.
    #[command(subcommand)]
    pub action: Action,
}

/// The subcommands.
#[derive(Debug, Subcommand)]
pub(super) enum Action {
    /// `monmux info`.
    #[command(
        about = "List the attached displays and what monmux would do with them",
        long_about = "Lists every attached display, whether monmux would write to it and why not,\n\
                      which catalog entry it matched, which inputs are enabled for it, and the\n\
                      backend's own diagnostics. Nothing is written and no monitor is asked what\n\
                      input it is currently on.\n\n\
                      Serial numbers and other private identifiers are redacted unless\n\
                      --show-serial is given."
    )]
    Info(InfoArgs),
    /// `monmux switch`, the only subcommand that writes.
    #[command(
        about = "Switch the identified monitor to an input",
        long_about = switch_long_about()
    )]
    Switch(SwitchArgs),
    /// `monmux catalog`.
    #[command(
        subcommand,
        about = "Show the built-in supported-monitor catalog",
        long_about = catalog_long_about()
    )]
    Catalog(CatalogAction),
    /// `monmux doctor`.
    #[command(
        about = "Report whether monmux can reach the monitors at all",
        long_about = "Checks the backend's external tool and every attached display, and prints one\n\
                      line per check. Everything it does is read-only: no monitor is written to and\n\
                      none is asked what input it is currently on."
    )]
    Doctor,
    /// `monmux version`.
    #[command(
        about = "Print the monmux version and build metadata",
        long_about = None
    )]
    Version(VersionArgs),
    /// `monmux completions <shell>`.
    #[command(
        about = "Print the shell completion script",
        long_about = "Prints the completion script for the given shell on standard output. The\n\
                      inputs and the --unsafe-model names it completes are the catalog compiled\n\
                      into this binary."
    )]
    Completions(CompletionsArgs),
}

/// The flags of `info`.
#[derive(Debug, Args)]
pub(super) struct InfoArgs {
    /// `--json`.
    #[arg(long, help = "Print the report as JSON")]
    pub json: bool,
}

/// The arguments of `switch`.
#[derive(Debug, Args)]
pub(super) struct SwitchArgs {
    /// The input, as typed: monmux parses it itself, so a malformed name is its argument error.
    #[arg(
        value_name = "INPUT",
        value_parser = Candidates(input_names),
        hide_possible_values = true,
        help = "The input to switch to, such as dp, hdmi2 or usb-c"
    )]
    pub input: String,
    /// `--serial`.
    #[arg(
        long,
        value_name = "SERIAL",
        help = "Only switch the display whose alphanumeric serial is this, exactly"
    )]
    pub serial: Option<String>,
    /// `--dry-run`.
    #[arg(long, help = "Print the command that would run, and run nothing")]
    pub dry_run: bool,
    /// `--json`.
    #[arg(
        long,
        help = "Print the outcome as JSON, whatever it is; the exit code is unchanged"
    )]
    pub json: bool,
    /// `--unsafe-model`, as typed: monmux looks it up itself.
    #[arg(
        long,
        value_name = "VENDOR/MODEL",
        value_parser = Candidates(model_names),
        hide_possible_values = true,
        help = "DANGEROUS: treat the display as this catalog model, named VENDOR/MODEL as \
                \"monmux catalog list\" prints it, instead of identifying it; bypasses EDID \
                matching and the write-enabled gate"
    )]
    pub unsafe_model: Option<String>,
}

/// The subcommands of `catalog`.
#[derive(Debug, Subcommand)]
pub(super) enum CatalogAction {
    /// `catalog list`.
    #[command(
        about = "List every catalog entry",
        long_about = list_long_about()
    )]
    List(ListArgs),
    /// `catalog show`.
    #[command(
        about = "Print everything the catalog records about one model",
        long_about = "Prints one catalog entry in full: its EDID identities, every recorded input\n\
                      with its mechanism, value, evidence grade and the evidence itself, and the\n\
                      per-model notes and sources.\n\n\
                      An entry is named by its vendor and its model together: the VENDOR and MODEL\n\
                      columns of \"monmux catalog list\", joined with a slash. A space works in\n\
                      place of the slash, and case does not matter. The model name on its own is\n\
                      not a name, because two vendors may use the same one.",
        after_help = show_examples()
    )]
    Show(ShowArgs),
}

/// The arguments of `catalog list`.
#[derive(Debug, Args)]
pub(super) struct ListArgs {
    /// The optional filter.
    #[arg(
        value_name = "FILTER",
        help = "Keep the entries whose vendor, model or VENDOR/MODEL contains this, in any case"
    )]
    pub filter: Option<String>,
    /// `--json`.
    #[arg(long, help = "Print the catalog as JSON")]
    pub json: bool,
    /// `--verbose`.
    #[arg(
        long,
        help = "Add the value and the evidence grade of every recorded input"
    )]
    pub verbose: bool,
}

/// The arguments of `catalog show`.
#[derive(Debug, Args)]
pub(super) struct ShowArgs {
    /// The entry, as typed: monmux looks it up itself.
    #[arg(
        value_name = "VENDOR/MODEL",
        value_parser = Candidates(model_names),
        hide_possible_values = true,
        help = "The entry, as VENDOR/MODEL"
    )]
    pub name: String,
    /// `--json`.
    #[arg(long, help = "Print the entry as JSON")]
    pub json: bool,
}

/// The flags of `version`.
#[derive(Debug, Args)]
pub(super) struct VersionArgs {
    /// `--json`.
    #[arg(long, help = "Print the version as JSON")]
    pub json: bool,
}

/// The argument of `completions`.
#[derive(Debug, Args)]
pub(super) struct CompletionsArgs {
    /// The shell to print the script for.
    #[arg(value_enum, value_name = "SHELL", help = "The shell")]
    pub shell: Shell,
}

/// A value parser that accepts any UTF-8 text and offers a fixed list of names as completion
/// candidates. Validation is monmux's: a name outside the list is an argument error with monmux's
/// wording and exit code, and the list is the compiled-in catalog's.
#[derive(Clone, Copy)]
pub(super) struct Candidates(fn() -> &'static [String]);

impl TypedValueParser for Candidates {
    type Value = String;

    fn parse_ref(
        &self,
        command: &clap::Command,
        _arg: Option<&clap::Arg>,
        value: &OsStr,
    ) -> Result<String, clap::Error> {
        value
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| clap::Error::new(ErrorKind::InvalidValue).with_cmd(command))
    }

    fn possible_values(&self) -> Option<Box<dyn Iterator<Item = PossibleValue> + '_>> {
        Some(Box::new(
            (self.0)()
                .iter()
                .map(|name| PossibleValue::new(name.as_str())),
        ))
    }
}

/// Every catalog entry as `VENDOR/MODEL`, in catalog order: what `--unsafe-model` and `catalog
/// show` complete. Being in the catalog is not a promise that monmux may write to the model, which
/// is exactly what the override is for.
pub(super) fn model_names() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        catalog::models()
            .iter()
            .map(|model| format!("{}/{}", model.vendor(), model.name()))
            .collect()
    })
}

/// Every input any entry records, as typed: what `switch` completes. A recorded name says nothing
/// about whether the attached monitor enables it, which only `monmux info` can say.
pub(super) fn input_names() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        catalog::known_inputs()
            .iter()
            .map(ToString::to_string)
            .collect()
    })
}

/// The connector kinds an input name can start with, as `dp, hdmi, ...`.
pub(super) fn kind_names() -> String {
    Kind::ALL
        .iter()
        .map(|kind| kind.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The long help of `switch`.
fn switch_long_about() -> String {
    format!(
        "Switches the attached monitor to the given input.\n\n\
         An input is a connector kind - {kinds} -\n\
         optionally followed by a port number, as in hdmi2. Run \"monmux info\" to see\n\
         the inputs the attached monitor is enabled for.\n\n\
         The write happens only when exactly one attached display is positively\n\
         identified as a catalog model that is write-enabled for that input. Anything\n\
         else is refused, and a refusal means nothing was written.\n\n\
         With --dry-run the exact command that would run is printed and nothing is\n\
         executed. Use --serial to pick one physical unit when two identical monitors\n\
         are attached; it matches the alphanumeric serial only.\n\n\
         --unsafe-model is the one way past that. It treats the attached display as\n\
         the catalog entry you name, without identifying it and without the\n\
         write-enabled gate, and it sends a value nobody verified on your unit. The\n\
         entry is named VENDOR/MODEL, as \"monmux catalog list\" prints it, e.g.\n\
         {EXAMPLE_MODEL_NAME}. Run it with --dry-run first, and have the monitor's OSD\n\
         within reach.",
        kinds = kind_names()
    )
}

/// The long help of `catalog`.
fn catalog_long_about() -> String {
    format!(
        "Prints what monmux knows about monitors, from the catalog compiled into this\n\
         binary. Nothing here looks at the attached displays: it is the same table as\n\
         docs/compatibility.md, offline and for this exact build.\n\n\
         A model is listed whether or not monmux may write to it. Only a write-enabled\n\
         entry can be switched; the rest record what somebody else reported, with the\n\
         evidence, and are refused.\n\n\
         An entry is named by its vendor and its model together, as VENDOR/MODEL - the\n\
         first two columns of \"monmux catalog list\", joined with a slash. The model\n\
         name alone is not a name: {EXAMPLE_MODEL_NAME}, not {EXAMPLE_SHORT_NAME}."
    )
}

/// The long help of `catalog list`.
fn list_long_about() -> String {
    format!(
        "Lists every model in the catalog, in catalog order, with whether monmux may\n\
         write to it, how its inputs are switched, and which inputs are recorded for\n\
         it. A recorded input is not necessarily a writable one: that needs the model\n\
         to be write-enabled.\n\n\
         The VENDOR and MODEL columns joined with a slash are what \"monmux catalog\n\
         show\" and --unsafe-model take, as in {EXAMPLE_MODEL_NAME}.\n\n\
         The optional filter is matched, case-insensitively, as a substring of the\n\
         vendor, the model name, and VENDOR/MODEL."
    )
}

/// The examples under the help of `catalog show`.
fn show_examples() -> String {
    format!(
        "Examples:\n  \
         monmux catalog show {EXAMPLE_MODEL_NAME}\n  \
         monmux catalog show \"{EXAMPLE_FULL_NAME}\"\n  \
         monmux catalog list lg      # find the name to type"
    )
}
