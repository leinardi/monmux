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

//! The orchestration's tests. They drive the fake backend only: nothing runs a tool.

use std::num::NonZeroU32;

use monmux_input::Name;

use crate::backend::{Check, Display, Fake, Status};
use crate::catalog;
use crate::edid::Identity;
use crate::policy::Request;

mod info;
mod switch;

/// The tested LG 38WR85QC-W over USB-C, identified and writable.
fn supported() -> Display {
    Display {
        identity: Identity {
            manufacturer: "GSM".to_owned(),
            product_code: 0x77D4,
            serial_number: NonZeroU32::new(0x0102_0304),
            serial_string: Some("TESTSERIAL01".to_owned()),
            model_name: Some("LG ULTRAWIDE".to_owned()),
        },
        handle: "card1-DP-1".to_owned(),
        handle_private: false,
        label: "card1-DP-1".to_owned(),
        writable: true,
        status: Status::Ok,
    }
}

/// A monitor the catalog knows nothing about.
fn unsupported() -> Display {
    Display {
        identity: Identity {
            manufacturer: "XXX".to_owned(),
            product_code: 0x1234,
            ..Identity::default()
        },
        handle: "card1-HDMI-A-1".to_owned(),
        handle_private: false,
        label: "card1-HDMI-A-1".to_owned(),
        writable: true,
        status: Status::Ok,
    }
}

/// The tested LG on a connector with no DDC channel.
fn unwritable() -> Display {
    Display {
        handle: "card1-DP-2".to_owned(),
        label: "card1-DP-2".to_owned(),
        writable: false,
        status: Status::NoDdcChannel,
        ..supported()
    }
}

/// A well-formed input name.
fn name(text: &str) -> Name {
    text.parse().expect("a well-formed input name")
}

/// What the user asked for in most of these tests: USB-C, unpinned, identified.
fn request() -> Request<'static> {
    Request {
        input: name("usb-c"),
        serial: None,
        assume_model: None,
    }
}

/// What `--unsafe-model AOC/Q27P1B` sets: the catalog entry to treat the display as, instead of
/// identifying it.
fn assumed() -> Request<'static> {
    Request {
        input: name("hdmi"),
        serial: None,
        assume_model: Some(catalog::find("AOC/Q27P1B").expect("the AOC Q27P1B is in the catalog")),
    }
}

/// A backend named ddcutil that reports `displays` and does everything it is asked.
fn fake(displays: Vec<Display>) -> Fake {
    let mut fake = Fake::new();
    fake.name = "ddcutil".to_owned();
    fake.displays = displays;
    fake
}

/// What a healthy backend's doctor reports.
fn checks() -> Vec<Check> {
    vec![Check {
        name: "ddcutil binary".to_owned(),
        ok: true,
        detail: "/usr/bin/ddcutil".to_owned(),
    }]
}
