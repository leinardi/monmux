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

//! The binary's own modules, declared from `src/main.rs` and not part of the library: the real
//! runner and the production wiring. An integration test or another crate links the
//! library only, so it cannot name anything here, and therefore cannot start a process
//! (docs/internal/rust-port.md, "The no-exec guard").

pub mod system_runner;
pub mod wiring;
