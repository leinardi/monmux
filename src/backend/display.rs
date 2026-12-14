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
//! A display as a backend enumerates it: what the policy decides over.

use std::fmt;

use crate::edid::Identity;

/// One display a backend found. Every display is listed, the ones monmux cannot write to included:
/// `info` reports them, and the policy names them when it refuses, but never selects one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Display {
    /// The EDID identity monmux matches against the catalog.
    pub identity: Identity,
    /// How the backend addresses this display: the connector name on Linux (`card1-DP-1`), the
    /// display's UUID on macOS.
    pub handle: String,
    /// Whether the handle itself is private data, as the macOS UUID is. Such a handle is masked in
    /// output unless `--show-serial` was given.
    pub handle_private: bool,
    /// The public, human-readable name: the connector name on Linux, `display 1` on macOS. Always
    /// safe to print, which is why every message names a display by it.
    pub label: String,
    /// Whether the display can be written to at all.
    pub writable: bool,
    /// Why the display is in the state it is in.
    pub status: Status,
}

/// Why a display is, or is not, writable. JSON writes it as [`Status::as_str`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// The display was identified and can be written to.
    Ok,
    /// The display exposes no DDC channel to talk over.
    NoDdcChannel,
    /// The EDID was missing or would not parse.
    EdidUnreadable,
    /// macOS gave the display no UUID, the only selector there.
    NoUuid,
    /// The display is the computer's own panel. It has no inputs to switch, so it is never a
    /// target, and counting it as one would make every `--unsafe-model` run on a laptop ambiguous.
    BuiltIn,
}

impl Status {
    /// The status as output writes it, such as `no-ddc-channel`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::NoDdcChannel => "no-ddc-channel",
            Self::EdidUnreadable => "edid-unreadable",
            Self::NoUuid => "no-uuid",
            Self::BuiltIn => "built-in",
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}
