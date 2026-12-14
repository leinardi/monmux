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

//! The Linux backend. It wraps the ddcutil binary and never speaks I²C itself.
//!
//! Two things make the write as safe as this design can make it. The display is selected by its
//! full EDID rather than by a bus number, so if the monitor on that bus changed since monmux
//! looked, ddcutil itself refuses. And `execute` re-reads the connector's EDID and its bus
//! immediately before running, so a display that moved is caught here first. The bus comes from
//! sysfs (the connector's single I²C adapter, else its `ddc` link) or, for a connector sysfs names
//! no single bus for, from the one bus `ddcutil detect` reports with exactly that EDID.
//!
//! The backend itself is built for Linux only. The argument builder and the `ddcutil detect` parser
//! need no Linux, so they carry no `cfg` and are tested on any host.

#[cfg_attr(
    all(not(target_os = "linux"), not(test)),
    expect(dead_code, reason = "only the Linux backend builds a command")
)]
mod arguments;
#[cfg_attr(
    all(not(target_os = "linux"), not(test)),
    expect(dead_code, reason = "only the Linux backend runs ddcutil detect")
)]
mod detect;
#[cfg(target_os = "linux")]
mod system;

#[cfg(target_os = "linux")]
pub use system::{Ddcutil, Options};

/// The backend's name, and the binary it wraps.
pub const NAME: &str = "ddcutil";

#[cfg(test)]
mod tests;
