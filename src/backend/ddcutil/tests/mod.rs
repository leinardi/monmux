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

//! The ddcutil backend's tests. The argument builder and the `ddcutil detect` parser run on any
//! host; the backend itself, driven through a synthetic sysfs tree and the recording runner, on
//! Linux only. No test runs ddcutil.

mod arguments;
#[cfg(target_os = "linux")]
mod argv;
mod detect;
#[cfg(target_os = "linux")]
mod execution;
#[cfg(target_os = "linux")]
mod g95nc;
#[cfg(target_os = "linux")]
mod plan;
#[cfg(target_os = "linux")]
mod preflight;
#[cfg(target_os = "linux")]
mod unlinked;
#[cfg(target_os = "linux")]
mod world;

/// The NVIDIA capture: ddcutil 3.0.2, where the kernel gives the connector no ddc link.
const DETECT_NVIDIA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/testdata/ddcutil/detect-verbose-3.0.2-nvidia.txt"
));

/// The AMD capture: ddcutil 2.2.5 on amdgpu.
const DETECT_AMD: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/testdata/ddcutil/detect-verbose-2.2.5-amdgpu.txt"
));
