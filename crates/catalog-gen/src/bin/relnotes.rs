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

//! `relnotes`: the catalog section of the release notes, from the previous release's models.yaml
//! and this one's. A development-time tool that reads two files and writes Markdown; it never
//! touches a monitor. The logic is `catalog_gen::cli::relnotes`; this only wires the real
//! arguments and output.
//!
//! Usage: `relnotes [--previous <NAME>] [--status <PATH>] <PREVIOUS> <CURRENT>`

fn main() -> Result<(), catalog_gen::cli::Failure> {
    catalog_gen::cli::relnotes(
        std::env::args_os(),
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    )
}
