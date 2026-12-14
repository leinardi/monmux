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

//! What the generator reports: a file that does not decode, the catalog rules a file breaks (all of
//! them at once, so a contributor sees the whole list), and a document it cannot splice into.

/// A catalog rule. Every rule is its own variant, so a caller (and a test) can tell which one an
/// entry broke.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rule {
    /// The document records no models at all.
    EmptyCatalog,
    /// A field is empty or only whitespace.
    Blank,
    /// A product code or a value the file never wrote, or wrote as `null`.
    Missing,
    /// Two entries with the same model name.
    DuplicateModel,
    /// Two neighbouring entries written the wrong way round: the write-enabled models first, then
    /// by vendor, then by model name, neither compared for case.
    OutOfOrder,
    /// One EDID fingerprint claimed twice, which would make every match ambiguous.
    DuplicateIdentity,
    /// A PNP ID that is not three uppercase letters.
    Manufacturer,
    /// A pinned model name that could not have come out of an EDID descriptor.
    ModelName,
    /// A write-enabled model with no identity: it could never match.
    IdentityRequired,
    /// A model that is not write-enabled but records an identity, allowed or refused.
    IdentityForbidden,
    /// A model that records no input.
    NoInputs,
    /// A model with no reference backing it.
    NoSources,
    /// An input key that is not a well-formed name.
    UnknownInput,
    /// A connector kind written both bare and numbered.
    MixedNumbering,
    /// A mechanism no backend implements.
    UnknownMechanism,
    /// An evidence grade outside the closed list.
    UnknownGrade,
    /// A write-enabled model whose evidence for some input is anything but a direct test.
    UnverifiedEnabled,
    /// A reference that is not an https URL.
    BadUrl,
    /// A per-model note that says nothing.
    BadNote,
    /// Text that cannot be rendered where the documentation puts it: it holds a pipe or a line
    /// break.
    BadText,
    /// A caveat that was written and says nothing usable.
    BadCaveat,
    /// A refused identity whose reason is missing or says nothing usable.
    BadRefusal,
}

impl Rule {
    /// The rule in a few words, the first half of a problem's message.
    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::EmptyCatalog => "the catalog records no models",
            Self::Blank => "blank field",
            Self::Missing => "missing value",
            Self::DuplicateModel => "duplicate model name",
            Self::OutOfOrder => "models are out of catalog order",
            Self::DuplicateIdentity => "duplicate identity",
            Self::Manufacturer => "manufacturer must be three uppercase letters",
            Self::ModelName => "bad pinned model name",
            Self::IdentityRequired => "a write-enabled model needs at least one identity",
            Self::IdentityForbidden => "a model that is not write-enabled must record no identity",
            Self::NoInputs => "the model records no input",
            Self::NoSources => "the model records no source",
            Self::UnknownInput => "unknown input",
            Self::MixedNumbering => "a connector kind is written both bare and numbered",
            Self::UnknownMechanism => "unknown mechanism",
            Self::UnknownGrade => "unknown evidence grade",
            Self::UnverifiedEnabled => {
                "a write-enabled model needs verified evidence on every input"
            }
            Self::BadUrl => "a URL must start with https://",
            Self::BadNote => "blank note",
            Self::BadText => "text holds a pipe or a line break",
            Self::BadCaveat => "bad caveat",
            Self::BadRefusal => "bad refusal reason",
        }
    }
}

/// One broken rule, with what broke it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}: {detail}", rule.summary())]
pub struct Problem {
    /// The rule.
    pub rule: Rule,
    /// The entry and the value that broke it.
    pub detail: String,
}

impl Problem {
    pub(crate) fn new(rule: Rule, detail: impl Into<String>) -> Self {
        Self {
            rule,
            detail: detail.into(),
        }
    }
}

/// Why a catalog file could not be rendered, or a document not spliced.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// YAML that does not decode into the schema: invalid YAML, an unknown or duplicate key, a
    /// value out of range for its field, no document or more than one.
    #[error("the catalog file is malformed: {0}")]
    Malformed(String),
    /// Every catalog rule the file breaks.
    #[error("the catalog breaks its rules:{}", list(.0))]
    Invalid(Vec<Problem>),
    /// A document whose generated region cannot be located: a marker missing, repeated, or in the
    /// wrong order. Splicing anyway would either drop hand-written prose or append a second copy of
    /// the catalog, so nothing is written at all.
    #[error("the document does not delimit one generated region: {0}")]
    Markers(String),
    /// Catalog text that holds one of the markers: writing it out would move the boundary, and the
    /// next run would splice the wrong region.
    #[error("catalog text holds a section marker: {0:?}")]
    MarkerInContent(String),
}

impl Error {
    /// Whether this is a refusal that names `rule`.
    #[must_use]
    pub fn breaks(&self, rule: Rule) -> bool {
        match self {
            Self::Invalid(problems) => problems.iter().any(|problem| problem.rule == rule),
            Self::Malformed(_) | Self::Markers(_) | Self::MarkerInContent(_) => false,
        }
    }
}

/// The problems, one per line.
fn list(problems: &[Problem]) -> String {
    problems.iter().fold(String::new(), |mut list, problem| {
        list.push_str("\n  - ");
        list.push_str(&problem.to_string());
        list
    })
}
