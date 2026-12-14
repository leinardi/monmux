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

//! The orchestration: the steps a switch is made of, in the one order they are allowed to happen
//! in, and the read-only report `info` and `doctor` print. It performs no I/O of its own and knows
//! nothing about ddcutil, m1ddc, sysfs or the IORegistry: it asks a [`Backend`].
//!
//! The order is the design. The tool is checked, the displays are enumerated, the pure policy
//! decides which display and which value, the target is checked for reachability, and only then
//! is a command built, by the backend, from the catalog's operation, so what `--dry-run` prints and
//! what a real run performs come from the same function. Every failure before the write is a
//! [`Refusal`], and no monitor was touched.
//!
//! [`Backend`]: crate::backend::Backend
//! [`Refusal`]: crate::refusal::Refusal

mod info;
mod switch;

pub use info::{DisplayReport, Report, info};
pub use switch::{
    Effect, ExecutionError, OnAssumed, Options, Outcome, SwitchError, UNKNOWN_WRITE_STATUS, switch,
};

#[cfg(test)]
mod tests;
