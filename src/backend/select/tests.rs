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

use crate::backend::exec::RecordingRunner;
use crate::backend::select::{Options, select};
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
use crate::refusal::Reason;

/// The backend this host should get, if any.
const EXPECTED: Option<&str> = if cfg!(target_os = "linux") {
    Some("ddcutil")
} else if cfg!(target_os = "macos") {
    Some("m1ddc")
} else {
    None
};

/// The backend is chosen by the operating system and by nothing else: whatever this host is,
/// `select` either returns its backend or refuses, and never falls back to another platform's
/// tool.
///
/// Go: `TestNewEitherReturnsABackendOrRefuses`
#[test]
fn select_returns_the_backend_or_refuses() {
    let runner = RecordingRunner::new(Vec::new());
    match (select(&runner, Options::default()), EXPECTED) {
        (Ok(backend), Some(name)) => assert_eq!(backend.name(), name),
        (Err(refusal), None) => {
            assert!(
                refusal
                    .render(false)
                    .ends_with("No DDC write was performed.")
            );
        }
        (Ok(backend), None) => panic!("{} returned on an unsupported OS", backend.name()),
        (Err(refusal), Some(name)) => panic!("{name} expected, refused: {refusal}"),
    }
    // Choosing ran nothing.
    assert!(runner.calls().is_empty());
}

/// On a platform monmux has no backend for, the refusal says which one it is.
///
/// Go: `TestUnsupportedPlatformsAreNamed`
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[test]
fn unsupported_platforms_are_named() {
    let runner = RecordingRunner::new(Vec::new());
    // A match rather than expect_err: the success type, Box<dyn Backend>, is not Debug.
    let refused = match select(&runner, Options::default()) {
        Ok(backend) => panic!("{} returned on an unsupported OS", backend.name()),
        Err(refusal) => refusal,
    };
    assert_eq!(refused.reason, Reason::BackendUnavailable);
    assert!(refused.to_string().contains(std::env::consts::OS));
}

/// The refusal an unsupported platform gets names it and promises nothing was written, whatever
/// this host is.
#[test]
fn the_unavailable_refusal_names_the_platform() {
    let refused = super::unavailable();
    assert!(refused.to_string().contains(std::env::consts::OS));
    assert!(refused.to_string().ends_with("No DDC write was performed."));
}

/// The concrete backend is wired in for both supported platforms.
///
/// Go: `TestTheConcreteBackendIsWiredInOnceItExists`
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn the_concrete_backend_is_wired_in() {
    let runner = RecordingRunner::new(Vec::new());
    let backend = select(&runner, Options::default()).expect("a backend on a supported OS");
    assert_eq!(Some(backend.name()), EXPECTED);
}

/// Options carry the configured tool paths and PATH; passing them does not change which platform
/// is supported.
///
/// Go: `TestOptionsDoNotChangeWhichPlatformIsSupported`
#[test]
fn options_do_not_change_which_platform_is_supported() {
    let runner = RecordingRunner::new(Vec::new());
    let defaults = select(&runner, Options::default()).map(|backend| backend.name().to_owned());
    let configured = select(
        &runner,
        Options {
            ddcutil_path: Some("/usr/bin/ddcutil".into()),
            m1ddc_path: Some("/opt/homebrew/bin/m1ddc".into()),
            search_path: Some("/usr/bin".into()),
        },
    )
    .map(|backend| backend.name().to_owned());
    assert_eq!(defaults, configured);
}
