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

//! The generator's tests: pure functions over inline catalogs and the fixture files, no process.

mod cli;
mod generate;
mod relnotes;
mod render_doc;

/// One well-formed entry, and [`VALID`] the smallest catalog file that satisfies every rule. The
/// rejection tables break exactly one thing in it at a time.
pub(crate) const ENTRY: &str = "  - name: TEST-1
    vendor: ACME
    identities:
      - manufacturer: ACM
        product_code: 0x0001
    write_enabled: true
    inputs:
      dp:
        mechanism: lg-alt-input
        value: 0xD0
        evidence:
          grade: verified
          date: \"2026-09-07\"
          tool: ddcutil
          note: switched from HDMI 1 to DisplayPort
    notes:
      - a note about this entry
    sources:
      - a named source
";

/// `models:` and [`ENTRY`].
pub(crate) fn valid() -> String {
    format!("models:\n{ENTRY}")
}

/// `text` with the first `from` replaced by `to`; a fixture that no longer holds `from` fails
/// rather than testing the unbroken file.
pub(crate) fn replaced(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "the fixture does not contain {from:?}");
    text.replacen(from, to, 1)
}
