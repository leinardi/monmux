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

//! The `setvcp` arguments for one mechanism and one value.

use crate::catalog::{INPUT_SOURCE_VCP, LG_ALT_INPUT_SOURCE_ADDR, LG_ALT_INPUT_VCP, Mechanism};

/// Stops ddcutil reading the feature back after writing it. monmux never confirms a switch by
/// reading a monitor, so it is on every write.
pub(super) const NO_VERIFY_OPTION: &str = "--noverify";

/// The `setvcp` invocation for one mechanism and one value. It is split out of the planner so a
/// test can pin the exact argv for a value the catalog does not hold: rendering argv is not the
/// same power as making a backend run it, and only the catalog can build an [`Operation`].
///
/// A value wider than a byte is written out in full: a `SetVCP` carries an SH/SL pair and ddcutil
/// takes 0 to 65535.
///
/// [`Operation`]: crate::catalog::Operation
pub(super) fn arguments(mechanism: Mechanism, value: u16) -> Vec<String> {
    match mechanism {
        Mechanism::LgAltInput => vec![
            "setvcp".to_owned(),
            format!("0x{LG_ALT_INPUT_VCP:02X}"),
            format!("0x{value:02X}"),
            format!("--i2c-source-addr=0x{LG_ALT_INPUT_SOURCE_ADDR:02X}"),
            NO_VERIFY_OPTION.to_owned(),
        ],
        // The standard feature goes to the ordinary DDC/CI source address, so there is no
        // --i2c-source-addr here. --noverify stays: monmux never confirms a switch by reading the
        // monitor back, and a read of 0x60 is unreliable in particular: many monitors report the
        // value they were last written, or the input they booted on, rather than the live one.
        Mechanism::InputSource => vec![
            "setvcp".to_owned(),
            format!("0x{INPUT_SOURCE_VCP:02X}"),
            format!("0x{value:02X}"),
            NO_VERIFY_OPTION.to_owned(),
        ],
    }
}
