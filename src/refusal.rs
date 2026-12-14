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

//! The one refusal every layer returns when it declines to write to a monitor. There is exactly one
//! such type, so the CLI has exactly one thing to recognise: it maps a [`Refusal`] to exit code 2
//! and prints it with the template below.
//!
//! Every rendered refusal ends with "No DDC write was performed." and shows identities redacted
//! unless the user asked for serials by name.

use std::fmt;

use crate::edid::Identity;

/// The mask that replaces private data in output when `--show-serial` was not given.
pub const REDACTION_MASK: &str = "<redacted; --show-serial to print>";

/// The first line of every refusal.
const HEADLINE: &str = "Refusing to switch input.";
/// The last line of every refusal. Its presence is the safety property.
const FOOTER: &str = "No DDC write was performed.";

/// The closed set of reasons monmux refuses to write. JSON writes it as [`Reason::as_str`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// This operating system has no backend at all.
    BackendUnavailable,
    /// The backend tool is missing, too old, or untrusted.
    BackendNotReady,
    /// The attached displays could not be listed.
    EnumerationFailed,
    /// Enumeration found nothing to act on.
    NoDisplays,
    /// The display that would have been the target cannot be written to.
    DisplayNotWritable,
    /// No catalog entry matches the detected identity.
    UnknownMonitor,
    /// More than one catalog entry claims the identity.
    AmbiguousCatalog,
    /// The catalog recognises the identity as a mode of a supported model that monmux deliberately
    /// does not switch, such as a picture-by-picture layout with a product code of its own.
    UnsupportedMode,
    /// More than one attached display could be the one meant, and monmux will not choose.
    MultipleCandidates,
    /// The model has no evidence for the requested input.
    InputNotEnabled,
    /// No attached display matches the pinned serial.
    SerialMismatch,
    /// The target's write channel is not usable.
    TargetNotReady,
    /// The display moved between identification and the write.
    IdentityChanged,
    /// The operation is not one this backend implements.
    InvalidOperation,
}

impl Reason {
    /// Every reason.
    pub const ALL: [Self; 14] = [
        Self::BackendUnavailable,
        Self::BackendNotReady,
        Self::EnumerationFailed,
        Self::NoDisplays,
        Self::DisplayNotWritable,
        Self::UnknownMonitor,
        Self::AmbiguousCatalog,
        Self::UnsupportedMode,
        Self::MultipleCandidates,
        Self::InputNotEnabled,
        Self::SerialMismatch,
        Self::TargetNotReady,
        Self::IdentityChanged,
        Self::InvalidOperation,
    ];

    /// The reason as messages and machine-readable output write it, such as `unknown-monitor`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BackendUnavailable => "backend-unavailable",
            Self::BackendNotReady => "backend-not-ready",
            Self::EnumerationFailed => "enumeration-failed",
            Self::NoDisplays => "no-displays",
            Self::DisplayNotWritable => "display-not-writable",
            Self::UnknownMonitor => "unknown-monitor",
            Self::AmbiguousCatalog => "ambiguous-catalog",
            Self::UnsupportedMode => "unsupported-mode",
            Self::MultipleCandidates => "multiple-candidates",
            Self::InputNotEnabled => "input-not-enabled",
            Self::SerialMismatch => "serial-mismatch",
            Self::TargetNotReady => "target-not-ready",
            Self::IdentityChanged => "identity-changed",
            Self::InvalidOperation => "invalid-operation",
        }
    }

    /// The sentence shown to the user, the same one machine-readable output pairs with the code.
    #[must_use]
    pub const fn explanation(self) -> &'static str {
        match self {
            Self::BackendUnavailable => {
                "No monitor-control backend is available for this operating system."
            }
            Self::BackendNotReady => "The backend tool is not usable.",
            Self::EnumerationFailed => {
                "The displays attached to this system could not be enumerated."
            }
            Self::NoDisplays => "No display was detected.",
            Self::DisplayNotWritable => "The display cannot be written to.",
            Self::UnknownMonitor => "No supported-model catalog entry matches this identity.",
            Self::AmbiguousCatalog => {
                "More than one catalog entry claims this identity, so the match is not trustworthy."
            }
            Self::UnsupportedMode => {
                "The monitor is recognized, but monmux does not switch it in the state it reports."
            }
            Self::MultipleCandidates => {
                "More than one attached display could be the one meant; pin one with --serial."
            }
            Self::InputNotEnabled => "The requested input is not enabled for this model.",
            Self::SerialMismatch => "No attached display matches the pinned serial.",
            Self::TargetNotReady => "The target display cannot be reached over DDC right now.",
            Self::IdentityChanged => "The display changed between identification and the write.",
            Self::InvalidOperation => "The requested operation is not one this backend implements.",
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A declined write. It is a refusal, not a failure: it states positively that nothing was sent.
/// Its `Display` is the redacted rendering, so a refusal that ends up in any plain error path is
/// safe by construction; the verbose form has to be asked for by name ([`Refusal::render`]).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}", self.render(false))]
pub struct Refusal {
    /// Why the write was refused.
    pub reason: Reason,
    /// The displays the decision was made about; empty when it came before enumeration.
    pub detected: Vec<Identity>,
    /// Context for this case, such as which input was requested.
    pub detail: Option<String>,
}

impl Refusal {
    /// A refusal for `reason`, with no identity and no detail.
    #[must_use]
    pub const fn new(reason: Reason) -> Self {
        Self {
            reason,
            detected: Vec::new(),
            detail: None,
        }
    }

    /// The same refusal with `detail`.
    #[must_use]
    pub fn with_detail(self, detail: impl Into<String>) -> Self {
        Self {
            detail: Some(detail.into()),
            ..self
        }
    }

    /// The same refusal about `detected`.
    #[must_use]
    pub fn with_detected(self, detected: Vec<Identity>) -> Self {
        Self { detected, ..self }
    }

    /// The full message. Serials are printed only when `show_serial` is true; otherwise they are
    /// masked, and a display without any says "(none)", because "withheld" and "absent" are
    /// different facts.
    #[must_use]
    pub fn render(&self, show_serial: bool) -> String {
        let mut lines = vec![HEADLINE.to_owned()];
        if !self.detected.is_empty() {
            lines.push(String::new());
            lines.push(
                if self.detected.len() == 1 {
                    "Detected monitor:"
                } else {
                    "Detected monitors:"
                }
                .to_owned(),
            );
            for (index, identity) in self.detected.iter().enumerate() {
                if index > 0 {
                    lines.push(String::new());
                }
                lines.extend(identity_lines(identity, show_serial));
            }
        }
        lines.push(String::new());
        lines.push(self.reason.explanation().to_owned());
        lines.extend(self.detail.clone());
        lines.push(FOOTER.to_owned());
        lines.join("\n")
    }
}

/// One identity as indented, aligned label and value lines; a field the EDID does not carry is left
/// out, except the serial line, which is always there.
fn identity_lines(identity: &Identity, show_serial: bool) -> Vec<String> {
    let field = |label: &str, value: &str| format!("  {:<14}{value}", format!("{label}:"));
    let mut lines = vec![
        field("Manufacturer", &identity.manufacturer),
        field("Product ID", &format!("0x{:04X}", identity.product_code)),
    ];
    if let Some(name) = &identity.model_name {
        lines.push(field("Model name", name));
    }
    lines.push(field("Serial", &serial(identity, show_serial)));
    lines
}

/// The serial line's value: the serials when asked for, the mask when withheld, "(none)" when the
/// display exposes none.
fn serial(identity: &Identity, show_serial: bool) -> String {
    if !identity.has_serial() {
        return "(none)".to_owned();
    }
    if !show_serial {
        return REDACTION_MASK.to_owned();
    }
    match (&identity.serial_string, identity.serial_number) {
        (Some(text), Some(number)) => format!("{text} (0x{number:08X})"),
        (Some(text), None) => text.clone(),
        (None, Some(number)) => format!("0x{number:08X}"),
        (None, None) => "(none)".to_owned(),
    }
}

#[cfg(test)]
mod tests;
