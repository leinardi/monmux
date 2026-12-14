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

//! The supported-monitor catalog: the one place the bytes monmux sends to a monitor are decided.
//!
//! The catalog is written in `internal/catalog/models.yaml` and rendered by `catalog-gen` into
//! `models_gen.rs`, which is committed and is what the binary compiles: the binary carries no
//! catalog parser and reads no catalog file at run time, and no flag, configuration key or
//! environment variable can introduce a value here. Edit the YAML, then run both
//! `make go-generate` (which renders the Go table and the generated region of
//! docs/compatibility.md) and `make catalog-generate` (which renders `models_gen.rs`), and commit
//! every file they change: until the Rust cutover the two generators share the YAML, and tests fail
//! the build if any rendering disagrees with it.
//!
//! The types enforce the fail-closed rule structurally. Every type here has private fields, so
//! only this module and the generated table inside it can build one: an [`Operation`] is
//! obtained by looking one up, never invented, and a lookup that finds nothing writable returns
//! `None` rather than an invalid value. An input is a [`Name`], which selects an entry and never
//! carries a byte of its own. The catalog is immutable static data, so what a lookup hands out is a
//! shared reference into it, never a copy anybody could alter.

use std::fmt;

use monmux_input::Name;

use crate::edid;

mod models_gen;

/// How a model's input is switched. A closed enum: a mechanism is added only together with the
/// first evidenced model that needs it. It is a per-model property and never a fallback: a backend
/// that does not implement a model's mechanism refuses with invalid-operation rather than trying
/// another one. JSON writes it as [`Mechanism::as_str`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mechanism {
    /// The LG side channel documented by ddcutil: a `SetVCP` of the manufacturer-specific VCP code
    /// 0xF4 sent with DDC/CI source address 0x50, with no read-back. The value is model-specific,
    /// which is exactly why it lives in a per-model catalog entry.
    LgAltInput,
    /// The standard Input Source feature, VCP 0x60, sent to the ordinary DDC/CI source address
    /// with no read-back. Standard in name only: the values a model accepts, and whether it
    /// accepts the write at all, are still per-model facts with per-input evidence.
    #[serde(rename = "vcp-input-source")]
    InputSource,
}

impl Mechanism {
    /// Every mechanism monmux implements.
    pub const ALL: [Self; 2] = [Self::LgAltInput, Self::InputSource];

    /// The name in output and documentation, such as `lg-alt-input`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LgAltInput => "lg-alt-input",
            Self::InputSource => "vcp-input-source",
        }
    }
}

impl fmt::Display for Mechanism {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The DDC/CI source-address byte the LG side channel uses. It is not a request to touch EDID
/// storage, despite 0x50 also being the usual I²C address of an EDID EEPROM.
pub const LG_ALT_INPUT_SOURCE_ADDR: u8 = 0x50;

/// The manufacturer-specific VCP code of the LG side channel's input switch.
pub const LG_ALT_INPUT_VCP: u8 = 0xF4;

/// The standard VCP code for Input Source.
pub const INPUT_SOURCE_VCP: u8 = 0x60;

/// How strong the evidence for one input is: the rule "monmux only writes what somebody ran on
/// that unit" is written in it. A write-enabled model carries [`Grade::Verified`] on every input,
/// and the generator refuses the catalog file otherwise. JSON writes it as [`Grade::as_str`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Grade {
    /// A direct test on the unit itself, by this project.
    Verified,
    /// The manufacturer's own documentation, with no field report behind it.
    Documented,
    /// Somebody reporting that switching that named input with that value worked.
    Reported,
    /// The weakest: a report that quotes the values and says they work, without saying which
    /// inputs were tried individually.
    Quoted,
}

impl Grade {
    /// Every grade, strongest first: the order the documentation lists them in.
    pub const ALL: [Self; 4] = [
        Self::Verified,
        Self::Documented,
        Self::Reported,
        Self::Quoted,
    ];

    /// The grade in output and documentation, such as `verified`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Documented => "documented",
            Self::Reported => "reported",
            Self::Quoted => "quoted",
        }
    }
}

impl fmt::Display for Grade {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A single, fully decided write: which mechanism, and which value. Opaque: only a catalog lookup
/// returns one. The value is 16 bits because a `SetVCP` writes an SH/SL pair; most recorded values
/// fit in a byte, and one does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Operation {
    mechanism: Mechanism,
    value: u16,
}

impl Operation {
    /// The mechanism the backend must implement to run this.
    #[must_use]
    pub const fn mechanism(self) -> Mechanism {
        self.mechanism
    }

    /// The model-specific value to write.
    #[must_use]
    pub const fn value(self) -> u16 {
        self.value
    }
}

impl fmt::Display for Operation {
    /// For dry-run and diagnostic output: `lg-alt-input 0xD0`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} 0x{:02X}", self.mechanism, self.value)
    }
}

/// One EDID fingerprint a model is recognised by. One physical model can expose several: the
/// tested 38WR85QC-W reports a different product code over DisplayPort than over USB-C.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Identity {
    manufacturer: &'static str,
    product_code: u16,
    model_name: Option<&'static str>,
}

impl Identity {
    /// The three-letter PNP ID, such as `GSM`.
    #[must_use]
    pub const fn manufacturer(&self) -> &'static str {
        self.manufacturer
    }

    /// The EDID product code, such as 0x77D3.
    #[must_use]
    pub const fn product_code(&self) -> u16 {
        self.product_code
    }

    /// The EDID descriptor 0xFC text the fingerprint pins, such as `LG HDR 4K`. Pinned only where a
    /// vendor reuses one product code across products, which is what lets two models share a code
    /// without every match becoming ambiguous.
    #[must_use]
    pub const fn model_name(&self) -> Option<&'static str> {
        self.model_name
    }

    /// Whether an EDID identity is this fingerprint. The serial fields are never consulted: they
    /// identify a unit, not a model. The model name is consulted only where one is pinned, so a
    /// display that reports none matches no pinned fingerprint: the fail-closed answer.
    fn matches(&self, identity: &edid::Identity) -> bool {
        self.manufacturer == identity.manufacturer
            && self.product_code == identity.product_code
            && self
                .model_name
                .is_none_or(|pinned| identity.model_name.as_deref() == Some(pinned))
    }
}

impl fmt::Display for Identity {
    /// The way monmux documentation writes a fingerprint: `GSM/0x77D3`, then the pinned name
    /// quoted.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}/0x{:04X}",
            self.manufacturer, self.product_code
        )?;
        match self.model_name {
            None => Ok(()),
            Some(name) => write!(formatter, " {name:?}"),
        }
    }
}

/// A fingerprint a model is recognised by and refused for: a mode of the monitor that reports a
/// product code of its own, such as a picture-by-picture layout, that nobody has tested a switch
/// in. Refusal is membership of [`Model::refused_identities`], not the presence of a reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RefusedIdentity {
    identity: Identity,
    reason: &'static str,
}

impl RefusedIdentity {
    /// The fingerprint, matched exactly as an allowed one is.
    #[must_use]
    pub const fn identity(&self) -> &Identity {
        &self.identity
    }

    /// What the state is and how to leave it: the detail of the refusal.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        self.reason
    }
}

/// What the catalog records for one input of one model: how to switch, what value to write, and
/// the evidence for that value. Evidence is per input, because a model can have one verified input
/// and one merely reported elsewhere. The caveat is prose printed whenever the input is switched;
/// it never reaches an [`Operation`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InputOp {
    input: Name,
    mechanism: Mechanism,
    value: u16,
    grade: Grade,
    evidence: &'static str,
    caveat: Option<&'static str>,
}

/// One catalog entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    name: &'static str,
    vendor: &'static str,
    identities: &'static [Identity],
    refused_identities: &'static [RefusedIdentity],
    write_enabled: bool,
    /// In listing order: by connector kind, then by port.
    inputs: &'static [InputOp],
    notes: &'static [&'static str],
    sources: &'static [&'static str],
}

impl Model {
    /// The model name, such as `38WR85QC-W`.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The manufacturer's name, such as `LG`.
    #[must_use]
    pub const fn vendor(&self) -> &'static str {
        self.vendor
    }

    /// `LG 38WR85QC-W`.
    #[must_use]
    pub fn full_name(&self) -> String {
        format!("{} {}", self.vendor, self.name)
    }

    /// The fingerprints a write is allowed under. A model with none can never match, and so can
    /// never be written to.
    #[must_use]
    pub const fn identities(&self) -> &'static [Identity] {
        self.identities
    }

    /// The fingerprints the model is recognised by and never written to under: [`Model::matches`]
    /// accepts them, so the model is named, and [`Model::identity_refusal`] says why not.
    #[must_use]
    pub const fn refused_identities(&self) -> &'static [RefusedIdentity] {
        self.refused_identities
    }

    /// Whether monmux may write to this model at all. An entry can be documented without being
    /// trusted.
    #[must_use]
    pub const fn write_enabled(&self) -> bool {
        self.write_enabled
    }

    /// Per-model prose: negative reports, conflicts, aliases and quirks. Documentation, never an
    /// [`Operation`].
    #[must_use]
    pub const fn notes(&self) -> &'static [&'static str] {
        self.notes
    }

    /// Model-level references backing the entry.
    #[must_use]
    pub const fn sources(&self) -> &'static [&'static str] {
        self.sources
    }

    fn input(&self, input: Name) -> Option<&'static InputOp> {
        self.inputs.iter().find(|recorded| recorded.input == input)
    }

    /// The operation for an input of this model; `None` when the model is not write-enabled or
    /// records no such input. There is no fallback and no default.
    #[must_use]
    pub fn operation(&self, input: Name) -> Option<Operation> {
        if self.write_enabled {
            self.unsafe_operation(input)
        } else {
            None
        }
    }

    /// The recorded operation for an input, ignoring `write_enabled`: the one deliberate hole in
    /// the "enabled inputs only" rule, reached only from `--unsafe-model`, and named so it cannot be
    /// called by accident. It weakens nothing else: the value still comes from this compiled-in
    /// catalog, and an input the entry does not record has none.
    #[must_use]
    pub fn unsafe_operation(&self, input: Name) -> Option<Operation> {
        self.input(input).map(|recorded| Operation {
            mechanism: recorded.mechanism,
            value: recorded.value,
        })
    }

    /// Every input this entry records, in listing order, whether or not it is write-enabled.
    pub fn recorded_inputs(&self) -> impl Iterator<Item = Name> + use<> {
        self.inputs.iter().map(|recorded| recorded.input)
    }

    /// The inputs monmux may actually switch this model to: none for a model that is not
    /// write-enabled.
    #[must_use]
    pub fn enabled_inputs(&self) -> Vec<Name> {
        if self.write_enabled {
            self.recorded_inputs().collect()
        } else {
            Vec::new()
        }
    }

    /// The recorded value for an input, whether or not the model is write-enabled. Documentation
    /// checks use it; nothing that writes does.
    #[must_use]
    pub fn input_value(&self, input: Name) -> Option<u16> {
        self.input(input).map(|recorded| recorded.value)
    }

    /// The evidence sentence recorded for an input.
    #[must_use]
    pub fn input_evidence(&self, input: Name) -> Option<&'static str> {
        self.input(input).map(|recorded| recorded.evidence)
    }

    /// The caveat recorded for an input; `None` when the model does not record the input, or
    /// records it with no caveat.
    #[must_use]
    pub fn input_caveat(&self, input: Name) -> Option<&'static str> {
        self.input(input).and_then(|recorded| recorded.caveat)
    }

    /// The grade of the evidence recorded for an input.
    #[must_use]
    pub fn input_grade(&self, input: Name) -> Option<Grade> {
        self.input(input).map(|recorded| recorded.grade)
    }

    /// The mechanism recorded for an input.
    #[must_use]
    pub fn input_mechanism(&self, input: Name) -> Option<Mechanism> {
        self.input(input).map(|recorded| recorded.mechanism)
    }

    /// Whether an EDID identity is one of this model's fingerprints, a refused one included: the
    /// model is recognised, and refused later with the reason [`Model::identity_refusal`] gives.
    #[must_use]
    pub fn matches(&self, identity: &edid::Identity) -> bool {
        self.identities.iter().any(|known| known.matches(identity))
            || self.identity_refusal(identity).is_some()
    }

    /// The reason this model refuses an EDID identity, when it refuses it. It compares exactly as
    /// [`Model::matches`] does.
    #[must_use]
    pub fn identity_refusal(&self, identity: &edid::Identity) -> Option<&'static str> {
        self.refused_identities
            .iter()
            .find(|refused| refused.identity.matches(identity))
            .map(|refused| refused.reason)
    }
}

/// The outcome of looking an identity up in the catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match<'catalog> {
    /// No entry claims the identity: an unknown monitor.
    None,
    /// Exactly one entry claims it.
    Exact(&'catalog Model),
    /// More than one entry claims it, which is a catalog bug rather than a user problem. It is
    /// fail-closed all the same, and names no model.
    Ambiguous,
}

impl fmt::Display for Match<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::None => "none",
            Self::Exact(_) => "exact",
            Self::Ambiguous => "ambiguous",
        })
    }
}

/// Hand-made catalog values for the tests of other modules, which cannot reach the private fields.
/// Test builds only: production code has no way to build a fingerprint or alter an entry.
#[cfg(test)]
impl Identity {
    /// A fingerprint.
    pub(crate) const fn new(
        manufacturer: &'static str,
        product_code: u16,
        model_name: Option<&'static str>,
    ) -> Self {
        Self {
            manufacturer,
            product_code,
            model_name,
        }
    }
}

#[cfg(test)]
impl RefusedIdentity {
    /// A refused fingerprint and its reason.
    pub(crate) const fn new(identity: Identity, reason: &'static str) -> Self {
        Self { identity, reason }
    }
}

#[cfg(test)]
impl Model {
    /// A copy of this entry that refuses `refused`, in place of what it refused before.
    pub(crate) const fn with_refused_identities(
        self,
        refused_identities: &'static [RefusedIdentity],
    ) -> Self {
        Self {
            refused_identities,
            ..self
        }
    }
}

/// Every catalog entry, in catalog order.
#[must_use]
pub fn models() -> &'static [Model] {
    models_gen::MODELS
}

/// Looks an EDID identity up in the catalog.
#[must_use]
pub fn match_identity(identity: &edid::Identity) -> Match<'static> {
    match_in(identity, models())
}

/// [`match_identity`] against any set of entries, so the ambiguous branch can be tested with a
/// catalog that has the collision the real one must not have. Crate-visible for the policy's own
/// tests of that branch; the entries can only come from this module, so it cannot introduce one.
pub(crate) fn match_in<'catalog>(
    identity: &edid::Identity,
    entries: &'catalog [Model],
) -> Match<'catalog> {
    let mut found = entries.iter().filter(|model| model.matches(identity));
    match (found.next(), found.next()) {
        (None, _) => Match::None,
        (Some(model), None) => Match::Exact(model),
        (Some(_), Some(_)) => Match::Ambiguous,
    }
}

/// Looks a model up by `Vendor/Name` or `Vendor Name`, ignoring case and surrounding whitespace.
/// The only name-based lookup, and it exists for `--unsafe-model`: nothing that identifies a
/// display uses it, because a name a user typed is an assertion, not evidence.
#[must_use]
pub fn find(name: &str) -> Option<&'static Model> {
    let wanted = name.trim();
    if wanted.is_empty() {
        return None;
    }
    models().iter().find(|model| {
        equal_fold(&format!("{}/{}", model.vendor, model.name), wanted)
            || equal_fold(&model.full_name(), wanted)
    })
}

/// Whether two strings are equal under simple Unicode case folding, as Go's `strings.EqualFold`
/// decides it: character by character, so `ſamsung` is `Samsung` and the Kelvin sign is `k`,
/// while a character whose case mapping is several characters (`ß` and `SS`) matches only its
/// own one-character forms. Shared by the name lookup and `catalog show`'s suggestions.
#[must_use]
pub fn equal_fold(first: &str, second: &str) -> bool {
    first.chars().map(fold).eq(second.chars().map(fold))
}

/// A character's simple case fold, the one member of its case orbit every member maps to: its
/// uppercase form lowercased, each step taken only when it is one character. Checked against Go's
/// `unicode.SimpleFold` orbits over every code point Go's tables know (docs/internal/rust-port.md).
fn fold(character: char) -> char {
    // The dotless i is the one character whose uppercase (I) belongs to another orbit: Unicode
    // folds it only under the Turkic rules, which neither Go nor monmux applies.
    if character == '\u{0131}' {
        return character;
    }
    let upper = single(character.to_uppercase()).unwrap_or(character);
    single(upper.to_lowercase()).unwrap_or(upper)
}

/// The one character of a case mapping; `None` when it maps to several.
fn single(mut mapped: impl Iterator<Item = char>) -> Option<char> {
    let first = mapped.next()?;
    mapped.next().is_none().then_some(first)
}

/// Every input any entry records, once each and in listing order. The CLI completes against it;
/// it is not a promise that any of them is writable, which is a per-model question.
#[must_use]
pub fn known_inputs() -> Vec<Name> {
    let mut known: Vec<Name> = models().iter().flat_map(Model::recorded_inputs).collect();
    known.sort_unstable();
    known.dedup();
    known
}

#[cfg(test)]
mod tests;
