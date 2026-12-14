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

//! The catalog rules, and the validated catalog they produce: every value present, every
//! mechanism and grade one of the closed list, every input name parsed and in catalog order, and
//! every evidence sentence composed. The renderers read this and nothing else, so a byte the file
//! never wrote cannot reach the generated catalog.

use std::cmp::Ordering;
use std::fmt;

use monmux_input::{Name, check_numbering};

use crate::error::{Error, Problem, Rule};
use crate::schema::{self, Document, Written};

/// How an input is switched. Mirrors monmux's `catalog::Mechanism`, which a test in monmux
/// compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mechanism {
    /// The LG side channel: VCP 0xF4 sent with source address 0x50.
    LgAltInput,
    /// The standard Input Source feature, VCP 0x60.
    InputSource,
}

impl Mechanism {
    /// Every mechanism a backend implements, in enum order.
    pub const ALL: [Self; 2] = [Self::LgAltInput, Self::InputSource];

    /// The name the catalog file and the documentation write.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LgAltInput => "lg-alt-input",
            Self::InputSource => "vcp-input-source",
        }
    }

    /// The variant of monmux's `catalog::Mechanism` the generated Rust names.
    pub(crate) const fn variant(self) -> &'static str {
        match self {
            Self::LgAltInput => "LgAltInput",
            Self::InputSource => "InputSource",
        }
    }

    /// How the evidence sentence names the mechanism. It is prose, not a value: nothing here
    /// reaches a monitor.
    pub(crate) const fn phrase(self) -> &'static str {
        match self {
            Self::LgAltInput => "the LG side channel (source address 0x50, VCP 0xF4)",
            Self::InputSource => "the standard Input Source feature (VCP 0x60)",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|mechanism| mechanism.as_str() == name)
    }
}

/// How strong the evidence for one input is. Mirrors monmux's `catalog::Grade`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Grade {
    /// A direct test on the unit itself, by this project.
    Verified,
    /// The manufacturer's own documentation, with no field report behind it.
    Documented,
    /// Somebody reporting that switching that named input with that value worked.
    Reported,
    /// A report that quotes the values and says they work, without saying which inputs were tried.
    Quoted,
}

impl Grade {
    /// Every grade, strongest first.
    pub const ALL: [Self; 4] = [
        Self::Verified,
        Self::Documented,
        Self::Reported,
        Self::Quoted,
    ];

    /// The name the catalog file and the documentation write.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Documented => "documented",
            Self::Reported => "reported",
            Self::Quoted => "quoted",
        }
    }

    /// The variant of monmux's `catalog::Grade` the generated Rust names.
    pub(crate) const fn variant(self) -> &'static str {
        match self {
            Self::Verified => "Verified",
            Self::Documented => "Documented",
            Self::Reported => "Reported",
            Self::Quoted => "Quoted",
        }
    }

    /// The evidence fields the grade's sentence needs. A sentence with holes in it is worse than
    /// no entry, so a grade whose fields are missing is refused.
    const fn required(self) -> &'static [Field] {
        match self {
            Self::Verified => &[Field::Date, Field::Tool, Field::Note],
            Self::Documented => &[Field::By, Field::Url],
            Self::Reported | Self::Quoted => &[Field::By, Field::Tool, Field::Url],
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|grade| grade.as_str() == name)
    }
}

/// An evidence field, by the key the file writes it under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    By,
    Tool,
    Date,
    Url,
    Note,
}

impl Field {
    /// Every field the documentation writes into a table cell, and so every one the text rule
    /// applies to.
    const RENDERED: [Self; 5] = [Self::By, Self::Tool, Self::Date, Self::Url, Self::Note];

    const fn key(self) -> &'static str {
        match self {
            Self::By => "by",
            Self::Tool => "tool",
            Self::Date => "date",
            Self::Url => "url",
            Self::Note => "note",
        }
    }

    fn of(self, evidence: &schema::Evidence) -> &str {
        match self {
            Self::By => &evidence.by,
            Self::Tool => &evidence.tool,
            Self::Date => &evidence.date,
            Self::Url => &evidence.url,
            Self::Note => &evidence.note,
        }
    }
}

/// The longest a caveat may be: it is printed after the line that says a switch was sent, so it
/// has to stay one sentence.
const CAVEAT_LENGTH: usize = 200;

/// The longest a refused identity's reason may be: the detail of a refusal, one or two sentences
/// saying what to change.
const REFUSAL_LENGTH: usize = 200;

/// The only scheme a recorded reference may use.
const URL_SCHEME: &str = "https://";

/// The most an EDID descriptor can hold: 13 bytes of text.
const MODEL_NAME_LENGTH: usize = 13;

/// A catalog every rule accepted, in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub(crate) models: Vec<Entry>,
}

/// One validated entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) vendor: String,
    pub(crate) identities: Vec<Fingerprint>,
    pub(crate) refused: Vec<Refusal>,
    pub(crate) write_enabled: bool,
    /// In catalog order: by connector kind, then by port, a bare kind first.
    pub(crate) inputs: Vec<Recorded>,
    pub(crate) notes: Vec<String>,
    pub(crate) sources: Vec<String>,
}

impl Entry {
    pub(crate) fn full_name(&self) -> String {
        format!("{} {}", self.vendor, self.name)
    }
}

/// One validated fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fingerprint {
    pub(crate) manufacturer: String,
    pub(crate) product_code: u16,
    pub(crate) model_name: Option<String>,
}

impl fmt::Display for Fingerprint {
    /// The way monmux documentation writes an identity: `GSM/0x77D3`, then the pinned name quoted.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}/0x{:04X}",
            self.manufacturer, self.product_code
        )?;
        match &self.model_name {
            None => Ok(()),
            Some(name) => write!(formatter, " {}", crate::quote::quoted(name)),
        }
    }
}

/// One validated refused fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub(crate) fingerprint: Fingerprint,
    pub(crate) reason: String,
}

/// One validated input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Recorded {
    pub(crate) name: Name,
    pub(crate) mechanism: Mechanism,
    pub(crate) value: u16,
    pub(crate) grade: Grade,
    /// The composed evidence sentence.
    pub(crate) evidence: String,
    pub(crate) caveat: Option<String>,
}

/// Applies every rule the catalog must satisfy, reporting all breakages at once, and returns the
/// catalog the renderers read.
///
/// # Errors
///
/// [`Error::Invalid`] with every problem found.
pub fn validate(document: &Document) -> Result<Catalog, Error> {
    if document.models.is_empty() {
        return Err(Error::Invalid(vec![Problem::new(
            Rule::EmptyCatalog,
            "`models` is missing or empty",
        )]));
    }
    let mut problems = Vec::new();
    let mut names: Vec<&str> = Vec::new();
    let mut claimed: Vec<Claim> = Vec::new();
    let mut entries = Vec::with_capacity(document.models.len());
    for (index, model) in document.models.iter().enumerate() {
        entries.push(entry(model, &mut problems));
        // Sortedness is a property of every neighbouring pair, so comparing each entry with the one
        // before it reports every inversion and names the two entries to swap.
        if let Some(previous) = index.checked_sub(1).and_then(|at| document.models.get(at))
            && compare_models(previous, model) == Ordering::Greater
        {
            problems.push(Problem::new(
                Rule::OutOfOrder,
                format!(
                    "{} {:?} must come before {} {:?}",
                    model.vendor, model.name, previous.vendor, previous.name
                ),
            ));
        }
        if names.contains(&model.name.as_str()) {
            problems.push(Problem::new(
                Rule::DuplicateModel,
                format!("{:?}", model.name),
            ));
        }
        names.push(&model.name);
        for identity in model.recognized() {
            // A missing product code is reported on its own; there is nothing to compare until the
            // file supplies one.
            let Some(product_code) = identity.product_code else {
                continue;
            };
            let current = Claim {
                manufacturer: identity.manufacturer,
                product_code,
                model_name: identity.model_name,
                owner: model.name.clone(),
            };
            // Pairwise rather than a lookup, because the rule is not equality: a bare claim
            // collides with a pinned one.
            for previous in claimed
                .iter()
                .filter(|previous| previous.collides(&current))
            {
                problems.push(Problem::new(
                    Rule::DuplicateIdentity,
                    format!(
                        "{previous} and {current} could both match one display, for {:?} and {:?}",
                        previous.owner, current.owner
                    ),
                ));
            }
            claimed.push(current);
        }
    }
    // Every entry that came back None pushed a problem, so an empty list means every entry is here.
    let models: Option<Vec<Entry>> = entries.into_iter().collect();
    match models {
        Some(models) if problems.is_empty() => Ok(Catalog { models }),
        Some(_) | None => Err(Error::Invalid(problems)),
    }
}

/// One entry's claim that an EDID belongs to it, reduced to comparable values.
struct Claim {
    manufacturer: String,
    product_code: u16,
    model_name: String,
    owner: String,
}

impl Claim {
    /// Whether two claims could both match one display: the same manufacturer and product code,
    /// and either pins no model name, or both pin the same one. Only two entries that both pin,
    /// with different names, may share a product code, which is the whole point of pinning.
    fn collides(&self, other: &Self) -> bool {
        self.manufacturer == other.manufacturer
            && self.product_code == other.product_code
            && (self.model_name.is_empty()
                || other.model_name.is_empty()
                || self.model_name == other.model_name)
    }
}

impl fmt::Display for Claim {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}/0x{:04X}",
            self.manufacturer, self.product_code
        )?;
        if self.model_name.is_empty() {
            Ok(())
        } else {
            write!(formatter, " {}", crate::quote::quoted(&self.model_name))
        }
    }
}

/// The order the catalog file is written in: the write-enabled models first, then by vendor, then
/// by model name.
fn compare_models(first: &schema::Model, second: &schema::Model) -> Ordering {
    second
        .write_enabled
        .cmp(&first.write_enabled)
        .then_with(|| compare_text(&first.vendor, &second.vendor))
        .then_with(|| compare_text(&first.name, &second.name))
}

/// Case-insensitive, as a reader scanning the file would compare; equal-but-for-case strings fall
/// back to the byte order, so the order is total.
fn compare_text(first: &str, second: &str) -> Ordering {
    first
        .to_lowercase()
        .cmp(&second.to_lowercase())
        .then_with(|| first.cmp(second))
}

/// The rules that concern one entry on its own; the validated entry when it broke none of the
/// rules that would leave a value missing. Every `None` pushed at least one problem.
fn entry(model: &schema::Model, problems: &mut Vec<Problem>) -> Option<Entry> {
    if model.name.trim().is_empty() {
        problems.push(Problem::new(Rule::Blank, "a model has a blank name"));
    }
    if model.vendor.trim().is_empty() {
        problems.push(Problem::new(
            Rule::Blank,
            format!("{:?} has a blank vendor", model.name),
        ));
    }
    // A table cell and a Markdown heading in the generated documentation.
    if !renderable(&model.name) || !renderable(&model.vendor) {
        problems.push(Problem::new(
            Rule::BadText,
            format!("{:?} has an unrenderable name or vendor", model.name),
        ));
    }
    let (identities, refused) = identities(model, problems);
    let inputs = inputs(model, problems);
    notes(model, problems);
    sources(model, problems);
    Some(Entry {
        name: model.name.clone(),
        vendor: model.vendor.clone(),
        identities: identities?,
        refused: refused?,
        write_enabled: model.write_enabled,
        inputs: inputs?,
        notes: model.notes.clone(),
        sources: model.sources.clone(),
    })
}

/// The fingerprints, including the rules that tie them to `write_enabled`. A refused identity
/// does not count towards the one a write-enabled model needs, and a model that is not
/// write-enabled may record neither kind, because it must match nothing at all.
fn identities(
    model: &schema::Model,
    problems: &mut Vec<Problem>,
) -> (Option<Vec<Fingerprint>>, Option<Vec<Refusal>>) {
    let name = &model.name;
    if model.write_enabled && model.identities.is_empty() {
        problems.push(Problem::new(Rule::IdentityRequired, format!("{name:?}")));
    }
    if !model.write_enabled && model.recognized().next().is_some() {
        problems.push(Problem::new(Rule::IdentityForbidden, format!("{name:?}")));
    }
    let reasons: Vec<Option<String>> = model
        .refused_identities
        .iter()
        .map(|refused| {
            let text = bounded_text(refused.reason.as_ref(), REFUSAL_LENGTH);
            match &text {
                Bounded::Absent => problems.push(Problem::new(
                    Rule::BadRefusal,
                    format!("{name:?} refuses an identity without a reason"),
                )),
                Bounded::Bad(problem) => problems.push(Problem::new(
                    Rule::BadRefusal,
                    format!("{name:?} refuses an identity with a reason that is {problem}"),
                )),
                Bounded::Good(_) => {}
            }
            match text {
                Bounded::Good(reason) => Some(reason),
                Bounded::Absent | Bounded::Bad(_) => None,
            }
        })
        .collect();
    let mut fingerprints: Vec<Option<Fingerprint>> = model
        .recognized()
        .map(|identity| fingerprint(name, &identity, problems))
        .collect();
    let refused_prints = fingerprints.split_off(model.identities.len());
    let allowed: Option<Vec<Fingerprint>> = fingerprints.into_iter().collect();
    let refused: Option<Vec<Refusal>> = refused_prints
        .into_iter()
        .zip(reasons)
        .map(|(fingerprint, reason)| {
            Some(Refusal {
                fingerprint: fingerprint?,
                reason: reason?,
            })
        })
        .collect();
    (allowed, refused)
}

/// One fingerprint's own rules.
fn fingerprint(
    name: &str,
    identity: &schema::Identity,
    problems: &mut Vec<Problem>,
) -> Option<Fingerprint> {
    let mut valid = true;
    if !valid_manufacturer(&identity.manufacturer) {
        problems.push(Problem::new(
            Rule::Manufacturer,
            format!("{name:?} has {:?}", identity.manufacturer),
        ));
        valid = false;
    }
    if identity.product_code.is_none() {
        problems.push(Problem::new(
            Rule::Missing,
            format!("{name:?} has an identity with no product code"),
        ));
    }
    if !valid_model_name(&identity.model_name) {
        problems.push(Problem::new(
            Rule::ModelName,
            format!("{name:?} pins {:?}", identity.model_name),
        ));
        valid = false;
    }
    // Printable ASCII still admits the cell separator, and the Identities column is a table cell.
    if !renderable(&identity.model_name) {
        problems.push(Problem::new(
            Rule::BadText,
            format!("{name:?} pins an unrenderable model name"),
        ));
        valid = false;
    }
    let product_code = identity.product_code?;
    valid.then(|| Fingerprint {
        manufacturer: identity.manufacturer.clone(),
        product_code,
        model_name: (!identity.model_name.is_empty()).then(|| identity.model_name.clone()),
    })
}

/// Every recorded input: a well-formed name switched by a mechanism a backend implements, with
/// its own evidence, and no connector kind written both bare and numbered. In catalog order.
fn inputs(model: &schema::Model, problems: &mut Vec<Problem>) -> Option<Vec<Recorded>> {
    let name = &model.name;
    if model.inputs.is_empty() {
        problems.push(Problem::new(Rule::NoInputs, format!("{name:?}")));
    }
    let mut parsed = Vec::with_capacity(model.inputs.len());
    let mut recorded = Vec::with_capacity(model.inputs.len());
    for (key, entry) in &model.inputs {
        let input = match key.parse::<Name>() {
            Ok(input) => {
                parsed.push(input);
                Some(input)
            }
            Err(error) => {
                problems.push(Problem::new(
                    Rule::UnknownInput,
                    format!("{name:?} records {key:?}: {error}"),
                ));
                None
            }
        };
        let mechanism = Mechanism::named(&entry.mechanism);
        if mechanism.is_none() {
            problems.push(Problem::new(
                Rule::UnknownMechanism,
                format!("{name:?} records {:?} for {key:?}", entry.mechanism),
            ));
        }
        if entry.value.is_none() {
            problems.push(Problem::new(
                Rule::Missing,
                format!("{name:?} records {key:?} with no value"),
            ));
        }
        let grade = evidence(model, key, &entry.evidence, problems);
        let caveat = match bounded_text(entry.caveat.as_ref(), CAVEAT_LENGTH) {
            Bounded::Absent => Some(None),
            Bounded::Good(text) => Some(Some(text)),
            Bounded::Bad(problem) => {
                problems.push(Problem::new(
                    Rule::BadCaveat,
                    format!("{name:?} records a caveat for {key:?} that is {problem}"),
                ));
                None
            }
        };
        recorded.push(match (input, mechanism, entry.value, grade, caveat) {
            (Some(input), Some(mechanism), Some(value), Some(grade), Some(caveat)) => {
                Some(Recorded {
                    name: input,
                    mechanism,
                    value,
                    grade,
                    evidence: sentence(name, input, mechanism, value, grade, &entry.evidence),
                    caveat,
                })
            }
            _ => None,
        });
    }
    if let Err(error) = check_numbering(&parsed) {
        problems.push(Problem::new(
            Rule::MixedNumbering,
            format!("{name:?}: {error}"),
        ));
        return None;
    }
    let mut recorded: Vec<Recorded> = recorded.into_iter().collect::<Option<_>>()?;
    recorded.sort_by_key(|input| input.name);
    Some(recorded)
}

/// One input's evidence: a grade from the closed list, every field that grade's sentence needs,
/// and, for a write-enabled model, the rule that only a direct test on the unit may become a
/// write. The grade when it is one of the list.
fn evidence(
    model: &schema::Model,
    key: &str,
    evidence: &schema::Evidence,
    problems: &mut Vec<Problem>,
) -> Option<Grade> {
    let name = &model.name;
    let Some(grade) = Grade::named(&evidence.grade) else {
        problems.push(Problem::new(
            Rule::UnknownGrade,
            format!("{name:?} records {key:?} with grade {:?}", evidence.grade),
        ));
        return None;
    };
    if model.write_enabled && grade != Grade::Verified {
        problems.push(Problem::new(
            Rule::UnverifiedEnabled,
            format!("{name:?} enables {key:?} on {} evidence", grade.as_str()),
        ));
    }
    for field in grade.required() {
        if field.of(evidence).trim().is_empty() {
            problems.push(Problem::new(
                Rule::Blank,
                format!(
                    "{name:?} records {key:?} with grade {:?} and no {}",
                    grade.as_str(),
                    field.key()
                ),
            ));
        }
    }
    if !evidence.url.is_empty() && !evidence.url.starts_with(URL_SCHEME) {
        problems.push(Problem::new(
            Rule::BadUrl,
            format!("{name:?} records {key:?} with {:?}", evidence.url),
        ));
    }
    for field in Field::RENDERED {
        if !renderable(field.of(evidence)) {
            problems.push(Problem::new(
                Rule::BadText,
                format!(
                    "{name:?} records {key:?} with an unrenderable {}",
                    field.key()
                ),
            ));
        }
    }
    Some(grade)
}

/// The per-model prose: documentation, never an operation, but rendered as one Markdown bullet.
fn notes(model: &schema::Model, problems: &mut Vec<Problem>) {
    for note in &model.notes {
        if note.trim().is_empty() {
            problems.push(Problem::new(
                Rule::BadNote,
                format!("{:?} has a blank note", model.name),
            ));
        } else if !renderable(note) {
            problems.push(Problem::new(
                Rule::BadText,
                format!("{:?} has an unrenderable note", model.name),
            ));
        }
    }
}

/// That the entry says where its values came from.
fn sources(model: &schema::Model, problems: &mut Vec<Problem>) {
    if model.sources.is_empty() {
        problems.push(Problem::new(Rule::NoSources, format!("{:?}", model.name)));
    }
    for source in &model.sources {
        if source.trim().is_empty() {
            problems.push(Problem::new(
                Rule::Blank,
                format!("{:?} has a blank source", model.name),
            ));
        } else if !renderable(source) {
            problems.push(Problem::new(
                Rule::BadText,
                format!("{:?} has an unrenderable source", model.name),
            ));
        }
    }
}

/// Whether text survives being written into a table cell or one bullet: no cell separator and no
/// line break.
pub(crate) fn renderable(text: &str) -> bool {
    !text.contains(['|', '\n', '\r'])
}

/// What an optional, one-line text key holds.
enum Bounded {
    /// The key was never written.
    Absent,
    /// Usable text.
    Good(String),
    /// Written, and wrong in the way the text says.
    Bad(String),
}

/// Checks optional text printed on one line: a key that was written has to hold a non-blank,
/// trimmed string of at most `limit` bytes that a table cell and a bullet can carry.
fn bounded_text(written: Option<&Written>, limit: usize) -> Bounded {
    let Some(written) = written else {
        return Bounded::Absent;
    };
    let Some(text) = written.text() else {
        return Bounded::Bad("not a string (null, empty or another type)".to_owned());
    };
    if text.trim().is_empty() {
        Bounded::Bad("blank".to_owned())
    } else if text != text.trim() {
        Bounded::Bad("not trimmed".to_owned())
    } else if !renderable(text) {
        Bounded::Bad("holding a pipe or a line break".to_owned())
    } else if text.len() > limit {
        Bounded::Bad(format!("longer than {limit} bytes"))
    } else {
        Bounded::Good(text.to_owned())
    }
}

/// Whether a pinned name could have come out of an EDID descriptor: at most 13 bytes of trimmed,
/// printable ASCII. An empty name is not pinned at all and is always fine.
fn valid_model_name(name: &str) -> bool {
    name.is_empty()
        || (name == name.trim()
            && name.len() <= MODEL_NAME_LENGTH
            && name.bytes().all(|byte| (0x20..=0x7E).contains(&byte)))
}

/// Whether a PNP ID is three uppercase ASCII letters.
fn valid_manufacturer(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_uppercase())
}

/// The evidence sentence the catalog and the documentation both carry, composed from the fields
/// the file records. One grade always reads the same way, so the strength of a claim is legible at
/// a glance and cannot be talked up in prose.
pub(crate) fn sentence(
    model: &str,
    name: Name,
    mechanism: Mechanism,
    value: u16,
    grade: Grade,
    evidence: &schema::Evidence,
) -> String {
    let label = name.label();
    let phrase = mechanism.phrase();
    let value = format!("0x{value:02X}");
    let by = &evidence.by;
    let tool = &evidence.tool;
    let mut body = match grade {
        // The only row that describes an act rather than a claim: it names what was switched and
        // needs no "not verified here".
        Grade::Verified => {
            return format!(
                "Direct test on the unit, {}, {tool}: {}",
                evidence.date, evidence.note
            );
        }
        Grade::Documented => format!(
            "Documented by {by} for the exact {model}: {label} is {value} over {phrase}; no field \
             report"
        ),
        Grade::Reported => format!(
            "Reported working on the exact {model} by {by} ({tool}): switching to {label} with \
             {value} over {phrase} succeeded"
        ),
        Grade::Quoted => format!(
            "Weaker report on the exact {model} by {by} ({tool}): the report quotes {value} for \
             {label} and says it works, without saying which inputs were tried individually"
        ),
    };
    if !evidence.note.is_empty() {
        body.push_str("; ");
        body.push_str(&evidence.note);
    }
    format!("{body}; not verified here: {}", evidence.url)
}
