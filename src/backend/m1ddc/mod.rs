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

//! The macOS backend. It wraps the m1ddc binary and never speaks DDC itself.
//!
//! The backend proper is built for macOS only, because the tool it drives exists only there.
//! Parsing that tool's output is not a macOS problem, though, and it is where a backend is most
//! likely to be quietly wrong, so the parser and every decision taken from it carry no `cfg` and
//! are tested on the Linux development host as well as on macOS.

#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(dead_code, reason = "only the macOS backend acts on these decisions")
)]
mod decide;
#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(dead_code, reason = "only the macOS backend reads m1ddc's output")
)]
mod parse;
#[cfg(target_os = "macos")]
mod system;

#[cfg(target_os = "macos")]
pub use system::{M1ddc, Options};

/// The backend's name, and the binary it wraps.
pub const NAME: &str = "m1ddc";

#[cfg(test)]
mod tests;
