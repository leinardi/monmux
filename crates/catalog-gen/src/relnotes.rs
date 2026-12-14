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

//! The catalog section of the release notes: what a release newly writes, and what it only
//! records, from two versions of `models.yaml`. The release workflow puts the section at the top of
//! the release notes and reads the `enabled=` line to enforce the rule that a release which
//! enables a model or an input is never a patch.
//!
//! It compares the files as written ([`crate::parse`], not [`crate::validate`]): a value either
//! side leaves out reads as "no value" rather than stopping the notes.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use monmux_input::Name;

use crate::quote::{backquoted, quoted};
use crate::schema::{Document, Identity, Input, Model, RefusedIdentity};

/// The sentence under the heading when the release can send something the previous one could not.
/// It goes before anything else: generated commit-message notes cannot know it.
const ENABLING_LEAD: &str = "**This release changes which bytes monmux can send to a monitor.** \
     Read this section before upgrading. A recorded entry counts even when it is not \
     write-enabled: `--unsafe-model` reaches it.";

/// The sentence under the heading when the catalog only gave something up or moved a record.
const RECORDED_LEAD: &str = "Nothing became sendable in this release. The catalog only gave \
     something up, or moved the record behind a value it already carried.";

/// One heading of the notes, with its bullets.
///
/// `enabling` marks the sections that make a release at least a minor one: they list bytes this
/// binary can send and the previous one could not. That includes an entry which is merely
/// recorded: `Model::unsafe_operation` ignores `write_enabled`, so `--unsafe-model` sends exactly
/// those values. The classification errs towards enabling: the cost of calling a patch a minor is a
/// version number, and the cost of the reverse is a release that sends something new to a monitor
/// without saying so.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Section {
    title: &'static str,
    enabling: bool,
    lines: Vec<String>,
}

/// The whole comparison of two catalog files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notes {
    sections: Vec<Section>,
}

impl Notes {
    /// Whether the comparison found a change that enables a model or an input: the release
    /// workflow turns a patch bump into a minor one on it.
    #[must_use]
    pub fn enabling(&self) -> bool {
        self.sections
            .iter()
            .any(|section| section.enabling && !section.lines.is_empty())
    }

    /// The Markdown section. `previous` names the release compared against, and is only used when
    /// nothing changed: silence would be indistinguishable from a step that did not run.
    #[must_use]
    pub fn markdown(&self, previous: &str) -> String {
        let mut out = String::from("## Catalog\n\n");
        let mut written = false;
        for section in self
            .sections
            .iter()
            .filter(|section| !section.lines.is_empty())
        {
            if !written {
                out.push_str(if self.enabling() {
                    ENABLING_LEAD
                } else {
                    RECORDED_LEAD
                });
                out.push_str("\n\n");
                written = true;
            }
            out.push_str("### ");
            out.push_str(section.title);
            out.push_str("\n\n");
            for line in &section.lines {
                out.push_str(line);
                out.push('\n');
            }
            out.push('\n');
        }
        if !written {
            out.push_str("No catalog change: this release writes exactly what ");
            out.push_str(previous);
            out.push_str(" wrote.\n");
        }
        out
    }
}

/// The comparison, one list per section, so the order of the sections is decided in one place.
#[derive(Default)]
struct Changes {
    write_enabled: Vec<String>,
    enabled_inputs: Vec<String>,
    changed_values: Vec<String>,
    added_identities: Vec<String>,
    recorded_models: Vec<String>,
    refused_identities: Vec<String>,
    recorded_inputs: Vec<String>,
    changed_recorded: Vec<String>,
    removed_identities: Vec<String>,
    no_longer_enabled: Vec<String>,
    removed_inputs: Vec<String>,
    removed_models: Vec<String>,
    records: Vec<String>,
}

impl Changes {
    /// The order the notes are printed in: everything that widens what monmux can send first (what
    /// it writes by itself, then what `--unsafe-model` reaches), and everything it gives up or
    /// merely documents after.
    fn sections(self) -> Vec<Section> {
        let section = |title, enabling, lines| Section {
            title,
            enabling,
            lines,
        };
        vec![
            section("Models newly write-enabled", true, self.write_enabled),
            section("Inputs newly enabled", true, self.enabled_inputs),
            section(
                "Values changed on an enabled input",
                true,
                self.changed_values,
            ),
            section("Identities added", true, self.added_identities),
            section(
                "Models newly recorded, reachable with `--unsafe-model`",
                true,
                self.recorded_models,
            ),
            section(
                "Inputs newly recorded, reachable with `--unsafe-model`",
                true,
                self.recorded_inputs,
            ),
            section(
                "Values changed on a recorded input",
                true,
                self.changed_recorded,
            ),
            section("Identities now refused", false, self.refused_identities),
            section("Identities removed", false, self.removed_identities),
            section(
                "Models no longer write-enabled",
                false,
                self.no_longer_enabled,
            ),
            section("Inputs no longer recorded", false, self.removed_inputs),
            section(
                "Models removed from the catalog",
                false,
                self.removed_models,
            ),
            section("Evidence, notes and sources", false, self.records),
        ]
    }

    /// An entry the previous catalog did not have at all.
    fn new_model(&mut self, model: &Model) {
        let name = entry_name(model);
        if model.write_enabled {
            self.write_enabled.push(bullet(
                &name,
                &format!("new entry, write-enabled on {}", render_inputs(model)),
            ));
        } else {
            self.recorded_models.push(bullet(
                &name,
                &format!("recorded on {}", render_inputs(model)),
            ));
        }
    }

    /// What moved on an entry both catalogs have. A model that crosses the write-enabled line gets
    /// one line naming every input it now writes; the per-input walk still runs beside it, so an
    /// input added in the same release is never folded silently into that line.
    fn changed_model(&mut self, before: &Model, after: &Model) {
        let name = entry_name(after);
        self.identities(&name, before, after);
        self.inputs(&name, before, after);
        self.evidence(&name, before, after);
        match (before.write_enabled, after.write_enabled) {
            (false, true) => self.write_enabled.push(bullet(
                &name,
                &format!("write-enabled on {}", render_inputs(after)),
            )),
            (true, false) => self
                .no_longer_enabled
                .push(bullet(&name, "no longer write-enabled")),
            (true, true) | (false, false) => {}
        }
    }

    /// The per-input changes. An input recorded on a model that is not write-enabled is an
    /// enabling change too: the value is what `--unsafe-model` sends.
    fn inputs(&mut self, name: &str, before: &Model, after: &Model) {
        for key in sorted_inputs(&after.inputs) {
            let Some(now) = after.inputs.get(key) else {
                continue;
            };
            let then = before.inputs.get(key);
            if then.is_some_and(|then| same_operation(then, now)) {
                continue;
            }
            match (then, after.write_enabled) {
                (None, true) => self
                    .enabled_inputs
                    .push(bullet(name, &render_input(key, now))),
                (None, false) => self
                    .recorded_inputs
                    .push(bullet(name, &render_input(key, now))),
                (Some(then), true) => self
                    .changed_values
                    .push(bullet(name, &changed_detail(key, then, now))),
                (Some(then), false) => self
                    .changed_recorded
                    .push(bullet(name, &changed_detail(key, then, now))),
            }
        }
        for key in sorted_inputs(&before.inputs) {
            if !after.inputs.contains_key(key) {
                self.removed_inputs.push(bullet(name, &backquoted(key)));
            }
        }
    }

    /// The parts of an entry that say why a value is believed rather than what it is: the
    /// per-input evidence and caveats, the notes and the sources. None of it reaches a monitor, so
    /// none of it enables anything, but "no catalog change" has to mean the file is identical.
    /// Evidence is compared only where the operation stayed put: where it moved, the input is
    /// already named above.
    fn evidence(&mut self, name: &str, before: &Model, after: &Model) {
        let mut moved = Vec::new();
        for key in sorted_inputs(&after.inputs) {
            let (Some(then), Some(now)) = (before.inputs.get(key), after.inputs.get(key)) else {
                continue;
            };
            if !same_operation(then, now) {
                continue;
            }
            if then.evidence != now.evidence {
                moved.push(format!("the evidence for {}", backquoted(key)));
            }
            if then.caveat_text() != now.caveat_text() {
                moved.push(format!("the caveat for {}", backquoted(key)));
            }
        }
        if before.notes != after.notes {
            moved.push("the notes".to_owned());
        }
        if before.sources != after.sources {
            moved.push("the sources".to_owned());
        }
        if !moved.is_empty() {
            self.records
                .push(bullet(name, &format!("changed: {}", moved.join(", "))));
        }
    }

    /// The fingerprints an entry gained, lost or moved between allowed and refused. Only one
    /// direction enables anything: an identity allowed now and not before (new, or no longer
    /// refused) is what makes monmux write to a display it used to refuse.
    fn identities(&mut self, name: &str, before: &Model, after: &Model) {
        let earlier: Vec<String> = before.identities.iter().map(render_identity).collect();
        let later: Vec<String> = after.identities.iter().map(render_identity).collect();
        let was_refused = refusals(&before.refused_identities);
        let now_refused = refusals(&after.refused_identities);
        for identity in &later {
            if earlier.contains(identity) {
                continue;
            }
            let detail = if was_refused.contains_key(identity) {
                format!("matches {identity}, which it used to refuse")
            } else {
                format!("matches {identity}")
            };
            self.added_identities.push(bullet(name, &detail));
        }
        for (identity, reason) in &now_refused {
            match was_refused.get(identity) {
                Some(was) if was == reason => {}
                Some(_) => self.records.push(bullet(
                    name,
                    &format!("changed: the refusal reason for {identity}"),
                )),
                None if earlier.contains(identity) => self.refused_identities.push(bullet(
                    name,
                    &format!("refuses {identity}, which it used to match"),
                )),
                None => self
                    .refused_identities
                    .push(bullet(name, &format!("recognizes and refuses {identity}"))),
            }
        }
        for identity in &earlier {
            if !later.contains(identity) && !now_refused.contains_key(identity) {
                self.removed_identities
                    .push(bullet(name, &format!("no longer matches {identity}")));
            }
        }
        for identity in was_refused.keys() {
            if !now_refused.contains_key(identity) && !later.contains(identity) {
                self.removed_identities.push(bullet(
                    name,
                    &format!("no longer recognizes {identity}, which it refused"),
                ));
            }
        }
    }
}

/// Compares two catalogs. Both walks are in file order, the order of the catalog and of the
/// compatibility document, so the notes read in the same order as the table.
#[must_use]
pub fn compare(previous: &Document, current: &Document) -> Notes {
    let mut found = Changes::default();
    let before = index(previous);
    for model in &current.models {
        match before.get(&key(model)) {
            None => found.new_model(model),
            Some(earlier) => found.changed_model(earlier, model),
        }
    }
    let after = index(current);
    for model in &previous.models {
        if !after.contains_key(&key(model)) {
            let detail = if model.write_enabled {
                "removed from the catalog; it was write-enabled"
            } else {
                "removed from the catalog"
            };
            found
                .removed_models
                .push(bullet(&entry_name(model), detail));
        }
    }
    Notes {
        sections: found.sections(),
    }
}

/// Every entry of a catalog by its vendor and name; a later duplicate wins.
fn index(document: &Document) -> HashMap<(&str, &str), &Model> {
    document
        .models
        .iter()
        .map(|model| (key(model), model))
        .collect()
}

/// What tells two entries apart: the vendor and the name as two fields, not the joined
/// [`entry_name`], which a slash in either field makes ambiguous (`A` + `B/C` and `A/B` + `C`
/// are both `A/B/C`).
fn key(model: &Model) -> (&str, &str) {
    (model.vendor.as_str(), model.name.as_str())
}

/// How `monmux catalog show` names an entry: `VENDOR/MODEL`.
fn entry_name(model: &Model) -> String {
    format!("{}/{}", model.vendor, model.name)
}

/// One line of a section.
fn bullet(entry: &str, detail: &str) -> String {
    format!("- {} — {detail}", backquoted(entry))
}

/// One input whose operation moved.
fn changed_detail(name: &str, before: &Input, after: &Input) -> String {
    format!(
        "{} changed from {} to {}",
        backquoted(name),
        render_operation(before),
        render_operation(after)
    )
}

/// Every input of a model, in catalog order.
pub(crate) fn render_inputs(model: &Model) -> String {
    let rendered: Vec<String> = sorted_inputs(&model.inputs)
        .into_iter()
        .filter_map(|name| Some(render_input(name, model.inputs.get(name)?)))
        .collect();
    if rendered.is_empty() {
        "no input".to_owned()
    } else {
        rendered.join(", ")
    }
}

/// One input, its value and its mechanism.
fn render_input(name: &str, input: &Input) -> String {
    format!("{} ({})", backquoted(name), render_operation(input))
}

/// What an input would send. Prose about the catalog, not an operation: nothing here reaches a
/// monitor. A value the file never wrote says so rather than rendering a zero.
fn render_operation(input: &Input) -> String {
    let value = input
        .value
        .map_or_else(|| "no value".to_owned(), |value| format!("`0x{value:02X}`"));
    format!("{value} via {}", backquoted(&input.mechanism))
}

/// One fingerprint the way monmux documentation writes it. The rendered string is also the
/// comparison key: it holds all three fields, so two identities are the same exactly when they
/// read the same.
fn render_identity(identity: &Identity) -> String {
    let code = identity.product_code.map_or_else(
        || "no product code".to_owned(),
        |code| format!("0x{code:04X}"),
    );
    let rendered = format!("`{}/{code}`", identity.manufacturer);
    if identity.model_name.is_empty() {
        rendered
    } else {
        format!("{rendered} {}", quoted(&identity.model_name))
    }
}

/// Every refused fingerprint, rendered as its comparison key, to its reason, in key order. A reason
/// the file never wrote reads as a placeholder, so a refused identity is never mistaken for an
/// absent one.
fn refusals(refused: &[RefusedIdentity]) -> BTreeMap<String, String> {
    refused
        .iter()
        .map(|entry| {
            let reason = entry
                .reason
                .as_ref()
                .and_then(|reason| reason.text())
                .filter(|reason| !reason.is_empty())
                .unwrap_or("(no reason)");
            (render_identity(&entry.identity()), reason.to_owned())
        })
        .collect()
}

/// Whether an input sends exactly what it sent before: the mechanism and the value, which are
/// what reaches a monitor.
fn same_operation(before: &Input, after: &Input) -> bool {
    before.mechanism == after.mechanism && before.value == after.value
}

/// An entry's input keys in catalog order. A key the grammar does not accept sorts last, by its
/// text: the generator rejects such a key, so this only decides what a broken file reads like.
fn sorted_inputs(inputs: &BTreeMap<String, Input>) -> Vec<&str> {
    let mut names: Vec<&str> = inputs.keys().map(String::as_str).collect();
    names.sort_by(|first, second| compare_input_names(first, second));
    names
}

fn compare_input_names(first: &str, second: &str) -> Ordering {
    match (first.parse::<Name>(), second.parse::<Name>()) {
        (Ok(one), Ok(two)) => one.cmp(&two),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => first.cmp(second),
    }
}
