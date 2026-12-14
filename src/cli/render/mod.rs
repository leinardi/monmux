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

//! The two renderings of every report: prose for a person ([`text`]) and the JSON 1.0 contract for
//! a program ([`json`]). The helpers here are what both agree on: how a handle is masked and how a
//! serial is shown.

pub(super) mod json;
pub(super) mod text;

use crate::backend::Display;
use crate::edid::Identity;
use crate::refusal::REDACTION_MASK;

/// The backend's address for a display, masked when it is private data (the macOS UUID) unless
/// `--show-serial` was given.
fn handle(display: &Display, show_serial: bool) -> String {
    if display.handle_private && !show_serial {
        REDACTION_MASK.to_owned()
    } else {
        display.handle.clone()
    }
}

/// The identity the catalog is matched on: `GSM 0x77D4 (LG ULTRAWIDE)`.
fn monitor(identity: &Identity) -> String {
    let code = format!("{} 0x{:04X}", identity.manufacturer, identity.product_code);
    match &identity.model_name {
        Some(name) => format!("{code} ({name})"),
        None => code,
    }
}

/// The serial fields as prose: `None` when the display exposes none, the mask unless
/// `--show-serial` was given.
fn serial(identity: &Identity, show_serial: bool) -> Option<String> {
    if !identity.has_serial() {
        return None;
    }
    if !show_serial {
        return Some(REDACTION_MASK.to_owned());
    }
    Some(match (&identity.serial_string, identity.serial_number) {
        (Some(text), Some(number)) => format!("{text} (0x{number:08X})"),
        (Some(text), None) => text.clone(),
        (None, Some(number)) => format!("0x{number:08X}"),
        (None, None) => String::new(),
    })
}
