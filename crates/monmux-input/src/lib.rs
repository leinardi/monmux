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

//! The grammar of a symbolic input name: a connector kind and an optional port number, such as
//! `dp`, `hdmi2` or `usb-c`. It carries no bytes and knows nothing about monitors; it decides
//! which names are well-formed, what they are called in messages, and how they sort.
//!
//! A leaf crate, used by both monmux's catalog and the catalog generator, so the two agree on the
//! grammar without the generator depending on the crate whose source it writes. The set of kinds is
//! closed and lives here: a new connector kind is a code change, added with the first model that
//! needs it, while a new port of a known kind is only a `models.yaml` edit.

use std::fmt;
use std::num::NonZeroU32;
use std::str::FromStr;

/// A connector kind. The set is closed: these are the kinds monmux knows how to name, not the ones
/// it can write to, which is a per-model question the catalog answers. The declaration order is the
/// order names sort and are listed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// DisplayPort.
    Dp,
    /// HDMI.
    Hdmi,
    /// USB-C (DisplayPort alternate mode).
    UsbC,
    /// DVI.
    Dvi,
    /// VGA.
    Vga,
    /// Thunderbolt.
    Thunderbolt,
}

impl Kind {
    /// Every kind, in listing order.
    pub const ALL: [Self; 6] = [
        Self::Dp,
        Self::Hdmi,
        Self::UsbC,
        Self::Dvi,
        Self::Vga,
        Self::Thunderbolt,
    ];

    /// The kind as it is typed on the command line, such as `usb-c`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dp => "dp",
            Self::Hdmi => "hdmi",
            Self::UsbC => "usb-c",
            Self::Dvi => "dvi",
            Self::Vga => "vga",
            Self::Thunderbolt => "thunderbolt",
        }
    }

    /// The human-readable name for messages, such as `DisplayPort`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dp => "DisplayPort",
            Self::Hdmi => "HDMI",
            Self::UsbC => "USB-C",
            Self::Dvi => "DVI",
            Self::Vga => "VGA",
            Self::Thunderbolt => "Thunderbolt",
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A parsed input name: a kind, and a port number unless the model has a single port of that kind
/// and writes it bare. Names order by kind and then by port, a bare kind before its numbered ports
/// and `hdmi2` before `hdmi10`: the order every list of inputs is printed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Name {
    kind: Kind,
    port: Option<NonZeroU32>,
}

impl Name {
    /// The name of `kind` with port `port`, or the bare kind.
    #[must_use]
    pub const fn new(kind: Kind, port: Option<NonZeroU32>) -> Self {
        Self { kind, port }
    }

    /// Its connector kind.
    #[must_use]
    pub const fn kind(self) -> Kind {
        self.kind
    }

    /// Its port number; `None` for a bare kind.
    #[must_use]
    pub const fn port(self) -> Option<NonZeroU32> {
        self.port
    }

    /// The human-readable name for messages, such as `HDMI 2`.
    #[must_use]
    pub fn label(self) -> String {
        match self.port {
            None => self.kind.label().to_owned(),
            Some(port) => format!("{} {port}", self.kind.label()),
        }
    }
}

impl fmt::Display for Name {
    /// The name as it is typed on the command line, such as `hdmi2`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.kind.as_str())?;
        match self.port {
            None => Ok(()),
            Some(port) => write!(formatter, "{port}"),
        }
    }
}

/// Why a text is not an input name.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// The part before the first digit is not a known connector kind.
    #[error("unknown connector kind {0:?}")]
    UnknownKind(String),
    /// The part from the first digit on is not a positive decimal number without a leading zero.
    #[error("malformed port number {0:?}")]
    MalformedNumber(String),
}

impl FromStr for Name {
    type Err = ParseError;

    /// Parses a command-line argument or a catalog key. The grammar is exact and case-sensitive: a
    /// known kind, optionally followed by a decimal port number with no leading zero and no
    /// separator. The text is cut at its first ASCII digit, so anything else (a separator, a
    /// space, a second run of letters) stays in one half and fails that half's check.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let at = text.find(|character: char| character.is_ascii_digit());
        let (kind, digits) = text.split_at(at.unwrap_or(text.len()));
        let kind = Kind::ALL
            .into_iter()
            .find(|candidate| candidate.as_str() == kind)
            .ok_or_else(|| ParseError::UnknownKind(kind.to_owned()))?;
        if digits.is_empty() {
            return Ok(Self::new(kind, None));
        }
        let malformed = || ParseError::MalformedNumber(digits.to_owned());
        if digits.starts_with('0') || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(malformed());
        }
        let port = digits.parse::<NonZeroU32>().map_err(|_| malformed())?;
        Ok(Self::new(kind, Some(port)))
    }
}

/// A kind one model writes both bare and numbered, which would leave `hdmi` and `hdmi1` as two
/// names for what may well be one port.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{} written both bare and numbered", kinds_list(.0))]
pub struct MixedNumbering(pub Vec<Kind>);

/// The kinds as `"a", "b"`.
fn kinds_list(kinds: &[Kind]) -> String {
    kinds
        .iter()
        .map(|kind| format!("{:?}", kind.as_str()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Checks one model's input names: a bare kind means "the single port of this kind", so writing it
/// beside a numbered one leaves it undecided which port the bare name addresses.
///
/// # Errors
///
/// [`MixedNumbering`] naming every kind written both ways, in listing order.
pub fn check_numbering(names: &[Name]) -> Result<(), MixedNumbering> {
    let mixed: Vec<Kind> = Kind::ALL
        .into_iter()
        .filter(|kind| {
            let ports = names.iter().filter(|name| name.kind == *kind);
            let (mut bare, mut numbered) = (false, false);
            for name in ports {
                match name.port {
                    None => bare = true,
                    Some(_) => numbered = true,
                }
            }
            bare && numbered
        })
        .collect();
    if mixed.is_empty() {
        Ok(())
    } else {
        Err(MixedNumbering(mixed))
    }
}

#[cfg(test)]
mod tests;
