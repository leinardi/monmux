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

//! monmux switches supported monitors between video inputs, fail-closed: a write happens only when
//! the attached monitor is positively identified as a model of the built-in catalog and the
//! requested input is explicitly enabled for that model.
//!
//! This library is the whole program except its production wiring: the real process runner and
//! the dependency factory live in the binary target only (`src/bin_support/`), so nothing that
//! links this library (an integration test, another crate) can start a process. The modules arrive
//! phase by phase (docs/internal/rust-port.md); until the cutover the Go implementation is the one
//! that ships.

pub mod app;
pub mod backend;
pub mod catalog;
pub mod cli;
pub mod config;
pub mod edid;
pub mod policy;
pub mod refusal;
