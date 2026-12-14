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

//! What monmux can see: the report `info` and `doctor` print. Producing it writes nothing.

use monmux_input::Name;

use crate::backend::{Backend, Check, Display};
use crate::catalog::{self, Match};
use crate::refusal::Refusal;

/// What monmux can see. It is the whole of what `info` and `doctor` print.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The name of the backend for this operating system.
    pub backend: String,
    /// The backend's diagnostics. They are there even when [`Report::problem`] is set, because a
    /// backend that cannot enumerate is exactly when the user needs them.
    pub checks: Vec<Check>,
    /// One entry per attached display, writable or not.
    pub displays: Vec<DisplayReport>,
    /// What stopped the report from being complete: the backend's preflight refusal when the tool
    /// is not usable (the root cause when both failed), else the enumeration's. `None` when
    /// nothing failed.
    pub problem: Option<Refusal>,
}

/// One display, together with what the catalog says about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayReport {
    /// What the backend reported.
    pub display: Display,
    /// Whether the identity matched one catalog entry, none, or several; the entry when one.
    pub matched: Match<'static>,
    /// The inputs monmux would be willing to switch this display to. Empty for a display it will
    /// not write to: the model is unknown or not write-enabled, the model refuses the identity, or
    /// the display itself is not writable.
    pub enabled_inputs: Vec<Name>,
    /// The catalog's reason for refusing the identity this display reports, if the model refuses
    /// it. A switch to this display is refused with unsupported-mode and this reason.
    pub refusal: Option<&'static str>,
}

/// Reports what monmux can see, and never writes.
///
/// Unwritable displays are included, with a status saying why: "this monitor is attached and
/// monmux will not switch it" is the answer the user came for, and leaving it out would look like
/// the display was not there at all.
///
/// Nothing here short-circuits. A report with a problem still carries everything that could be
/// collected, because the state a user most needs `info` for is the broken one. On Linux a missing
/// or too-old ddcutil stops no enumeration (the displays come from sysfs), so the monitors are
/// listed next to the check that explains why none can be switched yet. A backend that cannot
/// enumerate without its tool refuses on its own, and the display list is simply empty.
///
/// The checks and the display list are two independent snapshots: `doctor` asks the system
/// itself, and the enumeration that follows asks again. For a read-only report that is fine.
pub fn info<B: Backend + ?Sized>(backend: &B) -> Report {
    // Preflight comes first because on some platforms nothing can be enumerated until the tool has
    // been resolved. Doctor runs either way: it is read-only, and explaining a failure like this
    // one is its whole purpose.
    let preflight = backend.preflight();
    let checks = backend.doctor();
    let (displays, enumeration) = match backend.enumerate() {
        Ok(displays) => (displays, None),
        Err(refusal) => (Vec::new(), Some(refusal)),
    };
    Report {
        backend: backend.name().to_owned(),
        checks,
        displays: displays.into_iter().map(describe).collect(),
        problem: preflight.err().or(enumeration),
    }
}

/// Matches one display against the catalog.
fn describe(display: Display) -> DisplayReport {
    let matched = catalog::match_identity(&display.identity);
    let (refusal, enabled_inputs) = match matched {
        Match::Exact(model) => {
            let refusal = model.identity_refusal(&display.identity);
            // A display monmux cannot write to has no enabled inputs, whatever the catalog says
            // about the model: listing them would read as an offer monmux would refuse. A refused
            // identity is the same offer.
            let enabled = if display.writable && refusal.is_none() {
                model.enabled_inputs()
            } else {
                Vec::new()
            };
            (refusal, enabled)
        }
        Match::None | Match::Ambiguous => (None, Vec::new()),
    };
    DisplayReport {
        display,
        matched,
        enabled_inputs,
        refusal,
    }
}
