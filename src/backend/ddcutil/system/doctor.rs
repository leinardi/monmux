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

//! What the backend can see, read-only from end to end.

use std::path::Path;

use super::Ddcutil;
use super::preflight::{OPTIONS_DETAIL, VERSION_DETAIL};
use crate::backend::{Check, Display, display_count};

impl Ddcutil<'_> {
    /// Resolves the binary, asks it for its version and its options, lists the connectors and
    /// checks whether each one could be written to. It writes nothing.
    pub(super) fn diagnose(&self) -> Vec<Check> {
        let mut checks = Vec::new();
        // The path the checks below accepted, as preflight would have: the bus lookup of the
        // display checks uses it, whether or not preflight ran.
        let mut checked = None;
        match self.resolve_path() {
            Err(refusal) => {
                // The tool is missing or untrusted, but the displays are still worth reporting:
                // whether the monitor is seen at all, and whether its bus could be opened, are
                // exactly what the user needs next.
                checks.push(Check::failed("ddcutil binary", &refusal));
            }
            Ok(path) => {
                checks.push(Check::passed("ddcutil binary", path.display().to_string()));
                checks.push(Check::fingerprint("ddcutil sha256", &path));
                let version = self.check_version(&path);
                let options = self.check_options(&path);
                checks.push(Check::result("ddcutil version", &version, VERSION_DETAIL));
                checks.push(Check::result("ddcutil options", &options, OPTIONS_DETAIL));
                if version.is_ok() && options.is_ok() {
                    checked = Some(path);
                }
            }
        }
        checks.extend(self.display_checks(checked.as_deref()));
        checks
    }

    /// One line per connected display; `tool` looks up a bus sysfs does not name.
    fn display_checks(&self, tool: Option<&Path>) -> Vec<Check> {
        let displays = match self.list_detecting(tool) {
            Ok(displays) => displays,
            Err(refusal) => return vec![Check::failed("displays", &refusal)],
        };
        let mut checks = vec![Check {
            name: "displays".to_owned(),
            ok: !displays.is_empty(),
            detail: display_count(displays.len()),
        }];
        for display in &displays {
            if !display.writable {
                checks.push(Check {
                    name: display.label.clone(),
                    ok: false,
                    detail: display.status.to_string(),
                });
                continue;
            }
            checks.push(Check::result(
                display.label.clone(),
                &self.reachable(display),
                self.ready_detail(display),
            ));
        }
        checks
    }

    /// What a writable display's check says. A bus that came from ddcutil rather than from sysfs
    /// says so, because that is the first thing to know if the switch then misbehaves.
    fn ready_detail(&self, display: &Display) -> String {
        match self.connector_for(display) {
            Ok(connector) if connector.detected => format!(
                "{} (bus {} found by ddcutil detect)",
                display.status, connector.bus
            ),
            Ok(_) | Err(_) => display.status.to_string(),
        }
    }
}
