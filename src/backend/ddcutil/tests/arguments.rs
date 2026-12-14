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

use crate::backend::ddcutil::arguments::arguments;
use crate::catalog::Mechanism;

/// The end-to-end golden tests pin what the tested models' operations produce. This one pins the
/// argv for values the catalog does not hold, which nothing outside the catalog can build an
/// operation for: rendering argv is not the same power as making a backend run it.
///
/// Go: `TestArgumentsAreTheSetvcpInvocation`
#[test]
fn the_arguments_are_the_setvcp_invocation() {
    for (mechanism, value, want) in [
        (
            Mechanism::LgAltInput,
            0xD1,
            &[
                "setvcp",
                "0xF4",
                "0xD1",
                "--i2c-source-addr=0x50",
                "--noverify",
            ][..],
        ),
        // A SetVCP carries an SH/SL pair and ddcutil takes 0..65535, so a value wider than a byte
        // is written out in full rather than truncated.
        (
            Mechanism::LgAltInput,
            0x1D1,
            &[
                "setvcp",
                "0xF4",
                "0x1D1",
                "--i2c-source-addr=0x50",
                "--noverify",
            ][..],
        ),
        // The standard feature goes to the ordinary DDC/CI source address, so there is no
        // --i2c-source-addr.
        (
            Mechanism::InputSource,
            0x0F,
            &["setvcp", "0x60", "0x0F", "--noverify"][..],
        ),
    ] {
        assert_eq!(arguments(mechanism, value), want, "{mechanism} 0x{value:X}");
    }
}
