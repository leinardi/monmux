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

//! The catalog file as written: every value the file may leave out is an `Option` or empty here,
//! so that [`crate::validate`] can say what is missing instead of the decoder filling in a zero.
//! A product code or a value left out would otherwise decode as `0x00` and be written to a
//! monitor, which is exactly the guess the catalog exists to prevent.
//!
//! Decoding is strict: an unknown key, a duplicate key, a value out of range for its field, a
//! boolean other than `true` or `false` (also `True`, `TRUE`, `False` and `FALSE`), or a second
//! document is an error, so a misspelled field cannot silently drop an entry and a second entry list
//! cannot sit in the file unread.

use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::error::Error;

/// The whole catalog file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Document {
    /// The entries, in file order.
    pub models: Vec<Model>,
}

/// One catalog entry, as written in the file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Model {
    /// The model name, such as `38WR85QC-W`.
    pub name: String,
    /// The vendor, such as `LG`.
    pub vendor: String,
    /// The EDID fingerprints a write is allowed under.
    pub identities: Vec<Identity>,
    /// Fingerprints the model is recognised by and refused for: a mode of the monitor that reports
    /// a product code of its own and that nobody has tested a switch in. Being in this list is
    /// what refuses an identity, so no spelling of its reason can make it writable.
    pub refused_identities: Vec<RefusedIdentity>,
    /// Whether monmux may write to this model at all.
    pub write_enabled: bool,
    /// The recorded inputs, by the name typed on the command line.
    #[serde(deserialize_with = "unique_inputs")]
    pub inputs: BTreeMap<String, Input>,
    /// Per-model prose.
    pub notes: Vec<String>,
    /// The references backing the entry.
    pub sources: Vec<String>,
}

impl Model {
    /// How the documentation names the model: `LG 38WR85QC-W`.
    #[must_use]
    pub fn full_name(&self) -> String {
        format!("{} {}", self.vendor, self.name)
    }

    /// Every fingerprint the model is recognised by, the refused ones after the allowed ones: one
    /// display must never be claimed twice, whether the claim allows a write or refuses one.
    pub(crate) fn recognized(&self) -> impl Iterator<Item = Identity> {
        self.identities.iter().cloned().chain(
            self.refused_identities
                .iter()
                .map(RefusedIdentity::identity),
        )
    }
}

/// One EDID fingerprint as written. An empty `model_name` pins nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Identity {
    /// The three-letter PNP ID.
    pub manufacturer: String,
    /// The EDID product code; `None` when the file never wrote one, or wrote `null`.
    pub product_code: Option<u16>,
    /// The EDID descriptor 0xFC text the identity pins, or empty. It is written only where two
    /// models share a product code, which happens because a vendor reuses one.
    pub model_name: String,
}

/// A refused fingerprint as written: the identity's fields and the reason shown to the user.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct RefusedIdentity {
    /// See [`Identity::manufacturer`].
    pub manufacturer: String,
    /// See [`Identity::product_code`].
    pub product_code: Option<u16>,
    /// See [`Identity::model_name`].
    pub model_name: String,
    /// The reason; `None` when the key is absent.
    #[serde(deserialize_with = "written")]
    pub reason: Option<Written>,
}

impl RefusedIdentity {
    /// The fingerprint, without the reason.
    #[must_use]
    pub fn identity(&self) -> Identity {
        Identity {
            manufacturer: self.manufacturer.clone(),
            product_code: self.product_code,
            model_name: self.model_name.clone(),
        }
    }
}

/// What the file records for one input of one model. The value is 16 bits wide because a `SetVCP`
/// carries an SH/SL pair.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Input {
    /// The mechanism's name, checked against the closed list by [`crate::validate`].
    pub mechanism: String,
    /// The value; `None` when the file never wrote one, or wrote `null`.
    pub value: Option<u16>,
    /// Why anyone believes the value does what the entry says.
    pub evidence: Evidence,
    /// A known condition under which a matching unit may not do what the value says; `None` when
    /// the key is absent, which is how an input says it has none.
    #[serde(deserialize_with = "written")]
    pub caveat: Option<Written>,
}

impl Input {
    /// The caveat's text, or the empty string when the input has none or the file wrote something
    /// that is not text (which validation refuses).
    #[must_use]
    pub fn caveat_text(&self) -> &str {
        self.caveat
            .as_ref()
            .and_then(Written::text)
            .unwrap_or_default()
    }
}

/// The evidence for one input, as fields rather than a sentence: the generator composes the
/// sentence, so every entry of one grade reads the same way.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Evidence {
    /// The grade's name, checked against the closed list by [`crate::validate`].
    pub grade: String,
    /// Who documented or reported it.
    pub by: String,
    /// The tool it was switched with.
    pub tool: String,
    /// The date of a direct test.
    pub date: String,
    /// The reference, an https URL.
    pub url: String,
    /// Free text folded into the sentence.
    pub note: String,
}

/// An optional key that was written: a string, or anything else (`null`, an empty value, a
/// number, a boolean, a list, a mapping). `caveat:` and `caveat: null` are mistakes to report,
/// not the absence they look like, so they are kept apart from a missing key, and a value that is
/// not text is a rule broken rather than a file that does not decode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    /// A string, quoted or not.
    Text(String),
    /// Anything else.
    NotText,
}

impl Written {
    /// The text, when it is one.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::NotText => None,
        }
    }
}

/// Reads a key that is present into a [`Written`]; serde's `default` leaves an absent one `None`.
fn written<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Written>, D::Error> {
    deserializer.deserialize_any(WrittenVisitor).map(Some)
}

/// Accepts any value, keeping a string's text and reading everything else as [`Written::NotText`].
struct WrittenVisitor;

impl<'de> Visitor<'de> for WrittenVisitor {
    type Value = Written;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("any YAML value")
    }

    fn visit_str<E>(self, text: &str) -> Result<Written, E> {
        Ok(Written::Text(text.to_owned()))
    }

    fn visit_string<E>(self, text: String) -> Result<Written, E> {
        Ok(Written::Text(text))
    }

    fn visit_bool<E>(self, _: bool) -> Result<Written, E> {
        Ok(Written::NotText)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Written, E> {
        Ok(Written::NotText)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Written, E> {
        Ok(Written::NotText)
    }

    fn visit_i128<E>(self, _: i128) -> Result<Written, E> {
        Ok(Written::NotText)
    }

    fn visit_u128<E>(self, _: u128) -> Result<Written, E> {
        Ok(Written::NotText)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Written, E> {
        Ok(Written::NotText)
    }

    fn visit_unit<E>(self) -> Result<Written, E> {
        Ok(Written::NotText)
    }

    fn visit_none<E>(self) -> Result<Written, E> {
        Ok(Written::NotText)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Written, D::Error> {
        deserializer.deserialize_any(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Written, A::Error> {
        while items.next_element::<IgnoredAny>()?.is_some() {}
        Ok(Written::NotText)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Written, A::Error> {
        while entries.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(Written::NotText)
    }
}

/// Reads the inputs mapping, refusing a name that decodes to one already read. serde-saphyr's
/// duplicate-key policy compares the YAML keys as written, so `dp` and `!tag dp` are two keys to
/// it and one name here: collected into a map, the second would silently replace the first.
fn unique_inputs<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, Input>, D::Error> {
    deserializer.deserialize_map(UniqueInputsVisitor)
}

/// Collects the inputs mapping, failing on a name already present.
struct UniqueInputsVisitor;

impl<'de> Visitor<'de> for UniqueInputsVisitor {
    type Value = BTreeMap<String, Input>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a mapping of input names to inputs")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
        let mut inputs = BTreeMap::new();
        while let Some(name) = entries.next_key::<String>()? {
            if inputs.contains_key(&name) {
                return Err(serde::de::Error::custom(format!(
                    "duplicate input {name:?}"
                )));
            }
            let input = entries.next_value::<Input>()?;
            inputs.insert(name, input);
        }
        Ok(inputs)
    }
}

/// Decodes a catalog file. A YAML stream may hold several documents; decoding only the first would
/// silently ignore everything after a `---`, so the file must hold exactly one. An empty document
/// around it (a leading or trailing `---`) carries nothing and is allowed.
///
/// # Errors
///
/// [`Error::Malformed`] for anything that does not decode into the schema: invalid YAML, an
/// unknown or duplicate key, a value out of range, no document or more than one.
pub fn parse(source: &str) -> Result<Document, Error> {
    let options = serde_saphyr::options! {
        // Only true and false are booleans; `yes` and `on` are refused where a boolean goes.
        strict_booleans: true,
        // `010` is 8, as yaml.v3 reads an integer with a leading zero.
        legacy_octal_numbers: true,
        // A quoted number or boolean still fills its typed field, as serde-saphyr 2 read it.
        coerce_quoted_scalars: true,
        duplicate_keys: serde_saphyr::DuplicateKeyPolicy::Error,
    };
    let documents: Vec<Document> = serde_saphyr::from_str_multiple_with_options(source, options)
        .map_err(|error| Error::Malformed(rendered(&error)))?;
    let mut documents = documents.into_iter();
    match (documents.next(), documents.next()) {
        (Some(document), None) => Ok(document),
        (None, _) => Err(Error::Malformed(
            "the file holds no YAML document".to_owned(),
        )),
        (Some(_), Some(_)) => Err(Error::Malformed(
            "the file must hold exactly one YAML document".to_owned(),
        )),
    }
}

/// serde-saphyr's error on one line with its location, without a source excerpt.
fn rendered(error: &serde_saphyr::Error) -> String {
    let mut options = serde_saphyr::RenderOptions::new(&serde_saphyr::UserMessageFormatter);
    options.snippets = serde_saphyr::SnippetMode::Off;
    error
        .render_with_options(options)
        .escape_debug()
        .to_string()
}
