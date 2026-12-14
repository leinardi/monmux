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

//! The monmux binary. Until the Rust port reaches the CLI phase it does nothing and exits 0; the Go
//! implementation is the one that ships (docs/internal/rust-port.md).

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the CLI wiring that uses SystemRunner arrives in phase 7"
    )
)]
mod bin_support;

fn main() {}
