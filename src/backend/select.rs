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

//! Picks the backend for the operating system monmux runs on. Nothing chooses a backend by
//! configuration: the operating system decides, and there is no override.

use std::ffi::OsString;
use std::path::PathBuf;

use super::Backend;
use super::exec::Runner;
use crate::refusal::{Reason, Refusal};

/// What a backend needs that the operating system does not imply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The ddcutil binary, from the `ddcutil_path` configuration key, instead of a PATH lookup.
    pub ddcutil_path: Option<PathBuf>,
    /// The m1ddc binary, from the `m1ddc_path` configuration key, instead of a PATH lookup.
    pub m1ddc_path: Option<PathBuf>,
    /// The value of PATH a tool is looked up in when no path is configured.
    pub search_path: Option<OsString>,
}

/// The backend for this operating system, running its tool through `runner`: ddcutil on Linux,
/// m1ddc on macOS. It performs no I/O.
///
/// # Errors
///
/// A [`Refusal`] with reason backend-unavailable on any other operating system: there is no
/// fallback to another platform's tool.
#[cfg(target_os = "linux")]
pub fn select<'runner>(
    runner: &'runner dyn Runner,
    options: Options,
) -> Result<Box<dyn Backend + 'runner>, Refusal> {
    Ok(Box::new(super::ddcutil::Ddcutil::new(
        runner,
        super::ddcutil::Options {
            path: options.ddcutil_path,
            search_path: options.search_path,
            ..super::ddcutil::Options::default()
        },
    )))
}

/// The backend for this operating system, running its tool through `runner`: ddcutil on Linux,
/// m1ddc on macOS. It performs no I/O.
///
/// # Errors
///
/// A [`Refusal`] with reason backend-unavailable on any other operating system: there is no
/// fallback to another platform's tool.
#[cfg(target_os = "macos")]
pub fn select<'runner>(
    runner: &'runner dyn Runner,
    options: Options,
) -> Result<Box<dyn Backend + 'runner>, Refusal> {
    Ok(Box::new(super::m1ddc::M1ddc::new(
        runner,
        super::m1ddc::Options {
            path: options.m1ddc_path,
            search_path: options.search_path,
        },
    )))
}

/// The backend for this operating system: there is none here.
///
/// # Errors
///
/// Always a [`Refusal`] with reason backend-unavailable: monmux wraps ddcutil on Linux and m1ddc on
/// macOS, and has nothing to wrap anywhere else.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn select<'runner>(
    _runner: &'runner dyn Runner,
    _options: Options,
) -> Result<Box<dyn Backend + 'runner>, Refusal> {
    Err(unavailable())
}

/// The refusal on an operating system monmux has no backend for, naming it.
#[cfg_attr(
    all(any(target_os = "linux", target_os = "macos"), not(test)),
    expect(dead_code, reason = "only an unsupported operating system refuses")
)]
fn unavailable() -> Refusal {
    Refusal::new(Reason::BackendUnavailable).with_detail(format!(
        "monmux supports Linux (ddcutil) and macOS (m1ddc); this is {}.",
        std::env::consts::OS
    ))
}

#[cfg(test)]
mod tests;
