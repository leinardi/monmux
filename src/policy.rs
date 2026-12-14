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
//! Whether a switch may happen, and to what. Pure: it does no I/O, talks to no tool and touches no
//! monitor. It is handed the displays a backend enumerated and the user's request, and it either
//! produces a [`Decision`] or refuses.
//!
//! The reasons it can give are display-level only: nothing here knows whether a tool is installed
//! or whether a target is reachable. Those readiness questions belong to the orchestration, which
//! asks the backend.

use monmux_input::Name;

use crate::backend::Display;
use crate::catalog::{self, Match, Model, Operation};
use crate::edid::Identity;
use crate::refusal::{Reason, Refusal};

/// The detail reported when a pin was requested but the display exposes no alphanumeric serial to
/// pin against. Pinning is simply unavailable for such a unit, and the documentation says so.
pub const NO_SERIAL_DETAIL: &str = "display exposes no alphanumeric serial";

/// What the user asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request<'catalog> {
    /// The input to switch to.
    pub input: Name,
    /// Pins the request to one physical unit. It matches the alphanumeric serial string only,
    /// never the numeric serial: exact, case-sensitive, after trimming surrounding whitespace on
    /// both sides. A pin that is blank once trimmed is refused, never read as no pin.
    pub serial: Option<String>,
    /// The catalog entry to treat the selected display as, instead of identifying it from its
    /// EDID. It is what `--unsafe-model` sets, and the only way a display that matches no entry,
    /// or a model that is not write-enabled, can be written to. It is an entry, not a name: the
    /// caller resolves the name with [`catalog::find`] and rejects an unknown one as an argument
    /// error, so no request can carry a model the catalog does not hold.
    ///
    /// Nothing but the flag sets it: the configuration file has no key for it, on purpose, so the
    /// weakening is asked for once per invocation.
    pub assume_model: Option<&'catalog Model>,
}

/// A switch monmux is willing to perform. Holding one means the display was identified, the model
/// is write-enabled, and the input is enabled for that model with recorded evidence; only
/// [`resolve`] makes one.
///
/// Except when [`Decision::assumed`] is true. There the user asserted the model with
/// `--unsafe-model`, so none of those three holds: nothing was identified, the model need not be
/// write-enabled, and the only check that ran is that the entry records the requested input. The
/// value still comes from the catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision<'catalog> {
    display: Display,
    model: &'catalog Model,
    operation: Operation,
    assumed: bool,
}

impl<'catalog> Decision<'catalog> {
    /// The display to write to.
    #[must_use]
    pub const fn display(&self) -> &Display {
        &self.display
    }

    /// The catalog entry the display was identified as, or assumed to be.
    #[must_use]
    pub const fn model(&self) -> &'catalog Model {
        self.model
    }

    /// The mechanism and value to write.
    #[must_use]
    pub const fn operation(&self) -> Operation {
        self.operation
    }

    /// Whether the display was never identified: the model is the one the user asserted with
    /// `--unsafe-model`. The CLI warns on it, and the outcome says the switch was performed
    /// without identification.
    #[must_use]
    pub const fn assumed(&self) -> bool {
        self.assumed
    }
}

/// A writable display that matched exactly one catalog entry.
struct Candidate<'display, 'catalog> {
    display: &'display Display,
    model: &'catalog Model,
}

/// Picks the single display to write to, or explains why it will not.
///
/// The order is deliberate: a serial pin narrows first, so a user with two monitors gets "that
/// serial is not here" rather than "pick one"; unwritable displays are then set aside, because
/// they can be reported but never selected; what remains is matched against the catalog; and only
/// then is the requested input checked against the matched model.
///
/// # Errors
///
/// A [`Refusal`] whenever no write may happen, naming the displays it decided about.
pub fn resolve<'catalog>(
    displays: &[Display],
    request: &Request<'catalog>,
) -> Result<Decision<'catalog>, Refusal> {
    resolve_in(displays, request, catalog::models())
}

/// [`resolve`] against any set of entries, so the ambiguous branch can be tested with a catalog
/// that has the collision the real one must not have. Production always passes the catalog.
fn resolve_in<'catalog>(
    displays: &[Display],
    request: &Request<'catalog>,
    entries: &'catalog [Model],
) -> Result<Decision<'catalog>, Refusal> {
    if displays.is_empty() {
        return Err(Refusal::new(Reason::NoDisplays));
    }
    let selected: Vec<&Display> = match &request.serial {
        None => displays.iter().collect(),
        Some(serial) => {
            let pinned = serial.trim();
            if pinned.is_empty() {
                return Err(Refusal::new(Reason::SerialMismatch)
                    .with_detail("The requested serial is blank.")
                    .with_detected(identities(displays)));
            }
            pin(displays, pinned)?
        }
    };
    let (writable, unwritable): (Vec<&Display>, Vec<&Display>) =
        selected.iter().partition(|display| display.writable);
    if let Some(model) = request.assume_model {
        return assume(model, request.input, &selected, &writable, &unwritable);
    }
    let candidates = supported(&writable, entries)?;
    match candidates.as_slice() {
        [] => Err(nothing_to_write_to(&selected, &unwritable, entries)),
        [target] => decide(target, request.input),
        [..] => Err(Refusal::new(Reason::MultipleCandidates)
            .with_detail(format!("Matched: {}.", labels(&candidates)))
            .with_detected(identities(candidates.iter().map(|target| target.display)))),
    }
}

/// The `--unsafe-model` path: the user names the catalog entry, and the display is written to as
/// that model without ever being identified.
///
/// It weakens two of the fail-closed rules, and only those two: identification, and the
/// write-enabled gate. Everything else still holds. The value comes from the compiled-in catalog,
/// so no byte is introduced here; exactly one display may be selected, and more than one writable
/// display is refused rather than picked from, because an override that silently wrote an
/// unverified value to the wrong monitor would be the worst outcome available; and the backend
/// still re-reads the identity and refuses identity-changed if the display moved, because that
/// check compares against what was enumerated rather than against the catalog.
fn assume<'catalog>(
    model: &'catalog Model,
    input: Name,
    selected: &[&Display],
    writable: &[&Display],
    unwritable: &[&Display],
) -> Result<Decision<'catalog>, Refusal> {
    let target = match writable {
        [] => return Err(not_writable(selected, unwritable)),
        [target] => *target,
        [..] => {
            return Err(Refusal::new(Reason::MultipleCandidates)
                .with_detail(format!(
                    "Writable: {}. An assumed model identifies nothing, so monmux will not choose \
                     between them; pin one with --serial.",
                    display_labels(writable)
                ))
                .with_detected(identities(writable.iter().copied())));
        }
    };
    let Some(operation) = model.unsafe_operation(input) else {
        return Err(Refusal::new(Reason::InputNotEnabled)
            .with_detail(input_detail(model, input, true))
            .with_detected(vec![target.identity.clone()]));
    };
    Ok(Decision {
        display: target.clone(),
        model,
        operation,
        assumed: true,
    })
}

/// Why the assume path found nothing to write to.
///
/// The catalog is deliberately not consulted here: identification is exactly what the user
/// bypassed, so telling them no entry matches the identity would send them back to the flag they
/// already used. The answer that helps is the one about reachability: this display cannot be
/// written to, and here is its status.
fn not_writable(selected: &[&Display], unwritable: &[&Display]) -> Refusal {
    if unwritable.is_empty() {
        // Unreachable: an empty display list and an empty pin both refuse earlier, so something
        // unwritable is what is left. Fail closed anyway.
        return Refusal::new(Reason::UnknownMonitor)
            .with_detected(identities(selected.iter().copied()));
    }
    let states: Vec<String> = unwritable
        .iter()
        .map(|display| format!("{} (status: {})", display.label, display.status))
        .collect();
    Refusal::new(Reason::DisplayNotWritable)
        .with_detail(format!("Not writable: {}.", states.join(", ")))
        .with_detected(identities(unwritable.iter().copied()))
}

/// Narrows the displays to the ones whose alphanumeric serial matches. The numeric serial is never
/// consulted: it is not what a user reads off a label, and two different units can carry the same
/// one.
fn pin<'display>(
    displays: &'display [Display],
    wanted: &str,
) -> Result<Vec<&'display Display>, Refusal> {
    let serial = |display: &Display| {
        display
            .identity
            .serial_string
            .as_deref()
            .map_or("", str::trim)
            .to_owned()
    };
    let matched: Vec<&Display> = displays
        .iter()
        .filter(|display| serial(display) == wanted)
        .collect();
    if !matched.is_empty() {
        return Ok(matched);
    }
    // Naming the units that cannot be pinned at all matters more than the generic sentence: the
    // user would otherwise assume a typo and retry a pin that can never work for that monitor.
    let unpinnable: Vec<&str> = displays
        .iter()
        .filter(|display| serial(display).is_empty())
        .map(|display| display.label.as_str())
        .collect();
    let detail = if unpinnable.is_empty() {
        "No attached display carries the requested serial.".to_owned()
    } else {
        format!("{}: {NO_SERIAL_DETAIL}", unpinnable.join(", "))
    };
    Err(Refusal::new(Reason::SerialMismatch)
        .with_detail(detail)
        .with_detected(identities(displays)))
}

/// The writable displays that match exactly one catalog entry. An identity claimed by more than
/// one entry is a catalog bug, and it refuses rather than picking one, whatever the other displays
/// match.
fn supported<'display, 'catalog>(
    displays: &[&'display Display],
    entries: &'catalog [Model],
) -> Result<Vec<Candidate<'display, 'catalog>>, Refusal> {
    let mut candidates = Vec::with_capacity(displays.len());
    for display in displays {
        match catalog::match_in(&display.identity, entries) {
            Match::Exact(model) => candidates.push(Candidate { display, model }),
            Match::Ambiguous => return Err(ambiguous(display)),
            Match::None => {}
        }
    }
    Ok(candidates)
}

/// Why no display survived. An unwritable display that would otherwise have been the target is the
/// interesting case: the monitor is supported, monmux simply cannot reach it.
fn nothing_to_write_to(
    selected: &[&Display],
    unwritable: &[&Display],
    entries: &[Model],
) -> Refusal {
    for display in unwritable {
        match catalog::match_in(&display.identity, entries) {
            Match::Exact(_) => {
                return Refusal::new(Reason::DisplayNotWritable)
                    .with_detail(format!(
                        "Display {} is supported but not writable (status: {}).",
                        display.label, display.status
                    ))
                    .with_detected(vec![display.identity.clone()]);
            }
            // A catalog collision is never quietly absorbed, not even on a display monmux could
            // not have written to anyway.
            Match::Ambiguous => return ambiguous(display),
            Match::None => {}
        }
    }
    Refusal::new(Reason::UnknownMonitor).with_detected(identities(selected.iter().copied()))
}

/// The refusal for a display more than one catalog entry claims.
fn ambiguous(display: &Display) -> Refusal {
    Refusal::new(Reason::AmbiguousCatalog)
        .with_detail(format!("Display: {}.", display.label))
        .with_detected(vec![display.identity.clone()])
}

/// Checks the matched display and the requested input against the model. This is the last gate:
/// an identity the model refuses is refused whatever the input, an input with no recorded evidence
/// for this model is refused, and no value from another model or another input is ever
/// substituted.
///
/// The refused identity is checked here, after the candidates were counted, rather than by leaving
/// it out of them: a recognised monitor is still one the user may have meant, so two of them are
/// still multiple-candidates, and only the display monmux would actually have written to is
/// refused for its mode. The `--unsafe-model` path never reaches here, which is what makes it the
/// override for this refusal as for every other identification rule.
fn decide<'catalog>(
    target: &Candidate<'_, 'catalog>,
    input: Name,
) -> Result<Decision<'catalog>, Refusal> {
    let identity = &target.display.identity;
    if let Some(reason) = target.model.identity_refusal(identity) {
        return Err(Refusal::new(Reason::UnsupportedMode)
            .with_detail(reason)
            .with_detected(vec![identity.clone()]));
    }
    let Some(operation) = target.model.operation(input) else {
        return Err(Refusal::new(Reason::InputNotEnabled)
            .with_detail(input_detail(target.model, input, false))
            .with_detected(vec![identity.clone()]));
    };
    Ok(Decision {
        display: target.display.clone(),
        model: target.model,
        operation,
        assumed: false,
    })
}

/// Which input was asked for and which ones this model has.
///
/// On the assume path it lists what the entry records rather than what it enables: the user has
/// already been told the model is not write-enabled, and the useful answer is the set of inputs
/// they could have asked for.
fn input_detail(model: &Model, input: Name, assumed: bool) -> String {
    let (label, available): (&str, Vec<Name>) = if assumed {
        ("recorded inputs", model.recorded_inputs().collect())
    } else {
        ("enabled inputs", model.enabled_inputs())
    };
    let listed = if available.is_empty() {
        "none".to_owned()
    } else {
        available
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "Requested {input} on {}; {label}: {listed}.",
        model.full_name()
    )
}

/// The identity of every display, for the refusal message.
fn identities<'display>(displays: impl IntoIterator<Item = &'display Display>) -> Vec<Identity> {
    displays
        .into_iter()
        .map(|display| display.identity.clone())
        .collect()
}

/// The displays by their public labels, never by their handles: a handle can be private data.
fn display_labels(displays: &[&Display]) -> String {
    displays
        .iter()
        .map(|display| display.label.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The candidates by their public labels and the model each matched, never by their handles: a
/// handle can be private data.
fn labels(candidates: &[Candidate<'_, '_>]) -> String {
    candidates
        .iter()
        .map(|target| format!("{} ({})", target.display.label, target.model.full_name()))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests;
