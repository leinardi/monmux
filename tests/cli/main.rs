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

//! The whole command line, driven in-process through `monmux::cli::run` with explicit fakes: the
//! fake backend and a configuration that is a value, never a file monmux looks for. No test here
//! starts a process, and none could: the library holds no real runner.

mod catalog;
mod caveats;
mod goldens;
mod info;
mod switch;
mod unsafe_model;
mod usage;
mod version;
mod world;
